# EndNote citations

TuraWord reads, writes and updates the citation fields that the EndNote reference manager puts in
Word documents, with its own reference library and citation styles, so a document goes back and
forth between TuraWord and Word with EndNote. EndNote itself is not needed and is never started.
Pick **Reference Library (EndNote library files)** in the **Citations** tab's **Provider** menu to show its
buttons.

## The Citations tab (provider EndNote)

| Button | Command |
|---|---|
| Insert Citation | `endnote.insertCitation` (no settings: the search dialog) |
| Edit & Manage Citation(s) | `endnote.editCitation` (no `items`: the dialog) |
| Reference Library | `ui.endnote.library` (the search dialog) |
| Move Past Citation | `caret.pastCitation` |
| Style menu | `endnote.style` |
| Update Citations and Bibliography | `endnote.update` |
| Convert › Convert to Unformatted Citations | `endnote.unformat` |
| Convert › Convert to Plain Text | `endnote.plainText` |
| Configure Bibliography | `endnote.bibliographyLayout` (no settings: the dialog) |
| Instant Formatting is On/Off | `endnote.instantFormatting` |
| Open Library | `ui.endnote.openLibrary` (asks for a `.enl` file, then `endnote.linkLibrary`) |
| Import References | `ui.endnote.importLibrary` (asks for a file, then `endnote.import`; a `.enl` file is linked) |
| Export References | `ui.endnote.exportTraveling` (saves `endnote.exportTraveling`'s XML) |

Agents also have `endnote.library` (search), `endnote.citations` (every citation and its
references), `endnote.styles`, `endnote.layout`, `endnote.travelingLibrary` and
`endnote.libraryRemove`, `endnote.refreshLibrary` and `endnote.unlinkLibrary`. `turaword-cli commands` prints each one's parameters.

## The library

One library per user, kept with the preferences (desktop: the settings folder; browser: the page's
storage). Import reads EndNote XML (EndNote's File › Export), RIS, PubMed/MEDLINE (`.nbib`) and
BibTeX; a reference already there (same DOI, or the same title, year and first author) is skipped.
### An EndNote library file, opened directly

What a user with EndNote 20, 21 or 2025 has is a library: `My Refs.enl` and the `My Refs.Data`
folder beside it. Before, picking that `.enl` file in Import failed (only exports could be read),
so the library "would not link". **Open Library** (or Import, given a `.enl`) now reads the
library's references directly, read only, and keeps the library linked:

- The references are in an SQLite database, table `refs`: `My Refs.Data/sdb/sdb.eni`, and in
  current versions the `.enl` file itself; the first that reads is used. Its write-ahead log
  (`-wal` beside it, where EndNote keeps changes while the library is open) is read too.
  `crates/reflib/src/sqlite.rs` is our own reader of SQLite's published file format; nothing is
  ever written to the library.
- Columns are read by name (`author`, `year`, `title`, `secondary_title`, `alternate_title`,
  `volume`, `number`, `pages`, `electronic_resource_number`, `keywords`, `url`, `abstract`…);
  lists are one item per line; references in the library's trash are left out; record numbers
  are kept, so citations made in Word with EndNote still find their references.
- The link (path, the files' modification stamp, the records it gave) is kept with the library.
  While the app is in use (never waking an idle window) the files' dates are looked at every
  5 seconds, and when the search dialog opens; a changed library is read again and its references
  replace the ones it gave before. A library that has gone keeps its references.
- *Not verified against a library written by EndNote:* no EndNote library was available here.
  The table and column names and the reference type numbers (0 Journal Article, 1 Book, 7 Book
  Section, 10 Report, 16 Web Page…; unknown numbers read as Generic) follow EndNote's field names
  as its documentation lists them; the tests read databases of that shape built with the
  `sqlite3` shell (`crates/reflib/fixtures/make-libraries.sql`). If a real library reads wrong,
  export it as EndNote XML and import that.

Search matches every word against authors, year, title, journal and keywords; `author:`,
`year:`, `title:`, `journal:` and `keyword:` narrow a word to one field.

## In the document

- A citation is an `ADDIN EN.CITE` field whose code holds the EndNote XML of its references (the
  whole record, so the document carries its own library); the bibliography is an
  `ADDIN EN.REFLIST` field. Citations EndNote wrote with their data in `w:fldData` and a nested
  `ADDIN EN.CITE.DATA` field are kept byte for byte through a save; an update then changes only
  the citation's shown text.
- Citations are numbered in order of first appearance; author-date bibliographies are sorted.
- Typed (unformatted) citations, `{Author, Year #record}`, with `@pages`, `;` between references,
  a leading comma to leave the author out and `#` without a year to leave the year out, become
  citations on Update (or at once with instant formatting). One that matches nothing stays as
  typed and Update lists it.
- Styles: Vancouver, AMA 11th, NLM, APA 7th, Harvard, Chicago 17th Author-Date, Nature,
  Numbered (superscript), Numbered [brackets]. The style and the bibliography layout are kept in
  the document (custom property `TuraWord EndNote Layout`).

## Not done

- Only the main text is scanned: citations in footnotes, endnotes, headers or text boxes are kept
  but not numbered or updated.
- Author-date styles don't add a/b to the years of two works by the same authors in one year.
- EndNote's own document settings (`EN.Layout` and the other document variables) are kept from an
  opened file but neither read nor written; TuraWord's style choice doesn't reach EndNote.
- The styles are TuraWord's own renderings of each style's rules, not EndNote's style files.
- The field format comes from public descriptions and has not been checked against a document
  written by Word with EndNote.
- The `db-id` that ties a citation to one EndNote library is not read from a linked library; a
  citation made here carries the reference's record number and whole record, which EndNote
  matches by content.
- The browser version can't open a `.enl` library (its database is in the folder beside it):
  import an EndNote XML or RIS export there.
