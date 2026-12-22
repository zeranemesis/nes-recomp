//! Mesure provisoire : qualite et cout de l'agrandissement par Windows.
#![cfg(windows)]
use std::ffi::c_void;
type P = *mut c_void;
#[repr(C)]
struct Dib { size: u32, w: i32, h: i32, planes: u16, bits: u16, rest: [u32; 6] }
#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(d: P) -> P;
    fn CreateDIBSection(d: P, i: *const Dib, u: u32, bits: *mut *mut u32, s: P, o: u32) -> P;
    fn SelectObject(d: P, o: P) -> P;
    fn SetStretchBltMode(d: P, m: i32) -> i32;
    fn StretchDIBits(d: P, x: i32, y: i32, w: i32, h: i32, sx: i32, sy: i32, sw: i32, sh: i32, b: *const u32, i: *const Dib, u: u32, r: u32) -> i32;
}
#[test]
fn etirer() {
    let dib = |w, h: i32| Dib { size: 40, w, h: -h, planes: 1, bits: 32, rest: [0; 6] };
    for (sw, sh) in [(428, 240), (856, 480), (1712, 960)] {
        let src: Vec<u32> = (0..sw * sh).map(|i| if (i / sw / 4 + i % sw / 4) % 2 == 0 { 0xFFFFFF } else { 0 }).collect();
        for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440)] {
            for mode in [3, 4] {
                unsafe {
                    let dc = CreateCompatibleDC(std::ptr::null_mut());
                    let mut bits = std::ptr::null_mut();
                    SelectObject(dc, CreateDIBSection(dc, &dib(w, h), 0, &mut bits, std::ptr::null_mut(), 0));
                    SetStretchBltMode(dc, mode);
                    let t = std::time::Instant::now();
                    for _ in 0..20 { StretchDIBits(dc, 0, 0, w, h, 0, 0, sw, sh, src.as_ptr(), &dib(sw, sh), 0, 0xCC0020); }
                    let ms = t.elapsed().as_secs_f64() * 50.0;
                    let out = std::slice::from_raw_parts(bits, (w * h) as usize);
                    let grey = out.iter().filter(|&&c| c & 255 != 0 && c & 255 != 255).count() * 100 / out.len();
                    println!("ETIRER {sw}x{sh} vers {w}x{h} mode {mode}: {ms:.2} ms, {grey} % de teintes intermediaires");
                }
            }
        }
    }
}
