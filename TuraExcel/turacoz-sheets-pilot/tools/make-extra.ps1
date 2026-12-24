# Builds the four self-made workbooks for the retest of B21 to B27 (linked controls, grouped charts, page breaks, part-grid lines, hidden rows). usage: make-extra.ps1 -Out <folder>
param([Parameter(Mandatory=$true)][string]$Out)
$ErrorActionPreference='Stop'; $x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3
function New-Book([string[]]$names){ $w=$x.Workbooks.Add(); while($w.Worksheets.Count -lt $names.Count){ $null=$w.Worksheets.Add([Type]::Missing,$w.Worksheets.Item($w.Worksheets.Count)) }; $i=1; foreach($n in $names){ $w.Worksheets.Item($i).Name=$n; $i++ }; $w }
function Add-Set($s,$left,$top,$link,$n){ $k=@(); $g=$s.Shapes.AddFormControl(4,$left,$top,150,20+22*$n); $k+=$g.Name
  1..$n | % { $o=$s.Shapes.AddFormControl(7,$left+8,$top-8+22*$_,120,18); $o.OLEFormat.Object.Caption="Answer $_"; if($_ -eq 1){$o.ControlFormat.LinkedCell=$link}; $k+=$o.Name }; ,$k }
try{
 # 41: a form. Answers in E2 to E9, a protected sheet that scores them
 $w=New-Book 'Form','Score','Help'; $s=$w.Worksheets.Item('Form')
 1..5 | % { $s.Cells.Item($_,12).Value2="Choice $_" }; $s.Range('A1').Value2='Question'; $s.Range('E1').Value2='Answer'
 2..9 | % { $s.Cells.Item($_,1).Value2="Question $($_-1)" }
 $null=Add-Set $s 20 200 '$E$2' 3; $null=Add-Set $s 200 200 '$E$3' 4
 $k=Add-Set $s 380 200 '$E$4' 5; $s.Shapes.Range([object[]]$k).Group().Name='Grouped set A'; $k=Add-Set $s 560 200 '$E$5' 3; $s.Shapes.Range([object[]]$k).Group().Name='Grouped set B'
 $o=$s.Shapes.AddFormControl(1,20,340,100,18); $o.ControlFormat.LinkedCell='$E$6'; $o=$s.Shapes.AddFormControl(2,20,370,100,18); $o.ControlFormat.ListFillRange='$L$1:$L$5'; $o.ControlFormat.LinkedCell='$E$7'
 $o=$s.Shapes.AddFormControl(6,140,340,100,60); $o.ControlFormat.ListFillRange='$L$1:$L$5'; $o.ControlFormat.LinkedCell='$E$8'; $o=$s.Shapes.AddFormControl(9,260,340,20,40); $o.ControlFormat.LinkedCell='$E$9'
 $s.Range('E2').Value2=1; $s.Range('E3').Value2=2; $s.Range('E4').Value2=1; $s.Range('E5').Value2=3; $s.Range('E6').Value2=$true; $s.Range('E7').Value2=2; $s.Range('E8').Value2=2; $s.Range('E9').Value2=5
 $d=$w.Worksheets.Item('Score'); 2..5 | % { $d.Cells.Item($_,1).Formula="=Form!A$_"; $d.Cells.Item($_,2).Formula="=Form!E$_*10" }; $d.Range('B6').Formula='=SUM(B2:B5)'; $d.Range('B7').Formula='=IF(B6>80,"High","Low")'; $d.Protect('pilot')
 $h=$w.Worksheets.Item('Help'); $h.Range('A1:C12').Value2='Text'; $h.Rows.Item('13:1048576').Hidden=$true; $h.Range('D:XFD').EntireColumn.Hidden=$true
 $w.SaveAs("$Out\41-form.xlsx",51); $w.Close($false)
 # 42: charts in groups, a timeline with labels from cells, page breaks, lines
 $w=New-Book 'Numbers','Charts','Timeline','Pages','Lines'; $s=$w.Worksheets.Item('Numbers'); $s.Range('A1').Value2='Site'; $s.Range('B1').Value2='Planned'; $s.Range('C1').Value2='Actual'
 2..7 | % { $s.Cells.Item($_,1).Value2="Site $($_-1)"; $s.Cells.Item($_,2).Value2=10*$_; $s.Cells.Item($_,3).Value2=7*$_ }
 $c=$w.Worksheets.Item('Charts'); $n=@(); foreach($q in @(51,20,'A1:B7'),@(4,340,'A1:C7')){ $p=$c.Shapes.AddChart2(-1,$q[0],$q[1],60,300,200); $p.Chart.SetSourceData($s.Range($q[2])); $n+=$p.Name }
 $g=$c.Shapes.Range([object[]]$n).Group(); $g.Name='Two charts'; $b=$c.Shapes.AddShape(1,20,20,620,30); $b.TextFrame2.TextRange.Text='Recruitment'; $b.Name='Banner'; $g2=$c.Shapes.Range([object[]]('Two charts','Banner')).Group(); $g2.Name='Panel'
 $p=$c.Shapes.AddChart2(-1,51,20,320,300,200); $p.Chart.SetSourceData($s.Range('A1:C7')); $p.Name='Loose chart'; $c.Range('A1').Value2='Recruitment charts'
 $t=$w.Worksheets.Item('Timeline'); $t.Range('A1').Value2='Date'; $t.Range('B1').Value2='Height'; $t.Range('C1').Value2='Milestone'; $i=2; foreach($m in 'Protocol','Ethics','First patient','Last patient','Database lock','Report'){ $t.Cells.Item($i,1).Value2=45000+60*($i-2); $t.Cells.Item($i,2).Value2=1+($i%3); $t.Cells.Item($i,3).Value2=[string]$m; $i++ }; $t.Range('A2:A7').NumberFormat='dd mmm yyyy'
 $p=$t.Shapes.AddChart2(-1,-4169,200,20,520,260); $h=$p.Chart; while($h.SeriesCollection().Count){ $null=$h.SeriesCollection(1).Delete() }; $r=$h.SeriesCollection().NewSeries(); $r.Name='Milestones'; $r.XValues=$t.Range('A2:A7'); $r.Values=$t.Range('B2:B7'); $h.ChartType=-4169
 $r.HasDataLabels=$true; $dl=$r.DataLabels(); $null=$dl.Format.TextFrame2.TextRange.InsertChartField(7,'=Timeline!$C$2:$C$7'); $dl.ShowRange=$true; $dl.ShowValue=$false; $dl.Position=0; $h.Axes(1).TickLabels.NumberFormat='mmm yyyy'; $h.Axes(1).MinimumScale=44990; $h.Axes(1).MaximumScale=45320
 $g=$w.Worksheets.Item('Pages'); $g.Range('A1:P90').Value2=1; $null=$g.HPageBreaks.Add($g.Range('A30')); $null=$g.HPageBreaks.Add($g.Range('A60')); $null=$g.VPageBreaks.Add($g.Range('E1'))
 $l=$w.Worksheets.Item('Lines'); $l.Range('A1').Value2='Lines'; 10..14 | % { $l.Range("B$_").Borders.Item(9).LineStyle=1; $l.Range("D$_").Borders.Item(8).LineStyle=1 }; $l.Range('F11').Borders.Item(9).LineStyle=1; $l.Range('H12').Borders.Item(8).LineStyle=1; $l.Range('J11:J12').Borders.LineStyle=1; $l.Range('B10:J14').Value2=1
 $w.Worksheets.Item(1).Activate(); $w.SaveAs("$Out\42-layout.xlsx",51); $w.Close($false)
 # 43: a grouped, protected timeline whose labels come from another sheet; one label is still empty
 $w=New-Book 'Dates','Panel'; $t=$w.Worksheets.Item('Dates'); $t.Range('A1').Value2='Date'; $t.Range('B1').Value2='Height'; $t.Range('C1').Value2='Milestone'; $i=2; foreach($m in 'Protocol','Ethics','','Last patient','Report'){ $t.Cells.Item($i,1).Value2=45000+60*($i-2); $t.Cells.Item($i,2).Value2=1+($i%3); $t.Cells.Item($i,3).Value2=[string]$m; $i++ }; $t.Range('A2:A6').NumberFormat='dd mmm yyyy'; $t.Range('A:A').ColumnWidth=14
 $c=$w.Worksheets.Item('Panel'); $c.Range('A1').Formula='="First date "&TEXT(Dates!A2,"yyyy")'; $p=$c.Shapes.AddChart2(-1,-4169,20,60,520,260); $h=$p.Chart; while($h.SeriesCollection().Count){ $null=$h.SeriesCollection(1).Delete() }; $r=$h.SeriesCollection().NewSeries(); $r.Name='Milestones'; $r.XValues=$t.Range('A2:A6'); $r.Values=$t.Range('B2:B6'); $h.ChartType=-4169
 $r.HasDataLabels=$true; $dl=$r.DataLabels(); $null=$dl.Format.TextFrame2.TextRange.InsertChartField(7,'=Dates!$C$2:$C$6'); $dl.ShowRange=$true; $dl.ShowValue=$false; $dl.Position=0; $h.Axes(1).TickLabels.NumberFormat='mmm yyyy'
 $b=$c.Shapes.AddShape(1,20,20,520,30); $b.TextFrame2.TextRange.Text='Milestones'; $b.Name='Box'; $c.Shapes.Range([object[]]($p.Name,'Box')).Group().Name='Timeline panel'; $c.Protect('pilot')
 $w.SaveAs("$Out\43-grouped-labels.xlsx",51); $w.Close($false)
 # 44: a chart sheet between two sheets
 $w=New-Book 'Data','Notes'; $s=$w.Worksheets.Item('Data'); $s.Range('A1').Value2='Site'; $s.Range('B1').Value2='Planned'; 2..7 | % { $s.Cells.Item($_,1).Value2="Site $($_-1)"; $s.Cells.Item($_,2).Value2=10*$_ }; $w.Worksheets.Item('Notes').Range('A1').Value2='Notes'
 $c=$w.Charts.Add([Type]::Missing,$s); $c.SetSourceData($s.Range('A1:B7')); $c.ChartType=51; $c.Name='Summary chart'; $s.Activate()
 $w.SaveAs("$Out\44-chart-sheet.xlsx",51); $w.Close($false); 'made'
} catch { "FAILED line $($_.InvocationInfo.ScriptLineNumber): $($_.Exception.Message)" } finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
