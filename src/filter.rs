//! From colour numbers to the picture shown: raw pixels, smooth edges (xBR), or the lines of a tube television.
use crate::{COLORS, H, W};

pub const NAMES: [&str; 3] = ["PIXELS NETS", "LISSE (XBR)", "TELE CATHODIQUE"];
const SMOOTH: u8 = 1;
const TUBE: u8 = 2;

/// Colours for each emphasis: red, green, blue; the others get darker. The last two columns are never affected.
fn tinted(tint: usize, c: usize) -> u32 {
    let v = COLORS[c];
    if tint == 0 || c & 15 > 13 { return v; }
    [16, 8, 0].iter().enumerate().fold(0, |s, (i, &at)| {
        let part = v >> at & 255;
        s | if tint & !(1 << i) != 0 { part * 208 >> 8 } else { part } << at
    })
}

/// `n` 256ths of `b` in `a`.
const fn blend(a: u32, b: u32, n: u32) -> u32 {
    let (m, k) = (0xFF00FF, 256 - n);
    ((a & m) * k + (b & m) * n >> 8) & m | ((a >> 8 & m) * k + (b >> 8 & m) * n) & !m & 0xFFFFFF
}

/// The corner studied is the bottom right one; the others come from quarter turns.
const fn turned(mut x: i32, mut y: i32, mut turns: usize) -> (i32, i32) {
    while turns > 0 { (x, y) = (-y, x); turns -= 1; }
    (x, y)
}
const PAD: usize = 2;
const WIDE: usize = W + 2 * PAD;

pub struct Filter {
    colors: [[u32; 64]; 8],
    /// How different two colours look.
    apart: Vec<u16>,
    out: Vec<u32>,
    /// What `out` was made from: only the lines that changed are worked out again.
    from: Vec<u8>, tint: [u8; H], kind: u8, high: usize,
}

impl Default for Filter {
    fn default() -> Filter {
        let mut colors = [[0; 64]; 8];
        for (t, row) in colors.iter_mut().enumerate() { for (c, v) in row.iter_mut().enumerate() { *v = tinted(t, c); } }
        let yuv = |c: u32| {
            let [b, g, r, _] = c.to_le_bytes().map(|v| v as i32);
            [(299 * r + 587 * g + 114 * b) / 1000, (-169 * r - 331 * g + 500 * b) / 1000, (500 * r - 419 * g - 81 * b) / 1000]
        };
        let apart = (0..4096).map(|i| {
            let (a, b) = (yuv(COLORS[i >> 6]), yuv(COLORS[i & 63]));
            ((a[0] - b[0]).abs() * 48 + (a[1] - b[1]).abs() * 7 + (a[2] - b[2]).abs() * 6) as u16
        }).collect();
        Filter { colors, apart, out: vec![], from: vec![], tint: [0; H], kind: 0, high: 0 }
    }
}

impl Filter {
    /// Width, height and pixels, for a window whose picture is `high` pixels tall.
    pub fn apply(&mut self, kind: u8, fb: &[u8; W * H], tint: &[u8; H], high: usize) -> (usize, usize, &[u32]) {
        // Too small for lines to be seen.
        let kind = if kind == TUBE && high < 2 * H { 0 } else { kind };
        let high = if kind == TUBE { high } else { 0 };
        let (w, h) = match kind { SMOOTH => (W * 4, H * 4), TUBE => (W * 3, high), _ => (W, H) };
        // Two more lines and columns on each side, which repeat the edge.
        let mut from = Vec::with_capacity(WIDE * (H + 2 * PAD));
        for y in 0..H + 2 * PAD {
            let line = &fb[y.saturating_sub(PAD).min(H - 1) * W..][..W];
            from.extend([line[0]; PAD]);
            from.extend(line);
            from.extend([line[W - 1]; PAD]);
        }
        let all = self.kind != kind || self.high != high || self.out.len() != w * h;
        if all { self.out.clear(); self.out.resize(w * h, 0); }
        let mut out = std::mem::take(&mut self.out);
        for y in 0..H {
            let near = y * WIDE..(y + 2 * PAD + 1) * WIDE;
            if !all && self.tint[y] == tint[y] && self.from[near.clone()] == from[near.clone()] { continue; }
            let colors = &self.colors[tint[y] as usize & 7];
            let near = &from[near];
            match kind {
                SMOOTH => self.smooth(near, colors, &mut out[y * 4 * w..][..4 * w]),
                TUBE => tube(near, colors, y, high, &mut out),
                _ => for (o, &c) in out[y * W..][..W].iter_mut().zip(&near[PAD * WIDE + PAD..]) { *o = colors[c as usize & 63]; },
            }
        }
        (self.out, self.from, self.tint, self.kind, self.high) = (out, from, *tint, kind, high);
        (w, h, &self.out)
    }

    /// One line, four times larger. Hyllian's xBR: where a slanted edge passes, its corner takes the colour of the other side.
    fn smooth(&self, near: &[u8], colors: &[u32; 64], out: &mut [u32]) {
        const fn places() -> [[usize; 25]; 4] {
            let (mut t, mut i) = ([[0; 25]; 4], 0);
            while i < 100 {
                let (x, y) = turned(i % 25 % 5 - 2, i % 25 / 5 - 2, i as usize / 25);
                t[i as usize / 25][i as usize % 25] = ((y + 2) as usize) * WIDE + (x + 2) as usize;
                i += 1;
            }
            t
        }
        const fn cells() -> [[usize; 16]; 4] {
            let (mut t, mut i) = ([[0; 16]; 4], 0);
            while i < 64 {
                let (x, y) = turned(i % 16 % 4 * 2 - 3, i % 16 / 4 * 2 - 3, i as usize / 16);
                t[i as usize / 16][i as usize % 16] = ((y + 3) / 2 * 4 + (x + 3) / 2) as usize;
                i += 1;
            }
            t
        }
        const PLACES: [[usize; 25]; 4] = places();
        const CELLS: [[usize; 16]; 4] = cells();
        let d = |a: u8, b: u8| self.apart[(a as usize & 63) << 6 | b as usize & 63] as u32;
        let like = |a: u8, b: u8| d(a, b) < 155;
        for x in 0..W {
            let near = &near[x..];
            let e = near[2 * WIDE + 2];
            let mut dots = [colors[e as usize & 63]; 16];
            let sides = [near[2 * WIDE + 3], near[3 * WIDE + 2], near[2 * WIDE + 1], near[WIDE + 2]].map(|c| c != e);
            for turn in 0..4 {
                if !sides[turn] || !sides[(turn + 1) % 4] { continue; }
                let p = |x: usize, y: usize| near[PLACES[turn][y * 5 + x]];
                let (b, c, dd, f, g, h, i) = (p(2, 1), p(3, 1), p(1, 2), p(3, 2), p(1, 3), p(2, 3), p(3, 3));
                let (f4, i4, h5, i5) = (p(4, 2), p(4, 3), p(2, 4), p(3, 4));
                let along = d(e, c) + d(e, g) + d(i, h5) + d(i, f4) + 4 * d(h, f);
                let across = d(h, dd) + d(h, i5) + d(f, i4) + d(f, b) + 4 * d(e, i);
                if along > across { continue; }
                let ink = colors[if d(e, f) <= d(e, h) { f } else { h } as usize & 63];
                let mut put = |k: usize, n: u32| { let o = &mut dots[CELLS[turn][k]]; *o = blend(*o, ink, n); };
                let edge = along < across && (!like(f, b) && !like(h, dd) || like(e, i) && !like(f, i4) && !like(h, i5) || like(e, g) || like(e, c));
                if !edge { put(15, 128); continue; }
                let (ke, ki) = (d(f, g), d(h, c));
                let (flat, steep) = (2 * ke <= ki && e != g && dd != g, ke >= 2 * ki && e != c && b != c);
                put(15, 256);
                match (flat, steep) {
                    (true, true) => for (k, n) in [(14, 256), (11, 256), (13, 192), (7, 192), (12, 64), (3, 64), (10, 64)] { put(k, n); },
                    (true, false) => for (k, n) in [(14, 256), (11, 192), (13, 192), (12, 64), (10, 64)] { put(k, n); },
                    (false, true) => for (k, n) in [(11, 256), (14, 192), (7, 192), (3, 64), (10, 64)] { put(k, n); },
                    _ => for k in [14, 11] { put(k, 128); },
                }
            }
            for (y, four) in dots.chunks(4).enumerate() { out[y * W * 4 + x * 4..][..4].copy_from_slice(four); }
        }
    }
}

/// One line of the console on its share of the window: bright in the middle, dark between two, and soft from dot to dot.
fn tube(near: &[u8], colors: &[u32; 64], y: usize, high: usize, out: &mut [u32]) {
    let line = &near[PAD * WIDE..];
    let mut soft = [0; W * 3];
    for (x, three) in soft.chunks_exact_mut(3).enumerate() {
        let [a, b, c] = [1, 2, 3].map(|k| colors[line[x + k] as usize & 63]);
        three.copy_from_slice(&[blend(b, a, 85), b, blend(b, c, 85)]);
    }
    for row in (y * high).div_ceil(H)..((y + 1) * high).div_ceil(H) {
        // Distance to the middle of the line, 0 to 256.
        let off = ((2 * (row * H - y * high) + H) as i32 - high as i32).unsigned_abs() * 256 / high as u32;
        let light = 256 - (off.min(256) * off.min(256) >> 8) * 150 / 256;
        for (o, &c) in out[row * W * 3..][..W * 3].iter_mut().zip(&soft) { *o = blend(0, c, light); }
    }
}

#[test]
fn filters_keep_the_picture() {
    let (mut fb, tint) = (Box::new([0x0F; W * H]), [0; H]);
    // A white slope on black.
    for y in 0..H { for x in 0..y.min(W) { fb[y * W + x] = 0x30; } }
    let mut f = Filter::default();
    for (kind, high) in [(0, 0), (SMOOTH, 0), (TUBE, 1080), (TUBE, 300)] {
        let (w, h, out) = f.apply(kind, &fb, &tint, high);
        assert_eq!(out.len(), w * h);
        // Black at the top right, and white on the left, at least in the middle of a line.
        assert_eq!(out[w - 1], COLORS[0x0F]);
        assert!(out.chunks(w).any(|l| l[1] == COLORS[0x30]));
    }
    let soft = f.apply(SMOOTH, &fb, &tint, 0).2.iter().filter(|&&c| c != COLORS[0x0F] && c != COLORS[0x30]).count();
    assert!(soft > H);
    // Only the lines that changed are drawn again, with the same result.
    fb[100 * W + 200] = 0x16;
    let partial = f.apply(SMOOTH, &fb, &tint, 0).2.to_vec();
    assert!(partial == Filter::default().apply(SMOOTH, &fb, &tint, 0).2);
}
