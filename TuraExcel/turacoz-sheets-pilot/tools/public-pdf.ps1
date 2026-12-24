# Excel's own PDF of the sheet that is active when each public workbook opens (the same sheet GridCraft exports)
param($In, $Out)
$x = New-Object -ComObject Excel.Application; $x.Visible = $false; $x.DisplayAlerts = $false; $x.AutomationSecurity = 3
try { foreach ($f in Get-ChildItem $In -Filter *.xlsx | Sort-Object Name) { try { $wb = $x.Workbooks.Open($f.FullName, 0, $true); $n = $wb.ActiveSheet.Name; $wb.ActiveSheet.ExportAsFixedFormat(0, (Join-Path $Out ($f.BaseName + '.pdf'))); "$($f.BaseName): $n"; $wb.Close($false) } catch { "$($f.BaseName): $($_.Exception.Message)" } } }
finally { $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
