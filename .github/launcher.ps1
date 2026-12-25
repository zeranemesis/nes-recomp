# Drives the real launcher with the keyboard: search, game in full screen, states, settings of one game, screenshot, codes, two players.
param($exe, $roms, $out)
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type 'using System; using System.Runtime.InteropServices; public class U { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, int[] r); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32.dll")] public static extern void keybd_event(byte k,byte s,uint f,UIntPtr e); }'
[void][U]::SetProcessDPIAware()
$cfg = "$env:APPDATA\nes-recomp"; New-Item -ItemType Directory -Force "$cfg\triches" | Out-Null
[IO.File]::WriteAllText("$cfg\reglages.txt", "dossier=$roms`nlangue=fr`nplein_ecran=0`n")
$bad = 0; $screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
function Key($k) { [U]::keybd_event($k,0,0,[UIntPtr]::Zero); Start-Sleep -m 60; [U]::keybd_event($k,0,2,[UIntPtr]::Zero); Start-Sleep -m 200 }
function Keys { foreach ($k in $args) { Key $k } }
function Shot($name) { $b = New-Object Drawing.Bitmap $screen.Width, $screen.Height; [Drawing.Graphics]::FromImage($b).CopyFromScreen(0, 0, 0, 0, $b.Size); $b.Save("$out-$name.png") }
function Check($what, $ok) { "LANCEUR ${what}: $(if ($ok) { 'ok' } else { $script:bad++; 'ECHEC' })" }
function Open { $p = Start-Process $exe -PassThru; foreach ($i in 1..20) { Start-Sleep -m 500; $p.Refresh(); if ($p.HasExited -or $p.MainWindowHandle -ne 0) { break } }; Start-Sleep 2; $p }
function Front($p) { [void][U]::SetForegroundWindow($p.MainWindowHandle); Start-Sleep 1 }
$esc, $enter, $up, $down, $left, $right = 27, 13, 38, 40, 37, 39
$zeta = 90, 69, 84, 65

$p = Open; Check 'fenetre' ($p.MainWindowHandle -ne 0); Front $p; Shot '1-liste'
Keys @zeta; Start-Sleep 2; Shot '2-recherche'
Key $enter; Shot '3-actions'; Key $enter; Start-Sleep 5
$r = New-Object int[] 4; [void][U]::GetWindowRect($p.MainWindowHandle, $r)
Check 'jeu en plein ecran' ($r[2] - $r[0] -ge $screen.Width -and $r[3] - $r[1] -ge $screen.Height)
Shot '4-jeu'; Key 116; Shot '5-etat-photo'; Start-Sleep 3
$old = "$cfg\sauvegardes\zeta"
Check 'etat sauve (F5)' (Test-Path "$old.etat")
Key 117; Key 116; Start-Sleep 3; Check 'deuxieme etat (F6)' (Test-Path "$old.etat2")
Key 118; Start-Sleep 2; Key 119; Start-Sleep 1; Shot '5-ralenti'; Key 115; Key 115; Shot '5-image-par-image'; Key 119; Start-Sleep 1; Key 120; Start-Sleep 1; Check 'capture (F9)' (Test-Path "$env:USERPROFILE\Pictures\nes-recomp\zeta *.png")
$f1 = 112; Remove-Item "$old.etat2"
Key $f1; Start-Sleep 1; Shot '6-pause'; Keys $down $down $enter; Start-Sleep 2; Shot '7-etats'; Key $esc
foreach ($k in 1..3) { Key $down }; Keys $enter $down $down $enter $down; Start-Sleep 1; Shot '7-reglages'
Key 116; Start-Sleep 2; Check 'menu ouvert (F1), le jeu attend' (!(Test-Path "$old.etat2"))
Key $f1; Start-Sleep 1; Key 116; Start-Sleep 3; Check 'menu ferme (F1), le jeu continue' (Test-Path "$old.etat2")
foreach ($k in 9, 8) { [U]::keybd_event($k,0,0,[UIntPtr]::Zero); Start-Sleep 2; Shot "8-touche-$k"; [U]::keybd_event($k,0,2,[UIntPtr]::Zero); Start-Sleep -m 300 }
Start-Sleep 5
if ([IO.File]::ReadAllBytes("$roms\zeta.nes")[6] -band 2) { Check 'pile ecrite pendant le jeu' (Test-Path "$old.sav") }
Check 'aucun fichier a moitie ecrit' (!(Test-Path "$cfg\sauvegardes\*.tmp"))
Key $f1; Key $up; Key $enter; Start-Sleep 2; Check 'partie gardee pour la reprise' (Test-Path "$old.reprise"); Check 'retour au lanceur' (!$p.HasExited); Shot '9-retour'
[void]$p.CloseMainWindow(); Check 'fermeture' ($p.WaitForExit(5000))
$t = [IO.File]::ReadAllText("$cfg\reglages.txt"); Check 'reglages gardes' ($t.Contains('recent=zeta') -and $t.Contains($roms))
Check 'aucun plantage' (!(Test-Path "$cfg\plantage.txt"))

# Eight games at once.
[IO.File]::WriteAllText("$cfg\reglages.txt", "dossier=$roms`npause=0`n") # behind other windows, the games go on
$ps = 'nova','stallar','roborun','fixers','epicki','snake','tennis','flappy' | ForEach-Object { Start-Process $exe -ArgumentList "`"$roms\$_.nes`"" -PassThru }
Start-Sleep 6; $c = $ps | ForEach-Object { $_.Refresh(); $_.TotalProcessorTime.TotalSeconds }; Start-Sleep 10
$i = 0; $alive = 0; $cpu = 0; $mem = 0
foreach ($q in $ps) { $q.Refresh(); if (!$q.HasExited) { $alive++; $cpu += $q.TotalProcessorTime.TotalSeconds - $c[$i]; $mem += $q.WorkingSet64 }; $i++ }
"HUIT jeux en meme temps: {0:n0} % d'un coeur au total, {1:n0} Mo au total" -f ($cpu * 10), ($mem / 1MB)
foreach ($q in $ps) { [void]$q.CloseMainWindow() }
Check 'huit jeux ouverts puis fermes' ($alive -eq 8 -and @($ps | Where-Object { $_.WaitForExit(8000) -and $_.ExitCode -eq 0 }).Count -eq 8)
exit $bad
