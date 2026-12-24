# Workbook 51: column widths, row heights and defaults of every kind. Sheets: Sizes, Wide (own standard width), Tall (own standard height), Groups
param([string]$Out)
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3
try{ $w=$x.Workbooks.Add(); while($w.Worksheets.Count -lt 4){[void]$w.Worksheets.Add([Type]::Missing,$w.Worksheets.Item($w.Worksheets.Count))}
 $s=$w.Worksheets.Item(1); $s.Name='Sizes'; $long='This text is long enough to need several lines in a narrow column of the sheet'
 $s.Range('A1').Value2='Plain'; $s.Range('A2').Value2=$long; $s.Range('A2').WrapText=$true; $s.Columns.Item(1).ColumnWidth=20; [void]$s.Rows.Item(2).AutoFit()
 $s.Range('A3').Value2='Set by hand'; $s.Rows.Item(3).RowHeight=40; $s.Range('A4').Value2='Big'; $s.Range('A4').Font.Size=22
 $s.Range('A6:C6').Borders.Item(9).LineStyle=1; $s.Range('A6:C6').Borders.Item(9).Weight=4; $s.Range('A6').Value2='Thick line below'; $s.Range('A7').Value2='Under the line'
 $s.Range('A9:C9').Borders.Item(8).LineStyle=1; $s.Range('A9:C9').Borders.Item(8).Weight=4; $s.Range('A9').Value2='Thick line above'
 $s.Range('A11').Value2='Hidden next'; $s.Rows.Item(12).Hidden=$true; $s.Range('A13').Value2=$long; $s.Range('A13').WrapText=$true; $s.Rows.Item(13).RowHeight=22
 $s.Columns.Item(3).ColumnWidth=11.43; $s.Columns.Item(4).ColumnWidth=3.71; $s.Range('E1').Value2='A best fit column'; [void]$s.Columns.Item(5).AutoFit(); $s.Columns.Item(6).Hidden=$true; $s.Columns.Item(8).ColumnWidth=8.43
 $s.Columns.Item(10).Interior.Color=65535; $s.Range('L:P').ColumnWidth=173.5
 $s=$w.Worksheets.Item(2); $s.Name='Wide'; $s.StandardWidth=14.5; $s.Range('A1').Value2='Standard width 14.5'; $s.Columns.Item(3).ColumnWidth=5
 $s=$w.Worksheets.Item(3); $s.Name='Tall'; $s.Range('A1').Value2='All rows 24'; $s.Cells.RowHeight=24; $s.Rows.Item(3).RowHeight=50
 $s=$w.Worksheets.Item(4); $s.Name='Groups'; $s.Range('A1').Value2='Groups'; [void]$s.Range('3:5').Rows.Group(); [void]$s.Range('C:D').Columns.Group(); $s.Outline.ShowLevels(1,1); $s.Range('A8').Value2=$long; $s.Range('A8').WrapText=$true
 $w.SaveAs($Out,51); $w.Close($false) }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
