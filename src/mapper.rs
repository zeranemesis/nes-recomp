use crate::Nes;

pub(crate) const HORIZONTAL: [u8; 4] = [0, 0, 1, 1];
pub(crate) const VERTICAL: [u8; 4] = [0, 1, 0, 1];

impl Nes {
    /// Maps `n` consecutive 8K PRG slots.
    pub(crate) const fn prg(&mut self, slot: usize, n: usize, bank: usize) {
        let mut i = 0;
        while i < n { self.prg_map[slot + i] = (bank + i) * 0x2000 % self.prg.len(); i += 1; }
    }
    /// Maps `n` consecutive 1K CHR slots.
    pub(crate) const fn chr(&mut self, slot: usize, n: usize, bank: usize) {
        let len = self.chr_len();
        let mut i = 0;
        while i < n { self.chr_map[slot + i] = (bank + i) * 0x400 % len; i += 1; }
    }

    pub(crate) const fn mapper_reset(&mut self, vertical: bool) {
        self.nt = if self.four { [0, 1, 2, 3] } else if vertical { VERTICAL } else { HORIZONTAL };
        self.chr(0, 8, 0);
        self.prg(0, 4, 0);
        match self.mapper {
            1 => { self.mr[0] = 0x0C; self.mmc1(); }
            2 | 71 | 94 => self.prg(2, 2, self.prg.len() / 0x2000 - 2),
            4 | 118 | 206 => { self.mr[7] = 1; self.mmc3(); }
            _ => self.board_reset(),
        }
    }

    // shortcut: bus conflicts are not emulated, add them if a mapper 2/3 game misbehaves.
    #[inline(never)]
    pub(crate) const fn mapper_wr(&mut self, a: u16, v: u8) {
        self.sync();
        self.dmc_before_switch();
        let b = v as usize;
        match self.mapper {
            1 => {
                // MMC1 ignores the second write of a read-modify-write instruction.
                if self.mlast == self.cyc { return; }
                self.mlast = self.cyc;
                if v & 0x80 != 0 {
                    self.mshift = 0x10;
                    self.mr[0] |= 0x0C;
                } else {
                    let full = self.mshift & 1 != 0;
                    self.mshift = self.mshift >> 1 | (v & 1) << 4;
                    if !full { return; }
                    self.mr[(a >> 13 & 3) as usize] = self.mshift;
                    self.mshift = 0x10;
                }
                self.mmc1();
            }
            2 => self.prg(0, 2, b * 2),
            3 => self.chr(0, 8, b * 8),
            4 | 118 => match a & 0xE001 {
                0x8000 => { self.msel = v; self.mmc3(); }
                0x8001 => { self.mr[(self.msel & 7) as usize] = v; self.mmc3(); }
                0xA000 => if !self.four && self.mapper == 4 { self.nt = if v & 1 != 0 { HORIZONTAL } else { VERTICAL } },
                0xC000 => self.irq_latch = v,
                0xC001 => { self.irq_reload = true; self.set_limit(); }
                0xE000 => { self.irq_en = false; self.irq &= !1; }
                0xE001 => { self.irq_en = true; self.set_limit(); }
                _ => {}
            },
            206 => match a & 0xE001 {
                0x8000 => self.msel = v & 7,
                0x8001 => { self.mr[(self.msel & 7) as usize] = v; self.mmc3(); }
                _ => {}
            },
            34 => self.prg(0, 4, b * 4),
            71 => if a >= 0xC000 { self.prg(0, 2, b * 2) } else if a & 0xF000 == 0x9000 { self.nt = [v >> 4 & 1; 4] },
            94 => self.prg(0, 2, (b >> 2 & 7) * 2),
            7 => { self.prg(0, 4, (b & 7) * 4); self.nt = [v >> 4 & 1; 4]; }
            11 => { self.prg(0, 4, (b & 3) * 4); self.chr(0, 8, (b >> 4) * 8); }
            66 => { self.prg(0, 4, (b >> 4 & 3) * 4); self.chr(0, 8, (b & 3) * 8); }
            _ => self.board_wr(a, v),
        }
    }

    const fn mmc1(&mut self) {
        let [ctrl, c0, c1, p, ..] = self.mr;
        self.nt = match ctrl & 3 { 0 => [0; 4], 1 => [1; 4], 2 => VERTICAL, _ => HORIZONTAL };
        // 512K boards take the upper PRG bit from the CHR register.
        let outer = if self.prg.len() > 0x40000 { (c0 & 0x10) as usize } else { 0 };
        let bank = outer | (p & 0x0F) as usize;
        let last = if outer != 0 || self.prg.len() > 0x40000 { outer | 15 } else { self.prg.len() / 0x4000 - 1 };
        match ctrl >> 2 & 3 {
            2 => { self.prg(0, 2, outer * 2); self.prg(2, 2, bank * 2); }
            3 => { self.prg(0, 2, bank * 2); self.prg(2, 2, last * 2); }
            _ => self.prg(0, 4, (bank & !1) * 2),
        }
        if ctrl & 0x10 != 0 { self.chr(0, 4, c0 as usize * 4); self.chr(4, 4, c1 as usize * 4); }
        else { self.chr(0, 8, (c0 & !1) as usize * 4); }
    }

    const fn mmc3(&mut self) {
        let r = self.mr;
        let end = self.prg.len() / 0x2000;
        let swap = if self.msel & 0x40 != 0 { 2 } else { 0 };
        self.prg(swap, 1, (r[6] & 0x3F) as usize);
        self.prg(1, 1, (r[7] & 0x3F) as usize);
        self.prg(2 - swap, 1, end - 2);
        self.prg(3, 1, end - 1);
        let flip = if self.msel & 0x80 != 0 { 4 } else { 0 };
        self.chr(flip, 2, (r[0] & !1) as usize);
        self.chr(flip + 2, 2, (r[1] & !1) as usize);
        let mut i = 0;
        while i < 4 { self.chr((4 - flip) + i, 1, r[2 + i] as usize); i += 1; }
        // TxSROM: the top CHR bit picks the nametable.
        if self.mapper == 118 {
            self.nt = if flip == 0 { [r[0] >> 7, r[0] >> 7, r[1] >> 7, r[1] >> 7] } else { [r[2] >> 7, r[3] >> 7, r[4] >> 7, r[5] >> 7] };
        }
    }

    /// A drawn line raises PPU address line 12 once, unless every tile comes from the same table.
    pub(crate) const fn mapper_line(&mut self) {
        if self.ctrl & 0x20 != 0 || (self.ctrl >> 4 ^ self.ctrl >> 3) & 1 != 0 { self.mmc3_clock(); }
        self.a12 = false;
    }
    /// Games may also toggle that line by hand through $2006 and $2007.
    pub(crate) const fn mapper_a12(&mut self) {
        let high = self.va & 0x1000 != 0;
        if high && !self.a12 { self.mmc3_clock(); }
        self.a12 = high;
    }
    const fn mmc3_clock(&mut self) {
        if !matches!(self.mapper, 4 | 118) { return; }
        if self.irq_cnt == 0 || self.irq_reload { self.irq_cnt = self.irq_latch; self.irq_reload = false; }
        else { self.irq_cnt -= 1; }
        if self.irq_cnt == 0 && self.irq_en { self.irq |= 1; }
    }
}
