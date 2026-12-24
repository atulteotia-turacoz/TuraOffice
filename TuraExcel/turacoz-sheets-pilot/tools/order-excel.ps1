# How Excel keeps stacking order and chart names. usage: order-excel.ps1 -Seen <folder>
param([string]$Seen='results/round6/excel')
$Seen=(Resolve-Path $Seen).Path; $f=(Resolve-Path 'workbooks/extra/originals/45-links.xlsx').Path; $x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3; $x.AskToUpdateLinks=$false
function See($name,[scriptblock]$do){ $w=$x.Workbooks.Open($f,0); try{ & $do $w; New-Item -ItemType Directory -Force "$Seen\$name" | Out-Null; $w.SaveAs("$Seen\$name\45-links.xlsx",51); "$name ok" }catch{ "$name`: $($_.Exception.Message)" }; $w.Close($false) }
try{
 See 'order-saved' { param($w) }
 See 'order-copied' { param($w) $w.Worksheets.Item('Home').Copy([Type]::Missing,$w.Worksheets.Item('Home')) }
 See 'order-edited' { param($w) $s=$w.Worksheets.Item('Home'); $s.Shapes.Item('Logo').Left+=20; $s.Shapes.Item('Box').Delete(); $n=$s.Shapes.AddShape(1,10,10,40,20); $n.Name='New one'; $s.Shapes.Item('Chart').Height+=10; $s.ChartObjects('Chart').Chart.ChartType=51 }
 See 'order-front' { param($w) $s=$w.Worksheets.Item('Home'); $s.Shapes.Item('To name').ZOrder(0); $s.Shapes.Item('Chart').ZOrder(1) }
}finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
