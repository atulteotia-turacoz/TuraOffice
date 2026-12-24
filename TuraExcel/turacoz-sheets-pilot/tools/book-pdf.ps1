# Prints whole workbooks to PDF with Excel, to compare their look. usage: book-pdf.ps1 -List <text file with lines "xlsx|pdf">
param([string]$List)
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3; $x.AskToUpdateLinks=$false
try{ foreach($l in Get-Content $List -Encoding UTF8){ $a,$b=$l.Split('|'); try{ $w=$x.Workbooks.Open((Resolve-Path $a).Path,0,$true); $w.ExportAsFixedFormat(0,(Join-Path (Get-Location) $b)); $w.Close($false) }catch{ "PROBLEM $a $($_.Exception.Message)" } } }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
