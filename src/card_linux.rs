//! The filters of `filter.glsl` and the picture on the screen, by OpenGL: what `screen.rs` does with Direct3D.
use crate::linux::{gl::{Gl, Program, Sheet, To}, Ptr};

#[derive(Clone, Copy)]
enum Pass { Sharp, Last, Smooth, Halo, Tube, Roll }
const PASSES: [&str; 6] = ["sharp", "last", "xbr", "halo", "tube", "roll"];
/// How bright a picture stays when the beam of a television is imitated, as in `screen.rs`.
const LIGHT: f32 = 0.75;
/// `past` and `beam`: for `roll`, the picture shown before and what goes on the screen. `paper`: a picture made elsewhere.
pub struct Card { gl: Gl, passes: Option<Vec<Program>>, tried: bool, game: Sheet, middle: Sheet, out: Sheet, past: Sheet, beam: Sheet, paper: Sheet }

impl Card {
    pub unsafe fn open(window: Ptr) -> Option<Card> {
        Some(Card { gl: Gl::open(window)?, passes: None, tried: false, game: Sheet::default(), middle: Sheet::default(), out: Sheet::default(), past: Sheet::default(), beam: Sheet::default(), paper: Sheet::default() })
    }
    pub fn graphics(&self) -> bool { self.gl.graphics }
    /// Makes the filter `kind` (see `filter::names`): false if the card cannot. `force`: out of 256, how much xBR smooths.
    pub unsafe fn draw(&mut self, (kind, force): (u8, u32), dots: &[u32], from: (usize, usize), to: (usize, usize)) -> bool {
        use crate::filter::{CURVED, GRID, SMOOTH, TUBE};
        let g = &self.gl;
        if !self.tried { self.tried = true; self.passes = PASSES.iter().map(|n| g.program(&include_str!("filter.glsl").replace("PASS(", &format!("{n}(")))).collect(); }
        let Some(passes) = &self.passes else { return false };
        let two = |s: (usize, usize)| (s.0 as i32, s.1 as i32);
        let (from, to) = (two(from), two(to));
        // As in filter.rs: too small for lines to be seen.
        let kind = if matches!(kind, TUBE | CURVED) && to.1 < 2 * from.1 || kind == GRID && to.1 < 3 * from.1 { 0 } else { kind };
        let (first, size, light, last) = match kind { SMOOTH => (Some(Pass::Smooth), (from.0 * 4, from.1 * 4), false, Pass::Last), TUBE | CURVED => (Some(Pass::Halo), from, true, Pass::Tube), _ => (None, from, false, Pass::Sharp) };
        let known = [[from.0 as f32, from.1 as f32, to.0 as f32, to.1 as f32], [size.0 as f32, size.1 as f32, (kind == CURVED) as u8 as f32, (kind == GRID) as u8 as f32], [force as f32 / 256.0, 0.0, 1.0, 1.0]];
        if !g.fit(&mut self.game, from, false) { return false; }
        g.write(&self.game, dots);
        if let Some(p) = first { if !g.fit(&mut self.middle, size, light) { return false; } g.pass(&passes[p as usize], &[&self.game], &known, To::Sheet(&self.middle), false); }
        std::mem::swap(&mut self.out, &mut self.past);
        if !g.fit(&mut self.out, to, false) { return false; }
        let both = [&self.game, &self.middle];
        g.pass(&passes[last as usize], if first.is_some() { &both } else { &both[..1] }, &known, To::Sheet(&self.out), false);
        true
    }
    /// What goes on the screen at its refresh `turn` of `turns` for one picture: the part that the beam lights.
    pub unsafe fn roll(&mut self, turn: u32, turns: u32) -> bool {
        let (g, size) = (&self.gl, self.out.size);
        let Some(passes) = self.passes.as_ref().filter(|_| size.0 > 0) else { return false };
        if !g.fit(&mut self.beam, size, false) { return false; }
        // The first picture has none before it.
        let before = if self.past.size == size { &self.past } else { &self.out };
        g.pass(&passes[Pass::Roll as usize], &[&self.out, before], &[[1.0, 1.0, size.0 as f32, size.1 as f32], [1.0, 1.0, 0.0, 0.0], [0.0, turn as f32, turns as f32, LIGHT]], To::Sheet(&self.beam), false);
        true
    }
    /// Something was drawn over the picture that `draw` made: it goes back to the card.
    pub unsafe fn write(&mut self, dots: &[u32]) { if self.out.size.0 > 0 { self.gl.write(&self.out, dots); } }
    /// What `draw` made, in memory.
    pub unsafe fn read(&mut self, to: &mut Vec<u32>) -> bool { if self.out.size.0 > 0 { self.gl.read(&self.out, to); } self.out.size.0 > 0 }
    /// Until what was shown is on the screen.
    pub unsafe fn wait(&self) { self.gl.finish(); }
    /// Shows a picture at its place in a window `tall` dots high, black around it: `dots` of this size, or what `draw` made, or its part that `roll` lit.
    /// `every`: how many times the screen shows it, or 0 not to wait for the screen.
    pub unsafe fn show(&mut self, tall: i32, place: (i32, i32, i32, i32), dots: Option<(&[u32], (usize, usize))>, every: u32, beam: bool) -> bool {
        let g = &mut self.gl;
        if let Some((d, size)) = dots { if !g.fit(&mut self.paper, (size.0 as i32, size.1 as i32), false) { return false; } g.write(&self.paper, d); }
        let sheet = if dots.is_some() { &self.paper } else if beam { &self.beam } else { &self.out };
        for _ in 0..every.max(1) {
            g.black();
            if sheet.size.0 > 0 { g.put(sheet, place, tall); }
            g.show(every > 0);
        }
        true
    }
    /// For the tests: what `roll` made instead of what `draw` made, and back.
    #[cfg(test)]
    pub fn turn_over(&mut self) { std::mem::swap(&mut self.out, &mut self.beam); }
}
