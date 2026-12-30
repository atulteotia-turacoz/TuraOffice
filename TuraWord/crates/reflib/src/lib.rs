//! Reference library for citing: bibliographic [`Record`]s, a searchable [`Library`] of them, the
//! files reference managers export ([`import`]: EndNote XML, RIS, PubMed/MEDLINE, BibTeX), the
//! citation fields EndNote's word-processor add-in keeps in documents ([`field`]: `ADDIN
//! EN.CITE`, `ADDIN EN.REFLIST`), its typed "temporary citations" ([`temp`]: `{Smith, 2020 #12}`)
//! and the citation and bibliography styles medical writing uses ([`style`]).
//!
//! Written from the formats' public descriptions (the RIS and MEDLINE tag lists, BibTeX's
//! documented syntax, EndNote's user documentation and the XML its exports contain); no other
//! program's code is used. Everything read here may be hostile: input sizes, record counts and
//! field lengths are bounded, and nothing panics.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod enl;
pub mod enxml;
pub mod field;
pub mod import;
pub mod sqlite;
pub mod style;
pub mod temp;
mod text;

use serde::{Deserialize, Serialize};

/// Most records a library holds.
pub const MAX_RECORDS: usize = 50_000;
/// Longest value kept in one field, in bytes (an abstract fits; a pasted book does not).
pub const MAX_FIELD: usize = 32 * 1024;
/// Most authors, keywords or URLs kept per record.
pub const MAX_LIST: usize = 500;

/// One reference. Names are `Last, First Middle` (a corporate author is written without a
/// comma, or ends with one, as EndNote stores it).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Record {
    /// The record number: EndNote's `RecNum`, unique in a library, how citations name it.
    pub rec_number: u32,
    /// The EndNote library it came from (`db-id` of its foreign key), when it has one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub db_id: String,
    /// Reference type name (`Journal Article`, `Book`…) and EndNote's number for it.
    pub ref_type: String,
    pub ref_type_num: u16,
    pub authors: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub editors: Vec<String>,
    pub title: String,
    /// The journal, or the book a chapter is in, or the conference.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub journal: String,
    /// The journal's abbreviation (`N Engl J Med`), which medical styles print.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub journal_abbr: String,
    pub year: String,
    /// The rest of the publication date as written (`Jan 15`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub date: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub volume: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub issue: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pages: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub edition: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub publisher: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub place: String,
    /// ISBN or ISSN.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub isbn: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub doi: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub urls: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub abstract_text: String,
    /// Accession number: the PubMed id for MEDLINE records.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub accession: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub language: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
}

impl Record {
    /// The first author's family name (a corporate author whole), or empty.
    pub fn first_author_last(&self) -> String {
        self.authors.first().map(|a| text::split_name(a).0).unwrap_or_default()
    }

    /// Whether every word of `query` is found in the record (author, year, title, journal,
    /// keywords, abstract, record number, label), ignoring case. A word may name its field:
    /// `author:`, `year:`, `title:`, `journal:`, `keyword:`.
    pub fn matches(&self, query: &str) -> bool {
        query.split_whitespace().all(|word| {
            let (field, needle) = match word.split_once(':') {
                Some((f, n)) if !n.is_empty() => (f.to_ascii_lowercase(), n.to_lowercase()),
                _ => (String::new(), word.to_lowercase()),
            };
            let has = |s: &str| s.to_lowercase().contains(&needle);
            let any = |v: &[String]| v.iter().any(|x| has(x));
            match field.as_str() {
                "author" | "au" => any(&self.authors) || any(&self.editors),
                "year" | "py" => has(&self.year),
                "title" | "ti" => has(&self.title),
                "journal" | "jo" => has(&self.journal) || has(&self.journal_abbr),
                "keyword" | "kw" => any(&self.keywords),
                _ => {
                    any(&self.authors)
                        || any(&self.editors)
                        || has(&self.year)
                        || has(&self.title)
                        || has(&self.journal)
                        || has(&self.journal_abbr)
                        || any(&self.keywords)
                        || has(&self.abstract_text)
                        || has(&self.label)
                        || self.rec_number.to_string() == needle
                        || (!self.accession.is_empty() && has(&self.accession))
                }
            }
        })
    }

    /// The same reference as `other`, by what identifies a work: the DOI, the PubMed id, or the
    /// title, first author and year together.
    pub fn same_work(&self, other: &Record) -> bool {
        let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
        if !self.doi.is_empty() && !other.doi.is_empty() {
            return self.doi.eq_ignore_ascii_case(&other.doi);
        }
        if !self.accession.is_empty() && self.accession == other.accession {
            return true;
        }
        !self.title.is_empty()
            && norm(&self.title) == norm(&other.title)
            && self.year == other.year
            && norm(&self.first_author_last()) == norm(&other.first_author_last())
    }

    /// Cut every value to the field limits.
    pub fn bound(&mut self) {
        for s in [
            &mut self.ref_type,
            &mut self.title,
            &mut self.journal,
            &mut self.journal_abbr,
            &mut self.year,
            &mut self.date,
            &mut self.volume,
            &mut self.issue,
            &mut self.pages,
            &mut self.edition,
            &mut self.publisher,
            &mut self.place,
            &mut self.isbn,
            &mut self.doi,
            &mut self.abstract_text,
            &mut self.accession,
            &mut self.language,
            &mut self.label,
            &mut self.db_id,
        ] {
            text::cut(s, MAX_FIELD);
        }
        for v in [&mut self.authors, &mut self.editors, &mut self.urls, &mut self.keywords] {
            v.truncate(MAX_LIST);
            for s in v.iter_mut() {
                text::cut(s, MAX_FIELD);
            }
            v.retain(|s| !s.trim().is_empty());
        }
    }
}

/// A user's references, numbered by [`Record::rec_number`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Library {
    pub records: Vec<Record>,
    /// The library file the references are read from and kept in step with, when one is linked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked: Option<Linked>,
}

/// A library file read directly ([`enl`]) and kept in step: where it is, when the files were last
/// read, and which records came from it (replaced when it is read again).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Linked {
    pub path: String,
    /// The files' modification stamp when they were read (an opaque number; 0 when unknown).
    pub stamp: u64,
    pub numbers: Vec<u32>,
}

/// What [`Library::add`] did with a batch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Added {
    pub added: usize,
    /// Already in the library (the same work), or past [`MAX_RECORDS`].
    pub skipped: usize,
}

impl Library {
    pub fn get(&self, rec_number: u32) -> Option<&Record> {
        self.records.iter().find(|r| r.rec_number == rec_number)
    }

    /// Add records, leaving out the works already here. A record keeps its number when it is
    /// free (so citations made with it in EndNote still find it), else gets the next one.
    pub fn add(&mut self, records: impl IntoIterator<Item = Record>) -> Added {
        let mut out = Added::default();
        let mut next = self.records.iter().map(|r| r.rec_number).max().unwrap_or(0);
        let mut taken: std::collections::HashSet<u32> = self.records.iter().map(|r| r.rec_number).collect();
        for mut r in records {
            if self.records.len() >= MAX_RECORDS || self.records.iter().any(|x| x.same_work(&r)) {
                out.skipped += 1;
                continue;
            }
            r.bound();
            if r.rec_number == 0 || taken.contains(&r.rec_number) {
                next = next.max(taken.iter().copied().max().unwrap_or(0)).saturating_add(1);
                r.rec_number = next;
            }
            taken.insert(r.rec_number);
            self.records.push(r);
            out.added += 1;
        }
        out
    }

    /// Remove the records with these numbers; returns how many went.
    pub fn remove(&mut self, numbers: &[u32]) -> usize {
        let before = self.records.len();
        self.records.retain(|r| !numbers.contains(&r.rec_number));
        before - self.records.len()
    }

    /// The records matching `query` ([`Record::matches`]), by first author then year.
    pub fn search(&self, query: &str) -> Vec<&Record> {
        let mut out: Vec<&Record> = self.records.iter().filter(|r| r.matches(query)).collect();
        out.sort_by_cached_key(|r| (r.first_author_last().to_lowercase(), r.year.clone(), r.title.to_lowercase()));
        out
    }
}

#[cfg(test)]
mod tests;
