//! PNG pictures, as far as texture packs need them: every colour type, 8 bits or fewer, not interlaced.
//! Files come from strangers: anything odd gives `None`, never a crash.

/// Width, height, and pixels as 0xAARRGGBB.
pub fn read(d: &[u8]) -> Option<(usize, usize, Vec<u32>)> {
    let mut d = d.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let (mut head, mut colors, mut clear, mut packed): (&[u8], &[u8], &[u8], _) = (&[], &[], &[], vec![]);
    while d.len() >= 12 {
        let n = u32::from_be_bytes(d[..4].try_into().ok()?) as usize;
        let body = d.get(8..n.checked_add(8)?)?;
        match &d[4..8] { b"IHDR" => head = body, b"PLTE" => colors = body, b"tRNS" => clear = body, b"IDAT" => packed.extend(body), b"IEND" => break, _ => {} }
        d = d.get(n + 12..)?;
    }
    let size = |k: usize| Some(u32::from_be_bytes(head.get(k..k + 4)?.try_into().ok()?) as usize);
    let (w, h) = (size(0)?, size(4)?);
    let &[bits, kind, _, _, 0] = head.get(8..13)? else { return None };
    let parts = match kind { 0 | 3 => 1, 2 => 3, 4 => 2, 6 => 4, _ => return None };
    // 64 million pixels: 256 MB.
    if w == 0 || h == 0 || w.checked_mul(h)? > 1 << 26 || !matches!(bits, 1 | 2 | 4 | 8) || bits < 8 && parts > 1 { return None; }
    let (line, back) = ((w * parts * bits as usize).div_ceil(8), parts);
    let mut raw = inflate(packed.get(2..)?, (line + 1) * h)?;
    if raw.len() < (line + 1) * h { return None; }
    let mut out = Vec::with_capacity(w * h);
    let mut above = vec![0; line];
    for row in raw.chunks_exact_mut(line + 1) {
        let (how, row) = row.split_first_mut()?;
        for i in 0..line {
            let a = if i < back { 0 } else { row[i - back] } as i32;
            let (b, c) = (above[i] as i32, if i < back { 0 } else { above[i - back] } as i32);
            let guess = match how {
                0 => 0, 1 => a, 2 => b, 3 => (a + b) / 2,
                4 => { let (p, q, r) = ((b - c).abs(), (a - c).abs(), (a + b - 2 * c).abs()); if p <= q && p <= r { a } else if q <= r { b } else { c } }
                _ => return None,
            };
            row[i] = row[i].wrapping_add(guess as u8);
        }
        above.copy_from_slice(row);
        for x in 0..w {
            let at = |k: usize| row[x * parts + k] as u32;
            let v = if bits == 8 { at(0) } else { let k = x * bits as usize; (row[k / 8] >> (8 - bits as usize - k % 8)) as u32 & ((1 << bits) - 1) };
            // One colour may stand for "transparent" in pictures without an alpha part.
            let hidden = |k: usize, v: u32| clear.get(k * 2..k * 2 + 2).is_some_and(|c| u16::from_be_bytes([c[0], c[1]]) as u32 == v);
            let (r, g, b, a) = match kind {
                0 => { let l = v * 255 / ((1 << bits) - 1); (l, l, l, if hidden(0, v) { 0 } else { 255 }) }
                2 => (v, at(1), at(2), if hidden(0, v) && hidden(1, at(1)) && hidden(2, at(2)) { 0 } else { 255 }),
                3 => { let c = colors.get(v as usize * 3..v as usize * 3 + 3)?; (c[0] as u32, c[1] as u32, c[2] as u32, clear.get(v as usize).map_or(255, |&a| a as u32)) }
                4 => (v, v, v, at(1)),
                _ => (v, at(1), at(2), at(3)),
            };
            out.push(a << 24 | r << 16 | g << 8 | b);
        }
    }
    Some((w, h, out))
}

struct Bits<'a> { d: &'a [u8], at: usize }
impl Bits<'_> {
    fn take(&mut self, n: u32) -> Option<usize> {
        let mut v = 0;
        for i in 0..n { v |= (*self.d.get(self.at / 8)? as usize >> (self.at % 8) & 1) << i; self.at += 1; }
        Some(v)
    }
}
/// Codes of each length, then the symbols in the order of their codes.
struct Codes { count: [u16; 16], symbols: Vec<u16> }
impl Codes {
    fn new(lengths: &[u8]) -> Codes {
        let mut count = [0; 16];
        for &l in lengths { count[l as usize] += 1; }
        count[0] = 0;
        let mut symbols: Vec<u16> = (0..lengths.len() as u16).filter(|&s| lengths[s as usize] != 0).collect();
        symbols.sort_by_key(|&s| lengths[s as usize]);
        Codes { count, symbols }
    }
    fn next(&self, b: &mut Bits) -> Option<usize> {
        let (mut code, mut first, mut index) = (0, 0, 0);
        for n in &self.count[1..] {
            code |= b.take(1)?;
            let n = *n as usize;
            if code < first + n { return self.symbols.get(index + code - first).map(|&s| s as usize); }
            index += n;
            first = (first + n) << 1;
            code <<= 1;
        }
        None
    }
}
/// Deflate, up to `most` bytes.
fn inflate(d: &[u8], most: usize) -> Option<Vec<u8>> {
    let (mut b, mut out) = (Bits { d, at: 0 }, Vec::with_capacity(most.min(1 << 28)));
    loop {
        let last = b.take(1)? == 1;
        let (codes, far) = match b.take(2)? {
            0 => {
                let at = b.at.div_ceil(8);
                let n = u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?) as usize;
                out.extend(d.get(at + 4..at + 4 + n)?);
                b.at = (at + 4 + n) * 8;
                if last || out.len() >= most { return Some(out); }
                continue;
            }
            1 => {
                let l: Vec<u8> = (0..288).map(|i| match i { 0..=143 => 8, 144..=255 => 9, 256..=279 => 7, _ => 8 }).collect();
                (Codes::new(&l), Codes::new(&[5; 30]))
            }
            2 => {
                let (n, m, k) = (b.take(5)? + 257, b.take(5)? + 1, b.take(4)? + 4);
                let mut l = [0; 19];
                for &i in &[16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15][..k] { l[i] = b.take(3)? as u8; }
                let (codes, mut l) = (Codes::new(&l), vec![]);
                while l.len() < n + m {
                    let (v, times) = match codes.next(&mut b)? { 16 => (*l.last()?, b.take(2)? + 3), 17 => (0, b.take(3)? + 3), 18 => (0, b.take(7)? + 11), s => (s as u8, 1) };
                    l.extend(std::iter::repeat_n(v, times));
                }
                (Codes::new(&l[..n]), Codes::new(&l[n..n + m]))
            }
            _ => return None,
        };
        loop {
            let s = codes.next(&mut b)?;
            if s < 256 { out.push(s as u8); }
            else if s == 256 { break; }
            else {
                let s = s - 257;
                let n = match s { 0..=7 => s + 3, 28 => 258, 8..=27 => { let e = (s - 4) / 4; ((4 + s % 4) << e) + 3 + b.take(e as u32)? } _ => return None };
                let f = far.next(&mut b)?;
                let back = if f < 4 { f + 1 } else { let e = (f - 2) / 2; ((2 + f % 2) << e) + 1 + b.take(e as u32)? };
                let from = out.len().checked_sub(back)?;
                for i in 0..n { out.push(out[from + i]); }
            }
            // More than the picture needs: stop there.
            if out.len() >= most { return Some(out); }
        }
        if last { return Some(out); }
    }
}

/// Check sum of PNG.
pub(crate) fn crc(d: &[u8]) -> u32 {
    const TABLE: [u32; 256] = { let mut t = [0; 256]; let mut i = 0; while i < 256 { let (mut v, mut k) = (i as u32, 0); while k < 8 { v = v >> 1 ^ if v & 1 != 0 { 0xEDB8_8320 } else { 0 }; k += 1; } t[i] = v; i += 1; } t };
    !d.iter().fold(!0, |c, &b| c >> 8 ^ TABLE[(c as u8 ^ b) as usize])
}

/// A picture without compression.
pub(crate) fn plain(w: usize, dots: &[u32]) -> Vec<u8> {
    let raw: Vec<u8> = dots.chunks(w).flat_map(|l| [0].into_iter().chain(l.iter().flat_map(|c| { let [a, r, g, b] = c.to_be_bytes(); [r, g, b, a] }))).collect();
    let mut z = vec![0x78, 1];
    let last = raw.chunks(65535).count() - 1;
    for (i, c) in raw.chunks(65535).enumerate() { z.push((i == last) as u8); z.extend((c.len() as u16).to_le_bytes()); z.extend((!c.len() as u16).to_le_bytes()); z.extend(c); }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), &v| { let a = (a + v as u32) % 65521; (a, (b + a) % 65521) });
    z.extend((b << 16 | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let head = [(w as u32).to_be_bytes(), ((dots.len() / w) as u32).to_be_bytes(), [8, 6, 0, 0]].concat();
    for (name, d) in [(b"IHDR", [&head[..], &[0]].concat()), (b"IDAT", z), (b"IEND", vec![])] { out.extend((d.len() as u32).to_be_bytes()); let from = out.len(); out.extend(name); out.extend(d); let c = crc(&out[from..]); out.extend(c.to_be_bytes()); }
    out
}
