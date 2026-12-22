# Opens a real game window, plays a little, and captures it at 16:9 then 4:3.
param($exe, $out)
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type 'using System; using System.Runtime.InteropServices; public class U { [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h,int x,int y,int w,int g,bool r); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32.dll")] public static extern void keybd_event(byte k,byte s,uint f,UIntPtr e); }'
$cfg = "$env:APPDATA\nes-recomp"; New-Item -ItemType Directory -Force $cfg | Out-Null; [IO.File]::WriteAllText("$cfg\reglages.txt", "pause=0`n") # behind other windows, the games go on
$p = Start-Process $exe -PassThru
Start-Sleep 3; $p.Refresh()
if ($p.HasExited -or $p.MainWindowHandle -eq 0) { "FENETRE absente (code $($p.ExitCode))"; exit 1 }
$h = $p.MainWindowHandle
[void][U]::SetForegroundWindow($h)
foreach ($i in 1..4) { [U]::keybd_event(13,0,0,[UIntPtr]::Zero); Start-Sleep -m 150; [U]::keybd_event(13,0,2,[UIntPtr]::Zero); Start-Sleep -m 850 }
foreach ($s in @(@('16x9', 976, 579), @('4x3', 656, 519))) {
  [void][U]::MoveWindow($h, 0, 0, $s[1], $s[2], $true); Start-Sleep 1
  $b = New-Object Drawing.Bitmap $s[1], $s[2]
  $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $b.Save("$out-$($s[0]).png")
}
$c = $p.TotalProcessorTime.TotalSeconds; Start-Sleep 5; $p.Refresh()
"FENETRE '$($p.MainWindowTitle)' ouverte, processeur {0:n1} % d'un coeur, memoire {1:n1} Mo" -f (($p.TotalProcessorTime.TotalSeconds - $c) * 20), ($p.WorkingSet64 / 1MB)
[void]$p.CloseMainWindow()
"FENETRE fermee proprement: $($p.WaitForExit(5000)), code $($p.ExitCode)"
