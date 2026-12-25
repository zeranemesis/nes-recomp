//! nes-recomp: NES games turned into native code in memory, then run. No emulated processor, nothing of a game on the disk.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use std::path::Path;

/// Windows would run a program it finds unimportant on its slowest cores, or stretch its waits.
#[cfg(windows)]
fn full_speed() {
    #[link(name = "kernel32")]
    extern "system" { fn GetCurrentProcess() -> isize; fn SetProcessInformation(p: isize, what: i32, d: *const [u32; 3], size: u32) -> i32; }
    // Power throttling: version 1, speed and timers under control, both off.
    unsafe { SetProcessInformation(GetCurrentProcess(), 4, &[1, 5, 0], 12); }
}

fn main() {
    #[cfg(windows)]
    full_speed();
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    nes_recomp::with_room(|| match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--bench", rom, n] => nes_recomp::bench::run(rom, n.parse().unwrap_or(3600), None),
        ["--bench", rom, n, out] => nes_recomp::bench::run(rom, n.parse().unwrap_or(3600), Some(out)),
        ["--window", rom, ref rest @ ..] => measure(rom, rest),
        [path, ..] => play(Path::new(path)),
        [] => launch(),
    });
}
#[cfg(windows)]
fn play(rom: &Path) { nes_recomp::watch(); nes_recomp::direct(rom) }
#[cfg(windows)]
fn launch() { nes_recomp::watch(); nes_recomp::launcher(None) }
#[cfg(windows)]
fn measure(rom: &str, rest: &[&str]) {
    nes_recomp::watch();
    let number = |k: usize| rest.get(k).and_then(|n| n.parse::<u32>().ok());
    nes_recomp::measure(Path::new(rom), number(0).unwrap_or(600), number(1).map(|f| f as u8), rest.contains(&"sync"), rest.contains(&"card"), rest.contains(&"beam"), rest.contains(&"tot"))
}
#[cfg(not(windows))]
fn play(_: &Path) { launch() }
#[cfg(not(windows))]
fn measure(_: &str, _: &[&str]) { launch() }
#[cfg(not(windows))]
fn launch() { eprintln!("Hors de Windows : nes-recomp --bench jeu.nes images [image.bmp]"); }
