param([string]$Folder,[string]$Filter='v*.xlsx')
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3
try{ foreach($f in Get-ChildItem (Join-Path $Folder $Filter)|Sort-Object {[int]($_.Name -replace '^v(\d+).*','$1')}){ $w=$x.Workbooks.Open($f.FullName,0,$true); $s=$w.Worksheets.Item(1); "$($f.BaseName): rows "+((1..14|ForEach-Object{$s.Rows.Item($_).Height}) -join ' ')+"  std $($s.StandardHeight)"; $w.Close($false) } }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
