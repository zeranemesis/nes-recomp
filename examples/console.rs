//! The console as WebAssembly, to try any ROM in a sandbox (see `tests/collection.mjs`).
//! Two consoles run side by side: the interpreter, and the blocks the recompiler would generate.
#![allow(dead_code, static_mut_refs)]
#[path = "../src/main.rs"]
mod recompiler;

use nes_recomp::{load, mode, parse, repair, Block, Nes, Table, REL};
use recompiler::{explore, pieces, Piece};

struct Side { n: Box<Nes>, table: Table, miss: Vec<u8> }
static mut ROM: Vec<u8> = Vec::new();
static mut ERROR: String = String::new();
static mut SIDES: Vec<Side> = Vec::new();
/// By PRG offset, then by 8K window.
static mut CODE: Vec<[Option<Piece>; 4]> = Vec::new();
static mut NATIVE: u64 = 0;

/// Same steps as the generated source: see `generate`.
fn block(n: &mut Nes) {
    let p = unsafe { CODE[n.code_offset()][(n.pc >> 13 & 3) as usize].as_ref().unwrap() };
    'turn: loop {
        for (i, wait) in &p.code {
            n.exec(i.op, i.nx, i.arg);
            unsafe { NATIVE += 1; }
            if mode(i.op) == REL && n.pc != i.nx {
                if let Some(len) = wait { n.idle(*len); }
                if n.pc == p.pc && n.go() { continue 'turn; }
                return;
            }
            if i.op == 0x4C && i.arg == p.pc && n.go() { continue 'turn; }
        }
        if let Some(next) = p.next { n.pc = next; }
        return;
    }
}

#[no_mangle]
pub extern "C" fn rom(len: usize) -> *mut u8 { unsafe { ROM = vec![0; len]; ROM.as_mut_ptr() } }

/// Number of blocks, or -1 and a message in `error`. Explores that many pictures first, in each way of playing.
#[no_mangle]
pub extern "C" fn start(pictures: u32) -> i32 {
    unsafe {
        SIDES.clear();
        NATIVE = 0;
        // The runtime wants ROMs that live forever; each worker handles a bounded number of them.
        let rom = std::mem::take(&mut ROM).leak();
        repair(rom);
        let rom: &'static [u8] = rom;
        let r = match parse(rom) { Ok(r) => r, Err(e) => { ERROR = e; return -1; } };
        CODE = (0..r.prg.len()).map(|_| [const { None }; 4]).collect();
        let seeds: Vec<_> = if pictures == 0 { vec![] } else { (0..4).flat_map(|way| explore(rom, way, pictures)).collect() };
        let list = pieces(&r, &seeds);
        let count = list.len() as i32;
        let entries: Vec<_> = list.iter().map(|p| (p.start as u32, p.pc, block as Block)).collect();
        for p in list { let at = p.start; let w = (p.pc >> 13 & 3) as usize; CODE[at][w] = Some(p); }
        for blocks in [&[][..], &entries[..]] {
            let (n, table) = load(rom, blocks).unwrap();
            let miss = table.misses();
            SIDES.push(Side { n, table, miss });
        }
        count
    }
}

/// Device of the game, and what is done with it.
#[no_mangle]
pub extern "C" fn touch(key: u32, x: i32, y: i32, press: bool) -> u32 {
    unsafe { for s in SIDES.iter_mut() { (s.n.keys, s.n.aim, s.n.trigger) = (if key < 128 { 1 << key } else { 0 }, (x, y), press); } SIDES[0].n.device as u32 }
}
/// Runs one picture; 1 = pictures differ, 2 = sounds differ, 3 = both.
#[no_mangle]
pub extern "C" fn frame(pad: u8, both: bool) -> i32 {
    unsafe {
        for s in SIDES.iter_mut().take(1 + both as usize) { s.n.pad[0] = pad; s.n.run_frame(&s.table, &mut s.miss); }
        let (a, b) = (&SIDES[0].n, &SIDES[1].n);
        if !both { return 0; }
        (a.fb != b.fb) as i32 | ((a.pcm[..a.pcm_len] != b.pcm[..b.pcm_len]) as i32) << 1
    }
}
#[no_mangle]
pub extern "C" fn fb() -> *const u8 { unsafe { SIDES[0].n.fb.as_ptr() } }
#[no_mangle]
pub extern "C" fn pcm() -> *const i16 { unsafe { SIDES[0].n.pcm.as_ptr() } }
#[no_mangle]
pub extern "C" fn pcm_len() -> usize { unsafe { SIDES[0].n.pcm_len } }
#[no_mangle]
pub extern "C" fn pc() -> u32 { unsafe { SIDES[0].n.pc as u32 } }
/// Code met without a block: see `Table::misses`.
#[no_mangle]
pub extern "C" fn missed() -> *const u8 { unsafe { SIDES[1].miss.as_ptr() } }
/// Instructions run: in blocks, then see `Nes::steps`.
#[no_mangle]
pub extern "C" fn share(which: usize) -> f64 { unsafe { if which == 0 { NATIVE as f64 } else { SIDES[1].n.steps[which - 1] as f64 } } }
/// Reads the memory as the processor would, for investigations.
#[no_mangle]
pub extern "C" fn peek(a: u32) -> u8 { unsafe { SIDES[0].n.rd(a as u16) } }
/// A, X, Y and the flags.
#[no_mangle]
pub extern "C" fn registers() -> u32 { unsafe { let n = &SIDES[0].n; u32::from_le_bytes([n.a, n.x, n.y, n.flags()]) } }
/// The functions above look at the interpreted console: exchanges it with the native one.
#[no_mangle]
pub extern "C" fn swap() { unsafe { SIDES.swap(0, 1) } }
/// Runs the native console for one block, then the other one up to the same clock. True while they agree.
#[no_mangle]
pub extern "C" fn together() -> bool {
    unsafe {
        let [a, b] = &mut SIDES[..] else { return false };
        let (a, b) = (&mut a.n, &mut b.n);
        if !b.go() { b.service(); }
        if b.pc >= 0x8000 && b.go() && CODE.get(b.code_offset()).is_some_and(|c| c[(b.pc >> 13 & 3) as usize].as_ref().is_some_and(|p| p.pc == b.pc)) { block(b); } else { b.step(); }
        while a.cyc < b.cyc { if !a.go() { a.service(); } a.step(); }
        a.cyc == b.cyc && a.pc == b.pc
    }
}
#[no_mangle]
pub extern "C" fn timing(which: usize) -> f64 { unsafe { SIDES[0].n.timing()[which] as f64 } }
/// CPU clock.
#[no_mangle]
pub extern "C" fn clock() -> f64 { unsafe { SIDES[0].n.cyc as f64 } }
/// Runs one instruction.
#[no_mangle]
pub extern "C" fn step() -> u32 { unsafe { let n = &mut SIDES[0].n; if !n.go() { n.service(); } n.step(); n.pc as u32 } }
#[no_mangle]
pub extern "C" fn error() -> *const u8 { unsafe { ERROR.as_ptr() } }
#[no_mangle]
pub extern "C" fn error_len() -> usize { unsafe { ERROR.len() } }

fn main() {}

/// Draws a screen of the interface over the running game: 0 launcher, 1 its action box, 2 settings, 3 keys, 4 folders, 5 pause menu.
#[no_mangle]
pub extern "C" fn interface(which: u32) -> *const u8 {
    use nes_recomp::{ui::*, H, W};
    static mut OUT: Screen = [0; W * H];
    let names = unsafe { String::from_utf8_lossy(&ROM).into_owned() };
    let games = names.lines().enumerate().map(|(k, n)| Game { name: n.into(), path: n.into(), recompiled: k % 4 == 0 }).collect();
    let mut cfg = Config::default();
    cfg.favorites = names.lines().skip(2).step_by(5).map(String::from).collect();
    let out = unsafe { &mut OUT };
    let game = unsafe { &SIDES[0].n.fb };
    let press = |l: &mut Launcher, f: fn(&mut Input)| { let mut i = Input::default(); f(&mut i); l.update(&i); };
    if which == 5 {
        out.copy_from_slice(game);
        let mut p = Pause::new(true);
        p.update(&Input { down: true, ..Default::default() }, &mut cfg);
        p.draw(out, &cfg, names.lines().next().unwrap_or(""), 5);
        return out.as_ptr();
    }
    let mut l = Launcher::new(cfg, games);
    for _ in 0..3 { press(&mut l, |i| i.down = true); }
    match which {
        1 => press(&mut l, |i| i.ok = true),
        2 | 3 | 4 => press(&mut l, |i| i.menu = true),
        _ => {}
    }
    if which == 3 { press(&mut l, |i| i.up = true); press(&mut l, |i| i.ok = true); }
    if which == 4 { press(&mut l, |i| i.menu = true); }
    l.draw(out, Ok(game));
    out.as_ptr()
}
