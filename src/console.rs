//! A game being played: the console, its native code, the cheat codes, and the picture as the filters want it.
use crate::{cheats::Poke, filter::{shades, Source}, lang::tr, net::Link, pack::Pack, parse, repair, scout::Scout, tunes::Tunes, Nes, Table, H, W};
use std::time::Duration;

pub struct Console {
    pub n: Box<Nes>, pub table: Table,
    /// The console as it was turned on.
    start: Box<Nes>,
    /// The whole file, then the program changed by the codes: given back at the end.
    rom: &'static [u8], cheated: Option<&'static [u8]>, pokes: Vec<Poke>,
    /// The same console a few pictures later, or somewhere else.
    ahead: Option<Box<Nes>>, scout: Scout,
    /// A saved state playing on in the menu: how it began, and for how long.
    demo: Option<(Vec<u8>, Box<Nes>, u32)>,
    /// Texture pack, and whether it is wanted.
    pub pack: Option<Pack>, pub textures: bool,
    /// Its music, and whether it is wanted.
    pub tunes: Option<Tunes>, pub sings: bool,
    colors: [[u32; 64]; 8], dots: Vec<u32>, scale: [(u8, u8); H],
    /// Columns to show.
    pub wide: usize,
}

fn heard(n: &Nes) -> Vec<[i16; 2]> { if n.apu.stage.on { n.apu.stage.pcm[..n.pcm_len].to_vec() } else { n.pcm[..n.pcm_len].iter().map(|&s| [s; 2]).collect() } }

/// What a sandwich of borrows would forbid: the codes held in memory, before each picture.
fn hold(pokes: &[Poke], n: &mut Nes) {
    for p in pokes.iter().filter(|p| p.at < 0x8000) {
        let b = if p.at < 0x2000 { &mut n.ram[(p.at & 0x7FF) as usize] } else if p.at >= 0x6000 { &mut n.wram[(p.at & 0x1FFF) as usize] } else { continue };
        *b = p.over(*b);
    }
}

impl Console {
    pub fn new(mut rom: Vec<u8>) -> Result<Console, String> {
        repair(&mut rom);
        let say = |e: String| format!("{}\n{e}", tr("JEU NON GERE", "GAME NOT SUPPORTED"));
        parse(&rom).map_err(say)?;
        let rom: &'static [u8] = Box::leak(rom.into_boxed_slice());
        let n = crate::load(rom)?;
        Ok(Console { start: n.clone(), n, table: Table::default(), rom, cheated: None, pokes: vec![], ahead: None, scout: Scout::default(), demo: None,
            pack: None, textures: true, tunes: None, sings: true, colors: shades(&crate::COLORS), dots: vec![0; W * H], scale: [(1, 1); H], wide: 256 })
    }
    pub fn paint(&mut self, base: &[u32; 64]) {
        self.colors = shades(base);
        if let Some(p) = &mut self.pack { p.renew(); }
    }
    pub fn period(&self) -> Duration { Duration::from_nanos(if self.n.pal50 { 19_997_194 } else { 16_639_267 }) } // 50.007 and 60.0988 Hz
    /// Sound of the last picture, left and right.
    pub fn pcm(&mut self) -> Vec<[i16; 2]> {
        let mut pcm = heard(&self.n);
        if let Some(t) = self.tunes.as_mut().filter(|_| self.sings) { t.mix(&mut pcm); }
        pcm
    }
    /// How loud each voice is, 0 to 10, and whether they are a little apart.
    pub fn voices(&mut self, loud: [u8; 6], stereo: bool) {
        const APART: [[i32; 2]; 6] = [[320, 192], [192, 320], [256, 256], [224, 288], [256, 256], [288, 224]];
        let s = &mut self.n.apu.stage;
        s.on = stereo || loud != [10; 6];
        s.gains = std::array::from_fn(|k| (if stereo { APART[k] } else { [256; 2] }).map(|g| g * loud[k] as i32 / 10));
    }
    /// Memory kept by the battery.
    pub fn battery(&mut self) -> &mut [u8] { let n = if self.n.battery { self.n.ram_len } else { 0 }; &mut self.n.wram[..n] }
    /// What the processor would read there, without touching anything: for the achievements.
    pub fn seen(&self, at: u32) -> u8 {
        let n = &self.n;
        match at { 0..0x2000 => n.ram[at as usize & 0x7FF], 0x6000..0x8000 => n.memory(at as u16).first().copied().unwrap_or(0),
            0x8000..0x10000 => { let o = n.prg_map[at as usize >> 13 & 3] + (at as usize & 0x1FFF); n.prg.get(o).or(n.wram.get(o.wrapping_sub(n.prg.len()))).copied().unwrap_or(0) } _ => 0 }
    }
    pub fn about(&self) -> String { format!("mapper {} prg {} Ko chr {} Ko", self.n.mapper, self.n.prg.len() >> 10, self.n.chr.len() >> 10) }

    /// Changes the program for these codes, and holds the memory ones.
    pub fn cheat(&mut self, pokes: Vec<Poke>) {
        self.pokes = pokes;
        let own = parse(self.rom).map_or(&[][..], |r| r.prg);
        let mut prg = own.to_vec();
        for p in self.pokes.iter().filter(|p| p.at >= 0x8000) {
            let low = (p.at & 0x1FFF) as usize;
            // Without a comparison, only the bank there when the console starts: elsewhere it would break other code.
            // shortcut: a 6-letter code aimed at a bank that comes later does nothing, use its 8-letter form.
            let places: Vec<usize> = match p.was { Some(w) => (low..own.len()).step_by(0x2000).filter(|&o| own[o] == w).collect(), None => vec![self.start.prg_map[(p.at >> 13 & 3) as usize] + low] };
            for o in places { if let Some(b) = prg.get_mut(o) { *b = p.to; } }
        }
        if prg == self.n.prg { return; }
        let new: Option<&'static [u8]> = (prg != own).then(|| &*Box::leak(prg.into_boxed_slice()));
        let now = new.unwrap_or(own);
        (self.n.prg, self.start.prg, self.ahead, self.demo, self.scout) = (now, now, None, None, Scout::default());
        self.table = Table::default();
        give_back(std::mem::replace(&mut self.cheated, new));
    }

    /// Runs to the next picture, drawn unless `skip`.
    pub fn play(&mut self, skip: bool) {
        hold(&self.pokes, &mut self.n);
        self.note(false);
        let mut tunes = self.tunes.as_mut().filter(|_| self.sings);
        self.n.sung = tunes.as_ref().map(|t| t.status());
        self.n.run_frame(&mut self.table);
        let n = std::mem::take(&mut self.n.orders_n);
        if let Some(t) = &mut tunes { for &(r, v) in &self.n.orders[..n] { t.order(r, v); } }
        if !skip { self.draw(false); }
    }
    /// What these buttons will show in `k` pictures; the game itself stays where it is.
    pub fn foresee(&mut self, k: u32) {
        self.copy();
        self.note(true);
        if let Some(a) = &mut self.ahead { for _ in 0..k { hold(&self.pokes, a); a.run_frame(&mut self.table); } }
        self.draw(true);
    }
    /// One more turn of a game with another PC.
    pub fn agree(&mut self, l: &mut Link) {
        // The other PC may not have this music.
        self.n.sung = None;
        l.settle(&mut self.n, |n| n.run_frame(&mut self.table));
        self.copy();
        self.note(true);
        if let Some(a) = &mut self.ahead { for pads in l.guesses() { a.pad = pads; a.run_frame(&mut self.table); } }
        self.draw(true);
    }
    /// Goes on from what `agree` showed.
    pub fn adopt(&mut self) { if let Some(a) = &self.ahead { self.n.as_mut().clone_from(a); } }
    /// Sound of the last picture of `agree`.
    pub fn foreseen(&self) -> Vec<[i16; 2]> { self.ahead.as_ref().map_or(vec![], |a| heard(a)) }
    fn copy(&mut self) { match &mut self.ahead { Some(a) => a.as_mut().clone_from(&self.n), None => self.ahead = Some(self.n.clone()) } }
    /// Lines are noted for the textures, by the console whose picture is shown.
    fn note(&mut self, ahead: bool) {
        let n = if ahead { self.ahead.as_mut() } else { Some(&mut self.n) };
        // Sound: the lines are in a box of the pack, and `draw` ends the loan before anything can replace it.
        if let Some(n) = n { unsafe { n.note_lines(self.pack.as_mut().filter(|_| self.textures).map(|p| &mut *p.lines)); } }
    }
    fn draw(&mut self, ahead: bool) {
        let Some(n) = (if ahead { self.ahead.as_mut() } else { Some(&mut self.n) }) else { return };
        unsafe { n.note_lines(None); }
        match &mut self.pack {
            Some(p) if self.textures => { p.draw(n, &self.colors); }
            _ => for ((out, row), &t) in self.dots.chunks_exact_mut(W).zip(n.fb.chunks_exact(W)).zip(&n.tint) { let colors = &self.colors[t as usize & 7]; for (o, &c) in out.iter_mut().zip(row) { *o = colors[c as usize & 63]; } },
        }
    }
    /// The picture last drawn.
    pub fn source(&mut self) -> Source<'_> {
        let (w, left) = (self.wide, (W - self.wide) / 2);
        let (k, dots) = match &self.pack { Some(p) if self.textures && p.picture().1.len() > W => p.picture(), _ => (1, &self.dots[..]) };
        self.scale = [(k as u8, k as u8); H];
        Source { dots, stride: W * k * k, sub: W * k, left, w, h: H, scale: &self.scale }
    }
    /// The middle of the picture of a console, and its width.
    fn small(&self, n: &Nes) -> (Vec<u32>, usize) {
        (n.fb.chunks_exact(W).zip(&n.tint).flat_map(|(l, &t)| l[crate::M..crate::M + 256].iter().map(move |&c| self.colors[t as usize & 7][c as usize & 63])).collect(), 256)
    }

    /// Looks for the scenery of the sides, while `spare` allows it.
    pub fn explore(&mut self, spare: impl Fn() -> bool) { let pokes = &self.pokes; self.scout.step(&mut self.n, &mut self.table, |n| hold(pokes, n), spare); }
    /// What the battery keeps survives the reset button.
    pub fn reset(&mut self) {
        let kept = self.n.wram;
        self.n.as_mut().clone_from(&self.start);
        self.n.wram = kept;
        if let Some(t) = &mut self.tunes { t.stop(); }
        self.scout = Scout::default();
    }
    /// The codes in use leave no trace there.
    pub fn save(&mut self) -> Vec<u8> {
        let now = std::mem::replace(&mut self.n.prg, parse(self.rom).map_or(&[], |r| r.prg));
        let d = self.n.state();
        self.n.prg = now;
        d
    }
    /// Those saved by 0.1.0 belong to the program changed by its codes.
    fn back(&self, n: &mut Nes, state: &[u8]) -> Result<(), &'static str> {
        let now = std::mem::replace(&mut n.prg, parse(self.rom).map_or(&[], |r| r.prg));
        let mut done = n.restore(state);
        n.prg = now;
        if done.is_err() && self.cheated.is_some() { done = n.restore(state); }
        done
    }
    /// Goes back to a saved state, and shows what it will look like.
    pub fn load(&mut self, state: &[u8]) -> Result<(), &'static str> {
        let mut n = std::mem::replace(&mut self.n, self.start.clone());
        let done = self.back(&mut n, state);
        self.n = n;
        done?;
        self.scout = Scout::default();
        self.foresee(1);
        Ok(())
    }
    /// The picture of a saved state.
    pub fn glimpse(&mut self, state: &[u8]) -> Option<(Vec<u32>, usize)> {
        let mut n = self.start.clone();
        self.back(&mut n, state).ok()?;
        n.pad = [0; 4];
        n.run_frame(&mut self.table);
        Some(self.small(&n))
    }
    /// The next picture of a saved state that plays on by itself: another one when `state` is given.
    pub fn demo(&mut self, state: Option<Vec<u8>>) -> Option<(Vec<u32>, usize)> {
        if let Some(d) = state { let mut n = self.start.clone(); self.demo = self.back(&mut n, &d).is_ok().then_some((d, n, 0)); }
        let mut d = self.demo.take()?;
        // Five seconds, then again.
        if d.2 % 300 == 0 { let _ = self.back(&mut d.1, &d.0); d.1.pad = [0; 4]; }
        d.2 += 1;
        hold(&self.pokes, &mut d.1);
        d.1.run_frame(&mut self.table);
        let p = self.small(&d.1);
        self.demo = Some(d);
        Some(p)
    }
    pub fn rest(&mut self) { self.demo = None; }
}

/// Sound: only `cheat` and `drop` call it, once no console borrows the program any more; it came from `Box::leak`.
fn give_back(p: Option<&'static [u8]>) { if let Some(p) = p { unsafe { drop(Box::from_raw(p as *const [u8] as *mut [u8])); } } }
impl Drop for Console {
    fn drop(&mut self) {
        for n in [Some(&mut self.n), Some(&mut self.start), self.ahead.as_mut(), self.demo.as_mut().map(|d| &mut d.1)].into_iter().flatten() { (n.prg, n.chr) = (&[], &[]); }
        self.scout = Scout::default();
        give_back(self.cheated.take());
        give_back(Some(self.rom));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::cheats::{pokes, read};
    /// LDA #1; STA 0; LDA $6000; STA 1; JMP 8000.
    pub(crate) fn rom() -> Vec<u8> {
        let mut rom = vec![0u8; 16 + 0x4000];
        rom[..7].copy_from_slice(b"NES\x1a\x01\0\x02");
        rom[16..29].copy_from_slice(&[0xA9, 1, 0x85, 0, 0xAD, 0, 0x60, 0x85, 1, 0x4C, 0, 0x80, 0]);
        rom[16 + 0x3FFD] = 0x80;
        rom
    }
    #[test]
    fn codes_change_the_game() {
        let mut c = Console::new(rom()).unwrap();
        let mut seen = |t: &str| { c.cheat(pokes(&read(t))); for _ in 0..2 { c.play(false); } [c.seen(0), c.seen(1), c.seen(0x8001), c.seen(0x810)] };
        assert_eq!(seen(""), [1, 0, 1, 0]);
        // The program changes once translated, then comes back; a state does not depend on the codes.
        assert_eq!(seen("8001?01:63\n0010:07\n6000:21"), [0x63, 0x21, 0x63, 7]);
        assert_eq!(seen("8001?02:63\n- 8001:64"), [1, 0x21, 1, 7]);
        let s = c.save();
        c.cheat(pokes(&read("8001:05")));
        c.play(false);
        assert_eq!((c.seen(0), c.load(&s), c.seen(0)), (5, Ok(()), 1));
    }
    /// A game that asks its texture pack for a piece of music, then keeps what the pack says of it.
    #[test]
    fn a_game_plays_the_music_of_its_pack() {
        let mut rom = rom();
        // LDA #1; STA $4105; then LDA $4100; STA 0; LDA $4103; STA 1; again.
        rom[16..34].copy_from_slice(&[0xA9, 1, 0x8D, 5, 0x41, 0xAD, 0, 0x41, 0x85, 0, 0xAD, 3, 0x41, 0x85, 1, 0x4C, 5, 0x80]);
        let list = "<ver>106\n<bgm>0,1,m\\son.ogg\n<sfx>0,1,son.ogg\n<patch>a.ips,".to_string() + &crate::tunes::sha1(&rom).to_uppercase();
        let file = move |f: &str| match f { "hires.txt" => Some(list.clone().into_bytes()), "m/son.ogg" => Some(include_bytes!("../tests/son.ogg").to_vec()), "a.ips" => Some(vec![2]), _ => None };
        // The patch asks for the second piece, which does not exist.
        let apply = |rom: &[u8], p: Vec<u8>| Ok([&rom[..17], &p, &rom[18..]].concat());
        let new = Pack::changes(&rom, &file, apply).unwrap();
        assert!(new[17] == 2 && Pack::changes(&new, &file, apply).is_none());
        for (rom, sings, said) in [(rom.clone(), true, [1, b'E']), (new, true, [4, b'E']), (rom, false, [0x41, 0x41])] {
            let mut c = Console::new(rom).unwrap();
            c.tunes = Tunes::new(Pack::read(&file).unwrap().sounds, Box::new(file.clone()));
            c.sings = sings;
            let mut most = 0;
            for _ in 0..10 { c.play(false); most = most.max(c.pcm().iter().map(|p| p[0]).max().unwrap()); }
            assert_eq!(([c.seen(0), c.seen(1)], most > 7000), (said, said[0] == 1));
            c.reset();
            assert!(c.tunes.as_ref().unwrap().status() == 0);
        }
    }
    #[test]
    fn a_game_and_what_it_shows() {
        assert!(Console::new(vec![0; 100]).is_err_and(|e| e.starts_with("JEU NON GERE\n")));
        let mut c = Console::new(rom()).unwrap();
        for _ in 0..3 { c.play(false); }
        c.wide = 320;
        let (s, at) = (c.source(), 54);
        assert!((s.w, s.h, s.left) == (320, 240, at) && s.small(0, 0, 10, 10) == crate::COLORS[c.n.fb[0] as usize]);
        c.battery()[5] = 9;
        let s = c.save();
        c.reset();
        assert!(c.n.frame == 0 && c.seen(0x6005) == 9 && c.glimpse(&s).unwrap().0.len() == 256 * 240 && c.demo(Some(s.clone())).is_some() && c.demo(None).is_some());
        assert!(c.load(&s).is_ok() && c.n.frame == 3 && c.load(&s[..50]).is_err());
        c.foresee(2);
        assert_eq!((c.n.frame, c.ahead.as_ref().unwrap().frame), (3, 5));
        c.adopt();
        assert_eq!(c.n.frame, 5);
    }
}
