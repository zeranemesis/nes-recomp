Add-Type -AssemblyName System.Drawing
$n = 'epicki','fixers','flappy','mire','nova','roborun','snake','stallar','tennis'
$o = New-Object Drawing.Bitmap 1308, 1500; $g = [Drawing.Graphics]::FromImage($o); $i = 0
foreach ($t in 900, 3600) { foreach ($k in $n) { $b = [Drawing.Image]::FromFile("$PWD\shots\$k-$t.bmp"); $g.DrawImage($b, ($i % 3) * 436, [math]::Floor($i / 3) * 250, 428, 240); $b.Dispose(); $i++ } }
$o.Save("$PWD\shots\planche.png")
$o = New-Object Drawing.Bitmap 864, 488; $g = [Drawing.Graphics]::FromImage($o); $i = 0
foreach ($k in 'mmc5a','mmc5b','exram','vrc2') { $b = [Drawing.Image]::FromFile("$PWD\shots\carte-$k.bmp"); $g.DrawImage($b, ($i % 2) * 436, [math]::Floor($i / 2) * 248, 428, 240); $b.Dispose(); $i++ }
$o.Save("$PWD\shots\cartes.png")
