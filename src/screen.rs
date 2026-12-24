//! The picture on the screen, in step with it: Direct3D 11, which every Windows since 8 has. No effect is asked of the graphics card, only to show.
//! Reached by hand, through the tables of its objects: nothing to install, and the program starts without it.
use std::{ffi::c_void, mem::{size_of, zeroed}, ptr::{null, null_mut}};

type Ptr = *const c_void;
type Object = *mut c_void;
#[link(name = "kernel32")]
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

/// A picture in the window: its place there, its own size, its dots.
pub struct Shown<'a> { pub place: (i32, i32, i32, i32), pub size: (usize, usize), pub dots: &'a [u32] }

pub struct Screen { device: Object, context: Object, chain: Object, size: (u32, u32), flags: u32, ready: Ptr, black: Vec<u32>, pub graphics: bool }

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
            let mut s = Screen { device: null_mut(), context: null_mut(), chain: null_mut(), size: (0, 0), flags, ready: null(), black: vec![], graphics: kind == 1 };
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
        if self.flags & WAITABLE != 0 && call!(self.chain, 0, &CHAIN2 => *const Id, &mut o => *mut Object) >= 0 {
            call!(o, 31, 1 => u32);
            let f: unsafe extern "system" fn(Object) -> Ptr = std::mem::transmute(*(*(o as *const *const Ptr)).add(33));
            self.ready = f(o);
            call!(o, 2);
        } else if call!(self.device, 0, &DEVICE1 => *const Id, &mut o => *mut Object) >= 0 { call!(o, 12, 1 => u32); call!(o, 2); }
        if call!(self.chain, 6, &FACTORY => *const Id, &mut o => *mut Object) >= 0 { call!(o, 8, window => Ptr, 3 => u32); call!(o, 2); }
    }
    /// Until the screen can take one more picture.
    pub unsafe fn wait(&self) { if !self.ready.is_null() { WaitForSingleObject(self.ready, 100); } }
    /// Shows a picture, black around it. `every`: how many times the screen shows it, or 0 not to wait for the screen.
    /// False once the graphics card is gone: its driver was replaced, for instance.
    pub unsafe fn show(&mut self, (cw, ch): (i32, i32), p: &Shown, every: u32) -> bool {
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
        self.lay(back, [x, y, x + pw, y + ph], p.dots, pw);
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
    fn drop(&mut self) { unsafe { if !self.ready.is_null() { CloseHandle(self.ready); } for o in [self.chain, self.context, self.device] { if !o.is_null() { call!(o, 2); } } } }
}

/// Pictures a second of a screen, by its name, as Windows rounds it; 0 if it does not say.
pub unsafe fn rate(name: &[u16; 32]) -> u32 {
    #[link(name = "user32")]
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
