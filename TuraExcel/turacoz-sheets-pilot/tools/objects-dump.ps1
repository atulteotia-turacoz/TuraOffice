# Lists what excel-dump.ps1 does not: linked controls, groups with their contents, charts inside groups, chart label texts and the cells they link to. usage: -In <folder> -Out <folder> [-Only <pattern>] [-Edits <json>]
param([Parameter(Mandatory=$true)][string]$In,[Parameter(Mandatory=$true)][string]$Out,[string]$Only='*.xlsx',[string]$Edits)
New-Item -ItemType Directory -Force $Out | Out-Null; $Out=(Resolve-Path $Out).Path; $spec=if($Edits){Get-Content $Edits -Raw | ConvertFrom-Json}
function Try-Get([scriptblock]$b){ try{ & $b }catch{ $null } }
function Show-Shape($p,$in,$ws){ $t=$p.Type; $k="$in$t"
 if($t -eq 6){ "$k group at $($p.TopLeftCell.Address($false,$false))"; foreach($g in $p.GroupItems){ Show-Shape $g "$in  " $ws } }
 elseif($t -eq 8){ $c=$p.ControlFormat; $l=Try-Get{$c.LinkedCell}; "$k control $($p.FormControlType) value=$(Try-Get{$c.Value}) link=$l text=$(Try-Get{$p.OLEFormat.Object.Caption})" }
 elseif($p.HasChart){ $c=$p.Chart; "$k chart type=$($c.ChartType)"; foreach($q in $c.SeriesCollection()){ "$in    $($q.Formula) values=$(@($q.Values) -join ',')"; if($q.HasDataLabels){ "$in    labels=" + (@(1..[math]::Min(@($q.Values).Count,30) | % { $i=$_; Try-Get{ $q.Points($i).DataLabel.Text } }) -join '|') } } }
 else{ "$k text=$(Try-Get{$p.TextFrame2.TextRange.Text -replace '\s+',' '})" }
 $l=Try-Get{$p.Hyperlink}; if($l){ "$in    link=[$($l.Address)] place=[$($l.SubAddress)] tip=[$($l.ScreenTip)] at $(Try-Get{$p.TopLeftCell.Address($false,$false)})" } }
foreach($f in Get-ChildItem $In -Filter $Only){ if($spec -and -not $spec.($f.Name)){continue}
 $x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3; $o=@()
 try{ $w=$x.Workbooks.Open($f.FullName,0,$true); $e=if($spec){$spec.($f.Name)}
  if($e.ops){ foreach($q in $e.ops){ $ws=$w.Worksheets.Item($q[1]); switch($q[0]){ 'insertRow'{[void]$ws.Rows.Item([int]$q[2]).Insert()} 'deleteRow'{[void]$ws.Rows.Item([int]$q[2]).Delete()} 'rename'{$ws.Name=$q[2]} 'chartTitle'{$ws.ChartObjects([int]$q[2]).Chart.ChartTitle.Text=$q[3]} } } }
  if($e.cells){ foreach($c in $e.cells){ $w.Worksheets.Item($c[0]).Range($c[1]).Formula=$c[2] } }
  if($e.xl){ $wb=$w; foreach($c in $e.xl){ [void](& ([scriptblock]::Create($c))) } }
  $x.CalculateFull()
  foreach($s in $w.Worksheets){ $o+="# $($s.Name) protected=$($s.ProtectContents)"; foreach($p in $s.Shapes){ $o+=Show-Shape $p '' $s }
   $o+="hidden rows: below the used part=$(Try-Get{$s.Rows.Item($s.UsedRange.Row+$s.UsedRange.Rows.Count+20).Hidden}) row 5000=$($s.Rows.Item(5000).Hidden) column XA=$($s.Columns.Item(625).Hidden)"
   $o+="breaks: rows $(@($s.HPageBreaks | ? {$_.Type -eq -4135} | % {$_.Location.Row}) -join ',') columns $(@($s.VPageBreaks | ? {$_.Type -eq -4135} | % {$_.Location.Column}) -join ',')" }
  if($w.Charts.Count){ $o+="# tabs: $(@($w.Sheets | % {$_.Name}) -join ' / ')"; foreach($c in $w.Charts){ $o+="chart sheet type=$($c.ChartType)"; foreach($q in $c.SeriesCollection()){ $o+="  $($q.Formula) values=$(@($q.Values) -join ',')" } } }
  $w.Close($false) }catch{ $o+="PROBLEM line $($_.InvocationInfo.ScriptLineNumber): $($_.Exception.Message)" }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
 [IO.File]::WriteAllLines((Join-Path $Out ($f.BaseName+'.txt')),[string[]]$o); "$($f.Name): $($o.Count) lines $(@($o | ? {$_ -like 'PROBLEM*'}) -join ' ')" }
