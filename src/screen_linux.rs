//! The picture on the screen, in step with it, on Linux: the same as `screen.rs`, by OpenGL.
#[path = "card_linux.rs"]
mod card;
use card::Card;
#[allow(dead_code)]
#[path = "screen.rs"]
mod windows;
pub use windows::{every, rate, Pace, Shown};

pub struct Screen { card: Card, /** A graphics card, and not the processor in its place. */ pub graphics: bool }
impl Screen {
    pub unsafe fn open(window: crate::linux::Ptr) -> Option<Screen> { let card = Card::open(window)?; Some(Screen { graphics: card.graphics(), card }) }
    pub unsafe fn draw(&mut self, kind: (u8, u32), dots: &[u32], from: (usize, usize), to: (usize, usize)) -> bool { self.card.draw(kind, dots, from, to) }
    pub unsafe fn write(&mut self, dots: &[u32]) { self.card.write(dots); }
    pub unsafe fn read(&mut self, to: &mut Vec<u32>) -> bool { self.card.read(to) }
    /// Not known here: the buttons are read at once, as `late.rs` wants it then.
    pub fn tells(&self) -> bool { false }
    pub unsafe fn wait(&self) { self.card.wait(); }
    pub unsafe fn show(&mut self, (_, ch): (i32, i32), p: &Shown, every: u32, beam: bool) -> bool {
        if beam && every > 1 && p.dots.is_none() { return (0..every).all(|k| self.card.roll(k, every) && self.card.show(ch, p.place, None, 1, true)); }
        self.card.show(ch, p.place, p.dots.map(|d| (d, p.size)), every, false)
    }
}

/// filter.glsl does what filter.rs does: the test of `screen.rs`, where there is a screen.
#[test]
fn a_card_makes_the_same_picture() {
    use crate::filter::{Filter, Source, CURVED, GRID, SMOOTH, TUBE};
    if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() { return eprintln!("pas d'ecran ici"); }
    unsafe {
        let mut s = Screen::open(crate::linux::window(600, 500)).expect("pas d'OpenGL 3.3 ici");
        // Slopes, discs, fine dots, and noise of a few colours.
        let (w, h) = (64usize, 48usize);
        let mut seed = 7u32;
        let dots: Vec<u32> = (0..w * h).map(|k| { let (x, y) = (k % w, k / w); seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345); if x < 20 { if x + y > 30 { 0x00AA00 } else { 0x55AAFF } } else if x < 40 { if x.abs_diff(30).pow(2) + y.abs_diff(20).pow(2) < 60 { 0xFFAA00 } else { 0x000055 } } else { [0, 0xFFFFFF, 0xAA0000, 0x5555AA][seed as usize >> 16 & 3] } }).collect();
        let source = Source { dots: &dots, stride: w, sub: w, left: 0, w, h, scale: &[(1, 1); 48] };
        for to in [(512, 384), (555, 401)] {
            for kind in [0, SMOOTH, GRID, TUBE, CURVED] {
                let mut card = vec![];
                assert!(s.draw((kind, 256), &dots, (w, h), to) && s.read(&mut card), "{kind}");
                let mut f = Filter::default();
                let (_, _, ours) = f.apply(kind, &source, to);
                let far = |a: u32, b: u32| (0..3).map(|k| (a >> (8 * k) & 255).abs_diff(b >> (8 * k) & 255)).max().unwrap();
                let off = card.iter().zip(ours.iter()).filter(|(&a, &b)| far(a, b) > 16).count();
                if matches!(kind, TUBE | CURVED) { let sum = |d: &[u32]| d.iter().map(|&c| (c >> 8 & 255) as f64).sum::<f64>() / d.len() as f64; let (a, b) = (sum(&card), sum(f.apply(0, &source, to).2)); println!("{kind} {to:?}: {a:.1} pour {b:.1}"); assert!(a > b * 0.75 && a < b * 1.25, "{kind} {a} {b}"); }
                else { assert!(off * 200 < card.len(), "{kind} {to:?}: {off} de {}", card.len()); }
                assert!(s.show((600, 500), &Shown { place: (10, 20, to.0 as i32, to.1 as i32), size: to, dots: None }, 0, false));
            }
            // The refreshes of a picture that does not move add up to it, a little darker.
            let mut sum = vec![0.0f32; to.0 * to.1];
            for _ in 0..2 { assert!(s.draw((0, 256), &dots, (w, h), to)); }
            let (mut whole, mut part) = (vec![], vec![]);
            assert!(s.read(&mut whole));
            let light = |c: u32| ((c >> 8 & 255) as f32 / 255.0).powf(2.4);
            for k in 0..4 {
                assert!(s.card.roll(k, 4));
                s.card.turn_over();
                assert!(s.read(&mut part));
                s.card.turn_over();
                for (s, &c) in sum.iter_mut().zip(&part) { *s += light(c) / 4.0; }
            }
            assert!(sum.iter().zip(&whole).all(|(&s, &c)| (s - light(c) * 0.75).abs() < 0.02));
        }
    }
}
