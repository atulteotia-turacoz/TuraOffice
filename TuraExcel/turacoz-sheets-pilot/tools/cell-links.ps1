# Excel's own answer for the sample cells of cell-links-pick.py: named style | theme font (1 heading, 2 body, 0 none) | leading apostrophe. usage: cell-links.ps1 -List <file>   (read-only, macros off)
param([string]$List)
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3; $x.ScreenUpdating=$false; $x.EnableEvents=$false
$rows=Get-Content $List -Encoding UTF8 | ForEach-Object { ,($_.Split("`t")) }
try{ foreach($g in ($rows | Group-Object { $_[0] })){ $r=@{}
  foreach($k in 0,1){ $w=$x.Workbooks.Open($g.Group[0][$k],0,$true); foreach($q in $g.Group){ foreach($c in $q[4..($q.Count-1)]){ $s,$a=$c.Split([char]31); $e=$w.Worksheets.Item($s).Range($a); $r["$k$c"]="$($e.Style.Name)|$($e.Font.ThemeFont)|$($e.PrefixCharacter)" } }; $w.Close($false) }
  foreach($q in $g.Group){ $d=@($q[4..($q.Count-1)] | ForEach-Object { if($r["0$_"] -ne $r["1$_"]){"$($_.Split([char]31)[1]) $($r["0$_"]) -> $($r["1$_"])"} }); "$(Split-Path $g.Name -Leaf) | $($q[2]) x$($q[3]) | differs in Excel: $($d.Count) of $($q.Count-4) | $($d | Select-Object -First 1)" } } }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
