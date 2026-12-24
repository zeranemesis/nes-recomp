//! Music of texture packs: Ogg Vorbis, decoded as it plays. Written from the public specification of Xiph.
use std::{f32::consts::PI, sync::Arc};

/// Bits of a packet, the lowest first. Past the end, `None`: the format asks to stop there.
struct Bits<'a> { d: &'a [u8], at: usize }
impl Bits<'_> {
    /// The next bits without taking them, zeros past the end.
    fn look(&self, n: usize) -> u32 {
        let from = self.at >> 3;
        let v = (0..5).fold(0u64, |v, k| v | (*self.d.get(from + k).unwrap_or(&0) as u64) << (8 * k));
        (v >> (self.at & 7) & ((1 << n) - 1)) as u32
    }
    fn skip(&mut self, n: usize) -> Option<()> { if self.at + n > self.d.len() * 8 { self.at = self.d.len() * 8; return None; } self.at += n; Some(()) }
    fn get(&mut self, n: usize) -> Option<u32> { let v = self.look(n); self.skip(n)?; Some(v) }
    fn bit(&mut self) -> Option<bool> { Some(self.get(1)? != 0) }
}
fn log(v: u32) -> usize { (32 - v.leading_zeros()) as usize }
fn float(v: u32) -> f32 { let m = (v & 0x1F_FFFF) as f32; (if v >> 31 != 0 { -m } else { m }) * 2f32.powi((v >> 21 & 1023) as i32 - 788) }

/// Bits looked at in one go.
const FAST: usize = 9;
struct Book { dim: usize, fast: Vec<(u32, u8)>, tree: Vec<[u32; 2]>, vectors: Vec<f32> }
/// In a tree, an entry rather than another branch; and nothing at all.
const LEAF: u32 = 1 << 31;
const NONE: u32 = u32::MAX;
impl Book {
    fn read(b: &mut Bits) -> Option<Book> {
        if b.get(24)? != 0x564342 { return None; }
        let (dim, entries) = (b.get(16)? as usize, b.get(24)? as usize);
        let mut sizes = Vec::new();
        if b.bit()? {
            let mut size = b.get(5)? as u8 + 1;
            while sizes.len() < entries {
                let n = b.get(log((entries - sizes.len()) as u32))? as usize;
                if sizes.len() + n > entries || size > 32 { return None; }
                sizes.resize(sizes.len() + n, size);
                size += 1;
            }
        } else {
            let sparse = b.bit()?;
            for _ in 0..entries { sizes.push(if !sparse || b.bit()? { b.get(5)? as u8 + 1 } else { 0 }); }
        }
        let mut book = Book { dim, fast: vec![], tree: vec![[NONE; 2]], vectors: vec![] };
        book.codes(&sizes)?;
        let kind = b.get(4)?;
        if kind == 0 { return Some(book); }
        if kind > 2 || dim == 0 || entries * dim > 1 << 22 { return None; }
        let (least, step, bits, along) = (float(b.get(32)?), float(b.get(32)?), b.get(4)? as usize + 1, b.bit()?);
        // The first kind counts in base `n` with the values of one dimension.
        let n = if kind == 1 { let mut n = 1usize; while (n + 1).checked_pow(dim as u32).is_some_and(|p| p <= entries) { n += 1; } n } else { entries * dim };
        let values: Vec<f32> = (0..n).map(|_| Some(b.get(bits)? as f32)).collect::<Option<_>>()?;
        book.vectors.reserve(entries * dim);
        for e in 0..entries {
            let (mut last, mut rest) = (0.0, e);
            for k in 0..dim {
                let v = values[if kind == 1 { rest % n } else { e * dim + k }] * step + least + last;
                if along { last = v; }
                rest /= n;
                book.vectors.push(v);
            }
        }
        Some(book)
    }
    /// Each entry takes the lowest code left of its size.
    fn codes(&mut self, sizes: &[u8]) -> Option<()> {
        let mut free = [0u32; 33];
        let used = sizes.iter().filter(|&&s| s != 0).count();
        if used == 0 { self.fast = vec![(NONE, 0); 1 << FAST]; return Some(()); }
        let mut first = true;
        for (e, &size) in sizes.iter().enumerate().filter(|s| *s.1 != 0) {
            let size = size as usize;
            let code = if first { first = false; for k in 1..=size { free[k] = 1 << (32 - k); } 0 } else {
                let z = (1..=size).rev().find(|&z| free[z] != 0)?;
                let code = std::mem::take(&mut free[z]);
                for k in z + 1..=size { free[k] = code + (1 << (32 - k)); }
                code
            };
            let mut at = 0;
            for k in 0..size {
                let side = (code >> (31 - k) & 1) as usize;
                if k + 1 == size { self.tree[at][side] = LEAF | e as u32; } else {
                    if self.tree[at][side] == NONE { self.tree[at][side] = self.tree.len() as u32; self.tree.push([NONE; 2]); }
                    at = self.tree[at][side] as usize;
                    if at >= self.tree.len() { return None; }
                }
            }
        }
        // A single entry: whatever the bit.
        if used == 1 { let l = self.tree[0].into_iter().find(|&l| l != NONE)?; if l & LEAF != 0 { self.tree[0] = [l; 2]; } }
        self.fast = (0..1usize << FAST).map(|v| {
            let mut at = 0;
            for k in 0..FAST {
                let next = self.tree[at as usize][v >> k & 1];
                if next == NONE || next & LEAF != 0 { return (next, k as u8 + 1); }
                at = next;
            }
            (at, FAST as u8)
        }).collect();
        Some(())
    }
    fn next(&self, b: &mut Bits) -> Option<usize> {
        let (mut at, n) = self.fast[b.look(FAST) as usize];
        b.skip(n as usize)?;
        while at & LEAF == 0 { at = self.tree[at as usize][b.get(1)? as usize]; }
        if at == NONE { None } else { Some((at & !LEAF) as usize) }
    }
    fn vector(&self, b: &mut Bits) -> Option<&[f32]> { let e = self.next(b)?; self.vectors.get(e * self.dim..(e + 1) * self.dim) }
}

/// The outline of a spectrum: points joined by lines, in decibels.
struct Class { dim: usize, bits: usize, master: usize, books: Vec<Option<usize>> }
struct Floor { parts: Vec<usize>, classes: Vec<Class>, step: usize, x: Vec<usize>, order: Vec<usize>, near: Vec<(usize, usize)> }
impl Floor {
    fn read(b: &mut Bits, books: usize) -> Option<Floor> {
        // shortcut: only the second kind of outline; no encoder has made the first one since 2001.
        if b.get(16)? != 1 { return None; }
        let book = |k: u32| if (k as usize) < books { Some(k as usize) } else { None };
        let parts: Vec<usize> = (0..b.get(5)?).map(|_| Some(b.get(4)? as usize)).collect::<Option<_>>()?;
        let mut classes = Vec::new();
        for _ in 0..parts.iter().max().map_or(0, |m| m + 1) {
            let (dim, bits) = (b.get(3)? as usize + 1, b.get(2)? as usize);
            let master = if bits != 0 { book(b.get(8)?)? } else { 0 };
            let books = (0..1 << bits).map(|_| Some(match b.get(8)? { 0 => None, k => Some(book(k - 1)?) })).collect::<Option<_>>()?;
            classes.push(Class { dim, bits, master, books });
        }
        let (step, range) = (b.get(2)? as usize + 1, b.get(4)? as usize);
        let mut x = vec![0, 1 << range];
        for &p in &parts { for _ in 0..classes[p].dim { x.push(b.get(range)? as usize); } }
        let mut order: Vec<usize> = (0..x.len()).collect();
        order.sort_by_key(|&k| x[k]);
        if order.windows(2).any(|w| x[w[0]] == x[w[1]]) { return None; }
        // The closest points already known, on each side.
        let near = (0..x.len()).map(|k| {
            let before = (0..k).filter(|&j| x[j] < x[k]).max_by_key(|&j| x[j]).unwrap_or(0);
            (before, (0..k).filter(|&j| x[j] > x[k]).min_by_key(|&j| x[j]).unwrap_or(0))
        }).collect();
        Some(Floor { parts, classes, step, x, order, near })
    }
    /// The heights of the points, or nothing when the channel is silent.
    fn heights(&self, b: &mut Bits, books: &[Book]) -> Option<Vec<i32>> {
        if !b.bit()? { return None; }
        let range = [256, 128, 86, 64][self.step - 1];
        let bits = log(range as u32 - 1);
        let mut y = vec![b.get(bits)? as i32, b.get(bits)? as i32];
        for &p in &self.parts {
            let c = &self.classes[p];
            let mut sub = if c.bits != 0 { books[c.master].next(b)? } else { 0 };
            for _ in 0..c.dim {
                y.push(match c.books[sub & ((1 << c.bits) - 1)] { Some(k) => books[k].next(b)? as i32, None => 0 });
                sub >>= c.bits;
            }
        }
        // Each one is told from the line between its neighbours.
        let mut kept = vec![true; y.len()];
        for k in 2..y.len() {
            let (l, h) = self.near[k];
            let guess = between(self.x[l] as i32, y[l], self.x[h] as i32, y[h], self.x[k] as i32);
            let (v, above, below) = (y[k], range - guess, guess);
            if v == 0 { (y[k], kept[k]) = (guess, false); continue; }
            (kept[l], kept[h]) = (true, true);
            let room = above.min(below) * 2;
            y[k] = if v >= room { if above > below { v - below + guess } else { guess - v + above - 1 } } else if v & 1 != 0 { guess - (v + 1) / 2 } else { guess + v / 2 };
        }
        for (v, k) in y.iter_mut().zip(kept) { *v = if k { (*v).clamp(0, range - 1) * self.step as i32 } else { -1 }; }
        Some(y)
    }
    /// Multiplies a spectrum by its outline.
    fn draw(&self, y: &[i32], out: &mut [f32], loud: &[f32; 256]) {
        let (mut x0, mut y0) = (0, y[0]);
        for &k in &self.order[1..] {
            if y[k] < 0 { continue; }
            let (x1, y1) = (self.x[k], y[k]);
            let (dx, dy) = ((x1 - x0) as i32, y1 - y0);
            let (base, rest, side) = (dy / dx, (dy % dx).abs(), if dy < 0 { -1 } else { 1 });
            let (mut v, mut err) = (y0, 0);
            for o in out.iter_mut().take(x1).skip(x0) {
                *o *= loud[v as usize & 255];
                err += rest;
                v += base;
                if err >= dx { err -= dx; v += side; }
            }
            (x0, y0) = (x1, y1);
        }
        for o in out.iter_mut().skip(x0) { *o *= loud[y0 as usize & 255]; }
    }
}
fn between(x0: i32, y0: i32, x1: i32, y1: i32, x: i32) -> i32 { let d = (y1 - y0).abs() * (x - x0) / (x1 - x0).max(1); if y1 < y0 { y0 - d } else { y0 + d } }

/// What is left of a spectrum once its outline is known.
struct Residue { kind: u32, from: usize, to: usize, size: usize, book: usize, passes: Vec<[Option<usize>; 8]> }
impl Residue {
    fn read(b: &mut Bits, books: &[Book]) -> Option<Residue> {
        let kind = b.get(16)?;
        let (from, to, size, n, book) = (b.get(24)? as usize, b.get(24)? as usize, b.get(24)? as usize + 1, b.get(6)? + 1, b.get(8)? as usize);
        if kind > 2 || books.get(book)?.dim == 0 { return None; }
        let cascade = (0..n).map(|_| { let low = b.get(3)?; Some(low | if b.bit()? { b.get(5)? << 3 } else { 0 }) }).collect::<Option<Vec<u32>>>()?;
        let mut passes = Vec::new();
        for c in cascade {
            let mut p = [None; 8];
            for (k, p) in p.iter_mut().enumerate() { if c >> k & 1 != 0 { let i = b.get(8)? as usize; if books.get(i)?.vectors.is_empty() { return None; } *p = Some(i); } }
            passes.push(p);
        }
        Some(Residue { kind, from, to, size, book, passes })
    }
    /// Adds to the spectra of the channels, those `off` excepted.
    fn add(&self, b: &mut Bits, books: &[Book], out: &mut [&mut [f32]], off: &[bool]) {
        if self.kind == 2 {
            if off.iter().all(|&o| o) { return; }
            let (n, all) = (out.len(), out.len() * out[0].len());
            let mut one = vec![0.0; all];
            self.fill(b, books, &mut [&mut one], &[false], 1);
            for (k, v) in one.into_iter().enumerate() { out[k % n][k / n] = v; }
        } else { self.fill(b, books, out, off, self.kind); }
    }
    fn fill(&self, b: &mut Bits, books: &[Book], out: &mut [&mut [f32]], off: &[bool], kind: u32) -> Option<()> {
        let (from, to) = (self.from.min(out[0].len()), self.to.min(out[0].len()));
        let (book, parts) = (&books[self.book], to.saturating_sub(from) / self.size);
        let mut class = vec![vec![0usize; parts + book.dim]; out.len()];
        for pass in 0..8 {
            let mut p = 0;
            while p < parts {
                if pass == 0 { for (c, _) in class.iter_mut().zip(off).filter(|o| !o.1) {
                    let mut v = book.next(b)?;
                    for k in (0..book.dim).rev() { c[p + k] = v % self.passes.len(); v /= self.passes.len(); }
                } }
                for p in p..(p + book.dim).min(parts) { for (k, o) in out.iter_mut().enumerate().filter(|o| !off[o.0]) {
                    let Some(i) = self.passes[class[k][p]][pass] else { continue };
                    let (i, o) = (&books[i], &mut o[from + p * self.size..][..self.size]);
                    if kind == 0 {
                        let step = self.size / i.dim;
                        for a in 0..step { for (j, v) in i.vector(b)?.iter().enumerate() { o[a + j * step] += v; } }
                    } else { for o in o.chunks_mut(i.dim) { for (o, v) in o.iter_mut().zip(i.vector(b)?) { *o += v; } } }
                } }
                p += book.dim;
            }
        }
        Some(())
    }
}

/// From a spectrum of `n` values to the `2n` samples it stands for.
struct Turn { n: usize, w: Vec<[f32; 2]>, fft: Vec<[f32; 2]>, window: Vec<f32> }
fn times(a: [f32; 2], b: [f32; 2]) -> [f32; 2] { [a[0] * b[0] - a[1] * b[1], a[0] * b[1] + a[1] * b[0]] }
impl Turn {
    fn new(n: usize) -> Turn {
        let circle = |a: f64| [a.cos() as f32, a.sin() as f32];
        let pi = std::f64::consts::PI;
        Turn { n, w: (0..n / 2).map(|k| circle(-pi * (8 * k + 1) as f64 / (8 * n) as f64)).collect(),
            fft: (0..n / 4).map(|k| circle(-4.0 * pi * k as f64 / n as f64)).collect(),
            window: (0..n).map(|k| { let s = ((k as f32 + 0.5) / n as f32 * PI / 2.0).sin(); (s * s * PI / 2.0).sin() }).collect() }
    }
    fn run(&self, x: &[f32]) -> Vec<f32> {
        let (n, h) = (self.n, self.n / 2);
        let bits = h.trailing_zeros();
        let mut z = vec![[0.0; 2]; h];
        for k in 0..h { z[if bits == 0 { 0 } else { k.reverse_bits() >> (usize::BITS - bits) }] = times([x[2 * k], x[n - 1 - 2 * k]], self.w[k]); }
        let mut half = 1;
        while half < h {
            for part in z.chunks_exact_mut(half * 2) {
                let (a, b) = part.split_at_mut(half);
                for (k, (a, b)) in a.iter_mut().zip(b).enumerate() {
                    let t = times(*b, self.fft[k * (h / 2 / half)]);
                    (*a, *b) = ([a[0] + t[0], a[1] + t[1]], [a[0] - t[0], a[1] - t[1]]);
                }
            }
            half *= 2;
        }
        let mut u = vec![0.0; n];
        for k in 0..h { let v = times(z[k], self.w[k]); (u[2 * k], u[n - 1 - 2 * k]) = (v[0], -v[1]); }
        (0..2 * n).map(|k| if k < h { u[k + h] } else if k < 3 * h { -u[3 * h - 1 - k] } else { -u[k - 3 * h] }).collect()
    }
}

struct Map { pairs: Vec<(usize, usize)>, mux: Vec<usize>, subs: Vec<(usize, usize)> }
struct Setup { channels: usize, rate: u32, turns: [Turn; 2], books: Vec<Book>, floors: Vec<Floor>, residues: Vec<Residue>, maps: Vec<Map>, modes: Vec<(bool, usize)>, loud: [f32; 256], total: u64 }

/// A piece of music being played: a copy goes on by itself from the same place.
#[derive(Clone)]
pub struct Ogg {
    d: Arc<[u8]>, set: Arc<Setup>,
    /// Next page, then what is left of the current one.
    page: usize, sizes: Vec<u8>, at: usize,
    /// End of the last block, to be mixed with the next.
    tail: Vec<Vec<f32>>, done: u64,
}
/// The page at `at`: its sizes, where its data starts, and the next one.
fn page(d: &[u8], at: usize) -> Option<(&[u8], usize, usize)> {
    let h = d.get(at..at + 27)?;
    if &h[..4] != b"OggS" { return None; }
    let sizes = d.get(at + 27..at + 27 + h[26] as usize)?;
    let from = at + 27 + sizes.len();
    Some((sizes, from, from + sizes.iter().map(|&s| s as usize).sum::<usize>()))
}
impl Ogg {
    pub fn open(d: Arc<[u8]>) -> Option<Ogg> {
        let mut o = Ogg { set: Arc::new(Setup { channels: 0, rate: 0, turns: [Turn::new(2), Turn::new(2)], books: vec![], floors: vec![], residues: vec![], maps: vec![], modes: vec![], loud: [0.0; 256], total: 0 }),
            page: 0, sizes: vec![], at: 0, tail: vec![], done: 0, d };
        // How many samples there are is told by the last page.
        let (mut at, mut total) = (0, 0);
        while let Some((_, _, next)) = page(&o.d, at) { let t = u64::from_le_bytes(o.d[at + 6..at + 14].try_into().ok()?); if t != u64::MAX { total = t; } at = next; }
        let head = o.packet()?;
        if head.get(..7)? != b"\x01vorbis" { return None; }
        let mut b = Bits { d: &head[7..], at: 32 };
        let (channels, rate) = (b.get(8)? as usize, b.get(32)?);
        b.skip(96)?;
        let sizes = [b.get(4)?, b.get(4)?];
        if !(1..=8).contains(&channels) || !(4000..=192_000).contains(&rate) || !(6..=13).contains(&sizes[0]) || !(sizes[0]..=13).contains(&sizes[1]) { return None; }
        o.packet()?;
        let set = o.packet()?;
        if set.get(..7)? != b"\x05vorbis" { return None; }
        o.set = Arc::new(Setup::read(&mut Bits { d: &set[7..], at: 0 }, channels, rate, sizes, total)?);
        Some(o)
    }
    pub fn rate(&self) -> u32 { self.set.rate }
    /// Samples given so far.
    pub fn at(&self) -> u64 { self.done }
    fn packet(&mut self) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        loop {
            while self.sizes.is_empty() {
                let (sizes, from, next) = page(&self.d, self.page)?;
                (self.sizes, self.at, self.page) = (sizes.to_vec(), from, next);
            }
            let n = self.sizes.remove(0);
            out.extend_from_slice(self.d.get(self.at..self.at + n as usize)?);
            self.at += n as usize;
            if n < 255 { return Some(out); }
        }
    }
    /// The next samples, left and right; `None` at the end.
    pub fn next(&mut self) -> Option<Vec<[f32; 2]>> {
        loop {
            if self.set.total > 0 && self.done >= self.set.total { return None; }
            let p = self.packet()?;
            let set = self.set.clone();
            // A packet that cannot be read is skipped.
            let Some((long, blocks)) = set.block(&p) else { continue };
            let n = set.turns[long as usize].n;
            let old = self.tail.first().map_or(0, |t| t.len());
            let mut out = vec![[0.0; 2]; if old == 0 { 0 } else { (old + n) / 2 }];
            // Two blocks of different sizes only overlap in the middle of the longer one.
            let m = old.min(n);
            let window = &set.turns.iter().find(|t| t.n == m).unwrap_or(&set.turns[0]).window;
            for (c, new) in blocks.iter().enumerate().take(2) {
                if old == 0 { break; }
                let tail = &self.tail[c];
                for (k, o) in out.iter_mut().enumerate() {
                    // Places in both halves, which are centred on each other.
                    let (a, b) = (k as isize, k as isize - old as isize / 2 + n as isize / 2);
                    let j = k as isize - (old as isize - m as isize) / 2;
                    let mut v = 0.0;
                    if j < m as isize && (a as usize) < old { v += tail[a as usize] * if j < 0 { 1.0 } else { window[m - 1 - j as usize] }; }
                    if j >= 0 && b >= 0 { v += new[b as usize] * if j >= m as isize { 1.0 } else { window[j as usize] }; }
                    o[c] = v;
                }
            }
            if blocks.len() == 1 { for o in &mut out { o[1] = o[0]; } }
            self.tail = blocks.into_iter().map(|b| b[n..].to_vec()).collect();
            if set.total > 0 { out.truncate((set.total - self.done) as usize); }
            self.done += out.len() as u64;
            if !out.is_empty() { return Some(out); }
        }
    }
}

impl Setup {
    fn read(b: &mut Bits, channels: usize, rate: u32, sizes: [u32; 2], total: u64) -> Option<Setup> {
        let books = (0..b.get(8)? + 1).map(|_| Book::read(b)).collect::<Option<Vec<_>>>()?;
        for _ in 0..b.get(6)? + 1 { if b.get(16)? != 0 { return None; } }
        let floors = (0..b.get(6)? + 1).map(|_| Floor::read(b, books.len())).collect::<Option<Vec<_>>>()?;
        let residues = (0..b.get(6)? + 1).map(|_| Residue::read(b, &books)).collect::<Option<Vec<_>>>()?;
        let mut maps = Vec::new();
        for _ in 0..b.get(6)? + 1 {
            if b.get(16)? != 0 { return None; }
            let subs = if b.bit()? { b.get(4)? + 1 } else { 1 };
            let bits = log(channels as u32 - 1);
            let pairs = if b.bit()? { (0..b.get(8)? + 1).map(|_| { let p = (b.get(bits)? as usize, b.get(bits)? as usize); if p.0 == p.1 || p.0.max(p.1) >= channels { None } else { Some(p) } }).collect::<Option<_>>()? } else { vec![] };
            if b.get(2)? != 0 { return None; }
            let mux = (0..channels).map(|_| if subs > 1 { b.get(4).map(|m| m as usize).filter(|&m| m < subs as usize) } else { Some(0) }).collect::<Option<_>>()?;
            let subs = (0..subs).map(|_| { b.get(8)?; let s = (b.get(8)? as usize, b.get(8)? as usize); if s.0 >= floors.len() || s.1 >= residues.len() { None } else { Some(s) } }).collect::<Option<_>>()?;
            maps.push(Map { pairs, mux, subs });
        }
        let modes = (0..b.get(6)? + 1).map(|_| { let long = b.bit()?; b.get(32)?; let m = b.get(8)? as usize; if m >= maps.len() { None } else { Some((long, m)) } }).collect::<Option<_>>()?;
        if !b.bit()? { return None; }
        // From decibels: 256 steps down to -140.
        let loud = std::array::from_fn(|k| 10f64.powf((k as f64 - 255.0) * 0.546875 / 20.0) as f32);
        Some(Setup { channels, rate, turns: sizes.map(|s| Turn::new(1 << (s - 1))), books, floors, residues, maps, modes, loud, total })
    }
    /// The samples of a packet before their window, for each channel, and whether it is a long one.
    fn block(&self, p: &[u8]) -> Option<(bool, Vec<Vec<f32>>)> {
        let mut b = Bits { d: p, at: 0 };
        if b.bit()? { return None; }
        let &(long, map) = self.modes.get(b.get(log(self.modes.len() as u32 - 1))? as usize)?;
        // The sizes of the blocks around, which `next` sees by itself.
        if long { b.get(2)?; }
        let (map, turn) = (&self.maps[map], &self.turns[long as usize]);
        let floors: Vec<Option<Vec<i32>>> = map.mux.iter().map(|&s| self.floors[map.subs[s].0].heights(&mut b, &self.books)).collect();
        let mut off: Vec<bool> = floors.iter().map(Option::is_none).collect();
        for &(m, a) in &map.pairs { if !off[m] || !off[a] { (off[m], off[a]) = (false, false); } }
        let mut all = vec![vec![0.0f32; turn.n]; self.channels];
        for (s, sub) in map.subs.iter().enumerate() {
            let (mut out, skip): (Vec<&mut [f32]>, Vec<bool>) = all.iter_mut().enumerate().filter(|c| map.mux[c.0] == s).map(|(c, o)| (&mut o[..], off[c])).unzip();
            if !out.is_empty() { self.residues[sub.1].add(&mut b, &self.books, &mut out, &skip); }
        }
        // Two channels told by their size and their difference.
        for &(m, a) in map.pairs.iter().rev() { for k in 0..turn.n {
            let (x, y) = (all[m][k], all[a][k]);
            (all[m][k], all[a][k]) = if x > 0.0 { if y > 0.0 { (x, x - y) } else { (x + y, x) } } else if y > 0.0 { (x, x + y) } else { (x - y, x) };
        } }
        Some((long, all.iter_mut().zip(&floors).zip(&map.mux).map(|((o, f), &s)| match f { Some(y) => { self.floors[map.subs[s].0].draw(y, o, &self.loud); turn.run(o) } None => vec![0.0; turn.n * 2] }).collect()))
    }
}

#[test]
fn a_spectrum_becomes_samples() {
    let t = Turn::new(32);
    let x: Vec<f32> = (0..32).map(|k| ((k * 37 % 11) as f32 - 5.0) / 7.0).collect();
    for (n, v) in t.run(&x).iter().enumerate() {
        let s: f32 = x.iter().enumerate().map(|(k, x)| x * (PI / 128.0 * ((2 * n + 1 + 32) * (2 * k + 1)) as f32).cos()).sum();
        assert!((s - v).abs() < 1e-3, "{n} {s} {v}");
    }
}
