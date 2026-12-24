# Observed behaviour: GridCraft 79186cd against desktop Excel

Written by the observer session, which operated Excel on workbooks generated for this pilot. It
describes behaviour only and holds no Excel output, following sections 1 and 2 of the Craft clean-room
standard. Whoever writes code or tests from it must not operate Excel, and must not read the observer's
`results/`, `workbooks/` or `tools/` folders.

"Expected" is what a person sees in Excel. "Today" is what GridCraft does at the commit above.

## B1. Formatting of part of a cell's text
- Input: a cell whose text has one bold, red word among plain words. Open the .xlsx and save it, with no edits.
- Expected: the word is still bold and red after saving.
- Today: the whole cell becomes plain. Nothing is reported on opening or saving.
- Acceptable: the formatting is kept, or the loss of text formatting is reported to the user. A warning
  about something else does not count.

## B2. Printing numbers and dates in columns that fit them
- Input: Calibri 11 (also seen with Aptos Narrow 11). A date formatted `dd-mmm-yyyy` in a column whose width
  **stored in the .xlsx file** is 11.3671875 (80 pixels), and an amount of about 62,000 in the rupee accounting
  format with two decimals in a column whose stored width is 12.734375 (89 pixels). These are the widths a user
  gets by autofitting the columns. Stored widths include the cell's padding, so they are larger than the
  width in characters that the user interface shows.
- Expected: the date and the amount print in full.
  Seen for 50 dates from January to August, March and May among them, on screen and in print.
  The observing PC used 250% display scaling, where Excel drew the date column about 86 pixels wide (at 100%).
  Behaviour on a PC without scaling was not observed.
- Today: the PDF shows `####` for the date and for most amounts. The editor's grid does the same on the web build.
- A number in a column that really is too narrow must still print as `####`.

## B3. Characters such as the rupee sign in a PDF
- Input: a cell holding an amount with the sign ₹ (U+20B9).
- Expected: the sign is visible in the PDF on any reader.
- Today: the sign is missing when the PDF is viewed. The PDF sets it in a font that it names but does not embed,
  and that font does not have to contain the sign. The export reports nothing.
- Acceptable: the PDF draws the sign from something it carries itself, or the export reports the problem.

## B4. Pages of a sheet whose last used column is hidden
- Input: data fills the width of one page; the next column is empty; the one after holds cell text and is hidden.
- Expected: one page across. Empty columns before a hidden last column add no pages.
- Today: an extra blank page is produced for each page of rows.

## B5. Values stored in a chart that was not edited
- Input: a chart over cells B2:B4. Change B2, then save. The chart itself is not touched.
- Expected: the values stored with the chart in the file match the cells.
- Today: the chart part is written back as it was read, so it stores the value B2 had before the edit. Excel
  recalculates on opening; programs that read the stored values show old numbers.
- The chart's formatting must still survive.

## B6. Axis limits after a small chart edit
- Input: a chart whose value axis has a fixed minimum and maximum. Change only the chart's title, then save.
- Expected: both limits stay.
- Today: they are dropped, without a warning. Renaming a sheet that the chart refers to does the same.

## B7. Data labels after a small chart edit
- Input: a chart with two series; only the first shows values as data labels. Change only the title, then save.
- Expected: labels on the first series only.
- Today: the second series gets labels too.

## B8. Cell formats of an inserted row
- Input: a cell has a number format set on the cell itself (not on its row or column). Insert a row directly below it.
- Expected: the new cell below has the same number format ("format same as above" is the default).
- Today: the new cell is General, so dates and amounts typed there look wrong.
- The same holds for an inserted column: its cells should take the formats of the column to the left, such as the
  header's bold text and fill. Today they are plain.

## B9. Table slicers
- Input: a workbook with a table and a slicer on one of its columns (parts described in the public [MS-XLSX]
  specification: slicers, slicer caches, table slicer cache). Open and save.
- Expected: the slicer is still in the file.
- Today: the slicer parts are dropped. A message appears on opening, none on saving, and a defined name for the
  slicer is left behind with the value #N/A.

## B10. What-if data tables
- Input: a sheet with an input cell, a formula that depends on it, and a one- or two-variable what-if data table
  (stored in the .xlsx as a cell formula of type `dataTable`, described in ECMA-376). Open, change an input that
  changes the results, then save.
- Expected: the results in the table follow the change, and the table is still live in the saved file.
- Today: the results keep their old values, and the saved file holds them as plain numbers with no table formula.
  A message appears on opening. Nothing marks the numbers as out of date after the edit, or on saving.
- Acceptable: the table stays live; or the table's definition is kept in the file so that Excel can recalculate it,
  and the user is told that the numbers on screen are out of date.

## B11. Hindi (Devanagari) text in a PDF
- Input: a cell holding a word such as "परिणाम".
- Expected: the word is visible in the PDF on any reader.
- Today: the text is blank in the PDF, although the editor shows it on screen. The export reports nothing.
- Acceptable: the PDF draws the word from something it carries itself, or the export reports the problem.

## B12. Remove Duplicates in a table
- Input: a table in which some rows repeat the value of one column, and a formula outside the table that counts the
  distinct values of that column through a structured reference, such as `=ROWS(UNIQUE(T[Key]))`.
  Remove duplicates on that column.
- Expected: the table gets shorter by the number of rows removed, and the count stays the same.
- Today: the table keeps its old size with empty rows at its end, and the count goes up by one because the empty
  rows count as a value.

## B13. Sorting text with accented letters
- Input: the column "Safety", "Étude", "Efficacy", sorted from A to Z.
- Expected: Efficacy, Étude, Safety. Accented letters sort with their base letter.
- Today: Efficacy, Safety, Étude. Rows stay whole; only the order differs.

## B14. Resize Table over a new row
- Input: a table with a calculated column. Make the table one row longer with the Resize Table command.
- Expected: the calculated column's formula is filled into the new row.
- Today: the new row's cell in that column is empty. Typing directly below the table does grow it and fill the formula.

## B15. Conditional formatting of a copied row
- Input: rows 2 to 5 have a conditional formatting rule with a relative formula, such as `=$A2>10` with a red fill.
  Copy row 5's cells, paste them into row 6, and give A6 a value that meets the rule.
- Expected: row 6 is red too. A normal paste carries the rule, adjusted to the new row, like the other formats.
- Today: row 6 has the other formats and the dropdown lists, but no rule. Nothing is reported.

## B16. Data bars with a gradient
- Input: numbers with Excel's default data bar rule: a gradient bar whose settings are partly in the Excel 2010
  conditional format extension (x14, described in the public [MS-XLSX] specification). Open and save, no edits.
- Expected: the bar's gradient, length limits, border, axis and negative-value settings are still in the saved file.
- Today: the extension is partly skipped and only a solid fill setting is kept. Reported on opening.

## Added after the first fixes: edge cases seen in Excel

- **B12, formulas outside the table.** Table A1:C7 plus a totals row, two of six data rows are duplicates and get removed. `=A5` elsewhere still
  says `=A5` and shows what is now in A5. `=COUNTA(A2:A7)` becomes `=COUNTA(A2:A5)`. A formula that pointed at the table's last data row
  (`=A7`) does not become `#REF!`: it ends up on an empty cell below the shortened table and shows 0. Expected: no reference outside the table turns
  into `#REF!` because of Remove Duplicates. Values below the table stay where they are and references to them are unchanged.
- **B14, rules.** Resizing a table over one more row also extends a conditional format that covered the whole data part of a column (C2:C4 to C2:C5).
- **B8, under a header.** A row inserted directly under a table's header takes the formats of the table's data rows. A cell in the same inserted row but
  outside any table takes the bold text and fill of the header cell above it.
- **B13, full order.** Ascending: (x), _a, 10, A 1, a1, Ångström, Coat, coop, co-op, cot, email, e-mail, Emil, emile, Émile, émile, emu, Eric, its, it's, Zebra.
  Hyphens and apostrophes only break ties. This part of the order is optional.

- **B2, narrowest column that still shows the value**, measured in Excel at 100% zoom on a display with 250% scaling (240 dpi); widths in 96-dpi
  pixels, general alignment right, 11 pt. One pixel less shows `####`.

  | Font | Text | Plain | Bold | Plain, indent 1 |
  | --- | --- | --- | --- | --- |
  | Calibri | 15-May-2026 | 80 | 80 | 89 |
  | Calibri | ₹62,345.50 | 68 | not measured | not measured |
  | Calibri | 96% | 29 | not measured | not measured |
  | Aptos Narrow | 15-May-2026 | 78 | 78 | not measured |
  | Aptos Narrow | 96% | 30 | not measured | not measured |

  So a bold date must show in full at 80 pixels in Calibri, and an indent of 1 costs 9 pixels.

## Seen in the first combined build (web editor, PDF export), 2026-12-18

- **B2a. Dates with the regional separator.** The files store `dd/mmm/yyyy`; Excel replaces each `/` with the Windows date separator, which is `-` on
  an Indian PC, and shows `18-May-2026`. The columns were autofitted to that text. GridCraft shows `18/May/2026`, which is a little wider, so some
  dates become `####`. Widths Excel needs, in points (column widths: Aptos Narrow 62.7, Calibri 64.8):

  | Text | Aptos Narrow 11 | Calibri 11 |
  | --- | --- | --- |
  | 18-May-2026 | 62.1 | 64.2 |
  | 02-Mar-2026 | 60.9 | 63.0 |
  | 07-Feb-2026 | 60.6 | 60.3 |
  | 04-Jun-2026 | 58.8 | 59.4 |
  | 16-Apr-2026 | 59.4 | 60.0 |
  | ₹ 2,400.00 (format `[$₹-4009]\ #,##0.00`) | 51.6, column 51.9 | 51.0, column 51.6 |

  Expected: every one of these shows in full in those columns, in the grid and the PDF, whichever separator GridCraft draws. Today `18/May/2026`,
  `02/Mar/2026` and similar print as `####` in both fonts, and `₹ 2,400.00` prints as `#######` in the Calibri workbook.
- **B2b. Rotated dates.** Header cells with the format `d mmm`, text turned 90 degrees, in columns 20.4 pt wide and a row 35.1 pt high. Excel shows
  `3 Aug`, `10 Aug`. Today the PDF prints `##` in all 21 cells: the fit is judged by the column width, though the text runs along the row height.
- **B17. Short texts are cut in the PDF.** In Aptos Narrow 11 Excel shows `PUB-001` in full in a 43.2 pt column, `Client E` in 39.3 pt and
  `Writer B` in 39.6 pt, each with a filled cell to the right. The PDF prints `PUB-00`, `Client`, `Writer`: the last character that tells the entries
  apart is gone, with no sign of it. Headings that wrap between words in Excel break inside a word (`Worki/ng days`). Cause: the substitute font is
  wider than the named one. Expected: a text that fits its cell in the named font is not cut in the PDF or the grid, and wrapping breaks where the
  named font would break. A text that is too long for its cell in Excel is still cut there.

- **B13a. Punctuation order.** Observed in Excel with pairs of texts; the Sort command, `SORT()` and the operators `<`, `=`, `>` always agreed:
  - `coop` < `co-op` < `coos`; `its` < `it's` < `itt`; `email` < `e-mail`; `a` < `-b` < `c`; `ab` < `a-c`. So hyphens and apostrophes are skipped at first
    and only break ties, and then the text without them comes first. None of these pairs is equal.
  - `a b`, `a.b`, `a_b`, `a(b` and `a/b` all come before `ab`. Other punctuation and spaces come before digits and letters.
  - `Dose–response at 5 µg/mL [6]` comes before `... [66]`, and `[10]` before `[100]`: the closing bracket comes before any digit. Today GridCraft
    has these the other way round (24 of 120 rows in the literature list are in another place for this reason).
  - Microsoft publishes the order of the characters in its support article on sorting data in a range or table.
  - `e` < `é` < `f`, also with the operators.

- **B18. A renamed table or column makes a file Excel refuses.** Table `Deals` (A1:J62, totals row) with two calculated columns:
  `Deals[[#This Row],[Value]]*Deals[[#This Row],[Probability]]` and `Deals[[#This Row],[Due]]-DATE(2026,12,1)`. The table is renamed to `Pipeline`, two
  headers are changed and the sheet is renamed; then the file is saved. The cell formulas follow the new names, but `calculatedColumnFormula` in
  `xl/tables/table1.xml` still says `Deals[...]`. Excel does not open that file. The same part also keeps the old column name when only a header
  used by such a formula is changed (`Value` to `Amount`). The upstream commit does the same; the fixes did not cause it.
  Expected: the stored formulas of a table follow every rename of a table or column, as the cell formulas do, and the file opens without a repair.

- **B18, confirmed step by step.** Excel refuses the file after only renaming the table, and after only changing one header that a calculated column uses
  (`Value` to `Amount`). Both also happen with the upstream commit.
- **B5a. Errors in a chart's stored values make a file Excel refuses.** New with the fixes. A line chart (two series, categories `Forecast!$B$1:$M$1` with the
  format `mmm yy`, values in rows 2 and 6). Two ways to get there: a word typed into the first category cell, so the other eleven dates become `#VALUE!`; or a
  deleted input, so the whole second series becomes `#REF!`. GridCraft then writes `<c:v>#VALUE!</c:v>` or `<c:v>#REF!</c:v>` inside `c:numCache`, and Excel
  does not open the file. With those points left out, or written as `#N/A`, the same file opens.
  What Excel writes itself: a `#REF!` among the values of a series is stored as `0`. When a category cell holds text, the categories become a `c:strCache`
  with the word and the `#VALUE!` texts as strings; the chart still opens.
  Expected: no change of cell contents (text, errors, empty cells, booleans) can make the stored values of a chart invalid.

## B19. Rows, columns and cells of a pivot table
Also happens with the upstream commit. Workbook `03-pivot-report.xlsx`: on `Pivot`, `FeePivot` has its table in A4:E9 and its filter above it, so with the filter
it takes A2:E9 (row 2 filter, row 3 blank). On `Pivot2`, `HoursPivot` takes A3:C24 and has no filter.
GridCraft lets the user delete rows or columns that cut through a pivot table. After rows 2:3 of `Pivot` are deleted it saves the table at A2 and still says it has a
filter above it, for which there is no room; Excel refuses the file. With the same file and the table placed at A5, Excel opens it.
What Excel does (the block is the table together with its filter rows and the blank row between them):

| Action | Excel |
|---|---|
| delete row 1 of `Pivot` (above the block) | allowed, the block moves up |
| delete row 2, row 3, rows 2:3 or row 5 of `Pivot` | refused, nothing changes |
| delete column A or column B of `Pivot`, column A of `Pivot2` | refused |
| delete rows 1:30 of `Pivot`, columns A:F of `Pivot2` (the whole block) | allowed, the pivot table is gone |
| delete rows 1:2 of `Pivot2` (above the block) | allowed |
| insert a row at row 2 of `Pivot` (above the block) | allowed, the block moves down |
| insert a row at row 5 of `Pivot` (inside the block) | refused |
| clear A4 of `Pivot` (part of the block) | refused |
| clear A1:H40 of `Pivot` (the whole block) | allowed, the pivot table is gone |

The message says that the change can't be made for the selected cells because it will affect a pivot table. Use our own words for it.

## B20. A deleted range inside conditional sums and counts
Also happens with the upstream commit. After the column that `=COUNTIF(Deals[Region],A2)` searches is deleted, the formula is `=COUNTIF(#REF!,A2)`. Excel shows
`#REF!`; GridCraft shows 0, which looks like a real answer.
Cells: A1:A3 hold 1, 2, 3; B1:B3 hold x, y, x; D1 holds `=#REF!`; D2 holds `=1/0`.

| Formula | Excel | GridCraft |
|---|---|---|
| `=SUMIF(#REF!,"x",A1:A3)`, `=COUNTIF(#REF!,"x")`, `=COUNTIFS(#REF!,"x")` | `#REF!` | 0 |
| `=AVERAGEIF(#REF!,"x",A1:A3)` | `#REF!` | `#DIV/0!` |
| `=SUMIFS(A1:A3,#REF!,"x")`, `=SUMIFS(#REF!,B1:B3,"x")`, `=SUMIFS(A1:A3,B1:B3,"x",#REF!,"x")` | `#REF!` | `#VALUE!` |
| `=AVERAGEIFS(A1:A3,#REF!,"x")`, `=AVERAGEIFS(#REF!,B1:B3,"x")`, `=MAXIFS(A1:A3,#REF!,"x")`, `=MINIFS(#REF!,B1:B3,"x")` | `#REF!` | `#VALUE!` |
| `=SUMPRODUCT(#REF!,A1:A3)` | `#REF!` | `#VALUE!` |

These already agree and must stay as they are: an error as the criterion matches nothing, so `=SUMIFS(A1:A3,B1:B3,#REF!)`, `=SUMIF(B1:B3,#REF!,A1:A3)`,
`=SUMIF(B1:B3,D2,A1:A3)`, `=COUNTIF(B1:B3,#REF!)` and `=SUMIFS(A1:A3,B1:B3,D1)` give 0; `=SUMIF(B1:B3,"x",#REF!)` gives `#REF!`; `=COUNT(#REF!)` gives 0 and
`=COUNTA(#REF!)` gives 1; `=COUNT(D1)` gives 0 and `=COUNTA(D1)` gives 1.

## Not for tests (minor or already reported on opening)
- Fixed axis limits are not applied to the chart on screen.
- A PivotChart's width changes after a refresh.
- Digit grouping follows 1,234,567 rather than the regional setting of the PC (12,34,567).
- A chart axis's own number format, and a dashed line on a series, are not shown on screen or in the PDF. Both are
  still in the saved file when the chart was not edited.
- Names given to pictures and text boxes are replaced by generic ones on saving.
- TEXT(...,"#,##0.00") groups digits as 1,234,567 rather than by the PC's regional setting.

# Seen with public workbooks (2026-12-19)
Seen with the third combined build. B21, B22, B23 and B25 also happen with the upstream commit. Approved for fixing by the project owner on 2026-12-19.

## B21. Option buttons linked to a cell bring the old answer back
- Input: a sheet with five option buttons in a group, linked to D15. The first is chosen, so D15 holds 1. Other sheets have formulas on D15.
- Steps: type 3 into D15, save, open the file in Excel.
- Expected: D15 is 3 and the third option button is chosen. In Excel, typing into the linked cell also moves the choice.
- Today: the cell is saved as 3, but the first option button is still saved as chosen. Excel then sets D15 back to 1 on opening, and after recalculation
  the formulas follow. Nothing is reported.
- The choice is stored twice in the file: in `xl/ctrlProps/ctrlPropN.xml` (`objectType="Radio"`, `checked`, `firstButton`, `fmlaLink`) and in the older
  VML drawing (`x:Checked`, `x:FmlaLink`). In the workbook where this was seen each set of buttons sits inside a grouped object. In other files the
  buttons sit loose inside a group box (`objectType="GBox"`), and only the first button of a set carries `firstButton` and `fmlaLink`.
- (Corrected 2026-12-19.) What Excel does when a value is typed into the cell linked to a set of three buttons, with 3 chosen before: 2.6 chooses the second
  button and TRUE the first, `=1+1` the second (the formula stays); 0, 7, -1, an empty cell or `=NA()` leave no button chosen; text leaves the choice as it was.
  In the open workbook the cell always keeps what was typed. The other sets on the sheet are not affected.
- What Excel does when it opens a file in which no button of the set is stored as chosen: an empty cell stays empty and 0 stays 0, but any other content
  is replaced by 0. Tried with abc, 7, 2.6, TRUE and `=1+1`: all became 0, the formula too. With the matching button stored as chosen, 2.6, TRUE and `=1+1` stay.
  Excel's own files have the same weakness: 7, -1 and `=NA()` saved by Excel come back as 0, and abc comes back as the old choice.
- Tried later: FALSE and `=1-1` in a linked cell, with no button stored as chosen, are both kept by Excel on opening (the formula stays a formula). Saving must not
  warn about them. 0.5 is kept too. A formula that gives empty text (`=""`) is replaced by 0.
- So: 2.6, TRUE and formula results must choose the button they choose in Excel. For content no button can stand for (text, errors, 7, -1), the cell will change
  when Excel opens the file whatever is stored; saving should name the cell and say so.
- A linked cell can also change through a formula elsewhere, paste, fill, undo, sorting or deleting rows above it (the link then moves with the cell).
- Check boxes, drop-down lists, list boxes, spinners and scroll bars were tried with a cell that differs from the stored state: Excel keeps the cell's
  value and moves the control, so nothing is lost there. Only option buttons override the cell.
- A control's link can name its sheet and be relative, for example `SUMMARY!$B8`. After the sheet is renamed to Overview, Excel shows `Overview!$B8`. After a row is
  inserted above, links move down with their cells, for loose controls and for controls in a group alike; the choices stay right.
- Seen in a second workbook: four sets of option buttons linked to E2 to E5 (two loose, two grouped), a check box, two lists and a spinner linked to E6 to E9.
  Insert a row at 4, save, open in Excel. Expected: the links of E4 to E9 are now E5 to E10. Today: the spinner's moved, all the others still name the old
  cells, so Excel writes the old choice 1 into the new empty cell E4 and overwrites E5.
- Same workbook, opened and saved without edits: the drawing holds each loose control a second time as a shape marked `hidden="1"` with an
  `a14:compatExt` that names the control (inside `mc:AlternateContent`). Today these come back as ordinary visible shapes, so Excel shows a plain box with
  the same caption over each of the 13 loose controls. Expected: the controls once, and no extra shapes.
- Expected of the fix: on saving, the stored choice of each set agrees with its linked cell, in both places. If that cannot be done for some set, the user
  is told on saving which cell will change back.

## B22. Charts inside a group of objects
- Input: two charts grouped together on a sheet. Open and save, no edits.
- Expected: the charts are still there. Today: the group and both charts are gone. The message on opening says that a grouped shape was skipped; it
  does not mention charts or that they will be missing from the saved file. Other grouped objects, such as frames around option buttons, are lost too:
  a sheet with 12 groups of buttons comes back with no groups and 60 loose buttons.
- Groups can hold shapes, text boxes, pictures, charts, controls and other groups.
- Charts in a group can read from several areas at once, for example `('PROBAST summary'!$C$5:$F$5,'PROBAST summary'!$J$5)`, and their sheet can be protected.
  After renaming that sheet or inserting a row in the sheet they read from, Excel shows every area updated. A group can also hold another group plus a text box.
- Expected of the fix: a group that the user did not edit is still in the saved file with everything in it, including the chart parts and pictures it uses,
  also after cells are edited, rows are inserted above it, or the sheet its charts read from is renamed. Showing the group on screen is welcome but not
  required; what is not shown must be said on opening, naming charts when there are any. Anything that cannot be kept must be reported on saving.

## B23. Renaming a sheet that a protected sheet refers to
- Input: sheet Data is protected and has formulas on sheet Planning, which is not protected. Rename Planning, or rename Data itself.
- Also tried in Excel: inserting a row in Planning is allowed too, and the formulas on the protected sheet follow. With the workbook structure protected,
  renaming any sheet is refused. Data stays protected throughout.
- Expected: both renames work; the formulas follow. Today: both are refused with "The cell or chart you're trying to change is on a protected sheet."

## B24. Line under an inserted row
- Input: rows 11 and 12 have a thin bottom border and no top border of their own. Insert a row at 12.
- Expected: the new row 12 has the line at its bottom, like the rows around it. Today: the new row has a top border and no bottom border, so there is no
  line between it and row 13. The upstream commit gives the new row no formatting at all; this came with the fix for inserted rows.
- What Excel shows after inserting one row between two rows, seen per case (a line between two cells counts for both):
  - every row has a bottom line only: lines above and below the new row.
  - every row has a top line only: lines above and below the new row.
  - only the row above has a bottom line: the line stays under that row, none under the new row.
  - only the row below has a top line: the line stays over that row, none over the new row.
  - full grid: the new row has all four lines. Columns behave the same way with right and left lines.

## B25. Manual page breaks after inserting a row
- Input: manual page breaks above rows 30 and 60. Insert a row at 4.
- Expected: the breaks move to rows 31 and 61. Today: they stay at 30 and 60.
- Continued in Excel, starting from 31 and 61 and a column break before E: insert at row 31 -> 32 and 62; delete row 32, the break row itself -> that break
  is gone, the other is at 61; delete rows 10 to 12 -> 58; delete rows 50 to 70 -> the break inside is gone; insert a column at B -> the column break is
  before F; delete column F -> gone; insert cells A5:C5 and shift down -> nothing moves.
- A break can apply to part of the width only (`max="13"` in the file). Today `max` is rewritten to 16383 on saving, even without edits.

## B26. Chart labels taken from cells
- Input: a scatter chart whose data labels show text from a range of cells, with dates on the horizontal axis.
- Expected: the text of those cells beside the points, and dates on the axis. Today: the labels show the y values and the axis shows day numbers such as
  45000, on screen and in the PDF. The labels and dates are still in the saved file.
- In the file the labels are the 2012 extension `c15:datalabelsRange` with a `CELLRANGE` field per point and `c15:showDataLabelsRange`; the axis is a value
  axis with a date number format. The chart also has error bars as drop lines and a colour per point; those are missing on screen too.
- If a label cell is edited, the label follows.

## B27. Rows hidden by default
- Input: a sheet whose default is hidden rows (`zeroHeight="1"` in `sheetFormatPr`, with `defaultColWidth="0"`); only the rows in use are listed.
- Expected: the unused rows stay hidden after saving. Today: both settings are dropped, so the empty rows and columns become visible. Not tried upstream.
- In that sheet 237 rows were hidden, most of them only by the default. After saving 64 were. In another sheet the same default is not set and nothing changes.
- Rows inside the used part that are listed as visible stay visible.

# Seen while retesting round 4 (2026-12-19), not part of the approved fixes
## B28. A date in Aptos Narrow shows as ####
- Input: a new workbook in Excel's current default font, Aptos Narrow 11; column A is 10 wide; A3 holds 14 May 2023 with the format `dd mmm yyyy`.
- Expected: 14 May 2023, as in Excel. Today: `#######` on screen and in the PDF. The other dates in the column, such as 15 Mar 2023, do fit.

## B29. A chart sheet disappears when the sheet it reads from is renamed
- Seen with the merged round 4 build. In the workbook of B21 and B23, the chart sheet "Summary" reads `Data!$A$5:$A$16` and three more ranges of Data. Rename Data to
  Lists and save. Expected, as in Excel: the chart sheet is still there, in its place among the tabs, and its chart reads from Lists. Today: the whole chart sheet is
  gone from the saved file, with no message on renaming or saving. Renaming other sheets, or inserting rows in other sheets, keeps it.
- Until B23 was fixed, this rename was refused in that workbook, because Data is protected.
- Expected of the fix: the chart sheet is kept and follows renames, inserted and deleted rows and columns, as charts in groups now do. If one cannot be kept, saving says so.
- Also in a small workbook: sheet Data, a chart sheet that reads `Data!$A$2:$A$7` and `Data!$B$2:$B$7`, sheet Notes. Renaming Data loses the chart sheet, in the upstream commit
  too. Renaming Notes, editing a value, and inserting or deleting a row or inserting a column in Data keep it. In Excel, inserting a row at 3 gives `$A$2:$A$8`, deleting
  row 3 gives `$A$2:$A$6`, and the tab order Data, chart sheet, Notes stays.

## B30. Links on shapes, pictures, groups and charts are lost (fixed in round 5)
Input: a workbook whose drawing objects carry a link. Excel writes it as `a:hlinkClick` inside the object's `xdr:cNvPr`, with a relation in the drawing's `.rels`:
- to a place in the workbook: `Target="#'Site data'!B4"`, `"#Summary!A1"`, `"#Home!A30:C32"` or a defined name, `"#Enrolled"`, with no `TargetMode`;
- to anything else: `TargetMode="External"` with a web address (also with `&`, `%20` and a `#part` at the end), a `mailto:` address, or a relative file name with a place
  in it (`other-file.xlsx#'Data 1'!A1`);
- an optional screen tip in `tooltip`, which may hold `&`.
Excel allows such a link on: shapes, text boxes, pictures, connectors, charts (on the `cNvPr` of the `xdr:graphicFrame`), a whole group (on the group's own `cNvPr`) and single
objects inside a group. Two objects may have the same target.

Today: after opening and saving without any edit, every link is gone from the file, without a message; the objects stay. One public workbook lost all 26 of its navigation
buttons. The upstream commit does the same.

Expected, as seen in Excel:
1. Open and save: every link is still on the same object, with the same target text, the same kind (inside the workbook or external) and the same screen tip. This also holds on
   a protected sheet.
2. Excel never rewrites these links. Renaming the sheet a link points to, inserting a row in that sheet, deleting that sheet, or renaming the defined name all leave the stored
   target text exactly as it was. Do the same, even though the link then points to something that no longer exists. (Links in cells are a separate matter; do not change them.)
3. Inserting rows or columns above or left of the object moves the object, and the link stays on it.
4. Copying a sheet copies the links of every object that is copied. Duplicating an object copies its link with its screen tip.
5. Deleting an object removes its link and leaves the links of the others alone. Undo brings the object back with its link; redo removes both.
6. Moving, resizing or formatting an object, changing its text, or changing a chart's type, title or data keeps its link.
7. The saved file opens in Excel without a repair: every `r:id` has its relation, no relation id is used for two different things in one drawing part, and targets are escaped
   correctly (also when several objects share one target).
Anything that cannot be kept must be reported when saving, in the app and in automation results; never drop a link silently. This includes links on text inside a shape
(`a:hlinkClick` inside `a:rPr`), `a:hlinkHover`, and links in objects that GridCraft leaves out when copying a sheet, if those cannot be kept.

Security: a target comes from an untrusted file. Keep it as text, never open or fetch it while loading or saving.

Not part of this fix: following the link by clicking the object in the editor, and a command to add or change such links. Say in your report whether a click does anything today.

## B31. A chart sheet's tab can move (not part of the approved fixes)
- Input: tabs `Data`, `Summary chart` (a chart sheet), `Notes`; delete `Data`.
- Expected: `Summary chart`, `Notes`. Today: `Notes`, `Summary chart`. The chart sheet is kept, but its tab ends up in another place. Nothing else changes.

## B32. Shapes, text boxes, lines and pictures lose their look and name (fixed in round 6)
Objects outside groups and charts. (Objects inside groups are already kept as they are. Links on objects, B30, must keep working.)

**Input:** a workbook whose drawing holds objects as Excel writes them, with any of these:
- names and descriptions: `name`, `descr`, `title` and `hidden="1"` on `xdr:cNvPr`; locks (`a:spLocks`, `a:picLocks`, `a:cxnSpLocks`), `txBox="1"`;
- form: any `a:prstGeom` (star, callout, flowchart shapes, block arrows, bent connectors) with its `a:avLst`, or `a:custGeom`; rotation and flips on `a:xfrm`;
- fill: theme colours with `lumMod`, `lumOff`, `shade`, `tint`, `satMod`, `alpha`; fixed colours; none; gradient; pattern; picture (`a:blipFill` with a relation);
- line: theme or fixed colour, none, width, dash, compound, arrowheads at both ends;
- effects: shadow, glow, soft edge, reflection, bevel and 3-D (`a:effectLst`, `a:scene3d`, `a:sp3d`);
- look that comes only from `xdr:style` (`lnRef`, `fillRef`, `effectRef`, `fontRef`). A shape drawn in Excel without further choices has nothing else: blue fill, dark line, white text;
- text: several runs with their own bold, italic, underline, size, font and colour; paragraphs with alignment, bullets, indent levels and spacing; `a:bodyPr` margins, anchor, wrap,
  direction, overflow and autofit; text with no run properties of its own;
- text from a cell: `textlink="Text!$A$1"` with an `a:fld type="TxLink"` that holds the last text;
- connectors that are attached to shapes (`a:stCxn`/`a:endCxn` with the `id` of a shape in the same drawing);
- `xdr:clientData` with `fLocksWithSheet="0"` or `fPrintsWithSheet="0"`; `macro`; `editAs`; `xdr:oneCellAnchor` as well as `xdr:twoCellAnchor`;
- pictures: crop (`a:srcRect`), frame (`a:ln`), rotation, form other than a rectangle, effects, and colour changes inside `a:blip` (`a:lum`, `a:grayscl`, `a:clrChange`, `a:alphaModFix`,
  extensions such as `useLocalDpi`);
- an anchor whose right edge lies left of its left edge because `colOff` is larger than the column. Excel shows such a shape with width 0.

**Today, without any message:** of the 44 objects in a test workbook none comes back as it was; of 45 in public workbooks, one does. `xdr:style` and all theme colours are gone, so a default blue
shape becomes one with no fill and black text, and white text on black becomes black on black. Stars, callouts and other forms become plain rectangles. Effects, gradients, arrowheads, rotation,
bullets and formats of single words are gone; text takes the format of one run for all. Names become `Shape 3` and `Picture 1`. Text from a cell becomes fixed text. Connectors are no
longer attached. Pictures lose their frame, form and colour changes. A shape with width 0 gets a width and becomes visible. The upstream commit does the same.

**Expected, as seen in Excel:**
1. Open and save without an edit: every object is the same as before in everything listed above. Nothing is converted: a theme colour stays a theme colour, a reference to `xdr:style` stays.
2. An edit changes only what it is about. Seen in Excel:
   - a new fill colour replaces the fill only, and keeps its transparency (`alpha`); line, effects, style, text and form stay. A shape without fill gets the new one;
   - a new line colour replaces the colour only; width, dash and arrowheads stay. If the line came from `xdr:style`, only `a:ln` with the colour is added;
   - moving and resizing change only the place and size; rotation and flips stay;
   - new text: the whole new text takes the format of the first character of the old text, with its paragraph's format; `a:bodyPr` stays; colour and size that came from the style still do.
     (Not from Excel, our choice: if the new text equals the old text, nothing changes.)
   - changing a picture's description, its size or its place leaves its crop, frame, effects and name alone;
   - edits of cells, rows, columns and sheets change nothing about the look.
3. Text from a cell follows the cell like a formula: renaming the sheet, inserting or deleting rows and columns change `textlink` (`Text!$A$1` becomes `'It''s text'!$A$2`). If the cell
   or its sheet is deleted, it becomes `Text!#REF!` or `#REF!` and the last text stays. When the cell's value changes, the stored text is the cell's new displayed text, with the
   format it had. Typing a new text into such a shape in GridCraft ends the connection to the cell (our choice; Excel does not let a person type there).
4. Copying a sheet copies every object with its look, name, description and flags. A `textlink` to the copied sheet itself points to the copy (`'Text (2)'!$A$1`), one to another sheet stays.
   Connectors in the copy are attached to the copied shapes.
5. Deleting an object leaves the others as they are. A connector that was attached to it stays, no longer attached at that end. Undo brings everything back; redo works.
6. The saved file opens in Excel without a repair: object ids are unique in a drawing, `stCxn`/`endCxn` lead to existing objects, relations exist and are not used twice for different
   things, pictures used for fills are in the file.
7. Objects made in GridCraft are saved as today.
8. Anything that cannot be kept is reported when saving, in the app and in automation results. Never drop anything silently.

**Place (applies to every drawing object: shapes, lines, pictures, charts and groups).** Today GridCraft works out the lower right corner again from its own column widths when saving, so objects
nobody moved change size: `to` column 5, offset 9186333 became column 8, offset 309033 (a chart became about a tenth wider and Excel drew another date axis), and `xdr:oneCellAnchor` became
`xdr:twoCellAnchor`. Lines lose their place too, because they are saved as another kind of object. Seen in Excel:
- an object that was not moved or resized keeps its kind of anchor, `editAs`, cells, offsets and `xdr:ext` exactly, even where an offset is larger than its column;
- the same is true after changing the width of a column under a two-cell object (column 6 from 120.8 to 60 and to 150): the stored anchor is unchanged, the object just looks narrower or wider;
- inserting a column before or inside it changes only the column numbers (`to` 5 becomes 6, same offset). For an object with `editAs="oneCell"` inserting inside it keeps the size instead, so
  its `to` is worked out again;
- moving or resizing an object writes a new place for that object only.

**Stacking order and chart names (found in the first retest of round 6).** The order of the anchors in the drawing is the stacking order: later objects cover earlier ones.
- Input: a drawing with anchors in the order shape A, picture B, shape C, group D, chart E (`xdr:cNvPr name="Waterfall"`), shape F; also a chart followed by a picture.
- Today, without a message: after saving, all pictures come first, then groups and charts, then shapes and lines. A logo that lay on a coloured box is then hidden behind it. A chart's
  name becomes `Chart 1`, `Chart 2` and so on (ordinary and newer charts, such as waterfall and funnel).
- Expected, as seen in Excel: opening and saving keeps the order of all objects, whatever their kind, and the chart's name. Copying the sheet keeps both in the copy. Moving, resizing or
  changing an object or the chart type changes neither. Deleting an object leaves the order of the others. A new object comes last (on top). Bringing one object to the front makes it the
  last anchor and sending it to the back the first, relative to objects of every kind; the others keep their order. Objects GridCraft keeps but doesn't show (groups, controls) hold their position too.
- Drawing on screen and in PDFs should follow the same order between kinds where GridCraft draws them. If that needs a larger change, keep the order in the file right and say in the report what
  the screen does differently.

**Description and flags of charts.** Input: charts (ordinary and newer ones) whose `xdr:cNvPr` has `descr`, `title` or `hidden="1"`, whose `xdr:clientData` has `fPrintsWithSheet="0"` or
`fLocksWithSheet="0"`, and whose anchor has `editAs="absolute"`. Today the description, title and flags are gone after saving, without a message, so a chart that was hidden appears.
Expected, as seen in Excel: all of them stay, through saving, editing cells, moving the chart, changing its type, and in a copy of the sheet. A hidden chart is not drawn on screen or in PDFs,
like a hidden shape. An object of any kind with `fPrintsWithSheet="0"` is drawn on screen and left out of print and PDFs (do this part only if it is small; otherwise say so in the report).

**On screen and in PDFs:** Today a shape whose colours come from `xdr:style` or the theme is drawn without fill and with white text on white, so it can't be read. Expected: fill, line and text
colour are the ones Excel shows: from the object itself, else from its `xdr:style` reference into the theme's format scheme and colours, with `lumMod`, `lumOff`, `shade`, `tint` and `alpha`
applied. Objects with `hidden="1"` are not drawn. The form may stay simplified where GridCraft can't draw it, and effects, gradients (one colour is enough), bullets and formats of single
words need not be drawn; say in the report what is not drawn.

Security: files are untrusted. Keep limits on size and nesting like those for other kept content, never follow outside references, never run or resolve a `macro`.

Not part of this fix: new commands for formatting shapes; groups on screen; copying groups with a sheet.

### B32, last part: push buttons, scroll bars and spin buttons (fixed in round 6)
**Input:** form controls on a sheet, each stored three times: a `v:shape` in the sheet's VML drawing, a `formControlPr` part, and an `xdr:sp` inside `mc:AlternateContent` in the drawing.
Button text has its format in the VML text box, for example `<div style='text-align:center'><font face="Arial" size="280" color="10"><b>Bold red</b></font></div>` (size in twentieths of a point, colour as
`#RRGGBB` or a palette number), and the same in the `a:rPr` of the `xdr:sp`. Two words can have different formats. Excel breaks lines inside the VML text (`<b>Bold` line end, two spaces, `red</b>`); that is layout, not text.
**Today, without a message, though nobody touched them:**
- Buttons: font, size, bold, italic, underline, colour, formats of single words, and horizontal and vertical alignment go back to the standard look (Aptos Narrow 11, black, centred).
  A button whose text is wrapped in the VML gets a real line break and spaces in its text ("Bold red" shows as "Bold", line end, "   red"). The fill `buttonFace [67]` is gone (Excel then reports white instead of 15790320).
- Scroll bars and spin buttons: become `filled="f" stroked="f"`. `dx` 48 becomes 22. A spin button loses `page="10"` and `noThreeD="1"` (the flat look).
- Alignment left or top is stored by the absence of `x:TextHAlign` / `x:TextVAlign`; today `Center` is written for both.
- Check boxes, option buttons, lists, drop-downs, labels and group boxes are kept exactly. Only these three kinds are rewritten.
**What Excel does when they are edited:**
- A row inserted above moves them; everything else stays. Copying the sheet copies them with the whole look.
- New text for a button: the whole new text takes the format of the first character of the old text (bold red Arial 14 stays so; a button with one blue word in the middle becomes plain).
  Excel keeps an alternative text that was set by hand; where it only repeated the old text, it follows the new text.
**Expected:** what nobody edited is stored as it was, in all three places, and these agree with each other. An edit changes only what it is about. Object numbers and `o:spid` may change if all references follow.

**A second fault of the same parts: buttons appear twice (fixed in round 6).** Input: a sheet with kept controls (check box, list) and a button, scroll bar or spin button. Copy the sheet, save, open in Excel.
- Today, without a message: the first sheet shows every button, scroll bar and spin button twice in Excel (6 extra objects named "Button 19", "Scroll Bar 15" and so on). Unedited files, inserted rows,
  changed text and a renamed sheet are fine.
- In the saved file the first sheet's VML has `o:idmap data="1,2"` with shapes `_x0000_s1029` to `s1037` and `_x0000_s2049` to `s2054`; the copy's VML has `data="2"` with `_x0000_s2049` to `s2054` again.
- Excel gives each sheet its own blocks of 1024 numbers (block n is n*1024 to n*1024+1023). No block or `shapeId` is used by two sheets of a workbook.
- Expected: blocks and numbers are unique in the whole workbook, whatever puts shapes into the VML: controls, notes, header pictures, on new, copied and old sheets.

## B33. Column widths and row heights shift a little (fixed in round 7)
**Input:** sheets as Excel and other programs write them, for example `<sheetFormatPr baseColWidth="10" defaultRowHeight="14.4" x14ac:dyDescent="0.55"/>`, `<col min="11" max="15" width="9.140625" customWidth="1"/>`,
`<col min="10" max="16384" width="8.83984375" style="5"/>` (a format only, no `customWidth`), `<row r="6" ht="14.7" thickBot="1" .../><row r="7" ht="14.7" thickTop="1" .../>`.
**Today, without a message, in files nobody edited** (33 workbooks, none keeps all of it):
- Column entries whose width looks like the default are left out. Other widths are rounded to whole pixels (9.1796875 and 9.08984375 become 9.140625; 11.42578125 becomes 11.421875; 173.26953125 becomes 173.28125).
- Columns get `bestFit="1" customWidth="1"` they did not have.
- `sheetFormatPr`: `baseColWidth`, `x14ac:dyDescent`, and the rows' `thickTop`, `thickBot` and `x14ac:dyDescent` are gone. `customHeight="1"` is added although the default height was never set by hand.
- Automatic row heights are replaced by GridCraft's own (28.8 becomes 44.25), rows without `ht` get one, and empty rows that only had a height are left out.
**What shows in Excel:** columns up to 1.8 points narrower or wider, rows 0.3 to 0.9 points different.
**How Excel treats row heights** (tested with one attribute changed at a time):
- Heights with `customHeight="1"` are always used.
- Automatic heights (`ht` without `customHeight`) are trusted only if every row of the sheet has `x14ac:dyDescent`, even when they are wrong (a row that needs 57.6 stays at 19.8). A row with the marker but without `ht` gets the default height.
- As soon as one row lacks the marker, Excel works out all automatic heights of the sheet again, from text, fonts, wrapping and `thickTop`/`thickBot`. `sheetFormatPr` and `fileVersion` make no difference.
- With the marker removed and everything else kept, all rows and columns of 16 public workbooks have exactly the size they had before. Without `thickTop`/`thickBot` and without the marker, rows beside thick lines lose 0.3 points.
- So leaving the marker out is safe, and it keeps rows right whose text was edited. Writing it for a row whose height may be out of date is not safe.
**What the marks mean:** at the line between row r and the row below, a medium, medium dashed, thick or double line (as bottom border of r or top border of the row below) gives r `thickBot`; a thick or double line also gives
the row below `thickTop`. Thin and hair lines, and left or right borders, give none. Merged cells and rows with their own height get the marks too. Removing the line removes the marks and the extra 0.3 points. The row below can be empty and still has an entry.
**Default width:** without `defaultColWidth` it follows from `baseColWidth` (8 if absent). Measured on this PC (Aptos Narrow 11), width of an untouched column in points:
none or 8: 50.4; 10: 62.4; 12: 72; 15: 88.8. With `defaultColWidth="20.5"` beside it that one wins (116.7). Columns with their own entry do not follow. So losing `baseColWidth` makes every untouched column narrower.
`zeroHeight="1"` hides every row without an entry. `thickTop="1"` or `thickBottom="1"` on `sheetFormatPr` makes those rows 0.3 points higher. All of these must stay.
**What Excel stores after an edit** (everything not named stays character for character):
- Opening and saving: nothing changes.
- Width set: that column's `width` and `customWidth="1"`; `bestFit` goes. Fitted to its text: the new width with `bestFit="1" customWidth="1"`.
- Inserted column: takes the width and settings of the column to its left; entries to the right move. Inside a range of equal columns the range grows by one. Deleted column: entries move left.
- Hidden or shown again: the range is split; the hidden column keeps its `width` and gets `hidden="1"`. One that was stored with width 0 gets the default width when shown.
- Standard width set (12): `defaultColWidth="12.578125"`; columns without `customWidth` follow (the one with a format only becomes 12.578125), columns with `customWidth` do not.
- Text, font or border changed, or the column narrower: only the automatic heights of the rows concerned change. Rows with `customHeight` stay.
- Height set: `ht` and `customHeight="1"`. Fitted: `customHeight` goes, and `ht` too if it is the default.
- Inserted row: entries move down with height and marks; the new row is automatic. Copied sheet: the same entries.
- All rows set to 18: `defaultRowHeight="18" customHeight="1"` and every row entry gets `ht="18" customHeight="1"`.
**Expected:** widths, heights and their settings nobody changed are stored as they were; numbers may be written shorter if they mean the same. `x14ac:dyDescent` may be left out, but must never stand beside a height
that may be out of date. For edited rows GridCraft's own height without the marker is fine. How GridCraft draws rows on its own screen is not part of this.

## B34. Small parts of the theme are lost (fixed in round 7)
**Input:** `xl/theme/theme1.xml` as Excel writes it, in themes that come with Office and in changed ones.
**Today, without a message:** the colours and main fonts stay, and since round 6 the effect styles (`a:fmtScheme`) too. Lost or changed:
- The names of the colour and font scheme become the theme's name ("Office" becomes "Office Theme"; Excel shows these names in its Colors and Fonts lists).
- `<a:sysClr val="windowText" lastClr="000000"/>` and `<a:sysClr val="window" lastClr="FFFFFF"/>` become fixed `a:srgbClr`.
- `panose` of the main fonts, the `a:ea` and `a:cs` fonts, and the fonts per script (`a:font script="Jpan"`) are gone.
- `a:objectDefaults` (the look of newly drawn shapes, lines and text boxes), `a:extraClrSchemeLst`, `a:custClrLst` and `a:extLst` are gone.
- A theme with pictures in its background fills (`a:blip r:embed` in `a:bgFillStyleLst`, with `xl/theme/_rels/theme1.xml.rels`) loses them; GridCraft says so.
**What shows:** nothing in the files looks different. Shapes drawn later in Excel start with another look, text in other scripts can get another font, and Excel shows other scheme names.
**What Excel stores after an edit** (everything not named stays character for character, also pictures and `a:objectDefaults`):
- One colour changed: only that colour's value. The scheme's name stays.
- Another colour set chosen: the twelve colours and the name of `a:clrScheme`.
- Another font set chosen: the whole `a:fontScheme` with its name and script fonts. One main font changed: only its `typeface`.
- Another theme chosen: name, colours, fonts and effects are the new theme's.
- A shape drawn: nothing in the theme changes.
**Expected:** a theme nobody changed is stored as it was, with its pictures, byte for byte if possible. GridCraft's own theme commands change only what they are about, as above.

## B35. Cells and tables lose their link to named styles, the heading font and the leading apostrophe (fixed in round 8)
**Input** (Excel's own XML): `<cellStyleXfs><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="44" fontId="1" fillId="0" borderId="0" applyFont="0" applyFill="0" applyBorder="0" applyAlignment="0" applyProtection="0"/></cellStyleXfs>`,
`<cellXfs><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="44" fontId="8" fillId="6" borderId="0" xfId="1" applyFont="1" applyFill="1"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" quotePrefix="1"/></cellXfs>`,
`<cellStyles><cellStyle name="Currency" xfId="1" builtinId="4"/><cellStyle name="Normal" xfId="0" builtinId="0"/><cellStyle name="Project code" xfId="2"/></cellStyles>`, `<font>…<name val="Aptos Display"/><family val="2"/><scheme val="major"/></font>`, and in a table
`<tableColumn id="2" name="Amount" totalsRowFunction="sum" totalsRowDxfId="0" dataCellStyle="Currency"/>`, `<tableColumn id="1" name="Name" totalsRowLabel="Total" dataDxfId="2" totalsRowDxfId="1"/>`, `headerRowDxfId` and `headerRowCellStyle` on `table`.
**Today, without a message, in files nobody edited** (same in the original GridCraft build):
- `xfId` of every cell, row and column format becomes 0. About 10,400 cells in 10 of 17 public workbooks; in Excel `Range.Style.Name` changes from "Currency" to "Normal". The cells look the same.
- `cellStyles`: `builtinId` is gone from every built-in style and `customBuiltin="1"` is added, although nobody changed them; `iLevel`, `hidden` and the order change. In files whose first style is not called "Normal" (Russian: `name="Обычный" xfId="0" builtinId="0"`),
  a second style "Normal" is added.
- `cellStyleXfs`: all `apply…="0"` are gone. They say which parts a style covers. "Currency" covers the number format only; without the flags it covers everything.
- `scheme="major"` is gone from fonts (3,136 cells in one workbook, and the style "Title"); `scheme="minor"` is kept.
- `quotePrefix="1"` is gone (`Range.PrefixCharacter`).
- Tables: `dataDxfId`, `totalsRowDxfId`, `headerRowDxfId`, `dataCellStyle`, `headerRowCellStyle` and so on are gone, and the formats they point to.
**What Excel stores after an edit** (everything not named stays):
- Text, number or formula typed over a cell, also over one with the apostrophe mark, and contents deleted: the format does not change; `quotePrefix` stays, even when a formula or number is entered by a program. Text entered with a leading apostrophe in a cell without the mark: `quotePrefix="1"`, and the text without the apostrophe.
- Number format, font, fill, border changed: the cell keeps its style (`xfId`), the changed part is the cell's own (`applyNumberFormat="1"` and so on).
- Another style chosen: `xfId` points to it. The parts the style covers are taken from it, the others stay: "Percent" on a plain cell changes the number format only; "Good" on a "Currency" cell with its own italic and fill changes font and fill, the number format stays.
- "Normal" chosen or formats cleared: everything goes, also `quotePrefix`.
- Copied cells, inserted rows and columns, a copied sheet: style and mark go along, also those of whole rows and columns.
- A style changed: cells of that style follow in the parts they do not have as their own; the built-in style gets `customBuiltin="1"` beside its `builtinId`. A style deleted: its cells become "Normal", their own changes stay.
- Theme's heading or body font changed: fonts with that `scheme` get the new name and keep `scheme`. Font name chosen by hand: `scheme` goes. Size or bold changed: `scheme` stays.
- Tables: a row added or a column inserted keeps all entries of the other columns. A style chosen for all data cells of a column: `dataCellStyle` follows.
**Expected:** links, flags, styles and table entries nobody changed are stored as they were (other index numbers are fine). GridCraft's own commands change only what they are about, as above. If GridCraft has no command to change a style, nothing is needed for that.

## B36. Conditional formats take lines away or lose "none" and "automatic" (fixed in round 8)
In a rule's format (`dxf`) there are three cases for each part: named with a value, named as "none" or "automatic", and not named. Excel treats them differently; GridCraft does not tell the last two apart.
**What Excel stores, and shows for a cell with thick lines, yellow fill and red bold italic underlined text:**
- `<border><top style="thin">…</top><bottom style="thin">…</bottom></border>` (also with `<vertical/><horizontal/>` behind): thin lines above and below, the thick lines at the sides stay.
- `<border><left/></border>`: the left line is taken away, the others stay. `<border><left/><right/><top/><bottom/></border>`: all four are taken away.
- `<fill><patternFill patternType="none"/></fill>` (also with `<bgColor auto="1"/>`): the cell's fill is taken away.
- `<fill><patternFill><bgColor rgb="FFFFC7CE"/></patternFill></fill>`: solid fill. `<fill><patternFill patternType="lightUp"><fgColor rgb="FFFF0000"/></patternFill></fill>` without `bgColor`: red pattern, the cell's own yellow stays behind it.
- `<font><color auto="1"/></font>`: text in the automatic colour (black). `<font><b val="0"/><i val="0"/></font>`: not bold, not italic, red and underlined stay. `<font><u val="none"/></font>`: no underline.
- Automatic line colour is `<color auto="1"/>` or `<color indexed="64"/>`.
- A rule with no format has no `dxfId`.
**Today, without a message, in files nobody edited** (same in the original GridCraft build):
- Sides not named are written as empty (`<left/>`), so Excel takes the cell's lines away. One public workbook loses lines on 11 of 134 printed pages.
- Sides named as empty are lost: the lines come back. `patternType="none"` and the automatic text colour are lost: the fill and the red come back.
- A pattern without `bgColor` gets `<bgColor indexed="64"/>`, and Excel shows it on black.
- `<diagonal/>` is added to every border. It does not show.
- Correct today: not bold, not italic, no underline, number formats, solid fills, all four sides named.
**What Excel stores after an edit:** rows inserted or deleted, cells or the sheet copied: the formats are the same as before. A side or a fill added to a rule: only that part is added. A new rule with a line above: `<border><top style="thin">…</top></border>` only.
**Expected:** as Excel, on saving and in what GridCraft shows on screen and in PDFs: a part that is not named leaves the cell's own, "none" and "automatic" take it away. The same goes for the formats of table styles, tables, PivotTables and `x14` rules, as far as GridCraft keeps them.
The nine lost icon rules of one public workbook (custom icon sets in `x14`) are another, known difference with a warning. Not part of this.
