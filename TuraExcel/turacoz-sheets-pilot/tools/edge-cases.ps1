param([string]$Root = (Split-Path $PSScriptRoot -Parent))
# Observer tool: builds a small workbook of edge cases and records what desktop Excel does with them.
$ErrorActionPreference = 'Stop'
$orig = Join-Path $Root 'workbooks\originals\13-edge-cases.xlsx'
$done = Join-Path $Root 'workbooks\expected-edge\13-edge-cases.xlsx'
$json = Join-Path $Root 'results\expected-edge.json'
New-Item -ItemType Directory -Force (Split-Path $done) | Out-Null
$xl = New-Object -ComObject Excel.Application
$out = [ordered]@{}
function Get-Cells($ws, $addr) {
    $r = [ordered]@{}
    foreach ($c in $ws.Range($addr).Cells) {
        if ($c.Formula -ne '') { $r[$c.Address($false, $false)] = @([string]$c.Formula, [string]$c.Text) }
    }
    $r
}
function Add-Rows($ws, $rows) {
    for ($i = 0; $i -lt $rows.Count; $i++) {
        for ($j = 0; $j -lt $rows[$i].Count; $j++) { $ws.Cells.Item($i + 1, $j + 1).Formula = [string]$rows[$i][$j] }
    }
}
try {
    $xl.DisplayAlerts = $false
    $xl.Visible = $false
    if (-not (Test-Path $orig)) {
        $wb = $xl.Workbooks.Add()
        while ($wb.Worksheets.Count -lt 5) { [void]$wb.Worksheets.Add([Type]::Missing, $wb.Worksheets.Item($wb.Worksheets.Count)) }
        $n = 'Dup', 'Insert', 'Sort', 'Resize', 'Rules'
        for ($i = 0; $i -lt 5; $i++) { $wb.Worksheets.Item($i + 1).Name = $n[$i] }

        $s = $wb.Worksheets.Item('Dup')
        Add-Rows $s @(@('Key', 'Amt', 'Twice'), @('a', 1, ''), @('b', 2, ''), @('a', 1, ''), @('c', 3, ''), @('b', 2, ''), @('d', 4, ''))
        $t = $s.ListObjects.Add(1, $s.Range('A1:C7'), $null, 1); $t.Name = 'DupT'
        $s.Range('C2').Formula = '=[@Amt]*2'
        $t.ShowTotals = $true
        $t.ListColumns.Item(2).TotalsCalculation = 1
        $s.Range('A11').Formula = [string]('below'); $s.Range('B11').Formula = [string](99)
        $s.Range('F1').Formula = '=A7'; $s.Range('F2').Formula = '=A5'; $s.Range('F3').Formula = '=A3'
        $s.Range('F4').Formula = '=SUM(DupT[Amt])'; $s.Range('F5').Formula = '=ROWS(DupT[Key])'
        $s.Range('F6').Formula = '=COUNTA(A2:A7)'; $s.Range('F7').Formula = '=B11'

        $s = $wb.Worksheets.Item('Insert')
        Add-Rows $s @(@('Item', 'Date', 'Cost'), @('x', 46000, 10), @('y', 46001, 20), @('z', 46002, 30))
        $t = $s.ListObjects.Add(1, $s.Range('A1:C4'), $null, 1); $t.Name = 'InsT'
        $s.Range('B2:B4').NumberFormat = 'dd-mmm-yyyy'; $s.Range('C2:C4').NumberFormat = '#,##0.00'
        Add-Rows $s @(@('Item', 'Date', 'Cost'))
        $s.Range('F1').Formula = [string]('Head'); $s.Range('F1').Font.Bold = $true; $s.Range('F1').Interior.Color = 65535
        $s.Range('F2').Formula = [string](5); $s.Range('F2').NumberFormat = '0.0%'

        $s = $wb.Worksheets.Item('Sort')
        $words = 'Zebra', ([string][char]0xC9 + 'mile'), 'Eric', 'emu', ([string][char]0xC5 + 'ngstr' + [char]0xF6 + 'm'), 'co-op', 'coop', 'Coat', 'cot', 'e-mail', 'email', 'Emil', 'emile', ([string][char]0xE9 + 'mile'), "it's", 'its', '(x)', '_a', '10', 'A 1', 'a1'
        $s.Range('A1').Formula = [string]('Word')
        for ($i = 0; $i -lt $words.Count; $i++) { $s.Cells.Item($i + 2, 1).NumberFormat = '@'; $s.Cells.Item($i + 2, 1).Formula = [string]($words[$i] )}

        $s = $wb.Worksheets.Item('Resize')
        Add-Rows $s @(@('Q', 'P', 'QP'), @(1, 10, ''), @(2, 20, ''), @(3, 30, ''))
        $t = $s.ListObjects.Add(1, $s.Range('A1:C4'), $null, 1); $t.Name = 'ResT'
        $s.Range('C2').Formula = '=[@Q]*[@P]'
        $c = $s.Range('C2:C4').FormatConditions.Add(1, 5, '=50'); $c.Interior.Color = 255
        $s.Range('A5').Formula = [string](4); $s.Range('B5').Formula = [string](40)

        $s = $wb.Worksheets.Item('Rules')
        for ($i = 1; $i -le 5; $i++) { $s.Cells.Item($i, 1).Formula = [string]($i * 10); $s.Cells.Item($i, 2).Formula = [string]($i); $s.Cells.Item($i, 5).Formula = [string]('opt' + $i )}
        [void]$s.Range('A1:A5').FormatConditions.AddColorScale(3)
        $c = $s.Range('B1:B5').FormatConditions.AddTop10(); $c.Rank = 1; $c.Interior.Color = 255
        [void]$s.Range('C1').Validation.Add(3, 1, 1, '=E1:E3')
        $wb.SaveAs($orig, 51); $wb.Close($false)
    }
    $wb = $xl.Workbooks.Open($orig, 0, $true)

    $s = $wb.Worksheets.Item('Dup'); $t = $s.ListObjects.Item('DupT')
    $s.Range('A1:C7').RemoveDuplicates([object[]](1, 2), 1)
    $out.dup = [ordered]@{ table = $t.Range.Address($false, $false); cells = Get-Cells $s 'A1:F12' }

    $s = $wb.Worksheets.Item('Insert')
    [void]$s.Rows.Item(2).Insert()
    $out.insert = [ordered]@{ table = $s.ListObjects.Item(1).Range.Address($false, $false); formats = @('B2', 'C2', 'F2' | ForEach-Object { '{0} {1} bold={2} fill={3}' -f $_, $s.Range($_).NumberFormat, $s.Range($_).Font.Bold, $s.Range($_).Interior.ColorIndex }) }

    $s = $wb.Worksheets.Item('Sort')
    [void]$s.Range('A1:A22').Sort($s.Range('A1'), 1, [Type]::Missing, [Type]::Missing, 1, [Type]::Missing, 1, 1)
    $out.sort = @(2..22 | ForEach-Object { [string]$s.Cells.Item($_, 1).Value2 })

    $s = $wb.Worksheets.Item('Resize'); $t = $s.ListObjects.Item(1)
    $t.Resize($s.Range('A1:C5'))
    $out.resize = [ordered]@{ cells = Get-Cells $s 'A1:C6'; rules = @($s.Cells.FormatConditions | ForEach-Object { $_.AppliesTo.Address($false, $false) }) }

    $s = $wb.Worksheets.Item('Rules')
    [void]$s.Range('A1:B5').Copy($s.Range('H1'))
    [void]$s.Range('C1').AutoFill($s.Range('C1:C3'))
    $out.rules = [ordered]@{
        rules = @($s.Cells.FormatConditions | ForEach-Object { '{0} {1}' -f $_.Type, $_.AppliesTo.Address($false, $false) })
        dropdowns = @('C1', 'C2', 'C3' | ForEach-Object { $c = $s.Range($_); [void]$c.Activate; try { $_ + ' ' + $c.Validation.Formula1 } catch { $_ + ' none' } })
    }
    $wb.SaveCopyAs($done); $wb.Close($false)
    $out | ConvertTo-Json -Depth 6 | Out-File $json -Encoding utf8
} finally {
    $xl.Quit()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($xl)
}
