//! Typed citations waiting to be formatted ("temporary citations", in EndNote's terms):
//! `{Author, Year #RecNum}` between the citation delimiters, as EndNote's documentation
//! describes them:
//!
//! - `{Jones, 1987 #84}`: author, year and record number; `{Schwartz, 1990}` without a number
//!   is matched by author and year.
//! - `{see \Jones, 1987 #84}`: a prefix before a backslash; `{Smith, 1995 #98 p. 293}`: a suffix
//!   after the number.
//! - `{Jones, 1987 #84@23}`: cited pages; `{Hesse, 2003 #95@@author-year}`: shown as Author
//!   (Year); `{Smith, 1995 #98@@hidden}`: in the bibliography only.
//! - `{, 2011 #2309}`: without the author; `{Wyatt, #38}`: without the year; `{#95@53}`: neither.
//! - Several references in one citation are separated by semicolons.

use crate::field::CiteItem;

/// One reference of a typed citation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TempItem {
    pub prefix: String,
    pub author: String,
    pub year: String,
    pub rec_number: Option<u32>,
    pub pages: String,
    pub suffix: String,
    pub exclude_author: bool,
    pub exclude_year: bool,
    pub author_year: bool,
    pub hidden: bool,
}

/// Longest text between delimiters read as a citation.
const MAX_INNER: usize = 4096;

/// Split at `sep` not preceded by a backquote.
fn split_unescaped(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut prev = '\0';
    for (i, c) in s.char_indices() {
        if c == sep && prev != '`' {
            out.push(s.get(start..i).unwrap_or(""));
            start = i + c.len_utf8();
        }
        prev = c;
    }
    out.push(s.get(start..).unwrap_or(""));
    out
}

fn parse_one(part: &str) -> Option<TempItem> {
    let mut it = TempItem::default();
    let body = match part.split_once('\\') {
        Some((pre, rest)) => {
            it.prefix = pre.to_string();
            rest
        }
        None => part,
    };
    let (who, tail) = match body.split_once('#') {
        Some((w, t)) => (w, Some(t)),
        None => (body, None),
    };
    if let Some(t) = tail {
        let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
        it.rec_number = Some(digits.parse().ok()?);
        let mut rest = t.get(digits.len()..).unwrap_or("");
        if let Some(r) = rest.strip_prefix('@') {
            // Pages up to the next `@` or space, then an option word.
            let end = r.find(['@', ' ']).unwrap_or(r.len());
            it.pages = r.get(..end).unwrap_or("").to_string();
            rest = r.get(end..).unwrap_or("");
            if let Some(opt) = rest.strip_prefix('@') {
                let end = opt.find(' ').unwrap_or(opt.len());
                match opt.get(..end).unwrap_or("").to_ascii_lowercase().as_str() {
                    "author-year" => it.author_year = true,
                    "hidden" => it.hidden = true,
                    _ => return None,
                }
                rest = opt.get(end..).unwrap_or("");
            }
        }
        it.suffix = rest.to_string();
    }
    let fields = split_unescaped(who, ',');
    let has_comma = fields.len() > 1;
    it.author = fields.first().map(|a| a.trim().to_string()).unwrap_or_default();
    it.year = fields.get(1).map(|y| y.trim().to_string()).unwrap_or_default();
    // A suffix after a third comma (`{Smith, 1995, dinosaur, p.293}`).
    if it.suffix.is_empty()
        && let Some(s) = fields.get(3)
    {
        it.suffix = s.to_string();
    }
    if it.author.is_empty() && it.rec_number.is_none() {
        return None;
    }
    if !it.year.is_empty() && !it.year.chars().all(|c| c.is_ascii_digit() || c.is_alphabetic()) {
        return None;
    }
    if tail.is_some() {
        match (it.author.is_empty(), has_comma, it.year.is_empty()) {
            (true, false, _) => (it.exclude_author, it.exclude_year) = (true, true),
            (true, true, _) => it.exclude_author = true,
            (false, true, true) => it.exclude_year = true,
            _ => {}
        }
    }
    Some(it)
}

/// The references of the text between a citation's delimiters, or `None` when it isn't one.
pub fn parse(inner: &str) -> Option<Vec<TempItem>> {
    if inner.len() > MAX_INNER || inner.trim().is_empty() {
        return None;
    }
    split_unescaped(inner, ';').into_iter().map(|p| parse_one(p.trim_start())).collect()
}

/// Typed citations in `text`, between `open` and `close`: (byte range with the delimiters, the
/// references). Text in braces that doesn't read as a citation (no record number and no
/// `Author, Year`) is left alone.
pub fn find(text: &str, open: char, close: char) -> Vec<(std::ops::Range<usize>, Vec<TempItem>)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = text.get(at..).and_then(|t| t.find(open)) {
        let start = at + i;
        let inner_start = start + open.len_utf8();
        let Some(j) = text.get(inner_start..).and_then(|t| t.find(close)) else { break };
        let end = inner_start + j;
        let inner = text.get(inner_start..end).unwrap_or("");
        let looks =
            inner.contains('#') || inner.split(',').nth(1).is_some_and(|y| y.trim().len() == 4 && y.trim().chars().all(|c| c.is_ascii_digit()));
        match parse(inner).filter(|_| looks && !inner.contains(open)) {
            Some(items) => {
                out.push((start..end + close.len_utf8(), items));
                at = end + close.len_utf8();
            }
            None => at = inner_start,
        }
    }
    out
}

/// A citation's reference written as typed text (Convert to Unformatted Citations).
pub fn from_cite(c: &CiteItem) -> TempItem {
    TempItem {
        prefix: c.prefix.clone(),
        author: if c.exclude_author { String::new() } else { c.record.first_author_last() },
        year: if c.exclude_year { String::new() } else { c.record.year.clone() },
        rec_number: Some(c.record.rec_number),
        pages: c.pages.clone(),
        suffix: c.suffix.clone(),
        exclude_author: c.exclude_author,
        exclude_year: c.exclude_year,
        author_year: c.author_year,
        hidden: c.hidden,
    }
}

fn esc(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(c, ',' | ';' | '{' | '}' | '#' | '@' | '\\') {
            out.push('`');
        }
        out.push(c);
    }
    out
}

/// One typed citation for `items`: `{Author, Year #RecNum}`, `{see \Author, Year #RecNum@12}`…
pub fn format(items: &[TempItem], open: char, close: char) -> String {
    let parts: Vec<String> = items
        .iter()
        .map(|it| {
            let mut s = String::new();
            if !it.prefix.is_empty() {
                s.push_str(&esc(&it.prefix));
                s.push('\\');
            }
            let both = it.exclude_author && it.exclude_year;
            if !both {
                s.push_str(&esc(&it.author));
                s.push_str(", ");
                s.push_str(&it.year);
            }
            if let Some(n) = it.rec_number {
                if !both {
                    s.push(' ');
                }
                s.push_str(&format!("#{n}"));
            }
            let opt = if it.author_year {
                "@author-year"
            } else if it.hidden {
                "@hidden"
            } else {
                ""
            };
            if !it.pages.is_empty() || !opt.is_empty() {
                s.push('@');
                s.push_str(&it.pages.replace([' ', '@'], ""));
                s.push_str(opt);
            }
            // A suffix starts with a space, which separates it from the number.
            if !it.suffix.is_empty() {
                if !it.suffix.starts_with(' ') {
                    s.push(' ');
                }
                s.push_str(&esc(&it.suffix));
            }
            s
        })
        .collect();
    format!("{open}{}{close}", parts.join(";"))
}
