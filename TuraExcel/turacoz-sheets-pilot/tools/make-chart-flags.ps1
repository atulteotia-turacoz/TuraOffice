# Workbook 49: stacked objects of all kinds, and charts with description, hidden, not printed, not locked. Also Excel's own edited copies. usage: -Out <folder> -Seen <folder>
param([string]$Out,[string]$Seen)
$Out=(Resolve-Path $Out).Path; $Seen=(Resolve-Path $Seen).Path; $f="$Out\49-chart-flags.xlsx"; $x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3
function See($name,[scriptblock]$do){ $w=$x.Workbooks.Open($f); try{ & $do $w; New-Item -ItemType Directory -Force "$Seen\$name" | Out-Null; $w.SaveAs("$Seen\$name\49-chart-flags.xlsx",51); "$name ok" }catch{ "$name`: $($_.Exception.Message)" }; $w.Close($false) }
try{
 $w=$x.Workbooks.Add(); $s=$w.Worksheets.Item(1); $s.Name='Stack'; $i=1; foreach($p in 'North,12','South,18','East,7','West,11'){ $a,$b=$p.Split(','); $s.Range("A$i").Value2=$a; $s.Range("B$i").Value2=[double]$b; $i++ }
 $box=$s.Shapes.AddShape(1,150,10,320,200); $box.Name='Panel'; $box.Fill.ForeColor.RGB=0x663300
 function Chart($n,$l,$t,$k){ $c=$s.Shapes.AddChart2(201,$k,$l,$t,130,80); $c.Name=$n; $c.Chart.SetSourceData($s.Range('A1:B4')); $c }
 $c1=Chart 'Sales by region' 160 20 51; $c1.AlternativeText='Columns for four regions'; $c1.Title='Sales'
 $l=$s.Shapes.AddShape(9,250,25,30,20); $l.Name='Badge'; $l.Fill.ForeColor.RGB=0x0066FF
 $b=$s.Buttons().Add(320,20,60,20); $b.Name='Run'; $b.Caption='Run'
 $c2=Chart 'Hidden chart' 310 50 57; $c2.Visible=0
 $c3=Chart 'Not printed' 160 115 51; $c3.ControlFormat | Out-Null; $s.ChartObjects('Not printed').PrintObject=$false; $s.ChartObjects('Not printed').Locked=$false; $s.ChartObjects('Not printed').Placement=3
 $c4=Chart 'On top' 260 100 5; $n=$s.Shapes.AddTextbox(1,270,110,60,20); $n.Name='Note'; $n.TextFrame2.TextRange.Text='Note'
 $g=$s.Shapes.Range(@('Badge','Note')); 
 $w.SaveAs($f,51); $w.Close($false); 'made'
 See 'flags-saved' { param($w) }
 See 'flags-copied' { param($w) $w.Worksheets.Item(1).Copy([Type]::Missing,$w.Worksheets.Item(1)) }
 See 'flags-edited' { param($w) $s=$w.Worksheets.Item(1); $s.Shapes.Item('Hidden chart').Left+=10; $s.ChartObjects('Sales by region').Chart.ChartType=57; $s.Shapes.Item('Panel').Fill.ForeColor.RGB=255; $s.Range('A1').Value2='Nord' }
}catch{ "FAILED line $($_.InvocationInfo.ScriptLineNumber): $($_.Exception.Message)" }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
