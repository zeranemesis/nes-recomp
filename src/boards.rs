//! Less common cartridge boards: MMC2/4/5, Konami VRC, Sunsoft FME-7, Taito and simple latches.
//! shortcut: their extra sound channels are not emulated, add them if those soundtracks matter.
use crate::mapper::{HORIZONTAL, VERTICAL};
use crate::Nes;

const fn mirror(v: u8) -> [u8; 4] { match v & 3 { 0 => VERTICAL, 1 => HORIZONTAL, 2 => [0; 4], _ => [1; 4] } }

impl Nes {
    pub(crate) const fn board_reset(&mut self) {
        let end = self.prg.len() / 0x2000;
        match self.mapper {
            5 => { self.m5[0] = 3; self.m5[0x17] = 0xFF; self.mmc5_banks(); }
            9 => self.prg(1, 3, end - 3),
            10 | 21..=26 | 33 | 70 | 152 => self.prg(2, 2, end - 2),
            69 | 75 => self.prg(3, 1, end - 1),
            _ => {}
        }
    }

    pub(crate) const fn board_wr(&mut self, a: u16, v: u8) {
        let b = v as usize;
        match self.mapper {
            5 => self.mmc5_wr(a, v),
            9 | 10 => match a >> 12 {
                0xA => if self.mapper == 9 { self.prg(0, 1, b & 15) } else { self.prg(0, 2, (b & 15) * 2) },
                r @ 0xB..=0xE => { self.mr[(r - 0xB) as usize] = v & 31; self.mmc2_chr(); }
                0xF => self.nt = mirror(v & 1),
                _ => {}
            },
            21..=23 | 25 => self.vrc4(a, v),
            24 | 26 => {
                let r = if self.mapper == 26 { a >> 1 & 1 | (a & 1) << 1 } else { a & 3 } as u8;
                match (a >> 12, r) {
                    (8, _) => self.prg(0, 2, (b & 15) * 2),
                    (0xB, 3) => self.nt = mirror(v >> 2),
                    (0xC, _) => self.prg(2, 1, b & 31),
                    (0xD, _) => self.chr(r as usize, 1, b),
                    (0xE, _) => self.chr(4 + r as usize, 1, b),
                    (0xF, 0) => self.irq_latch = v,
                    (0xF, 1) => self.vrc_irq(v),
                    (0xF, 2) => self.vrc_ack(),
                    _ => {}
                }
            }
            33 => match a & 0xE003 {
                0x8000 => { self.prg(0, 1, b & 0x3F); self.nt = mirror(v >> 6 & 1); }
                0x8001 => self.prg(1, 1, b & 0x3F),
                0x8002 => self.chr(0, 2, b * 2),
                0x8003 => self.chr(2, 2, b * 2),
                0xA000..=0xA003 => self.chr(4 + (a & 3) as usize, 1, b),
                _ => {}
            },
            69 => if a < 0xA000 { self.msel = v & 15 } else if a < 0xC000 { self.fme7(v) },
            70 | 152 => {
                self.prg(0, 2, (b >> 4 & 7) * 2);
                self.chr(0, 8, (b & 15) * 8);
                if self.mapper == 152 { self.nt = [v >> 7; 4]; }
            }
            75 => {
                match a >> 12 {
                    8 => self.prg(0, 1, b & 15),
                    9 => { self.nt = mirror(v & 1); self.mr[2] = v; }
                    0xA => self.prg(1, 1, b & 15),
                    0xC => self.prg(2, 1, b & 15),
                    0xE => self.mr[0] = v & 15,
                    0xF => self.mr[1] = v & 15,
                    _ => {}
                }
                self.chr(0, 4, (self.mr[0] | (self.mr[2] & 2) << 3) as usize * 4);
                self.chr(4, 4, (self.mr[1] | (self.mr[2] & 4) << 2) as usize * 4);
            }
            79 | 113 => if a & 0xE100 == 0x4100 {
                self.prg(0, 4, (b >> 3 & 7) * 4);
                self.chr(0, 8, (b & 7 | b >> 3 & 8) * 8);
                if self.mapper == 113 { self.nt = if v & 0x80 != 0 { VERTICAL } else { HORIZONTAL }; }
            },
            87 => if a < 0x8000 { self.chr(0, 8, ((b & 1) << 1 | b >> 1 & 1) * 8) },
            140 => if a < 0x8000 { self.prg(0, 4, (b >> 4 & 3) * 4); self.chr(0, 8, (b & 15) * 8); },
            180 => self.prg(2, 2, (b & 7) * 2),
            _ => {}
        }
    }

    // MMC2/MMC4: drawing tiles $FD and $FE switches the pattern bank of their half.
    const fn mmc2_chr(&mut self) {
        self.chr(0, 4, self.mr[(self.msel & 1) as usize] as usize * 4);
        self.chr(4, 4, self.mr[2 + (self.msel >> 1 & 1) as usize] as usize * 4);
    }
    pub(crate) const fn mmc2_latch(&mut self, t: u16) {
        let bit = 1 << (t >> 12 & 1);
        let sel = match t & 0xFF0 { 0xFD0 => self.msel & !bit, 0xFE0 => self.msel | bit, _ => return };
        if sel != self.msel { self.msel = sel; self.mmc2_chr(); }
    }

    /// VRC2 and VRC4: the same chip wired to different address lines.
    const fn vrc4(&mut self, a: u16, v: u8) {
        let (lo, hi) = match self.mapper {
            21 => (a >> 1 | a >> 6, a >> 2 | a >> 7),
            23 => (a | a >> 2, a >> 1 | a >> 3),
            _ => (a >> 1 | a >> 3, a | a >> 2),
        };
        let (lo, hi) = (lo as usize & 1, hi as usize & 1);
        let end = self.prg.len() / 0x2000;
        match a >> 12 {
            8 | 0xA => {
                self.mr[(a >> 13 & 1) as usize] = v & 31;
                self.vrc4_prg(end);
            }
            9 if hi == 0 => self.nt = mirror(if self.mapper == 22 { v & 1 } else { v }),
            9 => { self.msel = v >> 1 & 1; self.vrc4_prg(end); }
            r @ 0xB..=0xE => {
                let i = (r as usize - 0xB) * 2 + hi;
                let old = self.wide_regs[i];
                self.wide_regs[i] = if lo == 0 { old & 0x1F0 | v as u16 & 15 } else { old & 15 | (v as u16 & 31) << 4 };
                self.chr(i, 1, self.wide_regs[i] as usize >> (self.mapper == 22) as u32);
            }
            0xF => match hi << 1 | lo {
                0 => self.irq_latch = self.irq_latch & 0xF0 | v & 15,
                1 => self.irq_latch = self.irq_latch & 15 | v << 4,
                2 => self.vrc_irq(v),
                _ => self.vrc_ack(),
            },
            _ => {}
        }
    }
    const fn vrc4_prg(&mut self, end: usize) {
        let swap = if self.msel & 1 != 0 { 2 } else { 0 };
        self.prg(swap, 1, self.mr[0] as usize);
        self.prg(1, 1, self.mr[1] as usize);
        self.prg(2 - swap, 1, end - 2);
    }

    /// Counts up from the latch, once per cycle or once per 113.67 cycles, and fires on overflow.
    const fn vrc_irq(&mut self, v: u8) {
        self.irq &= !8;
        self.msel = self.msel & 1 | v << 4;
        let n = 256 - self.irq_latch as u64;
        self.timer_every = if v & 4 != 0 { n } else { (n * 341).div_ceil(3) };
        self.timer_at = if v & 2 != 0 { self.cyc + self.timer_every } else { u64::MAX };
        self.set_next();
    }
    const fn vrc_ack(&mut self) {
        self.irq &= !8;
        let on = self.msel & 0x10 != 0;
        if !on { self.timer_at = u64::MAX; } else if self.timer_at == u64::MAX { self.timer_at = self.cyc + self.timer_every; }
        self.set_next();
    }

    /// Sunsoft FME-7 command. shortcut: $6000 always shows RAM, map ROM there if a game needs it.
    const fn fme7(&mut self, v: u8) {
        let b = v as usize;
        match self.msel {
            r @ 0..=7 => self.chr(r as usize, 1, b),
            r @ 9..=11 => self.prg(r as usize - 9, 1, b & 0x3F),
            12 => self.nt = mirror(v),
            13..=15 => {
                // `wide_regs[0]` holds the counter as it was at clock `mlast`.
                if self.mr[0] & 0x80 != 0 { self.wide_regs[0] = self.wide_regs[0].wrapping_sub((self.cyc - self.fme7_from()) as u16); }
                match self.msel {
                    13 => { self.mr[0] = v; self.irq &= !8; }
                    14 => self.wide_regs[0] = self.wide_regs[0] & 0xFF00 | v as u16,
                    _ => self.wide_regs[0] = self.wide_regs[0] & 0xFF | (v as u16) << 8,
                }
                self.set_fme7_from(self.cyc);
                self.timer_every = 0x10000;
                self.timer_at = if self.mr[0] & 0x81 == 0x81 { self.cyc + self.wide_regs[0] as u64 + 1 } else { u64::MAX };
                self.set_next();
            }
            _ => {}
        }
    }
    const fn fme7_from(&self) -> u64 { self.mlast }
    const fn set_fme7_from(&mut self, c: u64) { self.mlast = c; }

    // MMC5. Registers $5100-$513F are kept as written in `m5`.
    // shortcut: no vertical split and a single 8K of RAM, extend if a game needs more.
    const fn mmc5_wr(&mut self, a: u16, v: u8) {
        match a {
            0x5100..=0x5130 => {
                self.m5[(a & 0x3F) as usize] = v;
                match a {
                    0x5105 => self.nt = [v & 3, v >> 2 & 3, v >> 4 & 3, v >> 6],
                    0x5106 | 0x5107 => {
                        // Fill mode is an ordinary page holding one tile and one colour.
                        self.cells_stale = true;
                        let (tile, color) = (self.m5[6], (self.m5[7] & 3) * 0x55);
                        let mut i = 0;
                        while i < 0x400 { self.vram[0xC00 + i] = if i < 0x3C0 { tile } else { color }; i += 1; }
                    }
                    _ => self.mmc5_banks(),
                }
            }
            0x5203 => { self.m5_line = v; self.set_limit(); }
            0x5204 => {
                self.irq_en = v & 0x80 != 0;
                // The MMC3 fields must not look like a pending scanline.
                self.irq_cnt = 2;
                if self.irq_en && self.m5_status & 0x80 != 0 { self.irq |= 1; } else { self.irq &= !1; }
                self.set_limit();
            }
            0x5205 | 0x5206 => self.m5_mul[(a - 0x5205) as usize] = v,
            0x5C00..=0x5FFF => if self.m5[4] & 3 != 3 { self.vram[0x800 | (a & 0x3FF) as usize] = v; self.cells_stale = true; },
            _ => {}
        }
    }
    pub(crate) const fn mmc5_rd(&mut self, a: u16) -> u8 {
        self.sync();
        let product = self.m5_mul[0] as u16 * self.m5_mul[1] as u16;
        match a {
            0x5204 => { let s = self.m5_status; self.m5_status &= 0x7F; self.irq &= !1; s }
            0x5205 => product as u8,
            0x5206 => (product >> 8) as u8,
            0x5C00..=0x5FFF => self.vram[0x800 | (a & 0x3FF) as usize],
            _ => 0,
        }
    }
    /// End of visible line `y`: the chip compares the number of the line about to start.
    pub(crate) const fn mmc5_line(&mut self, y: u8) {
        if self.mapper != 5 { return; }
        self.m5_status = if y == 239 { 0 } else { self.m5_status | 0x40 };
        if y < 239 && y + 1 == self.m5_line {
            self.m5_status |= 0x80;
            if self.irq_en { self.irq |= 1; }
        }
    }
    const fn mmc5_banks(&mut self) {
        let m = self.m5;
        match m[0] & 3 {
            0 => self.prg(0, 4, (m[0x17] & 0x7C) as usize),
            1 => { self.prg(0, 2, (m[0x15] & 0x7E) as usize); self.prg(2, 2, (m[0x17] & 0x7E) as usize); }
            2 => { self.prg(0, 2, (m[0x15] & 0x7E) as usize); self.prg(2, 1, (m[0x16] & 0x7F) as usize); self.prg(3, 1, (m[0x17] & 0x7F) as usize); }
            _ => { let mut i = 0; while i < 4 { self.prg(i, 1, (m[0x14 + i] & 0x7F) as usize); i += 1; } }
        }
        let size = 8 >> (m[1] & 3);
        let high = (m[0x30] as usize & 3) << 8;
        let mut i = 0;
        // Background set first: `chr` works on `chr_map`, which ends up holding the sprite set.
        while i < 8 { let r = i | (size - 1); self.chr(i, 1, (high | m[0x28 + (r & 3)] as usize) * size + i % size); i += 1; }
        self.chr_b = self.chr_map;
        i = 0;
        while i < 8 { let r = i | (size - 1); self.chr(i, 1, (high | m[0x20 + r] as usize) * size + i % size); i += 1; }
    }
}
