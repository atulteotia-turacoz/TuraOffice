# Builds workbook 48 (the look of shapes, text boxes, pictures and lines) and shows what Excel does with it after edits. usage: make-shapes.ps1 -Out <folder for the workbook> -Seen <folder for Excel's edited copies>
param([Parameter(Mandatory=$true)][string]$Out,[Parameter(Mandatory=$true)][string]$Seen)
$ErrorActionPreference='Stop'; New-Item -ItemType Directory -Force $Out,$Seen | Out-Null; $Out=(Resolve-Path $Out).Path; $Seen=(Resolve-Path $Seen).Path
Add-Type -AssemblyName System.Drawing
$png=Join-Path $env:TEMP 'pilot-shape-picture.png'; $b=New-Object Drawing.Bitmap 120,80; $g=[Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::Teal); $g.FillEllipse([Drawing.Brushes]::Orange,20,10,60,60); $g.Dispose(); $b.Save($png); $b.Dispose()
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3; $notes=@()
function Try-Do($what,[scriptblock]$b){ try{ $null=& $b }catch{ $script:notes+="refused: $what ($($_.Exception.Message))" } }
try{
 $w=$x.Workbooks.Add(); while($w.Worksheets.Count -lt 4){ $null=$w.Worksheets.Add([Type]::Missing,$w.Worksheets.Item($w.Worksheets.Count)) }
 $i=1; foreach($n in 'Shapes','Text','Pictures','Locked'){ $w.Worksheets.Item($i).Name=$n; $i++ }
 $s=$w.Worksheets.Item('Shapes'); $t=$w.Worksheets.Item('Text'); $q=$w.Worksheets.Item('Pictures'); $k=$w.Worksheets.Item('Locked')
 function Add-Shape($ws,$type,$col,$row,$name,$text){ $p=$ws.Shapes.AddShape($type,20+130*$col,20+60*$row,110,44); $p.Name=$name; if($text){ $p.TextFrame2.TextRange.Text=$text }; $p }
 # Shapes: fills, lines, effects, forms
 $null=Add-Shape $s 1 0 0 'Default look' 'Default'
 $p=Add-Shape $s 5 1 0 'Dark theme' 'Dark'; $p.Fill.ForeColor.ObjectThemeColor=5; $p.Fill.ForeColor.Brightness=-0.5; $p.Line.ForeColor.ObjectThemeColor=6
 $p=Add-Shape $s 5 2 0 'Black button' 'Summary'; $p.Fill.ForeColor.ObjectThemeColor=13; $p.ThreeD.BevelTopType=9; $p.ThreeD.BevelTopInset=13
 $p=Add-Shape $s 1 3 0 'Light theme' 'Light'; $p.Fill.ForeColor.ObjectThemeColor=9; $p.Fill.ForeColor.Brightness=0.6; $p.TextFrame2.TextRange.Font.Fill.ForeColor.ObjectThemeColor=13
 $p=Add-Shape $s 1 4 0 'Fixed colours' 'Fixed'; $p.Fill.ForeColor.RGB=0x3366FF; $p.Line.ForeColor.RGB=0x008000; $p.Line.Weight=3
 $p=Add-Shape $s 1 0 1 'See-through' 'Half'; $p.Fill.Transparency=0.5
 $p=Add-Shape $s 1 1 1 'Gradient' 'Gradient'; $p.Fill.TwoColorGradient(1,1); $p.Fill.ForeColor.ObjectThemeColor=5; $p.Fill.BackColor.ObjectThemeColor=10
 $p=Add-Shape $s 1 2 1 'Pattern' 'Pattern'; $p.Fill.Patterned(5)
 $p=Add-Shape $s 1 3 1 'Picture fill' ''; $p.Fill.UserPicture($png)
 $p=Add-Shape $s 1 4 1 'No fill' 'No fill'; $p.Fill.Visible=0; $p.TextFrame2.TextRange.Font.Fill.ForeColor.ObjectThemeColor=13
 $p=Add-Shape $s 1 0 2 'No line' 'No line'; $p.Line.Visible=0
 $p=Add-Shape $s 1 1 2 'Dashed' 'Dashed'; $p.Line.DashStyle=4; $p.Line.Weight=2.25
 $p=Add-Shape $s 1 2 2 'Shadow' 'Shadow'; $p.Shadow.Visible=-1; $p.Shadow.OffsetX=5; $p.Shadow.OffsetY=5; $p.Shadow.Blur=4
 $p=Add-Shape $s 1 3 2 'Glow' 'Glow'; $p.Glow.Radius=8; $p.Glow.Color.ObjectThemeColor=6
 $p=Add-Shape $s 1 4 2 'Soft edge' 'Soft'; $p.SoftEdge.Type=3
 $p=Add-Shape $s 1 0 3 'Turned' 'Turned'; $p.Rotation=30
 $p=Add-Shape $s 33 1 3 'Flipped arrow' ''; $p.Flip(0)
 $p=Add-Shape $s 5 2 3 'Very round' 'Round'; $p.Adjustments.Item(1)=0.5
 $null=Add-Shape $s 92 3 3 'Star' 'Star'; $null=Add-Shape $s 106 4 3 'Callout' 'Callout'; $null=Add-Shape $s 63 0 4 'Decision' 'Yes?'
 $f=$s.Shapes.BuildFreeform(0,160,260); $f.AddNodes(0,0,240,262); $f.AddNodes(1,0,260,280,240,300,200,304); $f.AddNodes(0,0,160,260); $p=$f.ConvertToShape(); $p.Name='Free form'
 $p=Add-Shape $s 1 2 4 'Hidden one' 'Hidden'; $p.Visible=0
 $p=Add-Shape $s 1 3 4 'Described' 'Alt'; $p.AlternativeText='Says what it shows'; Try-Do 'title' { $p.Title='A title' }
 $p=Add-Shape $s 1 4 4 'Not printed' 'Not printed'; $p.DrawingObject.PrintObject=$false; $p.DrawingObject.Locked=$false; $p.Placement=3
 $p=$s.Shapes.AddConnector(1,20,340,130,370); $p.Name='Arrow line'; $p.Line.EndArrowheadStyle=2; $p.Line.BeginArrowheadStyle=6; $p.Line.Weight=2; $p.Line.ForeColor.ObjectThemeColor=10
 $p=$s.Shapes.AddConnector(2,160,340,300,370); $p.Name='Joined line'; $p.ConnectorFormat.BeginConnect($s.Shapes.Item("Decision"),1); $p.ConnectorFormat.EndConnect($s.Shapes.Item('Callout'),1)
 # Text: formats inside the text, bullets, margins, text from a cell, WordArt
 $t.Range('A1').Value2='From a cell'; $t.Range('A2').Value2=12.5
 $p=$t.Shapes.AddTextbox(1,120,20,220,70); $p.Name='Mixed text'; $r=$p.TextFrame2.TextRange; $r.Text="studyid contains the number`rsee Codebook, page 4"; $r.Characters(1,7).Font.Bold=-1; $c=$r.Characters(33,8); $c.Font.Italic=-1; $c.Font.Fill.ForeColor.ObjectThemeColor=6; $c=$r.Characters(48,1); $c.Font.Size=16; $c.Font.UnderlineStyle=2; $c.Font.Name='Georgia'
 $p=$t.Shapes.AddTextbox(1,120,110,220,70); $p.Name='Bullets'; $r=$p.TextFrame2.TextRange; $r.Text="First`rSecond`rThird"; $r.ParagraphFormat.Bullet.Visible=-1; $r.ParagraphFormat.Bullet.Character=8226; $r.Paragraphs(2).ParagraphFormat.IndentLevel=2; $r.ParagraphFormat.SpaceAfter=3
 $p=Add-Shape $t 1 3 0 'Margins' 'Right and low'; $f=$p.TextFrame2; $f.MarginLeft=12; $f.MarginBottom=1; $f.VerticalAnchor=4; $f.TextRange.ParagraphFormat.Alignment=3; $f.WordWrap=0
 $p=Add-Shape $t 1 3 1 'From cell' ''; $p.DrawingObject.Formula='=Text!$A$1'
 $p=Add-Shape $t 1 3 2 'From other sheet' ''; $p.DrawingObject.Formula='=Pictures!$A$1'
 $p=Add-Shape $t 1 4 0 'Upright' 'Upright'; $p.TextFrame2.Orientation=2
 $p=$t.Shapes.AddTextEffect(0,'WordArt','Aptos',28,-1,0,120,210); $p.Name='Word art'
 $p=$t.Shapes.AddTextbox(1,400,210,150,40); $p.Name='Coloured text'; $p.TextFrame2.TextRange.Text='All brown'; $p.TextFrame2.TextRange.Font.Fill.ForeColor.ObjectThemeColor=6; $p.TextFrame2.TextRange.Font.Fill.ForeColor.Brightness=-0.5; $p.Line.Visible=0
 # Pictures
 $q.Range('A1').Value2='Other sheet'
 function Add-Pic($col,$row,$name){ $p=$q.Shapes.AddPicture($png,0,-1,100+150*$col,20+110*$row,120,80); $p.Name=$name; $p }
 $null=Add-Pic 0 0 'Plain picture'; $p=Add-Pic 1 0 'Cropped'; $p.PictureFormat.CropLeft=20; $p.PictureFormat.CropTop=10
 $p=Add-Pic 2 0 'Framed'; $p.Line.Visible=-1; $p.Line.ForeColor.ObjectThemeColor=6; $p.Line.Weight=3
 $p=Add-Pic 0 1 'Turned picture'; $p.Rotation=20; $p=Add-Pic 1 1 'Grey picture'; $p.PictureFormat.ColorType=2; $p.PictureFormat.Brightness=0.7
 $p=Add-Pic 2 1 'Round picture'; $p.AutoShapeType=9; $p.AlternativeText='A logo'; $p.Shadow.Visible=-1; $p=Add-Pic 0 2 'Soft picture'; $p.SoftEdge.Type=4; $p=Add-Pic 1 2 'Fading picture'; Try-Do 'picture transparency' { $p.PictureFormat.TransparentBackground=-1; $p.PictureFormat.TransparencyColor=0x808000 }
 $p=Add-Shape $k 5 0 1 'Locked button' 'Back'; $k.Protect('pilot')
 $s.Activate(); $null=$s.Range('A1').Select(); $w.SaveAs("$Out\48-shape-look.xlsx",51); $w.Close($false)
 function See($name,[scriptblock]$do){ $w=$x.Workbooks.Open("$Out\48-shape-look.xlsx"); try{ & $do $w; New-Item -ItemType Directory -Force "$Seen\$name" | Out-Null; $w.SaveAs("$Seen\$name\48-shape-look.xlsx",51) }catch{ "$name`: $($_.Exception.Message)" }; $w.Close($false) }
 See 'saved' { param($w) $w.Worksheets.Item('Shapes').Range('A40').Value2=1 }
 See 'renamed' { param($w) $w.Worksheets.Item('Pictures').Name='Photos'; $w.Worksheets.Item('Text').Name="It's text"; $null=$w.Worksheets.Item("It's text").Rows.Item(1).Insert(); $null=$w.Worksheets.Item('Photos').Columns.Item(1).Insert() }
 See 'source-deleted' { param($w) $w.Worksheets.Item('Pictures').Delete(); $null=$w.Worksheets.Item('Text').Rows.Item(1).Delete() }
 See 'sheet-copied' { param($w) $w.Worksheets.Item('Text').Copy([Type]::Missing,$w.Worksheets.Item('Text')); $w.Worksheets.Item('Shapes').Copy([Type]::Missing,$w.Worksheets.Item('Shapes')) }
 See 'changed' { param($w) $s=$w.Worksheets.Item('Shapes'); $s.Shapes.Item('Black button').Fill.ForeColor.RGB=0x00CCFF; $s.Shapes.Item('Dark theme').Line.ForeColor.RGB=0x0000FF; $s.Shapes.Item('Gradient').Fill.Solid(); $s.Shapes.Item('Gradient').Fill.ForeColor.RGB=0x00CCFF; $s.Shapes.Item('Shadow').Width=150; $s.Shapes.Item('Turned').Left+=30
   $t=$w.Worksheets.Item('Text'); $t.Shapes.Item('Mixed text').TextFrame2.TextRange.Text='New words'; $t.Shapes.Item('Coloured text').TextFrame2.TextRange.Text='Still brown' }
 'made'; $notes
}catch{ "FAILED line $($_.InvocationInfo.ScriptLineNumber): $($_.Exception.Message)"; $notes }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x); Remove-Item $png -ErrorAction SilentlyContinue }
