# EndNote citations

TuraWord reads, writes and updates the citation fields that the EndNote reference manager puts in
Word documents, with its own reference library and citation styles, so a document goes back and
forth between TuraWord and Word with EndNote. EndNote itself is not needed and is never started.
Pick **EndNote** in the **Citations** tab's **Provider** menu to show its buttons.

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
| Import References | `ui.endnote.importLibrary` (asks for a file, then `endnote.import`) |
| Export to EndNote | `ui.endnote.exportTraveling` (saves `endnote.exportTraveling`'s XML) |

Agents also have `endnote.library` (search), `endnote.citations` (every citation and its
references), `endnote.styles`, `endnote.layout`, `endnote.travelingLibrary` and
`endnote.libraryRemove`. `turaword-cli commands` prints each one's parameters.

## The library

One library per user, kept with the preferences (desktop: the settings folder; browser: the page's
storage). Import reads EndNote XML (EndNote's File › Export), RIS, PubMed/MEDLINE (`.nbib`) and
BibTeX; a reference already there (same DOI, or the same title, year and first author) is skipped.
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
