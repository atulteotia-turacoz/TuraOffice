//! Small text helpers shared by the importers and the styles.

/// Cut `s` to at most `max` bytes, on a character boundary.
pub(crate) fn cut(s: &mut String, max: usize) {
    if s.len() > max {
        let mut at = max;
        while at > 0 && !s.is_char_boundary(at) {
            at -= 1;
        }
        s.truncate(at);
    }
}

/// Spaces and line breaks run together into single spaces, trimmed.
pub(crate) fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A name as (family, given): `Rivera, Alex B.` → (`Rivera`, `Alex B.`); `Alex B. Rivera` →
/// (`Rivera`, `Alex B.`); a corporate author (`World Health Organization,`) whole, no given name.
pub(crate) fn split_name(name: &str) -> (String, String) {
    let n = name.trim();
    if let Some(corp) = n.strip_suffix(',') {
        return (corp.trim().to_string(), String::new());
    }
    match n.split_once(',') {
        Some((last, first)) => (last.trim().to_string(), first.trim().to_string()),
        None => match n.rsplit_once(' ') {
            // Three or more words with no comma read as an organisation, as EndNote reads them.
            Some(_) if n.split_whitespace().count() > 3 => (n.to_string(), String::new()),
            Some((first, last)) => (last.trim().to_string(), first.trim().to_string()),
            None => (n.to_string(), String::new()),
        },
    }
}

/// `Given Names` → initials: `Alex Bo` → `AB` (`dots`: `A. B.`). Hyphenated names keep their
/// hyphen (`Jean-Paul` → `J-P`). Initials already written (`A.B.`, `AB` in MEDLINE form) are read.
pub(crate) fn initials(given: &str, dots: bool) -> String {
    let mut out = Vec::new();
    for word in given.split(|c: char| c.is_whitespace() || c == '.').filter(|w| !w.is_empty()) {
        // `AB` with no lower case: initials already.
        if word.chars().count() <= 3 && word.chars().all(|c| c.is_uppercase()) && !word.contains('-') {
            out.extend(word.chars().map(|c| c.to_string()));
            continue;
        }
        let parts: Vec<String> = word.split('-').filter_map(|p| p.chars().next()).map(|c| c.to_uppercase().to_string()).collect();
        if !parts.is_empty() {
            out.push(parts.join("-"));
        }
    }
    if dots { out.iter().map(|i| format!("{i}.")).collect::<Vec<_>>().join(" ") } else { out.concat() }
}

/// A page range with an en dash (`12-19` → `12–19`) or a hyphen (`dash` false).
pub(crate) fn page_range(pages: &str, dash: bool) -> String {
    let p = pages.trim().replace("--", "-");
    if dash { p.replace('-', "\u{2013}") } else { p.replace('\u{2013}', "-") }
}

/// The year in a date string: the first run of four digits.
pub(crate) fn year_of(s: &str) -> String {
    let b = s.as_bytes();
    (0..b.len().saturating_sub(3))
        .find(|&i| {
            (i == 0 || !b.get(i - 1).is_some_and(u8::is_ascii_digit))
                && b.get(i..i + 4).is_some_and(|w| w.iter().all(u8::is_ascii_digit))
                && !b.get(i + 4).is_some_and(u8::is_ascii_digit)
        })
        .and_then(|i| s.get(i..i + 4))
        .unwrap_or("")
        .to_string()
}

/// A DOI without its resolver or prefix (`https://doi.org/10.1/x`, `doi:10.1/x` → `10.1/x`).
pub(crate) fn bare_doi(s: &str) -> String {
    let t = s.trim();
    let t = t.split_whitespace().next().unwrap_or("");
    let lower = t.to_ascii_lowercase();
    for p in ["https://doi.org/", "http://doi.org/", "https://dx.doi.org/", "http://dx.doi.org/", "doi:"] {
        if lower.starts_with(p) {
            return t.get(p.len()..).unwrap_or("").trim().to_string();
        }
    }
    if t.starts_with("10.") { t.to_string() } else { String::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_initials() {
        assert_eq!(split_name("Rivera, Alex B."), ("Rivera".into(), "Alex B.".into()));
        assert_eq!(split_name("Alex B. Rivera"), ("Rivera".into(), "Alex B.".into()));
        assert_eq!(split_name("World Health Organization,"), ("World Health Organization".into(), String::new()));
        assert_eq!(initials("Alex Bo", false), "AB");
        assert_eq!(initials("Alex B.", true), "A. B.");
        assert_eq!(initials("JA", false), "JA");
        assert_eq!(initials("Jean-Paul", false), "J-P");
        assert_eq!(year_of("2020 Jan 15"), "2020");
        assert_eq!(year_of("12345"), "");
        assert_eq!(bare_doi("https://doi.org/10.1000/xyz"), "10.1000/xyz");
        assert_eq!(bare_doi("10.1/a [doi]"), "10.1/a");
        let mut s = "héllo".to_string();
        cut(&mut s, 2);
        assert_eq!(s, "h");
    }
}
