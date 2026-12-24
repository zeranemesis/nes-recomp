//! nes-recomp: NES games turned into native code in memory, then run. No emulated processor, nothing of a game on the disk.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    nes_recomp::with_room(|| match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--bench", rom, n] => nes_recomp::bench::run(rom, n.parse().unwrap_or(3600), None),
        ["--bench", rom, n, out] => nes_recomp::bench::run(rom, n.parse().unwrap_or(3600), Some(out)),
        [path, ..] => play(Path::new(path)),
        [] => launch(),
    });
}
#[cfg(windows)]
fn play(rom: &Path) { nes_recomp::direct(rom) }
#[cfg(windows)]
fn launch() { nes_recomp::launcher() }
#[cfg(not(windows))]
fn play(_: &Path) { launch() }
#[cfg(not(windows))]
fn launch() { eprintln!("Hors de Windows : nes-recomp --bench jeu.nes images [image.bmp]"); }
