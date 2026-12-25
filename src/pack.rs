//! Texture packs in the format of Mesen: `hires.txt` tells which picture replaces which tile.
//! Its music is in `tunes.rs`.
use crate::{png, tunes::{sha1, List}, Nes, H, M, W};
use std::collections::HashMap;

/// A sprite on a line: place of its tile in the pattern memory, row of that tile, position and attributes.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Sprite { pub tile: u32, pub row: u8, pub x: u8, pub at: u8 }
/// What the console drew on a line.
#[derive(Clone, Copy, PartialEq)]
pub struct Line {
    /// Colours without the sprites, and where the scenery is not transparent.
    pub(crate) back: [u8; W], pub(crate) solid: [u8; W],
    /// Place of each tile and its palette (`u32::MAX`: none), where the first starts, the row of the tiles that shows.
    pub(crate) tiles: [u32; 56], pub(crate) start: i32, pub(crate) row: usize,
    /// Tiles show from here to there; so do sprites.
    pub(crate) edges: (usize, usize), pub(crate) sprite_edges: (usize, usize),
    pub(crate) pal: [u8; 32], pub(crate) scroll: (i32, i32),
    pub(crate) sprites: [Sprite; 64], pub(crate) n: usize,
}
impl Line {
    pub(crate) const EMPTY: Line = Line {
        back: [0x0F; W], solid: [0; W], tiles: [u32::MAX; 56], start: 0, row: 0, edges: (0, W), sprite_edges: (0, W),
        pal: [0; 32], scroll: (0, 0), sprites: [Sprite { tile: 0, row: 0, x: 0, at: 0 }; 64], n: 0,
    };
}

/// A tile: its number in the ROM, or its 16 bytes when the game makes them itself.
type Tile = u128;
#[derive(Clone, Debug, PartialEq)]
enum Test {
    MirrorH, MirrorV, Behind,
    /// Sprite or scenery, at a place of the screen or from the tile being replaced.
    Shown { sprite: bool, near: bool, x: i32, y: i32, tile: Tile, colors: u32 },
    /// Memory of the processor or of the picture, against another byte of it or a constant.
    Memory { video: bool, at: u16, how: u8, with: u16, constant: bool, mask: u8 },
    Frames(u64, u64),
}
struct Rule { image: usize, x: usize, y: usize, light: u32, when: Vec<(usize, bool)> }
struct Scenery { image: Image, light: u32, scroll: (f32, f32), left: i32, top: i32, over: bool, when: Vec<(usize, bool)> }
struct Image { w: usize, h: usize, dots: Vec<u32> }

pub struct Pack {
    scale: usize,
    images: Vec<Image>,
    tests: Vec<Test>,
    /// Rules of a tile with given colours, in the order of the file, then with any.
    rules: HashMap<(Tile, u32), Vec<Rule>>, any: HashMap<Tile, Vec<Rule>>,
    sceneries: Vec<Scenery>,
    only: bool,
    pub sounds: List,
    pub lines: Box<[Line; H]>,
    out: Vec<u32>,
    /// What `out` was made from: lines, their emphasis, conditions, tiles made by the game.
    last: Box<[Line; H]>, tint: [u8; H], known: Vec<Option<bool>>, chr: Vec<u8>,
}

fn number(s: &str, hex: bool) -> Option<i64> { if hex { i64::from_str_radix(s, 16).ok() } else { s.parse().ok() } }
/// Colour `c` lit by `light` 256ths.
fn lit(c: u32, light: u32) -> u32 {
    if light == 256 { return c; }
    [0, 8, 16].iter().fold(c & 0xFF00_0000, |s, &k| s | ((c >> k & 255) * light >> 8).min(255) << k)
}
/// `c` over `under`, as its alpha part tells.
fn over(under: u32, c: u32) -> u32 {
    let a = c >> 24;
    if a == 255 { return c & 0xFF_FFFF; }
    let mix = |m: u32| ((c & m) as u64 * a as u64 + (under & m) as u64 * (255 - a) as u64) / 255;
    mix(0xFF0000) as u32 & 0xFF0000 | mix(0xFF00) as u32 & 0xFF00 | mix(0xFF) as u32
}

impl Pack {
    /// `file` gives the contents of a file of the pack.
    pub fn read(file: impl Fn(&str) -> Option<Vec<u8>>) -> Result<Pack, String> {
        let text = file("hires.txt").ok_or("hires.txt absent")?;
        let text = String::from_utf8_lossy(&text);
        let mut p = Pack { scale: 1, images: vec![], tests: vec![Test::MirrorH, Test::MirrorV, Test::Behind], rules: HashMap::new(), any: HashMap::new(),
            sceneries: vec![], only: false, sounds: List::default(), lines: Line::none(), out: vec![], last: Line::none(), tint: [0; H], known: vec![], chr: vec![] };
        let mut names: Vec<String> = ["hmirror", "vmirror", "bgpriority"].map(String::from).to_vec();
        let mut version = 100;
        for (k, l) in text.trim_start_matches('\u{FEFF}').lines().enumerate() {
            let l = l.trim();
            let (when, l) = match l.strip_prefix('[').and_then(|l| l.split_once(']')) { Some((w, l)) => (w, l), None => ("", l) };
            let Some((tag, rest)) = l.strip_prefix('<').and_then(|l| l.split_once('>')) else { continue };
            let f: Vec<&str> = rest.split(',').map(str::trim).collect();
            p.tag(tag, &f, when, &mut names, &mut version, &file).ok_or_else(|| format!("hires.txt, ligne {} : {l}", k + 1))?;
        }
        if p.images.is_empty() && p.sceneries.is_empty() && p.sounds.music.is_empty() && p.sounds.effects.is_empty() { return Err("hires.txt : aucune image".into()); }
        Ok(p)
    }

    fn tag(&mut self, tag: &str, f: &[&str], when: &str, names: &mut Vec<String>, version: &mut i64, file: &impl Fn(&str) -> Option<Vec<u8>>) -> Option<()> {
        let v = *version;
        let tile = |s: &str, hex: bool| if s.len() >= 32 { u128::from_str_radix(s.get(..32)?, 16).ok() } else { number(s, hex).map(|n| n as u128) };
        let conditions = || when.split('&').filter(|c| !c.is_empty()).map(|c| {
            let (name, yes) = match c.trim().strip_prefix('!') { Some(n) => (n, false), None => (c.trim(), true) };
            Some((names.iter().position(|n| n == name)?, yes))
        }).collect::<Option<Vec<_>>>();
        let light = |s: Option<&&str>| s.map_or(Some(1.0), |s| s.parse::<f32>().ok()).map(|l| (l * 256.0).clamp(0.0, 1024.0) as u32);
        let picture = |name: &str| png::read(&file(name)?).map(|(w, h, dots)| Image { w, h, dots });
        match tag {
            "ver" => *version = number(f[0], false)?,
            "scale" => self.scale = number(f[0], false).filter(|s| (1..=10).contains(s))? as usize,
            "img" => self.images.push(picture(f[0])?),
            "options" => self.only |= f.contains(&"disableOriginalTiles"),
            "tile" => {
                let (image, key) = (number(f[0], false)? as usize, tile(f.get(1)?, v >= 103)?);
                let colors = u32::from_str_radix(f.get(2)?, 16).ok()?;
                let r = |when| Some(Rule { image, x: f.get(3)?.parse().ok()?, y: f.get(4)?.parse().ok()?, light: light(f.get(5))?, when });
                if image >= self.images.len() { return None; }
                if f.get(6) == Some(&"Y") { self.any.entry(key).or_default().push(r(conditions()?)?); }
                self.rules.entry((key, colors)).or_default().push(r(conditions()?)?);
            }
            "background" => {
                let float = |k: usize| f.get(k).map_or(Some(0.0), |s| s.parse::<f32>().ok());
                let (scroll, left, top) = ((float(2)?, float(3)?), float(5)? as i32, float(6)? as i32);
                self.sceneries.push(Scenery { image: picture(f[0])?, light: light(f.get(1))?, scroll, left, top, over: f.get(4) == Some(&"Y"), when: conditions()? });
            }
            "condition" => {
                let hex = v >= 102;
                let int = |k: usize| number(f.get(k)?, false);
                let test = match *f.get(1)? {
                    t @ ("tileAtPosition" | "spriteAtPosition" | "tileNearby" | "spriteNearby") => Test::Shown {
                        sprite: t.starts_with("sprite"), near: t.ends_with("Nearby"), x: int(2)? as i32, y: int(3)? as i32,
                        tile: tile(f.get(4)?, v >= 104)?, colors: u32::from_str_radix(f.get(5)?, 16).ok()?,
                    },
                    t @ ("memoryCheck" | "memoryCheckConstant" | "ppuMemoryCheck" | "ppuMemoryCheckConstant") => Test::Memory {
                        video: t.starts_with("ppu"), constant: t.ends_with("Constant"), at: number(f.get(2)?, hex)? as u16,
                        how: ["==", "!=", ">", "<", ">=", "<="].iter().position(|o| Some(o) == f.get(3))? as u8,
                        with: number(f.get(4)?, hex)? as u16, mask: f.get(5).map_or(Some(255), |s| number(s, true))? as u8,
                    },
                    "frameRange" => Test::Frames(int(2).filter(|&n| n > 0)? as u64, int(3)? as u64),
                    _ => return None,
                };
                names.push(f[0].into());
                self.tests.push(test);
            }
            "bgm" | "sfx" => {
                let place = (number(f[0], false)? as u16) << 8 | number(f.get(1)?, false)? as u16 & 255;
                let name = f.get(2)?.replace('\\', "/");
                if tag == "sfx" { self.sounds.effects.insert(place, name); } else { self.sounds.music.insert(place, (name, f.get(3).and_then(|n| n.parse().ok()).unwrap_or(0))); }
            }
            // Patches are for `changes`; borders: the picture does without.
            _ => {}
        }
        Some(())
    }

    /// The game as the pack wants it: music needs a patched one. None if nothing is for this game.
    /// `apply` makes it from a patch.
    pub fn changes(rom: &[u8], file: impl Fn(&str) -> Option<Vec<u8>>, apply: impl Fn(&[u8], Vec<u8>) -> Result<Vec<u8>, String>) -> Option<Vec<u8>> {
        let text = file("hires.txt")?;
        let text = String::from_utf8_lossy(&text);
        let list: Vec<(&str, &str)> = text.lines().filter_map(|l| l.trim().strip_prefix("<patch>")?.split_once(',')).map(|(f, h)| (f.trim(), h.trim())).collect();
        if list.is_empty() { return None; }
        let own = [sha1(rom), sha1(rom.get(16..)?)];
        let (name, _) = list.into_iter().find(|p| own.iter().any(|o| o.eq_ignore_ascii_case(p.1)))?;
        apply(rom, file(name)?).ok()
    }

    /// Is this tile at this place of the screen?
    fn shown(&self, n: &Nes, sprite: bool, x: i32, y: i32, tile: Tile, colors: u32) -> bool {
        let Some(l) = usize::try_from(y).ok().and_then(|y| self.lines.get(y)) else { return false };
        if sprite { return l.sprites[..l.n].iter().any(|s| (0..8).contains(&(x - s.x as i32)) && l.colors(true, s.at as usize & 3) == colors && n.tile(s.tile) == tile); }
        let t = usize::try_from((x + M as i32 - l.start).div_euclid(8)).ok().and_then(|i| l.tiles.get(i)).copied().unwrap_or(u32::MAX);
        t != u32::MAX && l.colors(false, t as usize & 3) == colors && n.tile(t & !15) == tile
    }

    /// Everything is drawn again.
    /// Its scale, and the picture last drawn.
    pub(crate) fn picture(&self) -> (usize, &[u32]) { (self.scale, &self.out) }
    pub(crate) fn renew(&mut self) { self.out.clear(); }
    /// The whole picture, `scale` times larger, and the lines that changed.
    pub fn draw(&mut self, n: &Nes, colors: &[[u32; 64]; 8]) -> (usize, usize, &[u32], [bool; H]) {
        let (s, wide) = (self.scale, W * self.scale);
        let mut out = std::mem::take(&mut self.out);
        let new = out.is_empty();
        out.resize(wide * H * s, 0);
        // What does not depend on the tile being replaced.
        let known: Vec<Option<bool>> = self.tests.iter().map(|t| match *t {
            Test::Shown { sprite, near: false, x, y, tile, colors } => Some(self.shown(n, sprite, x, y, tile, colors)),
            Test::Memory { video, at, how, with, constant, mask } => {
                let read = |a| (if video { n.look_video(a) } else { n.look(a) } & mask) as u16;
                let (a, b) = (read(at), if constant { with } else { read(with) });
                Some([a == b, a != b, a > b, a < b, a >= b, a <= b][how as usize])
            }
            Test::Frames(every, from) => Some(n.frame % every >= from),
            _ => None,
        }).collect();
        let made: &[u8] = if n.chr.is_empty() { &n.chr_ram } else { &[] };
        let all = new || self.known != known || self.chr != made;
        let mut changed: [bool; H] = std::array::from_fn(|y| all || self.tint[y] != n.tint[y] || self.last[y] != self.lines[y]);
        // A condition may look at the lines around.
        if self.tests.iter().any(|t| matches!(t, Test::Shown { near: true, .. })) && changed.contains(&true) { changed = [true; H]; }
        let holds = |when: &[(usize, bool)], of: Option<&Sprite>, x: i32, y: i32| when.iter().all(|&(k, yes)| yes == match (known[k], &self.tests[k]) {
            (Some(b), _) => b,
            (_, Test::MirrorH) => of.is_some_and(|s| s.at & 0x40 != 0),
            (_, Test::MirrorV) => of.is_some_and(|s| s.at & 0x80 != 0),
            (_, Test::Behind) => of.is_some_and(|s| s.at & 0x20 != 0),
            (_, &Test::Shown { sprite, x: dx, y: dy, tile, colors, .. }) => self.shown(n, sprite, x + dx, y + dy, tile, colors),
            _ => false,
        });
        let find = |tile: Tile, colors: u32, of: Option<&Sprite>, x: i32, y: i32| {
            let list = |l: Option<&'_ Vec<Rule>>| l.and_then(|l| l.iter().position(|r| holds(&r.when, of, x, y)));
            let own = self.rules.get(&(tile, colors));
            match list(own) { Some(k) => own.map(|l| &l[k]), None => { let any = self.any.get(&tile); list(any).and_then(|k| any.map(|l| &l[k])) } }
        };
        let scenery = self.sceneries.iter().find(|b| holds(&b.when, None, 0, 0));
        let mut one = vec![0; wide];
        for (y, rows) in out.chunks_exact_mut(wide * s).enumerate().filter(|r| changed[r.0]) {
            let (l, ink) = (&self.lines[y], &colors[n.tint[y] as usize & 7]);
            let cells: Vec<(i32, &Rule)> = l.tiles.iter().enumerate().filter(|t| *t.1 != u32::MAX).filter_map(|(i, &t)| {
                let x = l.start + i as i32 * 8;
                Some((x, find(n.tile(t & !15), l.colors(false, t as usize & 3), None, x - M as i32, y as i32)?))
            }).collect();
            let sprites = &l.sprites[..l.n];
            let redrawn: Vec<Option<&Rule>> = sprites.iter().map(|p| find(n.tile(p.tile), l.colors(true, p.at as usize & 3), Some(p), p.x as i32, y as i32)).collect();
            let plain = cells.is_empty() && redrawn.iter().all(Option::is_none) && scenery.is_none() && !self.only;
            // Without the sprites if they are to be drawn again.
            let mut base: [u8; W] = if plain { n.fb[y * W..][..W].try_into().expect("ligne") } else { l.back };
            let mut under = [false; W];
            if !plain {
                for x in 0..W { if l.solid[x] == 0 { under[x] = true; } else if self.only { base[x] = l.pal[0]; under[x] = true; } }
                for &(x, _) in &cells { for x in x.max(l.edges.0 as i32)..(x + 8).min(l.edges.1 as i32) { base[x as usize] = l.pal[0]; under[x as usize] = true; } }
            }
            for (o, &c) in one.chunks_exact_mut(s).zip(&base) { o.fill(ink[c as usize & 63]); }
            for r in rows.chunks_exact_mut(wide) { r.copy_from_slice(&one); }
            if plain { continue; }
            // The dot `x` of the line, from the place (u, v) of a picture, turned as asked.
            let dot = |rows: &mut [u32], x: usize, i: &Image, u: i32, v: i32, light: u32, (h, w): (bool, bool)| for b in 0..s { for a in 0..s {
                let (u, v) = (u + if h { s - 1 - a } else { a } as i32, v + if w { s - 1 - b } else { b } as i32);
                if u < 0 || v < 0 || u as usize >= i.w || v as usize >= i.h { continue; }
                let c = i.dots[v as usize * i.w + u as usize];
                if c >> 24 != 0 { let o = &mut rows[b * wide + x * s + a]; *o = over(*o, lit(c, light)); }
            } };
            let straight = (false, false);
            let k = s as i32;
            if let Some(b) = scenery {
                let (left, top) = ((l.scroll.0 as f32 * b.scroll.0) as i32, (l.scroll.1 as f32 * b.scroll.1) as i32);
                for x in (M..M + 256).filter(|&x| under[x]) { dot(rows, x, &b.image, ((x - M) as i32 + left) * k + b.left, (y as i32 + top) * k + b.top, b.light, straight); }
            }
            for (x, r) in cells {
                // Whole rows at once: most of the picture goes through here.
                let (from, to) = (x.max(l.edges.0 as i32), (x + 8).min(l.edges.1 as i32));
                let i = &self.images[r.image];
                let u = r.x + (from - x) as usize * s;
                if from >= to || u >= i.w { continue; }
                let n = ((to - from) as usize * s).min(i.w - u);
                for b in 0..s {
                    let v = (r.y + l.row * s + b) * i.w + u;
                    let Some(dots) = i.dots.get(v..v + n) else { break };
                    for (o, &c) in rows[b * wide + from as usize * s..][..n].iter_mut().zip(dots) {
                        if c >> 24 == 255 && r.light == 256 { *o = c & 0xFF_FFFF; } else if c >> 24 != 0 { *o = over(*o, lit(c, r.light)); }
                    }
                }
            }
            // The first sprite with a dot there wins, even when the scenery hides it.
            let color = |p: &Sprite, i: usize| {
                let b = if p.at & 0x40 != 0 { i } else { 7 - i };
                (n.chr_at(p.tile as usize + p.row as usize) >> b & 1 | (n.chr_at(p.tile as usize + p.row as usize + 8) >> b & 1) << 1) as usize
            };
            let mut first = [usize::MAX; W];
            for (k, p) in sprites.iter().enumerate() { for i in 0..8 { let o = &mut first[(p.x as usize + M + i).min(W - 1)]; if *o == usize::MAX && color(p, i) != 0 { *o = k; } } }
            let hidden = |p: &Sprite, x: usize| p.at & 0x20 != 0 && (l.solid[x] != 0 || scenery.is_some_and(|b| !b.over));
            for (j, p) in sprites.iter().enumerate().rev() {
                for i in 0..8 {
                    let x = p.x as usize + M + i;
                    if x < l.sprite_edges.0 || x >= l.sprite_edges.1 || hidden(p, x) || first[x] < j && hidden(&sprites[first[x]], x) { continue; }
                    match redrawn[j] {
                        Some(r) => {
                            let (h, v) = (p.at & 0x40 != 0, p.at & 0x80 != 0);
                            dot(rows, x, &self.images[r.image], r.x as i32 + if h { 7 - i } else { i } as i32 * k, (r.y + p.row as usize * s) as i32, r.light, (h, v));
                        }
                        None => {
                            let c = color(p, i);
                            if c != 0 && !self.only { let c = ink[l.pal[0x10 | (p.at as usize & 3) << 2 | c] as usize & 63]; for b in 0..s { rows[b * wide + x * s..][..s].fill(c); } }
                        }
                    }
                }
            }
        }
        *self.last = *self.lines;
        (self.out, self.tint, self.known) = (out, n.tint, known);
        if self.chr != made { self.chr = made.to_vec(); }
        (wide, H * s, &self.out, changed)
    }
}

impl Line {
    fn none() -> Box<[Line; H]> { vec![Line::EMPTY; H].try_into().ok().expect("240 lignes") }
    /// Palette as written in the packs.
    fn colors(&self, sprite: bool, p: usize) -> u32 {
        let c = &self.pal[if sprite { 0x10 } else { 0 } + p * 4..];
        u32::from_be_bytes([if sprite { 0xFF } else { self.pal[0] }, c[1], c[2], c[3]])
    }
}
impl Nes {
    /// The tile at this place of the pattern memory.
    fn tile(&self, at: u32) -> Tile {
        if (at as usize) < self.chr.len() { return at as u128 / 16; }
        (0..16).fold(0, |s, i| s << 8 | self.chr_at(at as usize + i) as u128)
    }
    /// Memory, without what reading does to the console.
    fn look(&self, a: u16) -> u8 {
        match a {
            0..=0x1FFF => self.ram[a as usize & 0x7FF],
            0x2000..=0x5FFF => 0,
            0x6000..=0x7FFF => self.wram.get(self.wmap + (a & 0x1FFF) as usize).copied().unwrap_or(0),
            _ => { let o = self.prg_map[(a >> 13 & 3) as usize] + (a & 0x1FFF) as usize; self.prg.get(o).copied().unwrap_or(0) }
        }
    }
    fn look_video(&self, a: u16) -> u8 {
        match a & 0x3FFF { a @ 0..=0x1FFF => self.chr_rd(a), a @ 0x2000..=0x3EFF => self.vram[self.nt_index(a) & 0x1FFF], a => self.pal[Nes::pal_index(a)] }
    }
}

/// A pack that redraws every tile as it was must give the same picture; then one rule at a time tells them apart.
#[test]
fn a_pack_replaces_tiles() {
    // Tiles, scenery and sprites made of noise.
    let mut seed = 1u32;
    let mut noise = || { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 24) as u8 };
    let chr: &'static [u8] = Box::leak((0..0x2000).map(|_| noise()).collect());
    let prg: &'static [u8] = Box::leak(vec![0; 0x8000].into_boxed_slice());
    let mut n = Box::new(Nes::new(prg, chr, 0, 1));
    for v in n.vram.iter_mut().chain(&mut n.oam) { *v = noise(); }
    for (i, v) in n.pal.iter_mut().enumerate() { *v = (i as u8 * 7 + 1) & 0x3F; }
    (n.mask, n.ctrl, n.oam_new) = (0x1E, 0x08, true);
    let mut lines: Box<[Line; H]> = vec![Line::EMPTY; H].try_into().ok().expect("lignes");
    unsafe { n.note_lines(Some(&mut lines)); }
    for y in 0..H { n.va = ((y & 7) << 12 | (y >> 3) << 5) as u16; n.line(y); }
    // Every tile with its colours, twice as large, one below the other; the transparent dots of the scenery too.
    let colors = crate::filter::shades(&crate::COLORS);
    let (mut text, mut seen, mut dots) = ("<ver>103\n<scale>2\n<img>a.png\n".to_string(), HashMap::new(), vec![]);
    for l in lines.iter() {
        let all = l.tiles.iter().filter(|&&t| t != u32::MAX).map(|&t| (t & !15, false, t as usize & 3)).chain(l.sprites[..l.n].iter().map(|s| (s.tile, true, s.at as usize & 3)));
        for (t, sprite, p) in all {
            if seen.insert((t, l.colors(sprite, p)), ()).is_some() { continue; }
            text += &format!("<tile>0,{:X},{:08X},0,{},1,N\n", t / 16, l.colors(sprite, p), dots.len() / 16);
            for y in 0..16 { for x in 0..16 {
                let c = (chr[t as usize + y / 2] >> (7 - x / 2) & 1 | (chr[t as usize + y / 2 + 8] >> (7 - x / 2) & 1) << 1) as usize;
                let v = crate::COLORS[n.pal[if c == 0 { 0 } else { p * 4 + c + if sprite { 16 } else { 0 } }] as usize];
                dots.push(if c == 0 && sprite { 0 } else { v | 0xFF00_0000 });
            } }
        }
    }
    let png = png::plain(16, &dots);
    let read = |text: &str| { let mut p = Pack::read(|f| Some(if f == "a.png" { png.clone() } else { text.as_bytes().to_vec() })).expect("pack"); p.lines = lines.clone(); p };
    let same = |out: &[u32]| (0..W * H * 4).all(|i| out[i] == crate::COLORS[n.fb[i / (W * 2) / 2 * W + i % (W * 2) / 2] as usize]);
    let mut p = read(&text);
    assert!(p.rules.len() > 500 && same(p.draw(&n, &colors).2));
    // Conditions: never, then always.
    for (c, kept) in [("frameRange,8,8", true), ("memoryCheckConstant,10,==,0", false)] {
        let red = text.replacen("<scale>", &format!("<condition>c,{c}\n<scale>"), 1).replace("<tile>", "[!hmirror&c]<tile>").replace(",1,N", ",0,N");
        assert_eq!(same(read(&red).draw(&n, &colors).2), kept);
    }
    // Picture off: the colour behind may still change.
    for c in [0x21, 0x0F] {
        (n.mask, n.pal[0]) = (0, c);
        for y in 0..H { n.line(y); }
        p.lines = lines.clone();
        assert_eq!(p.draw(&n, &colors).2[5], crate::COLORS[c as usize]);
    }
    assert!(Pack::read(|_| Some(b"<tile>4,zz".to_vec())).is_err() && png::read(&png[..png.len() / 2]).is_none());
}
