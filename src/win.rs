//! Minimal Win32 front end: no dependency, and GDI does the scaling.
use crate::{load, Entry, COLORS, H, SAMPLE_RATE, W};
use std::{ffi::c_void, mem::size_of, ptr::null, time::{Duration, Instant}};

type Ptr = *const c_void;
#[repr(C)]
struct WndClass { style: u32, proc: extern "system" fn(Ptr, u32, usize, isize) -> isize, cls: i32, wnd: i32, inst: Ptr, icon: Ptr, cursor: Ptr, brush: Ptr, menu: *const u16, name: *const u16 }
#[repr(C)]
#[derive(Clone, Copy)]
struct Msg { hwnd: Ptr, msg: u32, w: usize, l: isize, time: u32, x: i32, y: i32 }
#[repr(C)]
struct Dib { size: u32, w: i32, h: i32, planes: u16, bits: u16, comp: u32, image: u32, xp: i32, yp: i32, used: u32, important: u32, colors: [u32; 64] }

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(c: *const WndClass) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: Ptr, menu: Ptr, inst: Ptr, p: Ptr) -> Ptr;
    fn DefWindowProcW(h: Ptr, m: u32, w: usize, l: isize) -> isize;
    fn PostQuitMessage(c: i32);
    fn PeekMessageW(m: *mut Msg, h: Ptr, a: u32, b: u32, r: u32) -> i32;
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn GetClientRect(h: Ptr, r: *mut [i32; 4]) -> i32;
    fn GetDC(h: Ptr) -> Ptr;
    fn ReleaseDC(h: Ptr, dc: Ptr) -> i32;
    fn GetAsyncKeyState(k: i32) -> i16;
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
}
#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryA(name: *const u8) -> Ptr;
    fn GetProcAddress(m: Ptr, name: *const u8) -> Ptr;
}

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
    unsafe fn play(&mut self, pcm: &[i16]) {
        const QUEUED: u32 = 16;
        if self.out.is_null() { return; }
        // Nothing left playing: put some silence ahead so that small delays stay inaudible.
        let silence = if self.hdr.iter().all(|h| h.flags & QUEUED == 0) { 2 } else { 0 };
        for k in 0..=silence {
            let i = self.turn;
            if self.hdr[i].flags & QUEUED != 0 { return; }
            if k < silence { self.pcm[i] = [0; 1024]; } else { self.pcm[i][..pcm.len()].copy_from_slice(pcm); }
            self.hdr[i].len = pcm.len() as u32 * 2;
            waveOutWrite(self.out, &mut self.hdr[i], size_of::<WaveHdr>() as u32);
            self.turn = (i + 1) % BUFFERS;
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct PadState { packet: u32, buttons: u16, triggers: [u8; 2], lx: i16, ly: i16, rx: i16, ry: i16 }
type ReadPad = unsafe extern "system" fn(u32, *mut PadState) -> u32;
/// Xbox-compatible pad, looked up at run time so that the game starts without the DLL.
struct Pad { read: Option<ReadPad>, wait: u32 }

impl Pad {
    unsafe fn open() -> Pad {
        let m = LoadLibraryA(b"xinput9_1_0.dll\0".as_ptr());
        let f = if m.is_null() { null() } else { GetProcAddress(m, b"XInputGetState\0".as_ptr()) };
        Pad { read: if f.is_null() { None } else { Some(std::mem::transmute::<Ptr, ReadPad>(f)) }, wait: 0 }
    }
    unsafe fn buttons(&mut self) -> u8 {
        let Some(read) = self.read else { return 0 };
        // Asking for an absent pad is slow: retry every two seconds.
        if self.wait > 0 { self.wait -= 1; return 0; }
        let mut s = PadState::default();
        if read(0, &mut s) != 0 { self.wait = 120; return 0; }
        let b = |mask: u16, bit: u8| if s.buttons & mask != 0 { bit } else { 0 };
        let axis = |v: i16, lo: u8, hi: u8| if v < -12000 { lo } else if v > 12000 { hi } else { 0 };
        b(0x1000, 1) | b(0x6000, 2) | b(0x20, 4) | b(0x10, 8) | b(1, 16) | b(2, 32) | b(4, 64) | b(8, 128)
            | axis(s.lx, 64, 128) | axis(s.ly, 32, 16)
    }
}

extern "system" fn proc(h: Ptr, m: u32, w: usize, l: isize) -> isize {
    if m == 2 { unsafe { PostQuitMessage(0) }; return 0; } // WM_DESTROY
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// (source width, destination x, y, width, height): the view widens with the window, from 256 up to 16:9.
const fn fit(cw: i32, ch: i32) -> (i32, i32, i32, i32, i32) {
    let want = 240 * cw / ch;
    let sw = if want < 256 { 256 } else if want > 426 { 426 } else { want & !1 };
    let (dw, dh) = if want < 256 { (cw, cw * 240 / 256) } else if want > 427 { (ch * 16 / 9, ch) } else { (cw, ch) };
    (sw, (cw - dw) / 2, (ch - dh) / 2, dw, dh)
}
const _: () = {
    assert!(matches!(fit(1920, 1080), (426, 0, 0, 1920, 1080)));
    assert!(matches!(fit(1024, 768), (320, 0, 0, 1024, 768)));
    assert!(matches!(fit(3440, 1440), (426, 440, 0, 2560, 1440)));
    assert!(matches!(fit(600, 1200), (256, 0, 319, 600, 562)));
};

pub fn run(rom: &'static [u8], blocks: &[Entry], title: &str) {
    let (mut n, table) = load(rom, blocks).expect("ROM");
    let mut miss = vec![0u16; table.len()];

    let exe = std::env::current_exe().expect("chemin du jeu");
    let sav = exe.with_extension("sav");
    if n.battery {
        if let Ok(d) = std::fs::read(&sav) { if d.len() == n.wram.len() { n.wram.copy_from_slice(&d); } }
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (class, name) = (wide("nes-recomp"), wide(title));
    let mut dib = Dib { size: 40, w: W as i32, h: -(H as i32), planes: 1, bits: 8, comp: 0, image: 0, xp: 0, yp: 0, used: 64, important: 0, colors: COLORS };
    dib.image = (W * H) as u32;

    unsafe {
        SetProcessDPIAware();
        timeBeginPeriod(1);
        RegisterClassW(&WndClass { style: 3, proc, cls: 0, wnd: 0, inst: null(), icon: null(), cursor: LoadCursorW(null(), 32512 as Ptr), brush: null(), menu: null(), name: class.as_ptr() });
        let hwnd = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0x10CF_0000, 100, 100, 1296, 759, null(), null(), null(), null());
        assert!(!hwnd.is_null(), "fenetre refusee par Windows");
        let (mut sound, mut pad) = (Sound::open(), Pad::open());
        let period = Duration::from_nanos(if n.pal50 { 19_997_194 } else { 16_639_267 }); // 50.007 or 60.0988 Hz
        let mut due = Instant::now();
        let mut m: Msg = std::mem::zeroed();
        'game: loop {
            while PeekMessageW(&mut m, null(), 0, 0, 1) != 0 {
                if m.msg == 0x12 { break 'game; } // WM_QUIT
                DispatchMessageW(&m);
            }
            n.pad[0] = 0;
            if GetForegroundWindow() == hwnd {
                n.pad[0] = pad.buttons();
                // A=X, B=W or Z, Select=Shift, Start=Enter, arrows
                for (keys, bit) in [([0x58, 0], 1), ([0x57, 0x5A], 2), ([0x10, 0], 4), ([0x0D, 0], 8), ([0x26, 0], 16), ([0x28, 0], 32), ([0x25, 0], 64), ([0x27, 0], 128)] {
                    if keys.iter().any(|&k| k != 0 && GetAsyncKeyState(k) < 0) { n.pad[0] |= bit; }
                }
            }
            // Opposite directions at once crash some games.
            for both in [0x30, 0xC0] { if n.pad[0] & both == both { n.pad[0] &= !both; } }
            n.run_frame(&table, &mut miss);
            sound.play(&n.pcm[..n.pcm_len]);

            let mut rc = [0; 4];
            GetClientRect(hwnd, &mut rc);
            let (cw, ch) = (rc[2], rc[3]);
            if cw > 0 && ch > 0 {
                let (sw, x, y, w, h) = fit(cw, ch);
                let dc = GetDC(hwnd);
                SetStretchBltMode(dc, 3);
                StretchDIBits(dc, x, y, w, h, (W as i32 - sw) / 2, 0, sw, H as i32, n.fb.as_ptr().cast(), &dib, 0, 0x00CC_0020);
                for (bx, by, bw, bh) in [(0, 0, x, ch), (x + w, 0, cw - x - w, ch), (0, 0, cw, y), (0, y + h, cw, ch - y - h)] {
                    if bw > 0 && bh > 0 { PatBlt(dc, bx, by, bw, bh, 0x42); }
                }
                ReleaseDC(hwnd, dc);
            }
            due += period;
            match due.checked_duration_since(Instant::now()) {
                Some(d) => std::thread::sleep(d),
                None => due = Instant::now(),
            }
        }
    }
    if n.battery {
        if let Err(e) = std::fs::write(&sav, n.wram) { eprintln!("Sauvegarde impossible ({}): {e}", sav.display()); }
    }
    // Code reached without a block: feed it back to the recompiler to get it compiled too.
    let list: String = miss.iter().enumerate().filter(|m| *m.1 != 0).map(|(o, pc)| format!("{o:x} {pc:x}\n")).collect();
    if let Err(e) = std::fs::write(exe.with_extension("misses.txt"), list) { eprintln!("misses.txt: {e}"); }
}
