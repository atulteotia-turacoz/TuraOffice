# How Excel keeps the place of objects. usage: place-excel.ps1 -Seen <folder>
param([string]$Seen='results/round6/excel')
$Seen=(Resolve-Path $Seen).Path; $pub=(Resolve-Path 'workbooks/public/originals').Path; $x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3; $x.AskToUpdateLinks=$false
function See($name,$file,[scriptblock]$do){ $w=$x.Workbooks.Open($file,0); try{ & $do $w; New-Item -ItemType Directory -Force "$Seen\$name" | Out-Null; $w.SaveAs("$Seen\$name\$([IO.Path]::GetFileName($file))",51); "$name ok" }catch{ "$name`: $($_.Exception.Message)" }; $w.Close($false) }
$g={ param($w) foreach($s in $w.Worksheets){ if($s.ChartObjects().Count -and -not $s.ProtectContents){ & $script:act $s } } }
try{
 $script:act={ param($s) }; See 'place-saved' "$pub\38-trial-timeline.xlsx" $g; See 'place-saved' "$pub\36-staff-planning.xlsx" $g; See 'place-saved' "$pub\24-risk-log.xlsx" $g
 $script:act={ param($s) $s.Columns.Item(6).ColumnWidth=60 }; See 'place-narrow' "$pub\38-trial-timeline.xlsx" $g
 $script:act={ param($s) $s.Columns.Item(6).ColumnWidth=150 }; See 'place-wide' "$pub\38-trial-timeline.xlsx" $g
 $script:act={ param($s) [void]$s.Columns.Item(6).Insert() }; See 'place-inserted' "$pub\38-trial-timeline.xlsx" $g
}finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
