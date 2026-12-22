# Eight games at once, each in its own 16:9 window.
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type 'using System; using System.Runtime.InteropServices; public class U { [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h,int x,int y,int w,int g,bool r); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32.dll")] public static extern void keybd_event(byte k,byte s,uint f,UIntPtr e); }'
$cfg = "$env:APPDATA\nes-recomp"; New-Item -ItemType Directory -Force $cfg | Out-Null; [IO.File]::WriteAllText("$cfg\reglages.txt", "pause=0`n") # behind other windows, the games go on
$screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$w = [math]::Floor($screen.Width / 3); $h = [math]::Floor($w * 9 / 16) + 24
$ps = 'nova','stallar','roborun','fixers','epicki','snake','tennis','flappy' | ForEach-Object { Start-Process "games\target\release\nes-$_.exe" -PassThru }
Start-Sleep 5; $i = 0
foreach ($p in $ps) { $p.Refresh(); [void][U]::MoveWindow($p.MainWindowHandle, ($i % 3) * $w, [math]::Floor($i / 3) * $h, $w, $h, $true); $i++ }
foreach ($n in 1..3) { foreach ($p in $ps) { [void][U]::SetForegroundWindow($p.MainWindowHandle); Start-Sleep -m 60; [U]::keybd_event(13,0,0,[UIntPtr]::Zero); Start-Sleep -m 120; [U]::keybd_event(13,0,2,[UIntPtr]::Zero); Start-Sleep -m 60 } }
$c = $ps | ForEach-Object { $_.Refresh(); $_.TotalProcessorTime.TotalSeconds }
Start-Sleep 10
$b = New-Object Drawing.Bitmap $screen.Width, $screen.Height
[Drawing.Graphics]::FromImage($b).CopyFromScreen(0, 0, 0, 0, $b.Size); $b.Save("$PWD\shots\huit.png")
$i = 0; $alive = 0; $cpu = 0; $mem = 0
foreach ($p in $ps) { $p.Refresh(); if (!$p.HasExited) { $alive++; $cpu += $p.TotalProcessorTime.TotalSeconds - $c[$i]; $mem += $p.WorkingSet64 }; $i++ }
"HUIT fenetres ouvertes en meme temps: $alive sur 8, {0:n1} % d'un coeur au total, {1:n0} Mo au total" -f ($cpu * 10), ($mem / 1MB)
$ok = 0; foreach ($p in $ps) { [void]$p.CloseMainWindow(); if ($p.WaitForExit(5000) -and $p.ExitCode -eq 0) { $ok++ } }
"HUIT fermees proprement: $ok sur 8"
if ($alive -ne 8 -or $ok -ne 8) { exit 1 }
