# Follows every link to a place in the workbook that sits on an object, in Excel, and reports where each leads. Web links are never opened. usage: links-follow.ps1 -File <xlsx>
param([Parameter(Mandatory=$true)][string]$File)
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3; $x.EnableEvents=$false
function Links($p){ $l=$null; try{ $l=$p.Hyperlink }catch{}; if($l -and -not $l.Address){ ,@($p,$l) }; if($p.Type -eq 6){ foreach($g in $p.GroupItems){ Links $g } } }
try{ $w=$x.Workbooks.Open((Resolve-Path $File).Path,0,$true); foreach($s in $w.Worksheets){ foreach($p in $s.Shapes){ foreach($q in @(Links $p)){ $s.Activate(); $t=$q[1].SubAddress
   $r=try{ $q[1].Follow(); "$($x.ActiveSheet.Name)!$($x.Selection.Address($false,$false))" }catch{ "FAILS: $($_.Exception.Message)" }; "$($s.Name) | $t | -> $r" } } }; $w.Close($false)
}catch{ "PROBLEM $($_.Exception.Message)" }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
