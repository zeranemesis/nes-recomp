//! 16:9: many games load the scenery at the very edge of the original picture, too late for wider sides.
//! shortcut: it only runs and jumps, so an enemy or a wall can stop it and leave a side empty, until it needs to play better.
//! A hidden copy of the console goes ahead of the player and brings back what it met. The game itself is left alone.
use crate::{Misses, Nes, Table};

/// Pictures played ahead in one go, and at most by call.
const LONG: u32 = 144;
const EACH: u32 = 6;

#[derive(Default)]
pub struct Scout { n: Option<Box<Nes>>, left: u32, way: u32, idle: u32, rest: u32, gap: i32 }
impl Scout {
    /// To be called once by picture. `hold` applies the cheats, as in the game; `spare` tells whether there is time for one more.
    pub fn step(&mut self, n: &mut Nes, table: &Table, miss: &mut Misses, hold: impl Fn(&mut Nes), spare: impl Fn() -> bool) {
        if self.rest > 0 { self.rest -= 1; return; }
        let Some(s) = &mut self.n else { let mut s = Box::new(n.clone()); s.send(); self.n = Some(s); self.left = LONG; return };
        if self.left == 0 {
            self.left = LONG;
            // Slow scenery: it goes on as long as it gains ground and is not far enough.
            let gap = n.old[..n.old_n.min(s.old_n)].iter().zip(&s.old).map(|(a, b)| (a.world - b.world).abs()).max().unwrap_or(0);
            // No ground gained or nothing new, several times: a pause, a menu, a wall, or a game that does not scroll.
            let news = n.learn(s);
            if news && gap > 16 { self.idle = 0; } else { self.idle += 1; if self.idle >= 4 && !news { self.rest = 20; } }
            if gap > self.gap + 16 && gap < 150 { self.gap = gap; } else {
                s.as_mut().clone_from(n);
                s.send();
                self.way += 1;
                self.gap = 0;
            }
        }
        // Where the player goes, else to the right; running, and jumping in several ways.
        let go = if n.pad[0] & 0x40 != 0 { 0x40 } else { 0x80 };
        for _ in 0..EACH {
            if self.left == 0 || !spare() { return; }
            self.left -= 1;
            // Perhaps the game is paused.
            let start = self.idle & 3 == 3 && self.left / 4 == LONG / 4 - 1;
            s.pad = [if start { 8 } else { go | 2 | match self.way & 3 { 0 => self.left % 32 > 8, 1 => self.left % 48 > 16, 2 => false, _ => self.left % 16 > 8 } as u8 }; 4];
            hold(s);
            s.run_frame(table, miss);
        }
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
