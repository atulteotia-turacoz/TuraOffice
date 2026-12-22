# Builds the synthetic stand-in workbooks with desktop Excel (COM). All data is invented.
# Usage: powershell -File make-workbooks.ps1 -Out <folder>
param([Parameter(Mandatory = $true)][string]$Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$rng = New-Object System.Random 42
$x = New-Object -ComObject Excel.Application
$x.Visible = $false; $x.DisplayAlerts = $false; $x.ScreenUpdating = $false

function Set-Grid($ws, [int]$row, [int]$col, $rows) {
    $h = $rows.Count; $w = $rows[0].Count
    $a = New-Object 'object[,]' $h, $w
    for ($i = 0; $i -lt $h; $i++) { for ($j = 0; $j -lt $w; $j++) { $a[$i, $j] = $rows[$i][$j] } }
    $ws.Range($ws.Cells.Item($row, $col), $ws.Cells.Item($row + $h - 1, $col + $w - 1)).Value2 = $a
}
function Save-Book($wb, [string]$name) {
    $wb.Author = 'Pilot'
    $wb.RemovePersonalInformation = $true
    $wb.Worksheets.Item(1).Activate()
    $p = Join-Path $Out $name
    if (Test-Path $p) { Set-ItemProperty $p IsReadOnly $false; Remove-Item $p }
    $wb.SaveAs($p, 51); $wb.Close($false); "saved $name"
}
function D([string]$s) { ([datetime]$s).ToOADate() }

try {
    # ---------------------------------------------------------------- 01 budget: formulas, charts, print
    $wb = $x.Workbooks.Add(-4167)
    $b = $wb.Worksheets.Item(1); $b.Name = 'Budget'
    $r = $wb.Worksheets.Add([Type]::Missing, $b); $r.Name = 'Rates'
    $s = $wb.Worksheets.Add([Type]::Missing, $r); $s.Name = 'Summary'
    Set-Grid $r 1 1 @(@('Role', 'Rate per hour'), @('Medical writer', 2400), @('Editor', 1600), @('Designer', 1500), @('Statistician', 3200), @('Project manager', 2100))
    $r.Range('D1').Value2 = 'GST rate'; $r.Range('E1').Value2 = 0.18; $r.Range('E1').NumberFormat = '0%'
    [void]$wb.Names.Add('RateTable', '=Rates!$A$2:$B$6'); [void]$wb.Names.Add('GST', '=Rates!$E$1')
    Set-Grid $b 1 1 @(, @('Project', 'Role', 'Start', 'End', 'Working days', 'Hours', 'Rate', 'Fee', 'Actual', 'Variance %', 'Status'))
    $projects = 'Alpha manuscript', 'Beta CSR', 'Gamma slide deck', 'Delta poster', 'Epsilon review'
    $roles = 'Medical writer', 'Editor', 'Designer', 'Statistician', 'Project manager'
    $row = 2
    foreach ($p in $projects) { foreach ($ro in $roles) {
        $st = (D '2026-01-05') + $rng.Next(0, 200); $en = $st + $rng.Next(10, 60)
        Set-Grid $b $row 1 @(, @($p, $ro, $st, $en))
        $b.Range("F$row").Value2 = $rng.Next(8, 120)
        $b.Range("I$row").Value2 = $rng.Next(20, 300) * 1000
        $row++
    } }
    $b.Range('E2:E26').Formula = '=NETWORKDAYS(C2,D2)'
    $b.Range('G2:G26').Formula = '=VLOOKUP(B2,RateTable,2,FALSE)'
    $b.Range('H2:H26').Formula = '=ROUND(F2*G2*(1+GST),2)'
    $b.Range('J2:J26').Formula = '=IFERROR((I2-H2)/H2,0)'
    $b.Range('K2:K26').Formula = '=IF(J2>0.1,"Over",IF(J2<-0.1,"Under","On track"))'
    $b.Range('A27').Value2 = 'Total'
    $b.Range('F27').Formula = '=SUM(F2:F26)'; $b.Range('H27').Formula = '=SUM(H2:H26)'; $b.Range('I27').Formula = '=SUM(I2:I26)'
    $b.Range('J27').Formula = '=(I27-H27)/H27'
    $b.Range('C2:D26').NumberFormat = 'dd-mmm-yyyy'
    $b.Range('G2:I27').NumberFormat = '[$' + [char]0x20B9 + '-4009] #,##0.00'
    $b.Range('J2:J27').NumberFormat = '0.0%;[Red]-0.0%'
    $hd = $b.Range('A1:K1'); $hd.Font.Bold = $true; $hd.Interior.Color = 0x5A6B0F; $hd.Font.Color = 0xFFFFFF; $hd.WrapText = $true
    $b.Range('A27:K27').Font.Bold = $true; $b.Range('A27:K27').Borders.Item(8).LineStyle = 1; $b.Range('A27:K27').Borders.Item(9).LineStyle = -4119
    [void]$b.Columns.AutoFit()
    $fc = $b.Range('K2:K26').FormatConditions.Add(1, 3, '="Over"'); $fc.Font.Color = 0x0000C0; $fc.Interior.Color = 0xCEC7FF
    [void]$b.Range('J2:J26').FormatConditions.AddColorScale(3)
    [void]$b.Range('F2:F26').FormatConditions.AddDatabar()
    $v = $b.Range('B2:B26').Validation; [void]$v.Add(3, 1, 1, '=Rates!$A$2:$A$6')
    $b.Activate(); $x.ActiveWindow.SplitColumn = 1; $x.ActiveWindow.SplitRow = 1; $x.ActiveWindow.FreezePanes = $true
    $ps = $b.PageSetup
    $ps.PrintArea = '$A$1:$K$27'; $ps.PrintTitleRows = '$1:$1'; $ps.Orientation = 2; $ps.PaperSize = 9
    $ps.Zoom = $false; $ps.FitToPagesWide = 1; $ps.FitToPagesTall = $false
    $ps.CenterHeader = '&"Calibri,Bold"Project budget'; $ps.RightFooter = 'Page &P of &N'; $ps.LeftFooter = '&D'
    $ps.LeftMargin = 36; $ps.RightMargin = 36; $ps.CenterHorizontally = $true
    Set-Grid $s 1 1 @(, @('Project', 'Planned fee', 'Actual', 'Average variance', 'Largest role fee', 'Weighted rate'))
    for ($i = 0; $i -lt 5; $i++) { $s.Cells.Item($i + 2, 1).Value2 = $projects[$i] }
    $s.Range('B2:B6').Formula = '=SUMIFS(Budget!$H$2:$H$26,Budget!$A$2:$A$26,$A2)'
    $s.Range('C2:C6').Formula = '=SUMIFS(Budget!$I$2:$I$26,Budget!$A$2:$A$26,$A2)'
    $s.Range('D2:D6').Formula = '=AVERAGEIF(Budget!$A$2:$A$26,$A2,Budget!$J$2:$J$26)'
    $s.Range('E2:E6').Formula = '=MAXIFS(Budget!$H$2:$H$26,Budget!$A$2:$A$26,$A2)'
    $s.Range('F2:F6').Formula = '=SUMPRODUCT((Budget!$A$2:$A$26=$A2)*Budget!$F$2:$F$26*Budget!$G$2:$G$26)/SUMIFS(Budget!$F$2:$F$26,Budget!$A$2:$A$26,$A2)'
    $s.Range('A7').Value2 = 'Total'; $s.Range('B7').Formula = '=SUM(B2:B6)'; $s.Range('C7').Formula = '=SUM(C2:C6)'
    $s.Range('A8').Value2 = 'Check (should be 0)'; $s.Range('B8').Formula = '=ROUND(B7-Budget!H27,2)'
    $s.Range('B2:C7,E2:F6').NumberFormat = '#,##0'; $s.Range('D2:D6').NumberFormat = '0.0%'; [void]$s.Columns.AutoFit()
    $co = $s.ChartObjects().Add(20, 170, 460, 250); $co.Name = 'FeeChart'; $ch = $co.Chart
    $ch.ChartType = 51; $ch.SetSourceData($s.Range('A1:C6')); $ch.HasTitle = $true; $ch.ChartTitle.Text = 'Planned and actual fees'
    $ax = $ch.Axes(2); $ax.MinimumScale = 0; $ax.MaximumScale = 2000000; $ax.MajorUnit = 500000; $ax.HasTitle = $true; $ax.AxisTitle.Text = 'INR'
    $ch.SeriesCollection(1).HasDataLabels = $true; $ch.SeriesCollection(1).Format.Fill.ForeColor.RGB = 0x5A6B0F
    $co2 = $s.ChartObjects().Add(500, 170, 360, 250); $co2.Name = 'ShareChart'; $c2 = $co2.Chart; $c2.ChartType = 5
    $c2.SetSourceData($s.Range('A1:B6')); $c2.HasTitle = $true; $c2.ChartTitle.Text = 'Share of planned fees'
    Save-Book $wb '01-project-budget.xlsx'

    # ---------------------------------------------------------------- 02 tracker: table, filter, slicer, notes, links
    $wb = $x.Workbooks.Add(-4167); $t = $wb.Worksheets.Item(1); $t.Name = 'Tracker'
    Set-Grid $t 1 1 @(, @('ID', 'Account', 'Region', 'Stage', 'Value', 'Probability', 'Weighted', 'Next step', 'Due', 'Days left'))
    $regions = 'India', 'APAC', 'US', 'LATAM'; $stages = 'Lead', 'Proposal', 'Negotiation', 'Won', 'Lost'; $probs = 0.1, 0.3, 0.6, 1, 0
    $rows = @()
    for ($i = 1; $i -le 60; $i++) { $k = $rng.Next(0, 5)
        $rows += , @(('BD-{0:000}' -f $i), "Account $i", $regions[$rng.Next(0, 4)], $stages[$k], ($rng.Next(5, 90) * 10000), $probs[$k], $null, 'Follow up', ((D '2026-12-01') + $rng.Next(0, 90))) }
    Set-Grid $t 2 1 $rows
    $lo = $t.ListObjects.Add(1, $t.Range('A1:J61'), $null, 1); $lo.Name = 'Deals'; $lo.TableStyle = 'TableStyleMedium7'
    $t.Range('G2').Formula = '=[@Value]*[@Probability]'; $t.Range('J2').Formula = '=[@Due]-DATE(2026,12,1)'
    if (-not $t.Range('G61').HasFormula) { $t.Range('G2:G61').Formula = '=[@Value]*[@Probability]' }
    if (-not $t.Range('J61').HasFormula) { $t.Range('J2:J61').Formula = '=[@Due]-DATE(2026,12,1)' }
    $lo.ShowTotals = $true; $lo.ListColumns.Item(7).TotalsCalculation = 1; $lo.ListColumns.Item(5).TotalsCalculation = 1; $lo.ListColumns.Item(10).TotalsCalculation = 0
    $t.Range('I2:I61').NumberFormat = 'dd-mmm-yy'; $t.Range('J2:J61').NumberFormat = '0'; $t.Range('E2:E62,G2:G62').NumberFormat = '#,##0'; $t.Range('F2:F61').NumberFormat = '0%'
    $v = $t.Range('D2:D61').Validation; [void]$v.Add(3, 1, 1, 'Lead,Proposal,Negotiation,Won,Lost'); $v.ErrorMessage = 'Pick a stage from the list'
    $v = $t.Range('F2:F61').Validation; [void]$v.Add(2, 1, 1, '0', '1')
    [void]$t.Range('B2').AddComment('Check the contact before sending'); [void]$t.Hyperlinks.Add($t.Range('H2'), 'https://example.com/', '', 'Open the note', 'Follow up')
    [void]$lo.Range.AutoFilter(3, 'India')
    [void]$t.Columns.AutoFit()
    $sc = $wb.SlicerCaches.Add2($lo, 'Stage'); $sl = $sc.Slicers.Add($t, [Type]::Missing, 'StageSlicer', 'Stage', 20, 760, 140, 160)
    $g = $wb.Worksheets.Add([Type]::Missing, $t); $g.Name = 'ByRegion'
    Set-Grid $g 1 1 @(, @('Region', 'Deals', 'Weighted value', 'Won value'))
    for ($i = 0; $i -lt 4; $i++) { $g.Cells.Item($i + 2, 1).Value2 = $regions[$i] }
    $g.Range('B2:B5').Formula = '=COUNTIF(Deals[Region],A2)'; $g.Range('C2:C5').Formula = '=SUMIFS(Deals[Weighted],Deals[Region],A2)'
    $g.Range('D2:D5').Formula = '=SUMIFS(Deals[Value],Deals[Region],A2,Deals[Stage],"Won")'
    $g.Range('A7').Value2 = 'Visible rows'; $g.Range('B7').Formula = '=SUBTOTAL(103,Deals[ID])'
    Save-Book $wb '02-bd-tracker.xlsx'

    # ---------------------------------------------------------------- 03 pivot: page filter, item filter, pivot chart
    $wb = $x.Workbooks.Add(-4167); $d = $wb.Worksheets.Item(1); $d.Name = 'Data'
    $months = 'Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun'; $svc = 'Manuscript', 'Regulatory', 'Slides', 'Training'
    $rows = @(, @('Month', 'Region', 'Service', 'Client type', 'Hours', 'Fee'))
    for ($i = 0; $i -lt 300; $i++) { $h = $rng.Next(2, 60); $rows += , @($months[$rng.Next(0, 6)], $regions[$rng.Next(0, 4)], $svc[$rng.Next(0, 4)], @('Pharma', 'Device', 'Academic')[$rng.Next(0, 3)], $h, ($h * $rng.Next(15, 33) * 100)) }
    Set-Grid $d 1 1 $rows
    $pw = $wb.Worksheets.Add([Type]::Missing, $d); $pw.Name = 'Pivot'
    $pc = $wb.PivotCaches().Create(1, 'Data!R1C1:R301C6'); $pt = $pc.CreatePivotTable('Pivot!R4C1', 'FeePivot')
    $f = $pt.PivotFields('Client type'); $f.Orientation = 3; $f.CurrentPage = 'Pharma'
    $f = $pt.PivotFields('Service'); $f.Orientation = 1
    $f = $pt.PivotFields('Region'); $f.Orientation = 2
    $df = $pt.AddDataField($pt.PivotFields('Fee'), 'Total fee', -4157); $df.NumberFormat = '#,##0'
    $pt.PivotFields('Service').PivotItems('Training').Visible = $false
    $pt.PivotFields('Region').PivotItems('LATAM').Visible = $false
    $pw.Range('H4').Value2 = 'Manuscript, India'; $pw.Range('I4').Formula = '=GETPIVOTDATA("Total fee",$A$4,"Service","Manuscript","Region","India")'
    $pw.Range('H5').Value2 = 'Same from data'; $pw.Range('I5').Formula = '=SUMIFS(Data!F2:F301,Data!C2:C301,"Manuscript",Data!B2:B301,"India",Data!D2:D301,"Pharma")'
    $co = $pw.ChartObjects().Add(20, 220, 420, 230); $co.Name = 'PivotChart'; $co.Chart.SetSourceData($pt.TableRange1); $co.Chart.ChartType = 52
    $p2 = $wb.Worksheets.Add([Type]::Missing, $pw); $p2.Name = 'Pivot2'
    $pt2 = $pc.CreatePivotTable('Pivot2!R3C1', 'HoursPivot')
    $f = $pt2.PivotFields('Region'); $f.Orientation = 1; $f.Position = 1
    $f = $pt2.PivotFields('Service'); $f.Orientation = 1; $f.Position = 2
    [void]$pt2.AddDataField($pt2.PivotFields('Hours'), 'Total hours', -4157)
    $df = $pt2.AddDataField($pt2.PivotFields('Fee'), 'Average fee', -4106); $df.NumberFormat = '#,##0.0'
    Save-Book $wb '03-pivot-report.xlsx'

    # ---------------------------------------------------------------- 04 timesheet: formatting, protection, page breaks
    $wb = $x.Workbooks.Add(-4167); $w = $wb.Worksheets.Item(1); $w.Name = 'Timesheet'
    $w.Range('A1:H1').Merge(); $w.Range('A1').Value2 = 'Weekly timesheet'; $w.Range('A1').Font.Size = 18; $w.Range('A1').Font.Name = 'Georgia'; $w.Range('A1').HorizontalAlignment = -4108
    $w.Range('A2').Value2 = 'Submit by Friday noon'; $w.Range('A2').Characters(11, 6).Font.Bold = $true; $w.Range('A2').Characters(11, 6).Font.Color = 0x0000C0
    Set-Grid $w 4 1 @(, @('Person', 'Task', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Total'))
    for ($i = 5; $i -le 84; $i++) { Set-Grid $w $i 1 @(, @("Person $([math]::Floor(($i-5)/4)+1)", "Task $(($i-5)%4+1)", ($rng.Next(0, 17) / 48), ($rng.Next(0, 17) / 48), ($rng.Next(0, 17) / 48), ($rng.Next(0, 17) / 48), ($rng.Next(0, 17) / 48))) }
    $w.Range('H5:H84').Formula = '=SUM(C5:G5)'; $w.Range('C5:H85').NumberFormat = '[h]:mm'
    $w.Range('A85').Value2 = 'Total'; $w.Range('C85:H85').Formula = '=SUM(C5:C84)'
    $w.Range('A4:H85').Borders.LineStyle = 1; $w.Range('A4:H85').Borders.Color = 0xBFBFBF; $w.Range('A4:H4').Orientation = 45
    $w.Range('B5').WrapText = $true; $w.Range('B5').Value2 = "Task 1`nlong second line"; $w.Rows.Item(5).RowHeight = 32
    $w.Columns.Item(10).Hidden = $true; $w.Range('J4').Value2 = 'hidden note'; [void]$w.Range('A6:A8').EntireRow.Group(); $w.Columns.Item(2).ColumnWidth = 24.5
    [void]$w.HPageBreaks.Add($w.Range('A45')); $w.PageSetup.PrintTitleRows = '$4:$4'; $w.PageSetup.PaperSize = 9
    $w.Range('C5:G84').Locked = $false; $w.Protect('pilot')
    Save-Book $wb '04-timesheet.xlsx'

    # ---------------------------------------------------------------- 05 statistics: dynamic arrays, stats, scatter
    $wb = $x.Workbooks.Add(-4167); $q = $wb.Worksheets.Item(1); $q.Name = 'Data'
    $rows = @(, @('Subject', 'Arm', 'Dose', 'Response'))
    for ($i = 1; $i -le 60; $i++) { $dose = @(0, 10, 20, 40)[$i % 4]; $rows += , @($i, @('Placebo', 'Low', 'Mid', 'High')[$i % 4], $dose, [math]::Round(5 + $dose * 0.22 + $rng.NextDouble() * 4, 2)) }
    Set-Grid $q 1 1 $rows
    $a = $wb.Worksheets.Add([Type]::Missing, $q); $a.Name = 'Analysis'
    Set-Grid $a 1 1 @(, @('Arm', 'N', 'Mean', 'SD', 'SE', 'Lower 95%', 'Upper 95%'))
    $a.Range('A2').Formula2 = '=UNIQUE(Data!B2:B61)'
    $a.Range('B2:B5').Formula = '=COUNTIF(Data!$B$2:$B$61,A2)'; $a.Range('C2:C5').Formula = '=AVERAGEIF(Data!$B$2:$B$61,A2,Data!$D$2:$D$61)'
    $a.Range('D2').Formula2 = '=STDEV.S(FILTER(Data!$D$2:$D$61,Data!$B$2:$B$61=A2))'; [void]$a.Range('D2').Copy($a.Range('D3:D5'))
    $a.Range('E2:E5').Formula = '=D2/SQRT(B2)'; $a.Range('F2:F5').Formula = '=C2-T.INV.2T(0.05,B2-1)*E2'; $a.Range('G2:G5').Formula = '=C2+T.INV.2T(0.05,B2-1)*E2'
    $a.Range('A8').Value2 = 'Slope'; $a.Range('B8').Formula = '=SLOPE(Data!D2:D61,Data!C2:C61)'
    $a.Range('A9').Value2 = 'R squared'; $a.Range('B9').Formula = '=RSQ(Data!D2:D61,Data!C2:C61)'
    $a.Range('A10').Value2 = 't test p'; $a.Range('B10').Formula2 = '=T.TEST(FILTER(Data!D2:D61,Data!B2:B61="High"),FILTER(Data!D2:D61,Data!B2:B61="Placebo"),2,2)'
    $a.Range('A11').Value2 = 'LET'; $a.Range('B11').Formula2 = '=LET(m,AVERAGE(Data!D2:D61),s,STDEV.S(Data!D2:D61),SUM(--(ABS(Data!D2:D61-m)>2*s)))'
    $a.Range('A12').Value2 = 'XLOOKUP'; $a.Range('B12').Formula2 = '=XLOOKUP(17,Data!A2:A61,Data!D2:D61,"none")'
    $a.Range('A13').Value2 = 'TEXTJOIN'; $a.Range('B13').Formula2 = '=TEXTJOIN(", ",TRUE,SORT(UNIQUE(Data!B2:B61)))'
    $a.Range('A14').Value2 = 'Array formula'; $a.Range('B14').FormulaArray = '=MAX(IF(Data!B2:B61="Mid",Data!D2:D61))'
    $a.Range('I1').Value2 = 'Top five'; $a.Range('I2').Formula2 = '=TAKE(SORT(Data!A2:D61,4,-1),5)'
    $co = $a.ChartObjects().Add(20, 260, 460, 260); $co.Name = 'DoseChart'; $c = $co.Chart; $c.ChartType = -4169
    while ($c.SeriesCollection().Count -gt 0) { [void]$c.SeriesCollection(1).Delete() }
    $se = $c.SeriesCollection().NewSeries(); $se.Name = 'Response'; $se.XValues = $q.Range('C2:C61'); $se.Values = $q.Range('D2:D61'); [void]$se.Trendlines().Add(-4132)
    $co = $a.ChartObjects().Add(500, 260, 380, 260); $co.Name = 'MeanChart'; $c = $co.Chart; $c.ChartType = 51; $c.SetSourceData($a.Range('A1:A5,C1:C5'))
    [void]$c.SeriesCollection(1).ErrorBar(1, 1, -4114, '=Analysis!$E$2:$E$5', '=Analysis!$E$2:$E$5')
    Save-Book $wb '05-dose-statistics.xlsx'

    # ---------------------------------------------------------------- 06 larger file
    $wb = $x.Workbooks.Add(-4167); $l = $wb.Worksheets.Item(1); $l.Name = 'Log'
    $n = 20000; $arr = New-Object 'object[,]' $n, 4
    for ($i = 0; $i -lt $n; $i++) { $arr[$i, 0] = $i + 1; $arr[$i, 1] = $svc[$rng.Next(0, 4)]; $arr[$i, 2] = $regions[$rng.Next(0, 4)]; $arr[$i, 3] = $rng.Next(1, 5000) / 10 }
    Set-Grid $l 1 1 @(, @('Row', 'Service', 'Region', 'Hours', 'Fee')); $l.Range("A2:D$($n+1)").Value2 = $arr
    $l.Range("E2:E$($n+1)").Formula = '=ROUND(D2*1850,0)'
    $m = $wb.Worksheets.Add([Type]::Missing, $l); $m.Name = 'Totals'
    for ($i = 0; $i -lt 4; $i++) { $m.Cells.Item($i + 2, 1).Value2 = $svc[$i]; $m.Cells.Item(1, $i + 2).Value2 = $regions[$i] }
    $m.Range('B2:E5').Formula = '=SUMIFS(Log!$E:$E,Log!$B:$B,$A2,Log!$C:$C,B$1)'; $m.Range('F2:F5').Formula = '=SUM(B2:E2)'; $m.Range('F6').Formula = '=SUM(F2:F5)-SUM(Log!E:E)'
    Save-Book $wb '06-large-log.xlsx'
} catch { $_.InvocationInfo.PositionMessage; throw } finally { $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }

Get-ChildItem $Out -Filter *.xlsx | ForEach-Object { $_.IsReadOnly = $true }
Get-ChildItem $Out -Filter *.xlsx | Get-FileHash | ForEach-Object { "$($_.Hash.ToLower())  $(Split-Path $_.Path -Leaf)" } | ForEach-Object { $t = '' } { $t += "$_`n" } { [IO.File]::WriteAllText((Join-Path $Out 'SHA256SUMS.txt'), $t) }
Get-ChildItem $Out | Select-Object Name, Length
