//! Minimal Win32 front end: no dependency, and GDI does the scaling.
use crate::{load, Entry, COLORS, H, W};
use std::{ffi::c_void, ptr::null, time::{Duration, Instant}};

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
extern "system" { fn timeBeginPeriod(ms: u32) -> u32; }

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
        let period = Duration::from_nanos(16_639_267); // 60.0988 Hz
        let mut due = Instant::now();
        let mut m: Msg = std::mem::zeroed();
        'game: loop {
            while PeekMessageW(&mut m, null(), 0, 0, 1) != 0 {
                if m.msg == 0x12 { break 'game; } // WM_QUIT
                DispatchMessageW(&m);
            }
            n.pad[0] = 0;
            if GetForegroundWindow() == hwnd {
                // A=X, B=W or Z, Select=Shift, Start=Enter, arrows
                for (keys, bit) in [([0x58, 0], 1), ([0x57, 0x5A], 2), ([0x10, 0], 4), ([0x0D, 0], 8), ([0x26, 0], 16), ([0x28, 0], 32), ([0x25, 0], 64), ([0x27, 0], 128)] {
                    if keys.iter().any(|&k| k != 0 && GetAsyncKeyState(k) < 0) { n.pad[0] |= bit; }
                }
            }
            n.run_frame(&table, &mut miss);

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
