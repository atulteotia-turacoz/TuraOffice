param([Parameter(Mandatory=$true)][string]$Root, [string]$Folders = '*')
# Opens every workbook under a folder in a private Excel, read-only. A file that needs a repair counts as refused.
# Pivot tables refresh on opening and can leave Excel busy for the next file, so a refused file is tried again alone in a new Excel.
function Test-Book([string]$Path, $App) {
  $step='open'; $wb=$null
  try{ $wb=$App.Workbooks.Open($Path,0,$true); $step='read'; [void]$wb.Worksheets.Count; $step='wait'; $App.CalculateUntilAsyncQueriesDone(); $step='close'; $wb.Close($false); return '' }
  catch{ $m=$_.Exception.Message; if($wb){ try{ $wb.Close($false) }catch{} }; return "$step, $m" }
}
function New-Excel { $a=New-Object -ComObject Excel.Application; $a.DisplayAlerts=$false; $a.AskToUpdateLinks=$false; $a }
function Remove-Excel($a) { try{ $a.Quit() }catch{}; [void][Runtime.InteropServices.Marshal]::ReleaseComObject($a); [GC]::Collect(); [GC]::WaitForPendingFinalizers() }
$n=0; $bad=0; $again=@(); $xl=New-Excel
try{ foreach($f in Get-ChildItem $Root -Directory -Filter $Folders | Get-ChildItem -Filter *.xlsx | Sort-Object FullName){ $n++; $e=Test-Book $f.FullName $xl; if($e){ $again+=,@($f.FullName,$e) } } }
finally{ Remove-Excel $xl }
foreach($a in $again){ $xl=New-Excel; try{ $e=Test-Book $a[0] $xl }finally{ Remove-Excel $xl }
  $s=$a[0].Substring($Root.Length).TrimStart('\'); if($e){ $bad++; "REFUSED $s"; "   why: $e" } else { "only the first time: $s ($($a[1]))" } }
"$n files, $bad refused"
