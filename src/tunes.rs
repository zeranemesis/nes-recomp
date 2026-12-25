//! Music and sound effects of texture packs in the format of Mesen: the patched game asks for them by writing between $4100 and $4106.
//! shortcut: not the other range of addresses that a pack may choose (`alternateRegisterRange`); add it if a pack needs it.
use crate::{apu::SAMPLE_RATE, ogg::Ogg};
use std::{collections::HashMap, sync::Arc};

/// Files by album and number; for music, the sample it starts again from.
#[derive(Default, Clone)]
pub struct List { pub music: HashMap<u16, (String, u64)>, pub effects: HashMap<u16, String> }

/// A piece being played, from a file with a rate of its own.
struct Voice { ogg: Ogg, from: u64, back: Option<Ogg>, had: Vec<[f32; 2]>, at: f64 }
impl Voice {
    fn new(d: Vec<u8>, from: u64) -> Option<Voice> { Some(Voice { ogg: Ogg::open(Arc::from(d))?, from, back: None, had: vec![], at: 0.0 }) }
    /// Adds itself to the sound. False once it is over.
    fn mix(&mut self, out: &mut [[f32; 2]], volume: f32, again: bool) -> bool {
        let step = self.ogg.rate() as f64 / SAMPLE_RATE as f64;
        let need = (self.at + out.len() as f64 * step) as usize + 2;
        let mut empty = 0;
        while self.had.len() < need {
            // A copy waits at the last block that starts before the place to go back to.
            if self.ogg.at() <= self.from { self.back = Some(self.ogg.clone()); }
            if let Some(b) = self.ogg.next() { empty = 0; self.had.extend(b); continue; }
            empty += 1;
            let Some(o) = self.back.as_ref().filter(|_| again && empty < 3) else { break };
            self.ogg = o.clone();
            let mut skip = self.from.saturating_sub(self.ogg.at()) as usize;
            while let Some(b) = self.ogg.next() {
                if b.len() > skip { self.had.extend(&b[skip..]); break; }
                skip -= b.len();
            }
        }
        for o in out {
            let (i, t) = (self.at as usize, self.at.fract() as f32);
            let Some(&a) = self.had.get(i) else { return false };
            let b = self.had.get(i + 1).unwrap_or(&a);
            for k in 0..2 { o[k] += (a[k] + (b[k] - a[k]) * t) * volume; }
            self.at += step;
        }
        let n = (self.at as usize).min(self.had.len());
        self.had.drain(..n);
        self.at -= n as f64;
        true
    }
}

type Files = Box<dyn Fn(&str) -> Option<Vec<u8>>>;
pub struct Tunes { list: List, files: Files, music: Option<Voice>, effects: Vec<Voice>, album: u8, again: bool, paused: bool, wrong: bool, loud: [u8; 2] }
impl Tunes {
    /// None if the pack has neither music nor effects.
    pub fn new(list: List, files: Files) -> Option<Tunes> {
        if list.music.is_empty() && list.effects.is_empty() { return None; }
        Some(Tunes { list, files, music: None, effects: vec![], album: 0, again: false, paused: false, wrong: false, loud: [128; 2] })
    }
    /// What the game wrote at $4100 + `r`.
    pub fn order(&mut self, r: u8, v: u8) {
        let place = (self.album as u16) << 8 | v as u16;
        match r {
            0 => self.again = v & 1 != 0,
            1 => { self.paused = v & 1 != 0; if v & 2 != 0 { self.music = None; } if v & 4 != 0 { self.effects.clear(); } }
            2 | 3 => self.loud[r as usize - 2] = v,
            4 => self.album = v,
            5 => {
                self.music = self.list.music.get(&place).and_then(|(f, from)| Voice::new((self.files)(f)?, *from));
                (self.paused, self.wrong) = (false, self.music.is_none());
            }
            6 => match self.list.effects.get(&place).and_then(|f| Voice::new((self.files)(f)?, 0)) {
                Some(e) => { self.wrong = false; if self.effects.len() == 16 { self.effects.remove(0); } self.effects.push(e); }
                None => self.wrong = true,
            },
            _ => {}
        }
    }
    /// What the game reads at $4100.
    pub fn status(&self) -> u8 { (self.music.is_some() && !self.paused) as u8 | (!self.effects.is_empty() as u8) << 1 | (self.wrong as u8) << 2 }
    /// The game starts again.
    pub fn stop(&mut self) { (self.music, self.album, self.again, self.paused, self.wrong, self.loud) = (None, 0, false, false, false, [128; 2]); self.effects.clear(); }
    /// Adds what plays to the sound of the game.
    pub fn mix(&mut self, pcm: &mut [[i16; 2]]) {
        let mut out = vec![[0.0; 2]; pcm.len()];
        let [music, effects] = self.loud.map(|v| v as f32 / 255.0);
        if !self.paused && self.music.as_mut().is_some_and(|m| !m.mix(&mut out, music, self.again)) { self.music = None; }
        self.effects.retain_mut(|e| e.mix(&mut out, effects, false));
        for (p, o) in pcm.iter_mut().zip(out) { for k in 0..2 { p[k] = (p[k] as f32 + o[k] * 32767.0) as i16; } }
    }
}

/// What texture packs give to know the game they patch.
pub fn sha1(d: &[u8]) -> String {
    let mut h = [0x67452301u32, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut all = d.to_vec();
    all.push(0x80);
    while all.len() % 64 != 56 { all.push(0); }
    all.extend((d.len() as u64 * 8).to_be_bytes());
    for part in all.chunks_exact(64) {
        let mut w: Vec<u32> = part.chunks_exact(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]])).collect();
        for k in 16..80 { w.push((w[k - 3] ^ w[k - 8] ^ w[k - 14] ^ w[k - 16]).rotate_left(1)); }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (k, w) in w.into_iter().enumerate() {
            let (f, add) = match k / 20 { 0 => (b & c | !b & d, 0x5A827999), 1 => (b ^ c ^ d, 0x6ED9EBA1), 2 => (b & c | b & d | c & d, 0x8F1BBCDCu32), _ => (b ^ c ^ d, 0xCA62C1D6) };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(add).wrapping_add(w);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, t);
        }
        for (h, v) in h.iter_mut().zip([a, b, c, d, e]) { *h = h.wrapping_add(v); }
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}

#[test]
fn a_piece_plays_and_starts_again() {
    assert_eq!((sha1(b"abc"), sha1(&[b'a'; 119])), ("a9993e364706816aba3e25717850c26c9cd0d89d".into(), "ee971065aaa017e0632a8ca6c77bb3bf8b1dfc56".into()));
    // Half a second at 32000 Hz: 440 Hz on the left, 880 Hz half as loud on the right.
    let ogg = include_bytes!("../tests/son.ogg");
    let mut o = Ogg::open(ogg[..].into()).unwrap();
    let all: Vec<_> = std::iter::from_fn(|| o.next()).flatten().collect();
    let far = |k: usize| { let t = k as f32 / 32000.0 * std::f32::consts::TAU; (all[k][0] - 0.5 * (440.0 * t).sin()).abs().max((all[k][1] - 0.25 * (880.0 * t).sin()).abs()) };
    assert!(all.len() == 16000 && o.rate() == 32000 && (1000..15000).all(|k| far(k) < 0.03));
    assert!(Ogg::open(ogg[..3000].into()).is_none() && Ogg::open(Arc::from(&b"RIFF"[..])).is_none());

    let list = || List { music: [(0x0102, ("a.ogg".to_string(), 8000)), (3, ("b.ogg".into(), 0))].into(), effects: [(0x0107, "a.ogg".to_string())].into() };
    let mut t = Tunes::new(list(), Box::new(|f| (f == "a.ogg").then(|| ogg.to_vec()))).unwrap();
    let peak = |t: &mut Tunes, pictures: usize| { let mut most = 0; for _ in 0..pictures { let mut p = [[0i16; 2]; 800]; t.mix(&mut p); most = most.max(p.iter().map(|p| p[0]).max().unwrap()); } most };
    for (r, v) in [(4, 1), (2, 255), (5, 2)] { t.order(r, v); }
    assert!(t.status() == 1 && (15500..17500).contains(&peak(&mut t, 20)) && t.status() == 1);
    // Thirty pictures make half a second: over, unless it starts again.
    peak(&mut t, 15);
    assert!(t.status() == 0 && peak(&mut t, 5) == 0);
    for (r, v) in [(0, 1), (5, 2), (6, 7)] { t.order(r, v); }
    assert!(t.status() == 3 && peak(&mut t, 500) > 15000 && t.status() == 1);
    t.order(1, 1);
    assert!(t.status() == 0 && peak(&mut t, 2) == 0);
    t.order(1, 0);
    t.order(3, 0);
    assert!(peak(&mut t, 5) > 15000);
    t.order(4, 0);
    t.order(5, 3);
    assert!(t.status() == 4 && Tunes::new(List::default(), Box::new(|_| None)).is_none());
}
