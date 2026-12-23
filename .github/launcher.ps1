# Drives the real launcher with the keyboard: search, recompiled game, pause, game without recompilation, recompilation.
param($exe, $roms, $games, $out)
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type 'using System; using System.Runtime.InteropServices; public class U { [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h,int x,int y,int w,int g,bool r); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32.dll")] public static extern void keybd_event(byte k,byte s,uint f,UIntPtr e); }'
$cfg = "$env:APPDATA\nes-recomp"; New-Item -ItemType Directory -Force $cfg | Out-Null
[IO.File]::WriteAllText("$cfg\reglages.txt", "dossier=$roms`n")
$bad = 0
New-Item -ItemType Directory -Force "$cfg\triches" | Out-Null; [IO.File]::WriteAllText("$cfg\triches\zeta.txt", "# essai`n07F0:00`n")
function Key($k) { [U]::keybd_event($k,0,0,[UIntPtr]::Zero); Start-Sleep -m 60; [U]::keybd_event($k,0,2,[UIntPtr]::Zero); Start-Sleep -m 160 }
function Shot($name) { $b = New-Object Drawing.Bitmap 976, 579; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $b.Save("$out-$name.png") }
function Check($what, $ok) { "LANCEUR ${what}: $(if ($ok) { 'ok' } else { $script:bad++; 'ECHEC' })" }
function Child { Get-Process nes-nova -ErrorAction SilentlyContinue }
$p = Start-Process $exe -PassThru; Start-Sleep 3
foreach ($i in 1..20) { $p.Refresh(); $h = $p.MainWindowHandle; if ($h -ne 0) { break }; Start-Sleep -m 500 }
Check 'fenetre' ($h -ne 0)
[void][U]::MoveWindow($h, 0, 0, 976, 579, $true); [void][U]::SetForegroundWindow($h); Start-Sleep 2; Shot '1-liste'
foreach ($k in 78,79,86,65) { Key $k }; Start-Sleep 2; Shot '2-recherche'
Key 13; Shot '3-actions'; Key 13; Start-Sleep 3
$c = Child; Check 'jeu recompile lance' ($null -ne $c)
if ($c) { [void][U]::MoveWindow($c.MainWindowHandle, 0, 0, 976, 579, $true); [void][U]::SetForegroundWindow($c.MainWindowHandle); Start-Sleep 2 }
Key 27; Start-Sleep 1; Shot '4-pause'; Key 38; Key 13; Start-Sleep 2
Check 'jeu quitte par le menu' ($null -eq (Child))
[void][U]::SetForegroundWindow($h); Start-Sleep 1; Key 27 # clears the search
foreach ($k in 90,69,84,65) { Key $k }; Key 13; Key 13; Start-Sleep 3; Shot '5-sans-recompilation'
Key 118; Shot '5a-aucun-etat'; Key 116; Start-Sleep 1; Shot '5b-etat-sauve'
Key 120; Start-Sleep 1; Shot '5b2-capture'; Check 'capture (F9)' (Test-Path "$env:USERPROFILE\Pictures\nes-recomp\zeta *.png")
Check 'etat sauve (F5)' (Test-Path "$cfg\sauvegardes\zeta.etat")
Key 117; Key 116; Start-Sleep 1; Check 'deuxieme etat (F6)' (Test-Path "$cfg\sauvegardes\zeta.etat2")
# The states: in the middle of a slide, playing on, then saved in the third one.
Key 27; Key 40; Key 13; Key 37; Key 39; Start-Sleep 1; Shot '5b3-etats'; Key 39; Shot '5b3-etats-glisse'; Start-Sleep 1; Key 13; Shot '5b3-etats-sauve'; Start-Sleep 2
Check 'troisieme etat (menu)' (Test-Path "$cfg\sauvegardes\zeta.etat3")
Key 27; Key 40; Key 40; Key 13; Start-Sleep 1; Key 13; Shot '5b3-etats-charge'; Start-Sleep 2
Key 116; Shot '5b3-photo'; Start-Sleep 2; Key 118; Shot '5b3-iris'; Start-Sleep 1
Key 27; Key 40
# Settings of this game only: the last line, then the colours.
Key 40; Key 40; Key 40; Key 13; Key 38; Key 13; foreach ($i in 1..5) { Key 40 }; Key 39; Shot '5b4-reglages-a-part'; Key 27; Key 27; Start-Sleep 1
$t = [IO.File]::ReadAllText("$cfg\reglages.txt"); $own = "$cfg\jeux\zeta.txt"
Check 'reglages a part' ((Test-Path $own) -and [IO.File]::ReadAllText($own).Contains('palette=1') -and $t.Contains('palette=0'))
$other = Start-Process notepad -PassThru; Start-Sleep 3; [void][U]::SetForegroundWindow($other.MainWindowHandle); Start-Sleep 1; Stop-Process $other.Id; Start-Sleep 1
[void][U]::SetForegroundWindow($h); Start-Sleep 1; Shot '5b5-pause-seule'; Key 27
Start-Sleep 5
if ([IO.File]::ReadAllBytes("$roms\zeta.nes")[6] -band 2) { Check 'pile ecrite pendant le jeu' (Test-Path "$cfg\sauvegardes\zeta.sav") }
foreach ($k in 9, 8) { [U]::keybd_event($k,0,0,[UIntPtr]::Zero); Start-Sleep 2; Shot "5c-touche-$k"; [U]::keybd_event($k,0,2,[UIntPtr]::Zero); Start-Sleep -m 200 }
Key 118; Shot '5d-etat-charge'
Check 'aucun fichier a moitie ecrit' (!(Test-Path "$cfg\sauvegardes\*.tmp"))
Key 27; Key 38; Key 13; Start-Sleep 1
Check 'retour au lanceur' (!$p.HasExited)
if ([IO.File]::ReadAllBytes("$roms\zeta.nes")[6] -band 2) { Check 'sauvegarde' (Test-Path "$cfg\sauvegardes\zeta.sav") } else { 'LANCEUR sauvegarde: ce jeu n''a pas de pile' }
Start-Sleep 1; Key 13; Shot '5e-actions'; Key 40; Key 13; Start-Sleep 2; Shot '5f-reprise'
Key 27; Key 38; Key 13; Start-Sleep 2
Key 13; Key 40; Key 40; Key 13; Start-Sleep 1; Shot '6-recompilation'
foreach ($i in 1..60) { if (Test-Path "$games\target\release\nes-zeta.exe") { break }; Start-Sleep 2 }
Start-Sleep 3; Shot '7-recompile'
Check 'recompilation depuis le lanceur' (Test-Path "$games\target\release\nes-zeta.exe")
[void][U]::SetForegroundWindow($h); Key 13; Key 40; Key 13; Start-Sleep 3
$z = Get-Process nes-zeta -ErrorAction SilentlyContinue; Check 'reprise du jeu recompile' ($null -ne $z)
if ($z) { [void][U]::MoveWindow($z.MainWindowHandle, 0, 0, 976, 579, $true); [void][U]::SetForegroundWindow($z.MainWindowHandle); Start-Sleep 1; Shot '8-reprise-recompile'; [void]$z.CloseMainWindow(); [void]$z.WaitForExit(5000); Start-Sleep 1 }
# The site is only asked what it has: nothing is downloaded.
[void][U]::SetForegroundWindow($h); Start-Sleep 1; Key 27; foreach ($k in 83,85,80,69,82) { Key $k }; Key 13; Shot '9-actions'; Key 40; Key 40; Key 40; Key 13; Start-Sleep 8; Shot '9a-mods'; Key 13; Start-Sleep 8; Shot '9b-fiche'; Key 27; Key 27
Key 13; foreach ($i in 1..4) { Key 40 }; Key 13; Start-Sleep 1; Shot '9b2-disque'; Key 27
Key 9; Shot '9c-reglages'; foreach ($i in 1..11) { Key 40 }; Key 13; Shot '9d-manette'; Key 27; Key 27
[void]$p.CloseMainWindow(); Check 'fermeture' ($p.WaitForExit(5000))
$t = [IO.File]::ReadAllText("$cfg\reglages.txt"); Check 'reglages gardes' ($t.Contains('recent=zeta') -and $t.Contains($roms))
# Two players: the recompiled game in one launcher, the same game without recompilation in the other.
function Front($h, $x) { [void][U]::MoveWindow($h, $x, 0, 488, 579, $true); [void][U]::SetForegroundWindow($h); Start-Sleep 1 }
function Search($h, $x, $keys) { Front $h $x; foreach ($k in $keys) { Key $k }; Key 13; Key 38; Key 38; Key 13 }
$two = foreach ($i in 1, 2) { Start-Process $exe -PassThru; Start-Sleep 4 }
$two | ForEach-Object { $_.Refresh() }; $a, $b = $two | ForEach-Object { $_.MainWindowHandle }
Search $b 488 (83,85,80,69,82); Key 40; Key 13; Start-Sleep 5; Shot '10a-internet'; Key 27
Key 13; Key 38; Key 38; Key 13; Key 13; Start-Sleep 1; Shot '10b-local'
Search $a 0 (78,79,86,65); Key 13; Start-Sleep 5
$c = Child; Check 'deux joueurs se trouvent' ($null -ne $c)
if ($c) {
    Front $c.MainWindowHandle 0; Shot '10c-a-deux'
    # The one who waited is the first player. Only that window has the keyboard: the other must follow.
    Front $b 488
    foreach ($n in 'd', 'e', 'f') { [U]::keybd_event(13,0,0,[UIntPtr]::Zero); Start-Sleep -m 150; [U]::keybd_event(13,0,2,[UIntPtr]::Zero); Start-Sleep 3; Shot "10$n-start" }
    [U]::keybd_event(88,0,0,[UIntPtr]::Zero); Start-Sleep -m 150; [U]::keybd_event(88,0,2,[UIntPtr]::Zero); Start-Sleep 5; Shot '10f2-niveau'
    [U]::keybd_event(39,0,0,[UIntPtr]::Zero); Start-Sleep 2; Shot '10f3-marche'; [U]::keybd_event(39,0,2,[UIntPtr]::Zero); Start-Sleep 1; Shot '10f4-arret'
    [void]$c.CloseMainWindow(); [void]$c.WaitForExit(5000); Start-Sleep -m 500; Shot '10g-parti'
}
$two | ForEach-Object { if (!$_.HasExited) { [void]$_.CloseMainWindow() }; Check 'fermeture a deux' ($_.WaitForExit(5000)) }
exit $bad
