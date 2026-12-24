# Workbook 53: named styles, heading/body/fixed fonts, leading apostrophes, formats of whole rows and columns, a table. Sheets: Styles, Table, Other
param([string]$Out)
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3
try{ $w=$x.Workbooks.Add(); while($w.Worksheets.Count -lt 3){[void]$w.Worksheets.Add([Type]::Missing,$w.Worksheets.Item($w.Worksheets.Count))}
 $p=$w.Styles.Add('Project code'); $p.Font.Bold=$true; $p.Font.Color=0x884400; $p.Interior.Color=0xF2E6DD; $p.NumberFormat='0000'; $q=$w.Styles.Add('Only number'); $q.IncludeFont=$false; $q.IncludePatterns=$false; $q.IncludeBorder=$false; $q.IncludeAlignment=$false; $q.IncludeProtection=$false; $q.NumberFormat='0.000'
 $s=$w.Worksheets.Item(1); $s.Name='Styles'; $r=1
 foreach($n in 'Currency','Comma','Percent','Good','Heading 1','Title','Input','20% - Accent1','Total','Project code','Only number','Comma [0]'){ $s.Cells.Item($r,1).Value2=$n; $s.Cells.Item($r,2).Value2=1234.5; $s.Cells.Item($r,2).Style=$n; $s.Cells.Item($r,3).Value2=99.25; $s.Cells.Item($r,3).Style=$n; $s.Cells.Item($r,3).Font.Italic=$true; $s.Cells.Item($r,3).Interior.Color=0xCCFFFF; $r++ }
 $s.Range('D1').Style='Currency'; $s.Range('D2').Style='Good'
 [void]$s.Hyperlinks.Add($s.Range('A14'),'https://example.com/a','','','A link'); $s.Range('A15').Value2='Heading font'; $s.Range('A15').Font.ThemeFont=1; $s.Range('A16').Value2='Body font'; $s.Range('A16').Font.ThemeFont=2; $s.Range('A17').Value2='Fixed font'; $s.Range('A17').Font.Name='Georgia'
 $i=20; foreach($v in "'=1+1","'00123","'-5","'plain","'1/2","'"){ $s.Cells.Item($i,1).Value2=$v; $i++ }; $s.Range('B20').Value2="'=A1&A2"; $s.Range('B20').Style='Good'; $s.Range('A27').Value2='No apostrophe'
 $s.Columns.Item(6).Style='Percent'; $s.Rows.Item(30).Style='Comma'; $s.Range('F30').Value2=0.5; $s.Range('G30').Value2=7
 $s.Range('H1').Value2='Two fonts'; $s.Range('H1').Characters(1,3).Font.Bold=$true; $s.Range('H2').Value2=5; $s.Range('H2').Style='Currency'; $s.Range('H2').NumberFormat='0.0'
 $t=$w.Worksheets.Item(2); $t.Name='Table'; $k=1; foreach($h in 'Name','Amount','Share'){ $t.Cells.Item(1,$k).Value2=$h; $k++ }; foreach($n in 2..5){ $t.Range("A$n").Value2="Row $n"; $t.Range("B$n").Value2=[double](10*$n); $t.Range("C$n").Value2=[double](0.1*$n) }
 $l=$t.ListObjects.Add(1,$t.Range('A1:C5'),$null,1); $l.Name='Amounts'; $l.ListColumns.Item(2).DataBodyRange.Style='Currency'; $l.ListColumns.Item(3).DataBodyRange.NumberFormat='0.0%'; $l.ListColumns.Item(1).DataBodyRange.Font.Bold=$true; $l.ShowTotals=$true; $l.ListColumns.Item(2).TotalsCalculation=1
 $o=$w.Worksheets.Item(3); $o.Name='Other'; $o.Range('A1').Formula='=Styles!B1'; $o.Range('A1').Style='Currency'
 $w.SaveAs($Out,51); $w.Close($false) }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
