//! FM synthesis of two cartridges: Konami's VRC7 (Lagrange Point) and Yamaha's YM2413 (a Korean karaoke).
//! The behaviour and the instruments follow emu2413 by Mitsutaka Okazaki (MIT licence).

/// CPU cycles between two samples.
pub(crate) const FM_STEP: u64 = 36;

const VRC7: [[u8; 8]; 16] = [
    [0; 8], [0x03, 0x21, 0x05, 0x06, 0xE8, 0x81, 0x42, 0x27], [0x13, 0x41, 0x14, 0x0D, 0xD8, 0xF6, 0x23, 0x12], [0x11, 0x11, 0x08, 0x08, 0xFA, 0xB2, 0x20, 0x12],
    [0x31, 0x61, 0x0C, 0x07, 0xA8, 0x64, 0x61, 0x27], [0x32, 0x21, 0x1E, 0x06, 0xE1, 0x76, 0x01, 0x28], [0x02, 0x01, 0x06, 0x00, 0xA3, 0xE2, 0xF4, 0xF4],
    [0x21, 0x61, 0x1D, 0x07, 0x82, 0x81, 0x11, 0x07], [0x23, 0x21, 0x22, 0x17, 0xA2, 0x72, 0x01, 0x17], [0x35, 0x11, 0x25, 0x00, 0x40, 0x73, 0x72, 0x01],
    [0xB5, 0x01, 0x0F, 0x0F, 0xA8, 0xA5, 0x51, 0x02], [0x17, 0xC1, 0x24, 0x07, 0xF8, 0xF8, 0x22, 0x12], [0x71, 0x23, 0x11, 0x06, 0x65, 0x74, 0x18, 0x16],
    [0x01, 0x02, 0xD3, 0x05, 0xC9, 0x95, 0x03, 0x02], [0x61, 0x63, 0x0C, 0x00, 0x94, 0xC0, 0x33, 0xF6], [0x21, 0x72, 0x0D, 0x00, 0xC1, 0xD5, 0x56, 0x06]];
const YM2413: [[u8; 8]; 16] = [
    [0; 8], [0x71, 0x61, 0x1E, 0x17, 0xD0, 0x78, 0x00, 0x17], [0x13, 0x41, 0x1A, 0x0D, 0xD8, 0xF7, 0x23, 0x13], [0x13, 0x01, 0x99, 0x00, 0xF2, 0xC4, 0x21, 0x23],
    [0x11, 0x61, 0x0E, 0x07, 0x8D, 0x64, 0x70, 0x27], [0x32, 0x21, 0x1E, 0x06, 0xE1, 0x76, 0x01, 0x28], [0x31, 0x22, 0x16, 0x05, 0xE0, 0x71, 0x00, 0x18],
    [0x21, 0x61, 0x1D, 0x07, 0x82, 0x81, 0x11, 0x07], [0x33, 0x21, 0x2D, 0x13, 0xB0, 0x70, 0x00, 0x07], [0x61, 0x61, 0x1B, 0x06, 0x64, 0x65, 0x10, 0x17],
    [0x41, 0x61, 0x0B, 0x18, 0x85, 0xF0, 0x81, 0x07], [0x33, 0x01, 0x83, 0x11, 0xEA, 0xEF, 0x10, 0x04], [0x17, 0xC1, 0x24, 0x07, 0xF8, 0xF8, 0x22, 0x12],
    [0x61, 0x50, 0x0C, 0x05, 0xD2, 0xF5, 0x40, 0x42], [0x01, 0x01, 0x55, 0x03, 0xE9, 0x90, 0x03, 0x02], [0x41, 0x41, 0x89, 0x03, 0xF1, 0xE4, 0xC0, 0x13]];
/// Bass drum, high hat and snare, tom and cymbal.
const DRUMS: [[u8; 8]; 3] = [[0x01, 0x01, 0x18, 0x0F, 0xDF, 0xF8, 0x6A, 0x6D], [0x01, 0x01, 0x00, 0x00, 0xC8, 0xD8, 0xA7, 0x68], [0x05, 0x01, 0x00, 0x00, 0xF8, 0xAA, 0x59, 0x55]];

const ATTACK: u8 = 0;
const DECAY: u8 = 1;
const SUSTAIN: u8 = 2;
const RELEASE: u8 = 3;
/// Quick fade of the previous note before a new one.
const DAMP: u8 = 4;
const MUTE: i32 = 127;

const MULTIPLE: [u32; 16] = [1, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 20, 24, 24, 30, 30];
const KEY_LEVEL: [i32; 16] = [0, 18, 24, 27, 30, 32, 33, 35, 36, 37, 38, 39, 39, 40, 41, 42];
const EG_STEPS: [[u8; 8]; 4] = [[0, 1, 0, 1, 0, 1, 0, 1], [0, 1, 0, 1, 1, 1, 0, 1], [0, 1, 1, 1, 0, 1, 1, 1], [0, 1, 1, 1, 1, 1, 1, 1]];

/// 1024 * (2^(x/256) - 1).
const EXP: [u16; 256] = {
    let (mut t, mut x) = ([0; 256], 0);
    while x < 256 {
        let p = x as f64 * std::f64::consts::LN_2 / 256.0;
        let (mut sum, mut term, mut k) = (0.0, 1.0, 1);
        while k < 14 { term *= p / k as f64; sum += term; k += 1; }
        t[x] = (sum * 1024.0 + 0.5) as u16;
        x += 1;
    }
    t
};
/// Quarter of a sine, as an attenuation: -256 * log2(sin).
const SINE: [u16; 256] = {
    let (mut t, mut x) = ([0; 256], 0);
    while x < 256 {
        let p = (x as f64 + 0.5) * std::f64::consts::PI / 512.0;
        let (mut sin, mut term, mut k) = (p, p, 1);
        while k < 12 { term *= -p * p / ((2 * k) * (2 * k + 1)) as f64; sin += term; k += 1; }
        let mut bits = 0.0;
        while sin < 1.0 { sin *= 2.0; bits += 1.0; }
        let z = (sin - 1.0) / (sin + 1.0);
        let (mut ln, mut power, mut k) = (0.0, z, 1);
        while k < 60 { ln += 2.0 * power / k as f64; power *= z * z; k += 2; }
        t[x] = ((bits - ln / std::f64::consts::LN_2) * 256.0 + 0.5) as u16;
        x += 1;
    }
    t
};
const _: () = assert!(EXP[1] == 3 && EXP[255] == 1018 && SINE[0] == 2137 && SINE[1] == 1731 && SINE[255] == 0);

crate::state::fields!(Slot: state level on phase out; );
#[derive(Clone, Copy)]
pub(crate) struct Slot { state: u8, level: i32, on: bool, phase: u32, out: [i32; 2] }

crate::state::fields!(Fm: reg at slot count noise next sum; );
#[derive(Clone)]
pub(crate) struct Fm {
    reg: [u8; 0x40], pub(crate) at: u8,
    /// Two for each channel: modulator, carrier.
    slot: [Slot; 18],
    count: u32, noise: u32, pub(crate) next: u64, pub(crate) sum: i32,
}

const fn min(a: i32, b: i32) -> i32 { if a < b { a } else { b } }

impl Fm {
    pub(crate) const NEW: Fm = Fm {
        reg: [0; 0x40], at: 0, slot: [Slot { state: RELEASE, level: MUTE, on: false, phase: 0, out: [0; 2] }; 18], count: 0, noise: 1, next: 0, sum: 0,
    };

    const fn drums(&self) -> bool { self.reg[0x0E] & 0x20 != 0 }
    /// Drums, except the bass, are single slots.
    const fn single(&self, i: usize) -> bool { i >= 14 && self.drums() }

    const fn patch(&self, ch: usize, ym: bool) -> [u8; 8] {
        if ch >= 6 && self.drums() { return DRUMS[ch - 6]; }
        match self.reg[0x30 + ch] >> 4 {
            0 => { let r = &self.reg; [r[0], r[1], r[2], r[3], r[4], r[5], r[6], r[7]] }
            n => if ym { YM2413[n as usize] } else { VRC7[n as usize] },
        }
    }

    pub(crate) const fn write(&mut self, v: u8) {
        self.reg[(self.at & 0x3F) as usize] = v;
        let drums = if self.drums() { self.reg[0x0E] } else { 0 };
        let mut i = 0;
        while i < 18 {
            let beat = match i { 12 | 13 => 0x10, 14 => 1, 15 => 8, 16 => 4, 17 => 2, _ => 0 };
            let on = self.reg[0x20 + i / 2] & 0x10 != 0 || drums & beat != 0;
            if on != self.slot[i].on {
                self.slot[i].on = on;
                if on { self.slot[i].state = DAMP; } else if i & 1 == 1 || self.single(i) { self.slot[i].state = RELEASE; }
            }
            i += 1;
        }
    }

    const fn output(s: &Slot, phase: u32, half: bool, level: i32) -> i32 {
        if s.level > MUTE - 4 || half && phase & 512 != 0 { return 0; }
        let x = phase as usize & 255;
        let i = SINE[if phase & 256 != 0 { 255 - x } else { x }] as i32 + (min(MUTE, s.level + level) << 4);
        let v = (EXP[(i & 255 ^ 255) as usize] as i32 + 1024) >> (i >> 8);
        (if phase & 512 != 0 { !v } else { v }) << 1
    }

    /// One sample, every 72 clocks of the chip.
    pub(crate) const fn sample(&mut self, ym: bool) -> i32 {
        self.count = self.count.wrapping_add(1);
        let n = self.count;
        let wave = (n >> 6) % 210;
        let tremolo = if wave < 104 { wave / 8 } else if wave < 107 { 13 } else { 12 - (wave - 107) / 8 } as i32;
        let (hat, cymbal) = (self.slot[14].phase >> 9, self.slot[17].phase >> 9);
        let ring = (hat >> 2 ^ hat >> 7 | hat >> 3 ^ cymbal >> 5 | cymbal >> 3 ^ cymbal >> 5) & 1 != 0;
        let (mut sum, mut ch) = (0, 0);
        while ch < if ym { 9 } else { 6 } {
            let p = self.patch(ch, ym);
            let (low, high) = (self.reg[0x10 + ch] as u32, self.reg[0x20 + ch] as u32);
            let (fnum, block) = (low | (high & 1) << 8, high >> 1 & 7);
            let mut level = [0; 2];
            let mut c = 0;
            while c < 2 {
                let i = ch * 2 + c;
                let single = self.single(i);
                let volume = self.reg[0x30 + ch] as i32;
                let total = if c == 1 { (volume & 15) << 3 } else if single { volume >> 4 << 3 } else { (p[2] as i32 & 63) << 1 };
                let scale = KEY_LEVEL[(fnum >> 5) as usize] - 6 * (7 - block as i32);
                let kl = p[2 + c] >> 6;
                level[c] = total + if kl > 0 && scale > 0 { (scale >> (3 - kl)) * 8 / 3 } else { 0 } + if p[c] & 0x80 != 0 && !single { tremolo } else { 0 };
                let key = if p[c] & 0x10 != 0 { block << 1 | fnum >> 8 } else { block >> 1 };
                self.envelope(i, &p, key as i32, high & 0x20 != 0);
                let bend = fnum as i32 >> 6;
                let bend = if p[c] & 0x40 == 0 { 0 } else { match n >> 10 & 7 { 0 | 4 => 0, 2 => bend, 6 => -bend, 1 | 3 => bend / 2, _ => -(bend / 2) } };
                let s = &mut self.slot[i];
                s.phase = (s.phase + ((((fnum * 2) as i32 + bend) as u32 * MULTIPLE[(p[c] & 15) as usize]) << block >> 2)) & 0x7FFFF;
                c += 1;
            }
            let (m, k) = (ch * 2, ch * 2 + 1);
            let (pm, pk) = (self.slot[m].phase >> 9, self.slot[k].phase >> 9);
            let noisy = self.noise & 1 != 0;
            if self.single(m) {
                // Two drums share the channel.
                let first = if ch == 8 { pm } else { match (ring, noisy) { (true, true) => 0x2D0, (true, false) => 0x234, (false, true) => 0x34, _ => 0xD0 } };
                let second = if ch == 8 { if ring { 0x300 } else { 0x100 } } else { match (pk & 256 != 0, noisy) { (true, true) => 0x300, (true, false) => 0x200, (false, true) => 0, _ => 0x100 } };
                sum += Fm::output(&self.slot[m], first, false, level[0]) + Fm::output(&self.slot[k], second, false, level[1]);
            } else {
                let back = p[3] & 7;
                let old = self.slot[m].out;
                let fed = if back > 0 { (old[0] + old[1]) >> (9 - back) } else { 0 };
                let v = Fm::output(&self.slot[m], pm.wrapping_add(fed as u32) & 1023, p[3] & 8 != 0, level[0]);
                self.slot[m].out = [v, old[0]];
                let v = Fm::output(&self.slot[k], pk.wrapping_add((v >> 1 << 1) as u32) & 1023, p[3] & 16 != 0, level[1]);
                sum += if ch == 6 && self.drums() { v } else { -v >> 1 };
            }
            let mut turns = match ch { 6 => 14, 7 | 8 => 2, _ => 0 };
            while turns > 0 { if self.noise & 1 != 0 { self.noise ^= 0x80_0200; } self.noise >>= 1; turns -= 1; }
            ch += 1;
        }
        sum
    }

    const fn envelope(&mut self, i: usize, p: &[u8; 8], key: i32, held: bool) {
        let c = i & 1;
        let single = self.single(i);
        let s = self.slot[i];
        let (sustained, end) = (p[c] & 0x20 != 0, (p[6 + c] & 15) as i32);
        let base = if !s.on && c == 0 && !single { 0 } else {
            match s.state {
                ATTACK => (p[4 + c] >> 4) as i32,
                DECAY => (p[4 + c] & 15) as i32,
                SUSTAIN => if sustained { 0 } else { end },
                RELEASE => if held { 5 } else if sustained { end } else { 7 },
                _ => 12,
            }
        };
        let rate = if base == 0 { 0 } else { min(15, base + (key >> 2)) };
        let steps = &EG_STEPS[(key & 3) as usize];
        let shift = if rate > 0 && rate < if s.state == ATTACK { 12 } else { 13 } { 13 - rate } else { 0 };
        let n = self.count & 0xFFFF;
        let tick = n & ((1 << shift) - 1) == 0;
        let s = &mut self.slot[i];
        if s.state == ATTACK {
            if s.level > 0 && rate > 0 && n & ((1 << shift) - 1) & !3 == 0 {
                let by = match rate {
                    12..=14 => 16 - rate - steps[(n as usize & 12) >> 1] as i32,
                    15 => 0,
                    _ => steps[(n >> shift) as usize & 7] as i32 * 4,
                };
                if by > 0 { let l = s.level - (s.level >> by) - 1; s.level = if l > 0 { l } else { 0 }; }
            }
        } else if rate > 0 && tick && !(s.state == DECAY && s.level >> 3 == (p[6 + c] >> 4) as i32) {
            s.level = min(MUTE, s.level + match rate {
                13 => steps[(n as usize & 12) >> 1 | n as usize & 1] as i32,
                14 => steps[(n as usize & 12) >> 1] as i32 + 1,
                15 => 2,
                _ => steps[(n >> shift) as usize & 7] as i32,
            });
        }
        match s.state {
            DAMP if s.level >= MUTE - 4 && tick => {
                if min(15, (p[4 + c] >> 4) as i32 + (key >> 2)) == 15 { s.state = DECAY; s.level = 0; } else { s.state = ATTACK; }
                // The high hat and the cymbal never restart their wave.
                if c == 1 && !single { s.phase = 0; self.slot[i - 1].phase = 0; }
            }
            ATTACK if s.level == 0 => s.state = DECAY,
            DECAY if s.level >> 3 == (p[6 + c] >> 4) as i32 => s.state = SUSTAIN,
            _ => {}
        }
    }
}
