# Builds workbook 46: links on newer charts (waterfall, funnel) and on a shape, next to a linked picture-free sheet. usage: make-links-2.ps1 -Out <folder>
param([Parameter(Mandatory=$true)][string]$Out)
$ErrorActionPreference='Stop'; $x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3
try{ $w=$x.Workbooks.Add(); $s=$w.Worksheets.Item(1); $s.Name='Costs'; $null=$w.Worksheets.Add([Type]::Missing,$s); $w.Worksheets.Item(2).Name='Notes'
 $i=1; foreach($r in @('Step','Cost'),@('Start',100),@('Design',-20),@('Sites',-35),@('Grant',40),@('Audit',-10)){ $s.Range("A$i").Formula=[string]$r[0]; $s.Range("B$i").Formula=[string]$r[1]; $i++ }
 $n=@('Waterfall','Funnel'); $t=@(119,123); 0..1 | % { $s.Activate(); $null=$s.Range('A1:B6').Select(); $p=$s.Shapes.AddChart2(-1,$t[$_],200,(20+230*$_),320,210); $p.Name=$n[$_]; $a=@('','https://example.org/funnel')[$_]; $u=@('Notes!A1','')[$_]; $null=$s.Hyperlinks.Add($p,$a,$u,"tip $($n[$_])") }
 $p=$s.Shapes.AddShape(1,20,300,120,30); $p.Name='Button'; $null=$s.Hyperlinks.Add($p,'','Notes!A1','')
 $null=$s.Range('A1').Select(); $w.SaveAs("$Out\46-links-charts.xlsx",51); $w.Close($false); 'made'
}catch{ "FAILED line $($_.InvocationInfo.ScriptLineNumber): $($_.Exception.Message)" }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
