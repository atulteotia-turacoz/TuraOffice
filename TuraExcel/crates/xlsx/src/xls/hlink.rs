//! Hyperlinks: the HLink record ([MS-XLS] 2.4.140) with its Hyperlink Object ([MS-OSHARED]
//! 2.3.7.1), and HLinkTooltip (2.4.141). A link is a URL (URL moniker), a file (file moniker,
//! with its `..\` parents), a location in this workbook, or a file or URL with a location.

use turaexcel_core::{CellRef, RangeRef};
use turaexcel_model::Hyperlink;

use super::biff::Cur;

const URL_MONIKER: [u8; 16] = [0xE0, 0xC9, 0xEA, 0x79, 0xF9, 0xBA, 0xCE, 0x11, 0x8C, 0x82, 0x00, 0xAA, 0x00, 0x4B, 0xA9, 0x0B];
const FILE_MONIKER: [u8; 16] = [0x03, 0x03, 0, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
/// Longest string read from a link (characters).
const MAX_CHARS: usize = 32_767;

const HAS_MONIKER: u32 = 0x01;
const HAS_LOCATION: u32 = 0x08;
const HAS_DISPLAY_NAME: u32 = 0x10;
const HAS_FRAME_NAME: u32 = 0x80;
const MONIKER_AS_STRING: u32 = 0x100;

/// A Ref8U: first row, last row, first column, last column.
pub(super) fn ref8(c: &mut Cur<'_>) -> Option<RangeRef> {
    let (r1, r2, c1, c2) = (c.u16()?, c.u16()?, c.u16()?, c.u16()?);
    (r1 <= r2 && c1 <= c2).then(|| RangeRef::new(CellRef::new(u32::from(r1), u32::from(c1)), CellRef::new(u32::from(r2), u32::from(c2))))
}

/// An HLink record: the cells and the link. `None` for a record that can't be read or links
/// nowhere.
pub(super) fn hlink(data: &[u8]) -> Option<(RangeRef, Hyperlink)> {
    let mut c = Cur::new(data);
    let range = ref8(&mut c)?;
    c.skip(16)?; // hlinkClsid
    if c.u32()? != 2 {
        return None;
    }
    let flags = c.u32()?;
    if flags & HAS_DISPLAY_NAME != 0 {
        string(&mut c)?;
    }
    if flags & HAS_FRAME_NAME != 0 {
        string(&mut c)?;
    }
    let mut target = String::new();
    if flags & HAS_MONIKER != 0 {
        target = if flags & MONIKER_AS_STRING != 0 { string(&mut c)? } else { moniker(&mut c)? };
    }
    let location = if flags & HAS_LOCATION != 0 { string(&mut c)? } else { String::new() };
    let external = !target.is_empty();
    let target = match (target.is_empty(), location.is_empty()) {
        (_, true) => target,
        (true, false) => location,
        (false, false) => format!("{target}#{location}"),
    };
    (!target.is_empty()).then_some((range, Hyperlink { target, tooltip: None, external, auto_pasted: false }))
}

/// An HLinkTooltip record: the cells it names and the tip.
pub(super) fn tooltip(data: &[u8]) -> Option<(RangeRef, String)> {
    let mut c = Cur::new(data);
    c.skip(2)?; // rt
    let range = ref8(&mut c)?;
    let n = c.remaining() / 2;
    let text = c.utf16(n)?;
    let text = text.split('\0').next().unwrap_or_default().to_string();
    (!text.is_empty()).then_some((range, text))
}

/// A HyperlinkString: a count of UTF-16 units with the terminating null, then the units.
fn string(c: &mut Cur<'_>) -> Option<String> {
    let n = usize::try_from(c.u32()?).ok()?;
    if n > MAX_CHARS {
        return None;
    }
    let s = c.utf16(n)?;
    Some(s.split('\0').next().unwrap_or_default().to_string())
}

/// A HyperlinkMoniker: a URL or a file; other monikers give no target.
fn moniker(c: &mut Cur<'_>) -> Option<String> {
    let clsid = c.bytes(16)?;
    if clsid == URL_MONIKER {
        let len = usize::try_from(c.u32()?).ok()?;
        let body = c.bytes(len)?;
        let mut b = Cur::new(body);
        let s = b.utf16(len / 2)?;
        return Some(s.split('\0').next().unwrap_or_default().to_string());
    }
    if clsid == FILE_MONIKER {
        return file_moniker(c);
    }
    None
}

/// A FileMoniker: `..\` for each parent level, then the path, Unicode when the file gives it.
fn file_moniker(c: &mut Cur<'_>) -> Option<String> {
    let parents = usize::from(c.u16()?);
    let ansi_len = usize::try_from(c.u32()?).ok()?;
    if ansi_len > MAX_CHARS {
        return None;
    }
    let ansi = c.bytes(ansi_len)?;
    let mut path: String = ansi.iter().take_while(|&&b| b != 0).map(|&b| char::from(b)).collect();
    c.skip(2 + 2 + 16 + 4)?; // endServer, versionNumber, reserved1, reserved2
    let unicode_size = c.u32()?;
    if unicode_size > 0 {
        let bytes = usize::try_from(c.u32()?).ok()?;
        c.skip(2)?; // usKeyValue
        path = c.utf16(bytes / 2)?;
    }
    Some(format!("{}{path}", "..\\".repeat(parents.min(64))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hs(s: &str) -> Vec<u8> {
        let mut v = ((s.encode_utf16().count() + 1) as u32).to_le_bytes().to_vec();
        v.extend(s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        v
    }

    /// An HLink record's data, as Excel writes one: `url` through a URL moniker, `file`
    /// through a file moniker, and a location.
    fn hlink_data(range: [u16; 4], url: Option<&str>, file: Option<(u16, &str)>, location: Option<&str>) -> Vec<u8> {
        let mut v: Vec<u8> = range.iter().flat_map(|x| x.to_le_bytes()).collect();
        v.extend([0xD0, 0xC9, 0xEA, 0x79, 0xF9, 0xBA, 0xCE, 0x11, 0x8C, 0x82, 0x00, 0xAA, 0x00, 0x4B, 0xA9, 0x0B]);
        v.extend(2u32.to_le_bytes());
        let mut flags = 0u32;
        if url.is_some() || file.is_some() {
            flags |= HAS_MONIKER | 0x02;
        }
        if location.is_some() {
            flags |= HAS_LOCATION;
        }
        v.extend(flags.to_le_bytes());
        if let Some(url) = url {
            v.extend(URL_MONIKER);
            let units: Vec<u8> = url.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            v.extend((units.len() as u32).to_le_bytes());
            v.extend(units);
        }
        if let Some((parents, path)) = file {
            v.extend(FILE_MONIKER);
            v.extend(parents.to_le_bytes());
            v.extend((path.len() as u32 + 1).to_le_bytes());
            v.extend(path.as_bytes());
            v.push(0);
            v.extend([0xFF, 0xFF, 0xAD, 0xDE]);
            v.extend([0u8; 20]);
            v.extend(0u32.to_le_bytes());
        }
        if let Some(loc) = location {
            v.extend(hs(loc));
        }
        v
    }

    #[test]
    fn reads_urls_files_and_locations() {
        let (r, l) = hlink(&hlink_data([0, 0, 1, 1], Some("https://example.com/a"), None, None)).unwrap();
        assert_eq!(r, RangeRef::parse("B1").unwrap());
        assert_eq!((l.target.as_str(), l.external), ("https://example.com/a", true));
        let (_, l) = hlink(&hlink_data([0, 1, 0, 0], None, Some((1, "docs\\b.xls")), Some("Sheet2!A1"))).unwrap();
        assert_eq!(l.target, "..\\docs\\b.xls#Sheet2!A1");
        let (_, l) = hlink(&hlink_data([0, 0, 0, 0], None, None, Some("Data!C3"))).unwrap();
        assert_eq!((l.target.as_str(), l.external), ("Data!C3", false));
        assert!(hlink(&hlink_data([0, 0, 0, 0], None, None, None)).is_none());
        // Truncated and reversed ranges are refused, not read past their end.
        assert!(hlink(&hlink_data([0, 0, 1, 1], Some("https://e.com"), None, None)[..40]).is_none());
        assert!(hlink(&hlink_data([3, 1, 0, 0], Some("https://e.com"), None, None)).is_none());
    }

    #[test]
    fn reads_tooltips() {
        let mut d = 0x0800u16.to_le_bytes().to_vec();
        d.extend([0u16, 0, 1, 1].iter().flat_map(|x| x.to_le_bytes()));
        d.extend("Tip".encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        assert_eq!(tooltip(&d), Some((RangeRef::parse("B1").unwrap(), "Tip".into())));
    }
}
