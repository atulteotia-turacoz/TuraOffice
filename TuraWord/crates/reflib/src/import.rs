//! Reading reference files: EndNote XML, RIS, PubMed/MEDLINE (`.nbib`) and BibTeX, told apart by
//! their content (or the format named), each written from the format's public description.

use crate::enxml::type_number;
use crate::text::{bare_doi, split_name, squash, year_of};
use crate::{MAX_LIST, MAX_RECORDS, Record};

/// Largest file read.
pub const MAX_FILE: usize = 64 << 20;

/// The file extensions of the formats read, for a file chooser.
pub const EXTENSIONS: &[&str] = &["xml", "ris", "txt", "nbib", "bib"];

/// A reference file format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    EndNoteXml,
    Ris,
    Medline,
    Bibtex,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::EndNoteXml => "xml",
            Format::Ris => "ris",
            Format::Medline => "nbib",
            Format::Bibtex => "bib",
        }
    }

    /// A format by its short name or file extension (`xml`, `ris`, `txt`, `nbib`, `medline`, `bib`).
    pub fn from_name(s: &str) -> Option<Format> {
        match s.trim().trim_start_matches('.').to_ascii_lowercase().as_str() {
            "xml" | "endnote" | "endnotexml" => Some(Format::EndNoteXml),
            "ris" => Some(Format::Ris),
            "nbib" | "medline" | "pubmed" => Some(Format::Medline),
            "bib" | "bibtex" => Some(Format::Bibtex),
            _ => None,
        }
    }

    /// The format of a file's text, by what it starts with.
    pub fn sniff(text: &str) -> Option<Format> {
        let t = text.trim_start_matches('\u{feff}').trim_start();
        if t.starts_with('<') {
            return Some(Format::EndNoteXml);
        }
        if t.starts_with('@') || t.starts_with('%') && t.contains("\n@") {
            return Some(Format::Bibtex);
        }
        let first = t.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        if first.starts_with("TY  -") {
            return Some(Format::Ris);
        }
        if first.starts_with("PMID-")
            || (first.len() >= 6 && first.as_bytes().get(4) == Some(&b'-') && first.starts_with(|c: char| c.is_ascii_uppercase()))
        {
            return Some(Format::Medline);
        }
        None
    }
}

/// Read `bytes` as `format` (or the format its content shows). Returns the records and the
/// format read.
pub fn read(bytes: &[u8], format: Option<Format>) -> Result<(Vec<Record>, Format), String> {
    if bytes.len() > MAX_FILE {
        return Err(format!("the file is larger than {} MB", MAX_FILE >> 20));
    }
    let text = String::from_utf8_lossy(bytes);
    let format = match format.or_else(|| Format::sniff(&text)) {
        Some(f) => f,
        None => return Err("not a reference file TuraWord reads (EndNote XML, RIS, PubMed/MEDLINE or BibTeX)".into()),
    };
    let records = match format {
        Format::EndNoteXml => crate::enxml::parse(bytes)?,
        Format::Ris => ris(&text),
        Format::Medline => medline(&text),
        Format::Bibtex => bibtex(&text),
    };
    Ok((records, format))
}

fn push_limited(v: &mut Vec<String>, s: &str) {
    let s = squash(s);
    if !s.is_empty() && v.len() < MAX_LIST {
        v.push(s);
    }
}

fn set_if_empty(field: &mut String, v: &str) {
    if field.is_empty() {
        *field = squash(v);
    }
}

/// RIS type codes to EndNote's type names.
fn ris_type(code: &str) -> &'static str {
    match code.trim() {
        "JOUR" | "JFULL" | "ABST" | "INPR" => "Journal Article",
        "EJOUR" => "Electronic Article",
        "BOOK" | "EBOOK" => "Book",
        "EDBOOK" => "Edited Book",
        "CHAP" | "ECHAP" => "Book Section",
        "CONF" => "Conference Proceedings",
        "CPAPER" => "Conference Paper",
        "RPRT" => "Report",
        "THES" => "Thesis",
        "ELEC" | "WEB" => "Web Page",
        "MGZN" => "Magazine Article",
        "NEWS" => "Newspaper Article",
        "PAT" => "Patent",
        "DATA" => "Dataset",
        "GOVDOC" => "Government Document",
        "MANSCPT" | "UNPB" => "Manuscript",
        _ => "Generic",
    }
}

fn finish(mut r: Record, out: &mut Vec<Record>) {
    if out.len() >= MAX_RECORDS {
        return;
    }
    if r.ref_type.is_empty() {
        r.ref_type = if r.journal.is_empty() { "Generic".into() } else { "Journal Article".into() };
    }
    r.ref_type_num = type_number(&r.ref_type);
    r.bound();
    if !r.title.is_empty() || !r.authors.is_empty() {
        out.push(r);
    }
}

/// RIS: one `XX  - value` line per field, `TY` to `ER` per record.
pub fn ris(text: &str) -> Vec<Record> {
    let mut out = Vec::new();
    let mut cur: Option<Record> = None;
    let (mut sp, mut ep) = (String::new(), String::new());
    let mut last_tag = String::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let tagged = line.len() >= 5
            && line.get(2..5) == Some("  -")
            && line.get(..2).is_some_and(|t| t.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
        if !tagged {
            // A continuation of the field before (long abstracts wrap).
            if let Some(r) = cur.as_mut()
                && !line.trim().is_empty()
                && matches!(last_tag.as_str(), "AB" | "N2" | "TI" | "T1")
            {
                let f = if last_tag.starts_with('T') { &mut r.title } else { &mut r.abstract_text };
                f.push(' ');
                f.push_str(line.trim());
            }
            continue;
        }
        let tag = line.get(..2).unwrap_or("");
        let v = line.get(5..).unwrap_or("").trim();
        last_tag = tag.to_string();
        if tag == "TY" {
            if let Some(r) = cur.take() {
                finish(r, &mut out);
            }
            cur = Some(Record { ref_type: ris_type(v).into(), ..Default::default() });
            (sp, ep) = (String::new(), String::new());
            continue;
        }
        let Some(r) = cur.as_mut() else { continue };
        match tag {
            "AU" | "A1" => push_limited(&mut r.authors, v),
            "A2" | "ED" | "A3" => push_limited(&mut r.editors, v),
            "TI" | "T1" => set_if_empty(&mut r.title, v),
            "JF" | "T2" | "BT" => set_if_empty(&mut r.journal, v),
            "JO" | "JA" | "J2" | "J1" => {
                set_if_empty(&mut r.journal_abbr, v);
            }
            "PY" | "Y1" | "DA" => {
                let y = year_of(v);
                if r.year.is_empty() && !y.is_empty() {
                    r.year = y;
                }
                // `2020/01/15/` or `2020/Jan`: the rest of the date.
                if r.date.is_empty() {
                    let rest: Vec<&str> = v.split('/').skip(1).filter(|p| !p.trim().is_empty()).collect();
                    r.date = rest.join(" ");
                }
            }
            "VL" => set_if_empty(&mut r.volume, v),
            "IS" | "CP" => set_if_empty(&mut r.issue, v),
            "SP" => sp = v.to_string(),
            "EP" => ep = v.to_string(),
            "ET" => set_if_empty(&mut r.edition, v),
            "PB" => set_if_empty(&mut r.publisher, v),
            "CY" | "PP" => set_if_empty(&mut r.place, v),
            "SN" => set_if_empty(&mut r.isbn, v),
            "DO" => set_if_empty(&mut r.doi, &bare_doi(v)),
            "UR" | "L1" | "L2" => push_limited(&mut r.urls, v),
            "KW" => push_limited(&mut r.keywords, v),
            "AB" | "N2" => set_if_empty(&mut r.abstract_text, v),
            "AN" => set_if_empty(&mut r.accession, v),
            "LA" => set_if_empty(&mut r.language, v),
            "LB" => set_if_empty(&mut r.label, v),
            "ID" => {
                if let Ok(n) = v.parse() {
                    r.rec_number = n;
                }
            }
            "ER" => {
                if let Some(mut r) = cur.take() {
                    r.pages = join_pages(&sp, &ep);
                    finish(r, &mut out);
                }
                continue;
            }
            _ => {}
        }
        if let Some(r) = cur.as_mut() {
            r.pages = join_pages(&sp, &ep);
        }
    }
    if let Some(r) = cur.take() {
        finish(r, &mut out);
    }
    // A journal given only by its abbreviation.
    for r in &mut out {
        if r.journal.is_empty() && !r.journal_abbr.is_empty() {
            r.journal = r.journal_abbr.clone();
        }
    }
    out
}

fn join_pages(sp: &str, ep: &str) -> String {
    match (sp.trim(), ep.trim()) {
        ("", _) => String::new(),
        (s, "") => s.to_string(),
        (s, _) if s.contains('-') => s.to_string(),
        (s, e) => format!("{s}-{e}"),
    }
}

/// PubMed's MEDLINE format (`.nbib`): four-character tags (`PMID- `, `TI  - `), values wrapped
/// onto lines starting with six spaces, a blank line between records.
pub fn medline(text: &str) -> Vec<Record> {
    let mut out = Vec::new();
    let mut fields: Vec<(String, String)> = Vec::new();
    let flush = |fields: &mut Vec<(String, String)>, out: &mut Vec<Record>| {
        if !fields.is_empty() {
            finish(medline_record(fields), out);
            fields.clear();
        }
    };
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            flush(&mut fields, &mut out);
            continue;
        }
        let tagged = line.len() >= 6 && line.get(4..6) == Some("- ") || line.get(4..5) == Some("-") && line.len() == 5;
        if tagged {
            let tag = line.get(..4).unwrap_or("").trim().to_string();
            if tag == "PMID" && fields.iter().any(|(t, _)| t == "PMID") {
                flush(&mut fields, &mut out);
            }
            fields.push((tag, line.get(6..).unwrap_or("").trim().to_string()));
        } else if let Some((_, v)) = fields.last_mut() {
            v.push(' ');
            v.push_str(line.trim());
        }
    }
    flush(&mut fields, &mut out);
    out
}

fn medline_record(fields: &[(String, String)]) -> Record {
    let mut r = Record { ref_type: "Journal Article".into(), ..Default::default() };
    let mut short_authors = Vec::new();
    for (tag, v) in fields {
        match tag.as_str() {
            "PMID" => r.accession = v.clone(),
            "TI" => set_if_empty(&mut r.title, v),
            "BTI" => {
                set_if_empty(&mut r.title, v);
                r.ref_type = "Book".into();
            }
            "AB" => set_if_empty(&mut r.abstract_text, v),
            "FAU" => push_limited(&mut r.authors, v),
            "AU" => push_limited(&mut short_authors, v),
            "CN" => push_limited(&mut r.authors, &format!("{v},")),
            "FED" => push_limited(&mut r.editors, v),
            "DP" => {
                r.year = year_of(v);
                r.date = v.get(r.year.len()..).filter(|_| v.starts_with(&r.year)).unwrap_or("").trim().to_string();
            }
            "TA" => set_if_empty(&mut r.journal_abbr, v),
            "JT" => set_if_empty(&mut r.journal, v),
            "VI" => set_if_empty(&mut r.volume, v),
            "IP" => set_if_empty(&mut r.issue, v),
            "PG" => set_if_empty(&mut r.pages, v),
            "LID" | "AID" if v.ends_with("[doi]") => set_if_empty(&mut r.doi, &bare_doi(v.trim_end_matches("[doi]"))),
            "MH" | "OT" => push_limited(&mut r.keywords, v.trim_start_matches('*')),
            "LA" => set_if_empty(&mut r.language, v),
            "IS" => set_if_empty(&mut r.isbn, v.split_whitespace().next().unwrap_or("")),
            "PB" => set_if_empty(&mut r.publisher, v),
            "PL" => set_if_empty(&mut r.place, v),
            _ => {}
        }
    }
    // `AU` (`Rivera AB`) only when there is no full name list.
    if r.authors.is_empty() {
        r.authors = short_authors
            .into_iter()
            .map(|a| match a.rsplit_once(' ') {
                Some((last, ini)) if ini.chars().all(|c| c.is_uppercase()) => format!("{last}, {ini}"),
                _ => a,
            })
            .collect();
    }
    if !r.accession.is_empty() {
        r.urls.push(format!("https://pubmed.ncbi.nlm.nih.gov/{}/", r.accession));
    }
    r
}

/// BibTeX's LaTeX accents and escapes to Unicode; braces dropped.
fn delatex(s: &str) -> String {
    const ACCENTS: &[(char, &str, &str)] = &[
        ('"', "aeiouyAEIOU", "äëïöüÿÄËÏÖÜ"),
        ('\'', "aeiouyAEIOUcnsz", "áéíóúýÁÉÍÓÚćńśź"),
        ('`', "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        ('^', "aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
        ('~', "anoANO", "ãñõÃÑÕ"),
        ('c', "cCsS", "çÇşŞ"),
        ('v', "csznrCSZNR", "čšžňřČŠŽŇŘ"),
    ];
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' | '}' => {}
            '\\' => {
                let Some(&cmd) = chars.peek() else { break };
                if let Some((_, from, to)) = ACCENTS.iter().find(|(k, _, _)| *k == cmd) {
                    chars.next();
                    while matches!(chars.peek(), Some('{') | Some(' ')) {
                        chars.next();
                    }
                    if let Some(base) = chars.next() {
                        match from.chars().position(|f| f == base) {
                            Some(i) => out.extend(to.chars().nth(i)),
                            None => out.push(base),
                        }
                    }
                } else if matches!(cmd, '&' | '%' | '$' | '#' | '_' | '{' | '}') {
                    chars.next();
                    out.push(cmd);
                } else {
                    // `\ss`, `\o`, `\textit{…}`: the command name goes, its argument stays.
                    let mut name = String::new();
                    while let Some(&n) = chars.peek() {
                        if !n.is_ascii_alphabetic() {
                            break;
                        }
                        name.push(n);
                        chars.next();
                    }
                    match name.as_str() {
                        "ss" => out.push('ß'),
                        "o" => out.push('ø'),
                        "O" => out.push('Ø'),
                        "aa" => out.push('å'),
                        "ae" => out.push('æ'),
                        _ => {}
                    }
                }
            }
            '~' => out.push('\u{a0}'),
            _ => out.push(c),
        }
    }
    squash(&out.replace("---", "\u{2014}").replace("--", "\u{2013}"))
}

/// One BibTeX value: `{…}` (nested braces), `"…"`, a number, or a `@string` name; joined by `#`.
fn bib_value(s: &str, at: &mut usize, strings: &std::collections::HashMap<String, String>) -> String {
    let b = s.as_bytes();
    let mut out = String::new();
    loop {
        while b.get(*at).is_some_and(u8::is_ascii_whitespace) {
            *at += 1;
        }
        match b.get(*at) {
            Some(b'{') => {
                let start = *at + 1;
                let mut depth = 0usize;
                while let Some(&c) = b.get(*at) {
                    match c {
                        b'{' => depth += 1,
                        b'}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    *at += 1;
                }
                out.push_str(s.get(start..*at).unwrap_or(""));
                *at += 1;
            }
            Some(b'"') => {
                let start = *at + 1;
                *at += 1;
                let mut depth = 0usize;
                while let Some(&c) = b.get(*at) {
                    match c {
                        b'{' => depth += 1,
                        b'}' => depth = depth.saturating_sub(1),
                        b'"' if depth == 0 => break,
                        _ => {}
                    }
                    *at += 1;
                }
                out.push_str(s.get(start..*at).unwrap_or(""));
                *at += 1;
            }
            Some(_) => {
                let start = *at;
                while b.get(*at).is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b':' | b'.')) {
                    *at += 1;
                }
                let word = s.get(start..*at).unwrap_or("");
                if word.is_empty() {
                    return out;
                }
                out.push_str(strings.get(&word.to_ascii_lowercase()).map_or(word, String::as_str));
            }
            None => return out,
        }
        while b.get(*at).is_some_and(u8::is_ascii_whitespace) {
            *at += 1;
        }
        if b.get(*at) == Some(&b'#') {
            *at += 1;
        } else {
            return out;
        }
    }
}

/// BibTeX: `@type{key, field = value, …}` entries; `@string` abbreviations are expanded,
/// `@comment` and `@preamble` skipped.
pub fn bibtex(text: &str) -> Vec<Record> {
    let mut out = Vec::new();
    let mut strings: std::collections::HashMap<String, String> = [
        ("jan", "Jan"),
        ("feb", "Feb"),
        ("mar", "Mar"),
        ("apr", "Apr"),
        ("may", "May"),
        ("jun", "Jun"),
        ("jul", "Jul"),
        ("aug", "Aug"),
        ("sep", "Sep"),
        ("oct", "Oct"),
        ("nov", "Nov"),
        ("dec", "Dec"),
    ]
    .into_iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect();
    let b = text.as_bytes();
    let mut at = 0usize;
    while let Some(rel) = text.get(at..).and_then(|t| t.find('@')) {
        at += rel + 1;
        let start = at;
        while b.get(at).is_some_and(u8::is_ascii_alphabetic) {
            at += 1;
        }
        let kind = text.get(start..at).unwrap_or("").to_ascii_lowercase();
        while b.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        if !matches!(b.get(at), Some(b'{') | Some(b'(')) {
            continue;
        }
        at += 1;
        if kind == "comment" || kind == "preamble" {
            continue;
        }
        if kind != "string" {
            // The citation key, up to the first comma.
            match text.get(at..).and_then(|t| t.find(',')) {
                Some(c) => at += c + 1,
                None => break,
            }
        }
        let mut fields: Vec<(String, String)> = Vec::new();
        loop {
            while b.get(at).is_some_and(|c| c.is_ascii_whitespace() || *c == b',') {
                at += 1;
            }
            if matches!(b.get(at), Some(b'}') | Some(b')') | None) {
                at += 1;
                break;
            }
            let ns = at;
            while b.get(at).is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b':' | b'.')) {
                at += 1;
            }
            let name = text.get(ns..at).unwrap_or("").to_ascii_lowercase();
            while b.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }
            if name.is_empty() || b.get(at) != Some(&b'=') {
                // Malformed: skip to the next entry.
                break;
            }
            at += 1;
            let v = bib_value(text, &mut at, &strings);
            if fields.len() < 200 {
                fields.push((name, v));
            }
        }
        if kind == "string" {
            for (k, v) in fields {
                strings.insert(k, v);
            }
            continue;
        }
        finish(bib_record(&kind, &fields), &mut out);
        if out.len() >= MAX_RECORDS {
            break;
        }
    }
    out
}

fn bib_names(v: &str) -> Vec<String> {
    v.split(" and ")
        .map(delatex)
        .filter(|n| !n.is_empty())
        .take(MAX_LIST)
        .map(|n| {
            if n.contains(',') {
                n
            } else {
                let (last, first) = split_name(&n);
                if first.is_empty() { format!("{last},") } else { format!("{last}, {first}") }
            }
        })
        .collect()
}

fn bib_record(kind: &str, fields: &[(String, String)]) -> Record {
    let ty = match kind {
        "article" => "Journal Article",
        "book" => "Book",
        "inbook" | "incollection" => "Book Section",
        "inproceedings" | "conference" => "Conference Paper",
        "proceedings" => "Conference Proceedings",
        "techreport" => "Report",
        "phdthesis" | "mastersthesis" | "thesis" => "Thesis",
        "online" | "electronic" | "www" => "Web Page",
        "patent" => "Patent",
        "unpublished" => "Manuscript",
        _ => "Generic",
    };
    let mut r = Record { ref_type: ty.into(), ..Default::default() };
    for (k, v) in fields {
        let t = delatex(v);
        match k.as_str() {
            "author" => r.authors = bib_names(v),
            "editor" => r.editors = bib_names(v),
            "title" => r.title = t,
            "journal" | "journaltitle" | "booktitle" => set_if_empty(&mut r.journal, &t),
            "shortjournal" => r.journal_abbr = t,
            "year" => r.year = year_of(&t),
            "date" => {
                set_if_empty(&mut r.year, &year_of(&t));
            }
            "month" => r.date = t,
            "volume" => r.volume = t,
            "number" | "issue" => r.issue = t,
            "pages" => r.pages = t.replace('\u{2013}', "-"),
            "edition" => r.edition = t,
            "publisher" | "school" | "institution" | "organization" => set_if_empty(&mut r.publisher, &t),
            "address" | "location" => r.place = t,
            "isbn" | "issn" => set_if_empty(&mut r.isbn, &t),
            "doi" => r.doi = bare_doi(&t).chars().next().map_or(t.clone(), |_| bare_doi(&t)),
            "url" => push_limited(&mut r.urls, &t),
            "keywords" => {
                for kw in t.split([',', ';']) {
                    push_limited(&mut r.keywords, kw);
                }
            }
            "abstract" => r.abstract_text = t,
            "pmid" => r.accession = t,
            "language" => r.language = t,
            _ => {}
        }
    }
    r
}
