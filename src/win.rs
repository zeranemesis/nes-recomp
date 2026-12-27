//! Minimal Win32 front end: no dependency, and nothing written to the disk but settings, saved games and states.
use crate::lang::{tr, trf};
use crate::{art::Art, audio::Short, cheats, console::Console, crash, devices, filter::{self, Filter, Source}, late::Late, mods, net::{Link, Lobby, Peer, Turn}, pack::Pack, png, screen, state::Rewind, tunes::Tunes,
    menu::Clock, pause::{Choice, Pause}, ui::{self, Config, From, Game, Hd, Input, Launcher, Order, Screen, DEFAULT_KEYS}, web::{self, Ra}, zip::{Entry, Library, Place}, H, SAMPLE_RATE, W};
use std::{ffi::c_void, io::Write as _, mem::size_of, path::{Path, PathBuf}, ptr::null, sync::{atomic::{AtomicUsize, Ordering::Relaxed}, mpsc::{channel, Receiver}}, time::{Duration, Instant}};

/// Most samples in a picture.
const ROOM: usize = 1024;

type Ptr = *const c_void;
#[repr(C)]
#[derive(Clone)]
struct Raw { device: Ptr, kind: u32 }
#[repr(C)]
struct WndClass { style: u32, proc: extern "system" fn(Ptr, u32, usize, isize) -> isize, cls: i32, wnd: i32, inst: Ptr, icon: Ptr, cursor: Ptr, brush: Ptr, menu: *const u16, name: *const u16 }
#[repr(C)]
#[derive(Clone, Copy)]
struct Msg { hwnd: Ptr, msg: u32, w: usize, l: isize, time: u32, x: i32, y: i32 }
#[repr(C)]
struct Dib { size: u32, w: i32, h: i32, planes: u16, bits: u16, comp: u32, image: u32, xp: i32, yp: i32, used: u32, important: u32 }

#[cfg_attr(windows, link(name = "user32"))]
extern "system" {
    fn RegisterClassW(c: *const WndClass) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: Ptr, menu: Ptr, inst: Ptr, p: Ptr) -> Ptr;
    fn DefWindowProcW(h: Ptr, m: u32, w: usize, l: isize) -> isize;
    fn PostQuitMessage(c: i32);
    fn PeekMessageW(m: *mut Msg, h: Ptr, a: u32, b: u32, r: u32) -> i32;
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn TranslateMessage(m: *const Msg) -> i32;
    fn DestroyWindow(h: Ptr) -> i32;
    fn ShowWindow(h: Ptr, how: i32) -> i32;
    fn GetWindowLongW(h: Ptr, what: i32) -> i32;
    fn SetWindowLongW(h: Ptr, i: i32, v: i32) -> i32;
    fn SetWindowPos(h: Ptr, after: Ptr, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    fn GetWindowRect(h: Ptr, r: *mut [i32; 4]) -> i32;
    fn MonitorFromWindow(h: Ptr, flags: u32) -> Ptr;
    fn GetMonitorInfoW(m: Ptr, i: *mut Monitor) -> i32;
    fn GetCursorPos(p: *mut [i32; 2]) -> i32;
    fn ScreenToClient(h: Ptr, p: *mut [i32; 2]) -> i32;
    fn SetCursor(c: Ptr) -> Ptr;
    fn GetClientRect(h: Ptr, r: *mut [i32; 4]) -> i32;
    fn GetDC(h: Ptr) -> Ptr;
    fn ReleaseDC(h: Ptr, dc: Ptr) -> i32;
    fn GetAsyncKeyState(k: i32) -> i16;
    fn GetForegroundWindow() -> Ptr;
    fn LoadCursorW(i: Ptr, n: Ptr) -> Ptr;
    fn SetProcessDPIAware() -> i32;
    fn MessageBoxW(h: Ptr, text: *const u16, title: *const u16, kind: u32) -> i32;
    fn GetRawInputDeviceList(l: *mut Raw, n: *mut u32, size: u32) -> u32;
    fn GetRawInputDeviceInfoW(d: Ptr, what: u32, to: *mut u16, n: *mut u32) -> u32;
}
#[cfg_attr(windows, link(name = "gdi32"))]
extern "system" {
    fn GetStockObject(which: i32) -> Ptr;
    fn StretchDIBits(dc: Ptr, x: i32, y: i32, w: i32, h: i32, sx: i32, sy: i32, sw: i32, sh: i32, bits: Ptr, info: *const Dib, usage: u32, rop: u32) -> i32;
    fn SetStretchBltMode(dc: Ptr, m: i32) -> i32;
    fn PatBlt(dc: Ptr, x: i32, y: i32, w: i32, h: i32, rop: u32) -> i32;
}
#[cfg_attr(windows, link(name = "winmm"))]
extern "system" {
    fn timeBeginPeriod(ms: u32) -> u32;
    fn joyGetPosEx(id: u32, s: *mut Stick) -> u32;
    fn joyGetDevCapsW(id: usize, c: *mut u16, size: u32) -> u32;
    fn waveOutOpen(h: *mut Ptr, dev: u32, f: *const WaveFormat, cb: usize, inst: usize, flags: u32) -> u32;
    fn waveOutPrepareHeader(h: Ptr, b: *mut WaveHdr, size: u32) -> u32;
    fn waveOutReset(h: Ptr) -> u32;
    fn waveOutClose(h: Ptr) -> u32;
    fn waveOutWrite(h: Ptr, b: *mut WaveHdr, size: u32) -> u32;
}
#[cfg_attr(windows, link(name = "kernel32"))]
extern "system" {
    fn LoadLibraryA(name: *const u8) -> Ptr;
    fn GetProcAddress(m: Ptr, name: *const u8) -> Ptr;
    fn FreeConsole() -> i32;
}
#[repr(C)]
struct Monitor { size: u32, full: [i32; 4], work: [i32; 4], flags: u32, name: [u16; 32] }
unsafe fn monitor(window: Ptr) -> Monitor { let mut m: Monitor = std::mem::zeroed(); m.size = size_of::<Monitor>() as u32; GetMonitorInfoW(MonitorFromWindow(window, 2), &mut m); m }

#[repr(C)]
struct WaveFormat { tag: u16, channels: u16, rate: u32, bytes: u32, align: u16, bits: u16, extra: u16 }
#[repr(C)]
struct WaveHdr { data: *const [i16; 2], len: u32, recorded: u32, user: usize, flags: u32, loops: u32, next: Ptr, reserved: usize }

const BUFFERS: usize = 8;
/// The older way: a queue of buffers; stays silent when the PC has no output.
struct Wave { out: Ptr, hdr: Box<[WaveHdr; BUFFERS]>, pcm: Box<[[[i16; 2]; ROOM]; BUFFERS]>, turn: usize }

impl Wave {
    unsafe fn open() -> Wave {
        let pcm = Box::new([[[0; 2]; ROOM]; BUFFERS]);
        let hdr = Box::new(std::array::from_fn(|i| WaveHdr { data: pcm[i].as_ptr(), len: (ROOM * 4) as u32, recorded: 0, user: 0, flags: 0, loops: 0, next: null(), reserved: 0 }));
        let mut s = Wave { out: null(), hdr, pcm, turn: 0 };
        let f = WaveFormat { tag: 1, channels: 2, rate: SAMPLE_RATE as u32, bytes: SAMPLE_RATE as u32 * 4, align: 4, bits: 16, extra: 0 };
        if waveOutOpen(&mut s.out, u32::MAX, &f, 0, 0, 0) != 0 { s.out = null(); return s; }
        for h in s.hdr.iter_mut() { waveOutPrepareHeader(s.out, h, size_of::<WaveHdr>() as u32); }
        s
    }
    /// Buffers that wait or play: the driver changes the flags on its side.
    unsafe fn queued(&self) -> usize { self.hdr.iter().filter(|h| std::ptr::read_volatile(&h.flags) & 16 != 0).count() }
    unsafe fn play(&mut self, pcm: &[[i16; 2]], volume: u8) {
        if self.out.is_null() || pcm.is_empty() { return; }
        // Nothing left playing: put some silence ahead so that small delays stay inaudible.
        let silence = if self.queued() == 0 { 2 } else { 0 };
        for k in 0..=silence {
            let i = self.turn;
            if std::ptr::read_volatile(&self.hdr[i].flags) & 16 != 0 { return; }
            if k < silence { self.pcm[i] = [[0; 2]; ROOM]; } else { for (o, s) in self.pcm[i].iter_mut().zip(pcm) { *o = s.map(|s| (s as i32 * volume as i32 / 10) as i16); } }
            self.hdr[i].len = pcm.len().min(ROOM) as u32 * 4;
            waveOutWrite(self.out, &mut self.hdr[i], size_of::<WaveHdr>() as u32);
            self.turn = (i + 1) % BUFFERS;
        }
    }
}

/// The driver must let go of the buffers before they are freed.
impl Drop for Wave { fn drop(&mut self) { if !self.out.is_null() { unsafe { waveOutReset(self.out); waveOutClose(self.out); } } } }

/// `quick`: with little delay, if Windows can; tried again now and then once it failed.
struct Sound { quick: bool, short: Option<Short>, wave: Option<Wave>, again: u32 }
impl Sound {
    unsafe fn play(&mut self, pcm: &[[i16; 2]], volume: u8) {
        if pcm.is_empty() { return; }
        if !self.quick { self.short = None; }
        if self.quick && self.short.is_none() && self.again == 0 { self.short = Short::open(SAMPLE_RATE); self.again = 600; }
        self.again = self.again.saturating_sub(1);
        if let Some(s) = &mut self.short {
            self.wave = None;
            if s.play(pcm, volume) { return; }
            (self.short, self.again) = (None, 0);
            return;
        }
        self.wave.get_or_insert_with(|| Wave::open()).play(pcm, volume);
    }
    fn rest(&mut self) { if let Some(s) = &mut self.short { s.rest(); } }
    /// From -1, nearly nothing waits, to 1, too much does.
    unsafe fn ahead(&self) -> f64 {
        if let Some(s) = &self.short { return s.ahead(); }
        match self.wave.as_ref().map_or(0, |w| w.queued()) { 0 | 3 | 4 => 0.0, 1 | 2 => -1.0, _ => 1.0 }
    }
}

#[repr(C)]
#[derive(Default)]
struct PadState { packet: u32, buttons: u16, triggers: [u8; 2], lx: i16, ly: i16, rx: i16, ry: i16 }
/// Any other controller, as Windows has always seen them.
#[repr(C)]
#[derive(Default)]
struct Stick { size: u32, flags: u32, x: u32, y: u32, z: u32, r: u32, u: u32, v: u32, buttons: u32, number: u32, hat: u32, spare: [u32; 2] }
type ReadPad = unsafe extern "system" fn(u32, *mut PadState) -> u32;
/// Buttons of the console, from the lowest bit up.
const A: u8 = 1; const B: u8 = 2; const SELECT: u8 = 4; const START: u8 = 8; const UP: u8 = 16; const DOWN: u8 = 32; const LEFT: u8 = 64; const RIGHT: u8 = 128;
/// Directions of a controller, as buttons of the console; the cross is in hundredths of a degree.
const fn directions(x: u32, y: u32, cross: u32, dead: i32) -> u8 {
    let mut b = 0;
    let (x, y) = (x as i32 - 0x8000, y as i32 - 0x8000);
    if x < -dead { b |= LEFT; } else if x > dead { b |= RIGHT; }
    if y < -dead { b |= UP; } else if y > dead { b |= DOWN; }
    if cross < 36000 {
        if cross <= 4500 || cross >= 31500 { b |= UP; }
        if cross >= 4500 && cross <= 13500 { b |= RIGHT; }
        if cross >= 13500 && cross <= 22500 { b |= DOWN; }
        if cross >= 22500 && cross <= 31500 { b |= LEFT; }
    }
    b
}
const _: () = assert!(directions(0x7FFF, 0x7FFF, 0xFFFF, 9000) == 0 && directions(0, 0x7FFF, 0xFFFF, 21000) == 64 && directions(0x7FFF, 0x7FFF, 4500, 9000) == 144 && directions(0x7FFF, 0xFFFF, 27000, 9000) == 96);
/// Maker and model in the name that Windows gives a device, when it is an Xbox pad.
fn xbox(name: &str) -> Option<(u16, u16)> {
    let name = name.to_ascii_uppercase();
    let after = |k: &str| u16::from_str_radix(name.split_once(k)?.1.get(..4)?, 16).ok();
    if name.contains("IG_") { Some((after("VID_")?, after("PID_")?)) } else { None }
}
/// Those of all the Xbox pads plugged in.
unsafe fn boxes() -> Vec<(u16, u16)> {
    let mut n = 0;
    GetRawInputDeviceList(std::ptr::null_mut(), &mut n, size_of::<Raw>() as u32);
    let mut l = vec![Raw { device: null(), kind: 0 }; n as usize];
    let got = GetRawInputDeviceList(l.as_mut_ptr(), &mut n, size_of::<Raw>() as u32);
    if got == u32::MAX { return vec![]; }
    l.iter().take(got as usize).filter_map(|r| {
        let (mut name, mut n) = ([0; 512], 512);
        let got = GetRawInputDeviceInfoW(r.device, 0x2000_0007, name.as_mut_ptr(), &mut n);
        if got == u32::MAX { None } else { xbox(&String::from_utf16_lossy(&name[..got as usize])) }
    }).collect()
}

/// A pad that answers: its buttons, numbered as in `ui::DEFAULT_PAD`, its directions, its two triggers.
#[derive(Clone, Copy, Default)]
struct Held { raw: u32, cross: u8, pull: [bool; 2] }
impl Held { fn buttons(&self, map: &[u32; 4]) -> u8 { map.iter().enumerate().fold(self.cross, |b, (i, m)| if self.raw & m != 0 { b | 1 << i } else { b }) } }
/// Four at most, the first ones that answer: Xbox pads, looked up at run time so that the program starts without the DLL, then any other kind.
struct Pad { read: Option<ReadPad>, wait: [u32; 8], /** Seen not to be an Xbox pad. */ known: [bool; 4], now: [Held; 4],
    /// How far a stick must go, out of 32768.
    dead: i32 }
impl Pad {
    unsafe fn open() -> Pad {
        let m = LoadLibraryA(b"xinput9_1_0.dll\0".as_ptr());
        let f = if m.is_null() { null() } else { GetProcAddress(m, b"XInputGetState\0".as_ptr()) };
        Pad { read: if f.is_null() { None } else { Some(std::mem::transmute::<Ptr, ReadPad>(f)) }, wait: [0; 8], known: [false; 4], now: [Held::default(); 4], dead: 12000 }
    }
    /// Once for each picture.
    unsafe fn poll(&mut self, map: &[u32; 4]) {
        self.now = [Held::default(); 4];
        let dead = self.dead;
        let mut found = 0;
        for id in 0..8 {
            if found == 4 { return; }
            // Asking for an absent pad is slow: retry every two seconds.
            if self.wait[id] > 0 { self.wait[id] -= 1; continue; }
            if id < 4 {
                let mut s = PadState::default();
                if !self.read.is_some_and(|read| read(id as u32, &mut s) == 0) { self.wait[id] = 120; continue; }
                let axis = |v: i16, lo: u8, hi: u8| if (v as i32) < -dead { lo } else if v as i32 > dead { hi } else { 0 };
                let b = |mask: u16, bit: u8| if s.buttons & mask != 0 { bit } else { 0 };
                self.now[found] = Held { raw: s.buttons as u32 & 0xFFF0, cross: b(1, UP) | b(2, DOWN) | b(4, LEFT) | b(8, RIGHT) | axis(s.lx, LEFT, RIGHT) | axis(s.ly, DOWN, UP), pull: s.triggers.map(|t| t > 100) };
            } else {
                let mut s = Stick { size: size_of::<Stick>() as u32, flags: 0xFF, ..Stick::default() };
                if joyGetPosEx(id as u32 - 4, &mut s) != 0 { (self.wait[id], self.known[id - 4]) = (120, false); continue; }
                // Windows lists the Xbox pads here a second time.
                if !self.known[id - 4] {
                    let mut caps = [0u16; 364];
                    joyGetDevCapsW(id - 4, caps.as_mut_ptr(), 728);
                    if boxes().contains(&(caps[0], caps[1])) { self.wait[id] = 120; continue; }
                    self.known[id - 4] = true;
                }
                // Lower triggers of most pads, unless they were given another use.
                let pull = [6, 7].map(|k| s.buttons & 1 << k != 0 && !map.iter().any(|m| m >> 16 & 1 << k != 0));
                self.now[found] = Held { raw: s.buttons << 16, cross: directions(s.x, s.y, s.hat, dead), pull };
            }
            found += 1;
        }
    }
}

/// The cursor over the picture; 0 for none.
static CURSOR: AtomicUsize = AtomicUsize::new(0);
unsafe fn cursor(which: usize) { CURSOR.store(if which == 0 { 0 } else { LoadCursorW(null(), which as Ptr) as usize }, Relaxed); }
const ARROW: usize = 32512;
const CROSS: usize = 32515;

extern "system" fn proc(h: Ptr, m: u32, w: usize, l: isize) -> isize {
    match m {
        2 => { unsafe { PostQuitMessage(0) }; 0 } // WM_DESTROY
        0x20 if l & 0xFFFF == 1 => { unsafe { SetCursor(CURSOR.load(Relaxed) as Ptr); } 1 } // WM_SETCURSOR, inside
        _ => unsafe { DefWindowProcW(h, m, w, l) },
    }
}

/// What goes into the window: a game, in its original 4:3, or the menus, in 16:9.
#[derive(Clone, Copy, PartialEq)]
enum Shape { Original, Menus }
/// Where the picture goes in the window: x, y, width, height.
type View = (i32, i32, i32, i32);

/// As large as possible, never out of shape.
const fn fit(cw: i32, ch: i32, shape: Shape) -> View {
    // Original pixels were a little wide: 256 of them fill a 4:3 screen.
    let (a, b) = if matches!(shape, Shape::Original) { (4, 3) } else { (16, 9) };
    let (dw, dh) = if cw * b > ch * a { (ch * a / b, ch) } else { (cw, cw * b / a) };
    ((cw - dw) / 2, (ch - dh) / 2, dw, dh)
}
/// The same with dots of a whole number of dots of the screen, square: smaller, unless it falls right.
const fn exact(cw: i32, ch: i32, shape: Shape) -> View {
    let (a, b) = (ch / 240, cw / 256);
    let k = if a < b { a } else { b };
    if k == 0 || matches!(shape, Shape::Menus) { return fit(cw, ch, shape); }
    ((cw - 256 * k) / 2, (ch - 240 * k) / 2, 256 * k, 240 * k)
}
/// The same inside a border `edge` dots wide.
const fn framed(cw: i32, ch: i32, shape: Shape, edge: i32, whole: bool) -> View {
    let (cw, ch) = (if cw > 2 * edge { cw - 2 * edge } else { 1 }, if ch > 2 * edge { ch - 2 * edge } else { 1 });
    let (x, y, w, h) = if whole { exact(cw, ch, shape) } else { fit(cw, ch, shape) };
    (x + edge, y + edge, w, h)
}
const _: () = {
    assert!(matches!(framed(1920, 1080, Shape::Original, 30, false), (280, 30, 1360, 1020)));
    assert!(matches!(exact(1024, 768, Shape::Original), (128, 24, 768, 720)) && matches!(exact(200, 768, Shape::Original), (0, _, 200, _)));
    assert!(matches!(fit(1920, 1080, Shape::Original), (240, 0, 1440, 1080)));
    assert!(matches!(fit(1024, 768, Shape::Menus), (0, 96, 1024, 576)));
};

/// The only folder ever written to: settings, saved games.
pub fn config_path() -> PathBuf {
    match std::env::var_os("APPDATA") { Some(d) => Path::new(&d).join("nes-recomp").join("reglages.txt"), None => "nes-recomp.txt".into() }
}
fn read_config() -> Config { let c = Config::read(&std::fs::read_to_string(config_path()).unwrap_or_default()); crate::lang::set(c.english); c }
fn write_config(c: &Config) {
    let p = config_path();
    if let Err(e) = write_whole(&p, c.write().as_bytes()) { eprintln!("Reglages non enregistres ({}): {e}", p.display()); }
}

/// Replaces a file in one go: a crash or a power cut leaves the old one or the new one, never half of it.
pub fn write_whole(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() { std::fs::create_dir_all(d)?; }
    let mut new = path.as_os_str().to_owned();
    new.push(format!(".{}.tmp", std::process::id()));
    let write = || { let mut f = std::fs::File::create(&new)?; f.write_all(data)?; f.sync_all()?; drop(f); std::fs::rename(&new, path) };
    write().inspect_err(|_| { let _ = std::fs::remove_file(&new); })
}

/// Memory kept by the battery of the cartridge, written while playing by a thread of its own.
struct Battery { path: PathBuf, last: Vec<u8>, job: Option<std::thread::JoinHandle<std::io::Result<()>>>, on: bool }
impl Battery {
    /// Nothing is kept.
    fn none() -> Battery { Battery { path: PathBuf::new(), last: vec![], job: None, on: false } }
    /// `on` stays false when a save exists but cannot be read: it must not be replaced.
    fn open(c: &mut Console, path: PathBuf, game: &Path) -> Battery {
        let none = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
        // The save of another program, beside the game, is taken over the first time.
        let mut read = std::fs::read(&path);
        for kind in ["sav", "srm"] { if read.as_ref().is_err_and(none) { read = std::fs::read(game.with_extension(kind)); } }
        let to = c.battery();
        let on = match read { Ok(d) => { let n = d.len().min(to.len()); to[..n].copy_from_slice(&d[..n]); true } Err(e) => none(&e) };
        Battery { path, last: to.to_vec(), job: None, on }
    }
    /// Writes the memory if it changed; false if the previous writing failed.
    fn keep(&mut self, c: &mut Console) -> bool {
        let done = self.job.take().is_none_or(|j| matches!(j.join(), Ok(Ok(()))));
        if !done { self.last.clear(); }
        let now = c.battery();
        if self.on && self.last != now {
            self.last = now.to_vec();
            let (path, data) = (self.path.clone(), self.last.clone());
            self.job = Some(std::thread::spawn(move || write_whole(&path, &data)));
        }
        done
    }
}

fn beside(folder: &str, name: String) -> PathBuf { config_path().with_file_name(folder).join(name) }
/// A file of a pack, whose names were written on Windows.
#[cfg(windows)]
fn named(dir: &Path, name: &str) -> PathBuf { dir.join(name) }
#[cfg(not(windows))]
use crate::linux::find as named;
/// Reads the texture pack of a game, beside the settings: textures\\<name of the game>\\hires.txt.
/// Names come from the pack: none may lead out of its folder.
pub(crate) fn texture(game: &str) -> impl Fn(&str) -> Option<Vec<u8>> + 'static {
    let dir = beside("textures", game.into());
    move |name| if name.contains("..") || Path::new(name).has_root() || name.contains(':') { None } else { std::fs::read(named(&dir, name)).ok() }
}
fn save_path(id: &str, kind: &str) -> PathBuf { beside("sauvegardes", format!("{id}.{kind}")) }
fn state_path(id: &str, slot: usize) -> PathBuf { save_path(id, &if slot == 0 { "etat".into() } else { format!("etat{}", slot + 1) }) }
/// The place of the last state saved.
fn latest(id: &str) -> Option<usize> {
    (0..ui::SLOTS).filter_map(|k| Some((std::fs::metadata(state_path(id, k)).ok()?.modified().ok()?, k))).max().map(|l| l.1)
}
/// The game as the player left it.
fn left_path(id: &str) -> PathBuf { save_path(id, "reprise") }
/// Cheat codes of a game, one on each line.
fn cheats_path(id: &str) -> PathBuf { beside("triches", format!("{id}.txt")) }
/// The states of a game, each with its picture.
fn slots(c: &mut Console, id: &str) -> ui::Slots {
    std::array::from_fn(|k| {
        let age = std::fs::metadata(state_path(id, k)).ok()?.modified().ok()?.elapsed().unwrap_or_default().as_secs();
        let (shot, wide) = c.glimpse(&std::fs::read(state_path(id, k)).ok()?)?;
        Some(ui::Slot { shot, wide, age })
    })
}
/// The colours of the player's choice; a file of theirs goes beside the settings.
fn paint(w: &mut Window, c: &mut Console, which: u8) {
    let colors = filter::palette(which, std::fs::read(config_path().with_file_name("palette.pal")).ok().as_deref());
    if colors.is_none() { w.say(tr("PALETTE.PAL ABSENT OU ILLISIBLE", "PALETTE.PAL MISSING OR UNREADABLE")); }
    c.paint(&colors.unwrap_or(crate::COLORS));
}

/// From the rate of the console to the one of the sound card, `step` samples for each: by curves through four of them.
struct Mixer { step: f32, at: f32, last: [[f32; 2]; 4], out: Vec<[i16; 2]> }
impl Mixer {
    /// When pictures of `own` seconds last `real`: the sound fills just that, a hair more or less as what waits asks: see `Sound::ahead`.
    fn paced(own: f64, real: f64, ahead: f64) -> f32 { (own / real * (1.0 + 0.002 * ahead)) as f32 }
    fn new() -> Mixer { Mixer { step: 1.0, at: 0.0, last: [[0.0; 2]; 4], out: Vec::with_capacity(ROOM) } }
    fn run(&mut self, pcm: &[[i16; 2]]) {
        self.out.clear();
        for &s in pcm {
            self.last = [self.last[1], self.last[2], self.last[3], s.map(|s| s as f32)];
            let l = self.last;
            while self.at < 1.0 {
                let t = self.at;
                self.out.push([0, 1].map(|k| {
                    let [a, b, c, d] = l.map(|s| s[k]);
                    (b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))) as i16
                }));
                self.at += self.step;
            }
            self.at -= 1.0;
        }
    }
}

struct Window { hwnd: Ptr, dib: Dib,
    /// Without Direct3D, none: the old way of Windows. When to try again after the graphics card went away.
    screen: Option<screen::Screen>, again: Option<Instant>,
    /// Time between two pictures; how many times the screen shows each, 0 when a timer decides; and until when it must.
    period: Duration, every: u32, pace: screen::Pace, free: Option<Instant>, sync: bool, /** When the buttons are read. */ late: Late,
    filter: Filter, kind: u8, sound: Sound, mixer: Mixer, /** Small sounds of the program, over the game. */ voice: Vec<[i16; 2]>,
    pad: Pad, due: Instant, full: bool, place: [i32; 4], /** Pictures shown, and those a second of the screen. */ beat: u32, rate: u32, input: Input, held: u8, raw: u32, repeat: u32,
    /// Message shown over the picture, and for how many more.
    note: (String, u32),
    /// A state being saved or loaded.
    effect: Option<ui::Effect>, ra: Ra, art: Art,
    /// White border asked for the running game; where the next picture is to be saved.
    border: bool, png: Option<PathBuf>,
    /// See `Config::exact` and `Config::beam`; how much xBR smooths; a picture read back from the graphics card.
    whole: bool, beam: bool, back: Vec<u32>,
    /// The last picture was shown on a curved glass.
    bent: bool, mouse_at: isize,
    /// To measure: pictures left, and when each one went.
    test: Option<(u32, Vec<Instant>)>,
    /// Likewise: the game is given the rate of the screen, whatever it is; filters by Direct3D even without a graphics card.
    fake: bool, forced: bool }

/// Covers the screen; gives where the window was.
unsafe fn fill(hwnd: Ptr) -> [i32; 4] {
    let mut place = [0; 4];
    GetWindowRect(hwnd, &mut place);
    let m = monitor(hwnd);
    // No border; shown or not, as it was.
    SetWindowLongW(hwnd, -16, 0x8000_0000u32 as i32 | GetWindowLongW(hwnd, -16) & 0x1000_0000);
    SetWindowPos(hwnd, null(), m.full[0], m.full[1], m.full[2] - m.full[0], m.full[3] - m.full[1], 0x20);
    place
}

impl Window {
    unsafe fn open(title: &str, full: bool) -> Window {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (class, name) = (wide("nes-recomp"), wide(title));
        let dib = Dib { size: 40, w: 0, h: 0, planes: 1, bits: 32, comp: 0, image: 0, xp: 0, yp: 0, used: 0, important: 0 };
        cursor(ARROW);
        SetProcessDPIAware();
        timeBeginPeriod(1);
        RegisterClassW(&WndClass { style: 3, proc, cls: 0, wnd: 0, inst: null(), icon: null(), cursor: LoadCursorW(null(), 32512 as Ptr), brush: GetStockObject(4), menu: null(), name: class.as_ptr() });
        let hwnd = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0x00CF_0000, 100, 100, 1296, 759, null(), null(), null(), null());
        assert!(!hwnd.is_null(), "fenetre refusee par Windows");
        // At its size before the sound and the pads, which can take two seconds.
        let place = if full { fill(hwnd) } else { [0; 4] };
        ShowWindow(hwnd, 5);
        let (screen, pace) = (screen::Screen::open(hwnd), screen::Pace::new(TICK.as_secs_f64()));
        Window { hwnd, dib, screen, again: None, period: TICK, every: 0, pace, free: None, sync: true, late: Late::new(), filter: Filter::default(), kind: 0, sound: Sound { quick: true, short: None, wave: None, again: 0 }, mixer: Mixer::new(), voice: vec![], pad: Pad::open(), due: Instant::now(), full, place, beat: 0, rate: 0, input: Input::default(), held: 0, raw: 0, repeat: 0, note: (String::new(), 0), effect: None, ra: Ra::start(), art: Art::start(config_path().with_file_name("images")), border: false, png: None, whole: false, beam: false, back: vec![], bent: false, mouse_at: 0, test: None, fake: false, forced: false }
    }

    /// Reads messages into `input`; false once the window is closed.
    unsafe fn poll(&mut self, cfg: &mut Config) -> bool {
        if let Some((left, all)) = &mut self.test { all.push(Instant::now()); if *left == 0 { return false; } *left -= 1; }
        self.input = Input::default();
        let mut m: Msg = std::mem::zeroed();
        while PeekMessageW(&mut m, null(), 0, 0, 1) != 0 {
            let i = &mut self.input;
            match m.msg {
                0x12 => return false, // WM_QUIT
                0x100 | 0x104 => { // WM_KEYDOWN, WM_SYSKEYDOWN
                    // Bit 30: the key was already down.
                    let new = m.l & 1 << 30 == 0;
                    if new { i.key = Some(m.w as u16); }
                    match m.w {
                        0x26 => i.up = true, 0x28 => i.down = true, 0x25 => i.left = true, 0x27 => i.right = true,
                        0x0D if m.msg == 0x104 => cfg.full ^= new, // Alt+Enter
                        0x0D => i.ok |= new, 0x1B => i.back |= new,
                        0x7A => cfg.full ^= new, // F11
                        0x70 => i.f1 |= new, 0x09 => i.menu |= new, 0x21 => i.page_up = true, 0x22 => i.page_down = true, 0x08 => i.erase = true,
                        _ => {}
                    }
                }
                // The mouse over the menus: moves only when it really does.
                0x200 | 0x201 | 0x204 => {
                    let (cw, ch) = self.size();
                    let (x, y, w, h) = framed(cw, ch, Shape::Menus, 0, false);
                    if (m.msg != 0x200 || self.mouse_at != m.l) && w > 0 && h > 0 {
                        self.input.mouse = Some((((m.l & 0xFFFF) as i16 as i32 - x) * ui::W as i32 / w, ((m.l >> 16 & 0xFFFF) as i16 as i32 - y) * ui::H as i32 / h));
                    }
                    self.mouse_at = m.l;
                    if m.msg == 0x201 { self.input.click = true; } else if m.msg == 0x204 { self.input.leave = true; }
                }
                0x20A => if (m.w >> 16 & 0xFFFF) as i16 > 0 { i.up = true; } else { i.down = true; },
                0x102 => if let Some(c) = char::from_u32(m.w as u32) { if !c.is_control() { i.text.push(c); } },
                _ => {}
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if cfg.full != self.full { self.set_full(cfg.full); }
        self.pad.dead = ui::DEAD[cfg.dead as usize] as i32 * 32768 / 100;
        self.pad.poll(&cfg.pad);
        self.dress(cfg);
        true
    }

    /// How the player wants the pictures and the sound of a game.
    fn dress(&mut self, cfg: &Config) {
        (self.kind, self.sync, self.whole, self.beam, self.sound.quick) = (cfg.filter, cfg.sync, cfg.exact, cfg.beam, cfg.quick);
        self.filter.force = filter::forces()[cfg.force as usize].1;
    }

    fn say(&mut self, t: &str) { self.note = (t.into(), 150); }

    unsafe fn front(&self) -> bool { GetForegroundWindow() == self.hwnd }
    /// Buttons of a player: from the pads, and for the first two from the keyboard unless the game has one.
    /// `beat`: when those that fire by themselves are pressed.
    unsafe fn buttons(&self, cfg: &Config, player: usize, typed: bool, beat: bool) -> u8 {
        if !self.front() { return 0; }
        let keyboard = player == 0 || player == 1 && !typed;
        let mut b = played(cfg, player, self.pad.now[player], keyboard, beat, |k| GetAsyncKeyState(k as i32) < 0);
        // Opposite directions at once crash some games.
        for both in [UP | DOWN, LEFT | RIGHT] { if b & both == both { b &= !both; } }
        b
    }
    /// The pad drives the menus too, repeating while a direction is held.
    unsafe fn pad_input(&mut self, map: &[u32; 4]) {
        let (raw, b) = if self.front() { self.pad.now.iter().fold((0, 0), |s, p| (s.0 | p.raw, s.1 | p.buttons(map))) } else { (0, 0) };
        let pressed = raw & !self.raw;
        self.raw = raw;
        self.repeat = if b != 0 && b == self.held { self.repeat + 1 } else { 0 };
        let new = b & !self.held | if self.repeat > 20 && self.repeat % 4 == 0 { b & (UP | DOWN | LEFT | RIGHT) } else { 0 };
        self.held = b;
        let i = &mut self.input;
        i.pad = pressed;
        i.ok |= new & (A | START) != 0; i.back |= new & B != 0; i.menu |= new & SELECT != 0;
        // The shoulders, unless the game uses them.
        let free = |bit: u32| pressed & bit != 0 && !map.iter().any(|m| m & bit != 0);
        i.page_up |= free(0x100) || free(1 << 20); i.page_down |= free(0x200) || free(1 << 21);
        i.up |= new & UP != 0; i.down |= new & DOWN != 0; i.left |= new & LEFT != 0; i.right |= new & RIGHT != 0;
    }
    /// The mouse over the game: a cross for the gun, the arrow for what else follows it, nothing for the pads.
    unsafe fn point(&self, n: &crate::Nes) { cursor(if n.device_is_gun() { CROSS } else if n.device > devices::PADS || !self.full { ARROW } else { 0 }); }
    /// Where the mouse points in the picture, and its button: the light gun, the paddle, the pen.
    unsafe fn mouse(&self, (x, y, w, h): View) -> ((i32, i32), bool) {
        let mut p = [0; 2];
        GetCursorPos(&mut p);
        ScreenToClient(self.hwnd, &mut p);
        // On the curved glass, the game is not where a flat one has it: as in filter.hlsl.
        if self.bent && w > 0 && h > 0 {
            let [u, v] = [(p[0] - x, w), (p[1] - y, h)].map(|(d, n)| d as f32 * 2.0 / n as f32 - 1.0);
            p = [x + ((u * (1.0 + v * v * 0.030) + 1.0) * w as f32 / 2.0) as i32, y + ((v * (1.0 + u * u * 0.042) + 1.0) * h as f32 / 2.0) as i32];
        }
        (((p[0] - x) * W as i32 / w.max(1), (p[1] - y) * H as i32 / h.max(1)), self.front() && GetAsyncKeyState(1) < 0)
    }

    unsafe fn set_full(&mut self, on: bool) {
        self.full = on;
        if on { self.place = fill(self.hwnd); } else {
            let p = self.place;
            SetWindowLongW(self.hwnd, -16, 0x10CF_0000);
            SetWindowPos(self.hwnd, null(), p[0], p[1], p[2] - p[0], p[3] - p[1], 0x20);
        }
    }

    unsafe fn size(&self) -> (i32, i32) { let mut rc = [0; 4]; GetClientRect(self.hwnd, &mut rc); (rc[2].max(1), rc[3].max(1)) }
    unsafe fn view(&self, shape: Shape) -> View { let (cw, ch) = self.size(); framed(cw, ch, shape, if self.border { ch / 36 } else { 0 }, self.whole) }
    fn card(&self) -> bool { self.screen.as_ref().is_some_and(|s| s.graphics || self.forced) }
    /// The filter on the graphics card, at the size of the window: false if there is none, or for the finer dots of a texture pack.
    unsafe fn paint(&mut self, s: &Source, to: (usize, usize)) -> bool {
        if !self.card() { return false; }
        let (kind, Some(screen)) = ((self.kind, self.filter.force), &mut self.screen) else { return false };
        self.filter.plain(s).is_some_and(|dots| screen.draw(kind, dots, (s.w, s.h), to))
    }
    /// The picture as it is shown, and its width.
    unsafe fn shot(&mut self, s: &Source, v: View) -> (Vec<u32>, usize) {
        let to = (v.2.max(1) as usize, v.3.max(1) as usize);
        let mut dots = vec![];
        if self.paint(s, to) && self.screen.as_mut().is_some_and(|s| s.read(&mut dots)) { return (dots, to.0); }
        let (w, _, dots) = self.filter.apply(self.kind, s, to);
        (dots.to_vec(), w)
    }
    unsafe fn show(&mut self, s: &Source, (mut x, mut y, mut w, mut h): View) {
        let (cw, ch) = self.size();
        if w <= 0 || h <= 0 { return; }
        let to = (w as usize, h as usize);
        // What is laid over the picture is drawn here: then it comes back from the card.
        let laid = self.note.1 > 0 || self.effect.is_some() || !self.ra.toasts.is_empty() || self.border || self.png.is_some();
        let mut back = std::mem::take(&mut self.back);
        let mut card = self.paint(s, to) && (!laid || self.screen.as_mut().is_some_and(|s| s.read(&mut back)));
        self.bent = card && self.kind == filter::CURVED;
        let (mut pw, mut ph, mut dots) = if card { (to.0, to.1, &mut back[..]) } else { self.filter.apply(self.kind, s, to) };
        if let Some(path) = self.png.take() {
            let seen: Vec<u32> = dots.iter().map(|c| c | 0xFF00_0000).collect();
            self.note = (match write_whole(&path, &png::plain(pw, &seen)) { Ok(()) => tr("CAPTURE DANS IMAGES\\NES-RECOMP", "SCREENSHOT IN PICTURES\\NES-RECOMP"), Err(_) => tr("CAPTURE IMPOSSIBLE", "CANNOT SAVE THE SCREENSHOT") }.into(), 90);
        }
        let over = self.note.1 > 0 || self.effect.is_some() || !self.ra.toasts.is_empty();
        if self.note.1 > 0 { self.note.1 -= 1; ui::stamp(dots, pw, &self.note.0); }
        if self.effect.as_mut().is_some_and(|e| !e.draw(dots, pw)) { self.effect = None; }
        if self.ra.toasts.front_mut().is_some_and(|t| !t.draw(dots, pw, &self.art.map)) { self.ra.toasts.pop_front(); }
        // The border is a larger picture around this one.
        let mut around = vec![];
        if self.border {
            let (edge, e) = (ch / 36, (ch / 36) as usize * ph / h as usize);
            around.resize((pw + 2 * e) * (ph + 2 * e), 0xFFFFFF);
            for (o, i) in around.chunks_exact_mut(pw + 2 * e).skip(e).zip(dots.chunks_exact(pw)) { o[e..e + pw].copy_from_slice(i); }
            (x, y, w, h, pw, ph) = (x - edge, y - edge, w + 2 * edge, h + 2 * edge, pw + 2 * e, ph + 2 * e);
            (dots, card) = (&mut around, false);
        } else if let (true, Some(s)) = (card && laid, &mut self.screen) { s.write(dots); }
        // The place of the window may change at any time, and the rate of the screen with it: asked now and then.
        self.beat = self.beat.wrapping_add(1);
        if self.beat % 64 == 1 { self.rate = screen::rate(&monitor(self.hwnd).name); }
        let now = Instant::now();
        if self.free.is_some_and(|t| t < now) { self.free = None; }
        let every = if self.sync && self.free.is_none() { screen::every(self.rate, 1.0 / self.period.as_secs_f64()) } else { 0 };
        if self.again.is_some_and(|t| t < now) { self.screen = screen::Screen::open(self.hwnd); self.again = self.screen.is_none().then(|| now + Duration::from_secs(2)); }
        self.every = 0;
        if let Some(s) = &mut self.screen {
            if s.show((cw, ch), &screen::Shown { place: (x, y, w, h), size: (pw, ph), dots: if card { None } else { Some(&dots[..]) } }, every, self.beam) { self.every = every; } else { (self.screen, self.again) = (None, Some(now)); }
        } else {
            (self.dib.w, self.dib.h) = (pw as i32, -(ph as i32));
            let dc = GetDC(self.hwnd);
            SetStretchBltMode(dc, 3);
            StretchDIBits(dc, x, y, w, h, 0, 0, pw as i32, ph as i32, dots.as_ptr().cast(), &self.dib, 0, 0x00CC_0020);
            for (bx, by, bw, bh) in [(0, 0, x, ch), (x + w, 0, cw - x - w, ch), (0, 0, cw, y), (0, y + h, cw, ch - y - h)] {
                if bw > 0 && bh > 0 { PatBlt(dc, bx, by, bw, bh, 0x42); }
            }
            ReleaseDC(self.hwnd, dc);
        }
        self.late.made(Instant::now());
        if over { self.filter.again(); }
        self.back = back;
    }
    /// The size at which the menu is drawn: that of its place in the window, or 1080 lines, stretched on larger ones.
    unsafe fn room(&self) -> (usize, usize) { let (_, _, w, h) = self.view(Shape::Menus); if h > 1080 { (1920, 1080) } else { (w.max(1) as usize, h.max(1) as usize) } }
    /// Menus stay sharp, whatever the filter of the games: a picture `wide` dots wide.
    unsafe fn menus(&mut self, dots: &[u32], wide: usize) {
        let (border, whole, beam) = (std::mem::take(&mut self.border), std::mem::take(&mut self.whole), std::mem::take(&mut self.beam));
        (self.kind, self.period) = (0, TICK);
        let h = dots.len() / wide;
        self.show(&Source { dots, stride: wide, sub: 0, w: wide, h, scale: &vec![(1, 1); h] }, self.view(Shape::Menus));
        (self.border, self.whole, self.beam) = (border, whole, beam);
    }

    /// The sound of a picture, with the small sounds of the program over it.
    unsafe fn hear(&mut self, pcm: &[[i16; 2]], volume: u8) {
        self.mixer.run(pcm);
        let n = self.voice.len().min(self.mixer.out.len());
        for (o, v) in self.mixer.out.iter_mut().zip(self.voice.drain(..n)) { for k in 0..2 { o[k] = o[k].saturating_add(v[k]); } }
        self.sound.play(&self.mixer.out, volume);
    }
    /// The game is stopped: only the small sounds.
    unsafe fn hush(&mut self, volume: u8) { if self.voice.is_empty() { self.sound.rest(); } else { self.hear(&[[0; 2]; SAMPLE_RATE as usize / 60], volume); } }
    /// Until the next picture: when the screen is ready for it, or `period` after the last one.
    fn wait(&mut self, period: Duration) {
        if self.every > 0 {
            if let Some(s) = &self.screen { unsafe { s.wait(); } }
            let now = Instant::now();
            self.late.came((now - self.due).as_secs_f64() / self.period.as_secs_f64(), self.every);
            self.due = now;
            // Not held back: a timer for a while.
            if !self.pace.beat(self.period.as_secs_f64()) { (self.free, self.pace) = (Some(self.due + Duration::from_secs(2)), screen::Pace::new(TICK.as_secs_f64())); }
            return;
        }
        self.due += period;
        match self.due.checked_duration_since(Instant::now()) {
            Some(d) => std::thread::sleep(d),
            None => self.due = Instant::now(),
        }
    }
    /// Then until the last moment to read the buttons, if the screen sets the pace: see `Late`.
    fn linger(&mut self) {
        let held = self.every > 0 && self.free.is_none() && self.screen.as_ref().is_some_and(|s| s.tells());
        if held { std::thread::sleep((self.due + self.late.rest(self.period.as_secs_f64())).saturating_duration_since(Instant::now())); }
        self.late.reads(held);
    }
}

/// What the pad of a player and, with `keyboard`, the keys of the first two hold down on the console.
/// A key or a button chosen to repeat plays that part only, even if it also stood for something else.
fn played(cfg: &Config, player: usize, pad: Held, keyboard: bool, beat: bool, down: impl Fn(u16) -> bool) -> u8 {
    let mut b = pad.buttons(&cfg.pad.map(|m| m & !(cfg.turbo_pad[0] | cfg.turbo_pad[1])));
    let mut auto = cfg.turbo_pad.iter().enumerate().fold(0, |s, (i, m)| if pad.raw & m != 0 { s | 1 << i } else { s });
    if keyboard {
        let (keys, turbo) = (&cfg.keys[player], &cfg.turbo_keys[player]);
        let plain = |k: u16| !turbo.contains(&k) && down(k);
        for (i, &k) in keys.iter().enumerate() { if plain(k) { b |= 1 << i; } }
        // Z also stands for B: W and Z trade places between keyboards.
        if player == 0 && *keys == DEFAULT_KEYS && plain(0x5A) { b |= B; }
        for (i, &k) in turbo.iter().enumerate() { if k != 0 && down(k) { auto |= 1 << i; } }
    }
    if beat { b | auto } else { b }
}

/// Time between two pictures of the menus.
const TICK: Duration = Duration::from_nanos(16_639_267);

/// Plays until the user leaves; false if the window was closed.
unsafe fn play(w: &mut Window, cfg: &mut Config, c: &mut Console, e: &Entry, from: From, peer: Option<Peer>) -> bool {
    let id = &e.id();
    let title = e.mod_name().unwrap_or(e.name.clone());
    w.effect = None;
    // With another PC, both start from the same point: neither save, nor cheat codes, nor lines added against slowdowns.
    let online = peer.is_some();
    let me = peer.map_or(0, |p| p.me + 1);
    let mut link = peer.and_then(|p| Link::open(p, c.n.game()).ok());
    // A mod does not start from the save of the game: its own may be beside it.
    let mut battery = if online { Battery::none() } else { Battery::open(c, save_path(id, "sav"), e.patch.as_deref().unwrap_or(e.file())) };
    if !battery.on && !online { w.say(tr("SAUVEGARDE ILLISIBLE, NON REMPLACÉE", "SAVE CANNOT BE READ, NOT REPLACED")); }
    let (mut past, mut count, mut stuck) = (Rewind::default(), 0u32, 0u32);
    // The place that F5 and F7 use: the last one saved, loaded or chosen.
    let mut slot = latest(id).unwrap_or(0);

    // The settings of this game replace the shared ones, which come back at the end.
    let mut shared = cfg.clone();
    let own = beside("jeux", format!("{id}.txt"));
    let mut had = false;
    if let Ok(t) = std::fs::read_to_string(&own) { cfg.apply(&t); had = true; }
    cfg.own = Some(had);
    let keep = |cfg: &Config, shared: &Config| {
        let mut c = Config { own: None, ..cfg.clone() };
        if cfg.own == Some(true) {
            if let Err(e) = write_whole(&own, cfg.look().as_bytes()) { eprintln!("Reglages du jeu non enregistres ({}): {e}", own.display()); }
            c.apply(&shared.look());
        } else { let _ = std::fs::remove_file(&own); }
        write_config(&c);
        c
    };
    let dir = beside("textures", e.name.clone());
    let file = texture(&e.name);
    cfg.pack = Hd::None;
    if dir.join("hires.txt").is_file() {
        match Pack::read(file) {
            Ok(p) => { c.tunes = Tunes::new(p.sounds.clone(), Box::new(texture(&e.name))); c.pack = Some(p); cfg.pack = Hd::Ready; }
            Err(why) => { cfg.pack = Hd::Bad; w.say(tr("PACK DE TEXTURES ILLISIBLE", "TEXTURE PACK CANNOT BE READ")); let _ = std::fs::write(dir.join("erreur.txt"), why); }
        }
    }
    let mut colors = cfg.palette;
    paint(w, c, colors);

    let save = |w: &mut Window, c: &mut Console, v: View, slot: usize| {
        if write_whole(&state_path(id, slot), &c.save()).is_err() { return w.say(tr("ÉTAT NON SAUVÉ", "STATE NOT SAVED")); }
        w.effect = Some(ui::Effect::saved(slot, w.shot(&c.source(), v)));
        w.voice = crate::menu::saved(SAMPLE_RATE as u32);
    };
    let load = |w: &mut Window, c: &mut Console, v: View, slot: usize| {
        match std::fs::read(state_path(id, slot)).map(|d| { let before = w.shot(&c.source(), v); (before, c.load(&d)) }) {
            Ok((before, Ok(()))) => {
                w.effect = Some(ui::Effect::loaded(slot, before, w.shot(&c.source(), v)));
                w.voice = crate::menu::loaded(SAMPLE_RATE as u32);
                w.ra.book.restart();
            }
            Ok((_, Err(why))) => w.say(why),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => w.say(tr("AUCUN ÉTAT SAUVÉ", "NO SAVED STATE")),
            Err(_) => w.say(tr("ÉTAT ILLISIBLE", "STATE CANNOT BE READ")),
        }
    };
    let mut codes = cheats::read(&if online { String::new() } else { String::from_utf8_lossy(&std::fs::read(cheats_path(id)).unwrap_or_default()).into_owned() });
    let on = cheats::pokes(&codes);
    if !on.is_empty() { w.say(&trf!("CODES DE TRICHE ACTIFS: {}", "CHEAT CODES ON: {}", on.len())); }
    c.cheat(on);
    if online { w.note = (if link.is_some() { trf!("JOUEUR {me}, PARTIE NON SAUVEGARDÉE", "PLAYER {me}, GAME NOT SAVED") } else { tr("RÉSEAU INDISPONIBLE, PARTIE NON SAUVEGARDÉE", "NO NETWORK, GAME NOT SAVED").into() }, 300); }
    w.ra.open(cfg, e);

    let gun = c.n.device_is_gun();
    w.border = gun && cfg.border;
    let mut v = w.view(Shape::Original);
    match from {
        From::State => load(w, c, v, slot),
        From::Left => match std::fs::read(left_path(id)).map(|d| c.load(&d)) { Ok(Ok(())) => {} Ok(Err(why)) => w.say(why), Err(_) => w.say(tr("ÉTAT ILLISIBLE", "STATE CANNOT BE READ")) },
        From::Start => {}
    }
    // Pictures shown for each one played, and whether the player asks for them one by one.
    let (mut slow, mut single) = (1u32, false);
    let mut pause: Option<Pause> = None;
    if w.note.1 == 0 && w.test.is_none() { w.say("F1: MENU"); }
    // The state playing on in its card.
    let mut demo = None;
    // The game behind the menu, and the settings that made it.
    let mut behind = (None, vec![]);
    let (mut screen, mut clock) = (vec![], Clock::default());
    let (mut tick, mut combo, mut was_front) = (0u32, false, false);
    // Times the buttons went to the game: those that repeat are down two times in four.
    let mut given = 0u32;
    // Buttons still down since a menu: not for the game until they are released.
    let mut stale = 0xFF;
    let (mut typed, mut still) = (String::new(), 0);
    w.due = Instant::now();
    let open = loop {
        if !w.poll(cfg) { break false; }
        w.border = gun && cfg.border;
        v = w.view(Shape::Original);
        tick = tick.wrapping_add(1);
        if tick % 64 == 2 { crash::playing(Some((id, c))); }
        // Every five seconds.
        if tick % 300 == 0 && !battery.keep(c) { w.say(tr("SAUVEGARDE IMPOSSIBLE", "CANNOT SAVE")); }
        if let Some(t) = w.ra.poll(cfg, Some(e)) { w.say(&t); }
        // Pictures of the achievements just won, or being read.
        let mut wanted: Vec<String> = w.ra.toasts.iter().map(|t| t.badge.clone()).collect();
        if let Some(p) = &pause { wanted.extend(p.wanted(cfg, &w.ra.book)); }
        w.art.poll(wanted);
        if let Some(p) = &mut pause {
            if let Some(l) = &mut link { l.idle(); }
            stale = 0xFF;
            w.pad_input(&cfg.pad);
            let choice = p.update(&w.input, cfg, (&w.ra.book, &w.art.map), &clock);
            if p.cheats != codes {
                if online { p.cheats = codes.clone(); w.say(tr("PAS À DEUX EN RÉSEAU", "NOT WHILE PLAYING ONLINE")); } else {
                    codes = p.cheats.clone();
                    c.cheat(cheats::pokes(&codes));
                    demo = None;
                    if write_whole(&cheats_path(id), cheats::write(&codes).as_bytes()).is_err() { w.say(tr("CODES NON ENREGISTRÉS", "CODES NOT SAVED")); }
                }
            }
            // Without settings of its own any more, the game takes the shared ones again.
            if cfg.own == Some(false) { if had { cfg.apply(&shared.look()); } else { shared = cfg.clone(); } }
            had = cfg.own == Some(true);
            if colors != cfg.palette { colors = cfg.palette; paint(w, c, colors); }
            (c.textures, c.sings) = (cfg.textures, cfg.tunes);
            let chosen = p.chosen();
            if chosen != demo { demo = chosen; c.rest(); if let Some(shot) = chosen.and_then(|k| c.demo(Some(std::fs::read(state_path(id, k)).ok()?))) { p.alive(shot); } }
            else if chosen.is_some() { if let Some(shot) = c.demo(None) { p.alive(shot); } }
            // Made again when a setting changes how the game looks.
            let (wide, high) = w.room();
            let look = Some((cfg.filter, cfg.force, cfg.palette, cfg.textures, cfg.exact, (wide, high)));
            let new = behind.0 != look;
            if new {
                w.dress(cfg);
                let back = framed(wide as i32, high as i32, Shape::Original, 0, cfg.exact);
                let (x, y, bw, bh) = back;
                let shot = w.shot(&c.source(), back);
                behind = (look, vec![0; wide * high]);
                ui::behind(&mut behind.1, wide, [x, y, bw, bh], &shot);
            }
            if new || p.moves() {
                screen.clone_from(&behind.1);
                p.draw(&mut screen, wide, cfg, (&w.ra.book, &w.art.map), &clock);
            }
            w.menus(&screen, wide);
            w.hush(cfg.volume);
            w.wait(TICK);
            w.dress(cfg);
            match choice {
                Choice::Stay => {}
                Choice::Resume => pause = None,
                Choice::Save(k) => { slot = k; save(w, c, v, k); pause = None; }
                Choice::Load(_) | Choice::Reset if link.is_some() => { w.say(tr("PAS À DEUX EN RÉSEAU", "NOT WHILE PLAYING ONLINE")); pause = None; }
                Choice::Load(k) => { slot = k; load(w, c, v, k); pause = None; }
                Choice::Reset => { c.reset(); w.ra.book.restart(); pause = None; }
                Choice::Quit => break true,
            }
            if pause.is_none() { keep(cfg, &shared); demo = None; c.rest(); w.point(&c.n); }
            continue;
        }
        w.point(&c.n);
        // Keys the game uses are left to it, on the consoles with a keyboard first of all.
        let typed_on = devices::keys(c.n.device);
        let free = |k: u16| !typed_on.contains(&(k as u8)) && !cfg.keys.iter().flatten().chain(cfg.turbo_keys.iter().flatten()).any(|&u| u == k);
        let front = w.front();
        let mut stop = was_front && !front && cfg.rest && link.is_none();
        was_front = front;
        let mut one = false;
        match w.input.key {
            Some(0x77 | 0x78) if link.is_some() => {}
            // F8: slower, then as usual; F9: one picture more.
            Some(0x77) if free(0x77) => {
                slow = if single || slow == 8 { 1 } else { slow * 2 };
                single = false;
                w.say(&if slow > 1 { trf!("RALENTI X1/{slow}", "SLOW MOTION X1/{slow}") } else { tr("VITESSE NORMALE", "NORMAL SPEED").into() });
                w.note.1 = 60;
            }
            Some(0x78) if free(0x78) => { if !single { w.say(tr("F9: SUIVANTE  F8: REPRENDRE", "F9: NEXT  F8: RESUME")); } (single, one) = (true, true); }
            Some(0x74) if free(0x74) => save(w, c, v, slot),
            Some(0x76) if free(0x76) && link.is_some() => w.say(tr("PAS À DEUX EN RÉSEAU", "NOT WHILE PLAYING ONLINE")),
            Some(0x76) if free(0x76) => load(w, c, v, slot),
            Some(0x75) if free(0x75) => {
                slot = (slot + 1) % ui::SLOTS;
                w.say(&trf!("EMPLACEMENT {}: {}", "SLOT {}: {}", slot + 1, if state_path(id, slot).is_file() { tr("OCCUPÉ", "USED") } else { tr("VIDE", "EMPTY") }));
            }
            Some(0x70) if free(0x70) => stop = true,
            Some(0x7B) if free(0x7B) => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
                let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
                w.png = Some(home.join("Pictures").join("nes-recomp").join(format!("{title} {now}.png")));
            }
            _ => {}
        }
        if link.is_none() && w.effect.as_ref().is_some_and(|e| e.holds()) {
            w.show(&c.source(), v);
            w.hush(cfg.volume);
            w.wait(TICK);
            continue;
        }
        let beat = given / 2 % 2 == 0;
        let b = w.buttons(cfg, 0, false, beat);
        stale &= w.buttons(cfg, 0, false, true);
        let b = b & !stale;
        // Backspace or the left trigger goes back in time, Tab or the right one runs faster.
        let held = |k: u16, pull: bool| front && (pull || free(k) && GetAsyncKeyState(k as i32) < 0);
        let (back, fast) = (held(0x08, w.pad.now.iter().any(|p| p.pull[0])), held(0x09, w.pad.now.iter().any(|p| p.pull[1])));
        // F1, Escape, or Select and Start together on a pad.
        let both = front && w.pad.now.iter().any(|p| p.buttons(&cfg.pad) & (SELECT | START) == SELECT | START);
        stop |= w.input.back || both && !combo;
        combo = both;
        if stop { w.held = w.pad.now.iter().fold(0, |s, p| s | p.buttons(&cfg.pad)); w.effect = None; cursor(ARROW); (behind.0, w.note.1) = (None, 0); clock.rest(); w.voice = crate::menu::opening(SAMPLE_RATE as u32); pause = Some(Pause::new(title.clone(), if cfg.covers { format!("0/{}", e.name) } else { String::new() }, slots(c, id), slot, codes.clone(), cfg, both)); }
        w.period = c.period();
        if w.fake && w.rate > 0 { w.period = Duration::from_secs_f64(1.0 / w.rate as f64); }
        let own = w.period.as_secs_f64();
        w.mixer.step = Mixer::paced(own, if w.every > 0 { w.pace.real } else { own }, w.sound.ahead());
        c.voices(cfg.loud, cfg.stereo);
        if let Some(l) = &mut link {
            given = given.wrapping_add(1);
            match l.turn(b) {
                Turn::Go => { stuck = 0; c.agree(l); let pcm = c.foreseen(); w.hear(&pcm, cfg.volume); }
                Turn::Wait => { stuck += 1; if stuck % 60 == 30 { w.say(tr("ATTENTE DE L'AUTRE JOUEUR", "WAITING FOR THE OTHER PLAYER")); } }
                end => {
                    // The game goes on alone from what is on screen.
                    c.adopt();
                    link = None;
                    w.say(if end == Turn::Apart { tr("LES DEUX PARTIES DIFFÈRENT: LIAISON COUPÉE", "THE TWO GAMES DIFFER: DISCONNECTED") } else { tr("L'AUTRE JOUEUR EST PARTI", "THE OTHER PLAYER LEFT") });
                }
            }
            w.show(&c.source(), v);
            clock.beat();
            w.wait(w.period);
            continue;
        }
        if !back && !fast && (single && !one || !single && tick % slow != 0) {
            w.show(&c.source(), v);
            w.hush(cfg.volume);
            w.wait(w.period);
            continue;
        }
        let four = matches!(c.n.device, 2 | 3);
        c.n.pad = [b, w.buttons(cfg, 1, !typed_on.is_empty(), beat), if four { w.buttons(cfg, 2, true, beat) } else { 0 }, if four { w.buttons(cfg, 3, true, beat) } else { 0 }];
        given = given.wrapping_add(1);
        if c.n.device > devices::PADS {
            (c.n.aim, c.n.trigger) = w.mouse(v);
            // A shot outside the screen: guns sold for PCs send the right button for it.
            if gun && front && GetAsyncKeyState(2) < 0 { (c.n.aim, c.n.trigger) = ((-99, -99), true); }
            c.n.keys = typed_on.iter().enumerate().filter(|k| front && *k.1 != 0 && GetAsyncKeyState(*k.1 as i32) < 0).fold(0, |s, k| s | 1 << k.0);
        }
        if c.n.reads_codes() {
            // Digits typed, or sent by a USB reader; French keyboards give the others without Shift.
            for k in w.input.text.chars() {
                if let Some(d) = k.to_digit(10).or_else(|| "à&é\"'(-è_ç".chars().position(|d| d == k).map(|d| d as u32)) { typed.push((b'0' + d as u8) as char); still = 0; }
            }
            still += 1;
            // One second without another digit: the code is complete.
            if still > 60 && !typed.is_empty() { c.n.swipe(&typed); typed.clear(); }
        }
        c.n.boost = if online { 0 } else { ui::speeds()[cfg.speed as usize].1 };
        c.textures = cfg.textures;
        // Three times faster than it was played.
        if back { if tick % 2 == 0 { past.back(&mut c.n); w.ra.book.restart(); } w.note = ("<<".into(), 2); } else if fast { w.note = (">>".into(), 2); }
        let times = if fast && !back { ui::FAST[cfg.fast as usize] } else { 1 };
        // Playing ahead would show what a rewind just left.
        let ahead = if fast || back { 0 } else { cfg.ahead as u32 };
        for k in 1..=times {
            c.play(k < times || ahead > 0);
            count += 1;
            // Going back plays again what was played: nothing to win there.
            if back { continue; }
            if !online && w.ra.frame(c, cfg) { w.voice = ui::chime(SAMPLE_RATE as u32); write_won(cfg); }
            if count % Rewind::EVERY == 0 { past.push(&c.n); }
        }
        if !fast && !back && !single && slow == 1 { w.hear(&c.pcm(), cfg.volume); } else { w.sound.rest(); }
        // What these buttons will show in a moment is shown now; the game itself goes on at its own pace.
        if ahead > 0 { c.foresee(ahead); }
        w.show(&c.source(), v);
        clock.beat();
        // The sound card has its own clock: follow it, so that its queue never runs dry nor overflows.
        w.wait(if fast { w.period } else { w.period.mul_f64(1.0 + 0.005 * w.sound.ahead().clamp(-1.0, 1.0)) });
        if !fast { w.linger(); }
    };
    crash::playing(None);
    cursor(ARROW);
    w.effect = None;
    w.border = false;
    w.voice.clear();
    w.ra.close();
    cfg.pack = Hd::Unknown;
    // The second call waits for the first, and tries again if it failed.
    battery.keep(c);
    if !battery.keep(c) && !battery.keep(c) { eprintln!("Sauvegarde impossible ({})", battery.path.display()); }
    // Not for a game only looked at.
    if cfg.resume && count > 600 && !online && w.test.is_none() { let _ = write_whole(&left_path(id), &c.save()); }
    *cfg = keep(cfg, &shared);
    open
}
/// An achievement must not be lost if the program stops: written at once, among the shared settings.
fn write_won(cfg: &Config) { write_config(&Config { waiting: cfg.waiting.clone(), ..read_config() }); }

fn alone(path: &Path) -> Entry { Entry { name: path.file_stem().unwrap_or_default().to_string_lossy().into(), kind: 0, place: Place::File(path.into()), patch: None } }
/// A game given by its path, or dropped on the program: played at once.
pub fn direct(path: &Path) {
    if let Err(why) = start(&std::path::absolute(path).unwrap_or(path.into())) {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        unsafe { MessageBoxW(null(), wide(&why).as_ptr(), wide("NES RECOMP").as_ptr(), 0x30); }
    }
}
fn start(path: &Path) -> Result<(), String> {
    let mut cfg = read_config();
    if !path.exists() { return Err(trf!("FICHIER ABSENT\n{}", "FILE NOT FOUND\n{}", path.display())); }
    let e = if path.is_file() && !path.extension().is_some_and(|k| k.eq_ignore_ascii_case("zip")) { alone(path) } else {
        let mut l = Library::scan(path);
        // A folder, or several games: to be chosen.
        if path.is_dir() || l.games.len() > 1 { launcher(Some(path)); return Ok(()); }
        l.games.pop().ok_or(tr("AUCUN JEU ICI", "NO GAMES HERE"))?
    };
    let mut c = e.open()?;
    unsafe {
        FreeConsole();
        let mut w = Window::open(&e.name, true);
        cfg.full = true;
        let left = cfg.resume && left_path(&e.id()).is_file();
        if left { w.say(tr("REPRISE DE LA PARTIE. POUR RECOMMENCER: F1", "GAME CONTINUED. TO START AGAIN: F1")); }
        play(&mut w, &mut cfg, &mut c, &e, if left { From::Left } else { From::Start }, None);
        DestroyWindow(w.hwnd);
    }
    Ok(())
}

/// --window <game> [pictures] [filter] [sync] [card] [beam] [tot]: as it is played, on the screen; then how regular the pictures were.
/// `fake` and `forced`: see `Window`.
pub fn measure(path: &Path, n: u32, filter: Option<u8>, fake: bool, forced: bool, beam: bool, early: bool) {
    let e = alone(path);
    let (mut cfg, mut c) = (read_config(), match e.open() { Ok(c) => c, Err(why) => return println!("REFUSE {why}") });
    unsafe {
        let mut w = Window::open(&e.name, true);
        cfg.full = true;
        (w.test, w.fake, w.forced) = (Some((n, vec![])), fake, forced);
        if let Some(f) = filter { cfg.filter = f.min(filter::names().len() as u8 - 1); }
        cfg.beam |= beam;
        w.late.off = early;
        // Nothing stops the game while it is measured.
        cfg.rest = false;
        play(&mut w, &mut cfg, &mut c, &e, From::Start, None);
        // The first second starts everything.
        let all: Vec<f64> = w.test.take().map_or(vec![], |t| t.1).windows(2).skip(60).map(|t| (t[1] - t[0]).as_secs_f64() * 1000.0).collect();
        let (own, mean) = (c.period().as_secs_f64() * 1000.0, all.iter().sum::<f64>() / all.len().max(1) as f64);
        let off = |by: f64| all.iter().filter(|t| (*t - mean).abs() > by).count();
        println!("image={} ecran={} par_image={} jeu={own:.2} moyenne={mean:.2} pire={:.2} ecarts_1ms={} ecarts_5ms={} sur={} filtre_carte={} son={} avance_son={:.1} {}", match &w.screen { Some(s) if s.graphics => "direct3d", Some(_) => "direct3d_processeur", None => "gdi" }, w.rate, w.every, all.iter().fold(0.0, |a, &b| b.max(a)), off(1.0), off(5.0), all.len(), w.card(), match (&w.sound.short, &w.sound.wave) { (Some(_), _) => "court", (_, Some(_)) => "ancien", _ => "aucun" }, w.sound.ahead(), w.late);
        DestroyWindow(w.hwnd);
    }
}

/// `dir`: a folder or an archive to look into, instead of the usual one.
pub fn launcher(dir: Option<&Path>) {
    let mut cfg = read_config();
    if let Some(d) = dir { cfg.dir = std::path::absolute(d).unwrap_or(d.into()); }
    if cfg.keys[0].contains(&0) { cfg.keys[0] = DEFAULT_KEYS; }
    let games = |dir: &Path| if dir.as_os_str().is_empty() { vec![] } else { Library::scan(dir).games.into_iter().map(|entry| Game { entry, state: false, left: false }).collect::<Vec<_>>() };
    let list = games(&cfg.dir);
    let mut l = Launcher::new(cfg, list);
    l.mods = config_path().with_file_name("mods");
    if crash::news() { l.status = trf!("LE PROGRAMME S'EST ARRÊTÉ LA DERNIÈRE FOIS. RAPPORT: {}", "THE PROGRAM CRASHED LAST TIME. REPORT: {}", crash::path().display()); }
    // Where the last question to GameBanana is answered: older ones no longer matter.
    let mut site: Option<Receiver<Result<mods::Page, String>>> = None;
    // Search for another player, and the one found.
    let (mut lobby, mut peer): (Option<(Entry, Lobby)>, Option<Peer>) = (None, None);
    unsafe {
        FreeConsole();
        let mut w = Window::open("NES RECOMP", l.cfg.full);
        let mut screen: Box<Screen> = vec![0; ui::PW * ui::PH].into_boxed_slice().try_into().unwrap();
        let mut preview: Option<(Entry, Result<Console, String>)> = None;
        let mut resumed = false;
        // The settings are drawn on the launcher as it was when they opened, at the size of the window.
        let (mut under, mut over): ((Option<(usize, usize)>, Vec<u32>), Vec<u32>) = ((None, vec![]), vec![]);
        while w.poll(&mut l.cfg) {
            w.pad_input(&l.cfg.pad);
            if w.ra.poll(&mut l.cfg, None).is_some() || l.cfg.said == tr("Connecté", "Connected") { l.cfg.said = tr("Connexion réussie", "Connected to the account").into(); write_config(&l.cfg); }
            let input = std::mem::take(&mut w.input);
            let mut order = l.update(&input);
            if let Some((e, b)) = &mut lobby {
                peer = b.poll();
                if let Some(c) = &b.code { l.known(c); }
                if let Some(t) = b.trouble() { l.status = t.into(); }
                if peer.is_some() { order = Order::Play(e.clone(), From::Start); }
            }
            // The game takes over the port.
            if peer.is_some() { lobby = None; l.found_player(); l.status.clear(); }
            match order {
                Order::Nothing => {}
                Order::Quit => break,
                Order::Ask(e, ask) => {
                    let ((to, from), dir) = (channel(), l.mods.clone());
                    std::thread::spawn(move || { let _ = to.send(mods::answer(&e, &dir, ask, &web::mods)); });
                    site = Some(from);
                }
                Order::Rescan => { l.games = games(&l.cfg.dir); l.filter(); l.status.clear(); write_config(&l.cfg); }
                Order::Alone => lobby = None,
                Order::Call(a) => if let Some((_, b)) = &mut lobby { b.call(a); },
                Order::Online(e, local) => {
                    let ready = e.open().and_then(|c| {
                        if c.n.device > 3 { return Err(tr("CE JEU NE SE JOUE PAS EN RÉSEAU", "THIS GAME CANNOT BE PLAYED ONLINE").into()); }
                        Lobby::open(c.n.game(), local).map_err(|e| trf!("RÉSEAU INDISPONIBLE: {e}", "NO NETWORK: {e}"))
                    });
                    match ready { Ok(b) => lobby = Some((e, b)), Err(why) => { l.found_player(); l.status = why.replace('\n', ": "); } }
                }
                Order::Play(e, from) => {
                    let with = peer.take();
                    if with.is_some() { l.played(e.id()); }
                    preview = None;
                    write_config(&l.cfg);
                    match e.open() {
                        Ok(mut c) => { l.status.clear(); l.cfg.full = true; if !play(&mut w, &mut l.cfg, &mut c, &e, from, with) { break; } }
                        Err(why) => l.status = why.replace('\n', ": "),
                    }
                    w.due = Instant::now();
                    l.filter();
                }
            }
            if let Some(Ok(r)) = site.as_ref().map(|w| w.try_recv()) { site = None; l.found(r); }
            if l.still % 30 == 0 { if let Some(g) = l.selected_mut() { let id = g.entry.id(); (g.state, g.left) = (latest(&id).is_some(), left_path(&id).is_file()); } }
            // Half a second on the same game starts its preview.
            let chosen = l.selected().map(|g| &g.entry);
            if preview.as_ref().map(|p| &p.0) != chosen { preview = None; }
            if let (None, Some(e), true) = (&preview, chosen, l.still > 30) {
                let mut c = e.open();
                // Where the player left, if there is a state.
                resumed = c.as_mut().is_ok_and(|c| l.cfg.resume && std::fs::read(left_path(&e.id())).is_ok_and(|d| c.load(&d).is_ok()) || latest(&e.id()).is_some_and(|k| std::fs::read(state_path(&e.id(), k)).is_ok_and(|d| c.load(&d).is_ok())));
                preview = Some((e.clone(), c));
            }
            let tick = l.still;
            let shown = match &mut preview {
                Some((_, Ok(c))) => { c.n.pad[0] = if tick % 128 < 4 && !resumed { START } else { 0 }; c.play(false); Ok(c.source()) }
                Some((_, Err(why))) => Err(why.as_str()),
                None => Err("..."),
            };
            w.art.poll(l.wanted());
            // The settings come over the launcher as it was.
            let size = w.room();
            if l.board().is_none() || under.0 != Some(size) { l.draw(&mut screen, shown.as_ref().map_err(|e| *e), &w.art.map); }
            if let Some(b) = l.board() {
                let new = under.0 != Some(size);
                if new { under = (Some(size), vec![0; size.0 * size.1]); ui::behind(&mut under.1, size.0, [0, 0, size.0 as i32, size.1 as i32], &(screen.to_vec(), ui::PW)); }
                if new || b.moves() { over.clone_from(&under.1); b.draw(&mut over, size.0, &l.cfg); }
                w.menus(&over, size.0);
            } else { under.0 = None; w.menus(&screen[..], ui::PW); }
            w.wait(TICK);
        }
        write_config(&l.cfg);
        DestroyWindow(w.hwnd);
    }
}

#[test]
fn sound_keeps_its_length_and_level() {
    let mut m = Mixer::new();
    m.run(&[[1000; 2]; 800]);
    assert!(m.out.len() == 800 && m.out[3..].iter().all(|s| *s == [1000; 2]));
    m.step = 0.998;
    let mut n = 0;
    for _ in 0..100 { m.run(&[[1000; 2]; 800]); n += m.out.len(); assert!(m.out.iter().all(|s| (999..=1000).contains(&s[0]) && s[0] == s[1])); }
    assert!((80159..=80162).contains(&n), "{n}");
}
#[test]
fn xbox_pads_are_known_by_their_name() {
    assert_eq!(xbox(r"\\?\HID#VID_045E&PID_02FF&IG_00#8&35ce"), Some((0x45E, 0x2FF)));
    assert_eq!((xbox(r"\\?\HID#VID_054C&PID_0CE6&MI_03#8&35ce"), xbox("IG_"), xbox("é IG_ VID_é")), (None, None, None));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_that_repeats_goes_up_and_down() {
        let mut c = Config::default();
        let held = |c: &Config, raw: u32, key: u16, beat: bool| played(c, 0, Held { raw, ..Held::default() }, true, beat, |k| k == key);
        // As usual while none is chosen: X of an Xbox pad is B, and Z stands for B.
        for beat in [false, true] { assert_eq!((held(&c, 0x4000, 0, beat), held(&c, 0, 0x5A, beat), held(&c, 0, 0x58, beat)), (B, B, A)); }
        (c.turbo_keys[0], c.turbo_pad) = ([0x51, 0x5A], [0, 0x4000]);
        // Chosen to repeat, X and Z do nothing else; Q repeats A.
        for (raw, key, bit) in [(0x4000, 0, B), (0, 0x5A, B), (0, 0x51, A)] { assert_eq!((held(&c, raw, key, true), held(&c, raw, key, false)), (bit, 0)); }
        // A button held beside it stays down, and the keys of the other player are not for this one.
        assert_eq!(held(&c, 0x4000 | 0x2000, 0, false), B);
        assert_eq!(played(&c, 1, Held::default(), true, true, |k| k == 0x51), 0);
    }
}
