# Excel's own result for workbook 48 after the same edits as tools/edits-extra*.json. usage: shapes-expected.ps1 -Out <folder>
param([string]$Out='results/round6/expected')
New-Item -ItemType Directory -Force $Out | Out-Null; $Out=(Resolve-Path $Out).Path; $File=(Resolve-Path 'workbooks/extra/originals/48-shape-look.xlsx').Path
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3
function See($name,[scriptblock]$do){ $w=$x.Workbooks.Open($File); try{ & $do $w; New-Item -ItemType Directory -Force "$Out\$name" | Out-Null; $w.SaveAs("$Out\$name\48-shape-look.xlsx",51); "$name ok" }catch{ "$name`: $($_.Exception.Message)" }; $w.Close($false) }
try{
 See 'roundtrip' { param($w) }
 See 'edited' { param($w) $w.Worksheets.Item('Text').Range('A1').Value2='New cell text'; $w.Worksheets.Item('Pictures').Range('A1').Value2='Other words' }
 See 'structural' { param($w) $w.Worksheets.Item('Pictures').Name='Photos'; $w.Worksheets.Item('Text').Name="It's text"; [void]$w.Worksheets.Item("It's text").Rows.Item(1).Insert(); [void]$w.Worksheets.Item('Photos').Columns.Item(1).Insert() }
 See 'links' { param($w) $s=$w.Worksheets.Item('Shapes').Shapes; $s.Item('Black button').Fill.ForeColor.RGB=0x00CCFF; $s.Item('Dark theme').Line.ForeColor.RGB=255; $s.Item('Gradient').Fill.Solid(); $s.Item('Gradient').Fill.ForeColor.RGB=0x00CCFF; $s.Item('Shadow').Width=150; $s.Item('Turned').Left+=30
  $t=$w.Worksheets.Item('Text').Shapes; $t.Item('Mixed text').TextFrame2.TextRange.Text='New words'; $t.Item('Coloured text').TextFrame2.TextRange.Text='Still brown'; $p=$w.Worksheets.Item('Pictures').Shapes.Item('Framed'); $p.Left+=10; $p.Top+=5 }
 See 'links2' { param($w) $w.Worksheets.Item('Text').Copy([Type]::Missing,$w.Worksheets.Item('Text')); $w.Worksheets.Item('Shapes').Copy([Type]::Missing,$w.Worksheets.Item('Shapes')) }
 See 'links3' { param($w) $s=$w.Worksheets.Item('Shapes').Shapes; $s.Item('Decision').Delete() }
}finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
