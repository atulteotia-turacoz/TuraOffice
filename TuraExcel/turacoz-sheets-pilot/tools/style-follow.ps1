# Changes named styles and the heading font in Excel and counts which cells follow. Read-only, nothing is saved. usage: style-follow.ps1 -List <file with lines path|sheet|cell|style name or HEADING>
param([string]$List)
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3; $x.EnableEvents=$false
try{ foreach($l in Get-Content $List -Encoding UTF8){ $p,$s,$c,$n=$l.Split('|'); $w=$x.Workbooks.Open((Resolve-Path $p).Path,0,$true); try{ $e=$w.Worksheets.Item($s).Range($c)
  if($n -eq 'HEADING'){ $a=$e.Font.Name; $w.Theme.ThemeFontScheme.MajorFont.Item(1).Name='Georgia'; $b=$e.Font.Name } else { $a=$e.NumberFormat; $w.Styles.Item($n).NumberFormat='0.000 "x"'; $b=$e.NumberFormat }
  "$p | $s!$c $n | $(if($a -ne $b){'follows'}else{'DOES NOT FOLLOW'}) | $a -> $b" }catch{ "$p $c $n : $($_.Exception.Message)" }; $w.Close($false) } }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
