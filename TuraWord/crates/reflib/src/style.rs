//! Citation and bibliography styles for medical and scientific writing, written from the
//! published style manuals' rules in our own words: Vancouver (ICMJE), AMA 11th edition, NLM
//! (Citing Medicine), APA 7th edition, Harvard, Chicago 17th author-date, Nature, and two plain
//! numbered styles (superscript and bracketed).

use crate::Record;
use crate::text::{initials, page_range, split_name};

/// How a style cites in the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Numbers in order of first citation, inside `open`/`close`.
    Numbered { open: &'static str, close: &'static str },
    /// Superscript numbers in order of first citation.
    Superscript,
    /// Author and year in parentheses; the bibliography sorted by author.
    AuthorDate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Id {
    Vancouver,
    Ama,
    Nlm,
    Apa,
    Harvard,
    Chicago,
    Nature,
    Superscript,
    Brackets,
}

/// A style.
#[derive(Debug)]
pub struct Style {
    pub name: &'static str,
    pub kind: Kind,
    /// Other names a document or a user may give it (lowercase, letters and digits only).
    aliases: &'static [&'static str],
    id: Id,
}

impl Style {
    pub fn numbered(&self) -> bool {
        !matches!(self.kind, Kind::AuthorDate)
    }
    pub fn superscript(&self) -> bool {
        self.kind == Kind::Superscript
    }
    /// The bibliography entry's label: `1.`, `[1]`, or nothing for author-date styles.
    pub fn label(&self, n: usize) -> String {
        match (self.kind, self.id) {
            (Kind::AuthorDate, _) => String::new(),
            (_, Id::Brackets) => format!("[{n}]"),
            _ => format!("{n}."),
        }
    }
}

pub static STYLES: [Style; 9] = [
    Style { name: "Vancouver", kind: Kind::Numbered { open: "(", close: ")" }, aliases: &["vancouver", "icmje"], id: Id::Vancouver },
    Style { name: "AMA 11th", kind: Kind::Superscript, aliases: &["ama", "jama", "american medical"], id: Id::Ama },
    Style { name: "NLM", kind: Kind::Numbered { open: "(", close: ")" }, aliases: &["nlm", "citing medicine", "pubmed"], id: Id::Nlm },
    Style { name: "APA 7th", kind: Kind::AuthorDate, aliases: &["apa"], id: Id::Apa },
    Style { name: "Harvard", kind: Kind::AuthorDate, aliases: &["harvard", "citethemright"], id: Id::Harvard },
    Style { name: "Chicago 17th Author-Date", kind: Kind::AuthorDate, aliases: &["chicago"], id: Id::Chicago },
    Style { name: "Nature", kind: Kind::Superscript, aliases: &["nature"], id: Id::Nature },
    Style {
        name: "Numbered (superscript)",
        kind: Kind::Superscript,
        aliases: &["numberedsuperscript", "superscript", "numbered"],
        id: Id::Superscript,
    },
    Style {
        name: "Numbered [brackets]",
        kind: Kind::Numbered { open: "[", close: "]" },
        aliases: &["numberedbrackets", "brackets", "ieee"],
        id: Id::Brackets,
    },
];

/// A style by name: ours in any case, or a name a document gives (`Vancouver.ens`, `JAMA`,
/// `APA 7th`), by the longest alias its letters start with.
pub fn find(name: &str) -> Option<&'static Style> {
    if let Some(s) = STYLES.iter().find(|s| s.name.eq_ignore_ascii_case(name.trim())) {
        return Some(s);
    }
    let key: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
    STYLES
        .iter()
        .flat_map(|s| s.aliases.iter().map(move |a| (s, a.replace(' ', ""))))
        .filter(|(_, a)| key.starts_with(a.as_str()))
        .max_by_key(|(_, a)| a.len())
        .map(|(s, _)| s)
}

/// The default style.
pub fn default_style() -> &'static Style {
    &STYLES[0]
}

/// A piece of formatted text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seg {
    pub text: String,
    pub italic: bool,
    pub bold: bool,
}

/// Formatted text being built.
#[derive(Default)]
struct Out(Vec<Seg>);

impl Out {
    fn push(&mut self, t: &str, italic: bool, bold: bool) {
        if t.is_empty() {
            return;
        }
        match self.0.last_mut() {
            Some(l) if l.italic == italic && l.bold == bold => l.text.push_str(t),
            _ => self.0.push(Seg { text: t.to_string(), italic, bold }),
        }
    }
    fn t(&mut self, t: &str) {
        self.push(t, false, false);
    }
    fn i(&mut self, t: &str) {
        self.push(t, true, false);
    }
    fn b(&mut self, t: &str) {
        self.push(t, false, true);
    }
    /// A full stop, unless the text already ends with one (or `?`/`!`).
    fn stop(&mut self) {
        let ends = self.0.last().and_then(|l| l.text.trim_end().chars().last());
        if !matches!(ends, Some('.' | '?' | '!')) {
            self.t(".");
        }
    }
    fn text(&self) -> String {
        self.0.iter().map(|s| s.text.as_str()).collect()
    }
}

/// `Rivera AB`: family name, initials run together (the medical styles).
fn medical_name(n: &str) -> String {
    let (last, first) = split_name(n);
    if first.is_empty() { last } else { format!("{last} {}", initials(&first, false)) }
}

/// The medical styles' author list: `max` names, past it the first `keep` and `et al`.
fn medical_names(names: &[String], max: usize, keep: usize) -> String {
    let shown: Vec<String> =
        if names.len() > max { names.iter().take(keep).map(|n| medical_name(n)).collect() } else { names.iter().map(|n| medical_name(n)).collect() };
    let mut s = shown.join(", ");
    if names.len() > max {
        s.push_str(", et al");
    }
    s
}

/// `Rivera, A. B.` (APA, Nature), or `Rivera, A.B.` (Harvard, `compact`).
fn initials_name(n: &str, compact: bool) -> String {
    let (last, first) = split_name(n);
    if first.is_empty() {
        return last;
    }
    let ini = initials(&first, true);
    format!("{last}, {}", if compact { ini.replace(' ', "") } else { ini })
}

fn apa_names(names: &[String]) -> String {
    let n: Vec<String> = names.iter().map(|a| initials_name(a, false)).collect();
    match n.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a}, & {b}"),
        _ if n.len() > 20 => format!("{}, . . . {}", n.get(..19).unwrap_or(&[]).join(", "), n.last().cloned().unwrap_or_default()),
        [init @ .., z] => format!("{}, & {z}", init.join(", ")),
    }
}

fn harvard_names(names: &[String]) -> String {
    let n: Vec<String> = names.iter().map(|a| initials_name(a, true)).collect();
    match n.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., z] => format!("{} and {z}", init.join(", ")),
    }
}

/// Chicago: the first name inverted (`Rivera, Alex B.`), the others in order (`Chris Mei`).
fn chicago_names(names: &[String]) -> String {
    let n: Vec<String> = names
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let (last, first) = split_name(a);
            match (i, first.is_empty()) {
                (_, true) => last,
                (0, false) => format!("{last}, {first}"),
                _ => format!("{first} {last}"),
            }
        })
        .collect();
    let n: Vec<String> = if n.len() > 10 { n.into_iter().take(7).chain(std::iter::once("et al".to_string())).collect() } else { n };
    match n.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a}, and {b}"),
        [.., z] if z == "et al" => format!("{}, et al", n.get(..n.len() - 1).unwrap_or(&[]).join(", ")),
        [init @ .., z] => format!("{}, and {z}", init.join(", ")),
    }
}

fn nature_names(names: &[String]) -> String {
    if names.len() > 5 {
        return format!("{} et al", initials_name(names.first().map_or("", String::as_str), false));
    }
    let n: Vec<String> = names.iter().map(|a| initials_name(a, false)).collect();
    match n.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., z] => format!("{} & {z}", init.join(", ")),
    }
}

fn is_article(r: &Record) -> bool {
    matches!(r.ref_type.as_str(), "Journal Article" | "Electronic Article" | "Magazine Article" | "Newspaper Article")
        || (r.ref_type.is_empty() && !r.journal.is_empty())
}

fn is_book(r: &Record) -> bool {
    matches!(r.ref_type.as_str(), "Book" | "Edited Book" | "Report" | "Thesis")
}

fn is_chapter(r: &Record) -> bool {
    matches!(r.ref_type.as_str(), "Book Section" | "Conference Paper")
}

fn journal_short(r: &Record) -> &str {
    if r.journal_abbr.is_empty() { &r.journal } else { &r.journal_abbr }
}

fn url_of(r: &Record) -> &str {
    r.urls.first().map_or("", String::as_str)
}

fn month_of(r: &Record) -> String {
    r.date.split_whitespace().next().filter(|m| m.chars().all(char::is_alphabetic)).map(|m| m.chars().take(3).collect()).unwrap_or_default()
}

fn editors_note(r: &Record, medical: bool) -> String {
    if r.editors.is_empty() {
        return String::new();
    }
    let names =
        if medical { medical_names(&r.editors, 6, 6) } else { r.editors.iter().map(|e| initials_name(e, false)).collect::<Vec<_>>().join(", ") };
    let word = if r.editors.len() > 1 { "editors" } else { "editor" };
    format!("{names}, {word}")
}

/// The medical numbered styles (Vancouver, NLM, AMA, and the plain numbered ones).
fn medical(r: &Record, id: Id, o: &mut Out) {
    let names = match id {
        Id::Ama => medical_names(&r.authors, 6, 3),
        Id::Nlm => medical_names(&r.authors, 25, 25),
        _ => medical_names(&r.authors, 6, 6),
    };
    if !names.is_empty() {
        o.t(&names);
        o.stop();
        o.t(" ");
    }
    let italic_title = id == Id::Ama && is_book(r);
    if italic_title {
        o.i(&r.title)
    } else {
        o.t(&r.title)
    }
    o.stop();
    if is_article(r) {
        o.t(" ");
        let j = journal_short(r).replace('.', "");
        if id == Id::Ama {
            o.i(&j)
        } else {
            o.t(&j)
        }
        o.t(". ");
        o.t(&r.year);
        let month = month_of(r);
        if id == Id::Nlm && !month.is_empty() {
            o.t(&format!(" {month}"));
        }
        if !r.volume.is_empty() {
            o.t(&format!(";{}", r.volume));
        }
        if !r.issue.is_empty() {
            o.t(&format!("({})", r.issue));
        }
        if !r.pages.is_empty() {
            o.t(&format!(":{}", page_range(&r.pages, false)));
        }
        o.t(".");
    } else if is_chapter(r) {
        o.t(" In: ");
        let eds = editors_note(r, true);
        if !eds.is_empty() {
            o.t(&eds);
            o.t(". ");
        }
        o.t(&r.journal);
        o.stop();
        imprint_medical(r, o);
        if !r.pages.is_empty() {
            o.t(&format!(" p. {}.", page_range(&r.pages, false)));
        }
    } else if is_book(r) {
        if !r.edition.is_empty() {
            o.t(&format!(" {} ed.", r.edition.trim_end_matches('.')));
        }
        imprint_medical(r, o);
    } else {
        if !r.journal.is_empty() {
            o.t(" ");
            o.t(&r.journal);
            o.stop();
        }
        if !r.year.is_empty() {
            o.t(&format!(" {}.", r.year));
        }
        if !url_of(r).is_empty() && r.doi.is_empty() {
            o.t(&format!(" Available from: {}", url_of(r)));
        }
    }
    if !r.doi.is_empty() {
        match id {
            Id::Ama => o.t(&format!(" doi:{}", r.doi)),
            Id::Nlm | Id::Vancouver => o.t(&format!(" doi: {}", r.doi)),
            _ => {}
        }
    }
}

fn imprint_medical(r: &Record, o: &mut Out) {
    let mut s = String::new();
    if !r.place.is_empty() {
        s.push_str(&r.place);
        s.push_str(": ");
    }
    s.push_str(&r.publisher);
    if !r.year.is_empty() {
        if !s.is_empty() {
            s.push_str("; ");
        }
        s.push_str(&r.year);
    }
    if !s.is_empty() {
        o.t(&format!(" {s}."));
    }
}

fn doi_url(r: &Record) -> String {
    if r.doi.is_empty() { url_of(r).to_string() } else { format!("https://doi.org/{}", r.doi) }
}

fn apa(r: &Record, o: &mut Out) {
    let names = apa_names(&r.authors);
    if !names.is_empty() {
        o.t(&names);
        o.t(" ");
    }
    o.t(&format!("({}). ", if r.year.is_empty() { "n.d." } else { r.year.as_str() }));
    if is_article(r) {
        o.t(&r.title);
        o.stop();
        o.t(" ");
        o.i(&r.journal);
        if !r.volume.is_empty() {
            o.t(", ");
            o.i(&r.volume);
        }
        if !r.issue.is_empty() {
            o.t(&format!("({})", r.issue));
        }
        if !r.pages.is_empty() {
            o.t(&format!(", {}", page_range(&r.pages, true)));
        }
        o.t(".");
    } else if is_chapter(r) {
        o.t(&r.title);
        o.stop();
        o.t(" In ");
        let eds = r.editors.iter().map(|e| {
            let (l, f) = split_name(e);
            if f.is_empty() { l } else { format!("{} {l}", initials(&f, true)) }
        });
        let eds: Vec<String> = eds.collect();
        if !eds.is_empty() {
            o.t(&format!("{} ({}), ", eds.join(", "), if eds.len() > 1 { "Eds." } else { "Ed." }));
        }
        o.i(&r.journal);
        if !r.pages.is_empty() {
            o.t(&format!(" (pp. {})", page_range(&r.pages, true)));
        }
        o.t(".");
        if !r.publisher.is_empty() {
            o.t(&format!(" {}.", r.publisher));
        }
    } else {
        o.i(&r.title);
        if !r.edition.is_empty() {
            o.t(&format!(" ({} ed.)", r.edition.trim_end_matches('.')));
        }
        o.stop();
        if !r.publisher.is_empty() {
            o.t(&format!(" {}.", r.publisher));
        }
    }
    let link = doi_url(r);
    if !link.is_empty() {
        o.t(&format!(" {link}"));
    }
}

fn harvard(r: &Record, o: &mut Out) {
    let names = harvard_names(&r.authors);
    if !names.is_empty() {
        o.t(&names);
        o.t(" ");
    }
    o.t(&format!("({}) ", if r.year.is_empty() { "no date" } else { r.year.as_str() }));
    if is_article(r) {
        o.t(&format!("\u{2018}{}\u{2019}, ", r.title));
        o.i(&r.journal);
        if !r.volume.is_empty() {
            o.t(&format!(", {}", r.volume));
        }
        if !r.issue.is_empty() {
            o.t(&format!("({})", r.issue));
        }
        if !r.pages.is_empty() {
            o.t(&format!(", pp. {}", page_range(&r.pages, true)));
        }
        o.t(".");
    } else if is_chapter(r) {
        o.t(&format!("\u{2018}{}\u{2019}, in ", r.title));
        let eds = editors_note(r, false);
        if !eds.is_empty() {
            o.t(&format!("{} (ed{}.) ", eds.rsplit_once(',').map_or(eds.as_str(), |(n, _)| n), if r.editors.len() > 1 { "s" } else { "" }));
        }
        o.i(&r.journal);
        o.t(".");
        imprint_harvard(r, o);
        if !r.pages.is_empty() {
            o.t(&format!(" pp. {}.", page_range(&r.pages, true)));
        }
    } else {
        o.i(&r.title);
        o.stop();
        if !r.edition.is_empty() {
            o.t(&format!(" {} edn.", r.edition.trim_end_matches('.')));
        }
        imprint_harvard(r, o);
    }
    if !r.doi.is_empty() {
        o.t(&format!(" Available at: https://doi.org/{}.", r.doi));
    } else if !url_of(r).is_empty() {
        o.t(&format!(" Available at: {}.", url_of(r)));
    }
}

fn imprint_harvard(r: &Record, o: &mut Out) {
    match (r.place.is_empty(), r.publisher.is_empty()) {
        (false, false) => o.t(&format!(" {}: {}.", r.place, r.publisher)),
        (true, false) => o.t(&format!(" {}.", r.publisher)),
        (false, true) => o.t(&format!(" {}.", r.place)),
        (true, true) => {}
    }
}

fn chicago(r: &Record, o: &mut Out) {
    let names = chicago_names(&r.authors);
    if !names.is_empty() {
        o.t(&names);
        o.stop();
        o.t(" ");
    }
    o.t(&format!("{}. ", if r.year.is_empty() { "n.d." } else { r.year.as_str() }));
    if is_article(r) {
        o.t(&format!("\u{201c}{}.\u{201d} ", r.title.trim_end_matches('.')));
        o.i(&r.journal);
        if !r.volume.is_empty() {
            o.t(&format!(" {}", r.volume));
        }
        if !r.issue.is_empty() {
            o.t(&format!(" ({})", r.issue));
        }
        if !r.pages.is_empty() {
            o.t(&format!(": {}", page_range(&r.pages, true)));
        }
        o.t(".");
    } else if is_chapter(r) {
        o.t(&format!("\u{201c}{}.\u{201d} In ", r.title.trim_end_matches('.')));
        o.i(&r.journal);
        if !r.editors.is_empty() {
            let eds: Vec<String> = r
                .editors
                .iter()
                .map(|e| {
                    let (l, f) = split_name(e);
                    if f.is_empty() { l } else { format!("{f} {l}") }
                })
                .collect();
            o.t(&format!(", edited by {}", eds.join(" and ")));
        }
        if !r.pages.is_empty() {
            o.t(&format!(", {}", page_range(&r.pages, true)));
        }
        o.t(".");
        imprint_harvard(r, o);
    } else {
        o.i(&r.title);
        o.stop();
        imprint_harvard(r, o);
    }
    let link = doi_url(r);
    if !link.is_empty() {
        o.t(&format!(" {link}."));
    }
}

fn nature(r: &Record, o: &mut Out) {
    let names = nature_names(&r.authors);
    if !names.is_empty() {
        o.t(&names);
        o.stop();
        o.t(" ");
    }
    if is_article(r) {
        o.t(&r.title);
        o.stop();
        o.t(" ");
        o.i(journal_short(r));
        if !r.volume.is_empty() {
            o.t(" ");
            o.b(&r.volume);
        }
        if !r.pages.is_empty() {
            o.t(&format!(", {}", page_range(&r.pages, true)));
        }
        o.t(&format!(" ({}).", r.year));
    } else if is_chapter(r) {
        o.t(&r.title);
        o.stop();
        o.t(" in ");
        o.i(&r.journal);
        let eds = editors_note(r, false);
        let mut parts = Vec::new();
        if !eds.is_empty() {
            parts.push(format!("eds {}", eds.rsplit_once(',').map_or(eds.as_str(), |(n, _)| n)));
        }
        if !r.pages.is_empty() {
            parts.push(page_range(&r.pages, true));
        }
        if !r.publisher.is_empty() {
            parts.push(r.publisher.clone());
        }
        parts.push(r.year.clone());
        o.t(&format!(" ({}).", parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ")));
    } else {
        o.i(&r.title);
        let pubs: Vec<&str> = [r.publisher.as_str(), r.year.as_str()].into_iter().filter(|p| !p.is_empty()).collect();
        o.t(&format!(" ({}).", pubs.join(", ")));
    }
}

/// A reference's bibliography entry in `style`, without its number label.
pub fn entry(style: &Style, r: &Record) -> Vec<Seg> {
    let mut o = Out::default();
    match style.id {
        Id::Apa => apa(r, &mut o),
        Id::Harvard => harvard(r, &mut o),
        Id::Chicago => chicago(r, &mut o),
        Id::Nature => nature(r, &mut o),
        id => medical(r, id, &mut o),
    }
    // Empty pieces from missing fields leave doubled spaces.
    for s in &mut o.0 {
        while s.text.contains("  ") {
            s.text = s.text.replace("  ", " ");
        }
    }
    o.0
}

/// A reference's bibliography entry as plain text.
pub fn entry_text(style: &Style, r: &Record) -> String {
    Out(entry(style, r)).text()
}

/// One reference of a citation, as a style shows it.
pub struct CiteRef<'a> {
    pub record: &'a Record,
    /// Its number in a numbered style (order of first citation).
    pub number: usize,
    pub prefix: &'a str,
    pub suffix: &'a str,
    pub pages: &'a str,
    pub exclude_author: bool,
    pub exclude_year: bool,
    pub author_year: bool,
    pub hidden: bool,
}

/// Numbers joined, runs of three or more as a range: `1-3,5` (`sep` between).
fn compress(nums: &[usize], sep: &str) -> String {
    let mut v: Vec<usize> = nums.to_vec();
    v.sort_unstable();
    v.dedup();
    let mut parts = Vec::new();
    let mut i = 0;
    while i < v.len() {
        let mut j = i;
        while v.get(j + 1).is_some_and(|n| Some(n) == v.get(j).map(|p| p + 1).as_ref()) {
            j += 1;
        }
        let (a, b) = (v.get(i).copied().unwrap_or(0), v.get(j).copied().unwrap_or(0));
        parts.push(match j - i {
            0 => a.to_string(),
            1 => format!("{a}{sep}{b}"),
            _ => format!("{a}-{b}"),
        });
        i = j + 1;
    }
    parts.join(sep)
}

fn who(style: &Style, r: &Record) -> String {
    let lasts: Vec<String> = r.authors.iter().map(|a| split_name(a).0).collect();
    let and = if style.id == Id::Apa { "&" } else { "and" };
    let et_al_from = if style.id == Id::Apa { 3 } else { 4 };
    match lasts.as_slice() {
        [] => r.title.split_whitespace().take(4).collect::<Vec<_>>().join(" "),
        [one] => one.clone(),
        [first, ..] if lasts.len() >= et_al_from => format!("{first} et al."),
        [a, b] => format!("{a} {and} {b}"),
        [init @ .., z] if style.id == Id::Harvard => format!("{} {and} {z}", init.join(", ")),
        [init @ .., z] => format!("{}, {and} {z}", init.join(", ")),
    }
}

/// A citation's text in `style` (what the field shows; superscript styles are drawn raised by
/// the caller). Empty when every reference in it is hidden.
pub fn citation(style: &Style, refs: &[CiteRef]) -> String {
    let shown: Vec<&CiteRef> = refs.iter().filter(|r| !r.hidden).collect();
    if shown.is_empty() {
        return String::new();
    }
    match style.kind {
        Kind::Numbered { open, close } => {
            let nums: Vec<usize> = shown.iter().map(|r| r.number).collect();
            let mut s = compress(&nums, ", ");
            if let [one] = shown.as_slice() {
                if !one.pages.is_empty() {
                    s = format!("{s}, p. {}", one.pages);
                }
                s = format!("{}{s}{}", one.prefix, one.suffix);
            }
            format!("{open}{s}{close}")
        }
        Kind::Superscript => {
            let nums: Vec<usize> = shown.iter().map(|r| r.number).collect();
            let mut s = compress(&nums, ",");
            if let [one] = shown.as_slice() {
                if !one.pages.is_empty() {
                    s = format!("{s}(p{})", one.pages);
                }
                s = format!("{}{s}{}", one.prefix, one.suffix);
            }
            s
        }
        Kind::AuthorDate => {
            let year_sep = if style.id == Id::Apa { ", " } else { " " };
            let page_sep = if style.id == Id::Chicago { ", " } else { ", p. " };
            let one = |r: &CiteRef, narrative: bool| {
                let year = if r.record.year.is_empty() { "n.d.".to_string() } else { r.record.year.clone() };
                let name = who(style, r.record);
                let mut s = match (r.exclude_author, r.exclude_year, narrative) {
                    (true, true, _) => String::new(),
                    (true, false, _) => year,
                    (false, true, _) => name,
                    (false, false, true) => format!("{name} ({year}"),
                    (false, false, false) => format!("{name}{year_sep}{year}"),
                };
                if !r.pages.is_empty() {
                    s.push_str(&format!("{page_sep}{}", r.pages));
                }
                if narrative && !(r.exclude_author || r.exclude_year) {
                    s.push(')');
                }
                format!("{}{s}{}", r.prefix, r.suffix)
            };
            if shown.iter().all(|r| r.author_year) {
                return shown.iter().map(|r| one(r, true)).collect::<Vec<_>>().join("; ");
            }
            format!("({})", shown.iter().map(|r| one(r, false)).collect::<Vec<_>>().join("; "))
        }
    }
}

/// Bibliography order for an author-date style: first author, year, title.
pub fn sort_key(r: &Record) -> (String, String, String) {
    (r.first_author_last().to_lowercase(), r.year.clone(), r.title.to_lowercase())
}
