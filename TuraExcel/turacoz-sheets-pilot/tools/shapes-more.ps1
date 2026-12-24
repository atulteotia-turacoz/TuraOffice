# More of Excel's own behaviour with workbook 48. usage: shapes-more.ps1 -File <48-shape-look.xlsx> -Seen <folder>
param([string]$File,[string]$Seen)
$File=(Resolve-Path $File).Path; $Seen=(Resolve-Path $Seen).Path; $x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3
function See($name,[scriptblock]$do){ $w=$x.Workbooks.Open($File); try{ & $do $w; New-Item -ItemType Directory -Force "$Seen\$name" | Out-Null; $w.SaveAs("$Seen\$name\48-shape-look.xlsx",51) }catch{ "$name`: $($_.Exception.Message)" }; $w.Close($false) }
try{
 See 'cells' { param($w) $w.Worksheets.Item('Text').Range('A1').Value2='New cell text'; $w.Worksheets.Item('Pictures').Range('A1').Value2='Other words' }
 See 'shape-deleted' { param($w) $w.Worksheets.Item('Shapes').Shapes.Item('Decision').Delete() }
 See 'picture-edit' { param($w) $p=$w.Worksheets.Item('Pictures').Shapes; $p.Item('Cropped').AlternativeText='New words'; $p.Item('Framed').Left+=20; $p.Item('Round picture').LockAspectRatio=0; $p.Item('Round picture').Width=90 }
 See 'same-text' { param($w) $r=$w.Worksheets.Item('Text').Shapes.Item('Mixed text').TextFrame2.TextRange; $r.Text=$r.Text }
 See 'typed-over-link' { param($w) $w.Worksheets.Item('Text').Shapes.Item('From cell').TextFrame2.TextRange.Text='Typed' }
 See 'line-colour' { param($w) $s=$w.Worksheets.Item('Shapes').Shapes; $s.Item('Dashed').Line.ForeColor.RGB=255; $s.Item('Arrow line').Line.ForeColor.RGB=255; $s.Item('Default look').Line.ForeColor.RGB=255; $s.Item('See-through').Fill.ForeColor.RGB=255; $s.Item('No fill').Fill.ForeColor.RGB=255 }
}finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
