param([string]$Out)
$x=New-Object -ComObject Excel.Application; $x.DisplayAlerts=$false; $x.AutomationSecurity=3
try{ $w=$x.Workbooks.Add(); $s=$w.Worksheets.Item(1); $s.Name='Borders'; $r=2
 foreach($q in @(@('thin',1,2),@('medium',1,-4138),@('thick',1,4),@('double',-4119,4),@('medium dash',-4115,-4138),@('hair',1,1))){ foreach($side in 9,8){ $c=$s.Cells.Item($r,2); $c.Value2="$($q[0]) $(if($side -eq 9){'bottom'}else{'top'})"; $b=$c.Borders.Item($side); $b.LineStyle=$q[1]; $b.Weight=$q[2]; $r+=4 } }
 $s.Cells.Item($r,2).Value2='thick bottom, custom height'; $s.Cells.Item($r,2).Borders.Item(9).Weight=4; $s.Rows.Item($r).RowHeight=30; $r+=4
 $s.Range("B$($r):D$($r)").Merge(); $s.Cells.Item($r,2).Value2='merged'; $s.Range("B$($r):D$($r)").Borders.Item(9).Weight=4; $r+=4
 $s.Range("B$r").Value2='thick left'; $s.Range("B$r").Borders.Item(7).Weight=4
 $w.SaveAs($Out,51); $w.Close($false) }finally{ $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
