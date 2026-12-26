# Importing Excel binary workbooks

Open an `.xlsb` file with File → Open, drag it onto TuraExcel, or pass it to the CLI.
TuraExcel imports it into a new workbook and shows the conversion limits.

The import reads worksheet names and visibility, numbers, text, booleans, errors, formulas with
their cached results, defined names, merged cells, cell formats (number formats, fonts, fills,
borders, alignment and protection), column widths and hidden columns, and row heights and
hidden rows. The workbook's date system is retained.

Charts, pictures, comments, conditional formats, data validation, macros and other workbook
features are not imported. TuraExcel does not write XLSB files.

Save opens Save As and suggests a new `.xlsx` file. The source XLSB file is not used as the
workbook's save destination; requests to save to `.xlsb` return an error.

```sh
turaexcel-cli info source.xlsb
turaexcel-cli convert source.xlsb imported.xlsx
```

CLI import warnings go to stderr, leaving structured output on stdout available for scripts.
