//! Patches of xdelta (VCDIFF, RFC 3284), with what the program xdelta3 adds: a sum for each window, and sections packed with LZMA, as it does by default.
use crate::lang::tr;

pub const HEAD: &[u8] = b"\xD6\xC3\xC4";
/// Rooms of the addresses already used: the last ones, then those that end the same way.
const NEAR: usize = 4;
const SAME: usize = 3;

fn bad() -> String { tr("PATCH ILLISIBLE", "PATCH CANNOT BE READ").into() }
fn other() -> String { tr("CE PATCH EST POUR UNE AUTRE VERSION DU JEU", "THIS PATCH IS FOR ANOTHER VERSION OF THE GAME").into() }

fn take<'a>(p: &mut &'a [u8], n: usize) -> Option<&'a [u8]> { let (a, b) = p.split_at_checked(n)?; *p = b; Some(a) }
fn byte(p: &mut &[u8]) -> Option<u8> { Some(take(p, 1)?[0]) }
/// Seven bits at a time, the highest first.
fn number(p: &mut &[u8]) -> Option<usize> {
    let mut v = 0usize;
    loop {
        let b = byte(p)?;
        // Larger than any game.
        if v >> 24 != 0 { return None; }
        v = v << 7 | b as usize & 127;
        if b & 128 == 0 { return Some(v); }
    }
}
fn adler(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for part in d.chunks(5000) { for &v in part { a += v as u32; b += a; } (a, b) = (a % 65521, b % 65521); }
    b << 16 | a
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Do { Nothing, Add(u8), Run, /** Length, or 0 when it follows; way to give the address. */ Copy(u8, u8) }
/// What each byte asks for: one thing, or two.
fn orders() -> Vec<[Do; 2]> {
    let mut t = vec![[Do::Run, Do::Nothing]];
    t.extend((0..18).map(|n| [Do::Add(n), Do::Nothing]));
    for way in 0..9 { t.extend([0].into_iter().chain(4..19).map(|n| [Do::Copy(n, way), Do::Nothing])); }
    for way in 0..9 { for a in 1..5 { t.extend((4..if way < 6 { 7 } else { 5 }).map(|n| [Do::Add(a), Do::Copy(n, way)])); } }
    t.extend((0..9).map(|way| [Do::Copy(4, way), Do::Add(1)]));
    t
}

/// The game once changed. `most`: size it may not pass.
pub fn apply(rom: &[u8], patch: &[u8], most: usize) -> Result<Vec<u8>, String> {
    let mut p = patch.strip_prefix(HEAD).ok_or_else(bad)?;
    let head = take(&mut p, 2).ok_or_else(bad)?;
    // Tables of its own: nobody makes them.
    if head[0] != 0 || head[1] & !5 != 0 { return Err(bad()); }
    if head[1] & 1 != 0 && byte(&mut p) != Some(2) { return Err(tr("PATCH XDELTA COMPRESSE D'UNE FACON NON GEREE", "XDELTA PATCH PACKED IN AN UNSUPPORTED WAY").into()); }
    if head[1] & 4 != 0 { number(&mut p).and_then(|n| take(&mut p, n)).ok_or_else(bad)?; }
    let (orders, mut out) = (orders(), vec![]);
    // Each kind of section goes on from one window to the next.
    let mut packed: [Lzma; 3] = Default::default();
    while !p.is_empty() { window(rom, &mut p, &orders, &mut packed, &mut out, most)?; }
    Ok(out)
}
fn window(rom: &[u8], p: &mut &[u8], orders: &[[Do; 2]], packed: &mut [Lzma; 3], out: &mut Vec<u8>, most: usize) -> Result<(), String> {
    let kind = byte(p).ok_or_else(bad)?;
    let part = if kind & 3 != 0 { number(p).zip(number(p)).ok_or_else(bad)? } else { (0, 0) };
    let mut read = || -> Option<_> {
        let n = number(p)?;
        let mut d = take(p, n)?;
        let (size, how) = (number(&mut d)?, byte(&mut d)?);
        let sizes = [number(&mut d)?, number(&mut d)?, number(&mut d)?];
        let sum = if kind & 4 != 0 { Some(u32::from_be_bytes(take(&mut d, 4)?.try_into().ok()?)) } else { None };
        let mut s = [vec![], vec![], vec![]];
        for k in 0..3 {
            let mut from = take(&mut d, sizes[k])?;
            s[k] = if how >> k & 1 != 0 { let n = number(&mut from).filter(|&n| n <= most)?; packed[k].more(from, n)? } else { from.to_vec() };
        }
        Some((size, sum, s))
    };
    let (size, sum, [data, asked, places]) = read().ok_or_else(bad)?;
    if size > most - out.len() { return Err(bad()); }
    // A part of the game, or of what is already made.
    let from = part.1.checked_add(part.0).and_then(|end| if kind & 2 != 0 { out.get(part.1..end) } else { rom.get(part.1..end) }).ok_or_else(other)?.to_vec();
    let made = fill(&from, size, [&data, &asked, &places], orders).ok_or_else(bad)?;
    if sum.is_some_and(|s| s != adler(&made)) { return Err(other()); }
    out.extend(made);
    Ok(())
}
fn fill(from: &[u8], size: usize, [mut data, mut asked, mut places]: [&[u8]; 3], orders: &[[Do; 2]]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(size);
    let (mut near, mut turn, mut same) = ([0usize; NEAR], 0, vec![0usize; SAME * 256]);
    while !asked.is_empty() {
        for order in orders[byte(&mut asked)? as usize] {
            let mut long = |n: u8| if n == 0 { number(&mut asked) } else { Some(n as usize) }.filter(|&n| n <= size - out.len());
            match order {
                Do::Nothing => {}
                Do::Add(n) => { let n = long(n)?; out.extend(take(&mut data, n)?); }
                Do::Run => { let n = long(0)?; out.resize(out.len() + n, byte(&mut data)?); }
                Do::Copy(n, way) => {
                    let (n, way, here) = (long(n)?, way as usize, from.len() + out.len());
                    let at = match way {
                        0 => number(&mut places)?,
                        1 => here.checked_sub(number(&mut places)?)?,
                        w if w < 2 + NEAR => near[w - 2].checked_add(number(&mut places)?)?,
                        w => same[(w - 2 - NEAR) * 256 + byte(&mut places)? as usize],
                    };
                    if at >= here { return None; }
                    near[turn] = at;
                    turn = (turn + 1) % NEAR;
                    same[at % (SAME * 256)] = at;
                    // It may read what it has just written.
                    for i in at..at + n { out.push(if i < from.len() { from[i] } else { out[i - from.len()] }); }
                }
            }
        }
    }
    (out.len() == size).then_some(out)
}

// ---- LZMA ----
const HALF: u16 = 1024;
/// Lengths of the copies: a few short ones for each place, then up to 273.
struct Long { more: [u16; 2], low: [[u16; 8]; 16], mid: [[u16; 8]; 16], high: [u16; 256] }
const LONG: Long = Long { more: [HALF; 2], low: [[HALF; 8]; 16], mid: [[HALF; 8]; 16], high: [HALF; 256] };
/// Chances of each choice, learnt on the way.
struct Odds { one: [[u16; 16]; 12], again: [u16; 12], first: [u16; 12], brief: [[u16; 16]; 12], second: [u16; 12], third: [u16; 12], far: [[u16; 64]; 4], near: [[u16; 64]; 14], align: [u16; 16], long: [Long; 2], letters: Vec<[u16; 0x300]> }
impl Odds { fn new(n: usize) -> Odds { Odds { one: [[HALF; 16]; 12], again: [HALF; 12], first: [HALF; 12], brief: [[HALF; 16]; 12], second: [HALF; 12], third: [HALF; 12], far: [[HALF; 64]; 4], near: [[HALF; 64]; 14], align: [HALF; 16], long: [LONG; 2], letters: vec![[HALF; 0x300]; n] } } }

/// The range coder.
struct Range<'a> { d: &'a [u8], at: usize, range: u32, code: u32 }
impl Range<'_> {
    fn new(d: &[u8]) -> Option<Range<'_>> { Some(Range { code: u32::from_be_bytes(d.get(1..5)?.try_into().ok()?), at: 5, range: !0, d }) }
    /// Past the end, zeros: `at` tells.
    fn level(&mut self) { if self.range < 1 << 24 { self.range <<= 8; self.code = self.code << 8 | self.d.get(self.at).copied().unwrap_or(0) as u32; self.at += 1; } }
    fn bit(&mut self, p: &mut u16) -> usize {
        let part = (self.range >> 11) * *p as u32;
        let one = self.code >= part;
        if one { self.code -= part; self.range -= part; *p -= *p >> 5; } else { self.range = part; *p += (2048 - *p) >> 5; }
        self.level();
        one as usize
    }
    fn even(&mut self, n: u32) -> usize {
        (0..n).fold(0, |v, _| { self.range >>= 1; let one = self.code >= self.range; if one { self.code -= self.range; } self.level(); v << 1 | one as usize })
    }
    /// `n` bits, each with the chances that those before it leave: the highest first, or the lowest.
    fn tree(&mut self, p: &mut [u16], n: u32) -> usize { (0..n).fold(1, |m, _| m << 1 | self.bit(&mut p[m])) - (1 << n) }
    fn back(&mut self, p: &mut [u16], n: u32) -> usize { let (mut m, mut v) = (1, 0); for k in 0..n { let b = self.bit(&mut p[m]); m = m << 1 | b; v |= b << k; } v }
    fn long(&mut self, l: &mut Long, place: usize) -> usize {
        2 + if self.bit(&mut l.more[0]) == 0 { self.tree(&mut l.low[place], 3) } else if self.bit(&mut l.more[1]) == 0 { 8 + self.tree(&mut l.mid[place], 3) } else { 16 + self.tree(&mut l.high, 8) }
    }
}

/// A file of the kind xz that comes in pieces, each one whole for whoever reads it.
#[derive(Default)]
struct Lzma { begun: bool, all: Vec<u8>, /** Where what may be copied starts. */ from: usize, odds: Option<Odds>, state: usize, last: [usize; 4], lc: u32, lp: u32, pb: u32 }
impl Lzma {
    fn more(&mut self, mut d: &[u8], size: usize) -> Option<Vec<u8>> {
        let d = &mut d;
        if !self.begun {
            if !take(d, 12)?.starts_with(b"\xFD7zXZ\0") { return None; }
            // The head of the block: one filter, LZMA2.
            let n = *d.first()? as usize * 4 + 4;
            if n < 8 || take(d, n)?[1..4] != [0, 0x21, 1] { return None; }
            self.begun = true;
        }
        let start = self.all.len();
        while self.all.len() - start < size {
            let kind = byte(d)?;
            let two = |d: &mut &[u8]| Some(u16::from_be_bytes(take(d, 2)?.try_into().ok()?) as usize);
            if kind < 0x80 {
                if !matches!(kind, 1 | 2) { return None; }
                if kind == 1 { self.from = self.all.len(); }
                let n = two(d)? + 1;
                self.all.extend(take(d, n)?);
                continue;
            }
            let (n, packed) = ((kind as usize & 31) << 16 | two(d)?, two(d)? + 1);
            if kind >= 0xE0 { self.from = self.all.len(); }
            if kind >= 0xC0 {
                let v = byte(d)? as u32;
                (self.lc, self.lp, self.pb) = (v % 9, v / 9 % 5, v / 45);
                if self.lc + self.lp > 4 || self.pb > 4 { return None; }
            }
            if kind >= 0xA0 { (self.odds, self.state, self.last) = (Some(Odds::new(1 << (self.lc + self.lp))), 0, [0; 4]); }
            let end = self.all.len() + n + 1;
            if end - start > size { return None; }
            let mut r = Range::new(take(d, packed)?)?;
            self.run(&mut r, end)?;
            if r.at > packed { return None; }
        }
        Some(self.all[start..].to_vec())
    }
    fn run(&mut self, r: &mut Range, end: usize) -> Option<()> {
        let o = self.odds.as_mut()?;
        while self.all.len() < end {
            let (at, s) = (self.all.len() - self.from, self.state);
            let place = at & ((1 << self.pb) - 1);
            if r.bit(&mut o.one[s][place]) == 0 {
                let before = if at > 0 { self.all[self.all.len() - 1] as usize } else { 0 };
                let p = &mut o.letters[(at & ((1 << self.lp) - 1)) << self.lc | before >> (8 - self.lc)];
                let mut m = 1;
                if s >= 7 {
                    // The letter that a copy would have given is most likely wrong: it says where to look.
                    let mut like = self.all[self.all.len().checked_sub(self.last[0] + 1).filter(|&i| i >= self.from)?] as usize;
                    while m < 0x100 { like <<= 1; let hint = like >> 8 & 1; let b = r.bit(&mut p[(1 + hint) << 8 | m]); m = m << 1 | b; if b != hint { break; } }
                }
                while m < 0x100 { m = m << 1 | r.bit(&mut p[m]); }
                self.all.push(m as u8);
                self.state = match s { 0..=3 => 0, 4..=9 => s - 3, _ => s - 6 };
                continue;
            }
            let after = |low: usize, high: usize| if s < 7 { low } else { high };
            let n = if r.bit(&mut o.again[s]) == 0 {
                let n = r.long(&mut o.long[0], place);
                let slot = r.tree(&mut o.far[(n - 2).min(3)], 6);
                let bits = (slot as u32 / 2).saturating_sub(1);
                let far = if slot < 4 { slot } else { let far = (2 | slot & 1) << bits; if slot < 14 { far + r.back(&mut o.near[slot], bits) } else { far + (r.even(bits - 4) << 4) + r.back(&mut o.align, 4) } };
                self.last = [far, self.last[0], self.last[1], self.last[2]];
                self.state = after(7, 10);
                n
            } else {
                let k = if r.bit(&mut o.first[s]) == 0 { if r.bit(&mut o.brief[s][place]) == 0 { 9 } else { 0 } } else if r.bit(&mut o.second[s]) == 0 { 1 } else { 2 + r.bit(&mut o.third[s]) };
                if k < 9 { self.last[..=k].rotate_right(1); }
                self.state = if k == 9 { after(9, 11) } else { after(8, 11) };
                if k == 9 { 1 } else { r.long(&mut o.long[1], place) }
            };
            let from = self.all.len().checked_sub(self.last[0] + 1).filter(|&i| i >= self.from)?;
            if self.all.len() + n > end { return None; }
            for i in from..from + n { self.all.push(self.all[i]); }
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Made by xdelta3 3.0.11 for the two files below: packed with LZMA in two windows (-W 16384 -S lzma), then not packed.
    const PACKED: &str = "d6c3c4000102058180000041818000012c0703376f5e9210fd377a585a000000ff12d941020021010c0000008f98419c01000f534547414d41524b334e4154495645211382001113fd700082100581dc008400814bf972072f4d45b5e3a1b236c0003500275d00361a491a506c650942debdaa59fdcb467f3c4518059476d6c34b33ccc042b9bf2449087ba600005dfd377a585a000000ff12d941020021010c0000008f98419ce0005c002d5d00008511f0bd2b480733c2317087b83a4fad54e2b027f24167a8cf0a34956131d871bafe8708d36e73047bef000030fd377a585a000000ff12d941020021010c0000008f98419ce0002f00255d00096afdd0a236086d5a26bccf178043480814f4bd65238009490968d3831991e42457600000";
    const PLAIN: &str = "d6c3c400000581e00000816e81f97200476636a02f0052534547414d41524b334e4154495645216c69676e6520302064752074657874652c20313233343536373839313131313131313131323232323232323232333333333333333333071382001113fd7001122602310231023102310231023102310231023102231342024202420242024202420242024202420242029313420242024202420242024202420242024202420293134202420242024202420242023c13e000008374138e00702693817a00821012121212121212121212813512243648122436481225184b1326394c1326394c132a394c1326394c138180008400fb70f63e06";
    fn bytes(t: &str) -> Vec<u8> { t.as_bytes().chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap()).collect() }

    #[test]
    fn what_xdelta_makes() {
        let rom: Vec<u8> = (0..0x8000u32).map(|k| (k * k >> 5 ^ k >> 8) as u8).collect();
        let mut new = rom[..0x7000].to_vec();
        new[0x100..0x110].copy_from_slice(b"NES RECOMP 1234!");
        new.splice(0x4000..0x4000, (0..40).flat_map(|k| format!("ligne {k} du texte, ").into_bytes()));
        new.extend([7; 500]);
        new.extend(&rom[0x200..0x900]);
        new.extend_from_within(0x3FF0..0x4100);
        crate::lang::set(false);
        for p in [PACKED, PLAIN].map(bytes) {
            assert!(apply(&rom, &p, 1 << 20) == Ok(new.clone()));
            assert!(apply(&rom, &p, new.len() - 1).is_err());
            // Another game, or a damaged patch: refused, without a crash.
            let mut wrong = rom.clone();
            wrong[0x300] ^= 1;
            assert_eq!(apply(&wrong, &p, 1 << 20), Err(other()));
            assert_eq!(apply(&rom[..0x1000], &p, 1 << 20), Err(other()));
            for k in 0..p.len() { let mut bad = p.clone(); bad[k] ^= 0x15; if let Ok(d) = apply(&rom, &bad, 1 << 20) { assert!(d == new, "{k}"); } }
            for k in 6..p.len() { assert!(apply(&rom, &p[..k], 1 << 20).is_err() || k < 80, "{k}"); }
        }
        assert_eq!(orders().len(), 256);
    }
}
