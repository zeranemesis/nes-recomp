//! The console as WebAssembly, to try any ROM in a sandbox (see `tests/collection.mjs`).
//! Two consoles run side by side: the interpreter, and the blocks the recompiler would generate.
#![allow(dead_code, static_mut_refs)]
#[path = "../src/main.rs"]
mod recompiler;

use nes_recomp::{len, load, missed as places, mode, parse, place, repair, Block, Loose, Misses, Nes, Table, REL};
use recompiler::{explore, generate, pieces, Piece};

struct Side { n: Box<Nes>, table: Table, miss: Misses }
static mut ROM: Vec<u8> = Vec::new();
static mut ERROR: String = String::new();
static mut SIDES: Vec<Side> = Vec::new();
/// By PRG offset.
static mut CODE: Vec<Option<Piece>> = Vec::new();
/// Blocks in RAM, by `place`.
static mut LOOSE: Vec<Vec<Piece>> = Vec::new();
static mut SOURCE: String = String::new();
static mut NATIVE: u64 = 0;

/// Same steps as the generated source: see `generate`.
fn block(n: &mut Nes) {
    let p = unsafe {
        let off = n.code_offset();
        if off < CODE.len() { CODE[off].as_ref() } else { LOOSE[off - CODE.len()].iter().find(|p| n.same(p.pc, &p.bytes, &p.fixed)) }
    };
    let Some(p) = p else { return };
    // Its bank may run at another address.
    let (home, moved) = (n.pc, n.pc.wrapping_sub(p.pc));
    'turn: loop {
        for (i, wait) in &p.code {
            let moving = p.moving(i);
            let (at, nx) = (i.pc.wrapping_add(moved).wrapping_add(1), i.nx.wrapping_add(moved));
            let arg = if !moving { i.arg } else if len(i.op) == 2 { n.rd8(at) } else { n.rd16(at) };
            n.exec(i.op, nx, arg);
            unsafe { NATIVE += 1; }
            if mode(i.op) == REL && n.pc != nx {
                if let Some(len) = wait { n.idle(*len); }
                if n.pc == home && n.go() { continue 'turn; }
                return;
            }
            if i.op == 0x4C && n.pc == home && !moving && n.go() { continue 'turn; }
        }
        if let Some(next) = p.next { n.pc = next.wrapping_add(moved); }
        return;
    }
}

/// By PRG offset: the instructions of the blocks, with their operands but for those astride two banks.
/// By `place`: the last block in RAM that covers it.
static mut OWNER: Vec<usize> = Vec::new();
static mut INSIDE: Vec<Option<(u8, Option<u16>)>> = Vec::new();
fn one(n: &mut Nes) -> u16 {
    let off = n.code_offset();
    let found = unsafe {
        if off < INSIDE.len() { INSIDE[off] } else {
            LOOSE[OWNER[off - INSIDE.len()]].iter().find_map(|p| if n.same(p.pc, &p.bytes, &p.fixed) { p.code.iter().find(|c| c.0.pc == n.pc).map(|(i, _)| (i.op, (!p.moving(i)).then_some(i.arg))) } else { None })
        }
    };
    let Some((op, arg)) = found else { return n.other() };
    unsafe { NATIVE += 1; }
    let (at, nx) = (n.pc.wrapping_add(1), n.pc.wrapping_add(len(op)));
    let arg = arg.unwrap_or_else(|| if len(op) == 2 { n.rd8(at) } else { n.rd16(at) });
    n.pc = nx;
    n.exec(op, nx, arg);
    n.after(op, nx)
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
        CODE = (0..r.prg.len()).map(|_| None).collect();
        LOOSE = (0..0x2800).map(|_| vec![]).collect();
        let (mut seeds, mut seen, mut ran) = (vec![], Loose::new(), std::collections::BTreeSet::new());
        for way in 0..if pictures == 0 { 0 } else { 4 } {
            let met = explore(rom, way, pictures);
            seeds.extend(places(&met.rom));
            ran.extend(met.rom.iter().enumerate().filter(|m| m.1 & nes_recomp::RAN != 0).map(|m| m.0));
            seen.extend(met.ram);
        }
        SOURCE = generate(&r, "jeu", &seeds, &seen, &ran).0;
        let list = pieces(&r, &seeds, &seen);
        let count = list.len() as i32;
        let entries: Vec<_> = list.iter().map(|p| (p.start as u32, if p.pc >= 0x8000 { p.time } else { list.iter().filter(|q| q.pc == p.pc).map(|q| q.time).fold(p.time, u8::max) }, block as Block, if p.pc < 0x8000 { list.iter().filter(|q| q.pc == p.pc).map(|q| q.bytes.len() as u8).max().unwrap() } else { p.code.iter().map(|(i, _)| nes_recomp::len(i.op) as u8).sum() }, one as nes_recomp::One)).collect();
        INSIDE = vec![None; r.prg.len()];
        for p in list.iter().filter(|p| p.pc >= 0x8000) { for (i, _) in &p.code { INSIDE[p.start + (i.pc - p.pc) as usize] = Some((i.op, (!p.moving(i)).then_some(i.arg))); } }
        OWNER = vec![0; 0x2800];
        for p in list.iter().filter(|p| p.pc < 0x8000) {
            let long = list.iter().filter(|q| q.pc == p.pc).map(|q| q.bytes.len()).max().unwrap();
            for k in 0..long { if let Some(o) = OWNER.get_mut(place(p.pc) + k) { *o = place(p.pc); } }
        }
        for p in list {
            if p.pc < 0x8000 { LOOSE[place(p.pc)].push(p); continue; }
            let at = p.start; CODE[at] = Some(p);
        }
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
    unsafe { for s in SIDES.iter_mut() { (s.n.keys, s.n.aim, s.n.trigger) = (match key { 0..128 => 1 << key, 256.. => key as u128 >> 8, _ => 0 }, (x, y), press); } SIDES[0].n.device as u32 }
}
/// A bar code of `digits` figures goes through the reader.
#[no_mangle]
pub extern "C" fn swipe(code: f64, digits: usize) -> bool { unsafe { let t = format!("{code:0digits$}"); SIDES.iter_mut().all(|s| s.n.swipe(&t)) } }
/// Empty lines added to each picture.
#[no_mangle]
pub extern "C" fn boost(lines: u32) { unsafe { for s in SIDES.iter_mut() { s.n.boost = lines as u64; } } }
/// The picture through a filter (3 = the texture pack), 16:9 and `high` pixels tall: address, width and height.
#[no_mangle]
pub extern "C" fn filter(kind: u8, high: usize) -> *const usize {
    unsafe {
        let n = &SIDES[0].n;
        let (f, to) = (FILTER.get_or_insert_with(Default::default), (high * 16 / 9, high));
        let p = if kind == 3 { f.textures(n, 426, to).expect("pack") } else { f.apply(kind, &n.fb, &n.tint, 426, to) };
        SHOWN = [p.dots.as_ptr() as usize, p.w, p.h];
        SHOWN.as_ptr()
    }
}
/// A file of the pack: its name, a zero, its contents. An empty one: the pack is complete; false if it is refused.
#[no_mangle]
pub extern "C" fn pack(len: usize) -> bool {
    unsafe {
        if len > 0 { FILES.push(std::mem::take(&mut ROM)); return true; }
        let files = std::mem::take(&mut FILES);
        let find = |name: &str| files.iter().find_map(|f| f.strip_prefix(name.as_bytes())?.strip_prefix(&[0]).map(<[u8]>::to_vec));
        match nes_recomp::pack::Pack::read(find) {
            Ok(p) => { FILTER.get_or_insert_with(Default::default).pack = Some(p); true }
            Err(why) => { ERROR = why; false }
        }
    }
}
static mut FILES: Vec<Vec<u8>> = vec![];
static mut FILTER: Option<nes_recomp::filter::Filter> = None;
static mut SHOWN: [usize; 3] = [0; 3];
static mut SCOUT: Option<nes_recomp::scout::Scout> = None;
/// The first console finds the scenery of its sides in advance.
#[no_mangle]
pub extern "C" fn scout() { unsafe { SCOUT = Some(Default::default()); } }
/// Runs one picture; 1 = pictures differ, 2 = sounds differ, 3 = both.
#[no_mangle]
pub extern "C" fn frame(pads: u32, both: bool) -> i32 {
    unsafe {
        SIDES[0].n.note_lines(FILTER.as_mut().and_then(|f| f.pack.as_mut()).map(|p| &mut *p.lines));
        for s in SIDES.iter_mut().take(1 + both as usize) { (s.n.pad[0], s.n.pad[1]) = (pads as u8, (pads >> 8) as u8); s.n.run_frame(&s.table, &mut s.miss); }
        if let Some(k) = &mut SCOUT { let s = &mut SIDES[0]; k.step(&mut s.n, &s.table, &mut s.miss, |_| (), || true); }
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
pub extern "C" fn missed() -> *const u8 { unsafe { SIDES[1].miss.rom.as_ptr() } }
/// Instructions run: in blocks, then see `Nes::steps`.
#[no_mangle]
pub extern "C" fn share(which: usize) -> f64 { unsafe { if which == 0 { NATIVE as f64 } else { SIDES[1].n.steps[which - 1] as f64 } } }
static mut PAST: Option<nes_recomp::state::Rewind> = None;
static mut STATE: Vec<u8> = vec![];
/// 0 saves the interpreted console, 1 puts that state in both, 2 notes it for going back, 3 goes back, 4 forgets. Size of the state, or -1.
#[no_mangle]
pub extern "C" fn state(what: u32) -> i32 {
    unsafe {
        let past = PAST.get_or_insert_with(Default::default);
        match what {
            0 => STATE = SIDES[0].n.state(),
            1 => for s in SIDES.iter_mut() { if let Err(e) = s.n.restore(&STATE) { ERROR = e.into(); return -1; } },
            2 => past.push(&SIDES[0].n),
            3 => past.back(&mut SIDES[0].n),
            _ => *past = Default::default(),
        }
        STATE.len() as i32
    }
}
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
        let before = b.cyc;
        let off = b.code_offset();
        if b.go() && (CODE.get(off).is_some_and(|c| c.is_some()) || (CODE.len()..CODE.len() + LOOSE.len()).contains(&off)) { block(b); }
        if b.cyc == before { b.step(); }
        while a.cyc < b.cyc { if !a.go() { a.service(); } a.step(); }
        a.cyc == b.cyc && a.pc == b.pc
    }
}
/// First byte of their states that differs, from that one on, or -1: finer than pictures and sounds.
#[no_mangle]
pub extern "C" fn differ(from: usize) -> i32 {
    unsafe {
        for s in SIDES.iter_mut() { s.n.steps = [0; 3]; }
        let (a, b) = (SIDES[0].n.state(), SIDES[1].n.state());
        let from = from.max(12);
        a.iter().zip(&b).skip(from).position(|(a, b)| a != b).map_or(-1, |k| (k + from) as i32)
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
/// Rust source of the game.
#[no_mangle]
pub extern "C" fn source() -> *const u8 { unsafe { SOURCE.as_ptr() } }
#[no_mangle]
pub extern "C" fn source_len() -> usize { unsafe { SOURCE.len() } }
#[no_mangle]
pub extern "C" fn error() -> *const u8 { unsafe { ERROR.as_ptr() } }
#[no_mangle]
pub extern "C" fn error_len() -> usize { unsafe { ERROR.len() } }

/// Two players through a bad network (see `air`), one native and one interpreted, for that many pictures.
/// Result: pictures played for good, comparisons, pictures played again, most of them at once, waits; negative first if anything differs.
#[cfg(target_arch = "wasm32")]
#[no_mangle]
pub extern "C" fn online(pictures: u32, lost: u32, late: u32, more: u32) -> *const i32 {
    use nes_recomp::{air, net::{Link, Peer, Turn, CHECK}};
    static mut OUT: [i32; 5] = [0; 5];
    unsafe {
        air::clear([lost, late, more]);
        let start = SIDES[0].n.clone();
        let game = start.game();
        let mut links: Vec<Link> = (0..2).map(|k| Link::open(Peer { port: 1 + k as u16, addr: ([127, 0, 0, 1], 2 - k as u16).into(), me: k, id: k as u64, other: 1 - k as u64 }, game).unwrap()).collect();
        let (mut games, mut shown, mut held) = ([start.clone(), start.clone()], start.clone(), [0u8; 2]);
        OUT = [0; 5];
        for t in 0..pictures {
            air::NOW = t;
            for k in 0..2 {
                // The second one starts later, then both press anything, Start above all at the beginning.
                if k == 1 && t < 40 { continue; }
                if t % 9 == 0 { held[k] = match air::chance(if t < pictures / 3 { 3 } else { 12 }) { 0 => 8, _ => 1 << [0, 1, 4, 5, 6, 7, 7, 0][air::chance(8) as usize] }; }
                let s = &mut SIDES[1 - k];
                match links[k].turn(held[k]) {
                    Turn::Go => {
                        links[k].settle(&mut games[k], |n| n.run_frame(&s.table, &mut s.miss));
                        shown.clone_from(&games[k]);
                        let g = links[k].guesses();
                        OUT[2] += g.len() as i32; OUT[3] = OUT[3].max(g.len() as i32);
                        for p in g { shown.pad = p; shown.run_frame(&s.table, &mut s.miss); }
                    }
                    Turn::Wait => OUT[4] += 1,
                    Turn::Gone => { OUT[0] = -1; return OUT.as_ptr(); }
                    Turn::Apart => { OUT[0] = -2; return OUT.as_ptr(); }
                }
            }
        }
        // The same buttons in one go must lead to the same place.
        let ((a, x), (b, y)) = (links[0].story(), links[1].story());
        let same = a.len().min(b.len());
        let (mut n, s) = (start, &mut SIDES[0]);
        for (k, p) in a[..same].iter().enumerate() {
            n.pad = *p; n.run_frame(&s.table, &mut s.miss);
            if (k + 1) % CHECK == 0 { let at = k / CHECK; OUT[1] += 1; if [x[at], y[at]] != [n.digest(); 2] { OUT[0] = -3; return OUT.as_ptr(); } }
        }
        OUT[0] = if a[..same] == b[..same] { same as i32 } else { -4 };
        OUT.as_ptr()
    }
}

fn main() {}

/// Draws a screen of the interface over the running game: 0 launcher, 1 its action box, 2 settings, 3 keys, 4 folders, 5 pause menu.
#[no_mangle]
pub extern "C" fn interface(which: u32) -> *const u8 {
    use nes_recomp::{ui::*, H, W};
    static mut OUT: Screen = [0; W * H];
    let names = unsafe { String::from_utf8_lossy(&ROM).into_owned() };
    let games = names.lines().enumerate().map(|(k, n)| Game { name: n.into(), path: n.into(), recompiled: k % 4 == 0, old: k == 0, state: k == 3, pack: k == 3 }).collect();
    let mut cfg = Config::default();
    cfg.favorites = names.lines().skip(2).step_by(5).map(String::from).collect();
    let out = unsafe { &mut OUT };
    let game = unsafe { &SIDES[0].n.fb };
    let press = |l: &mut Launcher, f: fn(&mut Input)| { let mut i = Input::default(); f(&mut i); l.update(&i); };
    if which == 5 {
        out.copy_from_slice(game);
        let mut p = Pause::new(true, 0);
        p.update(&Input { down: true, ..Default::default() }, &mut cfg);
        p.draw(out, &cfg, names.lines().next().unwrap_or(""), 5);
        return out.as_ptr();
    }
    // A page of the site given instead of the names: the mod, the choice of a file, the disk, before removing a pack.
    if (7..=10).contains(&which) {
        use nes_recomp::mods::{sheet, Disk, Found, Json, Page};
        let mut l = Launcher::new(cfg, vec![Game { name: "Super Mario Bros. 2 (USA)".into(), path: "smb2".into(), ..Default::default() }]);
        press(&mut l, |i| i.ok = true);
        for _ in 0..if which < 9 { 3 } else { 4 } { press(&mut l, |i| i.down = true); }
        press(&mut l, |i| i.ok = true);
        let rom = std::path::Path::new("smb2");
        if which < 9 {
            l.found(rom, Ok(Found::Mods(vec![("un mod".into(), 1)])));
            press(&mut l, |i| i.ok = true);
            let files = vec![("goomba_paratroopa_in_mario_bros_2.zip".into(), 1, 292141), ("grand.zip".into(), 2, 45_000_000)];
            l.found(rom, Ok(Found::Page(Box::new(Page { files: files[..which as usize - 6].to_vec(), free: Some(75 << 30), ..sheet(&Json::read(&names).unwrap_or(Json::Other)) }))));
            if which == 8 { press(&mut l, |i| i.ok = true); }
        } else {
            l.found(rom, Ok(Found::Disk(Disk { packs: vec![("Zelda II - The Adventure of Link (USA)".into(), 157_000_000), ("Super Mario Bros. 2 (USA)".into(), 300_000)], free: Some(75 << 30) })));
            if which == 10 { press(&mut l, |i| i.ok = true); }
        }
        l.draw(out, Ok(game));
        return out.as_ptr();
    }
    let mut l = Launcher::new(cfg, games);
    for _ in 0..3 { press(&mut l, |i| i.down = true); }
    match which {
        1 => press(&mut l, |i| i.ok = true),
        2 | 3 | 4 => press(&mut l, |i| i.menu = true),
        _ => {}
    }
    if which == 6 { press(&mut l, |i| i.menu = true); }
    if which == 3 { press(&mut l, |i| i.up = true); }
    if which == 3 || which == 6 { press(&mut l, |i| i.up = true); press(&mut l, |i| i.ok = true); }
    if which == 4 { press(&mut l, |i| i.menu = true); }
    l.draw(out, Ok(game));
    out.as_ptr()
}
