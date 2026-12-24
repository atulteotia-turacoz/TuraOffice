# Second set of synthetic workbooks (08-12), modelled on everyday work in a medical communications agency.
# All names, titles, journals and amounts are invented. Built with desktop Excel (COM).
# Usage: powershell -File make-workbooks-2.ps1 -Out <folder>   (refuses to overwrite)
param([Parameter(Mandatory = $true)][string]$Out, [string]$Only = '')
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null; $Out = (Resolve-Path $Out).Path
$rng = New-Object System.Random 77
$x = New-Object -ComObject Excel.Application
$x.Visible = $false; $x.DisplayAlerts = $false; $x.ScreenUpdating = $false
$made = @()

function Set-Grid($ws, [int]$row, [int]$col, $rows) {
    $h = $rows.Count; $w = $rows[0].Count
    $a = New-Object 'object[,]' $h, $w
    for ($i = 0; $i -lt $h; $i++) { for ($j = 0; $j -lt $w; $j++) { $a[$i, $j] = $rows[$i][$j] } }
    $ws.Range($ws.Cells.Item($row, $col), $ws.Cells.Item($row + $h - 1, $col + $w - 1)).Value2 = $a
}
function New-Book([string[]]$names) {
    $wb = $x.Workbooks.Add(-4167); $wb.Worksheets.Item(1).Name = $names[0]
    for ($i = 1; $i -lt $names.Count; $i++) { $s = $wb.Worksheets.Add([Type]::Missing, $wb.Worksheets.Item($i)); $s.Name = $names[$i] }
    $wb
}
function Save-Book($wb, [string]$name) {
    $wb.Author = 'Pilot'; $wb.RemovePersonalInformation = $true; $wb.Worksheets.Item(1).Activate()
    $p = Join-Path $Out $name; if (Test-Path $p) { throw "$name already exists" }
    $wb.SaveAs($p, 51); $wb.Close($false); $script:made += $name; "saved $name"
}
function Set-Header($r) { $r.Font.Bold = $true; $r.Interior.Color = 0x5A6B0F; $r.Font.Color = 0xFFFFFF; $r.WrapText = $true; $r.VerticalAlignment = -4108 }
function D([string]$s) { ([datetime]$s).ToOADate() }
$inr = '[$₹-4009] #,##0.00'

try {
    # ---------------------------------------------------------------- 08 publication plan
    if (-not $Only -or $Only -eq '08') {
    $wb = New-Book 'Plan', 'Dashboard', 'Lists'
    $p = $wb.Worksheets.Item('Plan'); $d = $wb.Worksheets.Item('Dashboard'); $l = $wb.Worksheets.Item('Lists')
    Set-Grid $l 1 1 @(@('Types', 'Manuscript', 'Congress', 'Owners', 'Statuses', 'Holidays'), @('Manuscript', 'Primary paper', 'Poster', 'Writer A', 'Planned', (D '2026-10-02')), @('Congress', 'Secondary paper', 'Oral', 'Writer B', 'Drafting', (D '2026-10-20')), @($null, 'Review', 'Abstract', 'Writer C', 'In review', (D '2026-11-09')), @($null, $null, $null, 'Writer D', 'Submitted', (D '2026-12-25')))
    $l.Range('F2:F5').NumberFormat = 'dd-mmm-yyyy'; $l.Range('H1').Value2 = 'As of'; $l.Range('I1').Value2 = (D '2026-12-18'); $l.Range('I1').NumberFormat = 'dd-mmm-yyyy'
    [void]$wb.Names.Add('Manuscript', '=Lists!$B$2:$B$4'); [void]$wb.Names.Add('Congress', '=Lists!$C$2:$C$4'); [void]$wb.Names.Add('Holidays', '=Lists!$F$2:$F$5'); [void]$wb.Names.Add('AsOf', '=Lists!$I$1')
    Set-Grid $p 1 1 @(, @('ID', 'Working title', 'Client', 'Type', 'Format', 'Owner', 'Kick-off', 'Draft due', 'Submission due', 'Submitted', 'Status', 'Days late', 'Priority'))
    $topics = 'β-blocker use in adults ≥65 years', 'HbA1c change at week 24', 'Quality of life in früher Phase', 'Dose 50 µg versus 100 µg', 'Long-term safety follow-up', 'Real-world adherence', 'Subgroup analysis by age', 'Health economics model'
    $rows = @()
    for ($i = 1; $i -le 40; $i++) {
        $t = @('Manuscript', 'Congress')[$rng.Next(0, 2)]; $fm = if ($t -eq 'Manuscript') { @('Primary paper', 'Secondary paper', 'Review')[$rng.Next(0, 3)] } else { @('Poster', 'Oral', 'Abstract')[$rng.Next(0, 3)] }
        $st = @('Planned', 'Drafting', 'In review', 'Submitted')[$rng.Next(0, 4)]; $ko = (D '2026-08-03') + 7 * $rng.Next(0, 18)
        $sub = if ($st -eq 'Submitted') { $ko + $rng.Next(45, 75) } else { $null }
        $rows += , @(('PUB-{0:000}' -f $i), "$($topics[$rng.Next(0, 8)]) ($i)", "Client $([char](65 + $rng.Next(0, 5)))", $t, $fm, "Writer $([char](65 + $rng.Next(0, 4)))", $ko, $null, $null, $sub, $st, $null, $rng.Next(1, 4))
    }
    Set-Grid $p 2 1 $rows
    $p.Range('H2:H41').Formula = '=WORKDAY(G2,20,Holidays)'; $p.Range('I2:I41').Formula = '=WORKDAY(H2,15,Holidays)'
    $p.Range('L2:L41').Formula = '=IF(J2="",MAX(0,AsOf-I2),MAX(0,J2-I2))'
    $p.Range('G2:J41').NumberFormat = 'dd-mmm-yy'; Set-Header $p.Range('A1:M1')
    $p.Range('O1').Value2 = (D '2026-08-03'); $p.Range('P1:AI1').Formula = '=O1+7'; $p.Range('O1:AI1').NumberFormat = 'd mmm'; $p.Range('O1:AI1').Orientation = 90; $p.Range('O:AI').ColumnWidth = 3
    $fc = $p.Range('O2:AI41').FormatConditions.Add(2, 0, '=AND(O$1+6>=$G2,O$1<=$I2)'); $fc.Interior.Color = 0xB4C86E
    $fc = $p.Range('A2:M41').FormatConditions.Add(2, 0, '=AND($K2<>"Submitted",$I2<AsOf)'); $fc.Interior.Color = 0xCEC7FF
    $ic = $p.Range('M2:M41').FormatConditions.AddIconSetCondition(); $ic.IconSet = $wb.IconSets.Item(4); $ic.ReverseOrder = $true
    [void]$p.Range('D2:D41').Validation.Add(3, 1, 1, '=Lists!$A$2:$A$3'); [void]$p.Range('E2:E41').Validation.Add(3, 1, 1, '=INDIRECT($D2)')
    [void]$p.Range('F2:F41').Validation.Add(3, 1, 1, '=Lists!$D$2:$D$5'); [void]$p.Range('K2:K41').Validation.Add(3, 1, 1, '=Lists!$E$2:$E$5')
    [void]$p.Range('A:M').Columns.AutoFit(); $p.Columns.Item(2).ColumnWidth = 30; $p.Range('B2:B41').WrapText = $true; [void]$p.Range('2:41').Rows.AutoFit()
    [void]$p.Range('A1:M41').AutoFilter()
    $p.Activate(); $x.ActiveWindow.SplitColumn = 2; $x.ActiveWindow.SplitRow = 1; $x.ActiveWindow.FreezePanes = $true
    $ps = $p.PageSetup; $ps.Orientation = 2; $ps.PaperSize = 9; $ps.PrintTitleRows = '$1:$1'; $ps.Zoom = $false; $ps.FitToPagesWide = 1; $ps.FitToPagesTall = $false
    Set-Grid $d 1 1 @(, @('Owner', 'Planned', 'Drafting', 'In review', 'Submitted', 'Total', 'Average days late', 'Next due'))
    for ($i = 0; $i -lt 4; $i++) { $d.Cells.Item($i + 2, 1).Value2 = "Writer $([char](65 + $i))" }
    $d.Range('B2:E5').Formula = '=COUNTIFS(Plan!$F$2:$F$41,$A2,Plan!$K$2:$K$41,B$1)'; $d.Range('F2:F5').Formula = '=SUM(B2:E2)'
    $d.Range('G2:G5').Formula = '=IFERROR(AVERAGEIFS(Plan!$L$2:$L$41,Plan!$F$2:$F$41,$A2,Plan!$L$2:$L$41,">0"),0)'
    $d.Range('H2:H5').Formula = '=MINIFS(Plan!$I$2:$I$41,Plan!$F$2:$F$41,$A2,Plan!$K$2:$K$41,"<>Submitted",Plan!$I$2:$I$41,">="&AsOf)'
    $d.Range('A6').Value2 = 'Total'; $d.Range('B6:F6').Formula = '=SUM(B2:B5)'; $d.Range('G2:G5').NumberFormat = '0.0'; $d.Range('H2:H5').NumberFormat = 'dd-mmm-yyyy;;"none"'
    $d.Range('A8').Value2 = 'Most overdue'; $d.Range('B8').Formula = '=INDEX(Plan!$A$2:$A$41,MATCH(MAX(Plan!$L$2:$L$41),Plan!$L$2:$L$41,0))'
    $d.Range('A9').Value2 = 'On time'; $d.Range('B9').Formula = '=SUMPRODUCT((Plan!$K$2:$K$41="Submitted")*(Plan!$L$2:$L$41=0))/COUNTIF(Plan!$K$2:$K$41,"Submitted")'; $d.Range('B9').NumberFormat = '0%'
    Set-Header $d.Range('A1:H1'); [void]$d.Columns.AutoFit()
    $co = $d.ChartObjects().Add(20, 190, 460, 240); $co.Name = 'StatusByOwner'; $c = $co.Chart; $c.ChartType = 58; $c.SetSourceData($d.Range('A1:E5'), 2); $c.HasTitle = $true; $c.ChartTitle.Text = 'Publications by owner and status'; $c.HasLegend = $true; $c.Legend.Position = -4107
    Save-Book $wb '08-publication-plan.xlsx'
    }

    # ---------------------------------------------------------------- 09 invoice
    if (-not $Only -or $Only -eq '09') {
    $wb = New-Book 'Invoice', 'Register', 'Items'
    $v = $wb.Worksheets.Item('Invoice'); $r = $wb.Worksheets.Item('Register'); $it = $wb.Worksheets.Item('Items')
    Set-Grid $it 1 1 @(@('Code', 'Service', 'Unit price', 'HSN/SAC'), @('MW-01', 'Manuscript, first draft', 185000, '998399'), @('MW-02', 'Manuscript, revision round', 42000, '998399'), @('RW-01', 'Clinical study report', 520000, '998399'), @('DS-01', 'Slide deck, per slide', 1850, '998391'), @('PO-01', 'Poster design', 38500, '998391'))
    $it.Range('C2:C6').NumberFormat = $inr; $it.Range('F1').Value2 = 'Client'; $it.Range('G1').Value2 = 'State'
    Set-Grid $it 2 6 @(@('Client A', 'Haryana'), @('Client B', 'Maharashtra'), @('Client C', 'Karnataka')); [void]$it.Columns.AutoFit()
    $v.Range('A:A').ColumnWidth = 9; $v.Range('B:B').ColumnWidth = 34; $v.Range('C:C').ColumnWidth = 10; $v.Range('D:D').ColumnWidth = 8; $v.Range('E:F').ColumnWidth = 17
    $v.Range('C1:F1').Merge(); $v.Range('C1').Value2 = 'TAX INVOICE'; $v.Range('C1').Font.Size = 22; $v.Range('C1').Font.Bold = $true; $v.Range('C1').HorizontalAlignment = -4152; $v.Rows.Item(1).RowHeight = 48
    Set-Grid $v 3 1 @(@('Bill to', 'Client A'), @('State', $null), @('Project', 'Alpha publication support'))
    $v.Range('B4').Formula = '=VLOOKUP(B3,Items!$F$2:$G$4,2,FALSE)'; [void]$v.Range('B3').Validation.Add(3, 1, 1, '=Items!$F$2:$F$4')
    Set-Grid $v 3 5 @(@('Invoice no.', 'INV-2026-0148'), @('Date', (D '2026-12-18')), @('Due', $null)); $v.Range('F5').Formula = '=EDATE(F4,1)'; $v.Range('F4:F5').NumberFormat = 'd mmmm yyyy'; $v.Range('F3:F5').HorizontalAlignment = -4152
    Set-Grid $v 8 1 @(, @('Code', 'Description', 'HSN/SAC', 'Qty', 'Rate', 'Amount'))
    Set-Grid $v 9 1 @(@('MW-01', $null, $null, 1), @('MW-02', $null, $null, 2), @('DS-01', $null, $null, 45), @('PO-01', $null, $null, 1), @($null, $null, $null, $null), @($null, $null, $null, $null))
    $v.Range('B9:B14').Formula = '=IF($A9="","",INDEX(Items!$B$2:$B$6,MATCH($A9,Items!$A$2:$A$6,0)))'; $v.Range('C9:C14').Formula = '=IF($A9="","",INDEX(Items!$D$2:$D$6,MATCH($A9,Items!$A$2:$A$6,0)))'
    $v.Range('E9:E14').Formula = '=IF($A9="","",INDEX(Items!$C$2:$C$6,MATCH($A9,Items!$A$2:$A$6,0)))'; $v.Range('F9:F14').Formula = '=IF($A9="","",ROUND(D9*E9,2))'
    [void]$v.Range('A9:A14').Validation.Add(3, 1, 1, '=Items!$A$2:$A$6')
    $lab = 'Subtotal', 'CGST 9%', 'SGST 9%', 'IGST 18%', 'Round off', 'Total due'; for ($i = 0; $i -lt 6; $i++) { $v.Cells.Item(16 + $i, 5).Value2 = $lab[$i] }
    $v.Range('F16').Formula = '=SUM(F9:F14)'; $v.Range('F17:F18').Formula = '=IF($B$4="Haryana",ROUND($F$16*9%,2),0)'; $v.Range('F19').Formula = '=IF($B$4="Haryana",0,ROUND($F$16*18%,2))'
    $v.Range('F20').Formula = '=ROUND(SUM(F16:F19),0)-SUM(F16:F19)'; $v.Range('F21').Formula = '=SUM(F16:F20)'
    $v.Range('E9:F14,F16:F21').NumberFormat = $inr; $v.Range('F20').NumberFormat = '0.00;-0.00;"-"'
    $v.Range('A23').Formula = '="Please pay "&TEXT(F21,"#,##0.00")&" by "&TEXT(F5,"d mmmm yyyy")&"."'; $v.Range('A23').Font.Italic = $true
    Set-Header $v.Range('A8:F8'); $v.Range('A8:F14').Borders.LineStyle = 1; $v.Range('A8:F14').Borders.Weight = 1; $v.Range('E21:F21').Font.Bold = $true; $v.Range('E21:F21').Borders.Item(8).LineStyle = 1; $v.Range('E21:F21').Borders.Item(9).LineStyle = -4119
    Add-Type -AssemblyName System.Drawing
    $png = Join-Path $env:TEMP 'pilot-logo.png'; $bm = New-Object Drawing.Bitmap 360, 120; $g = [Drawing.Graphics]::FromImage($bm); $g.Clear([Drawing.Color]::FromArgb(15, 107, 90)); $g.FillEllipse([Drawing.Brushes]::White, 15, 15, 90, 90); $g.FillRectangle([Drawing.Brushes]::White, 130, 45, 200, 30); $g.Dispose(); $bm.Save($png, [Drawing.Imaging.ImageFormat]::Png); $bm.Dispose()
    $pic = $v.Shapes.AddPicture($png, $false, $true, 4, 4, 126, 42); $pic.Name = 'Logo'; $pic.AlternativeText = 'Logo placeholder'; Remove-Item $png
    $tb = $v.Shapes.AddTextbox(1, 4, 440, 300, 62); $tb.Name = 'BankDetails'; $tb.TextFrame2.TextRange.Text = "Bank details`rAccount name: Example only`rReference: INV-2026-0148"; $tb.Line.ForeColor.RGB = 0x5A6B0F
    $ps = $v.PageSetup; $ps.PrintArea = '$A$1:$F$32'; $ps.PaperSize = 9; $ps.Orientation = 1; $ps.Zoom = $false; $ps.FitToPagesWide = 1; $ps.FitToPagesTall = 1; $ps.CenterHorizontally = $true; $ps.CenterFooter = 'This is a computer-generated invoice'
    Set-Grid $r 1 1 @(, @('Invoice', 'Client', 'Date', 'Amount', 'Paid', 'Balance', 'Age (days)', 'Bucket'))
    $rows = @(); for ($i = 0; $i -lt 30; $i++) { $am = $rng.Next(40, 900) * 1000 + $rng.Next(0, 100) / 100; $rows += , @(('INV-2026-{0:0000}' -f (118 + $i)), "Client $([char](65 + $rng.Next(0, 3)))", ((D '2026-08-20') + 4 * $i), $am, @(0, $am, [math]::Round($am / 2, 2))[$rng.Next(0, 3)]) }
    Set-Grid $r 2 1 $rows
    $r.Range('F2:F31').Formula = '=D2-E2'; $r.Range('G2:G31').Formula = '=IF(F2=0,0,Invoice!$F$4-C2)'; $r.Range('H2:H31').Formula = '=IF(F2=0,"Paid",IF(G2<=30,"0-30",IF(G2<=60,"31-60",IF(G2<=90,"61-90","Over 90"))))'
    $r.Range('C2:C31').NumberFormat = 'dd/mm/yyyy'; $r.Range('D2:F31').NumberFormat = '#,##0.00_);(#,##0.00);"-"??_)'; Set-Header $r.Range('A1:H1')
    Set-Grid $r 1 10 @(@('Bucket', 'Balance'), @('0-30', $null), @('31-60', $null), @('61-90', $null), @('Over 90', $null)); $r.Range('J2:J5').NumberFormat = '@'; $r.Range('J2').Value2 = '0-30'
    $r.Range('K2:K5').Formula = '=SUMIFS($F$2:$F$31,$H$2:$H$31,J2)'; $r.Range('K6').Formula = '=SUM(K2:K5)-SUM(F2:F31)'; $r.Range('K2:K6').NumberFormat = '#,##0.00'; [void]$r.Columns.AutoFit()
    Save-Book $wb '09-invoice.xlsx'
    }

    # ---------------------------------------------------------------- 10 resource plan
    if (-not $Only -or $Only -eq '10') {
    $wb = New-Book 'Summary', 'Jan', 'Feb', 'Mar'
    $s = $wb.Worksheets.Item('Summary'); $start = @{ Jan = '2027-01-04'; Feb = '2027-02-01'; Mar = '2027-03-01' }
    foreach ($m in 'Jan', 'Feb', 'Mar') { $w = $wb.Worksheets.Item($m)
        $w.Range('A1').Value2 = "$m 2027, planned hours"; $w.Range('A1').Font.Size = 14; $w.Range('A1').Font.Bold = $true
        Set-Grid $w 3 1 @(, @('Person', 'Team', 'Week 1', 'Week 2', 'Week 3', 'Week 4', 'Total', 'Load')); $w.Range('C2').Value2 = (D $start[$m]); $w.Range('D2:F2').Formula = '=C2+7'; $w.Range('C2:F2').NumberFormat = 'dd mmm'
        $rows = @(); for ($i = 1; $i -le 16; $i++) { $rows += , @("Person $i", @('Writing', 'Design', 'Statistics', 'Project')[($i - 1) % 4], (4 * $rng.Next(5, 13)), (4 * $rng.Next(5, 13)), (4 * $rng.Next(5, 13)), (4 * $rng.Next(5, 13))) }
        Set-Grid $w 4 1 $rows; $w.Range('G4:G19').Formula = '=SUM(C4:F4)'; $w.Range('H4:H19').Formula = '=G4/(4*Summary!$B$1)'; $w.Range('H4:H20').NumberFormat = '0%'
        $w.Range('A20').Value2 = 'Total'; $w.Range('C20:G20').Formula = '=SUM(C4:C19)'; $w.Range('H20').Formula = '=G20/(COUNTA(A4:A19)*4*Summary!$B$1)'; Set-Header $w.Range('A3:H3'); $w.Range('A20:H20').Font.Bold = $true
        $fc = $w.Range('C4:F19').FormatConditions.Add(1, 5, '=Summary!$B$1'); $fc.Interior.Color = 0xCEC7FF; $fc.Font.Color = 0x06009C
        $w.Columns.Item(1).ColumnWidth = 14; $w.Columns.Item(2).ColumnWidth = 11; [void]$w.Range('C:F').Columns.Group(); $w.Tab.Color = 0x5A6B0F
        $w.Activate(); $x.ActiveWindow.SplitColumn = 1; $x.ActiveWindow.SplitRow = 3; $x.ActiveWindow.FreezePanes = $true }
    Set-Grid $s 1 1 @(, @('Hours per week', 40)); Set-Grid $s 3 1 @(, @('Person', 'Quarter hours', 'Load', 'Peak month', 'Free hours'))
    for ($i = 1; $i -le 16; $i++) { $s.Cells.Item($i + 3, 1).Value2 = "Person $i" }
    $s.Range('B4:B19').Formula = '=SUM(Jan:Mar!G4)'; $s.Range('C4:C19').Formula = '=B4/(12*$B$1)'; $s.Range('C4:C19').NumberFormat = '0%'
    $s.Range('D4:D19').Formula = '=INDEX({"Jan","Feb","Mar"},MATCH(MAX(Jan!G4,Feb!G4,Mar!G4),CHOOSE({1,2,3},Jan!G4,Feb!G4,Mar!G4),0))'; $s.Range('E4:E19').Formula = '=MAX(0,12*$B$1-B4)'
    Set-Grid $s 3 7 @(@('Month', 'Hours', 'Load'), @('Jan', $null, $null), @('Feb', $null, $null), @('Mar', $null, $null)); $s.Range('H4:H6').Formula = '=INDIRECT(G4&"!G20")'; $s.Range('I4:I6').Formula = '=INDIRECT(G4&"!H20")'; $s.Range('I4:I6').NumberFormat = '0.0%'
    Set-Header $s.Range('A3:E3'); Set-Header $s.Range('G3:I3'); [void]$s.Columns.AutoFit()
    $co = $s.ChartObjects().Add(430, 130, 420, 240); $co.Name = 'HoursAndLoad'; $c = $co.Chart; $c.ChartType = 51; $c.SetSourceData($s.Range('G3:I6'), 2)
    $q = $c.SeriesCollection(2); $q.ChartType = 65; $q.AxisGroup = 2; $c.HasTitle = $true; $c.ChartTitle.Text = 'Hours and load by month'
    Save-Book $wb '10-resource-plan.xlsx'
    }

    # ---------------------------------------------------------------- 11 literature list
    if (-not $Only -or $Only -eq '11') {
    $wb = New-Book 'References', 'Counts'
    $f = $wb.Worksheets.Item('References'); $k = $wb.Worksheets.Item('Counts')
    $journals = 'Journal of Example Medicine', 'Example Cardiology', 'Annals of Samples', 'Sample Oncology Reports', 'Example Methods'
    $ti = 'Efficacy of compound X in adults ≥65 years', 'β-cell function after 24 weeks', 'Étude randomisée en médecine générale', 'Überleben nach Therapie', '高齢者における安全性', 'मधुमेह रोगियों में परिणाम', 'Dose–response at 5 µg/mL', 'Safety: "open-label" extension, part 2', 'p < 0.05 & beyond', 'Outcomes at 12 months'
    Set-Grid $f 1 1 @(, @('Ref', 'PMID', 'First author', 'Title', 'Journal', 'Year', 'DOI', 'Decision', 'Reviewer note', 'Citation', 'Times listed', 'Title length'))
    $rows = @(); for ($i = 1; $i -le 120; $i++) { $n = if ($i % 12 -eq 0) { $i - 7 } else { $i }; $yr = 2005 + (($n * 5) % 22)
        $rows += , @($i, ('{0:00000000}' -f (123457 * $n)), "  author$n  x ", "$($ti[$n % 10]) [$n]", $journals[$n % 5], $yr, "10.0000/example.$('{0:0000}' -f $n)", @('Include', 'Exclude', 'Unclear')[$n % 3], $(if ($n % 5 -eq 0) { "Check dose`nAsk reviewer 2" } else { $null })) }
    $f.Range('B2:B121').NumberFormat = '@'; $f.Range('G2:G121').NumberFormat = '@'; Set-Grid $f 2 1 $rows
    $lo = $f.ListObjects.Add(1, $f.Range('A1:L121'), $null, 1); $lo.Name = 'Refs'; $lo.TableStyle = 'TableStyleLight9'
    $f.Range('J2:J121').Formula = '=PROPER(TRIM([@[First author]]))&". "&[@Title]&". "&[@Journal]&". "&[@Year]&"."'; $f.Range('K2:K121').Formula = '=COUNTIF([DOI],[@DOI])'; $f.Range('L2:L121').Formula = '=LEN([@Title])'
    [void]$f.Range('H2:H121').Validation.Add(3, 1, 1, 'Include,Exclude,Unclear')
    $fc = $f.Range('G2:G121').FormatConditions.AddUniqueValues(); $fc.DupeUnique = 1; $fc.Font.Color = 0x06009C; $fc.Interior.Color = 0xCEC7FF
    $fc = $f.Range('H2:H121').FormatConditions.Add(9, 0, [Type]::Missing, [Type]::Missing, 'Exclude', 0); $fc.Font.Color = 0x808080
    foreach ($cw in @(@(1, 6), @(2, 11), @(3, 16), @(4, 40), @(5, 28), @(6, 7), @(7, 22), @(8, 11), @(9, 22), @(10, 60), @(11, 9), @(12, 9))) { $f.Columns.Item($cw[0]).ColumnWidth = $cw[1] }
    $f.Range('D2:D121,I2:J121').WrapText = $true; $f.Range('A2:L121').VerticalAlignment = -4160; [void]$f.Range('2:121').Rows.AutoFit()
    $f.Activate(); $x.ActiveWindow.SplitRow = 1; $x.ActiveWindow.FreezePanes = $true; $ps = $f.PageSetup; $ps.Orientation = 2; $ps.PaperSize = 9; $ps.PrintTitleRows = '$1:$1'; $ps.Zoom = $false; $ps.FitToPagesWide = 1; $ps.FitToPagesTall = $false; $ps.RightFooter = 'Page &P of &N'
    Set-Grid $k 1 1 @(@('Decision', 'References', 'Earliest', 'Latest'), @('Include', $null, $null, $null), @('Exclude', $null, $null, $null), @('Unclear', $null, $null, $null))
    $k.Range('B2:B4').Formula = '=COUNTIFS(Refs[Decision],A2)'; $k.Range('C2:C4').Formula = '=MINIFS(Refs[Year],Refs[Decision],A2)'; $k.Range('D2:D4').Formula = '=MAXIFS(Refs[Year],Refs[Decision],A2)'
    $k.Range('A6').Value2 = 'Unique DOIs'; $k.Range('B6').Formula2 = '=ROWS(UNIQUE(Refs[DOI]))'; $k.Range('A7').Value2 = 'Journals'; $k.Range('B7').Formula2 = '=TEXTJOIN("; ",TRUE,SORT(UNIQUE(Refs[Journal])))'
    $k.Range('A8').Value2 = 'Dose papers'; $k.Range('B8').Formula = '=COUNTIF(Refs[Title],"*µg*")'; [void]$k.Columns.Item(1).AutoFit()
    Save-Book $wb '11-literature-list.xlsx'
    }

    # ---------------------------------------------------------------- 12 annual forecast
    if (-not $Only -or $Only -eq '12') {
    $wb = New-Book 'Forecast', 'Assumptions', 'Workings'
    $f = $wb.Worksheets.Item('Forecast'); $a = $wb.Worksheets.Item('Assumptions'); $h = $wb.Worksheets.Item('Workings')
    Set-Grid $a 1 1 @(@('Scenario (1 base, 2 high, 3 low)', 1, $null, $null), @('Driver', 'Base', 'High', 'Low'), @('Monthly growth', 0.015, 0.03, -0.01), @('Staff cost, share of revenue', 0.46, 0.44, 0.5), @('Freelancers, share of revenue', 0.12, 0.14, 0.08), @('Overheads per month', 850000, 900000, 820000), @('Opening revenue per month', 4200000, 4200000, 4200000), @('Loan', 6000000, 6000000, 6000000), @('Loan rate per year', 0.105, 0.105, 0.105), @('Investment', 9000000, 9000000, 9000000), @('Discount rate per year', 0.12, 0.12, 0.12))
    $a.Range('F2').Value2 = 'In use'; $a.Range('F3:F11').Formula = '=CHOOSE($B$1,B3,C3,D3)'; $a.Range('B3:F5,B9:F9,B11:F11').NumberFormat = '0.0%'; $a.Range('B6:F8,B10:F10').NumberFormat = '#,##0'
    [void]$a.Range('B1').Validation.Add(1, 1, 1, '1', '3'); $a.Range('B1').Interior.Color = 0x99FFFF; Set-Header $a.Range('A2:F2')
    $names = 'Growth', 'StaffShare', 'FreelanceShare', 'Overheads', 'OpeningRevenue', 'Loan', 'LoanRate', 'Investment', 'DiscountRate'; for ($i = 0; $i -lt 9; $i++) { [void]$wb.Names.Add($names[$i], "=Assumptions!`$F`$$($i + 3)") }
    $labels = 'Month', 'Revenue', 'Staff', 'Freelancers', 'Overheads', 'Operating profit', 'Margin', 'Loan interest', 'Profit before tax', 'Rolling 3-month revenue'
    for ($i = 0; $i -lt 10; $i++) { $f.Cells.Item($i + 1, 1).Value2 = $labels[$i] }
    $f.Range('B1').Value2 = (D '2027-04-30'); $f.Range('C1:M1').Formula = '=EOMONTH(B1,1)'; $f.Range('B1:M1').NumberFormat = 'mmm yy'; $f.Range('N1').Value2 = 'Year'; $f.Range('O1').Value2 = 'Trend'
    $f.Range('B2').Formula = '=OpeningRevenue'; $f.Range('C2:M2').Formula = '=B2*(1+Growth)'; $f.Range('B3:M3').Formula = '=-B2*StaffShare'; $f.Range('B4:M4').Formula = '=-B2*FreelanceShare'; $f.Range('B5:M5').Formula = '=-Overheads'
    $f.Range('B6:M6').Formula = '=SUM(B2:B5)'; $f.Range('B7:N7').Formula = '=B6/B2'; $f.Range('B8:M8').Formula = '=IPMT(LoanRate/12,COLUMNS($B8:B8),36,Loan)'; $f.Range('B9:M9').Formula = '=B6+B8'
    $f.Range('N2:N6').Formula = '=SUM(B2:M2)'; $f.Range('N8:N9').Formula = '=SUM(B8:M8)'; $f.Range('D10:M10').Formula = '=SUM(OFFSET(D2,0,-2,1,3))'
    $lakh = '[>=10000000]##\,##\,##\,##0;[>=100000]##\,##\,##0;#,##0'
    $f.Range('B2:N2,B10:N10').NumberFormat = $lakh; $f.Range('B3:N6,B8:N9').NumberFormat = '#,##0_);[Red](#,##0)'; $f.Range('B7:N7').NumberFormat = '0.0%'
    Set-Header $f.Range('A1:O1'); $f.Range('A6:N6,A9:N9').Font.Bold = $true; $f.Range('A6:N6,A9:N9').Borders.Item(8).LineStyle = 1
    $f.Range('A12').Value2 = 'Yearly cash flow'; $f.Range('B12').Formula = '=-Investment'; $f.Range('C12:F12').Formula = '=$N$9*(1+Growth*12)^(COLUMNS($C12:C12)-1)'; $f.Range('B12:F12').NumberFormat = '#,##0_);[Red](#,##0)'
    $f.Range('A13').Value2 = 'Net present value'; $f.Range('B13').Formula = '=NPV(DiscountRate,C12:F12)+B12'; $f.Range('A14').Value2 = 'Internal rate of return'; $f.Range('B14').Formula = '=IRR(B12:F12)'; $f.Range('A15').Value2 = 'Loan payment per month'; $f.Range('B15').Formula = '=PMT(LoanRate/12,36,Loan)'
    $f.Range('B13,B15').NumberFormat = '#,##0_);[Red](#,##0)'; $f.Range('B14').NumberFormat = '0.0%'
    [void]$f.Range('A:A').Columns.AutoFit(); $f.Range('B:N').ColumnWidth = 12.5; $f.Range('O:O').ColumnWidth = 16
    foreach ($ro in 2, 6, 9) { $sg = $f.Range("O$ro").SparklineGroups.Add(1, "Forecast!B${ro}:M$ro"); $sg.SeriesColor.Color = 0x5A6B0F }
    $h.Range('A1').Formula = '=Forecast!N9'; Set-Grid $h 1 2 @(, @(0.4, 0.44, 0.46, 0.5)); for ($i = 0; $i -lt 4; $i++) { $h.Cells.Item($i + 2, 1).Value2 = -0.01 + 0.01 * $i }
    $h.Range('H1').Value2 = 'Profit for each growth rate (down) and staff share (across)'
    $h.Visible = 0
    # live what-if table on the Assumptions sheet: base-case opening revenue against base-case overheads
    $a.Range('A14').Formula = '=Forecast!N9'; Set-Grid $a 14 2 @(, @(700000, 850000, 1000000)); $a.Range('A15').Value2 = 3600000; $a.Range('A16').Value2 = 4200000; $a.Range('A17').Value2 = 4800000
    [void]$a.Range('A14:D17').Table($a.Range('B6'), $a.Range('B7')); $a.Range('A14:D17').NumberFormat = '#,##0'; $a.Range('A13').Value2 = 'Profit before tax by opening revenue (down) and overheads (across)'; [void]$a.Range('A:A').Columns.AutoFit(); $a.Range('B:F').ColumnWidth = 13
    $co = $f.ChartObjects().Add(20, 260, 640, 250); $co.Name = 'RevenueProfit'; $c = $co.Chart; $c.ChartType = 65; $c.SetSourceData($f.Range('A1:M2,A6:M6'), 1); $c.HasTitle = $true; $c.ChartTitle.Text = 'Revenue and operating profit'
    $c.SeriesCollection(2).Format.Line.DashStyle = 4; $c.Axes(1).TickLabels.NumberFormat = 'mmm'; $c.Axes(2).TickLabels.NumberFormat = '#,##0,"k"'
    $f.Activate(); $x.ActiveWindow.SplitColumn = 1; $x.ActiveWindow.SplitRow = 1; $x.ActiveWindow.FreezePanes = $true; $ps = $f.PageSetup; $ps.Orientation = 2; $ps.PaperSize = 9; $ps.Zoom = $false; $ps.FitToPagesWide = 1; $ps.FitToPagesTall = 1
    Save-Book $wb '12-annual-forecast.xlsx'
    }
} catch { $_.InvocationInfo.PositionMessage; throw } finally { $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }

foreach ($n in $made) { $f = Get-Item (Join-Path $Out $n); $f.IsReadOnly = $true; [IO.File]::AppendAllText((Join-Path $Out 'SHA256SUMS.txt'), "$((Get-FileHash $f).Hash.ToLower())  $n`n") }
$made
