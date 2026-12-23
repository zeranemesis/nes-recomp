//! Pictures of the mods (JPEG, PNG, WebP), read by the decoder of Windows.

#[derive(PartialEq, Debug)]
pub struct Picture { pub w: usize, pub h: usize, pub dots: Vec<u32> }

impl Picture {
    /// Draws it `w` by `h` at a place of a picture `wide` dots wide, blending the four nearest dots.
    pub fn draw(&self, out: &mut [u32], wide: usize, (x, y, w, h): (usize, usize, usize, usize)) {
        let at = |k: usize, n: usize, of: usize| { let p = ((2 * k + 1) * of * 128 / n).saturating_sub(128); (p / 256, (p / 256 + 1).min(of - 1), (p % 256) as u32) };
        for j in 0..h {
            let (a, b, v) = at(j, h, self.h);
            let Some(row) = out.get_mut((y + j) * wide + x..(y + j) * wide + x + w) else { return };
            for (i, o) in row.iter_mut().enumerate() {
                let (c, d, u) = at(i, w, self.w);
                let mix = |p: u32, q: u32, t: u32| ((p & 0xFF_00FF) * (256 - t) + (q & 0xFF_00FF) * t) >> 8 & 0xFF_00FF | ((p >> 8 & 0xFF) * (256 - t) + (q >> 8 & 0xFF) * t) & 0xFF00;
                *o = mix(mix(self.dots[a * self.w + c], self.dots[a * self.w + d], u), mix(self.dots[b * self.w + c], self.dots[b * self.w + d], u), v);
            }
        }
    }
}

#[cfg(windows)]
pub fn decode(data: &[u8]) -> Option<Picture> {
    use std::{ffi::c_void, ptr::{null, null_mut}};
    type Ptr = *mut c_void;
    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    static FACTORY: Guid = Guid(0xCACAF262, 0x9370, 0x4615, [0xA1, 0x3B, 0x9F, 0x55, 0x39, 0xDA, 0x4C, 0x0A]);
    static IFACTORY: Guid = Guid(0xEC5EC8A9, 0xC395, 0x4314, [0x9C, 0x77, 0x54, 0xD7, 0xA9, 0x35, 0xFF, 0x70]);
    static BGR32: Guid = Guid(0x6FDDC324, 0x4E03, 0x4BFE, [0xB1, 0x85, 0x3D, 0x77, 0x76, 0x8D, 0xC9, 0x0E]);
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(p: Ptr, how: u32) -> i32;
        fn CoCreateInstance(class: *const Guid, outer: Ptr, context: u32, kind: *const Guid, out: *mut Ptr) -> i32;
    }
    #[link(name = "windowscodecs")]
    extern "system" { fn WICConvertBitmapSource(format: *const Guid, from: Ptr, to: *mut Ptr) -> i32; }
    #[link(name = "shlwapi")]
    extern "system" { fn SHCreateMemStream(d: *const u8, n: u32) -> Ptr; }
    /// Released when dropped.
    struct Com(Ptr);
    impl Com {
        fn new() -> Com { Com(null_mut()) }
        /// Function number `k` of the object.
        unsafe fn get(&self, k: usize) -> *const c_void { *(*(self.0 as *const *const *const c_void)).add(k) }
    }
    impl Drop for Com { fn drop(&mut self) { if !self.0.is_null() { unsafe { std::mem::transmute::<_, extern "system" fn(Ptr) -> u32>(self.get(2))(self.0); } } } }
    unsafe {
        CoInitializeEx(null_mut(), 0);
        let stream = Com(SHCreateMemStream(data.as_ptr(), data.len().try_into().ok()?));
        if stream.0.is_null() { return None; }
        let (mut factory, mut decoder, mut frame, mut source) = (Com::new(), Com::new(), Com::new(), Com::new());
        let ok = |r: i32, c: &Com| (r >= 0 && !c.0.is_null()).then_some(());
        let r = CoCreateInstance(&FACTORY, null_mut(), 1, &IFACTORY, &mut factory.0);
        ok(r, &factory)?;
        let open: extern "system" fn(Ptr, Ptr, *const Guid, u32, *mut Ptr) -> i32 = std::mem::transmute(factory.get(4));
        let r = open(factory.0, stream.0, null(), 0, &mut decoder.0);
        ok(r, &decoder)?;
        let first: extern "system" fn(Ptr, u32, *mut Ptr) -> i32 = std::mem::transmute(decoder.get(13));
        let r = first(decoder.0, 0, &mut frame.0);
        ok(r, &frame)?;
        let r = WICConvertBitmapSource(&BGR32, frame.0, &mut source.0);
        ok(r, &source)?;
        let (mut w, mut h) = (0u32, 0u32);
        let size: extern "system" fn(Ptr, *mut u32, *mut u32) -> i32 = std::mem::transmute(source.get(3));
        if size(source.0, &mut w, &mut h) < 0 || w == 0 || h == 0 || w > 4096 || h > 4096 { return None; }
        let mut dots = vec![0u32; (w * h) as usize];
        let copy: extern "system" fn(Ptr, *const c_void, u32, u32, *mut u32) -> i32 = std::mem::transmute(source.get(7));
        (copy(source.0, null(), w * 4, w * h * 4, dots.as_mut_ptr()) >= 0).then_some(Picture { w: w as usize, h: h as usize, dots })
    }
}
#[cfg(not(windows))]
pub fn decode(_: &[u8]) -> Option<Picture> { None }

#[cfg(windows)]
#[test]
fn a_picture_is_read() {
    let dots: Vec<u32> = (0..12).map(|k| 0xFF00_0000 | k * 0x14_0A05).collect();
    let p = decode(&crate::png::plain(4, &dots)).expect("png");
    assert_eq!((p.w, p.h, p.dots.iter().map(|d| d & 0xFF_FFFF).collect::<Vec<_>>()), (4, 3, dots.iter().map(|d| d & 0xFF_FFFF).collect()));
    assert!(decode(b"<html>").is_none() && decode(b"").is_none());
}
#[test]
fn a_picture_is_drawn() {
    // As large as itself, it does not change.
    let p = Picture { w: 4, h: 3, dots: (0..12).map(|k| k * 0x14_0A05).collect() };
    let mut out = vec![0; 6 * 4];
    p.draw(&mut out, 6, (1, 1, 4, 3));
    assert!((0..12).all(|k| out[(1 + k / 4) * 6 + 1 + k % 4] == p.dots[k]) && out[..6] == [0; 6]);
    // Larger or smaller, it stays between its darkest and lightest dots.
    for (w, h) in [(9, 7), (2, 1), (1, 1)] {
        let mut out = vec![0x50_5050; 9 * 7];
        Picture { w: 4, h: 3, dots: vec![0x10_2030; 12] }.draw(&mut out, 9, (0, 0, w, h));
        assert!((0..63).all(|k| out[k] == if k % 9 < w && k / 9 < h { 0x10_2030 } else { 0x50_5050 }));
    }
}
