# What Excel stores after edits of the theme. usage: theme-edits.ps1 -Out <folder>
param([string]$Out)
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3; $Out=(Resolve-Path $Out).Path; $D='C:\Program Files\Microsoft Office\root\Document Themes 16'
try{ $w=$x.Workbooks.Add(); $s=$w.Worksheets.Item(1); $s.Name='Theme'; $s.Range('A1').Value2='Theme'; $s.Range('A2').Interior.ThemeColor=5; $w.ApplyTheme("$D\Organic.thmx")
 $q=$s.Shapes.AddShape(1,150,20,90,40); $q.Name='Default maker'; $q.Fill.ForeColor.RGB=65280; $q.Line.Weight=4; $q.SetShapesDefaultProperties()
 $w.SaveAs("$Out\organic.xlsx",51); $w.Close($false)
 $E=[ordered]@{ open={}; oneColour={$w.Theme.ThemeColorScheme.Colors(5).RGB=255}; colours={$w.Theme.ThemeColorScheme.Load("$D\Theme Colors\Blue.xml")}; fonts={$w.Theme.ThemeFontScheme.Load("$D\Theme Fonts\Georgia.xml")}; oneFont={$w.Theme.ThemeFontScheme.MinorFont.Item(1).Name='Arial'}; theme={$w.ApplyTheme("$D\Ion.thmx")}; newShape={[void]$w.Worksheets.Item(1).Shapes.AddShape(1,300,20,90,40)} }
 foreach($k in $E.Keys){ try{ $w=$x.Workbooks.Open("$Out\organic.xlsx",0); & $E[$k]; $w.SaveAs("$Out\$k.xlsx",51); "$k ok" }catch{ "$k $_" }; $w.Close($false) } }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
