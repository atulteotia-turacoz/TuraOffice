# Builds workbook 45 (links on shapes, pictures, groups, lines) and shows what Excel itself does with those links after edits. usage: make-links.ps1 -Out <folder for the workbook> -Seen <folder for Excel's edited copies>
param([Parameter(Mandatory=$true)][string]$Out,[Parameter(Mandatory=$true)][string]$Seen)
$ErrorActionPreference='Stop'; New-Item -ItemType Directory -Force $Out,$Seen | Out-Null; $Out=(Resolve-Path $Out).Path; $Seen=(Resolve-Path $Seen).Path
Add-Type -AssemblyName System.Drawing
$png=Join-Path $env:TEMP 'pilot-link-picture.png'; $b=New-Object Drawing.Bitmap 60,40; $g=[Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::Teal); $g.Dispose(); $b.Save($png); $b.Dispose()
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3
try{
 $w=$x.Workbooks.Add(); while($w.Worksheets.Count -lt 4){ $null=$w.Worksheets.Add([Type]::Missing,$w.Worksheets.Item($w.Worksheets.Count)) }
 $i=1; foreach($n in 'Home','Site data','Summary','Locked'){ $w.Worksheets.Item($i).Name=$n; $i++ }
 $h=$w.Worksheets.Item('Home'); $d=$w.Worksheets.Item('Site data'); $s=$w.Worksheets.Item('Summary'); $k=$w.Worksheets.Item('Locked')
 $h.Range('A1').Value2='Home'; $d.Range('A1').Value2='Site'; $d.Range('B1').Value2='Patients'; 2..7 | % { $d.Cells.Item($_,1).Value2="Site $($_-1)"; $d.Cells.Item($_,2).Value2=10*$_ }; $s.Range('A1').Value2='Summary'; $s.Range('B1').Formula="=SUM('Site data'!B2:B7)"; $k.Range('A1').Value2='Locked'
 $null=$w.Names.Add('Enrolled',"='Site data'!`$B`$2:`$B`$7")
 $y=40; function Add-Button($ws,$name,$addr,$sub,$tip,$left=20){ $p=$ws.Shapes.AddShape(5,$left,$script:y,150,24); $p.Name=$name; $p.TextFrame2.TextRange.Text=$name; $null=$ws.Hyperlinks.Add($p,$addr,$sub,$tip); $script:y+=32; $p }
 $null=Add-Button $h 'To sites' '' "'Site data'!B4" ''
 $null=Add-Button $h 'To summary' '' 'Summary!A1' 'Open the summary'
 $null=Add-Button $h 'To name' '' 'Enrolled' ''
 $null=Add-Button $h 'To here' '' 'Home!A30:C32' ''
 $null=Add-Button $h 'Web page' 'https://example.org/a?x=1&y=two words' '' 'Web & more'
 $null=Add-Button $h 'Web again' 'https://example.org/a?x=1&y=two words' '' ''
 $null=Add-Button $h 'Web place' 'https://example.org/page' 'part-2' ''
 $null=Add-Button $h 'Mail' 'mailto:someone@example.org?subject=Pilot' '' ''
 $null=Add-Button $h 'File' 'other-file.xlsx' "'Data 1'!A1" ''
 $y=40
 $p=$h.Shapes.AddPicture($png,0,-1,220,40,60,40); $p.Name='Logo'; $null=$h.Hyperlinks.Add($p,'https://example.org/logo','','Our site')
 $p=$h.Shapes.AddPicture($png,0,-1,220,100,60,40); $p.Name='Logo to sheet'; $null=$h.Hyperlinks.Add($p,'','Summary!B1','')
 $p=$h.Shapes.AddTextbox(1,220,160,120,24); $p.Name='Box'; $p.TextFrame2.TextRange.Text='Box'; $null=$h.Hyperlinks.Add($p,'https://example.org/box','','')
 $p=$h.Shapes.AddConnector(1,220,200,340,220); $p.Name='Line'; $null=$h.Hyperlinks.Add($p,'https://example.org/line','','')
 # a group: one part with its own link, one without; then a link on a whole group
 $p=$h.Shapes.AddShape(1,400,40,80,30); $p.Name='Part 1'; $null=$h.Hyperlinks.Add($p,'',"'Site data'!A1",'part'); $q=$h.Shapes.AddPicture($png,0,-1,490,40,60,40); $q.Name='Part 2'; $null=$h.Hyperlinks.Add($q,'https://example.org/part','',''); $r=$h.Shapes.AddShape(1,560,40,80,30); $r.Name='Part 3'
 $h.Shapes.Range([object[]]('Part 1','Part 2','Part 3')).Group().Name='Linked parts'
 $p=$h.Shapes.AddShape(1,400,120,80,30); $p.Name='Part 4'; $q=$h.Shapes.AddShape(1,490,120,80,30); $q.Name='Part 5'; $t=$h.Shapes.Range([object[]]('Part 4','Part 5')).Group(); $t.Name='Linked group'
 try{ $null=$h.Hyperlinks.Add($t,'','Summary!A1','whole group') }catch{ "link on a group refused: $($_.Exception.Message)" }
 $c=$h.Shapes.AddChart2(-1,51,400,200,260,160); $c.Chart.SetSourceData($d.Range('A1:B7')); $c.Name='Chart'; try{ $null=$h.Hyperlinks.Add($c,'','Summary!A1','') }catch{ "link on a chart refused: $($_.Exception.Message)" }
 $c=$h.Shapes.AddShape(1,20,400,150,24); $c.Name='No link'
 $y=40; $null=Add-Button $s 'Back' '' 'Home!A1' ''; $y=40; $null=Add-Button $k 'Back' '' 'Home!A1' 'Back home'; $null=Add-Button $k 'Web' 'https://example.org/locked' '' ''; $k.Protect('pilot')
 # cell links next to them, for comparison
 $null=$h.Hyperlinks.Add($h.Range('A3'),'',"'Site data'!B4",'','Sites'); $h.Activate(); $null=$h.Range('A1').Select()
 $w.SaveAs("$Out\45-links.xlsx",51); $w.Close($false)
 function See($name,[scriptblock]$do){ $w=$x.Workbooks.Open("$Out\45-links.xlsx"); try{ & $do $w; $w.SaveAs("$Seen\$name.xlsx",51) }catch{ "$name`: $($_.Exception.Message)" }; $w.Close($false) }
 See 'saved' { param($w) $w.Worksheets.Item('Summary').Range('C1').Value2=1 }
 See 'renamed' { param($w) $w.Worksheets.Item('Site data').Name='Centres'; $w.Worksheets.Item('Summary').Name="Dr's view" }
 See 'row-in-target' { param($w) $null=$w.Worksheets.Item('Site data').Rows.Item(2).Insert() }
 See 'row-above-shape' { param($w) $null=$w.Worksheets.Item('Home').Rows.Item(2).Insert(); $null=$w.Worksheets.Item('Home').Columns.Item(1).Insert() }
 See 'target-deleted' { param($w) $w.Worksheets.Item('Summary').Delete() }
 See 'sheet-copied' { param($w) $w.Worksheets.Item('Home').Copy([Type]::Missing,$w.Worksheets.Item('Home')) }
 See 'name-renamed' { param($w) $w.Names.Item('Enrolled').Name='Recruited' }
 See 'shape-copied' { param($w) $null=$w.Worksheets.Item('Home').Shapes.Item('To summary').Duplicate(); $null=$w.Worksheets.Item('Home').Shapes.Item('Logo').Duplicate() }
 See 'shape-deleted' { param($w) $w.Worksheets.Item('Home').Shapes.Item('Web page').Delete() }
 'made'
}catch{ "FAILED line $($_.InvocationInfo.ScriptLineNumber): $($_.Exception.Message)" }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x); Remove-Item $png -ErrorAction SilentlyContinue }
