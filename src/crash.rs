//! What a crash leaves behind: one small text file beside the settings, which never leaves the computer by itself.
use crate::{jit::CODE, win};
use std::{ffi::c_void, fmt::Write as _, path::PathBuf, sync::{atomic::{AtomicBool, Ordering::Relaxed}, Mutex}};

type Ptr = *const c_void;
#[repr(C)]
struct Record { code: u32, flags: u32, next: Ptr, at: usize, count: u32, more: [usize; 15] }
#[repr(C)]
struct Both { record: *const Record, context: *const u8 }
#[cfg_attr(windows, link(name = "kernel32"))]
extern "system" {
    fn AddVectoredExceptionHandler(first: u32, f: extern "system" fn(*const Both) -> i32) -> Ptr;
    fn SetUnhandledExceptionFilter(f: extern "system" fn(*const Both) -> i32) -> Ptr;
    fn SetThreadStackGuarantee(size: *mut u32) -> i32;
    fn GetModuleHandleExW(how: u32, at: usize, m: *mut usize) -> i32;
    fn GetModuleFileNameW(m: usize, name: *mut u16, n: u32) -> u32;
    fn TerminateProcess(p: isize, code: u32) -> i32;
}

/// The game being played: its name, what it is made of, where its native code is, and where to read the address it is at.
struct Game { name: String, about: String, code: usize, key: usize }
static GAME: Mutex<Option<Game>> = Mutex::new(None);
static DONE: AtomicBool = AtomicBool::new(false);

pub fn path() -> PathBuf { win::config_path().with_file_name("plantage.txt") }

/// From now on, whatever ends the program is told.
pub fn watch() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| { report(&format!("ERREUR DU PROGRAMME: {p}")); usual(p); }));
    // Room to write the report when the stack is what ran out.
    unsafe { SetThreadStackGuarantee(&mut 0x10000); AddVectoredExceptionHandler(1, first); SetUnhandledExceptionFilter(last); }
}
/// The game on the screen, or none.
pub fn playing(game: Option<(&str, &crate::console::Console)>) {
    let g = game.map(|(name, c)| Game { name: name.into(), about: c.about(), code: c.table.start(), key: &raw const c.n.pc as usize });
    if let Ok(mut now) = GAME.lock() { *now = g; }
}

/// Before anybody else: Windows cannot go through the native code of a game to find who would tell. Only for what nobody will repair.
extern "system" fn first(e: *const Both) -> i32 {
    let r = unsafe { &*(*e).record };
    let ours = |m: usize| m == module(first as *const () as usize).0;
    // Reading or writing where there is nothing, unknown or forbidden instruction, division, stack.
    if matches!(r.code, 0xC000_0005 | 0xC000_0006 | 0xC000_001D | 0xC000_0094 | 0xC000_0095 | 0xC000_0096 | 0xC000_00FD) && (native(r.at).is_some() || ours(module(r.at).0)) { fault(e); }
    0
}
/// What nobody handled, wherever it was.
extern "system" fn last(e: *const Both) -> i32 { fault(e); 0 }

/// Start and name of the module that holds an address; 0 for none.
fn module(at: usize) -> (usize, String) {
    let (mut m, mut name) = (0, [0; 512]);
    // The name alone: folders may tell who the player is.
    unsafe {
        if GetModuleHandleExW(6, at, &mut m) == 0 { return (0, String::new()); }
        let n = GetModuleFileNameW(m, name.as_mut_ptr(), 512) as usize;
        (m, String::from_utf16_lossy(&name[..n]).rsplit('\\').next().unwrap_or_default().into())
    }
}
/// Distance from the start of the native code of the game.
fn native(at: usize) -> Option<usize> { let g = GAME.try_lock().ok()?; at.checked_sub(g.as_ref()?.code).filter(|&d| d < CODE) }

fn fault(e: *const Both) {
    let (r, context) = unsafe { (&*(*e).record, (*e).context) };
    let place = match (native(r.at), module(r.at)) { (Some(d), _) => format!("code natif du jeu + {d:X}"), (_, (0, _)) => format!("{:X}", r.at), (_, (m, name)) => format!("{name} + {:X}", r.at - m) };
    let mut t = format!("EXCEPTION {:08X} DANS {place}", r.code);
    if r.code == 0xC000_0005 && r.count >= 2 { let _ = write!(t, "\n{} {:X}", ["lecture de", "ecriture de"].get(r.more[0]).unwrap_or(&"execution de"), r.more[1]); }
    // CONTEXT: where each register is.
    #[cfg(target_pointer_width = "64")]
    const PLACES: [(&str, usize); 16] = [("rax", 0x78), ("rcx", 0x80), ("rdx", 0x88), ("rbx", 0x90), ("rsp", 0x98), ("rbp", 0xA0), ("rsi", 0xA8), ("rdi", 0xB0), ("r8", 0xB8), ("r9", 0xC0), ("r10", 0xC8), ("r11", 0xD0), ("r12", 0xD8), ("r13", 0xE0), ("r14", 0xE8), ("r15", 0xF0)];
    #[cfg(target_pointer_width = "32")]
    const PLACES: [(&str, usize); 8] = [("eax", 0xB0), ("ecx", 0xAC), ("edx", 0xA8), ("ebx", 0xA4), ("esp", 0xC4), ("ebp", 0xB4), ("esi", 0xA0), ("edi", 0x9C)];
    for (k, (name, at)) in PLACES.iter().enumerate() {
        let v = unsafe { (context.add(*at) as *const usize).read_unaligned() };
        let _ = write!(t, "{}{name}={v:X}", if k % 4 == 0 { "\n" } else { " " });
    }
    report(&t);
    // At once: Windows would look for a way through code it knows nothing of.
    unsafe { TerminateProcess(-1, r.code); }
}

/// The first trouble only: the others come from it.
fn report(what: &str) {
    if DONE.swap(true, Relaxed) { return; }
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut t = format!("nes-recomp {}\nheure UTC {}\n", env!("CARGO_PKG_VERSION"), date(when));
    match GAME.try_lock().as_deref() {
        // The address is in the memory of the console, which lives as long as `GAME` says.
        Ok(Some(g)) => { let _ = write!(t, "jeu {}\ncartouche {}\nadresse du jeu {:04X}\n", g.name, g.about, unsafe { (g.key as *const u16).read_volatile() }); }
        _ => t += "aucun jeu en cours\n",
    }
    let _ = win::write_whole(&path(), format!("{t}{what}\n").replace('\n', "\r\n").as_bytes());
}
fn date(s: u64) -> String {
    let (mut day, mut year) = (s / 86400, 1970);
    let leap = |y: u64| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    while day >= 365 + leap(year) as u64 { day -= 365 + leap(year) as u64; year += 1; }
    let mut month = 0;
    for n in [31, 28 + leap(year) as u64, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] { if day < n { break; } day -= n; month += 1; }
    format!("{year}-{:02}-{:02} {:02}:{:02}", month + 1, day + 1, s / 3600 % 24, s / 60 % 60)
}
/// A crash that the player has not been told of: later than the settings, which are written whenever the program ends well.
pub fn news() -> bool {
    let when = |p: PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    when(path()).is_some_and(|c| when(win::config_path()).is_none_or(|s| s < c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{asm::Asm, console::Console};

    /// Run by the test below in a program of its own, which it brings down.
    #[test]
    #[ignore]
    fn falls() {
        let Ok(how) = std::env::var("NES_RECOMP_FALL") else { return };
        std::env::set_var("APPDATA", std::env::var_os("NES_RECOMP_DIR").unwrap());
        watch();
        let mut c = Console::new(crate::console::tests::rom()).unwrap();
        c.play(false);
        c.n.pc = 0x1234;
        // An instruction that does not exist, in the middle of the code of the game.
        let at = c.table.add(|a: &mut Asm| a.buf.extend([0x90, 0x0F, 0x0B]));
        if how != "vide" { playing(Some(("Jeu d'essai", &c))); }
        fn deep(n: u64) -> u64 { let big = [n; 500]; if n == 0 { 0 } else { deep(std::hint::black_box(n + 1)) + std::hint::black_box(big)[7] } }
        match how.as_str() {
            "natif" => unsafe { std::mem::transmute::<usize, extern "C" fn()>(at)() },
            "pile" => { deep(1); }
            "panique" => panic!("rien ne va"),
            _ => unsafe { (std::hint::black_box(0x10) as *mut u8).write_volatile(1) },
        }
    }
    #[test]
    fn a_fall_is_told() {
        for (how, said) in [("natif", "EXCEPTION C000001D DANS code natif du jeu"), ("vide", "ecriture de 10"), ("pile", "EXCEPTION C00000FD"), ("panique", "rien ne va")] {
            let dir = std::env::temp_dir().join(format!("nes-recomp-fall-{how}-{}", std::process::id()));
            let end = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "crash::tests::falls", "--ignored"]).env("NES_RECOMP_FALL", how).env("NES_RECOMP_DIR", &dir).output().unwrap();
            let t = std::fs::read_to_string(dir.join("nes-recomp/plantage.txt")).unwrap_or_default();
            let _ = std::fs::remove_dir_all(&dir);
            assert!(!end.status.success() && t.contains(said) && t.contains(if how == "vide" { "aucun jeu" } else { "jeu Jeu d'essai" }), "{how}: {t}");
            if how != "vide" { assert!(t.contains("adresse du jeu 1234"), "{t}"); }
        }
        assert_eq!([0, 951_782_400, 1_798_106_038].map(date), ["1970-01-01 00:00", "2000-02-29 00:00", "2026-12-24 09:53"]);
    }
}
