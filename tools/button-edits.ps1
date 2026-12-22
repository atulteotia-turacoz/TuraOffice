# What Excel does to a formatted button when its text changes, a row goes in above it, or its sheet is copied. usage: button-edits.ps1 -Out <xlsx>
param([string]$Out)
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3
try{ $w=$x.Workbooks.Open((Resolve-Path 'workbooks/extra/originals/50-button-fonts.xlsx').Path,0,$true); $s=$w.Worksheets.Item('Buttons')
 [void]$s.Rows.Item(2).Insert(); $s.Buttons('Bold red').Caption='New words'; $s.Buttons('Mixed').Caption='Other text here'; $s.Copy([Type]::Missing,$s); $w.SaveAs($Out,51); $w.Close($false) }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
