# Draws a new shape in Excel and reports its look and the theme's scheme names. usage: new-shape.ps1 -Files a.xlsx,b.xlsx
param([string]$Files)
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3
try{ foreach($f in $Files.Split(',')){ $w=$x.Workbooks.Open((Resolve-Path $f).Path,0,$true); $s=$w.Worksheets.Item(1); $q=$s.Shapes.AddShape(1,300,200,90,40); $c=1..12|ForEach-Object{$w.Theme.ThemeColorScheme.Colors($_).RGB}
 "$f | fill $($q.Fill.ForeColor.RGB) line $($q.Line.Weight) $($q.Line.ForeColor.RGB) | fonts $($w.Theme.ThemeFontScheme.MajorFont.Item(1).Name)/$($w.Theme.ThemeFontScheme.MinorFont.Item(1).Name) | colours $($c -join ' ') | A1 $($s.Range('A1').Font.Name) $($s.Range('A1').Font.Color) | A2 $($s.Range('A2').Interior.Color)"; $w.Close($false) } }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
