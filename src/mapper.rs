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
            105 | 155 => { self.mr[0] = 0x0C; self.mr[1] = 0x10; self.mmc1(); }
            4 | 37 | 47 | 76 | 88 | 95 | 115 | 118 | 119 | 154 | 189 | 192 | 206 | 250 | 262 | 268 | 512 | 516 => { self.mr[7] = 1; self.mmc3(); }
            _ => self.board_reset(),
        }
    }

    #[inline(never)]
    pub(crate) const fn mapper_wr(&mut self, a: u16, v: u8) {
        self.sync();
        self.dmc_before_switch();
        self.cells_stale = true; // pattern banks may change
        // These boards leave the ROM active during writes: both values meet on the bus.
        let v = if self.sub == 2 && matches!(self.mapper, 2 | 3 | 7) || matches!(self.mapper, 96 | 188) { v & self.rd(a) } else if self.mapper == 144 { v | self.rd(a) & 1 } else { v };
        // This one wires the MMC3 to the address lines only.
        let (a, v) = if self.mapper == 250 { (a & 0xE000 | a >> 10 & 1, a as u8) } else { (a, v) };
        let b = v as usize;
        match self.mapper {
            1 | 105 | 155 => {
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
            37 | 47 if a < 0x8000 => { self.m5[0] = v & 7; self.mmc3(); }
            115 if a < 0x8000 => { self.m5[if a == 0x5080 { 2 } else { a as usize & 1 }] = v; self.mmc3(); }
            189 if a < 0x8000 => { self.m5[0] = v; self.mmc3(); }
            262 | 512 if a < 0x8000 => { if a & 0x100 != 0 { self.m5[0] = v; self.mmc3(); } }
            268 if a < 0x8000 => {
                self.wram[(a & 0x1FFF) as usize] = v;
                let i = (a & 7) as usize;
                let r = self.m5[2];
                let v = if i != 2 { v } else { (if r & 0x80 != 0 { v & 15 | r & 0xF0 } else { v }) & (!r >> 3 & 14 | 0xF1) };
                if i < 6 && (self.m5[3] & 0x80 == 0 || i == 2) { self.m5[i] = v; self.mmc3(); }
            }
            116 if a < 0x8000 || self.m5[0] & 3 != 1 => self.board_wr(a, v),
            176 if a < 0xC000 => self.board_wr(a, v),
            4 | 37 | 47 | 115 | 116 | 118 | 119 | 176 | 189 | 192 | 250 | 262 | 268 | 512 | 516 => { if self.mapper == 516 && a & 0x10 != 0 { self.m5[0] = a as u8 & 15; self.mmc3(); } match a & 0xE001 {
                0x8000 => { self.msel = v; self.mmc3(); }
                0x8001 => { self.mr[(self.msel & 7) as usize] = v; self.mmc3(); }
                0xA000 => if self.mapper == 116 { self.m5[1] = v; self.nt = if v & 1 != 0 { HORIZONTAL } else { VERTICAL }; }
                    else if self.mapper == 512 && self.m5[0] == 1 {} else if !self.four && self.mapper != 118 { self.nt = if v & 1 != 0 { HORIZONTAL } else { VERTICAL } },
                0xC000 => self.irq_latch = v,
                0xC001 => { self.irq_reload = true; self.set_limit(); }
                0xE000 => { self.irq_en = false; self.irq &= !9; self.timer_at = u64::MAX; self.set_next(); }
                0xE001 => { self.irq_en = true; self.set_limit(); }
                _ => {}
            } },
            76 | 88 | 95 | 154 | 206 => {
                match a & 0xE001 {
                    0x8000 => self.msel = v & 7,
                    0x8001 => { self.mr[(self.msel & 7) as usize] = v; self.mmc3(); }
                    _ => {}
                }
                if self.mapper == 154 { self.nt = [v >> 6 & 1; 4]; }
            }
            // Two unrelated boards share this number: NINA-001 has its registers at the end of its RAM.
            34 if a < 0x8000 => {
                self.wram[(a & 0x1FFF) as usize] = v;
                if self.chr_len() > 0x2000 || self.sub == 1 {
                    match a { 0x7FFD => self.prg(0, 4, b * 4), 0x7FFE => self.chr(0, 4, b * 4), 0x7FFF => self.chr(4, 4, b * 4), _ => {} }
                }
            }
            34 => self.prg(0, 4, b * 4),
            71 => if a >= 0xC000 { self.prg(0, 2, b * 2) } else if a & 0xF000 == 0x9000 && self.sub == 1 { self.nt = [v >> 4 & 1; 4] },
            94 => self.prg(0, 2, (b >> 2 & 7) * 2),
            7 => { self.prg(0, 4, (b & 7) * 4); self.nt = [v >> 4 & 1; 4]; }
            11 | 144 => { self.prg(0, 4, (b & 3) * 4); self.chr(0, 8, (b >> 4) * 8); }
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
        // Boards with 16K or 32K of RAM bank it with the same register.
        let ram = match self.ram_len { 0x8000 => c0 >> 2 & 3, 0x4000 if self.chr.len() > 0x2000 => c0 >> 4 & 1, 0x4000 => c0 >> 3 & 1, _ => 0 };
        self.wmap = if self.ram_len == 0 { crate::WRAM } else { ram as usize * 0x2000 };
        let last = if outer != 0 || self.prg.len() > 0x40000 { outer | 15 } else { self.prg.len() / 0x4000 - 1 };
        match ctrl >> 2 & 3 {
            2 => { self.prg(0, 2, outer * 2); self.prg(2, 2, bank * 2); }
            3 => { self.prg(0, 2, bank * 2); self.prg(2, 2, last * 2); }
            _ => self.prg(0, 4, (bank & !1) * 2),
        }
        if self.mapper == 105 { return self.championship(); }
        if self.sub == 5 { self.prg(0, 4, 0); }
        if ctrl & 0x10 != 0 { self.chr(0, 4, c0 as usize * 4); self.chr(4, 4, c1 as usize * 4); }
        else { self.chr(0, 8, (c0 & !1) as usize * 4); }
    }

    /// Nintendo World Championships: the menu, then three games against the clock.
    const fn championship(&mut self) {
        let [ctrl, c0, _, p, ..] = self.mr;
        let run = c0 & 0x10 == 0;
        // `m5[0]`: the bit of the clock went down, then up again: the banks may move. `m5[1]`: clock running.
        if self.m5[0] == if run { 0 } else { 1 } { self.m5[0] += 1; }
        if !run { self.irq &= !8; self.timer_at = u64::MAX; }
        else if self.m5[1] == 0 { self.timer_at = self.cyc + 0x2800_0000; } // 6 min 15 s, the switches of the contest
        self.m5[1] = run as u8;
        self.timer_every = 0;
        self.set_next();
        self.chr(0, 8, 0);
        let bank = (p as usize & 7 | 8) * 2;
        if self.m5[0] < 2 { self.prg(0, 4, 0); }
        else if c0 & 8 == 0 { self.prg(0, 4, (c0 as usize & 6) * 2); }
        else {
            match ctrl >> 2 & 3 {
                2 => { self.prg(0, 2, 16); self.prg(2, 2, bank); }
                3 => { self.prg(0, 2, bank); self.prg(2, 2, 30); }
                _ => self.prg(0, 4, bank & !3),
            }
        }
    }

    pub(crate) const fn mmc3(&mut self) {
        let mut r = self.mr;
        let swap = if self.msel & 0x40 != 0 { 2 } else { 0 };
        // Several games in one cartridge: `m5[0]` picks a part of the ROM.
        let (keep, base, chr_keep, chr_base) = match (self.mapper, self.m5[0]) {
            (37, 0..=2) => (7, 0, 0x7F, 0), (37, 3) => (7, 8, 0x7F, 0), (37, 7) => (7, 0x20, 0x7F, 0x80), (37, _) => (15, 0x10, 0x7F, 0x80),
            (47, b) => (15, (b as usize & 1) << 4, 0x7F, (b as usize & 1) << 7),
            (516, b) => (15, (b as usize & 3) << 4, 0x7F, (b as usize & 12) << 5),
            (116, b) => (0xFFFF, 0, 0xFF, (b as usize & 4) << 6),
            (115, _) => (0xFFFF, 0, 0xFF, (self.m5[1] as usize & 1) << 8),
            _ => (0xFFFF, 0, 0xFF, 0),
        };
        let end = if keep == 0xFFFF { self.prg.len() / 0x2000 } else { 0x40 };
        let banks = [(swap, (r[6] & 0x3F) as usize), (1, (r[7] & 0x3F) as usize), (2 - swap, end - 2), (3, end - 1)];
        let mut i = 0;
        while i < 4 { self.prg(banks[i].0, 1, banks[i].1 & keep | base); i += 1; }
        if self.mapper == 268 { return self.coolboy(banks); }
        let outer = self.m5[0] as usize;
        if self.mapper == 189 { self.prg(0, 4, ((outer | outer >> 4) & 7) * 4); }
        if self.mapper == 115 && outer & 0x80 != 0 {
            if outer & 0x20 != 0 { self.prg(0, 4, (outer & 14) * 2); } else { self.prg(0, 2, (outer & 15) * 2); self.prg(2, 2, (outer & 15) * 2); }
        }
        if self.mapper == 76 {
            i = 0;
            while i < 4 { self.chr(i * 2, 2, r[2 + i] as usize * 2); i += 1; }
            return;
        }
        if matches!(self.mapper, 88 | 154) {
            i = 0;
            while i < 6 { r[i] = if i < 2 { r[i] & 0x3F } else { r[i] | 0x40 }; i += 1; }
        }
        let flip = if self.msel & 0x80 != 0 { 4 } else { 0 };
        i = 0;
        while i < 8 {
            let bank = if i < 4 { r[i / 2] as usize & !1 | i & 1 } else { r[i - 2] as usize };
            // TQROM: bit 6 selects RAM.
            if self.mapper == 119 && bank & 0x40 != 0 || self.mapper == 192 && bank & !3 == 8 { self.chr_map[i ^ flip] = self.chr.len() + (bank & 7) * 0x400; }
            else if self.mapper == 262 && outer & 0x40 != 0 || self.mapper == 512 && outer & 2 != 0 { self.chr_map[i] = self.chr.len() + if outer & 2 != 0 { i & 3 } else { i } * 0x400; }
            else if self.mapper == 262 { self.chr(i ^ flip, 1, bank | (outer >> [3, 2, 0, 1][(i ^ flip) / 2] & 1) << 8); }
            else { self.chr(i ^ flip, 1, bank & chr_keep | chr_base); }
            i += 1;
        }
        // Four more nametables on the cartridge.
        if self.mapper == 512 && outer == 1 { self.nt = [4, 5, 6, 7]; } else if self.mapper == 512 && self.nt[3] == 7 { self.nt = VERTICAL; }
        if self.mapper == 95 { self.nt = [r[0] >> 5 & 1, r[0] >> 5 & 1, r[1] >> 5 & 1, r[1] >> 5 & 1]; }
        // TxSROM: the top CHR bit picks the nametable.
        if self.mapper == 118 {
            self.nt = if flip == 0 { [r[0] >> 7, r[0] >> 7, r[1] >> 7, r[1] >> 7] } else { [r[2] >> 7, r[3] >> 7, r[4] >> 7, r[5] >> 7] };
        }
    }

    /// Coolboy: an MMC3 whose bank numbers are cut and completed by four registers.
    const fn coolboy(&mut self, banks: [(usize, usize); 4]) {
        let r = [self.m5[0] as usize, self.m5[1] as usize, self.m5[2] as usize, self.m5[3] as usize];
        let plain = r[3] & 0x10 != 0;
        let keep = if plain { 0 } else { 15 } | if r[0] & 0x40 != 0 { 0 } else { 0x10 } | if r[1] & 0x80 != 0 { 0 } else { 0x20 } | r[1] & 0x40 | (r[1] & 0x20) << 2;
        let own = if !plain { 0 } else if r[1] & 2 != 0 { 3 } else { 1 };
        let base = (r[3] & 14 | r[0] << 4 & 0x70 | r[1] << 3 & 0x80 | r[1] << 6 & 0x300 | r[0] << 6 & 0xC00) & !(keep | own);
        let mut i = 0;
        while i < 4 { let (slot, bank) = banks[i]; self.prg(slot, 1, if i > 1 { bank | 0xC0 } else { bank } & keep | base | slot & own); i += 1; }
        let (keep, own) = if plain { (0, 7) } else if r[0] & 0x80 != 0 { (0x7F, 0) } else { (0xFF, 0) };
        let base = (r[0] << 9 & 0xC00 | r[0] << 4 & 0x380 | r[2] << 3 & 0x78) & !(keep | own);
        let flip = if self.msel & 0x80 != 0 { 4 } else { 0 };
        i = 0;
        while i < 8 {
            let bank = if i < 4 { self.mr[i / 2] as usize & !1 | i & 1 } else { self.mr[i - 2] as usize };
            let slot = i ^ flip;
            self.chr(slot, 1, bank & keep | base | slot & own);
            i += 1;
        }
    }

    /// A drawn line raises PPU address line 12 once, unless every tile comes from the same table.
    pub(crate) const fn mapper_line(&mut self) {
        // From dot 257 to the first sprite fetch (dot 260) or to that of the next line's background (dot 324), 3 dots late.
        if self.ctrl & 0x20 != 0 || (self.ctrl >> 4 ^ self.ctrl >> 3) & 1 != 0 { self.mmc3_clock(if self.ctrl & 0x30 == 0x10 { 70 } else { 6 }); }
        self.a12 = false;
    }
    /// The address line rests low during vblank: tiles in the upper table raise it once more as the picture starts.
    pub(crate) const fn mapper_start(&mut self) { if self.ctrl & 0x30 == 0x10 { self.mmc3_clock(6); } }
    /// Games may also toggle that line by hand through $2006 and $2007.
    pub(crate) const fn mapper_a12(&mut self) {
        if self.mapper == 96 {
            let names = self.va & 0x3000 == 0x2000;
            if names && !self.a12 { self.oeka_quarter((self.va >> 8) as u8); }
            self.a12 = names;
            return;
        }
        let high = self.va & 0x1000 != 0;
        if high && !self.a12 { self.mmc3_clock(0); }
        self.a12 = high;
    }
    /// `dots`: delay of the interrupt after the current PPU event, 0 for now.
    const fn mmc3_clock(&mut self, dots: u64) {
        if !matches!(self.mapper, 4 | 37 | 47 | 48 | 64 | 115 | 116 | 118 | 119 | 158 | 176 | 189 | 192 | 250 | 262 | 268 | 512 | 516) || self.mapper == 116 && self.m5[0] & 3 != 1 { return; }
        let tengen = matches!(self.mapper, 64 | 158);
        if tengen && (self.msel & 0x10 != 0 || dots == 0) { return; }
        if tengen && (self.irq_reload || self.irq_cnt == 0) {
            // Tengen's counter lasts one line more, two after a reload.
            self.irq_cnt = self.irq_latch.saturating_add(if self.irq_reload && self.irq_latch > 1 { 2 } else { 1 });
            self.irq_reload = false;
        } else if self.irq_cnt == 0 || self.irq_reload { self.irq_cnt = self.irq_latch; self.irq_reload = false; }
        else { self.irq_cnt -= 1; }
        if self.irq_cnt == 0 && self.irq_en {
            // Taito's board answers late.
            let dots = if self.mapper == 48 { if self.sub == 1 { 18 } else { 66 } } else { dots };
            if dots == 0 { self.irq |= 1; } else { self.timer_at = self.clock_at(self.frame_start + self.ev_dot(self.ev) + dots); self.timer_every = 0; }
        }
    }
}
