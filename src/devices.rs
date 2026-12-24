//! What players hold: pads for four, light guns, mats, paddles, keyboards. The NES 2.0 header names the one a game expects.
use crate::{Nes, M};

pub const PADS: u8 = 1;
const FOUR_NES: u8 = 2;
const FOUR_FAMICOM: u8 = 3;
const GUN_BANDAI: u8 = 0x0A;
const PADDLE_NES: u8 = 0x0F;
const MAHJONG: u8 = 0x15;
const PARTY: u8 = 0x16;
const TABLET: u8 = 0x17;
const BARCODE: u8 = 0x18;
const BASIC: u8 = 0x23;
const SUBOR: u8 = 0x26;

/// Windows key standing for each contact of a device, in the order of `Nes::keys`; 0 = none.
pub fn keys(device: u8) -> &'static [u8] {
    match device {
        // Three rows of four, the same on French and English keyboards: TYUI, GHJK, VBN and the next one.
        0x0B..=0x0E => &[0x54, 0x59, 0x55, 0x49, 0x47, 0x48, 0x4A, 0x4B, 0x56, 0x42, 0x4E, 0xBC],
        // Boxing: hooks T and U, straight Y, jabs G and J, body H, steps V and N.
        0x14 => &[0x54, 0x4E, 0x56, 0x55, 0x47, 0x48, 0x4A, 0x59],
        // Mahjong: tiles A to N, then Select, Start, Kan, Pon, Chii, Riichi, Ron.
        MAHJONG => &[0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x20, 0x0D, 0x31, 0x32, 0x33, 0x34, 0x35],
        PARTY => &[0x31, 0x32, 0x33, 0x34, 0x35, 0x36],
        BASIC => &[
            0x77, 0x0D, 0xDB, 0xDD, 0x14, 0xA1, 0xDC, 0x23, 0x76, 0xC0, 0xDE, 0xBA, 0xE2, 0xBF, 0xBD, 0xBB, 0x75, 0x4F, 0x4C, 0x4B, 0xBE, 0xBC, 0x50, 0x30,
            0x74, 0x49, 0x55, 0x4A, 0x4D, 0x4E, 0x39, 0x38, 0x73, 0x59, 0x47, 0x48, 0x42, 0x56, 0x37, 0x36, 0x72, 0x54, 0x52, 0x44, 0x46, 0x43, 0x35, 0x34,
            0x71, 0x57, 0x53, 0x41, 0x58, 0x5A, 0x45, 0x33, 0x70, 0x1B, 0x51, 0xA2, 0xA0, 0xA4, 0x31, 0x32, 0x24, 0x26, 0x27, 0x25, 0x28, 0x20, 0x08, 0x2D],
        SUBOR => &[
            0x34, 0x47, 0x46, 0x43, 0x71, 0x45, 0x35, 0x56, 0x32, 0x44, 0x53, 0x23, 0x70, 0x57, 0x33, 0x58, 0x2D, 0x08, 0x22, 0x27, 0x77, 0x21, 0x2E, 0x24,
            0x39, 0x49, 0x4C, 0xBC, 0x74, 0x4F, 0x30, 0xBE, 0xDD, 0x0D, 0x26, 0x25, 0x76, 0xDB, 0xDC, 0x28, 0x51, 0x14, 0x5A, 0x09, 0x1B, 0x41, 0x31, 0x11,
            0x37, 0x59, 0x4B, 0x4D, 0x73, 0x55, 0x38, 0x4A, 0xBD, 0xBA, 0xDE, 0xBF, 0x75, 0x50, 0xBB, 0x10, 0x54, 0x48, 0x4E, 0x20, 0x72, 0x52, 0x36, 0x42,
            0, 0, 0, 0, 0, 0, 0, 0, 0x12, 0x64, 0x67, 0, 0, 0x61, 0x62, 0x68, 0x6D, 0x6B, 0x6A, 0x69, 0, 0x65, 0x6F, 0x90, 0xC0, 0x66, 0x13, 0, 0, 0x63, 0x6E, 0x60],
        _ => &[],
    }
}

impl Nes {
    /// Games with a bar code reader: Datach, and Barcode World with its Barcode Battler.
    pub const fn reads_codes(&self) -> bool { self.mapper == 157 || self.device == BARCODE }

    /// A card goes through the reader: 8 or 13 digits, the last of which checks the others.
    pub fn swipe(&mut self, digits: &str) -> bool {
        let d: Vec<usize> = digits.chars().filter_map(|c| c.to_digit(10)).map(|d| d as usize).collect();
        let sum: usize = d.iter().rev().enumerate().map(|(i, d)| d * (1 + i % 2 * 2)).sum();
        if !matches!(d.len(), 8 | 13) || d.len() != digits.len() || sum % 10 != 0 { return false; }
        let mut bits = vec![];
        // Most significant bit first.
        let mut send = |v: u32, n: u32| bits.extend((0..n).rev().map(|i| v >> i & 1));
        let time = if self.mapper == 157 {
            // White is 1. The first of 13 digits is told by the ones of the left half drawn the other way.
            const LEFT: [u32; 10] = [0x0D, 0x19, 0x13, 0x3D, 0x23, 0x31, 0x2F, 0x3B, 0x37, 0x0B];
            const FIRST: [u32; 10] = [0, 0b001011, 0b001101, 0b001110, 0b010011, 0b011001, 0b011100, 0b010101, 0b010110, 0b011010];
            let (turned, d) = if d.len() == 13 { (FIRST[d[0]], &d[1..]) } else { (0, &d[..]) };
            let half = d.len() / 2;
            send(!0, 32);
            send(0b1010, 4);
            for (i, &v) in d[..half].iter().enumerate() {
                send(if turned >> (half - 1 - i) & 1 != 0 { LEFT[v].reverse_bits() >> 25 } else { !LEFT[v] }, 7);
            }
            send(0b10101, 5);
            for &v in &d[half..] { send(LEFT[v], 7); }
            send(0b010, 3);
            send(!0, 32);
            1000
        } else {
            // Serial line at 1200 bauds, inverted: a start bit, 8 bits from the lowest, a stop bit.
            for c in format!("{digits:>13}EPOCH\r\n").bytes() { send(1 << 9 | (!c.reverse_bits() as u32) << 1, 10); }
            1491
        };
        let mut all = [0; 2];
        for (i, &b) in bits.iter().enumerate() { all[i / 128] |= (b as u128) << (i % 128); }
        self.code = (all, bits.len() as u64, time, self.cyc);
        true
    }
    pub(crate) const fn scanned(&self) -> u8 {
        let (bits, n, time, began) = &self.code;
        let i = (self.cyc - *began) / *time;
        if i < *n { (bits[(i / 128) as usize] >> (i % 128)) as u8 & 1 } else { 0 }
    }

    /// Contact `i` of the device, moved to bit `to`.
    const fn key(&self, i: u32, to: u32) -> u32 { (self.keys >> i & 1) as u32 * (1 << to) }
    /// Contact of a mat: its other side has the rows reversed.
    const fn mat(&self, i: u32, to: u32) -> u32 { self.key(if matches!(self.device, 0x0C | 0x0E) { i ^ 3 } else { i }, to) }

    /// Buttons of a pad. The championship cartridge starts from the second one, held by the staff.
    const fn held(&self, port: usize) -> u8 { if port == 1 && self.mapper == 105 { self.pad[1] | self.pad[0] & 8 } else { self.pad[port] } }

    /// The console tells the devices to note what is pressed.
    const fn device_load(&mut self) {
        let p = self.pad;
        self.serial = match self.device {
            FOUR_NES => [0xFF08_0000 | p[0] as u32 | (p[2] as u32) << 8, 0xFF04_0000 | p[1] as u32 | (p[3] as u32) << 8],
            FOUR_FAMICOM => [p[2] as u32, p[3] as u32],
            GUN_BANDAI => [p[0] as u32, 0],
            0x0B | 0x0C => {
                let (mut low, mut high, mut i) = (0, 0xF0, 0);
                while i < 8 { low |= self.mat([1, 0, 4, 8, 5, 9, 10, 6][i], i as u32); i += 1; }
                i = 0;
                while i < 4 { high |= self.mat([3, 2, 11, 7][i], i as u32); i += 1; }
                [0xFFFF_FF00 | low, 0xFFFF_FF00 | high]
            }
            PADDLE_NES..=0x11 => { let x = self.across(); [!(0x54 + x * 160 / 255), 0] }
            // The strength of the shot, up to 99, most significant bit first.
            0x13 => [p[0] as u32 | (!((self.across() * 99 / 255) as u8).reverse_bits() as u32) << 8, 0],
            MAHJONG => {
                let (mut s, mut i) = (0, 0);
                while i < 8 {
                    s |= match self.device_row {
                        1 if i > 1 => self.key(15 - i, i),
                        2 => self.key(7 - i, i),
                        3 if i > 0 => self.key([0, 20, 19, 18, 17, 16, 15, 14][i as usize], i),
                        _ => 0,
                    };
                    i += 1;
                }
                [s, 0]
            }
            // Two reads of three buttons, then always 5.
            PARTY => [self.keys as u32 & 0x3F | 5 << 6, 0],
            _ => return,
        };
    }
    pub const fn device_is_gun(&self) -> bool { matches!(self.device, 8..=GUN_BANDAI) }
    /// Place of the mouse across the original picture, 0 to 255.
    const fn across(&self) -> u32 { let x = self.aim.0 - M as i32; if x < 0 { 0 } else if x > 255 { 255 } else { x as u32 } }

    pub(crate) const fn pads_wr(&mut self, v: u8) {
        let (second, before) = (v >> 1 & 1, self.device_half);
        match self.device {
            MAHJONG => self.device_row = v >> 1 & 3,
            TABLET => if v & 1 == 0 {
                let y = if self.aim.1 < 14 { 0 } else { (self.aim.1 as u32 - 14) * 256 / 240 };
                self.serial[0] = (self.across() + 8) * 240 / 256 << 10 | (y & 0xFF) << 2 | ((self.aim.1 >= 48) as u32) << 1 | self.trigger as u32;
            } else if second > before { self.serial[0] <<= 1; },
            BASIC => { if second < before { self.device_row = (self.device_row + 1) % 10; } if v & 1 != 0 { self.device_row = 0; } }
            SUBOR => { if v & 1 != 0 { self.device_row = 0; } else if v & 4 != 0 && second < before { self.device_row = (self.device_row + 1) % 13; } }
            _ => {}
        }
        self.device_half = second;
        self.device_out = v;
        if self.strobe || v & 1 != 0 { self.shift = [self.held(0), self.held(1)]; self.device_load(); }
        self.strobe = v & 1 != 0;
    }

    pub(crate) const fn pads_rd(&mut self, port: usize) -> u8 {
        if self.strobe { self.shift[port] = self.held(port); }
        let b = self.shift[port] & 1;
        self.shift[port] = self.shift[port] >> 1 | 0x80;
        if self.device <= PADS { return b | 0x40; }
        if self.strobe && !matches!(self.device, TABLET) { self.device_load(); }
        let on = self.device_out;
        let more = match (self.device, port) {
            (8..=GUN_BANDAI, 1) => return 0x40 | (self.trigger as u8) << 4 | (!self.sees_light() as u8) << 3,
            (FOUR_NES, _) => return 0x40 | self.bit(port),
            (FOUR_FAMICOM, _) | (GUN_BANDAI | 0x13, 0) => self.bit(port) << 1,
            (0x0B | 0x0C, 1) => return 0x40 | self.bit(0) << 3 | self.bit(1) << 4,
            (0x0D | 0x0E, 1) => {
                let (mut hit, mut i) = (0, 0);
                while i < 12 { if on >> (2 - i / 4) & 1 == 0 { hit |= self.mat(i, 4 - i % 4); } i += 1; }
                !hit as u8 & 0x1E
            }
            (PADDLE_NES..=0x11, 1) => {
                let v = (self.serial[0] >> 7 & 1) as u8;
                self.serial[0] <<= 1;
                if self.device == PADDLE_NES { return 0x40 | v << 4 | (self.trigger as u8) << 3; }
                v << 1
            }
            (0x10 | 0x11, 0) => (self.trigger as u8) << 1,
            // Running pad: jump on A, run on B.
            (0x12, 1) => (if on & 4 == 0 { (self.pad[0] & 1) << 1 | (self.pad[0] & 2) << 1 } else { 0 }) | if on & 2 == 0 { (self.pad[1] & 1) << 3 | (self.pad[1] & 2) << 3 } else { 0 },
            (0x14, 1) => (!(self.keys as u32) >> ((on & 2) * 2) << 1) as u8 & 0x1E,
            (MAHJONG, 1) => self.bit(0) << 1,
            (PARTY, 1) => { let v = self.serial[0] as u8 & 7; self.serial[0] = self.serial[0] >> 3 | 5 << 6; v << 2 }
            (TABLET, 1) => if !self.strobe { 0 } else if self.device_half == 0 { 4 } else if self.serial[0] & 0x40000 != 0 { 0 } else { 8 },
            (BARCODE, 1) => self.scanned() << 2,
            (BASIC | SUBOR, 1) => {
                let at = self.device_row as u32 * 8 + self.device_half as u32 * 4;
                if on & 4 == 0 { if self.device == SUBOR { 0x1E } else { 0 } } else { (!((self.keys >> at) as u8) << 1) & 0x1E }
            }
            _ => 0,
        };
        b | 0x40 | more
    }
    const fn bit(&mut self, i: usize) -> u8 { let b = self.serial[i] as u8 & 1; self.serial[i] = self.serial[i] >> 1 | 0x8000_0000; b }
}

#[test]
fn bar_codes_are_sent() {
    let prg: &'static [u8] = Box::leak(vec![0; 0x8000].into_boxed_slice());
    let mut n = Box::new(Nes::new(prg, &[], 157, 0));
    assert!(!n.swipe("4901234567890") && !n.swipe("49012345") && n.swipe("4901234567894"));
    let began = n.cyc;
    let sent: String = (0..160).map(|i| { n.cyc = began + i * 1000; if n.scanned() == 1 { '1' } else { '0' } }).collect();
    // Quiet zone, guard, then 9 as is and 0 turned (first digit 4: ABAABB).
    assert_eq!(&sent[..50], format!("{}010{}{}", "1".repeat(33), "1110100", "1011000"));
    assert!(sent[78..].starts_with("10101"));
}
