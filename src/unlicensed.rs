//! Boards of unlicensed cartridges: Sachen, TXC, NTDEC and others. `m5` holds their registers.
use crate::mapper::{HORIZONTAL, VERTICAL};
use crate::Nes;

const fn side(horizontal: bool) -> [u8; 4] { if horizontal { HORIZONTAL } else { VERTICAL } }

// Registers of the TXC protection chip.
const ACC: usize = 0;
const HIGH: usize = 1;
const NEXT: usize = 2;
const OUT: usize = 3;
const COUNT: usize = 4;
const Y: usize = 5;
const INVERT: usize = 6;

impl Nes {
    /// Boards with registers between $4020 and $5FFF.
    pub(crate) const fn expansion(&self) -> bool {
        matches!(self.mapper, crate::COPIER | 5 | 19 | 36 | 79 | 113 | 115 | 116 | 176 | 262 | 512 | 521 | 132 | 133 | 136..=139 | 141 | 143 | 145 | 147 | 150 | 172 | 173 | 178 | 189 | 216 | 240 | 243)
    }
    /// Those with registers between $6000 and $7FFF.
    pub(crate) const fn low_registers(mapper: u16) -> bool { matches!(mapper, 38 | 41 | 46 | 115 | 137..=139 | 141 | 145 | 150 | 189 | 193 | 243 | 246) }

    pub(crate) const fn unlicensed_reset(&mut self) {
        let end = self.prg.len() / 0x2000;
        match self.mapper {
            112 => { self.prg(2, 2, end - 2); self.nt = VERTICAL; }
            136 | 147 | 172 => self.m5[INVERT] = 1,
            156 => { self.prg(2, 2, end - 2); self.nt = [0; 4]; }
            178 => self.waixing178(),
            190 => { self.prg(2, 2, 0); self.nt = VERTICAL; }
            193 => self.prg(1, 3, end - 3),
            246 => self.prg(3, 1, 0xFF),
            15 | 62 | 225 | 228 => self.unlicensed_wr(0x8000, 0),
            _ => self.rare_reset(),
        }
    }

    pub(crate) const fn unlicensed_rd(&mut self, a: u16) -> u8 {
        let open = (a >> 8) as u8;
        match self.mapper {
            crate::COPIER => self.wram[0x8000 | (a & 0x1FFF) as usize],
            36 | 132 | 136 | 147 | 172 | 173 if a & 0x103 == 0x100 => {
                let mask = if matches!(self.mapper, 136 | 147 | 172) { 15 } else { 7 };
                let flip = if self.m5[INVERT] != 0 { 0xFF } else { 0 };
                let v = self.m5[ACC] & mask | (self.m5[HIGH] ^ flip) & !mask;
                self.m5[Y] = (flip == 0 || v & 0x10 != 0) as u8;
                self.txc_update();
                match self.mapper {
                    36 => open & 0xCF | v << 4 & 0x30,
                    136 => open & 0xC0 | v & 0x3F,
                    147 => v.rotate_left(2),
                    172 => open & 0xC0 | v.reverse_bits() >> 2,
                    _ => open & 0xF0 | v & 15,
                }
            }
            115 => self.m5[2],
            143 => !a as u8 & 0x3F | 0x40,
            150 | 243 if a & 0x101 == 0x101 => open & 0xF8 | self.m5[self.msel as usize],
            216 | 262 => 0,
            _ => open,
        }
    }

    const fn txc_wr(&mut self, a: u16, v: u8) {
        let chip = matches!(self.mapper, 136 | 147 | 172); // JV001
        let mask = if chip { 15 } else { 7 };
        let v = match self.mapper { 36 => v >> 4 & 3, 136 => v & 0x3F, 147 => v.rotate_right(2), 172 => v.reverse_bits() >> 2, _ => v & 15 };
        let r = &mut self.m5;
        if a >= 0x8000 {
            r[OUT] = r[ACC] & 15 | if chip { r[HIGH] & 0xF0 } else { (r[HIGH] & 8) << 1 };
            if !chip { r[Y] = (r[INVERT] == 0 || v & 0x10 != 0) as u8; }
        } else {
            match a & 0xE103 {
                0x4100 => r[ACC] = if r[COUNT] != 0 { r[ACC].wrapping_add(1) } else { (r[ACC] & !mask | r[NEXT] & mask) ^ if r[INVERT] != 0 { 0xFF } else { 0 } },
                0x4101 => r[INVERT] = v & 1,
                0x4102 => { r[NEXT] = v & mask; r[HIGH] = v & !mask; }
                0x4103 => r[COUNT] = v & 1,
                _ => {}
            }
        }
        if a >= 0x8000 || self.mapper != 172 { self.txc_update(); }
    }
    const fn txc_update(&mut self) {
        let o = self.m5[OUT] as usize;
        let y = self.m5[Y] as usize;
        match self.mapper {
            36 => { self.prg(0, 4, (o & 3) * 4); self.chr(0, 8, self.m5[7] as usize * 8); }
            132 => { self.prg(0, 4, (o >> 2 & 1) * 4); self.chr(0, 8, (o & 3) * 8); }
            147 => { self.prg(0, 4, (o >> 4 & 2 | o & 1) * 4); self.chr(0, 8, (o >> 1 & 15) * 8); }
            173 => if self.chr.len() > 0x2000 { self.chr(0, 8, (o & 1 | y << 1 | (o & 2) << 1) * 8); } else { self.chr_off = y == 0; },
            _ => {
                self.chr(0, 8, o * 8);
                if self.mapper == 172 { self.nt = side(self.m5[INVERT] == 0); }
            }
        }
    }

    pub(crate) const fn unlicensed_wr(&mut self, a: u16, v: u8) {
        let (b, at) = (v as usize, a as usize);
        match self.mapper {
            36 | 132 | 136 | 147 | 172 | 173 => {
                if self.mapper == 36 && a & 0xF200 == 0x4200 { self.m5[7] = v; }
                self.txc_wr(a, v);
            }
            137..=139 | 141 | 150 | 243 => match a & 0xC101 {
                0x4100 => self.msel = v & 7,
                0x4101 => { self.m5[self.msel as usize] = v & 7; if matches!(self.mapper, 150 | 243) { self.sachen_74ls374() } else { self.sachen_8259() } }
                _ => {}
            },
            133 => if a & 0x6100 == 0x4100 { self.prg(0, 4, (b >> 2 & 1) * 4); self.chr(0, 8, (b & 3) * 8); },
            145 => if a & 0x4100 == 0x4100 && a < 0x8000 { self.chr(0, 8, (b >> 7) * 8); },
            149 => self.chr(0, 8, (b >> 7) * 8),
            112 => {
                match a & 0xE001 {
                    0x8000 => self.msel = v & 7,
                    0xA000 => self.m5[self.msel as usize] = v,
                    0xC000 => self.m5[8] = v,
                    0xE000 => self.nt = side(v & 1 != 0),
                    _ => {}
                }
                let r = self.m5;
                self.prg(0, 1, r[0] as usize);
                self.prg(1, 1, r[1] as usize);
                self.chr(0, 2, r[2] as usize & !1);
                self.chr(2, 2, r[3] as usize & !1);
                let mut i = 4;
                while i < 8 { self.chr(i, 1, r[i] as usize | (r[8] as usize >> i & 1) << 8); i += 1; }
            }
            156 => match a {
                0xC000..=0xC00F => {
                    let slot = at & 3 | at >> 1 & 4;
                    self.m5[slot | at << 1 & 8] = v;
                    self.chr(slot, 1, self.m5[slot] as usize | (self.m5[slot | 8] as usize) << 8);
                }
                0xC010 => self.prg(0, 2, b * 2),
                0xC014 => self.nt = side(v & 1 != 0),
                _ => {}
            },
            177 => { self.prg(0, 4, b * 4); self.nt = side(v & 0x20 != 0); }
            178 => if a & 0xF800 == 0x4800 { self.m5[at & 3] = v; self.waixing178(); },
            38 => if a >= 0x7000 && a < 0x8000 { self.prg(0, 4, (b & 3) * 4); self.chr(0, 8, (b >> 2 & 3) * 8); },
            41 => {
                if a < 0x6800 { self.m5[0] = a as u8 & 0x3F; self.prg(0, 4, (at & 7) * 4); self.nt = side(a & 0x20 != 0); }
                else if a >= 0x8000 && self.m5[0] & 4 != 0 { self.m5[1] = v & 3; }
                self.chr(0, 8, (self.m5[0] as usize >> 1 & 12 | self.m5[1] as usize) * 8);
            }
            46 => {
                self.m5[(a >= 0x8000) as usize] = v;
                let (outer, inner) = (self.m5[0] as usize, self.m5[1] as usize);
                self.prg(0, 4, ((outer & 15) << 1 | inner & 1) * 4);
                self.chr(0, 8, ((outer & 0xF0) >> 1 | inner >> 4 & 7) * 8);
            }
            193 => match a & 3 {
                0 => self.chr(0, 4, b & !1),
                1 => self.chr(4, 2, b & !1),
                2 => self.chr(6, 2, b & !1),
                _ => self.prg(0, 1, b),
            },
            246 => {
                if a >= 0x6800 { if a < 0x8000 { self.wram[at & 0x1FFF] = v; } }
                else if a & 4 == 0 { self.prg(at & 3, 1, b); }
                else { self.chr((at & 3) * 2, 2, b * 2); }
            }
            190 => match a >> 13 {
                4 => self.prg(0, 2, (b & 7) * 2),
                6 => self.prg(0, 2, (b & 7 | 8) * 2),
                5 | 7 => self.chr((at & 3) * 2, 2, b * 2),
                _ => {}
            },
            216 => if a >= 0x8000 { self.prg(0, 4, (at & 1) * 4); self.chr(0, 8, (at >> 1 & 7) * 8); },
            240 => if a < 0x6000 { self.prg(0, 4, (b >> 4) * 4); self.chr(0, 8, (b & 15) * 8); },
            241 => self.prg(0, 4, b * 4),
            242 => { self.prg(0, 4, (at >> 3 & 15) * 4); self.nt = side(a & 2 != 0); }
            244 => {
                // The data lines of both ROMs are shuffled.
                const PRG: [u16; 4] = [0x3210, 0x0123, 0x3120, 0x0213];
                const CHR: [u32; 8] = [0x76543210, 0x75643120, 0x76325410, 0x73625140, 0x73516240, 0x75316420, 0x01234567, 0x01234567];
                if v & 8 != 0 { self.chr(0, 8, (CHR[b >> 4 & 7] >> (b & 7) * 4 & 7) as usize * 8); }
                else { self.prg(0, 4, (PRG[b >> 4 & 3] >> (b & 3) * 4 & 3) as usize * 4); }
            }
            // Several games in one cartridge: most of the setting comes from the address.
            62 => {
                self.pair((at >> 8 & 0x3F | at & 0x40) & 0x7F, a & 0x20 != 0);
                self.chr(0, 8, ((at & 0x1F) << 2 | b & 3) * 8);
                self.nt = side(a & 0x80 != 0);
            }
            225 => {
                let high = at >> 8 & 0x40;
                self.pair(at >> 6 & 0x3F | high, a & 0x1000 != 0);
                self.chr(0, 8, (at & 0x3F | high) * 8);
                self.nt = side(a & 0x2000 != 0);
            }
            228 => {
                // Three ROM chips, the last one answering for the missing third.
                let chip = if at >> 11 & 3 == 3 { 2 } else { at >> 11 & 3 };
                self.pair(at >> 6 & 0x1F | chip << 5, a & 0x20 != 0);
                self.chr(0, 8, ((at & 15) << 2 | b & 3) * 8);
                self.nt = side(a & 0x2000 != 0);
            }
            15 => {
                let (bank, half) = ((b & 0x3F) * 2, b >> 7);
                self.nt = side(v & 0x40 != 0);
                match a & 3 {
                    0 => { let mut i = 0; while i < 4 { self.prg(i, 1, bank + i ^ half); i += 1; } }
                    2 => { let mut i = 0; while i < 4 { self.prg(i, 1, bank | half); i += 1; } }
                    m => { self.prg(0, 2, bank); self.prg(2, 2, if m == 3 { bank } else { bank | 14 }); }
                }
            }
            _ => self.rare_wr(a, v),
        }
    }

    /// 32K, or the same 16K twice.
    const fn pair(&mut self, bank: usize, same: bool) {
        if same { self.prg(0, 2, bank * 2); self.prg(2, 2, bank * 2); } else { self.prg(0, 4, (bank & !1) * 2); }
    }

    const fn sachen_74ls374(&mut self) {
        let r = self.m5;
        let bank = if self.mapper == 150 { (r[4] & 1) << 2 | r[6] & 3 } else { r[2] & 1 | (r[4] & 1) << 1 | (r[6] & 3) << 2 };
        self.chr(0, 8, bank as usize * 8);
        self.prg(0, 4, (r[5] & 3) as usize * 4);
        self.nt = match r[7] >> 1 & 3 { 0 => [0, 0, 0, 1], 1 => HORIZONTAL, 2 => VERTICAL, _ => [0; 4] };
    }

    const fn sachen_8259(&mut self) {
        let r = self.m5;
        let (simple, small) = (r[7] & 1 != 0, self.mapper == 137);
        self.nt = if simple { side(small) } else { match r[7] >> 1 & 3 { 0 => side(small), 1 => side(!small), 2 => [0, 1, 1, 1], _ => [0; 4] } };
        self.prg(0, 4, r[5] as usize * 4);
        if self.chr.is_empty() { return; }
        let (shift, low) = match self.mapper { 141 => (1, [0, 1, 0, 1]), 139 => (2, [0, 1, 2, 3]), _ => (0, [0; 4]) };
        let mut i = 0;
        while i < 4 {
            let bank = r[if simple { 0 } else { i }] as usize;
            if small {
                let high = match i { 1 => (r[4] & 1) << 4, 2 => (r[4] & 2) << 3, 3 => (r[4] & 4) << 2 | (r[6] & 1) << 3, _ => 0 };
                self.chr(i, 1, bank | high as usize);
                self.chr(4 + i, 1, self.chr.len() / 0x400 - 4 + i);
            } else {
                self.chr(i * 2, 2, (((r[4] as usize) << 3 | bank) << shift | low[i]) * 2);
            }
            i += 1;
        }
    }

    const fn waixing178(&mut self) {
        let r = self.m5;
        let bank = (r[2] as usize) << 3 | r[1] as usize & 7;
        match r[0] & 6 {
            0 => self.prg(0, 4, (bank & !1) * 2),
            4 => self.pair(bank, true),
            m => { self.prg(0, 2, bank * 2); self.prg(2, 2, (bank | if m == 6 { 6 } else { 7 }) * 2); }
        }
        self.wmap = (r[3] as usize & 3) * 0x2000;
        self.nt = side(r[0] & 1 != 0);
    }
}
