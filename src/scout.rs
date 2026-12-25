//! 16:9: many games load the scenery at the very edge of the original picture, too late for wider sides.
//! A hidden copy of the console goes ahead of the player and brings back what it met. The game itself is left alone.
//! It plays by short runs, and only goes on from those that gained ground: an enemy or a hole that stops it is tried again in another way.
use crate::{Nes, Table};

/// Pictures of a run, longer when short ones find nothing, and at most by call.
const LONG: u32 = 72;
const EACH: u32 = 6;
/// Ways tried from one place, before going back to the one before it, then to the player.
const TRIES: u32 = 4;
/// Far enough for the widest side, and what is left when the player has come closer.
const FAR: i32 = 150;
const NEAR: i32 = 110;

#[derive(Default)]
pub struct Scout {
    n: Option<Box<Nes>>,
    /// Where it goes on from, how far ahead of the player that was, and the place before.
    good: Option<(Box<Nes>, i32)>, before: Option<(Box<Nes>, i32)>,
    /// A place it never got further from: falling into a hole, for example.
    dead: Option<Box<Nes>>,
    left: u32, long: u32, tries: u32, turn: u32, idle: u32, rest: u32, way: u8, seed: u32, jump: u32,
    /// Where the player was.
    at: i32,
}
/// How far ahead of the player another console is, the way it goes.
fn gap(n: &Nes, s: &Nes, way: u8) -> i32 {
    let side = if way == 0x40 { -1 } else { 1 };
    n.old[..n.old_n.min(s.old_n)].iter().zip(&s.old).map(|(a, b)| (b.world - a.world) * side).max().unwrap_or(0)
}

impl Scout {
    /// To be called once by picture. `hold` applies the cheats, as in the game; `spare` tells whether there is time for one more.
    pub fn step(&mut self, n: &mut Nes, table: &mut Table, hold: impl Fn(&mut Nes), spare: impl Fn() -> bool) {
        if self.rest > 0 { self.rest -= 1; return; }
        // Where the player goes, else to the right.
        let go: u8 = if n.pad[0] & 0x40 != 0 { 0x40 } else { 0x80 };
        if go != self.way { (self.way, self.good, self.before, self.dead, self.left) = (go, None, None, None, 0); }
        if self.left == 0 && !self.next(n) { return; }
        let Some(s) = &mut self.n else { return };
        for _ in 0..EACH {
            if self.left == 0 || !spare() { return; }
            self.left -= 1;
            // Perhaps the game is paused.
            let start = self.idle & 7 == 7 && (LONG - 8..LONG - 4).contains(&self.left);
            // Running, and jumping: first in steady ways, then at random.
            let jump = match self.turn & 7 { 0 => self.left % 32 > 8, 1 => self.left % 48 > 16, 2 => false, 3 => self.left % 16 > 8, _ => {
                if self.jump & 31 == 0 { self.seed = self.seed.wrapping_mul(1_103_515_245).wrapping_add(12345); self.jump = (self.seed >> 16 & 63) ^ 32; }
                self.jump = self.jump.saturating_sub(1);
                self.jump & 32 != 0
            } };
            // B runs when held, and hits when pressed again.
            let hit = self.turn & 1 == 1 && self.left % 12 < 3;
            s.pad = [if start { 8 } else { go | if hit { 0 } else { 2 } | jump as u8 }; 4];
            hold(s);
            s.run_frame(table);
        }
    }
    /// A run is over: chooses where the next one starts. False if there is nothing to look for now.
    fn next(&mut self, n: &mut Nes) -> bool {
        if let Some(s) = &self.n {
            let gap = gap(n, s, self.way);
            let far = |s: Option<&Box<Nes>>| s.map_or(0, |s| self::gap(n, s, self.way).max(0));
            let had = far(self.good.as_ref().map(|g| &g.0)).max(far(self.dead.as_ref()));
            let news = n.learn(s);
            if news { (self.idle, self.long) = (0, 0); } else { self.idle += 1; }
            if (had + 4..400).contains(&gap) {
                self.before = self.good.take();
                self.good = Some((s.clone(), gap));
                (self.tries, self.dead) = (0, None);
            } else { self.tries += 1; self.turn += 1; }
            // Several times nothing new: a pause, a menu, a wall, or a game that does not scroll.
            if self.idle >= 30 && self.idle % 4 == 0 { self.rest = 20; }
        }
        // The player moves too: what stopped it before may be over.
        let at = n.old[..n.old_n].iter().fold(0, |s, b| s ^ b.world);
        if at != self.at { (self.at, self.idle) = (at, 0); }
        if let Some(g) = &mut self.good {
            let now = gap(n, &g.0, self.way);
            // Another level, or far enough for now.
            if now > g.1 + 200 || now < -16 { (self.good, self.before, self.dead) = (None, None, None); }
            else { g.1 = now; if now >= FAR { self.n = None; } }
        }
        if self.n.is_none() && self.good.as_ref().is_some_and(|g| g.1 > NEAR) { self.tries = 0; return false; }
        if self.tries >= TRIES {
            match self.good.take() { Some(g) => if self.dead.is_none() { self.dead = Some(g.0); }, None => { self.long = (self.long + 1) % 3; if self.long == 0 { self.dead = None; } } }
            (self.good, self.tries) = (self.before.take(), 0);
        }
        let from = self.good.as_ref().map_or(&*n, |g| &g.0);
        let s = match &mut self.n { Some(s) => { s.as_mut().clone_from(from); s } None => self.n.insert(Box::new(from.clone())) };
        s.send();
        (self.left, self.jump) = (LONG << self.long, 0);
        true
    }
}

impl Nes {
    fn send(&mut self) { (self.lines, self.scout) = (std::ptr::null_mut(), true); }
    /// Takes the scenery another console met around this place of the level. False if there was nothing new.
    fn learn(&mut self, from: &Nes) -> bool {
        let mut news = false;
        for (slot, &here) in from.seen_at.iter().enumerate() {
            if here == self.seen_at[slot] { continue; }
            // Close to one of the cameras: elsewhere it could replace what the player saw.
            let column = (here >> 16) as i16;
            let near = |b: &crate::Band| (column.wrapping_sub((b.world >> 3) as i16) as i32 - 16).abs() < 90;
            if !self.old[..self.old_n].iter().any(near) { continue; }
            (self.seen[slot], self.seen_at[slot], news) = (from.seen[slot], here, true);
        }
        self.cells_stale |= news;
        news
    }
}

/// A game where the right button at each of four places decides if it goes on: the scout finds its way, and the player sees what is behind.
#[test]
fn it_tries_again_from_where_it_was() {
    let mut rom = vec![0u8; 16 + 0x4000 + 0x2000];
    rom[..8].copy_from_slice(b"NES\x1a\x01\x01\x01\0");
    let code = [0x2C, 0x02, 0x20, 0x10, 0xFB, 0xA9, 1, 0x8D, 0x16, 0x40, 0xA9, 0, 0x8D, 0x16, 0x40, 0xA2, 8, 0xAD, 0x16, 0x40, 0x4A, 0x26, 0x13, 0xCA, 0xD0, 0xF7, // the pad in $13
        0xA5, 0x13, 0x29, 1, 0xF0, 0x1E, 0xA5, 0x12, 0xD0, 0x1A, // right, and still alive
        0xA5, 0x10, 0x29, 0x1F, 0xC9, 0x18, 0xD0, 0x0A, 0xA5, 0x10, 0x0A, 0x0A, 0x45, 0x13, 0x10, 2, 0xE6, 0x12, // every 32 dots: A pressed or not
        0xE6, 0x10, 0xD0, 2, 0xE6, 0x11, 0xEA, 0xEA, 0xA5, 0x11, 0x29, 1, 0x8D, 0, 0x20, 0xA5, 0x10, 0x8D, 5, 0x20, 0xA9, 0, 0x8D, 5, 0x20, 0xA9, 0x0A, 0x8D, 1, 0x20, 0x4C, 0, 0x80];
    rom[16..16 + code.len()].copy_from_slice(&code);
    rom[16 + 0x3FFD] = 0x80;
    let mut c = crate::console::Console::new(rom).unwrap();
    for _ in 0..10 { c.play(false); }
    let far = |n: &Nes| { let from = n.old[0].world >> 3; n.seen_at.iter().filter(|&&h| h != u32::MAX).map(|&h| (h >> 16) as i32 - from).max().unwrap_or(0) * 8 - 256 };
    assert!(c.n.old_n == 1 && far(&c.n) <= 8);
    let mut k = 0;
    while far(&c.n) < 86 { c.play(false); c.explore(|| true); k += 1; assert!(k < 400, "{}", far(&c.n)); }
}
