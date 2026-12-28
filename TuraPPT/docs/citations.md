# Citations (Zotero and EndNote)

TuraPPT cites references in slides the way presenters do with the Zotero or EndNote add-ins in
PowerPoint: a citation goes into the text being edited, every citation is renumbered when the deck
changes, the style can be switched at any time and a References slide lists the works cited.
The reference data travels with the `.pptx`.

Code: `crates/reflib` (records, imports, styles; ported from TuraWord's `crates/reflib`),
`crates/zotero` (Zotero's local API), `crates/engine/src/cite.rs` and `cmd/cite.rs` (the
commands). Every action is an engine command, so the CLI, MCP and the window do the same things.

## Providers

The provider is a preference: `cite.provider {"value": "zotero"}` (the default) or
`{"value": "endnote"}` (`Prefs::citation_provider`, kept in `prefs.json` with the other engine
preferences; TuraWord calls it `ui.citations.provider`).

- **Zotero.** The Zotero desktop app must be running, version 7 or later, with Settings ›
  Advanced › "Allow other applications on this computer to communicate with Zotero" turned on.
  TuraPPT asks its local API on `127.0.0.1:23119` (the address is fixed; nothing leaves this
  computer): `GET /connector/ping`, then `/api/users/0/items/top?q=…` to search the library and
  `/api/users/0/items/<key>` for one item. Notes and attachments can't be cited.
  `cite.zoteroStatus` tells apart "Zotero isn't running" (`notRunning`) and "the local API is off"
  (`apiOff`), each with a message saying what to do.
  *Why not TuraWord's way?* TuraWord speaks Zotero's word-processor protocol (port 23116), in
  which Zotero drives a flowing document through fields (`Document_insertField`,
  `Field_setText`…) and shows its own dialog. Slides have no such document and PowerPoint has no
  Zotero plugin, so TuraPPT searches Zotero itself and formats the citations with its own styles.
- **EndNote.** References are imported into one library per user from the files EndNote (or
  another manager) exports: EndNote XML (File › Export › XML), RIS, PubMed/MEDLINE (`.nbib`) and
  BibTeX. A work already in the library (same Zotero key, DOI or PubMed id, or the same title,
  year and first author) is skipped. EndNote itself is not needed.

## Commands

| Command | What it does |
|---|---|
| `cite.provider {value?}` | The provider: `zotero` or `endnote` |
| `cite.import {path \| data, format?}` | Import a reference file into the EndNote library → `{added, skipped, format, total}` |
| `cite.library {query?, limit?}` | Search the library (`author:`, `year:`, `title:`, `journal:`, `keyword:` narrow a word) |
| `cite.libraryRemove {recs}` | Remove records from the library |
| `cite.zoteroStatus` | `{running, reason?, message?}` |
| `cite.zoteroSearch {query}` | Search Zotero → `{records}` (at most 50) |
| `cite.insert {recs \| records \| zoteroKeys, pages?}` | Insert a citation at the caret (replacing selected text); one undo step |
| `cite.styles` | The styles and the deck's current one |
| `cite.style {style}` | Set the deck's style; every citation and the bibliography are redone (undoable) |
| `cite.refresh` | Renumber and redo every citation and the bibliography → `{citations, references, missing, bibliography}` |
| `cite.bibliography {title?}` | Add the References slide at the end, or update it; selects it |
| `cite.list` | Every citation with its references, and the deck's records |
| `cite.unlink` | Citations become plain text; the deck's reference data goes |

Records in answers have `rec`, `authors`, `year`, `title`, `journal`, `type`, `zoteroKey?`, `doi?`
and the whole `record`; `cite.insert {records}` takes them as they come from `cite.zoteroSearch`
or `cite.library`.

Styles (from `reflib`): Vancouver (the default), AMA 11th, NLM, APA 7th, Harvard, Chicago 17th
Author-Date, Nature, Numbered (superscript) and Numbered [brackets]. Numbered styles number works
in order of first citation in the deck (slides in order, shapes in tree order, citations in text
order); superscript styles raise the citation (baseline 30 %, as Superscript does). Author-date
styles sort the bibliography by first author, year and title.

## In the file

The citations are plain text in the slide; what they cite is kept in PowerPoint add-in tags
(`p:custDataLst` → `ppt/tags/tagN.xml`), which PowerPoint and TuraPPT both keep through a save:

- presentation tag `TURAPPT_CITATIONS`: JSON `{"v": 1, "style", "title"?, "records": [...]}`, the
  deck's style, the bibliography title and every cited record (so the deck carries its own
  references and refreshes on a computer without the library or Zotero);
- shape tag `TURAPPT_CITES`: JSON `[{"id", "recs", "pages"?, "text"}]`, the shape's citations in
  text order with the text each one shows;
- slide tag `TURAPPT_BIBLIOGRAPHY` = `1`: the References slide.

Tags were chosen over a custom XML part because they hang on the slide and the shape they belong
to: copying, duplicating or deleting a slide or shape takes its citations along with no
bookkeeping, and the existing round trip of tags needs no new part type. Tag names are read in any
case (PowerPoint upper-cases them). Values are size-checked when read (8 MB for the deck, 256 KB
per shape, 5000 records, 1000 citations per shape, 100 references per citation).

Refresh finds each citation by its text, in order, in the shape's text (its paragraphs, then its
table cells row by row). A citation whose text was typed over or deleted is dropped from the data
and listed under `missing`.

## The bibliography slide

`cite.bibliography` adds a Title and Content slide at the end of the deck titled "References"
(or `title`), and later calls (and every refresh) rewrite its list: one paragraph per cited work,
without bullets, labelled `1.`/`[1]` in numbered styles, italic where the style asks. Long lists
stay on one slide: the body shrinks its text to fit (Shrink Text on Overflow), as PowerPoint
does; split them by hand if the text gets too small. Text typed into the list is replaced on
refresh; the title is kept unless `title` is given.

## What the window shows (UI)

Insert › Citations: Insert Citation opens the Citations pane; Refresh (`cite.refresh`) and
Bibliography (`cite.bibliography`) sit beside it. The pane (`crates/ui-egui/src/panels/citations.rs`)
has the Provider menu (`cite.provider`), the Citation style menu (`cite.styles` / `cite.style`), a
search box (Zotero: Search runs `cite.zoteroSearch`; EndNote: the list filters `cite.library` as you
type), the matching references (a click runs `cite.insert` at the text caret), Refresh,
Bibliography and Unlink Citations (`cite.unlink`), and for EndNote Import References… (a file for
`cite.import`: EndNote XML, RIS, PubMed/NBIB or BibTeX). Command errors show in the pane.

The EndNote library: the desktop app keeps it in `references.json` in its settings folder
(`Session::cite.set_store`, called from `apps/turappt/src/main.rs`; read at start, written after
each change). The browser version has no settings storage yet, so its library lasts only for the
page's session (re-import after reloading); the citations themselves are in the `.pptx` either way.

## Limits

- Citations in speaker notes, masters and layouts aren't supported.
- Citations have no prefix/suffix and can't hide the author or year (EndNote's options); `pages`
  is the only per-citation option.
- Author-date styles don't add a/b to two works by the same authors in one year.
- The styles are TuraPPT's renderings of each manual's rules, not CSL or EndNote style files; Zotero's
  own style choice doesn't apply.
- The bibliography is one slide (text shrinks to fit); it isn't continued on further slides.
- The browser can't reach Zotero (`cite.zoteroSearch` says so); EndNote import works there from
  text (`data`), since the browser opens files through the page.
- Two citations that show the same text in one shape are told apart by order only: editing text
  between them by hand can attach the wrong data to the wrong one until refresh.
