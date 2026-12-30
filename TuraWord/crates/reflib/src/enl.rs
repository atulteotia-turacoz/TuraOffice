//! EndNote library files (`.enl`): the references of a library read directly, read only.
//!
//! A library is the `.enl` file and the `<name>.Data` folder beside it. Its references are kept in
//! an SQLite database, a table `refs` with one row per reference: `<name>.Data/sdb/sdb.eni`, and
//! in current versions the `.enl` file itself. [`library_files`] names the files to read for a
//! picked `.enl`, [`read_refs`] turns the bytes of one of them into [`Record`]s.
//!
//! The column names are the field names EndNote's user documentation lists, written in lower case
//! with underscores (`secondary_title`, `electronic_resource_number`…); lists (authors, keywords,
//! URLs) hold one item per line. Columns we do not know are ignored, and a missing one reads
//! empty, so a library from another version reads as far as its columns are known. References in
//! the library's trash are left out. Nothing is ever written to the library.

use std::path::{Path, PathBuf};

use crate::sqlite::{self, Table, Value};
use crate::text::{bare_doi, squash, year_of};
use crate::{MAX_LIST, MAX_RECORDS, Record};

/// The extension of a library file.
pub const EXTENSION: &str = "enl";

/// The files that may hold library `enl`'s references, best first: the search database in its
/// `.Data` folder, then the `.enl` file itself. Each comes with its write-ahead log's path.
pub fn library_files(enl: &Path) -> Vec<(PathBuf, PathBuf)> {
    let with_wal = |p: PathBuf| {
        let mut wal = p.clone().into_os_string();
        wal.push("-wal");
        (p, PathBuf::from(wal))
    };
    let stem = enl.file_stem().map(|s| s.to_os_string()).unwrap_or_default();
    let mut data = stem;
    data.push(".Data");
    let folder = enl.with_file_name(data);
    vec![with_wal(folder.join("sdb").join("sdb.eni")), with_wal(enl.to_path_buf())]
}

/// EndNote's reference type numbers as its library database stores them, with their names.
/// Types not listed read as Generic.
const DB_TYPES: &[(i64, &str)] = &[
    (0, "Journal Article"),
    (1, "Book"),
    (2, "Thesis"),
    (3, "Conference Proceedings"),
    (4, "Personal Communication"),
    (5, "Newspaper Article"),
    (6, "Computer Program"),
    (7, "Book Section"),
    (8, "Magazine Article"),
    (9, "Edited Book"),
    (10, "Report"),
    (11, "Map"),
    (12, "Audiovisual Material"),
    (13, "Artwork"),
    (15, "Patent"),
    (16, "Web Page"),
    (17, "Bill"),
    (18, "Case"),
    (19, "Hearing"),
    (20, "Manuscript"),
    (21, "Film or Broadcast"),
    (22, "Statute"),
    (31, "Generic"),
];

/// The items of a list field: one per line.
fn lines(v: &str) -> Vec<String> {
    v.split(['\r', '\n']).map(squash).filter(|s| !s.is_empty()).take(MAX_LIST).collect()
}

/// The library's references from the bytes of its database (`main`) and of that database's
/// write-ahead log (`wal`, when the file is there). An error when the file is no library database.
pub fn read_refs(main: &[u8], wal: Option<&[u8]>) -> Result<Vec<Record>, String> {
    if !sqlite::is_database(main) {
        return Err("this is not an EndNote library database".into());
    }
    let table = sqlite::read_table(main, wal, "refs").map_err(|e| format!("the library can't be read: {e}"))?;
    if !table.has("title") || !table.has("author") {
        return Err("the library's reference table has no title or author column".into());
    }
    Ok(table
        .rows
        .iter()
        .filter(|row| table.get(row, "trash_state").int().unwrap_or(0) == 0)
        .take(MAX_RECORDS)
        .map(|row| record(&table, row))
        .collect())
}

fn record(t: &Table, row: &(i64, Vec<Value>)) -> Record {
    let s = |name: &str| squash(&t.get(row, name).text());
    let number = match t.get(row, "id") {
        Value::Null => row.0,
        v => v.int().unwrap_or(row.0),
    };
    let type_num = t.get(row, "reference_type").int().unwrap_or(0);
    let ref_type = DB_TYPES.iter().find(|(n, _)| *n == type_num).map_or("Generic", |(_, name)| name).to_string();
    let doi = bare_doi(&s("electronic_resource_number"));
    let mut r = Record {
        rec_number: u32::try_from(number).unwrap_or(0),
        ref_type_num: crate::enxml::type_number(&ref_type),
        ref_type,
        authors: lines(&t.get(row, "author").text()),
        editors: lines(&t.get(row, "secondary_author").text()),
        title: s("title"),
        journal: s("secondary_title"),
        journal_abbr: s("alternate_title"),
        year: year_of(&s("year")),
        date: s("date"),
        volume: s("volume"),
        issue: s("number"),
        pages: s("pages"),
        edition: s("edition"),
        publisher: s("publisher"),
        place: s("place_published"),
        isbn: s("isbn"),
        doi,
        urls: lines(&t.get(row, "url").text()),
        keywords: lines(&t.get(row, "keywords").text()),
        abstract_text: s("abstract"),
        accession: s("accession_number"),
        language: s("language"),
        label: s("label"),
        ..Record::default()
    };
    if r.year.is_empty() {
        r.year = s("year");
    }
    r.bound();
    r
}
