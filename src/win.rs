//! Minimal Win32 front end: no dependency, and GDI does the scaling.
use crate::{cheats::Cheats, filter, mods};
use crate::ui::{self, Choice, Config, Game, Input, Launcher, Order, Pause, Screen, DEFAULT_KEYS};
use crate::net::{Link, Lobby, Peer, Turn};
use crate::{devices, filter::Filter, load, pack::Pack, png, scout::Scout, state::Rewind, repair, Entry, Misses, Nes, Table, H, SAMPLE_RATE, W};
use std::io::Write as _;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::{ffi::c_void, mem::size_of, path::{Path, PathBuf}, ptr::null, sync::mpsc, time::{Duration, Instant}};

type Ptr = *const c_void;
#[repr(C)]
struct WndClass { style: u32, proc: extern "system" fn(Ptr, u32, usize, isize) -> isize, cls: i32, wnd: i32, inst: Ptr, icon: Ptr, cursor: Ptr, brush: Ptr, menu: *const u16, name: *const u16 }
#[repr(C)]
#[derive(Clone, Copy)]
struct Msg { hwnd: Ptr, msg: u32, w: usize, l: isize, time: u32, x: i32, y: i32 }
#[repr(C)]
struct Dib { size: u32, w: i32, h: i32, planes: u16, bits: u16, comp: u32, image: u32, xp: i32, yp: i32, used: u32, important: u32 }

#[link(name = "user32")]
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
    fn SetForegroundWindow(h: Ptr) -> i32;
    fn SetWindowLongW(h: Ptr, i: i32, v: i32) -> i32;
    fn SetWindowPos(h: Ptr, after: Ptr, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    fn GetWindowRect(h: Ptr, r: *mut [i32; 4]) -> i32;
    fn MonitorFromWindow(h: Ptr, flags: u32) -> Ptr;
    fn GetMonitorInfoW(m: Ptr, i: *mut Monitor) -> i32;
    fn GetClientRect(h: Ptr, r: *mut [i32; 4]) -> i32;
    fn GetDC(h: Ptr) -> Ptr;
    fn ReleaseDC(h: Ptr, dc: Ptr) -> i32;
    fn GetAsyncKeyState(k: i32) -> i16;
    fn GetCursorPos(p: *mut [i32; 2]) -> i32;
    fn ScreenToClient(h: Ptr, p: *mut [i32; 2]) -> i32;
    fn GetForegroundWindow() -> Ptr;
    fn LoadCursorW(i: Ptr, n: Ptr) -> Ptr;
    fn SetProcessDPIAware() -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn StretchDIBits(dc: Ptr, x: i32, y: i32, w: i32, h: i32, sx: i32, sy: i32, sw: i32, sh: i32, bits: Ptr, info: *const Dib, usage: u32, rop: u32) -> i32;
    fn SetStretchBltMode(dc: Ptr, m: i32) -> i32;
    fn PatBlt(dc: Ptr, x: i32, y: i32, w: i32, h: i32, rop: u32) -> i32;
}
#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(ms: u32) -> u32;
    fn waveOutOpen(h: *mut Ptr, dev: u32, f: *const WaveFormat, cb: usize, inst: usize, flags: u32) -> u32;
    fn waveOutPrepareHeader(h: Ptr, b: *mut WaveHdr, size: u32) -> u32;
    fn waveOutWrite(h: Ptr, b: *mut WaveHdr, size: u32) -> u32;
    fn joyGetPosEx(id: u32, s: *mut JoyState) -> u32;
}
#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryA(name: *const u8) -> Ptr;
    fn GetProcAddress(m: Ptr, name: *const u8) -> Ptr;
    fn FreeConsole() -> i32;
}
#[repr(C)]
struct Monitor { size: u32, full: [i32; 4], work: [i32; 4], flags: u32 }

#[repr(C)]
struct WaveFormat { tag: u16, channels: u16, rate: u32, bytes: u32, align: u16, bits: u16, extra: u16 }
#[repr(C)]
struct WaveHdr { data: *const i16, len: u32, recorded: u32, user: usize, flags: u32, loops: u32, next: Ptr, reserved: usize }

const BUFFERS: usize = 6;
/// Sound queue; stays silent when the PC has no output.
struct Sound { out: Ptr, hdr: Box<[WaveHdr; BUFFERS]>, pcm: Box<[[i16; 1024]; BUFFERS]>, turn: usize }

impl Sound {
    unsafe fn open() -> Sound {
        let pcm = Box::new([[0; 1024]; BUFFERS]);
        let hdr = Box::new(std::array::from_fn(|i| WaveHdr { data: pcm[i].as_ptr(), len: 2048, recorded: 0, user: 0, flags: 0, loops: 0, next: null(), reserved: 0 }));
        let mut s = Sound { out: null(), hdr, pcm, turn: 0 };
        let f = WaveFormat { tag: 1, channels: 1, rate: SAMPLE_RATE, bytes: SAMPLE_RATE * 2, align: 2, bits: 16, extra: 0 };
        if waveOutOpen(&mut s.out, u32::MAX, &f, 0, 0, 0) != 0 { s.out = null(); return s; }
        for h in s.hdr.iter_mut() { waveOutPrepareHeader(s.out, h, size_of::<WaveHdr>() as u32); }
        s
    }
    unsafe fn play(&mut self, pcm: &[i16], volume: u8) {
        const QUEUED: u32 = 16;
        if self.out.is_null() { return; }
        // Nothing left playing: put some silence ahead so that small delays stay inaudible.
        let silence = if self.hdr.iter().all(|h| h.flags & QUEUED == 0) { 2 } else { 0 };
        for k in 0..=silence {
            let i = self.turn;
            if self.hdr[i].flags & QUEUED != 0 { return; }
            if k < silence { self.pcm[i] = [0; 1024]; } else { for (o, s) in self.pcm[i].iter_mut().zip(pcm) { *o = (*s as i32 * volume as i32 / 10) as i16; } }
            self.hdr[i].len = pcm.len() as u32 * 2;
            waveOutWrite(self.out, &mut self.hdr[i], size_of::<WaveHdr>() as u32);
            self.turn = (i + 1) % BUFFERS;
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct PadState { packet: u32, buttons: u16, triggers: [u8; 2], lx: i16, ly: i16, rx: i16, ry: i16 }
/// Any pad known to Windows: position of the axes, buttons, then the cross in hundredths of a degree.
#[repr(C)]
#[derive(Default)]
struct JoyState { size: u32, flags: u32, axes: [u32; 6], buttons: u32, number: u32, cross: u32, reserved: [u32; 2] }
/// Directions of such a pad, as buttons of the console.
const fn directions(x: u32, y: u32, cross: u32) -> u8 {
    let mut b = 0;
    if x < 0x4000 { b |= 64; } else if x > 0xC000 { b |= 128; }
    if y < 0x4000 { b |= 16; } else if y > 0xC000 { b |= 32; }
    if cross < 36000 {
        if cross <= 4500 || cross >= 31500 { b |= 16; }
        if cross >= 4500 && cross <= 13500 { b |= 128; }
        if cross >= 13500 && cross <= 22500 { b |= 32; }
        if cross >= 22500 && cross <= 31500 { b |= 64; }
    }
    b
}
const _: () = assert!(directions(0x7FFF, 0x7FFF, 0xFFFF) == 0 && directions(0, 0x7FFF, 0xFFFF) == 64 && directions(0x7FFF, 0x7FFF, 4500) == 144 && directions(0x7FFF, 0xFFFF, 27000) == 96);
type ReadPad = unsafe extern "system" fn(u32, *mut PadState) -> u32;
/// Xbox-compatible pads, looked up at run time so that the game starts without the DLL; without any, the other pads.
/// `pull`: triggers of the first one. `xbox`: those present.
struct Pad { read: Option<ReadPad>, wait: [u32; 4], xbox: [bool; 4], pull: [u8; 2] }

impl Pad {
    unsafe fn open() -> Pad {
        let m = LoadLibraryA(b"xinput9_1_0.dll\0".as_ptr());
        let f = if m.is_null() { null() } else { GetProcAddress(m, b"XInputGetState\0".as_ptr()) };
        Pad { read: if f.is_null() { None } else { Some(std::mem::transmute::<Ptr, ReadPad>(f)) }, wait: [0; 4], xbox: [false; 4], pull: [0; 2] }
    }
    unsafe fn buttons(&mut self, player: usize, map: &[u32; 4]) -> u8 {
        let (raw, cross) = self.raw(player, map);
        map.iter().enumerate().fold(cross, |b, (i, m)| if raw & m != 0 { b | 1 << i } else { b })
    }
    /// Buttons, numbered as in `ui::DEFAULT_PAD`, and directions.
    unsafe fn raw(&mut self, player: usize, map: &[u32; 4]) -> (u32, u8) {
        if player == 0 { self.pull = [0; 2]; }
        // Asking for an absent pad is slow: retry every two seconds.
        if self.wait[player] > 0 { self.wait[player] -= 1; return (0, 0); }
        let mut s = PadState::default();
        self.xbox[player] = self.read.is_some_and(|read| read(player as u32, &mut s) == 0);
        if !self.xbox[player] {
            let mut j = JoyState { size: size_of::<JoyState>() as u32, flags: 0xFF, ..Default::default() };
            // shortcut: Windows also lists Xbox pads here, so the others wait until none is left; tell them apart if someone mixes both.
            if self.xbox.contains(&true) || joyGetPosEx(player as u32, &mut j) != 0 { self.wait[player] = 120; return (0, 0); }
            // Lower triggers of most pads, unless they were given another use.
            if player == 0 { for k in 0..2 { let b = 1 << (6 + k); if j.buttons & b != 0 && !map.iter().any(|m| m >> 16 & b != 0) { self.pull[k] = 255; } } }
            return (j.buttons << 16, directions(j.axes[0], j.axes[1], j.cross));
        }
        if player == 0 { self.pull = s.triggers; }
        let b = |mask: u16, bit: u8| if s.buttons & mask != 0 { bit } else { 0 };
        let axis = |v: i16, lo: u8, hi: u8| if v < -12000 { lo } else if v > 12000 { hi } else { 0 };
        (s.buttons as u32 & 0xFFF0, b(1, 16) | b(2, 32) | b(4, 64) | b(8, 128) | axis(s.lx, 64, 128) | axis(s.ly, 32, 16))
    }
}

extern "system" fn proc(h: Ptr, m: u32, w: usize, l: isize) -> isize {
    if m == 2 { unsafe { PostQuitMessage(0) }; return 0; } // WM_DESTROY
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// How much of the picture to show: the original 4:3, as much as the window allows, or all of it.
#[derive(Clone, Copy, PartialEq)]
enum Shape { Original, Adaptive, Whole }

/// (source width, destination x, y, width, height): the view widens with the window, from 256 up to 16:9.
const fn fit(cw: i32, ch: i32, shape: Shape) -> (i32, i32, i32, i32, i32) {
    let want = 240 * cw / ch;
    // Original pixels were a little wide: 256 of them fill a 4:3 screen.
    if matches!(shape, Shape::Original) || matches!(shape, Shape::Whole) && want < 426 {
        let (sw, a, b) = if matches!(shape, Shape::Original) { (256, 4, 3) } else { (426, 16, 9) };
        let (dw, dh) = if cw * b > ch * a { (ch * a / b, ch) } else { (cw, cw * b / a) };
        return (sw, (cw - dw) / 2, (ch - dh) / 2, dw, dh);
    }
    let sw = if want < 256 { 256 } else if want > 426 { 426 } else { want & !1 };
    let (dw, dh) = if want < 256 { (cw, cw * 240 / 256) } else if want > 427 { (ch * 16 / 9, ch) } else { (cw, ch) };
    (sw, (cw - dw) / 2, (ch - dh) / 2, dw, dh)
}
/// The same inside a border `edge` dots wide.
const fn framed(cw: i32, ch: i32, shape: Shape, edge: i32) -> (i32, i32, i32, i32, i32) {
    let (sw, x, y, w, h) = fit(if cw > 2 * edge { cw - 2 * edge } else { 1 }, if ch > 2 * edge { ch - 2 * edge } else { 1 }, shape);
    (sw, x + edge, y + edge, w, h)
}
const _: () = {
    assert!(matches!(framed(1920, 1080, Shape::Original, 30), (256, 280, 30, 1360, 1020)));
    assert!(matches!(fit(1920, 1080, Shape::Adaptive), (426, 0, 0, 1920, 1080)));
    assert!(matches!(fit(1024, 768, Shape::Adaptive), (320, 0, 0, 1024, 768)));
    assert!(matches!(fit(3440, 1440, Shape::Adaptive), (426, 440, 0, 2560, 1440)));
    assert!(matches!(fit(600, 1200, Shape::Adaptive), (256, 0, 319, 600, 562)));
    assert!(matches!(fit(1920, 1080, Shape::Original), (256, 240, 0, 1440, 1080)));
    assert!(matches!(fit(1024, 768, Shape::Whole), (426, 0, 96, 1024, 576)));
};

/// Settings are shared by the launcher and every game.
fn config_path() -> PathBuf {
    match std::env::var_os("APPDATA") { Some(d) => Path::new(&d).join("nes-recomp").join("reglages.txt"), None => "nes-recomp.txt".into() }
}
fn read_config() -> Config { Config::read(&std::fs::read_to_string(config_path()).unwrap_or_default()) }
fn write_config(c: &Config) {
    let p = config_path();
    if let Err(e) = write_whole(&p, c.write().as_bytes()) { eprintln!("Reglages non enregistres ({}): {e}", p.display()); }
}

/// Replaces a file in one go: a crash or a power cut leaves the old one or the new one, never half of it.
fn write_whole(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() { std::fs::create_dir_all(d)?; }
    let mut new = path.as_os_str().to_owned();
    new.push(format!(".{}.tmp", std::process::id()));
    let write = || { let mut f = std::fs::File::create(&new)?; f.write_all(data)?; f.sync_all()?; drop(f); std::fs::rename(&new, path) };
    write().inspect_err(|_| { let _ = std::fs::remove_file(&new); })
}

/// Memory kept by the battery of the cartridge, written while playing by a thread of its own.
struct Battery { path: PathBuf, last: Vec<u8>, job: Option<std::thread::JoinHandle<std::io::Result<()>>>, on: bool }
impl Battery {
    /// `on` stays false when a save exists but cannot be read: it must not be replaced.
    fn open(n: &mut Nes, path: PathBuf, beside: &Path) -> Battery {
        // Saves used to be kept beside the game.
        let none = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
        let read = std::fs::read(&path).or_else(|e| if none(&e) { std::fs::read(beside) } else { Err(e) });
        let on = !n.battery || match read { Ok(d) if d.len() <= n.wram.len() => { n.wram[..d.len()].copy_from_slice(&d); true } Err(e) => none(&e), _ => false };
        Battery { path, last: vec![], job: None, on }
    }
    /// Writes the memory if it changed; false if the previous writing failed.
    fn keep(&mut self, n: &Nes) -> bool {
        let done = self.job.take().is_none_or(|j| matches!(j.join(), Ok(Ok(()))));
        if !done { self.last.clear(); }
        let now = &n.wram[..n.ram_len];
        if self.on && n.battery && self.last != now {
            self.last = now.to_vec();
            let (path, data) = (self.path.clone(), self.last.clone());
            self.job = Some(std::thread::spawn(move || write_whole(&path, &data)));
        }
        done
    }
}

/// Saved games belong to the title, whether it was recompiled or not.
fn save_path(title: &str, kind: &str) -> PathBuf { config_path().with_file_name("sauvegardes").join(format!("{title}.{kind}")) }

fn state_path(title: &str, slot: usize) -> PathBuf { save_path(title, &if slot == 0 { "etat".into() } else { format!("etat{}", slot + 1) }) }
/// The state saved last.
fn latest(title: &str) -> Option<usize> {
    (0..ui::SLOTS).filter_map(|k| Some((std::fs::metadata(state_path(title, k)).ok()?.modified().ok()?, k))).max().map(|m| m.1)
}

/// Cheat codes of a game, one per line.
fn cheats_path(title: &str) -> PathBuf { config_path().with_file_name("triches").join(format!("{title}.txt")) }

struct Window { hwnd: Ptr, dib: Dib, filter: Filter, kind: u8, sound: Sound, pad: Pad, due: Instant, full: bool, place: [i32; 4], input: Input, held: u8, repeat: u32,
    /// Buttons held on the pad, as numbered there; number of the palette in use; where the next picture is to be saved.
    raw: u32, palette: u8, shot: Option<PathBuf>,
    /// Message shown over the picture, for how many more, and that picture.
    note: (String, u32), noted: Vec<u32>,
    /// Picture laid over the launcher, and its place.
    art: Option<(std::sync::Arc<crate::image::Picture>, (i32, i32, i32, i32))>,
    /// White border asked for the running game.
    border: bool }

impl Window {
    unsafe fn open(title: &str) -> Window {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (class, name) = (wide("nes-recomp"), wide(title));
        let dib = Dib { size: 40, w: W as i32, h: -(H as i32), planes: 1, bits: 32, comp: 0, image: 0, xp: 0, yp: 0, used: 0, important: 0 };
        SetProcessDPIAware();
        timeBeginPeriod(1);
        RegisterClassW(&WndClass { style: 3, proc, cls: 0, wnd: 0, inst: null(), icon: null(), cursor: LoadCursorW(null(), 32512 as Ptr), brush: null(), menu: null(), name: class.as_ptr() });
        let hwnd = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0x10CF_0000, 100, 100, 1296, 759, null(), null(), null(), null());
        assert!(!hwnd.is_null(), "fenetre refusee par Windows");
        Window { hwnd, dib, filter: Filter::default(), kind: 0, sound: Sound::open(), pad: Pad::open(), due: Instant::now(), full: false, place: [0; 4], input: Input::default(), held: 0, repeat: 0, raw: 0, palette: 0, shot: None, note: (String::new(), 0), noted: vec![], art: None, border: false }
    }

    /// Reads messages into `input`; false once the window is closed.
    unsafe fn poll(&mut self, cfg: &mut Config) -> bool {
        self.input = Input::default();
        let mut m: Msg = std::mem::zeroed();
        while PeekMessageW(&mut m, null(), 0, 0, 1) != 0 {
            let i = &mut self.input;
            match m.msg {
                0x12 => return false, // WM_QUIT
                0x100 | 0x104 => { // WM_KEYDOWN, WM_SYSKEYDOWN
                    // Bit 30: the key was already down.
                    if m.l & 1 << 30 == 0 { i.key = Some(m.w as u16); }
                    match m.w {
                        0x26 => i.up = true, 0x28 => i.down = true, 0x25 => i.left = true, 0x27 => i.right = true,
                        0x0D if m.msg == 0x104 => cfg.full = !cfg.full, // Alt+Enter
                        0x0D => i.ok |= m.l & 1 << 30 == 0, 0x1B => i.back |= m.l & 1 << 30 == 0,
                        0x7A => cfg.full = !cfg.full, // F11
                        0x09 => i.menu = true, 0x21 => i.page_up = true, 0x22 => i.page_down = true, 0x08 => i.erase = true,
                        _ => {}
                    }
                }
                0x102 => if let Some(c) = char::from_u32(m.w as u32) { if !c.is_control() { i.text.push(c); } },
                _ => {}
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if cfg.full != self.full { self.set_full(cfg.full); }
        self.kind = cfg.filter;
        if cfg.palette != self.palette {
            self.palette = cfg.palette;
            // Colours of the player's choice go beside the settings.
            let file = std::fs::read(config_path().with_file_name("palette.pal")).ok();
            let colors = filter::palette(cfg.palette, file.as_deref());
            if colors.is_none() { self.say("PALETTE.PAL ABSENT OU ILLISIBLE"); }
            let pack = self.filter.pack.take();
            self.filter = Filter::new(&colors.unwrap_or(crate::COLORS));
            self.filter.pack = pack;
            if let Some(p) = &mut self.filter.pack { p.renew(); }
        }
        true
    }

    fn say(&mut self, t: &str) { self.note = (t.into(), 90); }

    /// Buttons of one of the first two players, from the keyboard and the pad.
    unsafe fn buttons(&mut self, cfg: &Config, player: usize) -> u8 {
        if GetForegroundWindow() != self.hwnd { return 0; }
        let mut b = self.pad.buttons(player, &cfg.pad);
        for (i, &k) in cfg.keys[player].iter().enumerate() { if GetAsyncKeyState(k as i32) < 0 { b |= 1 << i; } }
        // Z also stands for B: W and Z trade places between keyboards.
        if player == 0 && cfg.keys[0] == DEFAULT_KEYS && GetAsyncKeyState(0x5A) < 0 { b |= 2; }
        // Opposite directions at once crash some games.
        for both in [0x30, 0xC0] { if b & both == both { b &= !both; } }
        b
    }

    /// The pad drives the menus too, repeating while a direction is held.
    unsafe fn pad_input(&mut self, map: &[u32; 4]) {
        let (raw, b) = if GetForegroundWindow() == self.hwnd { self.pad.raw(0, map) } else { (0, 0) };
        let b = map.iter().enumerate().fold(b, |b, (i, m)| if raw & m != 0 { b | 1 << i } else { b });
        self.input.pad = raw & !self.raw;
        self.raw = raw;
        self.repeat = if b != 0 && b == self.held { self.repeat + 1 } else { 0 };
        let new = b & !self.held | if self.repeat > 20 && self.repeat % 4 == 0 { b & 0xF0 } else { 0 };
        self.held = b;
        let i = &mut self.input;
        i.ok |= new & 9 != 0; i.back |= new & 2 != 0; i.menu |= new & 4 != 0;
        i.up |= new & 16 != 0; i.down |= new & 32 != 0; i.left |= new & 64 != 0; i.right |= new & 128 != 0;
    }

    unsafe fn set_full(&mut self, on: bool) {
        self.full = on;
        if on {
            GetWindowRect(self.hwnd, &mut self.place);
            let mut m = Monitor { size: size_of::<Monitor>() as u32, full: [0; 4], work: [0; 4], flags: 0 };
            GetMonitorInfoW(MonitorFromWindow(self.hwnd, 2), &mut m);
            SetWindowLongW(self.hwnd, -16, 0x9000_0000u32 as i32);
            SetWindowPos(self.hwnd, null(), m.full[0], m.full[1], m.full[2] - m.full[0], m.full[3] - m.full[1], 0x20);
        } else {
            let p = self.place;
            SetWindowLongW(self.hwnd, -16, 0x10CF_0000);
            SetWindowPos(self.hwnd, null(), p[0], p[1], p[2] - p[0], p[3] - p[1], 0x20);
        }
    }

    /// `game`: its console, when its textures may be used.
    unsafe fn show(&mut self, fb: &Screen, tint: &[u8; H], shape: Shape, game: Option<&Nes>) {
        let mut rc = [0; 4];
        GetClientRect(self.hwnd, &mut rc);
        let (cw, ch) = (rc[2], rc[3]);
        if cw <= 0 || ch <= 0 { return; }
        let edge = if self.border { ch / 36 } else { 0 };
        let (sw, x, y, w, h) = framed(cw, ch, shape, edge);
        let to = (w as usize, h as usize);
        let p = match game { Some(n) if self.filter.pack.is_some() => self.filter.textures(n, sw as usize, to).expect("textures"), _ => self.filter.apply(self.kind, fb, tint, sw as usize, to) };
        let mut dots = p.dots;
        if let Some(path) = self.shot.take() {
            let seen: Vec<u32> = dots.chunks(p.w).flat_map(|l| l[p.left..p.left + p.wide].iter().map(|c| c | 0xFF00_0000)).collect();
            self.note = (match write_whole(&path, &png::plain(p.wide, &seen)) { Ok(()) => "CAPTURE DANS IMAGES\\NES-RECOMP", Err(_) => "CAPTURE IMPOSSIBLE" }.into(), 90);
        }
        let art = self.art.take();
        let over = art.is_some() || self.note.1 > 0;
        if over { self.noted.clear(); self.noted.extend_from_slice(dots); }
        if let Some((pic, (ax, ay, aw, ah))) = art {
            // The first of the 428 columns is not shown.
            let place = |v: i32, to: usize, of: usize| v.max(0) as usize * to / of;
            let (x0, y0) = (p.left + place(ax - 1, p.wide, sw as usize), place(ay, p.h, H));
            let (x1, y1) = (p.left + place(ax - 1 + aw, p.wide, sw as usize), place(ay + ah, p.h, H));
            pic.draw(&mut self.noted, p.w, (x0, y0, x1 - x0, y1 - y0));
        }
        if self.note.1 > 0 {
            self.note.1 -= 1;
            ui::stamp(&mut self.noted, p.w, p.left, &self.note.0);
        }
        if over { dots = &self.noted; }
        (self.dib.w, self.dib.h) = (p.w as i32, -(p.h as i32));
        let dc = GetDC(self.hwnd);
        SetStretchBltMode(dc, 3);
        StretchDIBits(dc, x, y, w, h, p.left as i32, 0, p.wide as i32, p.h as i32, dots.as_ptr().cast(), &self.dib, 0, 0x00CC_0020);
        let (iw, ih) = (cw - 2 * edge, ch - 2 * edge);
        for (bx, by, bw, bh, color) in [(edge, edge, x - edge, ih, 0x42), (x + w, edge, edge + iw - x - w, ih, 0x42), (edge, edge, iw, y - edge, 0x42), (edge, y + h, iw, edge + ih - y - h, 0x42),
            (0, 0, edge, ch, 0xFF_0062), (cw - edge, 0, edge, ch, 0xFF_0062), (0, 0, cw, edge, 0xFF_0062), (0, ch - edge, cw, edge, 0xFF_0062)] {
            if bw > 0 && bh > 0 { PatBlt(dc, bx, by, bw, bh, color); }
        }
        ReleaseDC(self.hwnd, dc);
    }

    /// Where the mouse points in the picture, and its button: the light gun, the paddle, the pen.
    unsafe fn mouse(&self, shape: Shape) -> ((i32, i32), bool) {
        let (mut p, mut rc) = ([0; 2], [0; 4]);
        GetCursorPos(&mut p);
        ScreenToClient(self.hwnd, &mut p);
        GetClientRect(self.hwnd, &mut rc);
        let (sw, x, y, w, h) = framed(rc[2].max(1), rc[3].max(1), shape, if self.border { rc[3] / 36 } else { 0 });
        (((W as i32 - sw) / 2 + (p[0] - x) * sw / w.max(1), (p[1] - y) * H as i32 / h.max(1)), GetForegroundWindow() == self.hwnd && GetAsyncKeyState(1) < 0)
    }

    fn wait(&mut self, period: Duration) {
        self.due += period;
        match self.due.checked_duration_since(Instant::now()) {
            Some(d) => std::thread::sleep(d),
            None => self.due = Instant::now(),
        }
    }
}

const TICK: Duration = Duration::from_nanos(16_639_267); // 60.0988 Hz

/// A console and its cartridge. ROMs read from disk are given back once done.
/// `cheated`: the program changed by codes.
struct Loaded { n: Option<Box<Nes>>, table: Table, miss: Misses, rom: &'static [u8], owned: bool, cheated: Option<&'static [u8]> }
impl Loaded {
    fn new(rom: &'static [u8], blocks: &[Entry], owned: bool) -> Result<Loaded, String> {
        let mut l = Loaded { n: None, table: Table::default(), miss: Misses::default(), rom, owned, cheated: None };
        let (n, table) = load(rom, blocks)?;
        l.miss = table.misses();
        (l.n, l.table) = (Some(n), table);
        Ok(l)
    }
    fn open(path: &Path) -> Result<Loaded, String> {
        let mut rom = std::fs::read(path).map_err(|e| format!("LECTURE IMPOSSIBLE\n{e}"))?;
        repair(&mut rom);
        if let Some(why) = ui::refusal(&rom) { return Err(why); }
        Loaded::new(Box::leak(rom.into_boxed_slice()), &[], true)
    }
    fn n(&mut self) -> &mut Nes { self.n.as_mut().expect("console") }
    fn frame(&mut self) { self.n.as_mut().expect("console").run_frame(&self.table, &mut self.miss); }
    /// Code reached without a block, for the recompiler.
    fn misses(&self) -> String {
        self.miss.lines()
    }
}
impl Drop for Loaded {
    fn drop(&mut self) {
        self.n = None;
        // Sound: the only borrower, the console, is gone, and `owned` ROMs come from `Box::leak`.
        if let Some(p) = self.cheated { unsafe { drop(Box::from_raw(p as *const [u8] as *mut [u8])); } }
        if self.owned { unsafe { drop(Box::from_raw(self.rom as *const [u8] as *mut [u8])); } }
    }
}

/// Tells a recompiled game to start from its saved state.
const RESUME: &str = "--etat";

/// Plays until the user leaves; false if the window was closed.
unsafe fn play(w: &mut Window, cfg: &mut Config, g: &mut Loaded, title: &str, beside: &Path, from_launcher: bool, resume: bool, peer: Option<Peer>) -> bool {
    // With another PC, both start from the same point: neither save, nor cheat codes, nor lines added against slowdowns.
    let online = peer.is_some();
    let game = g.n().game();
    let me = peer.map_or(0, |p| p.me + 1);
    let mut link = peer.and_then(|p| Link::open(p, game).ok());
    if online { w.say(&if link.is_some() { format!("JOUEUR {me}, PARTIE NON SAUVEGARDEE") } else { "RESEAU INDISPONIBLE, PARTIE NON SAUVEGARDEE".into() }); w.note.1 = 300; }
    let mut stuck = 0;
    let mut battery = if online { Battery { path: PathBuf::new(), last: vec![], job: None, on: false } } else { Battery::open(g.n(), save_path(title, "sav"), beside) };
    if !battery.on && !online { w.say("SAUVEGARDE ILLISIBLE, NON REMPLACEE"); }
    let (mut past, mut count) = (Rewind::default(), 0u32);
    let mut slot = latest(title).unwrap_or(0);
    let save = |w: &mut Window, n: &Nes, k: usize| w.say(&format!("ETAT {} {}", k + 1, match write_whole(&state_path(title, k), &n.state()) { Ok(()) => "SAUVE", Err(_) => "NON SAUVE" }));
    let load = |w: &mut Window, n: &mut Nes, k: usize| {
        let done = match std::fs::read(state_path(title, k)) {
            Ok(d) => n.restore(&d).map_err(String::from),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(format!("AUCUN ETAT {}", k + 1)),
            Err(_) => Err("ETAT ILLISIBLE".into()),
        };
        w.say(done.as_ref().err().unwrap_or(&format!("ETAT {} CHARGE", k + 1)));
        done.is_ok()
    };
    // The settings of this game replace the shared ones, which come back at the end.
    let mut shared = cfg.clone();
    let own = config_path().with_file_name("jeux").join(format!("{title}.txt"));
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
    // A texture pack goes beside the settings: textures\<name of the game>\hires.txt.
    let dir = config_path().with_file_name("textures").join(title);
    // Names come from the pack: none may lead out of its folder.
    let file = |name: &str| if name.contains("..") || Path::new(name).has_root() || name.contains(':') { None } else { std::fs::read(dir.join(name)).ok() };
    w.filter.pack = None;
    cfg.pack = "AUCUN PACK";
    if dir.join("hires.txt").is_file() {
        match Pack::read(file) {
            Ok(p) => { w.filter.pack = Some(p); cfg.pack = "OUI"; }
            Err(why) => { cfg.pack = "ILLISIBLE"; let _ = std::fs::write(dir.join("erreur.txt"), why); }
        }
    }
    let codes = Cheats::read(&if online { String::new() } else { std::fs::read_to_string(cheats_path(title)).unwrap_or_default() });
    if codes.bad > 0 { w.say(&format!("{} CODE(S) DE TRICHE ILLISIBLE(S)", codes.bad)); } else if codes.count() > 0 { w.say(&format!("{} CODE(S) DE TRICHE", codes.count())); }
    if let Some(prg) = codes.rom(g.n.as_ref().expect("console"), &mut g.table) {
        let prg: &'static [u8] = Box::leak(prg.into_boxed_slice());
        g.n().prg = prg;
        g.cheated = Some(prg);
    }
    let start = Box::new(g.n().clone());
    if resume { load(w, g.n(), slot); }
    let mut pause: Option<Pause> = None;
    // The chosen state playing on in the menu: which one, how it began, and for how long.
    let mut demo: Option<(usize, Vec<u8>, Box<Nes>, u32)> = None;
    // Effect of a state saved or loaded while playing, and the picture saved.
    let mut effect: Option<(u32, Option<Box<Screen>>)> = None;
    // Console that plays a little ahead.
    let mut ahead: Option<Box<Nes>> = None;
    let mut scout = Scout::default();
    let mut was_front = false;
    let mut screen: Box<Screen> = Box::new([0; W * H]);
    let (mut tick, mut combo) = (0u32, false);
    // Buttons still down since a menu: not for the game until they are released.
    let mut stale = 0xFF;
    let (mut typed, mut still) = (String::new(), 0);
    w.due = Instant::now();
    let open = loop {
        if !w.poll(cfg) { break false; }
        let shape = if cfg.wide { Shape::Adaptive } else { Shape::Original };
        let gun = g.n().device_is_gun();
        w.border = gun && cfg.border;
        tick = tick.wrapping_add(1);
        // Every five seconds.
        if tick % 300 == 0 && !battery.keep(g.n()) { w.say("SAUVEGARDE IMPOSSIBLE"); }
        if let Some(p) = &mut pause {
            if let Some(l) = &mut link { l.idle(); }
            stale = 0xFF;
            w.pad_input(&cfg.pad);
            let choice = p.update(&w.input, cfg);
            slot = p.slot;
            // Without settings of its own any more, the game takes the shared ones again.
            if cfg.own == Some(false) { if had { cfg.apply(&shared.look()); } else { shared = cfg.clone(); } }
            had = cfg.own == Some(true);
            if let Some((go, saving)) = p.states() {
                let begin = |k: usize| { let d = std::fs::read(state_path(title, k)).ok()?; let mut n = start.clone(); n.restore(&d).ok()?; n.pad = [0; 4]; Some((d, n)) };
                if p.cards.is_empty() {
                    p.cards = (0..ui::SLOTS).map(|k| {
                        let time = std::fs::metadata(state_path(title, k)).and_then(|m| m.modified());
                        let when = time.map_or(String::new(), |t| ui::ago(t.elapsed().map_or(0, |d| d.as_secs())));
                        ui::Card { pic: begin(k).map(|(_, mut n)| { n.run_frame(&g.table, &mut g.miss); Box::new(n.fb) }), when }
                    }).collect();
                }
                if go.is_none() {
                    if demo.as_ref().is_none_or(|d| d.0 != slot) { p.live = None; demo = begin(slot).map(|(d, n)| (slot, d, n, 0)); }
                    if let Some((_, from, n, age)) = &mut demo {
                        // Five seconds, then again.
                        if *age == 300 { let _ = n.restore(from); n.pad = [0; 4]; *age = 0; }
                        *age += 1;
                        codes.hold(n);
                        n.run_frame(&g.table, &mut g.miss);
                        p.live = Some(Box::new(n.fb));
                    }
                } else if let Some(t @ 0..16) = go {
                    let mut pcm = [0; SAMPLE_RATE as usize / 60];
                    ui::chime(&mut pcm, saving, t);
                    w.sound.play(&pcm, cfg.volume);
                }
            }
            screen.copy_from_slice(&g.n().fb);
            p.draw(&mut screen, cfg, title, tick);
            w.show(&screen, &g.n().tint, shape, None);
            w.wait(TICK);
            match choice {
                Choice::Stay => {}
                Choice::Resume => pause = None,
                Choice::Save => {
                    save(w, g.n(), slot);
                    if let Some(c) = p.cards.get_mut(slot) { *c = ui::Card { pic: Some(Box::new(g.n().fb)), when: ui::ago(0) }; }
                }
                Choice::Load | Choice::Reset if link.is_some() => { w.say("PAS A DEUX EN RESEAU"); pause = None; }
                Choice::Load => { load(w, g.n(), slot); pause = None; }
                Choice::Reset => {
                    // What the battery keeps survives the reset button.
                    let mut fresh = start.clone();
                    fresh.wram.copy_from_slice(&g.n().wram);
                    g.n = Some(fresh);
                    pause = None;
                }
                Choice::Quit => break true,
            }
            if pause.is_none() { keep(cfg, &shared); demo = None; }
            continue;
        }
        // Keys the game uses are left to it, on the consoles with a keyboard first of all.
        let typed_on = devices::keys(g.n().device);
        let free = |k: u16| !typed_on.contains(&(k as u8)) && !cfg.keys.iter().flatten().any(|&u| u == k);
        let front = GetForegroundWindow() == w.hwnd;
        if was_front && !front && cfg.rest && link.is_none() { pause = Some(Pause::new(from_launcher, slot)); }
        was_front = front;
        match w.input.key { Some(0x74) if free(0x74) => { save(w, g.n(), slot); effect = Some((0, Some(Box::new(g.n().fb)))); }
            Some(0x76) if free(0x76) && link.is_some() => w.say("PAS A DEUX EN RESEAU"),
            Some(0x76) if free(0x76) => if load(w, g.n(), slot) { g.frame(); effect = Some((0, None)); },
            Some(0x75) if free(0x75) => {
                slot = (slot + 1) % ui::SLOTS;
                w.say(&format!("EMPLACEMENT {}: {}", slot + 1, if state_path(title, slot).is_file() { "OCCUPE" } else { "VIDE" }));
            }
            Some(0x78) if free(0x78) => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
                let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
                w.shot = Some(home.join("Pictures").join("nes-recomp").join(format!("{title} {now}.png")));
            }
            _ => {} }
        let b = w.buttons(cfg, 0);
        stale &= b;
        let b = b & !stale;
        // Backspace or the left trigger goes back in time, Tab or the right one runs four times faster.
        let held = |k: u16, pull: u8| front && (pull > 100 || free(k) && GetAsyncKeyState(k as i32) < 0);
        let (back, fast) = (held(0x08, w.pad.pull[0]), held(0x09, w.pad.pull[1]));
        // The second player leaves the keyboard to the games that have one.
        let second = if typed_on.is_empty() { w.buttons(cfg, 1) } else { w.pad.buttons(1, &cfg.pad) };
        // Escape, or Select and Start together on the pad.
        let both = w.held & 12 == 12;
        w.held = w.pad.buttons(0, &cfg.pad);
        if w.input.back || w.held & 12 == 12 && !both && !combo { pause = Some(Pause::new(from_launcher, slot)); }
        combo = both;
        if let Some(l) = &mut link {
            let (n, a) = (g.n.as_mut().expect("console"), ahead.get_or_insert_with(|| start.clone()));
            match l.turn(b) {
                Turn::Go => {
                    stuck = 0;
                    l.settle(n, |n| n.run_frame(&g.table, &mut g.miss));
                    a.as_mut().clone_from(n);
                    a.note_lines(w.filter.pack.as_mut().filter(|_| cfg.textures).map(|p| &mut *p.lines));
                    for pads in l.guesses() { a.pad = pads; a.run_frame(&g.table, &mut g.miss); }
                    a.note_lines(None);
                    w.sound.play(&a.pcm[..a.pcm_len], cfg.volume);
                }
                Turn::Wait => { stuck += 1; if stuck % 60 == 30 { w.say("ATTENTE DE L'AUTRE JOUEUR"); } }
                end => {
                    // The game goes on alone from what is on screen.
                    n.as_mut().clone_from(a);
                    (link, effect) = (None, None);
                    w.say(if end == Turn::Apart { "LES DEUX PARTIES DIFFERENT: LIAISON COUPEE" } else { "L'AUTRE JOUEUR EST PARTI" });
                }
            }
            w.show(&a.fb, &a.tint, shape, cfg.textures.then_some(&**a));
            w.wait(if a.pal50 { Duration::from_nanos(19_997_194) } else { TICK });
            continue;
        }
        let four = matches!(g.n().device, 2 | 3);
        g.n().pad = [b, second, if four { w.pad.buttons(2, &cfg.pad) } else { 0 }, if four { w.pad.buttons(3, &cfg.pad) } else { 0 }];
        if g.n().device > devices::PADS {
            (g.n().aim, g.n().trigger) = w.mouse(shape);
            let here = GetForegroundWindow() == w.hwnd;
            // A shot outside the screen: guns sold for PCs send the right button for it.
            if gun && here && GetAsyncKeyState(2) < 0 { (g.n().aim, g.n().trigger) = ((-99, -99), true); }
            g.n().keys = devices::keys(g.n().device).iter().enumerate().filter(|k| here && *k.1 != 0 && GetAsyncKeyState(*k.1 as i32) < 0).fold(0, |s, k| s | 1 << k.0);
        }
        if g.n().reads_codes() {
            // Digits typed, or sent by a USB reader; French keyboards give the others without Shift.
            for c in w.input.text.chars() {
                if let Some(d) = c.to_digit(10).or_else(|| "à&é\"'(-è_ç".chars().position(|k| k == c).map(|d| d as u32)) { typed.push((b'0' + d as u8) as char); still = 0; }
            }
            still += 1;
            // One second without another digit: the code is complete.
            if still > 60 && !typed.is_empty() { g.n().swipe(&typed); typed.clear(); }
        }
        g.n().boost = ui::SPEEDS[cfg.speed as usize].1;
        g.n().note_lines(w.filter.pack.as_mut().filter(|_| cfg.textures).map(|p| &mut *p.lines));
        // Three times faster than it was played.
        if back && tick % 2 == 0 { past.back(g.n()); }
        // The game waits while a loaded state opens.
        let opening = matches!(effect, Some((_, None)));
        for _ in 0..if opening { 0 } else if fast && !back { 4 } else { 1 } {
            codes.hold(g.n());
            g.frame();
            count += 1;
            if !back && count % Rewind::EVERY == 0 { past.push(g.n()); }
        }
        let n = g.n.as_mut().expect("console");
        n.note_lines(None);
        if !fast && !back {
            let mut pcm = n.pcm;
            if opening { pcm = [0; 1024]; }
            if let Some((t, photo)) = &effect { ui::chime(&mut pcm[..n.pcm_len], photo.is_some(), *t); }
            w.sound.play(&pcm[..n.pcm_len], cfg.volume);
        }
        let pal50 = n.pal50;
        // What these buttons will show in a moment is shown now; the game itself goes on at its own pace.
        let mut shown = &*n;
        if cfg.ahead > 0 && !fast && !back && !opening {
            let a = ahead.get_or_insert_with(|| start.clone());
            a.as_mut().clone_from(n);
            a.note_lines(w.filter.pack.as_mut().filter(|_| cfg.textures).map(|p| &mut *p.lines));
            for _ in 0..cfg.ahead { codes.hold(a); a.run_frame(&g.table, &mut g.miss); }
            a.note_lines(None);
            shown = a;
        }
        let textured = cfg.textures && w.filter.pack.is_some();
        match &mut effect {
            // Not over a texture pack, which draws the picture in its own way.
            Some((t, photo)) if !textured => {
                screen.copy_from_slice(&shown.fb);
                match photo { Some(p) => ui::photo(&mut screen, p, *t), None => ui::iris(&mut screen, *t) }
                w.show(&screen, &shown.tint, shape, None);
            }
            _ => w.show(&shown.fb, &shown.tint, shape, cfg.textures.then_some(shown)),
        }
        if let Some((t, photo)) = &mut effect { *t += 1; if *t >= if photo.is_some() { ui::PHOTO } else { ui::IRIS } { effect = None; } }
        let period = if pal50 { Duration::from_nanos(19_997_194) } else { TICK }; // 50.007 Hz in Europe
        // Only with the time left before the next picture, and some to spare: a slow PC keeps emptier sides.
        if cfg.wide && !fast && !back && !opening {
            let end = w.due + period - Duration::from_millis(5);
            scout.step(g.n.as_mut().expect("console"), &g.table, &mut g.miss, |n| codes.hold(n), || Instant::now() < end);
        }
        w.wait(period);
    };
    w.filter.pack = None;
    w.border = false;
    cfg.pack = "OUI";
    // The second call waits for the first, and tries again if it failed.
    battery.keep(g.n());
    if !battery.keep(g.n()) && !battery.keep(g.n()) { eprintln!("Sauvegarde impossible ({})", battery.path.display()); }
    *cfg = keep(cfg, &shared);
    open
}

pub fn run(rom: &'static [u8], blocks: &[Entry], title: &str) {
    let mut g = Loaded::new(rom, blocks, false).expect("ROM");
    let exe = std::env::current_exe().expect("chemin du jeu");
    let mut cfg = read_config();
    unsafe {
        let mut w = Window::open(title);
        play(&mut w, &mut cfg, &mut g, title, &exe.with_extension("sav"), false, std::env::args().any(|a| a == RESUME), Peer::from_args(&std::env::args().collect::<Vec<_>>()));
    }
    // Feeds the recompiler: `nes-recomp` reads this file at the next build.
    if let Err(e) = std::fs::write(exe.with_extension("misses.txt"), g.misses()) { eprintln!("misses.txt: {e}"); }
}

/// What the launcher needs from the recompiler: the crate name of a game, and how to generate it.
pub struct Tools { pub out: PathBuf, pub name: fn(&Path) -> String, pub build: fn(&Path, &Path) -> Result<String, String> }

impl Tools {
    fn exe(&self, rom: &Path) -> PathBuf { self.out.join("target/release").join(format!("{}.exe", (self.name)(rom))) }
    /// Is this game recompiled, and was it before this program changed?
    fn made(&self, rom: &Path) -> (bool, bool) {
        let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let game = time(&self.exe(rom));
        (game.is_some(), game.is_some() && game < std::env::current_exe().ok().and_then(|p| time(&p)))
    }
}

/// Counts the times the player stopped the recompilations: older requests are dropped.
static STOPS: AtomicU32 = AtomicU32::new(0);

/// Generates and compiles one game after the other, away from the window.
fn compiler(tools: &Tools, jobs: mpsc::Receiver<(u32, PathBuf)>, news: mpsc::Sender<(PathBuf, Result<String, String>)>) {
    use std::os::windows::process::CommandExt;
    for (stops, rom) in jobs {
        if stops != STOPS.load(Relaxed) { if news.send((rom, Err("ANNULE".into()))).is_err() { return; } continue; }
        let done = (tools.build)(&tools.out, &rom).and_then(|_| {
            let run = std::process::Command::new("cargo").args(["build", "--release", "-p", &(tools.name)(&rom)]).current_dir(&tools.out)
                .creation_flags(0x0800_0000) // no console window
                .output().map_err(|_| "RUST N'EST PAS INSTALLE: LE JEU MARCHE QUAND MEME, SANS RECOMPILATION".to_string())?;
            if run.status.success() {
                // Cargo leaves a program that had not changed as it was: it is up to date all the same.
                let _ = std::fs::File::options().write(true).open(tools.exe(&rom)).and_then(|f| f.set_modified(std::time::SystemTime::now()));
                return Ok("RECOMPILE".into());
            }
            let log = String::from_utf8_lossy(&run.stderr).into_owned();
            Err(log.lines().find(|l| l.starts_with("error")).unwrap_or("ECHEC DE LA COMPILATION").to_string())
        });
        if news.send((rom, done)).is_err() { return; }
    }
}

pub fn launcher(tools: Tools) {
    let mut cfg = read_config();
    let scan = |cfg: &Config| -> Vec<Game> {
        let mut g = ui::scan(&cfg.dir);
        for g in &mut g { (g.recompiled, g.old) = tools.made(&g.path); }
        g
    };
    let games = scan(&cfg);
    if cfg.keys[0].contains(&0) { cfg.keys[0] = DEFAULT_KEYS; }
    let mut l = Launcher::new(cfg, games);
    let (jobs, inbox) = mpsc::channel();
    let (outbox, news) = mpsc::channel();
    let ((asks, asked), (answers, answered)) = (mpsc::channel::<(PathBuf, mods::Ask)>(), mpsc::channel());
    let mut waiting: Vec<PathBuf> = vec![];
    let short = |p: &Path| p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    std::thread::scope(|s| unsafe {
        let tools = &tools;
        s.spawn(move || compiler(tools, inbox, outbox));
        s.spawn(move || for (rom, ask) in asked {
            let r = mods::answer(&rom, ask, &config_path().with_file_name("textures"));
            if answers.send((rom, r)).is_err() { return; }
        });
        let send = |p: PathBuf| { let _ = jobs.send((STOPS.load(Relaxed), p)); };
        FreeConsole();
        let mut w = Window::open("NES RECOMP");
        let mut screen: Box<Screen> = Box::new([0; W * H]);
        let mut preview: Option<(PathBuf, Result<Loaded, String>)> = None;
        let mut resumed = false;
        // Search for another player, and the one found.
        let (mut lobby, mut peer): (Option<(PathBuf, Lobby)>, Option<Peer>) = (None, None);
        while w.poll(&mut l.cfg) {
            w.pad_input(&l.cfg.pad);
            let input = std::mem::take(&mut w.input);
            let mut order = l.update(&input);
            if let Some((p, b)) = &mut lobby {
                peer = b.poll();
                if let Some(c) = &b.code { l.known(c); }
                if let Some(t) = b.trouble() { l.status = t.into(); }
                if peer.is_some() { order = Order::Play(p.clone(), false); }
            }
            // The game takes over the port.
            if peer.is_some() { lobby = None; l.found_player(); l.status.clear(); }
            match order {
                Order::Nothing => {}
                Order::Alone => lobby = None,
                Order::Call(a) => if let Some((_, b)) = &mut lobby { b.call(a); },
                Order::Online(p, local) => {
                    let ready = Loaded::open(&p).and_then(|mut g| {
                        if g.n().device > 3 { return Err("CE JEU NE SE JOUE PAS EN RESEAU".into()); }
                        Lobby::open(g.n().game(), local).map_err(|e| format!("RESEAU INDISPONIBLE: {e}"))
                    });
                    match ready { Ok(b) => lobby = Some((p, b)), Err(why) => { l.found_player(); l.status = why.replace('\n', ": "); } }
                }
                Order::Quit => break,
                Order::Rescan => { l.games = scan(&l.cfg); l.filter(); l.status.clear(); write_config(&l.cfg); }
                Order::Recompile(p) => {
                    if !waiting.contains(&p) { waiting.push(p.clone()); send(p); }
                }
                Order::RecompileAll(list) => for p in list { if !waiting.contains(&p) { waiting.push(p.clone()); send(p); } },
                // The one under way ends; the others come back cancelled.
                Order::Stop => { STOPS.fetch_add(1, Relaxed); }
                Order::Mods(p, ask) => { l.status.clear(); let _ = asks.send((p, ask)); }
                Order::Cheats(p) => {
                    let file = cheats_path(&short(&p));
                    let help = "# UN CODE PAR LIGNE, PUIS ENREGISTREZ ET RELANCEZ LE JEU.\r\n# GAME GENIE: SXIOPO    MEMOIRE: 0075:09    AVEC COMPARAISON: 91D9?CE:AD\r\n# UN ETAT SAUVE AVEC UN CODE GAME GENIE NE SE RECHARGE QU'AVEC CE CODE.\r\n";
                    let made = if file.exists() { Ok(()) } else { write_whole(&file, help.as_bytes()) };
                    l.status = match made.and_then(|_| std::process::Command::new("notepad").arg(&file).spawn()) {
                        Ok(_) => "UN CODE PAR LIGNE DANS LE FICHIER OUVERT".into(),
                        Err(e) => format!("FICHIER IMPOSSIBLE: {e}"),
                    };
                }
                Order::Textures(p) => {
                    let dir = config_path().with_file_name("textures").join(short(&p));
                    l.status = match std::fs::create_dir_all(&dir).and_then(|_| std::process::Command::new("explorer").arg(&dir).spawn()) {
                        Ok(_) => "METTEZ HIRES.TXT ET SES IMAGES DANS CE DOSSIER".into(),
                        Err(e) => format!("DOSSIER IMPOSSIBLE: {e}"),
                    };
                }
                Order::Play(p, resume) => {
                    let with = peer.take();
                    preview = None;
                    write_config(&l.cfg);
                    let exe = tools.exe(&p);
                    // One made by an earlier version lacks what is new: play it here, and bring it up to date meanwhile.
                    let (made, old) = tools.made(&p);
                    if old && !waiting.contains(&p) { waiting.push(p.clone()); send(p.clone()); }
                    if made && !old {
                        // Our console is gone: there is nothing for the game to inherit.
                        let none = std::process::Stdio::null;
                        match std::process::Command::new(&exe).args(resume.then_some(RESUME)).args(with.iter().flat_map(Peer::args)).stdin(none()).stdout(none()).stderr(none()).spawn() {
                            Ok(mut child) => {
                                ShowWindow(w.hwnd, 0);
                                while matches!(child.try_wait(), Ok(None)) { if !w.poll(&mut l.cfg) { break; } std::thread::sleep(Duration::from_millis(50)); }
                                // The game may have changed the shared settings.
                                let c = read_config();
                                let old = std::mem::take(&mut l.cfg);
                                l.cfg = Config { dir: old.dir, favorites: old.favorites, recents: old.recents, ..c };
                                ShowWindow(w.hwnd, 5);
                                SetForegroundWindow(w.hwnd);
                                w.due = Instant::now();
                            }
                            Err(e) => l.status = format!("LANCEMENT IMPOSSIBLE: {e}"),
                        }
                    } else {
                        // Not recompiled yet: the interpreter plays it at full speed all the same.
                        match Loaded::open(&p) {
                            Ok(mut g) => {
                                let open = play(&mut w, &mut l.cfg, &mut g, &short(&p), &p.with_extension("sav"), true, resume, with);
                                let dir = tools.out.join((tools.name)(&p));
                                let _ = std::fs::create_dir_all(&dir);
                                let _ = std::fs::write(dir.join("vus.txt"), g.misses());
                                if !open { break; }
                            }
                            Err(why) => l.status = why.replace('\n', ": "),
                        }
                    }
                    l.filter();
                }
            }
            while let Ok((p, r)) = news.try_recv() {
                waiting.retain(|q| *q != p);
                if r.is_ok() { for g in l.games.iter_mut().filter(|g| g.path == p) { (g.recompiled, g.old) = (true, false); } }
                l.status = format!("{}: {}", short(&p), r.unwrap_or_else(|e| e));
            }
            while let Ok((p, r)) = answered.try_recv() { l.found(&p, r); }
            l.busy = waiting.len();
            if let Some(p) = waiting.first() {
                l.status = format!("RECOMPILATION{} {} {}", ".".repeat(l.tick as usize / 20 % 4), short(p), if waiting.len() > 1 { format!("(+{})", waiting.len() - 1) } else { String::new() });
            }
            if l.still % 30 == 0 { if let Some(g) = l.selected_mut() {
                g.state = latest(&g.name).is_some();
                g.pack = config_path().with_file_name("textures").join(&g.name).join("hires.txt").is_file();
            } }
            // Half a second on the same game starts its preview.
            let chosen = l.selected().map(|g| g.path.clone());
            if preview.as_ref().map(|p| &p.0) != chosen.as_ref() { preview = None; }
            if let (None, Some(p), true) = (&preview, chosen, l.still > 30) {
                let mut g = Loaded::open(&p);
                // Where the player left, if there is a state.
                resumed = g.as_mut().is_ok_and(|g| latest(&short(&p)).and_then(|k| std::fs::read(state_path(&short(&p), k)).ok()).is_some_and(|d| g.n().restore(&d).is_ok()));
                preview = Some((p, g));
            }
            let tick = l.still;
            let shown = match &mut preview {
                Some((_, Ok(g))) => { g.n().pad[0] = if tick % 128 < 4 && !resumed { 8 } else { 0 }; g.frame(); Ok(&g.n().fb) }
                Some((_, Err(why))) => Err(why.as_str()),
                None => Err("..."),
            };
            l.draw(&mut screen, shown.map(|f| &*f));
            w.art = l.art();
            w.show(&screen, &[0; H], Shape::Whole, None);
            w.wait(TICK);
        }
        drop(jobs);
        write_config(&l.cfg);
        DestroyWindow(w.hwnd);
        // A compilation under way is left unfinished.
        std::process::exit(0);
    });
}
