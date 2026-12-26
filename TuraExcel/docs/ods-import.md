# OpenDocument spreadsheets

## Opening

Open an `.ods` file with File → Open, drag it onto TuraExcel, or pass it to the CLI. TuraExcel
reads it into a new workbook and shows a warning describing what was not imported.

The import reads sheets, numbers, text, booleans, dates and times, repeated cells and rows,
merged cells, formulas, cell formats, column widths and row heights:

- Formulas are converted from OpenFormula (`of:=SUM([.A1:.A3])`) to the A1 form TuraExcel and
  Excel use (`=SUM(A1:A3)`) and calculate live. A formula that can't be converted keeps its last
  saved result, with a warning.
- Cell styles are read with their parent styles and data styles: number, percentage, currency,
  date, time and text formats, font, size, bold, italic, underline, strikethrough, colour, fill,
  borders, horizontal and vertical alignment and wrapping.
- Column widths, row heights and hidden columns and rows are kept.

Charts, pictures, comments, conditional formats and data validation are not imported yet, and
neither are defined names and hidden sheets.

Save opens Save As and suggests a new `.xlsx` file: the source ODS file is not the workbook's
save destination.

## Saving

Choose "OpenDocument Spreadsheet (*.ods)" in Save As (or `file.saveAs {path: "book.ods"}`,
`file.saveBytes {format: "ods"}`). The file is a copy: the workbook keeps its own file and its
unsaved state. It holds values, formulas (as OpenFormula), cell formats and number formats,
merged cells, column widths, row heights, hidden columns, rows and sheets, defined names and the
1904 date system.

A formula with no OpenFormula form (structured table references, ranges across sheets) is saved
as its value. Charts, pictures, shapes, comments, conditional formats, data validation, tables
and PivotTables are not saved in `.ods` (the values of tables and PivotTables are). The save
returns `warnings` naming what was left out.

```sh
turaexcel-cli info source.ods
turaexcel-cli convert source.ods imported.xlsx
```

CLI import warnings go to stderr, leaving structured output on stdout available for scripts.
