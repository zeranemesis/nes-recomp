//! Windowless run: speed with and without the recompiled blocks, and a screenshot.
use crate::{load, missed, Entry, COLORS, H, W};
use std::time::Instant;

/// Taps Start for a while, then runs right and jumps now and then.
fn demo_pad(f: u32) -> u8 {
    if f < 400 { if f % 60 < 5 { 8 } else { 0 } } else { 128 | if f % 50 < 20 { 1 } else { 0 } }
}

pub fn run(rom: &'static [u8], blocks: &[Entry], frames: u32, image: Option<&str>) {

    for (k, (name, blocks)) in [("recompile", blocks), ("interprete", &[][..])].into_iter().enumerate() {
        let (mut n, table) = load(rom, blocks).expect("ROM");
        let mut miss = table.misses();
        let t = Instant::now();
        let mut loud = 0;
        for f in 0..frames {
            n.pad[0] = demo_pad(f);
            n.run_frame(&table, &mut miss);
            loud += (n.pcm[..n.pcm_len].iter().any(|s| s.unsigned_abs() > 300)) as u32;
        }
        let fps = frames as f64 / t.elapsed().as_secs_f64();
        let hash = n.fb.iter().fold(0xcbf29ce484222325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3));
        println!("{name}: {fps:.0} images/s, {} entrees sans bloc, son {loud} images, image {:016x}", missed(&miss.rom).count() + miss.ram.len(), hash);
        if let (0, Some(p)) = (k, image) { std::fs::write(p, bmp(&n.fb)).expect("image"); }
    }
    // Side by side, every picture and sound must match.
    let ((mut a, table), (mut b, none)) = (load(rom, blocks).expect("ROM"), load(rom, &[]).expect("ROM"));
    let mut miss = table.misses();
    let (mut images, mut sounds) = (0, 0);
    for f in 0..frames {
        a.pad[0] = demo_pad(f);
        b.pad[0] = a.pad[0];
        a.run_frame(&table, &mut miss);
        b.run_frame(&none, &mut miss);
        images += (a.fb == b.fb) as u32;
        sounds += (a.pcm[..a.pcm_len] == b.pcm[..b.pcm_len]) as u32;
    }
    println!("identiques: {images} images et {sounds} sons sur {frames}");
    if images != frames || sounds != frames { std::process::exit(1); }

    // Same protocol as TetaNES's own benchmark: no input, 120 warm-up frames.
    let (mut n, table) = load(rom, blocks).expect("ROM");
    let mut miss = table.misses();
    for _ in 0..120 { n.run_frame(&table, &mut miss); }
    let t = Instant::now();
    for _ in 0..frames { n.run_frame(&table, &mut miss); }
    println!("sans touche: {:.4} ms/image", t.elapsed().as_secs_f64() * 1000.0 / frames as f64);
    // The heaviest picture: every line smoothed again, then stretched to the screen.
    let (mut f, t) = (crate::filter::Filter::default(), Instant::now());
    for k in 0..60 { std::hint::black_box(f.apply(1, &n.fb, &[k & 1; H], 426, (1920, 1080)).dots); }
    println!("lissee en 1080p: {:.2} ms/image", t.elapsed().as_secs_f64() * 1000.0 / 60.0);
    // One picture ahead: the console copied, then played.
    let (mut a, t) = (n.clone(), Instant::now());
    for _ in 0..600 { a.as_mut().clone_from(&n); a.run_frame(&table, &mut miss); }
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
