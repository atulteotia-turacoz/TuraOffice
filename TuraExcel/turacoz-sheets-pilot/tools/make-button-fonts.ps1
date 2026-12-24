# Workbook 50: form buttons with their own fonts, colours and alignment, and other form controls with fills, lines and settings
param([string]$Out)
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3
try{ $w=$x.Workbooks.Add(); while($w.Worksheets.Count -gt 1){$w.Worksheets.Item(2).Delete()}; $s=$w.Worksheets.Item(1); $s.Name='Buttons'; $s.Range('A1').Value2='Buttons with their own font'
 $b=$s.Buttons().Add(120,30,120,30); $b.Name='Plain'; $b.Caption='Plain'
 $b=$s.Buttons().Add(120,80,120,30); $b.Name='Bold red'; $b.Caption='Bold red'; $b.Font.Bold=$true; $b.Font.Color=255; $b.Font.Size=14; $b.Font.Name='Arial'
 $b=$s.Buttons().Add(120,130,120,40); $b.Name='Left top'; $b.Caption='Left top'; $b.HorizontalAlignment=-4131; $b.VerticalAlignment=-4160; $b.Font.Italic=$true; $b.Font.Underline=2
 $b=$s.Buttons().Add(120,190,160,40); $b.Name='Mixed'; $b.Caption='One blue word'; $b.Characters(5,4).Font.Color=16711680; $b.Characters(5,4).Font.Bold=$true
 $c=$s.CheckBoxes().Add(330,30,130,24); $c.Name='Filled check'; $c.Caption='Filled check'; $c.Interior.Color=10092543; $c.Border.Color=255; $c.LinkedCell='$H$1'; $c.Display3DShading=$true
 $c=$s.CheckBoxes().Add(330,60,130,24); $c.Name='Plain check'; $c.Caption='Plain check'; $c.LinkedCell='$H$2'
 $c=$s.OptionButtons().Add(330,90,130,24); $c.Name='Filled option'; $c.Caption='Filled option'; $c.Interior.Color=13434828; $c.LinkedCell='$H$3'
 $c=$s.ScrollBars().Add(330,130,130,18); $c.Name='Scroll'; $c.Min=5; $c.Max=50; $c.SmallChange=5; $c.LargeChange=15; $c.LinkedCell='$H$4'; $c.Value=20
 $c=$s.Spinners().Add(330,160,20,30); $c.Name='Spin'; $c.Min=2; $c.Max=20; $c.SmallChange=2; $c.LinkedCell='$H$5'; $c.Value=6; $c.Display3DShading=$false
 $s.Range('J1').Value2='North'; $s.Range('J2').Value2='South'; $s.Range('J3').Value2='East'
 $c=$s.DropDowns().Add(330,200,130,20); $c.Name='Drop'; $c.ListFillRange='$J$1:$J$3'; $c.LinkedCell='$H$6'; $c.DropDownLines=2; $c.Value=2
 $c=$s.ListBoxes().Add(330,230,130,50); $c.Name='List'; $c.ListFillRange='$J$1:$J$3'; $c.LinkedCell='$H$7'; $c.Value=3; $c.Display3DShading=$true
 $c=$s.Labels().Add(120,240,160,24); $c.Name='Label'; $c.Caption='A label'
 $c=$s.GroupBoxes().Add(110,280,180,60); $c.Name='Box'; $c.Caption='A box'
 $s.Shapes.Item('Bold red').AlternativeText='Starts the report'; $s.Shapes.Item('Left top').Placement=3; $s.Shapes.Item('Mixed').OLEFormat.Object.PrintObject=$true
 $w.SaveAs($Out,51); $w.Close($false) }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
