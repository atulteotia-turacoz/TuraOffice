//! The theme part as its file has it. A save stores it unchanged, or with only those names,
//! colours and fonts replaced that are others now.

use std::collections::BTreeSet;
use std::ops::Range;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use turaexcel_model::{Theme, ThemeSource};

use super::{SLOTS, read_theme};
use crate::drawing::{each_relation, format_scheme};
use crate::xml::esc_attr;

/// Largest theme part kept as it is.
const MAX: usize = 4 * 1024 * 1024;
const DRAWINGML: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

type Edits = Vec<(Range<usize>, String)>;

/// The theme part `bytes` as text, if another program reads it as a theme when it is stored again.
pub(crate) fn sound(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok().filter(|t| t.len() <= MAX && utf8_declared(t) && t.chars().all(legal))?;
    let opts = craft_xml::Options { doctype: craft_xml::Doctype::Reject, ..craft_xml::Options::default().strict() };
    let limits = craft_xml::Limits { max_depth: crate::xml::MAX_DEPTH, max_nodes: crate::xml::MAX_XML_NODES, ..craft_xml::Limits::DEFAULT };
    let root = opts.with_limits(limits).parse(bytes).ok()?;
    let ours = root.local() == "theme" && root.ns_decls().any(|(prefix, ns)| prefix == root.prefix() && ns == DRAWINGML);
    let kid = |e: &craft_xml::El, name: &str| e.child(craft_xml::Local(name)).cloned();
    let elements = kid(&root, "themeElements")?;
    let (colors, fonts) = (kid(&elements, "clrScheme")?, kid(&elements, "fontScheme")?);
    let complete = SLOTS.iter().all(|(slot, _)| kid(&colors, slot).is_some_and(|c| c.elements().next().is_some()))
        && ["majorFont", "minorFont"].iter().all(|f| kid(&fonts, f).is_some_and(|f| kid(&f, "latin").is_some()))
        && kid(&elements, "fmtScheme").is_some();
    (ours && complete && crate::passthrough::undeclared(text, &[]).is_empty()).then_some(text)
}

/// Whether XML can have `c`.
fn legal(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r') || (c >= ' ' && !matches!(c, '\u{fffe}' | '\u{ffff}'))
}

/// Whether the XML declaration, if there is one, says UTF-8.
fn utf8_declared(text: &str) -> bool {
    let text = text.trim_start_matches('\u{feff}');
    let declaration = text.strip_prefix("<?xml").and_then(|t| t.split_once("?>")).map(|(d, _)| d).unwrap_or_default();
    let said = declaration.split_once("encoding").map(|(_, v)| v.trim_start_matches([' ', '\t', '\r', '\n', '=', '"', '\'']));
    said.is_none_or(|v| v.get(..5).is_some_and(|v| v.eq_ignore_ascii_case("utf-8")))
}

/// The relationships the theme `xml` refers to.
pub(crate) fn relations(xml: &str) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    if let Ok(mut root) = craft_xml::parse(xml.as_bytes()) {
        each_relation(&mut root, &mut |id| {
            ids.insert(id.clone());
        });
    }
    ids
}

/// What TuraExcel uses of the theme `xml`.
pub(crate) fn used(xml: &str) -> Option<Theme> {
    let mut theme = read_theme(&crate::xml::parse(xml.as_bytes()).ok()?);
    theme.formats = format_scheme(xml.as_bytes()).map(|(formats, _)| formats.into());
    Some(theme)
}

/// The theme part as `source` has it, with what `theme` says now. `None` when it can't say that,
/// or `source` (which can come from a JSON file) is no theme.
pub(super) fn now(source: &ThemeSource, theme: &Theme) -> Option<String> {
    let xml = sound(source.xml.as_bytes())?;
    let there = |id: &String| {
        source.rels.iter().find(|r| r.id == *id).is_some_and(|r| {
            let part = crate::passthrough::part_key(&r.target);
            crate::passthrough::leads_outside(r) || source.parts.iter().any(|p| crate::passthrough::part_key(&p.name) == part)
        })
    };
    if !relations(xml).iter().all(there) {
        return None;
    }
    let was = used(xml)?;
    // No command changes these.
    let rest = |t: &Theme| {
        let fonts = [&t.major_font_ea, &t.major_font_cs, &t.minor_font_ea, &t.minor_font_cs].map(String::clone);
        (fonts, t.major_font_scripts.clone(), t.minor_font_scripts.clone(), t.formats.clone())
    };
    if rest(&was) != rest(theme) {
        return None;
    }
    let changed = apply(xml, changes(xml, &was, theme)?)?;
    sound(changed.as_bytes()).is_some().then_some(changed)
}

/// Replaces what differs between `was` and `theme` in `xml`, which says `was`.
fn changes(xml: &str, was: &Theme, theme: &Theme) -> Option<Edits> {
    let mut edits = vec![];
    let mut attr = |place: &Place<'_>, key: &str, was: &str, now: &str| {
        if was != now {
            edits.push((place.tag.clone(), with_attr(xml.get(place.tag.clone())?, key, now)?));
        }
        Some(())
    };
    let mut slots = vec![];
    for place in places(xml)? {
        match place.path.as_slice() {
            ["theme"] => attr(&place, "name", &was.name, &theme.name)?,
            ["theme", "themeElements", "clrScheme"] => attr(&place, "name", was.color_scheme_name(), theme.color_scheme_name())?,
            ["theme", "themeElements", "fontScheme"] => attr(&place, "name", was.font_scheme_name(), theme.font_scheme_name())?,
            ["theme", "themeElements", "fontScheme", "majorFont", "latin"] => attr(&place, "typeface", &was.major_font, &theme.major_font)?,
            ["theme", "themeElements", "fontScheme", "minorFont", "latin"] => attr(&place, "typeface", &was.minor_font, &theme.minor_font)?,
            ["theme", "themeElements", "clrScheme", slot] => {
                let Some((_, i)) = SLOTS.iter().find(|(name, _)| name == slot) else { continue };
                let color = theme.colors.get(*i)? & 0xFF_FFFF;
                if was.colors.get(*i) != Some(&color) {
                    slots.push((place.inside, format!("<{}srgbClr val=\"{color:06X}\"/>", place.prefix)));
                }
            }
            _ => {}
        }
    }
    edits.append(&mut slots);
    Some(edits)
}

/// `xml` with a plain fill in place of each of the format scheme's pictures that needs one of the
/// relationships `gone`.
pub(crate) fn without_pictures(xml: &str, gone: &BTreeSet<String>) -> Option<String> {
    let mut edits = vec![];
    for place in places(xml)? {
        if !matches!(place.path.as_slice(), ["theme", "themeElements", "fmtScheme", .., "blipFill"]) {
            continue;
        }
        let whole = place.tag.start..place.end;
        if edits.last().is_some_and(|(last, _): &(Range<usize>, String)| whole.start < last.end) || !refers(xml.get(whole.clone())?, gone) {
            continue;
        }
        let p = place.prefix;
        edits.push((whole, format!("<{p}solidFill><{p}schemeClr val=\"phClr\"/></{p}solidFill>")));
    }
    apply(xml, edits)
}

/// Whether an attribute in `fragment` that has a prefix is one of `ids`.
fn refers(fragment: &str, ids: &BTreeSet<String>) -> bool {
    let mut reader = Reader::from_str(fragment);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                let mut attrs = e.attributes();
                if attrs.with_checks(false).flatten().any(|a| a.key.as_ref().contains(':') && ids.contains(a.value.as_ref())) {
                    return true;
                }
            }
            Ok(Event::Eof) | Err(_) => return false,
            Ok(_) => {}
        }
    }
}

/// An element of the theme part.
struct Place<'a> {
    /// The local names down to it.
    path: Vec<&'a str>,
    /// The prefix of its name, with the colon.
    prefix: &'a str,
    /// Its start tag, what is between its tags, and where it ends.
    tag: Range<usize>,
    inside: Range<usize>,
    end: usize,
}

/// Deepest elements [`places`] tells of: `theme/themeElements/fmtScheme/bgFillStyleLst/blipFill`,
/// and the fill of a line or of an effect's shape below that.
const DEEPEST: usize = 8;

/// The elements of `xml`, in the order they start.
fn places(xml: &str) -> Option<Vec<Place<'_>>> {
    // The reader doesn't count a byte order mark.
    let mark = xml.len() - xml.trim_start_matches('\u{feff}').len();
    let mut reader = Reader::from_str(xml.get(mark..)?);
    let mut all: Vec<Place<'_>> = vec![];
    // The open elements: their names, and their place in `all`.
    let mut open: Vec<(&str, Option<usize>)> = vec![];
    loop {
        let from = usize::try_from(reader.buffer_position()).ok()?.checked_add(mark)?;
        let event = reader.read_event().ok()?;
        let to = usize::try_from(reader.buffer_position()).ok()?.checked_add(mark)?;
        let (opens, name) = match &event {
            Event::Start(e) => (true, name_at(xml, from, e)?),
            Event::Empty(e) => (false, name_at(xml, from, e)?),
            Event::End(_) => {
                if let Some(place) = open.pop()?.1.and_then(|i| all.get_mut(i)) {
                    (place.inside.end, place.end) = (from, to);
                }
                continue;
            }
            Event::Eof => return open.is_empty().then_some(all),
            _ => continue,
        };
        let (prefix, local) = name.split_at(name.find(':').map_or(0, |i| i + 1));
        let place = (open.len() < DEEPEST).then(|| {
            let path = open.iter().map(|(name, _)| *name).chain([local]).collect();
            all.push(Place { path, prefix, tag: from..to, inside: to..to, end: to });
            all.len() - 1
        });
        if opens {
            open.push((local, place));
        }
    }
}

/// The name of the tag `e` at `from`, as `xml` has it.
fn name_at<'a>(xml: &'a str, from: usize, e: &BytesStart<'_>) -> Option<&'a str> {
    let name = xml.get(from..)?.strip_prefix('<')?.get(..e.name().as_ref().len())?;
    (name == e.name().as_ref()).then_some(name)
}

/// The start tag `tag` with the attribute `key` set to `value`.
fn with_attr(tag: &str, key: &str, value: &str) -> Option<String> {
    let blank = |c: char| c.is_ascii_whitespace();
    let new = format!("{key}=\"{}\"", esc_attr(value));
    let mut at = tag.find(|c: char| blank(c) || c == '/' || c == '>')?;
    let last = at;
    loop {
        let rest = tag.get(at..)?;
        at += rest.len() - rest.trim_start().len();
        let rest = tag.get(at..)?;
        if rest.starts_with(['/', '>']) {
            return Some(format!("{} {new}{}", tag.get(..last)?, tag.get(last..)?));
        }
        let (name, after) = rest.split_once('=')?;
        let after = after.trim_start();
        let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let close = after.get(1..)?.find(quote)?;
        let end = tag.len() - after.len() + close + 2;
        if name.trim_end() == key {
            return Some(format!("{}{new}{}", tag.get(..at)?, tag.get(end..)?));
        }
        at = end;
    }
}

/// Makes `edits`, which don't overlap, in `xml`.
fn apply(xml: &str, mut edits: Edits) -> Option<String> {
    edits.sort_by_key(|(range, _)| range.start);
    let (mut out, mut at) = (String::with_capacity(xml.len()), 0);
    for (range, new) in edits {
        out.push_str(xml.get(at..range.start)?);
        out.push_str(&new);
        at = range.end;
    }
    out.push_str(xml.get(at..)?);
    Some(out)
}
