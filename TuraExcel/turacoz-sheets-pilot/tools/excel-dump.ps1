# Opens each workbook in its own desktop Excel, optionally applies edits.json first, and writes what Excel reports as JSON.
# CorruptLoad = normal load, so a file Excel would have to repair fails instead of being silently fixed.
param([Parameter(Mandatory=$true)][string]$In, [Parameter(Mandatory=$true)][string]$Out, [string]$Edits, [string]$SaveTo, [switch]$Refresh, [switch]$Pdf, [switch]$Trim, [switch]$NoFormat, [string]$Only = '*.xlsx')
$ErrorActionPreference = 'Stop'
# Excel rejects COM calls while it is busy; without this filter such a call fails or reads as blank. Retry for up to 60 s.
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
[ComImport, Guid("00000016-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IOleMessageFilter { [PreserveSig] int HandleInComingCall(int t, IntPtr h, int c, IntPtr i); [PreserveSig] int RetryRejectedCall(IntPtr h, int elapsed, int type); [PreserveSig] int MessagePending(IntPtr h, int c, int t); }
public class RetryFilter : IOleMessageFilter {
  [DllImport("ole32.dll")] static extern int CoRegisterMessageFilter(IOleMessageFilter n, out IOleMessageFilter o);
  public static int Register() { IOleMessageFilter o; return CoRegisterMessageFilter(new RetryFilter(), out o); }
  public int HandleInComingCall(int t, IntPtr h, int c, IntPtr i) { return 0; }
  public int RetryRejectedCall(IntPtr h, int elapsed, int type) { return elapsed < 60000 ? 200 : -1; }
  public int MessagePending(IntPtr h, int c, int t) { return 2; }
}
'@
if ([RetryFilter]::Register() -ne 0) { throw 'Could not register the COM retry filter (needs an STA shell)' }
New-Item -ItemType Directory -Force $Out | Out-Null
if ($SaveTo) { New-Item -ItemType Directory -Force $SaveTo | Out-Null }
$Out = (Resolve-Path $Out).Path; if ($SaveTo) { $SaveTo = (Resolve-Path $SaveTo).Path }
$spec = if ($Edits) { Get-Content $Edits -Raw | ConvertFrom-Json } else { $null }
function Try-Get([scriptblock]$b) { try { & $b } catch { $null } }
function Flat($v) { if ($null -eq $v) { , @() } elseif ($v -is [array]) { , @($v | ForEach-Object { $_ }) } else { , @($v) } }
foreach ($f in Get-ChildItem $In -Filter $Only | Sort-Object Name) {
    if ($spec -and -not $spec.($f.Name)) { continue }
    $x = New-Object -ComObject Excel.Application; $x.Visible = $false; $x.DisplayAlerts = $false; $x.AutomationSecurity = 3
    $o = [ordered]@{ file = $f.Name; opens = $true }
    try {
        $wb = [System.__ComObject].InvokeMember('Open', [Reflection.BindingFlags]::InvokeMethod, $null, $x.Workbooks, @($f.FullName, 0, $true, 0), $null, $null, @('Filename','UpdateLinks','ReadOnly','CorruptLoad'))
        $e = if ($spec) { $spec.($f.Name) } else { $null }
        if ($e -and $e.ops) { foreach ($q in $e.ops) { switch ($q[0]) {
            'insertRow' { [void]$wb.Worksheets.Item($q[1]).Rows.Item([int]$q[2]).Insert() }
            'deleteRow' { [void]$wb.Worksheets.Item($q[1]).Rows.Item([int]$q[2]).Delete() }
            'rename' { $wb.Worksheets.Item($q[1]).Name = $q[2] }
            'chartTitle' { $wb.Worksheets.Item($q[1]).ChartObjects([int]$q[2]).Chart.ChartTitle.Text = $q[3] } } } }
        if ($e -and $e.cells) { foreach ($c in $e.cells) { $wb.Worksheets.Item($c[0]).Range($c[1]).Formula = $c[2] } }
        if ($e -and $e.xl) { foreach ($c in $e.xl) { [void](& ([scriptblock]::Create($c))) } }
        if ($Refresh -or ($e -and $e.refresh)) { $o.refreshError = Try-Get { $wb.RefreshAll(); $null } }
        $x.CalculateFull()
        $o.names = @($wb.Names | Where-Object { $_.Visible } | ForEach-Object { "$($_.Name) $($_.RefersTo)" })
        $o.slicers = @($wb.SlicerCaches | ForEach-Object { $_.SourceName })
        $o.sheets = @(foreach ($ws in $wb.Worksheets) {
            $ws.Activate(); $u = $ws.UsedRange; $rows = $u.Row + $u.Rows.Count - 1; $cols = $u.Column + $u.Columns.Count - 1
            if ($Trim) {   # files formatted far beyond their content: stop at the last filled cell, but keep at least 40 rows and 30 columns of what is formatted
                $lr = Try-Get { $ws.Cells.Find('*', [Type]::Missing, -4123, 2, 1, 2).Row }; $lc = Try-Get { $ws.Cells.Find('*', [Type]::Missing, -4123, 2, 2, 2).Column }
                $rows = [math]::Max([math]::Min($rows, 40), [int]$lr); $cols = [math]::Max([math]::Min($cols, 30), [int]$lc) }
            $all = $ws.Range($ws.Cells.Item(1,1), $ws.Cells.Item($rows,$cols))
            $s = [ordered]@{ name = $ws.Name; rows = $rows; cols = $cols; visible = $ws.Visible; protected = $ws.ProtectContents }
            $s.values = Flat $all.Value2; $s.formulas = Flat $all.Formula2
            $w = $x.ActiveWindow; $s.freeze = "$($w.FreezePanes) $($w.SplitRow) $($w.SplitColumn)"; $s.gridlines = $w.DisplayGridlines
            $s.colWidths = @(1..$cols | ForEach-Object { [math]::Round($ws.Columns.Item($_).ColumnWidth, 2) })
            $lim = [math]::Min($rows, 90)
            $s.rowHeights = @(1..$lim | ForEach-Object { $ws.Rows.Item($_).RowHeight }); $s.outline = @(1..$lim | ForEach-Object { $ws.Rows.Item($_).OutlineLevel })
            $s.format = @(if (-not $NoFormat) { foreach ($r in 1..([math]::Min($rows, $(if ($rows -gt 5000) { 5 } else { 40 })))) { foreach ($c in 1..$cols) { $k = $ws.Cells.Item($r,$c); $ft = $k.Font
                "$($k.Address($false,$false))|$($k.NumberFormat)|$($ft.Name)|$($ft.Size)|$($ft.Bold)|$($ft.Italic)|$($ft.Color)|$($k.Interior.ColorIndex):$($k.Interior.Color)|$($k.HorizontalAlignment)|$($k.WrapText)|$($k.Orientation)|$($k.Borders.Item(8).LineStyle),$($k.Borders.Item(9).LineStyle),$($k.Borders.Item(9).Color)|$($k.Locked)|$($k.MergeArea.Address($false,$false))|$($k.Text)" } }})
            $s.cf = @($ws.Cells.FormatConditions | ForEach-Object { "$($_.Type) $($_.AppliesTo.Address($false,$false))" })
            $s.validation = Try-Get { $ws.Cells.SpecialCells(-4174).Address($false,$false) }
            $s.comments = @($ws.Comments | ForEach-Object { "$($_.Parent.Address($false,$false)): $($_.Text())" }); $s.links = @($ws.Hyperlinks | ForEach-Object { $h = $_; "$(Try-Get { $h.Range.Address($false,$false) }) $($h.Address)" })
            $s.tables = @($ws.ListObjects | ForEach-Object { "$($_.Name) $($_.Range.Address($false,$false)) totals=$($_.ShowTotals) style=$($_.TableStyle.Name) filter3=$(Try-Get { $_.AutoFilter.Filters.Item(3).On })" })
            $s.hiddenRows = @(1..([math]::Min($rows,300)) | Where-Object { $ws.Rows.Item($_).Hidden })
            $s.hiddenCols = @(1..$cols | Where-Object { $ws.Columns.Item($_).Hidden })
            $s.shapes = @($ws.Shapes | Where-Object { $_.Type -ne 3 } | ForEach-Object { $q = $_; "$($q.Type) $($q.Name) alt=$($q.AlternativeText) $([math]::Round($q.Left)),$([math]::Round($q.Top)),$([math]::Round($q.Width)),$([math]::Round($q.Height)) $(Try-Get { $q.TextFrame2.TextRange.Text -replace '\s+', ' ' })" })
            $s.sparklines = @(Try-Get { $ws.Cells.SparklineGroups | ForEach-Object { "$($_.Location.Address($false,$false)) $($_.SourceData) type=$($_.Type)" } })
            $s.cfdetail = @($ws.Cells.FormatConditions | ForEach-Object { $q = $_; "$($q.Type) $(Try-Get { $q.Formula1 }) op=$(Try-Get { $q.Operator }) fill=$(Try-Get { $q.Interior.Color }) font=$(Try-Get { $q.Font.Color }) icons=$(Try-Get { $q.IconSet.ID }) rev=$(Try-Get { $q.ReverseOrder }) text=$(Try-Get { $q.Text })" })
            $s.autofilter = Try-Get { $af = $ws.AutoFilter; "$($af.Range.Address($false,$false)) " + ((1..$af.Filters.Count | Where-Object { $af.Filters.Item($_).On } | ForEach-Object { "$_=$($af.Filters.Item($_).Criteria1)" }) -join ';') }
            $s.validationDetail = @(Try-Get { $vr = $ws.Cells.SpecialCells(-4174); $vr.Areas | ForEach-Object { $k = $_.Cells.Item(1,1).Validation; "$($_.Address($false,$false)) $($k.Type) $($k.Formula1)" } })
            $s.tab = Try-Get { "$($ws.Tab.Color)" }
            $p = $ws.PageSetup; $s.page = [ordered]@{ area=$p.PrintArea; titles=$p.PrintTitleRows; orient=$p.Orientation; paper=$p.PaperSize; zoom="$($p.Zoom)"; wide="$($p.FitToPagesWide)"; tall="$($p.FitToPagesTall)"; ch=$p.CenterHeader; lf=$p.LeftFooter; rf=$p.RightFooter; lm=[math]::Round($p.LeftMargin,1); rm=[math]::Round($p.RightMargin,1); tm=[math]::Round($p.TopMargin,1); centerH=$p.CenterHorizontally; pages=(Try-Get { $p.Pages.Count }); breaks=@($(if ($Trim) { $hb = $ws.HPageBreaks; $q = [math]::Min($hb.Count, 40); if ($q) { 1..$q | ForEach-Object { Try-Get { $hb.Item($_) } } } } else { $ws.HPageBreaks }) | Where-Object { $_.Type -eq -4135 } | ForEach-Object { Try-Get { $_.Location.Address($false,$false) } }) }
            $s.charts = @(foreach ($co in $ws.ChartObjects()) { $c = $co.Chart
                [ordered]@{ type=$c.ChartType; title=$(if ($c.HasTitle) { $c.ChartTitle.Text }); pivot=[bool](Try-Get { $c.PivotLayout.PivotTable.Name }); w=[math]::Round($co.Width); h=[math]::Round($co.Height); min=(Try-Get { "$($c.Axes(2).MinimumScaleIsAuto) $($c.Axes(2).MinimumScale)" }); max=(Try-Get { "$($c.Axes(2).MaximumScaleIsAuto) $($c.Axes(2).MaximumScale)" }); major=(Try-Get { "$($c.Axes(2).MajorUnitIsAuto) $($c.Axes(2).MajorUnit)" }); ytitle=(Try-Get { $c.Axes(2).AxisTitle.Text })
                    series=@(foreach ($q in $c.SeriesCollection()) { [ordered]@{ name=$q.Name; formula=(Try-Get { $q.Formula }); values=(Flat $q.Values); labels=$q.HasDataLabels; trend=(Try-Get { $q.Trendlines().Count }); errbars=(Try-Get { $q.HasErrorBars }) } }) } })
            $s.pivots = @(foreach ($pt in $ws.PivotTables()) {
                [ordered]@{ name=$pt.Name; range=$pt.TableRange2.Address($false,$false); cells=(Flat $pt.TableRange2.Value2); page=@($pt.PageFields() | ForEach-Object { "$($_.Name)=$($_.CurrentPage.Name)" }); rows=@($pt.RowFields() | ForEach-Object { $_.Name }); cols=@($pt.ColumnFields() | ForEach-Object { $_.Name }); data=@($pt.DataFields() | ForEach-Object { "$($_.Name)/$($_.Function)/$($_.NumberFormat)" }); hidden=@($pt.PivotFields() | Where-Object { $_.Orientation -in 1,2 } | ForEach-Object { $n=$_.Name; $_.HiddenItems() | ForEach-Object { "$n=$($_.Name)" } }) } })
            $s })
        $wb.Worksheets.Item(1).Activate()
        if ($Pdf -and $f.Length -lt 300kb) { $wb.ExportAsFixedFormat(0, (Join-Path $Out ($f.BaseName + '.pdf'))) }
        if ($SaveTo) { $wb.SaveAs((Join-Path $SaveTo $f.Name), 51) }
        $wb.Close($false)
    } catch { if (-not $o.sheets) { $o.opens = $false }; $o.error = ($_.Exception.Message -replace '\s+', ' '); $o.at = $_.InvocationInfo.ScriptLineNumber } finally { try { $x.Quit() } catch {}; [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
    [IO.File]::WriteAllText((Join-Path $Out ($f.BaseName + '.json')), ($o | ConvertTo-Json -Depth 9))
    "$($f.Name): opens=$($o.opens) $($o.error) $($o.at)"
}
