# Prints one sheet of a workbook to PDF with Excel, to see how its objects look. usage: look.ps1 -File <xlsx> -Sheet <name> -Pdf <file>
param([string]$File,[string]$Sheet,[string]$Pdf)
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3
try{ $w=$x.Workbooks.Open((Resolve-Path $File).Path,0,$true); $s=$w.Worksheets.Item($Sheet); $s.ExportAsFixedFormat(0,(Join-Path (Get-Location) $Pdf))
 foreach($p in $s.Shapes){ if($p.Type -eq 1 -or $p.Type -eq 17){ "$($p.Name) | fill visible=$($p.Fill.Visible) colour=$('{0:X6}' -f $p.Fill.ForeColor.RGB) | line visible=$($p.Line.Visible) | text colour=$('{0:X6}' -f $p.TextFrame2.TextRange.Font.Fill.ForeColor.RGB) | bevel=$($p.ThreeD.BevelTopType)" } }
 $w.Close($false) }catch{ "PROBLEM $($_.Exception.Message)" }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
