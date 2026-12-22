//! Boards of a few cartridges each: several chips in one, schools, karaoke, tablets. `m5` holds their registers.
use crate::mapper::{HORIZONTAL, VERTICAL};
use crate::{COPIER, Nes, WRAM};

const fn side(horizontal: bool) -> [u8; 4] { if horizontal { HORIZONTAL } else { VERTICAL } }

impl Nes {
    pub(crate) const fn rare_reset(&mut self) {
        let end = self.prg.len() / 0x2000;
        match self.mapper {
            96 => self.oeka(),
            116 => {
                self.m5 = [0; 64];
                self.mr = [0, 2, 4, 5, 6, 7, 0xFC, 0xFD];
                let mut i = 0;
                while i < 8 { self.m5[VRC + i] = if i < 4 { 0xFF } else { i as u8 }; i += 1; }
                self.m5[VRC + 9] = 1;
                self.m5[ONE] = 0x0C;
                self.sl12();
            }
            168 => { self.prg(2, 2, end - 2); self.timer_every = 1024; self.timer_at = self.cyc + 1024; self.set_next(); }
            176 => {
                const FIRST: [u8; 12] = [0, 2, 4, 5, 6, 7, 0, 1, 0xFE, 0xFF, 0xFF, 0xFF];
                let mut i = 0;
                while i < 12 { self.m5[FK + i] = FIRST[i]; i += 1; }
                self.fk23();
            }
            188 => { self.wmap = WRAM; self.prg(0, 2, (7 + (end >> 5)) * 2); self.prg(2, 2, 14); }
            389 => self.rare_wr(0x8000, 0),
            515 => { self.wmap = WRAM; self.prg(2, 2, end - 2); }
            517 => self.prg(2, 2, end - 2),
            521 => self.prg(2, 2, 16),
            547 => { self.wmap = WRAM; self.prg(3, 1, 0x4F); self.qta(); }
            // Its memory shows where the copied cartridge would be. Its registers read back as written, which is all its menu asks for.
            COPIER => { self.prg(3, 1, 1); let mut i = 0; while i < 3 { self.prg_map[i] = self.prg.len() + (i + 1) * 0x2000; i += 1; } }
            553 => {
                // The lower half answers $3A everywhere: that keeps copies out.
                let mut i = 0x8000;
                while i < 0xC000 { self.wram[i] = 0x3A; i += 1; }
                self.prg(2, 2, 0);
                self.prg_map[0] = self.prg.len() + 0x8000;
                self.prg_map[1] = self.prg.len() + 0xA000;
            }
            _ => {}
        }
    }

    pub(crate) const fn rare_wr(&mut self, a: u16, v: u8) {
        let b = v as usize;
        match self.mapper {
            96 => { self.prg(0, 4, (b & 3) * 4); self.m5[0] = v & 4; self.oeka(); }
            116 => self.sl12_wr(a, v),
            168 => if a < 0xC000 { self.prg(0, 2, (b >> 6) * 2); self.chr(4, 4, (b & 15) * 4); }
                else { self.irq &= !8; self.timer_at = self.cyc + 1024; self.set_next(); },
            176 => self.fk23_wr(a, v),
            188 => {
                self.prg(0, 2, if v & 0x10 != 0 { b & 7 } else if v & 15 == 0 { 7 + (self.prg.len() >> 18) } else { b & 7 | 8 } * 2);
                self.nt = side(v & 0x20 != 0);
            }
            234 => {}
            389 => {
                self.m5[match a >> 12 { 8 => 0, 9 => 1, _ => 2 }] = a as u8;
                let [r0, r1, r2, ..] = self.m5;
                if r1 & 2 != 0 { self.prg(0, 2, (r0 >> 2 | r2 >> 2 & 3) as usize * 2); self.prg(2, 2, (r0 >> 2 | 3) as usize * 2); }
                else { self.prg(0, 4, (r0 >> 3) as usize * 4); }
                self.chr(0, 8, (r1 >> 1 & 0x1C | r2 & 3) as usize * 8);
                self.nt = side(r0 & 1 != 0);
            }
            // shortcut: nobody sings, the microphone always reads as silent.
            515 => if a < 0x8000 { if a & 14 == 0 { self.fm_wr(a & 1 != 0, v); } } else if a & 0xE00F == 0x8000 { self.prg(0, 2, (b & 0x7F) * 2); },
            517 => self.prg(0, 2, b * 2),
            521 => if a == 0x5020 { self.prg(0, 2, (b & 7) * 2); },
            547 => self.qta_wr(a, v),
            COPIER => {
                if a < 0xE000 { self.wram[if a < 0x6000 { 0x8000 } else { (a as usize >> 13) * 0x2000 - 0x6000 } + (a & 0x1FFF) as usize] = v; }
                // Deduced from the menu: its characters show in both halves of the pattern table.
                if a == 0x4180 { self.prg(3, 1, b & 1); self.chr(4, 4, if b & 0x40 != 0 { 0 } else { 4 }); }
            }
            _ => {}
        }
    }

    /// The copier notes what goes to the PPU, and follows its address.
    #[inline(never)]
    pub(crate) const fn copier_spy(&mut self, r: u16, v: u8) {
        const AT: usize = 0x8190;
        match r {
            0 | 1 => self.wram[AT + r as usize] = v,
            5 | 6 => self.wram[AT + (r as usize - 4) * 2 + self.latch as usize] = v,
            7 => {
                let a = u16::from_be_bytes([self.wram[AT + 4], self.wram[AT + 5]]).wrapping_add(if self.ctrl & 4 != 0 { 32 } else { 1 });
                (self.wram[AT + 4], self.wram[AT + 5]) = ((a >> 8) as u8, a as u8);
            }
            _ => {}
        }
    }

    /// Reads that do more than read: tried after every load from an absolute address that may reach them.
    #[inline(never)]
    pub(crate) const fn odd_rd(&mut self, a: u16, v: u8) -> u8 {
        match (self.mapper, a) {
            // Maxi 15: the byte read is the bank number.
            (234, 0xFF80..=0xFF9F) if self.m5[0] & 0x3F == 0 => { self.sync(); self.m5[0] = v; self.maxi(); }
            (234, 0xFFE8..=0xFFF7) => { self.sync(); self.m5[2] = v; self.maxi(); }
            (547, 0xDC00) => return self.kanji() as u8,
            (547, 0xDD00) => return (self.kanji() >> 8) as u8,
            _ => {}
        }
        v
    }

    const fn maxi(&mut self) {
        let (outer, inner) = (self.m5[0] as usize, self.m5[2] as usize);
        self.cells_stale = true;
        if outer & 0x40 != 0 { self.prg(0, 4, (outer & 14 | inner & 1) * 4); self.chr(0, 8, (outer << 2 & 0x38 | inner >> 4 & 7) * 8); }
        else { self.prg(0, 4, (outer & 15) * 4); self.chr(0, 8, (outer << 2 & 0x3C | inner >> 4 & 3) * 8); }
        self.nt = side(outer & 0x80 != 0);
    }

    // Oeka Kids: the quarter of the screen being fetched picks the pattern bank, for a picture without repeated tiles.
    const fn oeka(&mut self) {
        let [outer, inner, ..] = self.m5;
        self.chr(0, 4, (outer | inner) as usize * 4);
        self.chr(4, 4, (outer | 3) as usize * 4);
    }
    pub(crate) const fn oeka_quarter(&mut self, q: u8) { if self.m5[1] != q & 3 { self.m5[1] = q & 3; self.oeka(); } }

    // SL12: a VRC2, an MMC3 and an MMC1 in one chip.
    const fn sl12(&mut self) {
        let mode = self.m5[0];
        let outer = (mode as usize & 4) << 6;
        match mode & 3 {
            0 => {
                self.prg(0, 1, self.m5[VRC + 8] as usize);
                self.prg(1, 1, self.m5[VRC + 9] as usize);
                self.prg(2, 2, self.prg.len() / 0x2000 - 2);
                let mut i = 0;
                while i < 8 { self.chr(i, 1, self.m5[VRC + i] as usize | outer); i += 1; }
                self.nt = side(self.m5[VRC + 10] & 1 != 0);
            }
            1 => { self.mmc3(); self.nt = side(self.m5[1] & 1 != 0); }
            _ => {
                let (ctrl, c0, c1, p) = (self.m5[ONE], self.m5[ONE + 1] as usize, self.m5[ONE + 2] as usize, self.m5[ONE + 3] as usize & 15);
                match ctrl >> 2 & 3 {
                    // Huang 2: the lowest bank bit is not connected.
                    m if self.sub == 2 => {
                        let (a, b) = match m { 2 => (0, p), 3 => (p, 15), _ => (p & !1, p | 1) };
                        self.prg(0, 2, a & !1);
                        self.prg(2, 2, b & !1);
                    }
                    2 => { self.prg(0, 2, 0); self.prg(2, 2, p * 2); }
                    3 => { self.prg(0, 2, p * 2); self.prg(2, 2, 30); }
                    _ => self.prg(0, 4, (p & !1) * 2),
                }
                if ctrl & 0x10 != 0 { self.chr(0, 4, c0 * 4); self.chr(4, 4, c1 * 4); } else { self.chr(0, 8, (c0 & !1) * 4); }
                self.nt = match ctrl & 3 { 0 => [0; 4], 1 => [1; 4], 2 => VERTICAL, _ => HORIZONTAL };
            }
        }
    }
    const fn sl12_wr(&mut self, a: u16, v: u8) {
        if a < 0x8000 {
            if a & 0x4100 != 0x4100 { return; }
            self.m5[0] = v;
            if a & 1 != 0 { self.m5[ONE] = 0x0C; self.m5[ONE + 3] = 0; self.mshift = 0x10; }
        } else if self.m5[0] & 3 == 0 {
            match a >> 12 {
                8 => self.m5[VRC + 8] = v,
                9 => self.m5[VRC + 10] = v,
                0xA => self.m5[VRC + 9] = v,
                0xB..=0xE => {
                    let i = VRC + ((a & 2 | a >> 10) >> 1).wrapping_add(2) as usize % 8;
                    self.m5[i] = if a & 1 == 0 { self.m5[i] & 0xF0 | v & 15 } else { self.m5[i] & 15 | v << 4 };
                }
                _ => {}
            }
        } else if v & 0x80 != 0 { self.m5[ONE] |= 0x0C; self.mshift = 0x10; }
        else {
            let full = self.mshift & 1 != 0;
            self.mshift = self.mshift >> 1 | (v & 1) << 4;
            if !full { return; }
            self.m5[ONE + (a >> 13 & 3) as usize] = self.mshift;
            self.mshift = 0x10;
        }
        self.sl12();
    }

    // FK23C: an MMC3 that can also lay the ROM out like simpler boards.
    const fn fk23_wr(&mut self, a: u16, v: u8) {
        match a & 0xE001 {
            0x8000 => if a & 2 == 0 { self.msel = v; },
            0x8001 => {
                let i = self.msel & if self.m5[3] & 2 != 0 { 15 } else { 7 };
                if a & 2 == 0 && i < 12 { self.m5[FK + i as usize] = v; }
            }
            0xA000 => self.nt = side(v & 1 != 0),
            _ => if a < 0x6000 && a & 0x1010 == 0x1010 { self.m5[(a & 3) as usize] = v; },
        }
        self.fk23();
    }
    const fn fk23(&mut self) {
        let [r0, r1, r2, r3, ..] = self.m5;
        let mut m = [0; 12];
        let mut i = 0;
        while i < 12 { m[i] = self.m5[FK + i] as usize; i += 1; }
        let (base, more) = (r1 as usize & 0x7F, r3 & 2 != 0);
        match r0 & 7 {
            3 => { self.prg(0, 2, base * 2); self.prg(2, 2, base * 2); }
            4.. => self.prg(0, 4, (base & !1) * 2),
            mode => {
                let mask = 0x3F >> mode;
                let outer = base * 2 & !mask;
                let swap = if self.msel & 0x40 != 0 { 2 } else { 0 };
                self.prg(swap, 1, m[6] & mask | outer);
                self.prg(1, 1, m[7] & mask | outer);
                self.prg(2 - swap, 1, if more { m[8] } else { 0xFE } & mask | outer);
                self.prg(3, 1, if more { m[9] } else { 0xFF } & mask | outer);
            }
        }
        if r0 & 0x40 != 0 { self.chr(0, 8, r2 as usize * 8); return; }
        let mask = if r0 & 0x10 != 0 { 0x7F } else { 0xFF };
        let banks = if more { [m[0], m[10], m[1], m[11], m[2], m[3], m[4], m[5]] } else { [m[0] & !1, m[0] | 1, m[1] & !1, m[1] | 1, m[2], m[3], m[4], m[5]] };
        let flip = if self.msel & 0x80 != 0 { 4 } else { 0 };
        i = 0;
        while i < 8 { self.chr(i ^ flip, 1, banks[i] & mask | r2 as usize * 8 & !mask); i += 1; }
    }

    // Konami QTa: lessons on small cartridges, with a ROM of kanji and a pattern bank for each background tile.
    const fn qta(&mut self) {
        let mut i = 0;
        while i < 3 { let r = self.m5[2 + i] as usize; self.prg(i, 1, (r & 0x3F) + (r >> 2 & 16)); i += 1; }
        i = 0;
        while i < 8 { self.chr_map[i] = self.chr.len() + i % 4 * 0x400 + if i > 3 || self.m5[5] & 1 != 0 { 0x1000 } else { 0 }; i += 1; }
        self.nt = side(self.m5[10] & 2 != 0);
    }
    const fn qta_wr(&mut self, a: u16, v: u8) {
        if a < 0x8000 { let o = self.qta_ram(a); self.wram[o] = v; return; }
        if a < 0xD000 { return; }
        let r = (a >> 8 & 15) as usize;
        self.m5[r] = v;
        if r == 8 || r == 9 {
            self.irq &= !8;
            self.timer_every = 0x10000 - (self.m5[6] as u64 | (self.m5[7] as u64) << 8);
            let on = if r == 9 { v & 2 != 0 } else { self.m5[9] & 1 != 0 };
            if !on { self.timer_at = u64::MAX; } else if r == 9 || self.timer_at == u64::MAX { self.timer_at = self.cyc + self.timer_every; }
            self.set_next();
        }
        self.qta();
    }
    /// The battery keeps the first 8K, those of the small cartridge.
    pub(crate) const fn qta_ram(&self, a: u16) -> usize {
        let r = self.m5[(a >> 12 & 1) as usize] as usize;
        (r >> 3 & 1) * 0x2000 + (r & 1) * 0x1000 + (a & 0xFFF) as usize
    }
    /// Tile number, and pattern bank in the high byte, of a quarter of the character whose JIS code was written.
    const fn kanji(&self) -> u16 {
        const PAGE: [u16; 36] = [0, 0, 2, 2, 1, 1, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 13, 13];
        let (part, col, row) = (self.m5[11] as u16, (self.m5[12] as u16 & 0x7F).saturating_sub(0x20), (self.m5[13] as u16 & 0x7F).saturating_sub(0x20));
        let code = col % 32 + row % 16 * 32 + col / 32 * 512 + row / 16 * 1536;
        ((code & 0xFF | PAGE[(code >> 8) as usize] << 8) << 2) | part & 3 | 0x4000 | (part & 4) << 13
    }
}

const VRC: usize = 16;
const ONE: usize = 32;
const FK: usize = 16;
