//! A read-only reader of one table of an SQLite database file, enough to read a reference
//! library kept in one ([`crate::enl`]). Written from SQLite's published file format
//! (<https://www.sqlite.org/fileformat.html>): the database header, table b-trees with their
//! overflow pages, the record format, the schema table, and the write-ahead log, whose committed
//! frames are laid over the main file as SQLite itself does when it reads.
//!
//! It never writes. Everything read may be hostile: pages are visited at most once, payloads and
//! row counts are bounded, and nothing panics.

use std::collections::{HashMap, HashSet};

use craft_sqlite::{PayloadKind, btree_cell_offset, local_payload_len, parse_btree_page_header, read_varint, serial_type_len, split_record};

/// Largest record payload assembled, in bytes (an abstract fits many times over).
const MAX_PAYLOAD: usize = 4 << 20;
/// Most rows read from one table.
pub const MAX_ROWS: usize = 200_000;

/// One stored value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl Value {
    /// The value as text: text as it is, numbers written out, nothing for NULL and blobs.
    pub fn text(&self) -> String {
        match self {
            Value::Text(s) => s.clone(),
            Value::Int(i) => i.to_string(),
            Value::Real(r) => r.to_string(),
            Value::Null | Value::Blob(_) => String::new(),
        }
    }

    /// The value as an integer, when it is one (or text holding one).
    pub fn int(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            Value::Text(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
}

/// A table read whole: its column names (from its `CREATE TABLE` statement) and its rows, each
/// with its row id. A column declared `INTEGER PRIMARY KEY` holds the row id.
#[derive(Clone, Debug, Default)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<(i64, Vec<Value>)>,
    /// The column that is the row id, when one is declared so.
    rowid_column: Option<usize>,
}

impl Table {
    /// The value of column `name` (any case) in row `row`; the row id for the row-id column, and
    /// NULL for a column the row predates or the table lacks.
    pub fn get(&self, row: &(i64, Vec<Value>), name: &str) -> Value {
        let Some(i) = self.columns.iter().position(|c| c.eq_ignore_ascii_case(name)) else { return Value::Null };
        if self.rowid_column == Some(i) {
            return Value::Int(row.0);
        }
        row.1.get(i).cloned().unwrap_or(Value::Null)
    }

    /// Whether the table has a column called `name` (any case).
    pub fn has(&self, name: &str) -> bool {
        self.columns.iter().any(|c| c.eq_ignore_ascii_case(name))
    }
}

/// Whether `bytes` start like an SQLite 3 database file.
pub fn is_database(bytes: &[u8]) -> bool {
    bytes.starts_with(b"SQLite format 3\0")
}

/// The database in `main`, with the committed frames of its write-ahead log `wal` (the
/// `-wal` file beside it, when there is one) laid over it.
struct Db<'a> {
    main: &'a [u8],
    page_size: usize,
    usable: u32,
    /// Pages the log holds a newer copy of.
    overlay: HashMap<u32, &'a [u8]>,
    encoding: u32,
}

impl<'a> Db<'a> {
    fn open(main: &'a [u8], wal: Option<&'a [u8]>) -> Result<Db<'a>, String> {
        if !is_database(main) || main.len() < 100 {
            return Err("not an SQLite database".into());
        }
        let raw = u16::from_be_bytes([main[16], main[17]]);
        let page_size = craft_sqlite::page_size_from_raw(raw).map_err(|e| e.to_string())?;
        let usable = craft_sqlite::usable_page_size(page_size, main[20]).map_err(|e| e.to_string())?;
        let encoding = u32::from_be_bytes([main[56], main[57], main[58], main[59]]);
        let mut db = Db { main, page_size: page_size as usize, usable, overlay: HashMap::new(), encoding };
        if let Some(wal) = wal.filter(|w| !w.is_empty()) {
            // A log that doesn't match the file is left out: the main file alone is a consistent (older) state.
            if let Ok(end) = craft_sqlite::wal::committed_prefix_len(main, wal) {
                let frame = 24 + db.page_size;
                let mut at = 32;
                while at + frame <= end.min(wal.len()) {
                    let number = u32::from_be_bytes([wal[at], wal[at + 1], wal[at + 2], wal[at + 3]]);
                    db.overlay.insert(number, &wal[at + 24..at + frame]);
                    at += frame;
                }
            }
        }
        Ok(db)
    }

    /// Page `n` (from 1), cut to its usable part.
    fn page(&self, n: u32) -> Option<&'a [u8]> {
        let page = match self.overlay.get(&n) {
            Some(p) => *p,
            None => {
                let start = (n as usize).checked_sub(1)?.checked_mul(self.page_size)?;
                self.main.get(start..start.checked_add(self.page_size)?)?
            }
        };
        page.get(..self.usable as usize)
    }

    /// Every row of the table b-tree rooted at `root`, in row-id order, at most `limit`.
    fn rows(&self, root: u32, limit: usize) -> Result<Vec<(i64, Vec<Value>)>, String> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![root];
        // Depth first, children in order: the stack holds them right to left.
        while let Some(n) = stack.pop() {
            if !seen.insert(n) || seen.len() > self.main.len() / self.page_size + self.overlay.len() + 1 {
                return Err("the database's pages loop".into());
            }
            let page = self.page(n).ok_or("the database is cut short")?;
            let header = parse_btree_page_header(page, n == 1).map_err(|e| e.to_string())?;
            match header.kind {
                0x05 => {
                    let at = header.header_offset + 8;
                    let right = page.get(at..at + 4).ok_or("the database is cut short")?;
                    stack.push(u32::from_be_bytes([right[0], right[1], right[2], right[3]]));
                    for i in (0..header.cells).rev() {
                        let off = btree_cell_offset(page, &header, i).map_err(|e| e.to_string())?;
                        let child = page.get(off..off + 4).ok_or("the database is cut short")?;
                        stack.push(u32::from_be_bytes([child[0], child[1], child[2], child[3]]));
                    }
                }
                0x0d => {
                    for i in 0..header.cells {
                        if out.len() >= limit {
                            return Ok(out);
                        }
                        let off = btree_cell_offset(page, &header, i).map_err(|e| e.to_string())?;
                        let cell = &page[off..];
                        let (len, a) = read_varint(cell).map_err(|e| e.to_string())?;
                        let (rowid, b) = read_varint(&cell[a..]).map_err(|e| e.to_string())?;
                        let payload = self.payload(&cell[a + b..], len)?;
                        out.push((rowid as i64, self.record(&payload)?));
                    }
                }
                _ => return Err("an index where a table was expected".into()),
            }
        }
        Ok(out)
    }

    /// A cell's whole payload of `len` bytes, starting at `cell`, following its overflow pages.
    fn payload(&self, cell: &[u8], len: u64) -> Result<Vec<u8>, String> {
        let total = usize::try_from(len).ok().filter(|l| *l <= MAX_PAYLOAD).ok_or("a record is too large")?;
        let local = local_payload_len(self.usable, len, PayloadKind::TableLeaf).ok_or("bad page size")? as usize;
        let mut out = cell.get(..local).ok_or("the database is cut short")?.to_vec();
        if local < total {
            let p = cell.get(local..local + 4).ok_or("the database is cut short")?;
            let mut next = u32::from_be_bytes([p[0], p[1], p[2], p[3]]);
            let mut seen = HashSet::new();
            while out.len() < total {
                if next == 0 || !seen.insert(next) {
                    return Err("a record's overflow pages are broken".into());
                }
                let page = self.page(next).ok_or("the database is cut short")?;
                next = u32::from_be_bytes([page[0], page[1], page[2], page[3]]);
                let take = (total - out.len()).min(page.len() - 4);
                out.extend_from_slice(&page[4..4 + take]);
            }
        }
        Ok(out)
    }

    /// The values of one record.
    fn record(&self, payload: &[u8]) -> Result<Vec<Value>, String> {
        let (mut types, mut body) = split_record(payload).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        while !types.is_empty() {
            let (t, n) = read_varint(types).map_err(|e| e.to_string())?;
            types = &types[n..];
            let size = usize::try_from(serial_type_len(t).map_err(|e| e.to_string())?).map_err(|_| "bad record")?;
            let bytes = body.get(..size).ok_or("a record is cut short")?;
            body = &body[size..];
            out.push(match t {
                0 => Value::Null,
                1..=6 => Value::Int(craft_sqlite::decode_signed_be_int(bytes).map_err(|e| e.to_string())?),
                7 => Value::Real(f64::from_be_bytes(bytes.try_into().map_err(|_| "bad record")?)),
                8 => Value::Int(0),
                9 => Value::Int(1),
                t if t >= 12 && t % 2 == 0 => Value::Blob(bytes.to_vec()),
                _ => Value::Text(self.decode(bytes)),
            });
        }
        Ok(out)
    }

    /// Text in the database's encoding.
    fn decode(&self, bytes: &[u8]) -> String {
        let units = |be: bool| bytes.as_chunks::<2>().0.iter().map(move |&c| if be { u16::from_be_bytes(c) } else { u16::from_le_bytes(c) });
        match self.encoding {
            2 => char::decode_utf16(units(false)).map(|c| c.unwrap_or('\u{fffd}')).collect(),
            3 => char::decode_utf16(units(true)).map(|c| c.unwrap_or('\u{fffd}')).collect(),
            _ => String::from_utf8_lossy(bytes).into_owned(),
        }
    }
}

/// The column names of a `CREATE TABLE` statement, and which one (if any) is the row id.
fn columns(sql: &str) -> (Vec<String>, Option<usize>) {
    let (Some(open), Some(close)) = (sql.find('('), sql.rfind(')')) else { return (Vec::new(), None) };
    let inner = sql.get(open + 1..close).unwrap_or("");
    let mut defs = Vec::new();
    let (mut depth, mut start, mut quote) = (0usize, 0usize, None::<char>);
    for (i, c) in inner.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"' | '`') => quote = Some(c),
            (None, '[') => quote = Some(']'),
            (None, '(') => depth += 1,
            (None, ')') => depth = depth.saturating_sub(1),
            (None, ',') if depth == 0 => {
                defs.push(&inner[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    defs.push(&inner[start..]);
    let mut names = Vec::new();
    let mut rowid = None;
    for def in defs {
        let def = def.trim();
        let upper = def.to_ascii_uppercase();
        if ["CONSTRAINT", "PRIMARY", "UNIQUE", "CHECK", "FOREIGN"].iter().any(|k| upper.starts_with(k)) || def.is_empty() {
            continue;
        }
        let name = match def.chars().next() {
            Some(q @ ('"' | '`' | '\'')) => def[1..].split(q).next().unwrap_or(""),
            Some('[') => def[1..].split(']').next().unwrap_or(""),
            _ => def.split_whitespace().next().unwrap_or(""),
        };
        let rest = upper.split_whitespace().skip(1).collect::<Vec<_>>().join(" ");
        if rest.starts_with("INTEGER") && rest.contains("PRIMARY KEY") && !rest.contains("DESC") {
            rowid = Some(names.len());
        }
        names.push(name.to_string());
    }
    (names, rowid)
}

/// Reads table `name` (any case) of the database `main`, with its write-ahead log `wal` when
/// there is one. Read only: nothing is written anywhere.
pub fn read_table(main: &[u8], wal: Option<&[u8]>, name: &str) -> Result<Table, String> {
    let db = Db::open(main, wal)?;
    // The schema table: type, name, tbl_name, rootpage, sql.
    let schema = db.rows(1, 10_000)?;
    let entry = schema
        .iter()
        .find(|(_, v)| v.first().is_some_and(|t| t.text() == "table") && v.get(1).is_some_and(|n| n.text().eq_ignore_ascii_case(name)))
        .ok_or_else(|| format!("the database has no {name} table"))?;
    let root = entry.1.get(3).and_then(Value::int).and_then(|r| u32::try_from(r).ok()).filter(|r| *r > 0).ok_or("bad schema entry")?;
    let (columns, rowid_column) = columns(&entry.1.get(4).map(Value::text).unwrap_or_default());
    let rows = db.rows(root, MAX_ROWS)?;
    Ok(Table { columns, rows, rowid_column })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_names_come_from_the_create_statement() {
        let (names, rowid) = columns(
            "CREATE TABLE refs (id INTEGER PRIMARY KEY AUTOINCREMENT, \"author\" TEXT NOT NULL DEFAULT \"\", [year] TEXT, `title` TEXT DEFAULT 'a,b', n NUMERIC(10, 2), PRIMARY KEY (x))",
        );
        assert_eq!(names, ["id", "author", "year", "title", "n"]);
        assert_eq!(rowid, Some(0));
    }

    #[test]
    fn hostile_bytes_are_refused_without_panicking() {
        assert!(read_table(b"", None, "refs").is_err());
        assert!(read_table(b"SQLite format 3\0", None, "refs").is_err());
        let mut fake = b"SQLite format 3\0".to_vec();
        fake.resize(4096, 0xff);
        fake[16] = 2;
        fake[17] = 0;
        assert!(read_table(&fake, None, "refs").is_err());
        assert!(read_table(&fake, Some(&[0u8; 64]), "refs").is_err());
    }
}
