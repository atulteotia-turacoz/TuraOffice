# Excel's own result for workbook 49 after the edits in tools/edits-extra*.json
$Out=(Resolve-Path 'results/round6/expected').Path; $File=(Resolve-Path 'workbooks/extra/originals/49-chart-flags.xlsx').Path
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3
function See($name,[scriptblock]$do){ $w=$x.Workbooks.Open($File); try{ & $do $w; New-Item -ItemType Directory -Force "$Out\$name" | Out-Null; $w.SaveAs("$Out\$name\49-chart-flags.xlsx",51); "$name ok" }catch{ "$name`: $($_.Exception.Message)" }; $w.Close($false) }
try{
 See 'roundtrip' { param($w) }
 See 'edited' { param($w) $s=$w.Worksheets.Item('Stack'); $s.Range('A1').Value2='Nord'; $s.Range('B2').Value2=25 }
 See 'structural' { param($w) $s=$w.Worksheets.Item('Stack'); $s.Name="Dr's stack"; [void]$s.Rows.Item(1).Insert(); [void]$s.Columns.Item(1).Insert() }
 See 'links2' { param($w) $w.Worksheets.Item('Stack').Copy([Type]::Missing,$w.Worksheets.Item('Stack')) }
}finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
