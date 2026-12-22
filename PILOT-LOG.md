# Turacoz Sheets Pilot — evaluation log

Evaluation of GridCraft (https://github.com/storytold/gridcraft) for Turacoz, following the
engineering brief dated 17 December 2026 ("First assignment for Claude Code").

## Source under test

| Item | Value |
|---|---|
| Repository | https://github.com/storytold/gridcraft |
| Cloned | 2026-12-18 into `gridcraft/` |
| Commit tested | `79186cdf87f4dbc1322fe4040dd79ca747b20e45` (main, "Merge pull request #2798", 2026-12-18 09:58 UTC) |
| Working branch | `pilot/turacoz-eval` |
| Version | 0.20.0 (workspace), license MIT OR Apache-2.0 |

Note: the remote HEAD was `d7a994a` when first checked on 2026-12-17; `main` moved before the clone.

## Test workbooks

Testing uses synthetic stand-ins built for this pilot (`workbooks/`). On 2026-12-18 the project owner
confirmed that self-made workbooks are fine for this pilot. Every result from them is marked
**not yet verified on Turacoz files**.

## Environment

- Windows 11 Pro, desktop Excel (Office16) at `C:\Program Files\Microsoft Office\Root\Office16\EXCEL.EXE`
- Git 2.55, Node 24.19, Python 3.12
- Rust 1.100.1 with the wasm32 target, Visual Studio 2022 C++ Build Tools, trunk 0.22.2 (installed 2026-12-18 with approval)
- `craft-fonts/`: the project's font pack, commit `37827adc41fd165f9a9234ac40f94dbad353aa69` (the one its releases use)

## Status (2026-12-18)

- [x] Clone, working branch, commit recorded
- [x] Web editor built twice: `gridcraft/dist/web` (plain) and `gridcraft/dist/web-fonts` (with the font pack)
- [x] Local host page: `host/`, started with `python host/server.py`, then http://localhost:8765 (`?build=plain` for the plain build)
- [x] Twelve synthetic workbooks, originals read-only with checksums. 01-07: `tools/make-workbooks.ps1`;
      08-12 (publication plan, invoice, resource plan, literature list, forecast): `tools/make-workbooks-2.ps1`
- [x] Open / edit / save tests, compared with desktop Excel (`results/diff-*.txt`)
- [x] Everyday tasks on 08-12: `tools/edits-everyday.json` and `tools/edits-everyday-structural.json`; Excel opened all
      15 saved files without a repair
- [x] 15 regression tests in the clone, uncommitted; all fail until fixed, 2,336 existing tests pass (`results/test-after-2.log`)
- [x] Maintainers' Excel open check: 14 of 14 files pass (`results/excel-open-check.csv`)
- [x] Report: https://claude.ai/artifact/6euaSgjZnLq1x4rs8ajirm (private to its owner until shared)
- [x] Go-ahead for fixes given by the project owner on 2026-12-18, after the report
- [x] Fixes for the 15 blockers and for the faults found while retesting, written by separate agents from `spec/` only
      (local, nothing committed or pushed); see "Fixes" below
- [x] Final retest in Excel on 2026-12-19 (`results/fixed3-*`, `results/diff-fixed3-*`, `results/test-fixed3.log`) and report update:
      24 of 25 workflows pass (13 before); 32 of 32 main files, 25 of 25 unusual edits and 96 of 96 random-edit files open without a repair
      (original: 11 of the 96 refused). PDF export still fails: icons and some chart formatting are missing.
- [x] Thirteenth workbook, `13-edge-cases.xlsx`: `tools/edge-cases.ps1`
- [ ] Before any rollout: confirm on a few approved, anonymized Turacoz workbooks

## Fixes

- `work/combined`: GridCraft 79186cdf with every fix, changes staged, no commits. The editor built from it: `work/combined/dist/web-fonts`,
  shown by the host page at http://localhost:8765/?build=fixed
- `fixes/combined-all-5.patch`: the same changes as one patch against 79186cdf (tree `a0cc2bf8eedc47746fbb8ddd232c277fa6de8212`). `combined-all.patch` and
  `combined-all-2.patch` to `combined-all-4.patch` are the earlier rounds; `A-*` to `D-*` are the first fixes by group.
- Round 4 (2026-12-19): the seven faults from the public workbooks, approved by the project owner ("Fix all seven"). Two agents: group E (B21, B22, B27) in
  `work/e-files`, group F (B23 to B26) in `work/f-editing`; patches `E-*` and `F-*`. `E-B21` still follows an earlier, wrong note: use the combined patch.
  The retest led to B29 (chart sheet lost after a rename), fixed in the same round because the B23 fix exposed it.
  Not fixed: B28 (a date shown as `####` in Aptos Narrow). B30 was fixed in round 5.
- Round 5 (2026-12-20): B30, links on shapes, pictures, lines, charts and equations, approved by the project owner ("Fix the lost links"). One agent in `work/combined`;
  `fixes/G-B30-links-on-objects.patch`, on top of round 4. Found while testing it and not fixed: B32 (shapes lose colours, text formatting and names on saving).
- `fixes/hayro.toml`: cargo setting that the tests of the screen code need (`--config`).
- `fixes/BRIEF.md`: the rules the fixing agents worked under. `work/a-print` to `work/d-editing`: their copies.
- Faults that only the retest showed (`spec/observed-behaviour.md`, from "Seen in the first combined build" on): B2a, B2b, B13a, B17, B18, B19,
  B20 were in GridCraft already; B5a was caused by the first version of our chart fix.
- One existing GridCraft test fails on purpose: `getpivotdata_follows_rows_and_columns_edited_inside_the_report` expects rows to be inserted and
  deleted inside a pivot table. Excel refuses that, and such files could be unreadable in Excel. Its authors have to decide, so it was not changed.
- Three existing tests were changed: two expected chart and text formatting to be lost; in a third file a sample pivot table was moved down two rows,
  because it had a filter and no room for it.

## Repeating the checks

1. `python host/server.py`, open http://localhost:8765/?build=fixed&hidden=1 and run `pilot.everything("<prefix>")` in the browser console.
   `hidden=1` keeps the editor drawing while its tab is in the background. Without `build=fixed` the original GridCraft is tested.
2. `sh tools/check-build.sh <prefix>` opens everything in Excel and writes `results/<prefix>*`. It covers 32 saved files, 25 unusual edits
   (`host/risky.js`), 11 PDFs and 96 files saved after 12 random edits each (`host/fuzz.js`; the same numbers give the same edits).
3. `tools/open-check.ps1` tries a refused file again in a new Excel: pivot tables refresh on opening and can leave Excel busy for the next file.

## Public workbooks (2026-12-19)

- 17 files in `workbooks/public/originals` (read-only, checksums in `SHA256SUMS.txt`); where each came from: `workbooks/public/SOURCES.tsv`.
  None has macros. They are for testing on this PC; their licences were not checked for passing them on.
- Result: Excel opens all 46 files saved from them. Values match Excel in 15 of 16; `31-dosing-evidence.xlsx` cannot be compared, because Excel
  refuses the published file. Seven new faults, B21 to B27 in `spec/observed-behaviour.md`; fixed the same day, see "Round 4" under Fixes.
- Repeat: `python -I host/server.py --public`, open http://localhost:8766/?build=fixed&hidden=1, set `pilot.closeAfter = true` and run
  `pilot.testAll("roundtrip")`, then `"edited"` and `"structural"`. Then `python -I tools/public-check.py 12` (Excel, about 25 minutes) and
  `python -I tools/public-format.py roundtrip` (formatting of every cell, straight from the files). Results: `results/public/`.

## Extra workbooks for round 4 (2026-12-19)

- `workbooks/extra/originals`: four small files made by `tools/make-extra.ps1`: 41 (option buttons and other linked controls, loose and grouped), 42 (grouped charts,
  labels from cells, page breaks, lines), 43 (a grouped chart on a protected sheet with labels from another sheet), 44 (a chart sheet).
- Repeat: `python -I host/server.py --extra`, open http://localhost:8767/?build=fixed&hidden=1, set `pilot.prefix` and `pilot.closeAfter = true`, run `pilot.testAll(...)` for
  `roundtrip`, `edited`, `structural`, and with the same name as third argument for `edges`, `values`, `values2`, `values3`, `unhide`. Then
  `bash tools/extra-check.sh <prefix>`; for the three public files with controls or grouped charts also `bash tools/public-objects.sh <prefix>`.
- Keep the tab that is saving in front and save one set after the other: hidden tabs slow each other down until the editor no longer answers in time.
- Build caches: two copies of the source must not share one `target/` folder; cargo then reuses parts of the other copy.

## Final retest of round 4 (2026-12-19, tree cb35a718, files saved under `r5-` and `fixed5-`)

- Build: `work/combined/dist/web-fonts` (wasm `gridcraft-web-7e5483ebb4aefea3`). Automated tests: 5,436 pass, 6 fail (the six known ones), 5 ignored. No existing test was changed in this round.
- Excel opened every file: main set 32, unusual edits 25, random edits 96, public 48, extra 22. No value differs in the 16 comparable public workbooks.
- Main set: no difference from round 3. Public formatting: as in the first build of this round, and the chart sheet in 25 is now kept.
- Random edits: the editor stopped answering for 7 runs in a row (seed 7, first seven workbooks) while up to 15 Excels were running. The same seven runs, repeated with the
  same edits, took about 1.5 s each and their files open. Cause found in round 5: the test browser pauses a tab that nobody uses (see below).
- Speed, 20,000 rows, quiet PC, five runs each: opens in 0.47 to 0.80 s in the original and 0.43 to 0.82 s with the fixes; saves in 0.25 to 0.31 s and 0.26 to 0.32 s.
- Known and not fixed at that time: B28, B30, B31 in `spec/observed-behaviour.md`. B30 (links on shapes lost without a warning) breaks the brief's rollout rule.
- Excel reports the size of grouped charts in workbook 42 differently from run to run; the sizes stored in the files are the same.

## Round 5: links on objects (2026-12-20, tree a0cc2bf8, files saved under `r6-` and `fixed6-`)

- Build: `work/combined/dist/web-fonts` (wasm `gridcraft-web-c5c49ed47fd2ee91`). Automated tests: 5,444 pass (8 new), the same 6 known ones fail, 5 ignored.
  One test helper changed: it now accepts links to a place in the workbook (`#Summary!A1`).
- New workbooks in `workbooks/extra/originals`: 45 (20 links on shapes, pictures, a text box, a line, a chart, a group and parts of a group; `tools/make-links.ps1`), 46 (links on a
  waterfall and a funnel chart; `tools/make-links-2.ps1`), 47 (45 with two kinds of links that GridCraft can't keep; made from 45 by script).
- Excel's own behaviour: it never rewrites such a link, whatever is renamed, inserted or deleted (`tools/links-expected.sh`).
- Result (`results/round5/`): before the fix every link outside a group was gone. Now every link in 45 and 46 equals Excel's own result after seven kinds of edits, except that Copy Sheet
  leaves out groups with their links (warned). All 31 links in the public workbooks are kept, after edits too. Following the 34 links to places in 32 and 45 in Excel leads to
  the same cells as in the originals. 47 gives a warning on opening and on saving.
- Excel opened every file without a repair: main 32, unusual edits 25, random edits 96, public 48, extra 35. The 153 files from our own workbooks are the same, byte for byte, as in round 4;
  the public ones differ only in the drawings with links and in `TODAY()` (`tools/parts-diff.py`).
- Speed, workbook 32, quiet PC, seven runs each: opens in about 0.5 s and saves in about 0.18 s, before and after the fix.
- Nine random-edit runs stopped for nine minutes. They went on at the moment the tab was used again, and took 1.5 s each when repeated: the test browser pauses an unused tab, GridCraft
  was not stuck. Touch the tab every few minutes during `pilot.everything`.
- Clicking a linked object in GridCraft does nothing; the links work when the file is open in Excel.
- Known and not fixed: B28, B31 and B32. B32 (shapes and text boxes lose colours, bold text, outlines and names, without a warning) is visible in public workbooks 24, 29 and 32 and breaks the
  brief's rollout rule. Pictures of before and after: `results/round5/look/*-side.png`. The original does this too.
- Repeat: as for the extra workbooks above, plus `links`, `links2` and `links3` in `pilot.testAll`, then `bash tools/links-check.sh <prefix>`.

## Round 6: look, place, order and names of objects (2026-12-20, tree 5feaf8af, files saved under `s1-` and `fixed9-`)

- Build: `work/combined/dist/web-fonts` (wasm `gridcraft-web-9d0bba31b968bfb1`). Patches: `fixes/H-B32-look-of-objects.patch` (this round), `fixes/combined-all-6.patch` (everything against
  upstream); both checked to reproduce the tree. Automated tests: 5,526 pass (82 new), the same 6 known ones fail, 5 ignored. Eight existing tests were changed; they expected the old losses or stacking by kind.
- Five passes by the fixing agent: look and place; stacking order and chart names; description and flags of charts; invalid XML; buttons. The last four came from retesting.
- Buttons: `tools/look-compare.py` skips objects inside `mc:AlternateContent`, so it missed that buttons, scroll bars and spin buttons lost their look. `tools/wrapped-compare.py` compares those blocks;
  in the public workbooks all 84 were the same already. Workbook 50 (`tools/make-button-fonts.ps1`, check: `tools/buttons-check.sh <prefix>`) now looks the same in Excel, also after edits.
- Copying a sheet with kept controls and buttons doubled the buttons in Excel, because two sheets used the same block of VML shape numbers. Fixed; `tools/vml-ids.py` checks this in every saved file.
- Before: of 45 shapes and pictures in the public workbooks 1 came back as it was, of 44 in the new workbook 48 none. Unedited charts and shapes changed size (7 of 50 public objects, one chart in 10).
  After: all 45 and all 88 in the extra workbooks are the same; all 160 objects in all sets keep place, stacking order, name, description and flags (`tools/look-check.sh <extra/public prefix> <main prefix>`).
- After six kinds of edits workbook 48 equals Excel's own result, except for details that show nowhere (a written-out left alignment, the format of an empty text end).
- Found in the retest and fixed: the first build made Excel refuse workbook 41 (spin button), because of an undeclared prefix in the drawing. `tools/xml-check.py` now checks every saved part;
  a new note beside buttons had the same fault and is fixed too.
- Excel opened every file without a repair: main 32, unusual edits 25, random edits 96, public 48, extra 52. The main sets were checked with an earlier build of this round;
  the final build saves them byte for byte the same (`tools/parts-diff.py`). Of the public files only 25 changed since the full comparison (numbers of its notes); it was compared again. Values match in all 16 comparable public workbooks (day counts from `TODAY()` are one higher, because the Excel side dates from 2026-12-19).
- Printed pages compared with the originals (`tools/book-pdf.ps1`, `tools/page-diff.py`): the same in eight of eleven workbooks; 29, 32 and 34 differ by shifted columns or rows only (B33).
- Speed, quiet PC, round 5 build against this one: workbook 32 opens in 0.44 s in both; the 20,000-row log opens in 0.43 s and saves in 0.18 to 0.19 s in both.
- Still simplified on screen and in GridCraft's own PDFs, though kept in the file: other forms than rectangles, gradients, shadows, dashes, cropping, formats of single words.
- Known and not fixed: B28, B31, B33 (sizes of columns and rows), B34 (parts of the theme); option buttons and groups not drawn; a copied sheet leaves out groups, check boxes, option buttons and lists (warned).
- New workbooks: 48 (`tools/make-shapes.ps1`), 49 (`tools/make-chart-flags.ps1`). Excel's own results for the same edits: `tools/shapes-expected.ps1`, `tools/flags-expected.ps1`.

## Round 7: column widths, row heights and theme (2026-12-20, tree aaa9ff86, files saved under `s2-` and `fixed10-`)

- Build: `work/combined/dist/web-fonts` (wasm `gridcraft-web-d6ed16ddf29dd63e`). Patches: `fixes/I-B33-column-and-row-sizes.patch`, `fixes/I-B34-theme.patch`, `fixes/combined-all-7.patch` (everything against
  upstream); all three checked to reproduce their tree. Automated tests: 5,544 pass (18 new), the same 6 known ones fail, 5 ignored. Two existing tests were changed; they expected the old losses.
- Sizes as Excel shows them (`tools/sizes.ps1 -List`): 0 of 16 measured public workbooks differ now, 8 did before. Stored sizes (`tools/sizes-compare.py`): only `x14ac:dyDescent` is left out on purpose, see B33.
- All 21 single edits of workbook 51 (`host/sizes.js`, `tools/sizes-check.sh <prefix>`): rows and columns as in Excel's own result, except `width`, `narrower`, `autofitCol` and `unhideCol`, where GridCraft measures text or characters in its own way.
- Themes (`tools/theme-compare.py`): all 40 workbooks keep theirs byte for byte, also the two pictures of workbook 52. After theme commands only what was chosen changes. A shape drawn in Excel (`tools/new-shape.ps1`) has the default look again.
- Excel opened every file without a repair: main 32, unusual edits 25, random edits 96, public 48, extra 85. Values match in the 16 comparable public workbooks; the comparison lists changed only by size differences that are gone.
- Printed pages: 16 of 18 compared workbooks are the same, now also 29 and 34. 25 differs on one page (a label about 2 pixels to the side, as in round 6). 32 differs on 11 of 134 pages.
- Correction to round 6: the pages of 32 did not differ by shifted rows only. Cell borders are missing there, in the original GridCraft build too. Cause and test: B36 in the spec.
- New comparison of everything in `styles.xml` per cell (`tools/styles-compare.py`, `tools/cell-links.ps1`, `tools/cf-compare.py`, `tools/cf-rules.py`) found B35 and B36. Both are silent, older than our fixes, and not fixed.
- One chart in a group was once measured as 300x200 instead of 297x212. Measured again, original and saved file are both 300x200, so it is noise of the measurement.
- Speed, quiet PC, five runs each, round 6 build against this one (medians): 20,000-row log opens in 0.49 and 0.50 s, saves in 0.26 and 0.27 s; workbook 32 opens in 0.50 s and saves in 0.18 s in both.
- New workbooks: 50 (`tools/make-button-fonts.ps1`), 51 (`tools/make-sizes.ps1`), 52 (a theme with pictures). Checksums of all originals are unchanged (13, 17, 12).
- Known and not fixed: B28, B31, B35, B36, and what round 6 lists as simplified or left out.

## Round 8: cell borders in rules and named styles (2026-12-20, tree 6ada80a5, files saved under `t1-` and `fixed11-`)

- Build: `work/combined/dist/web-fonts` (wasm `gridcraft-web-c4da99220b821409`); the round 7 build is kept in `results/round8/web-fonts-before`. Patches: `fixes/J-B36-rule-lines.patch`, `fixes/J-B35-named-styles.patch`, `fixes/combined-all-8.patch` (everything against
  upstream); all three checked to reproduce their tree. 266 files, about 18,300 lines outside tests and docs. Automated tests: 5,565 pass (21 new), the same 6 known ones fail, 5 ignored. No expectation of an existing test was changed; eleven test files only got the new empty table field.
- New workbooks: 53 (`tools/make-styles.ps1`, named styles, a table, heading font, apostrophes) and 54 (`tools/make-rule-lines.ps1`, rules that set, take away or leave lines, fills and colours). Excel's own results for 26 single edits of 53 and 9 of 54 are in `results/round8/try`.
- Single edits in GridCraft (`host/styles.js`, `tools/styles-check.sh <prefix>`): workbook 54 looks the same as Excel's own result in all 136 cells of all six edits (before: wrong in 9 kinds of rules). Workbook 53 matches Excel's own result in all 21 edits, apart from writing the same colours in another form (a solid fill with an automatic background colour, a tint of 0.8 instead of 0.79998).
- Styles followed in Excel (`tools/style-follow.ps1`): after changing the Currency style or the heading font, saved cells of 33, 37 and 53 change with it as in the original. Before the fix they kept the old look.
- Public workbooks (`tools/styles-compare.py`): workbook 33 now loses no cell format (9,113 before); table links of 02, 11, 33 and 53 are kept. What still differs is the same look written another way (rounded tints, palette colours written as their RGB value, defaults written out), as in round 7.
- Printed pages: 16 of 18 compared workbooks the same, and 53 and 54 too. 25 differs on one page as before. 32 now differs on 3 of 134 pages (11 before): only the icons of the nine icon rules GridCraft already warns about.
- Excel opened every file without a repair: main 32, unusual edits 25, random edits 96 (three runs stopped because their tab was in the background and were run again), public 48, extra 118. Values and comparison lists as in round 7; in 32 five rule differences are gone. Sizes and all 40 themes as in round 7.
- Speed, quiet PC, five runs each, round 7 build against this one (medians): 20,000-row log opens in 0.45 and 0.46 s, saves in 0.19 s in both; workbook 32 opens in 0.46 and 0.45 s, saves in 0.11 s in both.
- Checksums of all originals are unchanged (13, 17, 14).
- Not kept or not followed, by the agent's report (silent, small): table formats and header or total styles after edits other than a whole-column style; a cell style name that is missing from the workbook; extras of `cellStyle`; cells' styles in `.xls` files. Known and not fixed: B28, B31.

## Test app for colleagues (2026-12-20)

- Private Claude page "Turacoz Sheets test": https://claude.ai/artifact/MdFJdBW68izktXAx1saHk1 (owner only until the owner shares it from the page).
- Files in `app/`: `index.html` (written by the observer session: a toolbar, open and save through GridCraft's `data-host="page"` events, saves offered through the page's `downloads` capability), the round 8 build's JS and snippet unchanged, licences. The 58 MB program is stored as the zip asset `gridcraft-wasm.zip` (`/_blob/08c49944a48b37883beb6970c842aff9`) and unpacked in the browser.
- Checked locally (`turacoz-app` in `.claude/launch.json`): the editor starts, a workbook opens, and a save hands over the file. Not yet checked on claude.ai itself.

## Clean-room split

GridCraft's `AGENTS.md` (rule 23) and its clean-room standard say one agent session must not both operate
Excel and write code. The session that ran these tests operated Excel, so:

- The first regression tests it wrote were withdrawn from the clone. `results/withdrawn-observer-tests.patch`
  keeps them for the record only. Do not apply or submit that patch.
- `spec/observed-behaviour.md` describes the observed behaviour. A separate agent, with no access to Excel or to
  the results, wrote the regression tests in the clone from it.
- Fixes must also be written by a session that does not operate Excel. Nothing has been committed or pushed.
