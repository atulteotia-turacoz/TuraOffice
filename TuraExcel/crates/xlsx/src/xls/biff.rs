//! BIFF record framing ([MS-XLS] 2.1.4) for the records `craft-xls` does not read: a record
//! iterator over a Workbook stream, the substream of one sheet, and a bounds-checked cursor
//! over one record's data. Nothing indexes by a number from the file.

/// BOF, EOF and Continue record types.
pub(super) const BOF: u16 = 0x0809;
pub(super) const EOF: u16 = 0x000A;
pub(super) const CONTINUE: u16 = 0x003C;
/// The BOF `vers` of BIFF5 and BIFF7 (Excel 5.0 and 95).
pub(super) const BIFF5: u16 = 0x0500;

/// One record: its type, where its header starts in the stream, and its data.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rec<'a> {
    pub id: u16,
    pub pos: usize,
    pub data: &'a [u8],
}

/// The records of `stream` from `pos` on, until the end or a truncated record.
pub(super) fn records(stream: &[u8], pos: usize) -> Records<'_> {
    Records { stream, pos }
}

pub(super) struct Records<'a> {
    stream: &'a [u8],
    pos: usize,
}

impl<'a> Iterator for Records<'a> {
    type Item = Rec<'a>;
    fn next(&mut self) -> Option<Rec<'a>> {
        let pos = self.pos;
        let head = self.stream.get(pos..pos.checked_add(4)?)?;
        let id = u16::from_le_bytes([*head.first()?, *head.get(1)?]);
        let len = usize::from(u16::from_le_bytes([*head.get(2)?, *head.get(3)?]));
        let start = pos + 4;
        let data = self.stream.get(start..start.checked_add(len)?)?;
        self.pos = start + len;
        Some(Rec { id, pos, data })
    }
}

/// The records of the substream that starts with the BOF at `pos`, without its BOF and EOF and
/// without the records of the substreams nested in it (embedded charts). `None` when there is
/// no BOF at `pos`.
pub(super) fn substream(stream: &[u8], pos: usize) -> Option<Vec<Rec<'_>>> {
    let mut it = records(stream, pos);
    if it.next()?.id != BOF {
        return None;
    }
    let mut depth = 0usize;
    let mut out = Vec::new();
    for r in it {
        match r.id {
            BOF => depth += 1,
            EOF if depth == 0 => break,
            EOF => depth -= 1,
            _ if depth == 0 => out.push(r),
            _ => {}
        }
    }
    Some(out)
}

/// A record's data with the data of the Continue records right after it, for the few records
/// read here that may continue (HLink in a long link, a long header text).
pub(super) fn with_continues(recs: &[Rec<'_>], i: usize) -> Vec<u8> {
    let mut data = recs.get(i).map(|r| r.data.to_vec()).unwrap_or_default();
    for r in recs.iter().skip(i + 1).take_while(|r| r.id == CONTINUE) {
        data.extend_from_slice(r.data);
    }
    data
}

/// The BOF `vers` of the first record of a stream.
pub(super) fn version(stream: &[u8]) -> Option<u16> {
    let r = records(stream, 0).next().filter(|r| r.id == BOF)?;
    Cur::new(r.data).u16()
}

/// Reads little-endian values from one record's data; every read past the end is `None`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cur<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cur<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Cur { data, pos: 0 }
    }

    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    pub fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let b = self.data.get(self.pos..self.pos.checked_add(n)?)?;
        self.pos += n;
        Some(b)
    }

    pub fn skip(&mut self, n: usize) -> Option<()> {
        self.bytes(n).map(|_| ())
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.bytes(1).and_then(|b| b.first().copied())
    }

    pub fn u16(&mut self) -> Option<u16> {
        let b = self.bytes(2)?;
        Some(u16::from_le_bytes([*b.first()?, *b.get(1)?]))
    }

    pub fn u32(&mut self) -> Option<u32> {
        let b = self.bytes(4)?;
        Some(u32::from_le_bytes([*b.first()?, *b.get(1)?, *b.get(2)?, *b.get(3)?]))
    }

    pub fn f64(&mut self) -> Option<f64> {
        let b: [u8; 8] = self.bytes(8)?.try_into().ok()?;
        Some(f64::from_le_bytes(b))
    }

    /// `n` UTF-16 code units, decoded leniently.
    pub fn utf16(&mut self, n: usize) -> Option<String> {
        let b = self.bytes(n.checked_mul(2)?)?;
        let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        Some(String::from_utf16_lossy(&units))
    }

    /// `n` characters, compressed (Latin-1, one byte each) or UTF-16.
    pub fn chars(&mut self, n: usize, high: bool) -> Option<String> {
        if high {
            return self.utf16(n);
        }
        Some(self.bytes(n)?.iter().map(|&b| char::from(b)).collect())
    }

    /// XLUnicodeString ([MS-XLS] 2.5.294): a 16-bit count, a flags byte, the characters. Rich
    /// text and phonetic runs are not used by the records read here.
    pub fn xl_string(&mut self) -> Option<String> {
        let n = usize::from(self.u16()?);
        let high = self.u8()? & 1 != 0;
        self.chars(n, high)
    }

    /// ShortXLUnicodeString ([MS-XLS] 2.5.240): an 8-bit count, a flags byte, the characters.
    pub fn short_string(&mut self) -> Option<String> {
        let n = usize::from(self.u8()?);
        let high = self.u8()? & 1 != 0;
        self.chars(n, high)
    }
}

/// A sheet listed in the workbook globals (BoundSheet8, [MS-XLS] 2.4.28).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BoundSheet {
    pub pos: usize,
    pub name: String,
    /// `dt`: 0 worksheet or dialog sheet, 1 macro sheet, 2 chart sheet, 6 VBA module.
    pub kind: u8,
}

/// What the workbook globals say that the sheet records need: the sheets and the palette.
#[derive(Clone, Debug, Default)]
pub(super) struct Globals {
    pub sheets: Vec<BoundSheet>,
    /// Colours 8 to 63 of the Palette record, `0xRRGGBB`; empty for the default palette.
    pub palette: Vec<u32>,
    /// The workbook structure is protected (Protect in the globals).
    pub protected: bool,
    /// The structure protection's password verifier (Password in the globals), 0 for none.
    pub password: u16,
}

/// Reads the BIFF8 workbook globals: from the start of the stream to the first EOF.
pub(super) fn globals(stream: &[u8]) -> Globals {
    let mut g = Globals::default();
    for r in records(stream, 0).skip(1) {
        let mut c = Cur::new(r.data);
        match r.id {
            EOF => break,
            0x0085 => {
                let pos = c.u32().and_then(|p| usize::try_from(p).ok());
                let kind = c.skip(1).and_then(|()| c.u8());
                if let (Some(pos), Some(kind), Some(name)) = (pos, kind, c.short_string()) {
                    g.sheets.push(BoundSheet { pos, name, kind });
                }
            }
            0x0092 => {
                let n = usize::from(c.u16().unwrap_or(0));
                g.palette =
                    (0..n.min(56)).map_while(|_| c.bytes(4).map(|b| (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]))).collect();
            }
            0x0012 => g.protected = c.u16() == Some(1),
            0x0013 => g.password = c.u16().unwrap_or(0),
            _ => {}
        }
    }
    g
}

/// The colour of palette index `icv` ([MS-XLS] 2.5.161 Icv): the built-in eight, then the
/// workbook's palette or the default one. `None` for the system colours.
pub(super) fn palette_color(icv: u16, palette: &[u32]) -> Option<u32> {
    const FIXED: [u32; 8] = [0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF];
    let i = usize::from(icv);
    if let Some(&c) = FIXED.get(i) {
        return Some(c);
    }
    let k = i.checked_sub(8)?;
    if let Some(&c) = palette.get(k) {
        return Some(c);
    }
    craft_xls::DEFAULT_PALETTE.get(i).map(|&c| c & 0x00FF_FFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_reads_stop_at_the_end() {
        let mut c = Cur::new(&[1, 0, 2]);
        assert_eq!(c.u16(), Some(1));
        assert_eq!(c.u16(), None);
        assert_eq!(c.u8(), Some(2));
        assert_eq!(c.u8(), None);
    }

    #[test]
    fn substream_skips_nested_substreams() {
        let rec = |id: u16, data: &[u8]| [&id.to_le_bytes()[..], &(data.len() as u16).to_le_bytes(), data].concat();
        let s = [
            rec(BOF, &[0, 6, 0x10, 0]),
            rec(1, &[]),
            rec(BOF, &[0, 6, 0x20, 0]),
            rec(2, &[]),
            rec(EOF, &[]),
            rec(3, &[]),
            rec(EOF, &[]),
            rec(4, &[]),
        ]
        .concat();
        let ids: Vec<u16> = substream(&s, 0).unwrap().iter().map(|r| r.id).collect();
        assert_eq!(ids, [1, 3]);
        assert!(substream(&s, 4).is_none());
    }

    #[test]
    fn palette_colours() {
        assert_eq!(palette_color(2, &[]), Some(0xFF0000));
        assert_eq!(palette_color(8, &[0x123456]), Some(0x123456));
        assert_eq!(palette_color(0x40, &[]), None);
    }
}
