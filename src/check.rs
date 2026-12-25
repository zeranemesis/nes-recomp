//! The native code against the processor written in Rust: random programs, then whole games. Only in tests.
use crate::{bench, blocks::ends, cpu::len, load, Nes, Table};

struct Dice(u64);
impl Dice { fn next(&mut self) -> u32 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 >> 20) as u32 } }

/// Everything but what only the drawing knows.
fn seen(n: &Nes) -> impl PartialEq + std::fmt::Debug + '_ { (n.pc, n.a, n.x, n.y, n.sp, n.flags(), n.cyc) }
fn same(a: &Nes, b: &Nes) -> bool { seen(a) == seen(b) && a.ram == b.ram && a.wram == b.wram && a.prg_map == b.prg_map }

/// The state, but for the next event and the limit of the blocks: they are worked out again whenever they matter.
fn body(n: &Nes) -> Vec<u8> { let mut s = n.state(); s[..12].fill(0); s[32..48].fill(0); s }

/// Random instructions, one at a time (`one`) or by whole blocks.
fn compare(one: bool, seed: u64, turns: u32) {
    let mut dice = Dice(seed);
    for turn in 0..turns {
        // Without PRG banks, with, and with interrupts tied to the lines.
        let mapper = [0, 2, 4, 1][dice.next() as usize % 4];
        let size = if mapper == 0 { 0x8000 } else { 0x10000 };
        let mut rom = vec![0u8; 16 + size];
        rom[..8].copy_from_slice(&[b'N', b'E', b'S', 0x1A, (size / 0x4000) as u8, 0, mapper << 4, 0]);
        let near = |dice: &mut Dice| match dice.next() % 8 { 0..=3 => dice.next() as u16 & 0x7FF, 4 => 0x6000 | dice.next() as u16 & 0x1FFF, 5 => 0x2000 | dice.next() as u16 & 0x3FFF, _ => dice.next() as u16 };
        let mut fill = |m: &mut [u8]| {
            let mut k = 0;
            while k + 3 < m.len() {
                let op = dice.next() as u8;
                // Jumps are rarer than in a table drawn at random.
                if ends(op) && dice.next() % 3 > 0 { continue; }
                let a = near(&mut dice);
                m[k..k + 3].copy_from_slice(&[op, a as u8, (a >> 8) as u8]);
                k += len(op) as usize;
            }
        };
        fill(&mut rom[16..]);
        let mut a = load(rom.leak()).unwrap();
        fill(&mut a.ram); fill(&mut a.wram[..0x2000]);
        (a.a, a.x, a.y, a.sp) = (dice.next() as u8, dice.next() as u8, dice.next() as u8, dice.next() as u8);
        a.pc = match dice.next() % 4 { 0 => dice.next() as u16 & 0x7FF, 1 => 0x6000 | dice.next() as u16 & 0x1FFF, _ => 0x8000 | dice.next() as u16 };
        let (mut b, mut table, mut trail) = (a.clone(), Table::default(), vec![]);
        for _ in 0..if one { 60 } else { 200 } {
            if !a.go() { a.service(); }
            let (pc, before) = (a.pc, a.cyc);
            trail.push((format!("{pc:X}"), { let mut c = a.clone(); (0..24).map(|k| format!("{:02X}", c.rd(pc.wrapping_add(k)))).collect::<Vec<_>>().join(" ") }));
            if one { table.alone(&mut a); } else { table.run(&mut a); }
            // The other one takes its interrupts by itself.
            let mut steps = 0;
            while b.cyc < a.cyc || steps == 0 { if !b.go() { b.service(); } b.step(); steps += 1; }
            if a.cyc == before { break; }
            // Blocks stop just before an event; the other one is then already served.
            if a.frame != b.frame { break; }
            assert!(same(&a, &b), "graine {seed}, tour {turn}, mapper {mapper}, {}\n natif  {:X?}\n simple {:X?}\n ram {:?} wram {:?}\n {:?}, irq {:?}", if one { "pas" } else { "blocs" }, seen(&a), seen(&b),
                a.ram.iter().zip(&b.ram).position(|(a, b)| a != b), a.wram.iter().zip(&b.wram).position(|(a, b)| a != b), &trail[trail.len().saturating_sub(2)..], (a.timing(), b.timing()));
        }
    }
}
#[test]
fn one_by_one() { std::thread::scope(|s| for k in 1..5u64 { s.spawn(move || crate::with_room(|| compare(true, k.wrapping_mul(0x9E37_79B9_7F4A_7C15), 1500))); }); }
#[test]
fn by_blocks() { std::thread::scope(|s| for k in 5..9u64 { s.spawn(move || crate::with_room(|| compare(false, k.wrapping_mul(0x9E37_79B9_7F4A_7C15), if cfg!(debug_assertions) { 300 } else { 1500 }))); }); }

/// Every `.nes` file under the folder NES_GAMES, NES_FRAMES pictures each: same pictures, same sounds, same state.
#[test]
#[ignore = "needs NES_GAMES"]
fn games() {
    fn list(d: &std::path::Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(d).expect("NES_GAMES").flatten() {
            let p = e.path();
            if p.is_dir() { list(&p, out); } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("nes")) { out.push(p.to_string_lossy().into_owned()); }
        }
    }
    let mut all = vec![];
    list(std::env::var("NES_GAMES").expect("NES_GAMES").as_ref(), &mut all);
    all.sort();
    let frames = std::env::var("NES_FRAMES").ok().and_then(|f| f.parse().ok()).unwrap_or(1200);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let bad = std::sync::Mutex::new(vec![]);
    std::thread::scope(|s| for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get()) {
        s.spawn(|| crate::with_room(|| while let Some(g) = all.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            let mut rom = std::fs::read(g).unwrap();
            crate::repair(&mut rom);
            let Ok(mut a) = load(rom.leak()) else { println!("REFUSE {g}"); continue };
            let (mut b, mut table) = (a.clone(), Table::default());
            for f in 0..frames {
                let pad = bench::demo_pad(f);
                (a.pad[0], b.pad[0]) = (pad, pad);
                a.run_frame(&mut table);
                b.frame_with(|n| n.step());
                if a.fb != b.fb || a.pcm[..a.pcm_len] != b.pcm[..b.pcm_len] || body(&a) != body(&b) {
                    let (x, y) = (body(&a), body(&b));
                    println!("DIFFERENT {g}, image {f}, dessin {}, son {}, etat {:?}: natif {:X?}, simple {:X?}", a.fb != b.fb, a.pcm != b.pcm, (0..x.len()).filter(|&k| x[k] != y[k]).take(6).collect::<Vec<_>>(), seen(&a), seen(&b));
                    bad.lock().unwrap().push(g.clone());
                    break;
                }
            }
        }));
    });
    println!("{} jeux compares", all.len());
    assert!(bad.lock().unwrap().is_empty());
}
