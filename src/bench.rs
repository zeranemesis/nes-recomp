//! Windowless run: speed, and a screenshot.
use crate::{load, repair, Nes, Table, COLORS, H, W};
use crate::filter::{Filter, Source};
use std::time::Instant;

/// Taps Start for a while, then runs right and jumps now and then.
pub(crate) fn demo_pad(f: u32) -> u8 {
    if f < 400 { if f % 60 < 5 { 8 } else { 0 } } else { 128 | if f % 50 < 20 { 1 } else { 0 } }
}
pub(crate) fn open(path: &str) -> Box<Nes> {
    let mut rom = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    repair(&mut rom);
    load(rom.leak()).unwrap_or_else(|e| panic!("{path}: {e}"))
}

pub fn run(rom: &str, frames: u32, image: Option<&str>) {
    let (mut n, mut table) = (open(rom), Table::default());
    let start = n.clone();
    let (t, mut worst, mut loud) = (Instant::now(), 0f64, 0);
    for f in 0..frames {
        n.pad[0] = demo_pad(f);
        let t = Instant::now();
        n.run_frame(&mut table);
        worst = worst.max(t.elapsed().as_secs_f64());
        loud += (n.pcm[..n.pcm_len].iter().any(|s| s.unsigned_abs() > 300)) as u32;
    }
    let hash = n.fb.iter().fold(0xcbf29ce484222325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    println!("natif: {:.0} images/s, la plus lente {:.2} ms, {} blocs, son {loud} images, image {hash:016x}", frames as f64 / t.elapsed().as_secs_f64(), worst * 1000.0, table.made);
    if let Some(p) = image { std::fs::write(p, bmp(&n.fb)).expect("image"); }

    // Same protocol as TetaNES's own benchmark: no input, 120 warm-up frames.
    let mut n = start;
    for _ in 0..120 { n.run_frame(&mut table); }
    let t = Instant::now();
    for _ in 0..frames { n.run_frame(&mut table); }
    println!("sans touche: {:.4} ms/image", t.elapsed().as_secs_f64() * 1000.0 / frames as f64);
    // The heaviest picture: every line smoothed again, then stretched to the screen.
    let (mut f, t) = (Filter::default(), Instant::now());
    let shades = [0, 1].map(|t| { let c = crate::filter::shades(&COLORS)[t]; n.fb.map(|b| c[b as usize & 63]) });
    for k in 0..60 { std::hint::black_box(f.apply(1, &Source { dots: &shades[k & 1], stride: W, sub: W, left: 1, w: 426, h: H, scale: &[(1, 1); H] }, (1920, 1080)).2); }
    println!("lissee en 1080p: {:.2} ms/image", t.elapsed().as_secs_f64() * 1000.0 / 60.0);
    // One picture ahead: the console copied, then played.
    let (mut a, t) = (n.clone(), Instant::now());
    for _ in 0..600 { a.as_mut().clone_from(&n); a.run_frame(&mut table); }
    println!("image d'avance: {:.4} ms/image", t.elapsed().as_secs_f64() * 1000.0 / 600.0);
}

fn bmp(fb: &[u8]) -> Vec<u8> {
    let start = 54 + 256u32;
    let mut o = b"BM".to_vec();
    for v in [start + fb.len() as u32, 0, start, 40, W as u32, H as u32, 1 | 8 << 16, 0, fb.len() as u32, 0, 0, 64, 0] { o.extend(v.to_le_bytes()); }
    for c in COLORS { o.extend(c.to_le_bytes()); }
    for row in fb.chunks(W).rev() { o.extend(row); }
    o
}
