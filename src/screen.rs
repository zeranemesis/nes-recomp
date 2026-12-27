//! The picture on the screen, in step with it: Direct3D 11, which every Windows since 8 has. A graphics card makes the filters too; without one, filter.rs does.
//! Reached by hand, through the tables of its objects: nothing to install, and the program starts without it.
use std::{ffi::c_void, mem::{size_of, zeroed}, ptr::{null, null_mut}};

type Ptr = *const c_void;
type Object = *mut c_void;
#[cfg_attr(windows, link(name = "kernel32"))]
extern "system" {
    fn LoadLibraryExA(name: *const u8, file: Ptr, how: u32) -> Ptr;
    fn GetProcAddress(m: Ptr, name: *const u8) -> Ptr;
    fn WaitForSingleObject(h: Ptr, ms: u32) -> u32;
    fn CloseHandle(h: Ptr) -> i32;
}

/// Function `n` of an object, called with it.
macro_rules! call { ($o:expr, $n:expr $(, $a:expr => $t:ty)*) => {{ let o: Object = $o; let f: unsafe extern "system" fn(Object $(, $t)*) -> i32 = std::mem::transmute(*(*(o as *const *const Ptr)).add($n)); f(o $(, $a)*) }} }

#[repr(C)]
struct Id(u32, u16, u16, [u8; 8]);
const TEXTURE: Id = Id(0x6F15AAF2, 0xD208, 0x4E89, [0x9A, 0xB4, 0x48, 0x95, 0x35, 0xD3, 0x4F, 0x9C]);
const DEVICE1: Id = Id(0x77DB970F, 0x6276, 0x48BA, [0xBA, 0x28, 0x07, 0x01, 0x43, 0xB4, 0x39, 0x2C]);
const FACTORY: Id = Id(0x7B7166EC, 0x21C7, 0x44AE, [0xB2, 0x1A, 0xC9, 0xAE, 0x32, 0x1A, 0xE3, 0x69]);
const CHAIN2: Id = Id(0xA8BE2AC4, 0x199F, 0x4946, [0xB3, 0x31, 0x79, 0x59, 0x9F, 0xB9, 0x8D, 0xE7]);

/// DXGI_SWAP_CHAIN_DESC.
#[repr(C)]
struct Chain { w: u32, h: u32, rate: [u32; 2], format: u32, order: u32, scaling: u32, samples: [u32; 2], usage: u32, count: u32, window: Ptr, windowed: i32, effect: u32, flags: u32 }
/// Red, green and blue as in `Source`, the rest being of no use.
const FORMAT: u32 = 87;
/// The chain tells when it is ready for another picture.
const WAITABLE: u32 = 0x40;
type Create = unsafe extern "system" fn(Ptr, u32, Ptr, u32, *const u32, u32, u32, *const Chain, *mut Object, *mut Object, *mut u32, *mut Object) -> i32;

/// A picture in the window: its place there, its own size, its dots; or none, for what `draw` made.
pub struct Shown<'a> { pub place: (i32, i32, i32, i32), pub size: (usize, usize), pub dots: Option<&'a [u32]> }

pub struct Screen { device: Object, context: Object, chain: Object, size: (u32, u32), flags: u32, ready: Ptr, black: Vec<u32>, /** A graphics card, and not the processor in its place. */ pub graphics: bool, card: Option<Card>, tried: bool }

/// An object let go of with its owner.
struct Own(Object);
impl Drop for Own { fn drop(&mut self) { if !self.0.is_null() { unsafe { call!(self.0, 2); } } } }

/// A picture on the card, to be read by a pass, and drawn on by another.
struct Sheet { texture: Own, read: Own, draw: Own, size: (u32, u32), format: u32 }
/// D3D11_TEXTURE2D_DESC.
#[repr(C)]
struct Texture { w: u32, h: u32, levels: u32, count: u32, format: u32, samples: [u32; 2], usage: u32, bind: u32, processor: u32, more: u32 }
impl Sheet {
    unsafe fn new(device: Object, size: (u32, u32), format: u32) -> Option<Sheet> {
        let d = Texture { w: size.0, h: size.1, levels: 1, count: 1, format, samples: [1, 0], usage: 0, bind: 0x28, processor: 0, more: 0 };
        let mut s = Sheet { texture: Own(null_mut()), read: Own(null_mut()), draw: Own(null_mut()), size, format };
        let fine = call!(device, 5, &d => *const Texture, null() => Ptr, &mut s.texture.0 => *mut Object) >= 0
            && call!(device, 7, s.texture.0 => Object, null() => Ptr, &mut s.read.0 => *mut Object) >= 0
            && call!(device, 9, s.texture.0 => Object, null() => Ptr, &mut s.draw.0 => *mut Object) >= 0;
        fine.then_some(s)
    }
    /// The same again, or a new one when the size changed.
    unsafe fn fit<'a>(all: &'a mut Option<Sheet>, device: Object, size: (u32, u32), format: u32) -> Option<&'a Sheet> {
        if all.as_ref().is_none_or(|s| s.size != size || s.format != format) { *all = Sheet::new(device, size, format); }
        all.as_ref()
    }
}
/// The passes of filter.hlsl.
#[derive(Clone, Copy)]
enum Pass { Sharp, Last, Smooth, Halo, Tube, Roll }
const PASSES: [&std::ffi::CStr; 6] = [c"sharp", c"last", c"smooth", c"halo", c"tube", c"roll"];
/// How bright a picture stays when the beam of a television is imitated: brighter, moving things blur again.
const LIGHT: f32 = 0.75;
struct Card { over: Own, passes: Vec<Own>, sizes: Own, game: Option<Sheet>, middle: Option<Sheet>, out: Option<Sheet>, /** For `roll`: the picture shown before, and what goes on the screen. */ past: Option<Sheet>, beam: Option<Sheet>, copy: Option<(Own, (u32, u32))> }
impl Card {
    /// The compiler is part of Windows, since 8.1.
    unsafe fn new(device: Object) -> Option<Card> {
        let m = LoadLibraryExA(c"d3dcompiler_47.dll".as_ptr().cast(), null(), 0x800);
        if m.is_null() { return None; }
        let f = GetProcAddress(m, c"D3DCompile".as_ptr().cast());
        if f.is_null() { return None; }
        type Compile = unsafe extern "system" fn(*const u8, usize, Ptr, Ptr, Ptr, *const i8, *const u8, u32, u32, *mut Object, *mut Object) -> i32;
        let compile = std::mem::transmute::<Ptr, Compile>(f);
        let make = |name: &std::ffi::CStr, kind: &std::ffi::CStr, n: usize| -> Option<Own> {
            let text = include_str!("filter.hlsl");
            let (mut code, mut said, mut shader) = (Own(null_mut()), Own(null_mut()), Own(null_mut()));
            let e = compile(text.as_ptr(), text.len(), null(), null(), null(), name.as_ptr().cast(), kind.as_ptr().cast(), 0, 0, &mut code.0, &mut said.0);
            let bytes = |b: Object| { let f: unsafe extern "system" fn(Object) -> usize = std::mem::transmute(*(*(b as *const *const Ptr)).add(3)); let g: unsafe extern "system" fn(Object) -> usize = std::mem::transmute(*(*(b as *const *const Ptr)).add(4)); (f(b), g(b)) };
            if e < 0 || code.0.is_null() {
                if !said.0.is_null() { let (at, len) = bytes(said.0); eprintln!("{}", String::from_utf8_lossy(std::slice::from_raw_parts(at as *const u8, len))); }
                return None;
            }
            let (at, len) = bytes(code.0);
            (call!(device, n, at => usize, len => usize, null() => Ptr, &mut shader.0 => *mut Object) >= 0).then_some(shader)
        };
        let over = make(c"all_over", c"vs_4_0", 12)?;
        let passes = PASSES.iter().map(|n| make(n, c"ps_4_0", 15)).collect::<Option<Vec<_>>>()?;
        let mut sizes = Own(null_mut());
        // D3D11_BUFFER_DESC: 48 bytes of constants.
        if call!(device, 3, &[48, 0, 4, 0, 0, 0] => *const [u32; 6], null() => Ptr, &mut sizes.0 => *mut Object) < 0 { return None; }
        Some(Card { over, passes, sizes, game: None, middle: None, out: None, past: None, beam: None, copy: None })
    }
    unsafe fn pass(&self, context: Object, pass: Pass, [a, b]: [&Option<Sheet>; 2], to: &Sheet) {
        let none = [null_mut::<c_void>(); 2];
        // What is drawn on cannot be read meanwhile.
        call!(context, 8, 0 => u32, 2 => u32, &none => *const [Object; 2]);
        call!(context, 33, 1 => u32, &to.draw.0 => *const Object, null_mut() => Object);
        let read = |s: &Option<Sheet>| s.as_ref().filter(|s| s.read.0 != to.read.0).map_or(null_mut(), |s| s.read.0);
        call!(context, 8, 0 => u32, 2 => u32, &[read(a), read(b)] => *const [Object; 2]);
        call!(context, 44, 1 => u32, &[0.0, 0.0, to.size.0 as f32, to.size.1 as f32, 0.0, 1.0] => *const [f32; 6]);
        call!(context, 24, 4 => u32);
        call!(context, 11, self.over.0 => Object, null() => Ptr, 0 => u32);
        call!(context, 9, self.passes[pass as usize].0 => Object, null() => Ptr, 0 => u32);
        call!(context, 16, 0 => u32, 1 => u32, &self.sizes.0 => *const Object);
        call!(context, 13, 3 => u32, 0 => u32);
        call!(context, 33, 0 => u32, null() => Ptr, null_mut() => Object);
    }
    unsafe fn tell(&self, context: Object, sizes: &[f32; 12]) { call!(context, 48, self.sizes.0 => Object, 0 => u32, null() => Ptr, sizes => *const [f32; 12], 0 => u32, 0 => u32); }
    /// `kind`: number in `filter::names`; `force`: out of 256, how much xBR smooths.
    unsafe fn draw(&mut self, device: Object, context: Object, (kind, force): (u8, u32), dots: &[u32], from: (u32, u32), to: (u32, u32)) -> Option<()> {
        use crate::filter::{CURVED, GRID, SMOOTH, TUBE};
        assert!(dots.len() >= from.0 as usize * from.1 as usize);
        let game = Sheet::fit(&mut self.game, device, from, FORMAT)?;
        call!(context, 48, game.texture.0 => Object, 0 => u32, null() => Ptr, dots.as_ptr() => *const u32, from.0 * 4 => u32, 0 => u32);
        // As in filter.rs: too small for lines to be seen.
        let kind = if matches!(kind, TUBE | CURVED) && to.1 < 2 * from.1 || kind == GRID && to.1 < 3 * from.1 { 0 } else { kind };
        // Halves keep the darkest light.
        let (first, size, format, last) = match kind { SMOOTH => (Some(Pass::Smooth), (from.0 * 4, from.1 * 4), FORMAT, Pass::Last), TUBE | CURVED => (Some(Pass::Halo), from, 10, Pass::Tube), _ => (None, from, FORMAT, Pass::Sharp) };
        let sizes = [from.0 as f32, from.1 as f32, to.0 as f32, to.1 as f32, size.0 as f32, size.1 as f32, (kind == CURVED) as u8 as f32, (kind == GRID) as u8 as f32, force as f32 / 256.0, 0.0, 1.0, 1.0];
        self.tell(context, &sizes);
        if let Some(p) = first { Sheet::fit(&mut self.middle, device, size, format)?; self.pass(context, p, [&self.game, &None], self.middle.as_ref()?); }
        std::mem::swap(&mut self.out, &mut self.past);
        Sheet::fit(&mut self.out, device, to, FORMAT)?;
        self.pass(context, last, [&self.game, &self.middle], self.out.as_ref()?);
        Some(())
    }
    /// What goes on the screen at its refresh `turn` of `turns` for one picture: the part that the beam lights.
    unsafe fn roll(&mut self, device: Object, context: Object, turn: u32, turns: u32) -> Option<()> {
        let size = self.out.as_ref()?.size;
        // The first picture has none before it.
        let before = if self.past.as_ref().is_some_and(|p| p.size == size) { &self.past } else { &self.out };
        self.tell(context, &[1.0, 1.0, size.0 as f32, size.1 as f32, 1.0, 1.0, 0.0, 0.0, 0.0, turn as f32, turns as f32, LIGHT]);
        Sheet::fit(&mut self.beam, device, size, FORMAT)?;
        self.pass(context, Pass::Roll, [&self.out, before], self.beam.as_ref()?);
        Some(())
    }
    /// What `draw` made, in memory.
    unsafe fn read(&mut self, device: Object, context: Object, to: &mut Vec<u32>) -> Option<()> {
        let out = self.out.as_ref()?;
        let (w, h) = out.size;
        if self.copy.as_ref().is_none_or(|c| c.1 != out.size) {
            let d = Texture { w, h, levels: 1, count: 1, format: FORMAT, samples: [1, 0], usage: 3, bind: 0, processor: 0x20000, more: 0 };
            let mut t = Own(null_mut());
            if call!(device, 5, &d => *const Texture, null() => Ptr, &mut t.0 => *mut Object) < 0 { return None; }
            self.copy = Some((t, out.size));
        }
        let copy = self.copy.as_ref()?.0.0;
        call!(context, 47, copy => Object, out.texture.0 => Object);
        #[repr(C)]
        struct Mapped { at: *const u8, row: u32, deep: u32 }
        let mut m = Mapped { at: null(), row: 0, deep: 0 };
        if call!(context, 14, copy => Object, 0 => u32, 1 => u32, 0 => u32, &mut m => *mut Mapped) < 0 { return None; }
        to.clear();
        for y in 0..h as usize { to.extend(std::slice::from_raw_parts(m.at.add(y * m.row as usize) as *const u32, w as usize).iter().map(|c| c & 0xFFFFFF)); }
        call!(context, 15, copy => Object, 0 => u32);
        Some(())
    }
}

impl Screen {
    pub unsafe fn open(window: Ptr) -> Option<Screen> {
        // From the folder of Windows only.
        let m = LoadLibraryExA(c"d3d11.dll".as_ptr().cast(), null(), 0x800);
        if m.is_null() { return None; }
        let f = GetProcAddress(m, c"D3D11CreateDeviceAndSwapChain".as_ptr().cast());
        if f.is_null() { return None; }
        let create = std::mem::transmute::<Ptr, Create>(f);
        // The graphics card, or else the processor in its place; first the chain with the shortest wait.
        for (kind, flags) in [(1, WAITABLE), (1, 0), (5, WAITABLE), (5, 0)] {
            let desc = Chain { w: 0, h: 0, rate: [0; 2], format: FORMAT, order: 0, scaling: 0, samples: [1, 0], usage: 0x20, count: 2, window, windowed: 1, effect: 4, flags };
            let mut s = Screen { device: null_mut(), context: null_mut(), chain: null_mut(), size: (0, 0), flags, ready: null(), black: vec![], graphics: kind == 1, card: None, tried: false };
            // Levels 11.0 to 9.1.
            let levels = [0xB000, 0xA100, 0xA000, 0x9300, 0x9200, 0x9100];
            let e = create(null(), kind, null(), 0, levels.as_ptr(), levels.len() as u32, 7, &desc, &mut s.chain, &mut s.device, null_mut(), &mut s.context);
            if e < 0 || s.chain.is_null() || s.context.is_null() { continue; }
            s.settle(window);
            return Some(s);
        }
        None
    }
    /// One picture in advance and no more; and Alt+Enter stays ours.
    unsafe fn settle(&mut self, window: Ptr) {
        let mut o: Object = null_mut();
        // The one that Windows makes up without a card is of Microsoft.
        if call!(self.device, 0, &DEVICE1 => *const Id, &mut o => *mut Object) >= 0 {
            let (mut a, mut d) = (Own(null_mut()), [0u32; 80]);
            if call!(o, 7, &mut a.0 => *mut Object) >= 0 && call!(a.0, 8, &mut d => *mut [u32; 80]) >= 0 { self.graphics &= d[64] != 0x1414; }
            call!(o, 2);
        }
        if self.flags & WAITABLE != 0 && call!(self.chain, 0, &CHAIN2 => *const Id, &mut o => *mut Object) >= 0 {
            call!(o, 31, 1 => u32);
            let f: unsafe extern "system" fn(Object) -> Ptr = std::mem::transmute(*(*(o as *const *const Ptr)).add(33));
            self.ready = f(o);
            call!(o, 2);
        } else if call!(self.device, 0, &DEVICE1 => *const Id, &mut o => *mut Object) >= 0 { call!(o, 12, 1 => u32); call!(o, 2); }
        if call!(self.chain, 6, &FACTORY => *const Id, &mut o => *mut Object) >= 0 { call!(o, 8, window => Ptr, 3 => u32); call!(o, 2); }
    }
    /// Makes the filter `kind` on the graphics card: false if it cannot.
    pub unsafe fn draw(&mut self, kind: (u8, u32), dots: &[u32], from: (usize, usize), to: (usize, usize)) -> bool {
        if !self.tried { self.tried = true; self.card = Card::new(self.device); }
        let two = |s: (usize, usize)| (s.0 as u32, s.1 as u32);
        let done = self.card.as_mut().is_some_and(|c| c.draw(self.device, self.context, kind, dots, two(from), two(to)).is_some());
        // A size it refuses, or a card that is gone: no use asking each time.
        if !done { self.card = None; }
        done
    }
    /// Something was drawn over the picture that `draw` made: it goes back to the card.
    pub unsafe fn write(&mut self, dots: &[u32]) {
        let Some(o) = self.card.as_ref().and_then(|c| c.out.as_ref()) else { return };
        assert!(dots.len() >= o.size.0 as usize * o.size.1 as usize);
        call!(self.context, 48, o.texture.0 => Object, 0 => u32, null() => Ptr, dots.as_ptr() => *const u32, o.size.0 * 4 => u32, 0 => u32);
    }
    pub unsafe fn read(&mut self, to: &mut Vec<u32>) -> bool { self.card.as_mut().is_some_and(|c| c.read(self.device, self.context, to).is_some()) }
    /// Whether `wait` knows when that is.
    pub fn tells(&self) -> bool { !self.ready.is_null() }
    /// Until the screen can take one more picture.
    pub unsafe fn wait(&self) { if !self.ready.is_null() { WaitForSingleObject(self.ready, 100); } }
    /// Shows a picture, black around it. `every`: how many times the screen shows it, or 0 not to wait for the screen.
    /// `beam`: as on a television, when the screen shows it several times.
    /// False once the graphics card is gone: its driver was replaced, for instance.
    pub unsafe fn show(&mut self, (cw, ch): (i32, i32), p: &Shown, every: u32, beam: bool) -> bool {
        if beam && every > 1 && p.dots.is_none() {
            for k in 0..every {
                if k > 0 { self.wait(); }
                if self.card.as_mut().is_none_or(|c| c.roll(self.device, self.context, k, every).is_none()) || !self.once((cw, ch), p, 1, true) { return false; }
            }
            return true;
        }
        self.once((cw, ch), p, every, false)
    }
    unsafe fn once(&mut self, (cw, ch): (i32, i32), p: &Shown, every: u32, beam: bool) -> bool {
        // A picture smaller than its place: all is made as small, and Windows stretches the whole.
        let (x, y, w, h) = p.place;
        let (pw, ph) = (p.size.0 as i32, p.size.1 as i32);
        let to = |v: i32, part: i32, all: i32| (v as i64 * part as i64 / all as i64) as i32;
        let (x, y) = (to(x, pw, w), to(y, ph, h));
        let size = (to(cw, pw, w).max(x + pw) as u32, to(ch, ph, h).max(y + ph) as u32);
        if size != self.size {
            if call!(self.chain, 13, 0 => u32, size.0 => u32, size.1 => u32, 0 => u32, self.flags => u32) < 0 { return false; }
            self.size = size;
            self.black = vec![0; size.0 as usize * size.1 as usize];
        }
        let mut back: Object = null_mut();
        if call!(self.chain, 9, 0 => u32, &TEXTURE => *const Id, &mut back => *mut Object) < 0 { return false; }
        let (sw, sh) = (size.0 as i32, size.1 as i32);
        for (l, t, r, b) in [(0, 0, x, sh), (x + pw, 0, sw, sh), (x, 0, x + pw, y), (x, y + ph, x + pw, sh)] { if l < r && t < b { self.lay(back, [l, t, r, b], &self.black, sw); } }
        match (p.dots, self.card.as_ref().and_then(|c| if beam { c.beam.as_ref() } else { c.out.as_ref() })) {
            (Some(d), _) => self.lay(back, [x, y, x + pw, y + ph], d, pw),
            (None, Some(o)) => { call!(self.context, 46, back => Object, 0 => u32, x as u32 => u32, y as u32 => u32, 0 => u32, o.texture.0 => Object, 0 => u32, null() => Ptr); }
            _ => {}
        }
        call!(back, 2);
        call!(self.chain, 8, every => u32, 0 => u32) >= 0
    }
    unsafe fn lay(&self, back: Object, [l, t, r, b]: [i32; 4], dots: &[u32], wide: i32) {
        assert!(dots.len() >= wide as usize * (b - t) as usize);
        let area = [l, t, 0, r, b, 1];
        call!(self.context, 48, back => Object, 0 => u32, &area => *const [i32; 6], dots.as_ptr() => *const u32, wide as u32 * 4 => u32, 0 => u32);
    }
}
impl Drop for Screen {
    fn drop(&mut self) { self.card = None; unsafe { if !self.ready.is_null() { CloseHandle(self.ready); } for o in [self.chain, self.context, self.device] { if !o.is_null() { call!(o, 2); } } } }
}

/// Pictures a second of a screen, by its name, as Windows rounds it; 0 if it does not say.
pub unsafe fn rate(name: &[u16; 32]) -> u32 {
    #[cfg_attr(windows, link(name = "user32"))]
    extern "system" { fn EnumDisplaySettingsW(name: *const u16, mode: u32, out: *mut Mode) -> i32; }
    /// DEVMODEW.
    #[repr(C)]
    struct Mode { name: [u16; 32], version: [u16; 2], size: u16, extra: u16, what: [u32; 5], print: [u16; 5], form: [u16; 32], log: u16, bits: u32, w: u32, h: u32, flags: u32, rate: u32, more: [u32; 8] }
    const _: () = assert!(size_of::<Mode>() == 220 && std::mem::offset_of!(Mode, rate) == 184);
    let mut m: Mode = zeroed();
    m.size = 220;
    if EnumDisplaySettingsW(name.as_ptr(), u32::MAX, &mut m) == 0 { return 0; }
    // 0 and 1 stand for the usual one.
    if m.rate < 2 { 0 } else { m.rate }
}

/// How many times a screen of `rate` shows each picture of a game that makes `own` a second; 0 if they do not go together.
pub fn every(rate: u32, own: f64) -> u32 {
    // 59 is 59.94, 119 is 119.88.
    let rate = if rate % 10 == 9 { (rate + 1) as f64 / 1.001 } else { rate as f64 };
    let n = (rate / own).round();
    if (1.0..=4.0).contains(&n) && (rate / n / own - 1.0).abs() < 0.015 { n as u32 } else { 0 }
}

/// The time between two pictures when the screen decides of it.
pub struct Pace { pub real: f64, own: f64, quick: u32, last: std::time::Instant }
impl Pace {
    pub fn new(period: f64) -> Pace { Pace { real: period, own: period, quick: 0, last: std::time::Instant::now() } }
    /// Another picture went; false when the screen does not do what it said: window hidden, driver told not to wait, another rate.
    pub fn beat(&mut self, period: f64) -> bool {
        let now = std::time::Instant::now();
        let t = (now - self.last).as_secs_f64();
        self.last = now;
        self.follow(t, period)
    }
    fn follow(&mut self, t: f64, period: f64) -> bool {
        // Another game, or the menus.
        if self.own != period { (self.own, self.real) = (period, period); }
        // A picture that came late says nothing of the screen.
        if (0.7..1.3).contains(&(t / period)) { self.real += (t - self.real) / 256.0; }
        self.quick = if t < period * 0.6 { self.quick + 1 } else { 0 };
        self.quick < 8 && (self.real / period - 1.0).abs() < 0.025
    }
}

#[test]
fn games_and_screens() {
    let (us, eu) = (59.92, 49.70);
    assert_eq!([59, 60, 119, 120, 180, 240].map(|r| every(r, us)), [1, 1, 2, 2, 3, 4]);
    assert_eq!([0, 50, 75, 100, 144, 165, 360].map(|r| every(r, us)), [0; 7]);
    assert_eq!([50, 60, 100, 144, 200].map(|r| every(r, eu)), [1, 0, 2, 0, 4]);
    let (mut p, own) = (Pace::new(1.0 / us), 1.0 / us);
    for k in 0..3000 { assert!(p.follow(if k % 50 == 0 { 2.0 / 60.0 } else { 1.0 / 60.0 + (k % 3) as f64 * 1e-4 - 1e-4 }, own)); }
    assert!((p.real * 60.0 - 1.0).abs() < 0.001, "{}", p.real);
    assert!((0..7).all(|_| p.follow(0.001, own)) && !p.follow(0.001, own) && p.follow(own, own));
    // A screen of 75 pictures that says 60.
    assert!((0..200).any(|_| !p.follow(1.0 / 75.0, own)));
}

/// Where Windows has Direct3D, card or not, filter.hlsl does what filter.rs does.
#[test]
fn a_card_makes_the_same_picture() {
    use crate::filter::{Filter, Source, CURVED, GRID, SMOOTH, TUBE};
    #[cfg_attr(windows, link(name = "user32"))]
    extern "system" { fn CreateWindowExA(ex: u32, class: *const u8, title: Ptr, style: u32, x: i32, y: i32, w: i32, h: i32, parent: Ptr, menu: Ptr, inst: Ptr, p: Ptr) -> Ptr; }
    unsafe {
        let window = CreateWindowExA(0, c"STATIC".as_ptr().cast(), null(), 0, 0, 0, 600, 500, null(), null(), null(), null());
        let Some(mut s) = Screen::open(window) else { return eprintln!("pas de Direct3D ici") };
        // Slopes, discs, fine dots, and noise of a few colours.
        let (w, h) = (64usize, 48usize);
        let mut seed = 7u32;
        let dots: Vec<u32> = (0..w * h).map(|k| { let (x, y) = (k % w, k / w); seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345); if x < 20 { if x + y > 30 { 0x00AA00 } else { 0x55AAFF } } else if x < 40 { if x.abs_diff(30).pow(2) + y.abs_diff(20).pow(2) < 60 { 0xFFAA00 } else { 0x000055 } } else { [0, 0xFFFFFF, 0xAA0000, 0x5555AA][seed as usize >> 16 & 3] } }).collect();
        let source = Source { dots: &dots, stride: w, sub: w, w, h, scale: &[(1, 1); 48] };
        for to in [(512, 384), (555, 401)] {
            for kind in [0, SMOOTH, GRID, TUBE, CURVED] {
                let mut card = vec![];
                assert!(s.draw((kind, 256), &dots, (w, h), to) && s.read(&mut card), "{kind}");
                let mut f = Filter::default();
                let (_, _, ours) = f.apply(kind, &source, to);
                let far = |a: u32, b: u32| (0..3).map(|k| (a >> (8 * k) & 255).abs_diff(b >> (8 * k) & 255)).max().unwrap();
                let off = card.iter().zip(ours.iter()).filter(|(&a, &b)| far(a, b) > 16).count();
                // The television is another one: about as bright as the game.
                if matches!(kind, TUBE | CURVED) { let sum = |d: &[u32]| d.iter().map(|&c| (c >> 8 & 255) as f64).sum::<f64>() / d.len() as f64; let (a, b) = (sum(&card), sum(f.apply(0, &source, to).2)); println!("{kind} {to:?}: {a:.1} pour {b:.1}"); assert!(a > b * 0.75 && a < b * 1.15, "{kind} {a} {b}"); }
                else { assert!(off * 200 < card.len(), "{kind} {to:?}: {off} de {}", card.len()); }
                assert!(s.show((600, 500), &Shown { place: (10, 20, to.0 as i32, to.1 as i32), size: to, dots: None }, 0, false));
            }
            // The refreshes of a picture that does not move add up to it, a little darker.
            let mut sum = vec![0.0f32; to.0 * to.1];
            assert!(s.draw((0, 256), &dots, (w, h), to));
            assert!(s.draw((0, 256), &dots, (w, h), to));
            let mut whole = vec![];
            assert!(s.read(&mut whole));
            let light = |c: u32| ((c >> 8 & 255) as f32 / 255.0).powf(2.4);
            for k in 0..4 {
                let c = s.card.as_mut().unwrap();
                c.roll(s.device, s.context, k, 4).unwrap();
                std::mem::swap(&mut c.out, &mut c.beam);
                let mut part = vec![];
                assert!(s.read(&mut part));
                let c = s.card.as_mut().unwrap();
                std::mem::swap(&mut c.out, &mut c.beam);
                for (s, &c) in sum.iter_mut().zip(&part) { *s += light(c) / 4.0; }
            }
            assert!(sum.iter().zip(&whole).all(|(&s, &c)| (s - light(c) * LIGHT).abs() < 0.02));
        }
    }
}
