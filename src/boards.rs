//! Less common cartridge boards: MMC2/4/5, Konami, Sunsoft, Namco, Taito, Irem, Jaleco, Bandai and simple latches.
use crate::mapper::{HORIZONTAL, VERTICAL};
use crate::{Nes, WRAM};

const fn mirror(v: u8) -> [u8; 4] { match v & 3 { 0 => VERTICAL, 1 => HORIZONTAL, 2 => [0; 4], _ => [1; 4] } }

crate::state::fields!(Eeprom: small scl sda out state after bits shift addr; );
/// Serial memory of Bandai boards: 24C02, or 24C01 (least significant bit first, no chip address).
#[derive(Clone, Copy)]
pub(crate) struct Eeprom { small: bool, scl: bool, sda: bool, out: bool, state: Ee, after: Ee, bits: u8, shift: u8, addr: u8 }
#[derive(Clone, Copy, PartialEq)]
enum Ee { Idle, Chip, Addr, Write, Read, SendAck, WaitAck }
impl crate::state::Field for Ee {
    fn put(&self, out: &mut Vec<u8>) { out.push(*self as u8); }
    fn take(&mut self, from: &mut &[u8]) -> Option<()> {
        let mut v = 0u8;
        v.take(from)?;
        *self = *[Ee::Idle, Ee::Chip, Ee::Addr, Ee::Write, Ee::Read, Ee::SendAck, Ee::WaitAck].get(v as usize)?;
        Some(())
    }
}
impl Eeprom { pub(crate) const NEW: Eeprom = Eeprom { small: false, scl: false, sda: false, out: true, state: Ee::Idle, after: Ee::Idle, bits: 0, shift: 0, addr: 0 }; }

impl Nes {
    pub(crate) const fn board_reset(&mut self) {
        let end = self.prg.len() / 0x2000;
        match self.mapper {
            5 => { self.m5[0] = 3; self.m5[0x17] = 0xFF; self.mmc5_banks(); }
            9 => self.prg(1, 3, end - 3),
            10 | 21..=26 | 32 | 33 | 48 | 65 | 67 | 70 | 72 | 73 | 78 | 89 | 92 | 93 | 152 => {
                self.prg(2, 2, end - 2);
                if self.mapper == 32 && self.sub == 1 { self.nt = [0; 4]; }
            }
            68 => self.prg(2, 2, 14),
            16 | 153 | 157 | 159 => { self.prg(2, 2, 30); 
                if self.mapper != 153 { self.wmap = WRAM; self.ram_len = 256; self.ee.small = self.mapper == 159; }
                // Famicom Jump II relies on RAM that is not blank when switched on.
                else { let mut i = 0; while i < 0x2000 { self.wram[i] = 0xFF; i += 1; } }
            }
            18 | 19 | 64 | 69 | 158 | 75 | 80 | 82 | 85 | 151 | 207 | 210 => {
                self.prg(3, 1, end - 1);
                if matches!(self.mapper, 80 | 82 | 207) { self.ram_len = 0x2000; }
            }
            77 => {
                // 2K of ROM, then 6K of RAM; four nametables.
                self.four = true;
                self.nt = [0, 1, 2, 3];
                let mut i = 2;
                while i < 8 { self.chr_map[i] = self.chr.len() + (i - 2) * 0x400; i += 1; }
            }
            97 => { self.prg(0, 2, end - 2); self.prg(2, 2, end - 2); }
            232 => self.prg(2, 2, 6),
            _ => self.unlicensed_reset(),
        }
    }

    pub(crate) const fn board_wr(&mut self, a: u16, v: u8) {
        let b = v as usize;
        match self.mapper {
            5 => self.mmc5_wr(a, v),
            13 => { self.prg(0, 4, 0); self.chr(4, 4, (b & 3) * 4); }
            16 | 153 | 157 | 159 => if a >= 0x8000 && !(self.mapper == 16 && self.sub == 4) || a < 0x8000 && self.mapper == 16 && self.sub != 5 { self.fcg(a, v); },
            18 => self.jaleco(a, v & 15),
            19 | 210 => self.namco(a, v),
            32 => match a >> 12 {
                8 => { self.mr[0] = v & 31; self.irem_prg(); }
                9 => {
                    self.msel = v >> 1 & (self.sub != 1) as u8;
                    self.irem_prg();
                    if self.sub != 1 { self.nt = mirror(v & 1); }
                }
                0xA => self.prg(1, 1, b & 31),
                0xB => self.chr((a & 7) as usize, 1, b),
                _ => {}
            },
            64 | 158 => self.tengen(a, v),
            65 => match a {
                0x8000 => self.prg(0, 1, b),
                0xA000 => self.prg(1, 1, b),
                0xC000 => self.prg(2, 1, b),
                0xB000..=0xB007 => self.chr((a & 7) as usize, 1, b),
                0x9001 => self.nt = mirror(v >> 7),
                0x9003 => { self.irq &= !8; self.count_run(v & 0x80 != 0, 0); }
                0x9004 => { self.irq &= !8; self.count = self.wide_regs[0]; self.count_from = self.cyc; let on = self.counting; self.count_run(on, 0); }
                0x9005 => self.wide_regs[0] = self.wide_regs[0] & 0xFF | (v as u16) << 8,
                0x9006 => self.wide_regs[0] = self.wide_regs[0] & 0xFF00 | v as u16,
                _ => {}
            },
            67 => match a & 0xF800 {
                0x8800 | 0x9800 | 0xA800 | 0xB800 => self.chr((a >> 12 & 3) as usize * 2, 2, b * 2),
                0xC800 => {
                    self.count_sync();
                    self.count = if self.latch2() { self.count & 0xFF00 | v as u16 } else { self.count & 0xFF | (v as u16) << 8 };
                    let on = self.counting;
                    self.count_run(on, 1);
                }
                0xD800 => { self.msel = 0; self.irq &= !8; self.count_run(v & 0x10 != 0, 1); }
                0xE800 => self.nt = mirror(v),
                0xF800 => self.prg(0, 2, b * 2),
                _ => {}
            },
            68 => match a >> 12 {
                r @ 8..=0xB => self.chr((r as usize & 3) * 2, 2, b * 2),
                r @ 0xC..=0xE => { self.mr[r as usize - 0xC] = v; self.sunsoft4_nt(); }
                // shortcut: the add-on ROM socket of one baseball game is not emulated.
                _ => self.prg(0, 2, (b & 7) * 2),
            },
            72 | 92 => {
                if v & !self.msel & 0x80 != 0 { if self.mapper == 72 { self.prg(0, 2, (b & 7) * 2) } else { self.prg(2, 2, (b & 15) * 2) } }
                if v & !self.msel & 0x40 != 0 { self.chr(0, 8, (b & 15) * 8); }
                self.msel = v;
            }
            73 => match a >> 12 {
                r @ 8..=0xB => { let s = (r - 8) * 4; self.wide_regs[0] = self.wide_regs[0] & !(15 << s) | (v as u16 & 15) << s; }
                0xC => {
                    self.irq &= !8;
                    self.msel = v;
                    self.timer_every = if v & 4 != 0 { 0x100 - (self.wide_regs[0] & 0xFF) as u64 } else { 0x10000 - self.wide_regs[0] as u64 };
                    self.timer_at = if v & 2 != 0 { self.cyc + self.timer_every } else { u64::MAX };
                    self.set_next();
                }
                0xD => { self.irq &= !8; if self.msel & 1 == 0 { self.timer_at = u64::MAX; } self.set_next(); }
                0xF => self.prg(0, 2, (b & 7) * 2),
                _ => {}
            },
            77 => { self.prg(0, 4, (b & 15) * 4); self.chr(0, 2, (b >> 4) * 2); }
            78 => {
                self.prg(0, 2, (b & 7) * 2);
                self.chr(0, 8, (b >> 4) * 8);
                self.nt = if self.sub == 3 { if v & 8 != 0 { VERTICAL } else { HORIZONTAL } } else { [v >> 3 & 1; 4] };
            }
            80 | 82 | 207 => self.taito_x1(a, v),
            85 => self.vrc7(a, v),
            86 => if a < 0x7000 { self.prg(0, 4, (b >> 4 & 3) * 4); self.chr(0, 8, (b & 3 | b >> 4 & 4) * 8); },
            89 => { self.prg(0, 2, (b >> 4 & 7) * 2); self.chr(0, 8, (b & 7 | b >> 4 & 8) * 8); self.nt = [v >> 3 & 1; 4]; }
            93 => { self.prg(0, 2, (b >> 4 & 7) * 2); self.chr_off = v & 1 == 0; }
            97 => { self.prg(2, 2, (b & 15) * 2); self.nt = match v >> 6 { 0 => [0; 4], 1 => HORIZONTAL, 2 => VERTICAL, _ => [1; 4] }; }
            148 => { self.prg(0, 4, (b >> 3 & 1) * 4); self.chr(0, 8, (b & 7) * 8); }
            184 => if a < 0x8000 { self.chr(0, 4, (b & 7) * 4); self.chr(4, 4, (b >> 4 & 7 | 0x80) * 4); },
            // Copy protection: the pattern ROM answers only to the right value.
            185 => self.chr_off = match self.sub { 4..=7 => v & 3 != self.sub - 4, _ => v & 15 == 0 || v == 0x13 },
            232 => {
                if a >= 0xC000 { self.mr[0] = v & 3; }
                else { self.mr[1] = if self.sub == 1 { v >> 4 & 1 | v >> 2 & 2 } else { v >> 3 & 3 }; }
                self.prg(0, 2, (self.mr[1] << 2 | self.mr[0]) as usize * 2);
                self.prg(2, 2, (self.mr[1] << 2 | 3) as usize * 2);
            }
            48 if a >= 0xC000 => match a & 0xE003 {
                0xC000 => { self.irq &= !9; self.irq_latch = (v ^ 0xFF).wrapping_add((self.sub == 1) as u8); }
                0xC001 => { self.irq &= !9; self.irq_reload = true; self.set_limit(); }
                0xC002 => { self.irq_en = true; self.set_limit(); }
                0xC003 => { self.irq_en = false; self.irq &= !9; self.timer_at = u64::MAX; self.set_next(); }
                0xE000 => self.nt = mirror(v >> 6 & 1),
                _ => {}
            },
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
                    (9..=0xB, _) => self.vrc6_sound((a >> 12) as usize - 9, r, v),
                    _ => {}
                }
            }
            33 | 48 => match a & 0xE003 {
                0x8000 => { self.prg(0, 1, b & 0x3F); if self.mapper == 33 { self.nt = mirror(v >> 6 & 1); } }
                0x8001 => self.prg(1, 1, b & 0x3F),
                0x8002 => self.chr(0, 2, b * 2),
                0x8003 => self.chr(2, 2, b * 2),
                0xA000..=0xA003 => self.chr(4 + (a & 3) as usize, 1, b),
                _ => {}
            },
            69 => match a >> 13 { 4 => self.msel = v & 15, 5 => self.fme7(v), 6 | 7 => self.sunsoft_sound(a, v), _ => {} },
            70 | 152 => {
                self.prg(0, 2, (b >> 4 & 7) * 2);
                self.chr(0, 8, (b & 15) * 8);
                if self.mapper == 152 { self.nt = [v >> 7; 4]; }
            }
            75 | 151 => {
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
            79 | 113 => if a < 0x8000 && a & 0xE100 == 0x4100 {
                self.prg(0, 4, (b >> 3 & 7) * 4);
                self.chr(0, 8, (b & 7 | b >> 3 & 8) * 8);
                if self.mapper == 113 { self.nt = if v & 0x80 != 0 { VERTICAL } else { HORIZONTAL }; }
            },
            87 => if a < 0x8000 { self.chr(0, 8, ((b & 1) << 1 | b >> 1 & 1) * 8) },
            140 => if a < 0x8000 { self.prg(0, 4, (b >> 4 & 3) * 4); self.chr(0, 8, (b & 15) * 8); },
            180 => self.prg(2, 2, (b & 7) * 2),
            _ => self.unlicensed_wr(a, v),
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

    const fn fme7(&mut self, v: u8) {
        let b = v as usize;
        match self.msel {
            8 => {
                self.low = v & 0x40 == 0;
                self.wmap = if self.low { WRAM + (b & 0x3F) * 0x2000 } else { 0 };
            }
            r @ 0..=7 => self.chr(r as usize, 1, b),
            r @ 9..=11 => self.prg(r as usize - 9, 1, b & 0x3F),
            12 => self.nt = mirror(v),
            13..=15 => {
                self.count_sync();
                match self.msel {
                    13 => { self.mr[0] = v; self.irq &= !8; }
                    14 => self.count = self.count & 0xFF00 | v as u16,
                    _ => self.count = self.count & 0xFF | (v as u16) << 8,
                }
                self.count_run(self.mr[0] & 0x80 != 0, 1);
                if self.mr[0] & 1 == 0 { self.timer_at = u64::MAX; self.set_next(); }
            }
            _ => {}
        }
    }

    /// Brings the cartridge counter up to date.
    const fn count_sync(&mut self) {
        if self.counting { self.count = self.count & !self.count_mask | self.count.wrapping_sub((self.cyc - self.count_from) as u16) & self.count_mask; }
        self.count_from = self.cyc;
    }
    /// Starts or stops it; it fires `extra` cycles after reaching zero.
    const fn count_run(&mut self, on: bool, extra: u64) {
        self.count_sync();
        self.counting = on;
        let turn = self.count_mask as u64 + 1;
        let left = (self.count & self.count_mask) as u64 + extra;
        // Irem's and Sunsoft's older chips stop after firing.
        self.timer_every = if matches!(self.mapper, 65 | 67) { 0 } else { turn };
        self.timer_at = if on { self.cyc + if left == 0 { turn } else { left } } else { u64::MAX };
        self.set_next();
    }
    /// First or second write of a pair: true for the second.
    const fn latch2(&mut self) -> bool { self.msel ^= 1; self.msel == 0 }

    /// Bandai FCG and LZ93D50.
    const fn fcg(&mut self, a: u16, v: u8) {
        let direct = self.mapper == 16 && self.sub == 4;
        match a & 15 {
            r @ 0..=7 => {
                self.m5[r as usize] = v;
                if self.chr.len() > 0 { self.chr(r as usize, 1, v as usize); }
                self.fcg_prg();
            }
            8 => { self.mr[0] = v & 15; self.fcg_prg(); }
            9 => self.nt = mirror(v),
            0xA => {
                self.count_sync();
                if !direct { self.count = self.wide_regs[0]; }
                self.irq &= !8;
                self.count_run(v & 1 != 0, 1);
            }
            r @ (0xB | 0xC) => {
                self.count_sync();
                let old = if direct { self.count } else { self.wide_regs[0] };
                let new = if r == 0xB { old & 0xFF00 | v as u16 } else { old & 0xFF | (v as u16) << 8 };
                if direct { self.count = new; let on = self.counting; self.count_run(on, 1); } else { self.wide_regs[0] = new; }
            }
            0xD => if self.mapper != 153 { self.eeprom(v & 0x20 != 0, v & 0x40 != 0); },
            _ => {}
        }
    }
    const fn fcg_prg(&mut self) {
        let mut outer = 0;
        let mut i = 0;
        while i < 8 && self.prg.len() > 0x40000 { outer |= (self.m5[i] & 1) << 4; i += 1; }
        self.prg(0, 2, (outer | self.mr[0]) as usize * 2);
        self.prg(2, 2, (outer | 15) as usize * 2);
    }

    /// Two-wire protocol; the contents are the first bytes of `wram`.
    const fn eeprom(&mut self, scl: bool, sda: bool) {
        let mut e = self.ee;
        // The bigger chip is called by its code first; the smaller one gets an address, lowest bit first.
        if e.scl && !scl && e.bits == 8 && matches!(e.state, Ee::Chip) && e.shift & 0xF0 != 0xA0 {
            e.small = true;
            e.state = Ee::Addr;
            e.shift = e.shift.reverse_bits();
        }
        let small = e.small;
        if e.scl && scl && e.sda != sda {
            e.state = if sda { Ee::Idle } else if small { Ee::Addr } else { Ee::Chip };
            e.bits = 0;
            e.shift = 0;
            e.out = true;
        } else if !e.scl && scl {
            let bit = if small { e.bits & 7 } else { 7 - (e.bits & 7) };
            match e.state {
                Ee::Chip | Ee::Addr | Ee::Write => if e.bits < 8 { e.shift = e.shift & !(1 << bit) | (sda as u8) << bit; e.bits += 1; },
                Ee::Read => if e.bits < 8 { e.out = e.shift >> bit & 1 != 0; e.bits += 1; },
                Ee::SendAck => e.out = false,
                Ee::WaitAck => e.after = if sda { Ee::Idle } else { Ee::Read },
                Ee::Idle => {}
            }
        } else if e.scl && !scl {
            let mask = if small { 0x7F } else { 0xFF };
            match e.state {
                Ee::SendAck | Ee::WaitAck => {
                    e.state = e.after;
                    e.bits = 0;
                    e.out = true;
                    if matches!(e.state, Ee::Read) { e.shift = self.wram[e.addr as usize]; }
                }
                _ if e.bits < 8 => {}
                Ee::Chip => { e.state = Ee::SendAck; e.after = if e.shift & 1 != 0 { Ee::Read } else { Ee::Addr }; }
                Ee::Addr => { e.addr = e.shift & mask; e.state = Ee::SendAck; e.after = if small && e.shift & 0x80 != 0 { Ee::Read } else { Ee::Write }; }
                Ee::Write => {
                    self.wram[e.addr as usize] = e.shift;
                    e.addr = e.addr.wrapping_add(1) & mask;
                    e.state = Ee::SendAck;
                    e.after = Ee::Write;
                }
                Ee::Read => { e.addr = e.addr.wrapping_add(1) & mask; e.state = Ee::WaitAck; }
                Ee::Idle => {}
            }
        }
        e.scl = scl;
        e.sda = sda;
        self.ee = e;
    }

    /// $6000-$7FFF when it does not show RAM.
    #[inline(never)]
    pub(crate) const fn low_rd(&mut self, a: u16) -> u8 {
        match self.mapper {
            16 | 157 | 159 => return (self.ee.out as u8) << 4 | self.scanned() << 3,
            // Karaoke: the two buttons of the microphone, pressed when low.
            188 => return 0x60 | 3 & !self.pad[0],
            515 => return 0,
            547 => return self.wram[self.qta_ram(a)],
            // Nothing answers: the last byte of the address stays on the bus. The music of Low G Man loops forever on a 0.
            _ if self.ram_len == 0 => return (a >> 8) as u8,
            _ => {}
        }
        self.prg[(self.wmap - WRAM + (a & 0x1FFF) as usize) % self.prg.len()]
    }

    /// Jaleco SS88006: everything is written four bits at a time.
    const fn jaleco(&mut self, a: u16, v: u8) {
        let i = ((a >> 12) as usize - 8) * 2 + (a >> 1 & 1) as usize;
        match a & 0xF003 {
            0x8000..=0x9001 | 0xA000..=0xDFFF => {
                let r = &mut self.m5[i];
                *r = if a & 1 == 0 { *r & 0xF0 | v } else { *r & 15 | v << 4 };
                let bank = *r as usize;
                if i < 3 { self.prg(i, 1, bank); } else { self.chr(i - 4, 1, bank); }
            }
            0xE000..=0xE003 => { let s = (a & 3) * 4; self.wide_regs[0] = self.wide_regs[0] & !(15 << s) | (v as u16) << s; }
            0xF000 => { self.irq &= !8; self.count_from = self.cyc; self.count = self.wide_regs[0]; let on = self.counting; self.count_run(on, 0); }
            0xF001 => {
                self.irq &= !8;
                self.count_sync();
                self.count_mask = if v & 8 != 0 { 15 } else if v & 4 != 0 { 0xFF } else if v & 2 != 0 { 0xFFF } else { 0xFFFF };
                self.count_run(v & 1 != 0, 0);
            }
            0xF002 => self.nt = match v & 3 { 0 => HORIZONTAL, 1 => VERTICAL, 2 => [0; 4], _ => [1; 4] },
            _ => {}
        }
    }

    /// Namco 163, and its simplified versions 175 and 340.
    // shortcut: nametable memory used as patterns is not emulated.
    const fn namco(&mut self, a: u16, v: u8) {
        let b = v as usize;
        let full = self.mapper == 19;
        match a >> 11 {
            9 => self.namco_sound_wr(v),
            // The counter goes up to $7FFF: kept as its distance to that value.
            10 | 11 => {
                self.irq &= !8;
                let up = self.namco_count();
                let up = if a < 0x5800 { up & 0xFF00 | v as u16 } else { up & 0xFF | (v as u16) << 8 };
                self.wide_regs[0] = up;
                self.count_from = self.cyc;
                self.timer_every = 0;
                self.timer_at = if up >= 0x8000 && up != 0xFFFF { self.cyc + (0xFFFF - up) as u64 } else { u64::MAX };
                self.set_next();
            }
            r @ 16..=23 => self.chr(r as usize - 16, 1, b),
            r @ 24..=27 if full => {
                let slot = r as usize - 24;
                if v >= 0xE0 { self.nt[slot] = v & 1; self.nt_from[slot] = u16::MAX; } else { self.nt_rom(slot, b); }
            }
            28 => {
                self.prg(0, 1, b & 0x3F);
                if full { self.apu.namco_mute = v & 0x40 != 0; }
                else if self.sub == 2 { self.nt = match v >> 6 { 0 => [0; 4], 1 => VERTICAL, 2 => HORIZONTAL, _ => [1; 4] }; }
            }
            29 => self.prg(1, 1, b & 0x3F),
            30 => self.prg(2, 1, b & 0x3F),
            31 if full => self.apu.namco_at = v,
            _ => {}
        }
    }
    const fn namco_count(&self) -> u16 {
        let up = self.wide_regs[0];
        let gone = self.cyc - self.count_from;
        if up < 0x8000 { up } else if gone >= (0xFFFF - up) as u64 { 0xFFFF } else { up + gone as u16 }
    }

    /// Shows a 1K bank of pattern ROM as a nametable, through a copy.
    const fn nt_rom(&mut self, slot: usize, bank: usize) {
        self.nt[slot] = 4 + slot as u8;
        self.cells_stale = true;
        if self.nt_from[slot] == bank as u16 { return; }
        self.nt_from[slot] = bank as u16;
        let mut i = 0;
        while i < 0x400 {
            let o = 0x1000 + slot * 0x400 + i;
            self.vram[o] = self.chr[(bank * 0x400 + i) % self.chr.len()];
            self.tags[o] = i16::MIN;
            i += 1;
        }
    }
    const fn sunsoft4_nt(&mut self) {
        let layout = mirror(self.mr[2]);
        if self.mr[2] & 0x10 == 0 || self.chr.is_empty() { self.nt = layout; return; }
        let mut i = 0;
        while i < 4 { self.nt_rom(i, (self.mr[layout[i] as usize] | 0x80) as usize); i += 1; }
    }

    const fn irem_prg(&mut self) {
        let end = self.prg.len() / 0x2000;
        let swap = if self.msel & 1 != 0 { 2 } else { 0 };
        self.prg(swap, 1, self.mr[0] as usize);
        self.prg(2 - swap, 1, end - 2);
    }

    /// Tengen RAMBO-1: an MMC3 with finer banks and a second way to count.
    const fn tengen(&mut self, a: u16, v: u8) {
        match a & 0xE001 {
            0x8000 | 0x8001 => {
                if a & 1 == 0 { self.m5[16] = v; } else { self.m5[(self.m5[16] & 15) as usize] = v; }
                let (sel, r) = (self.m5[16], self.m5);
                let p = if sel & 0x40 != 0 { [r[15], r[6], r[7]] } else { [r[6], r[7], r[15]] };
                let fine = sel & 0x20 != 0;
                let c = [r[0], if fine { r[8] } else { r[0].wrapping_add(1) }, r[1], if fine { r[9] } else { r[1].wrapping_add(1) }, r[2], r[3], r[4], r[5]];
                let flip = if sel & 0x80 != 0 { 4 } else { 0 };
                let mut i = 0;
                while i < 8 { if i < 3 { self.prg(i, 1, p[i] as usize); } self.chr(i ^ flip, 1, c[i] as usize); i += 1; }
                // The top CHR bit picks the nametable, as on TxSROM.
                if self.mapper == 158 { let mut i = 0; while i < 4 { self.nt[i] = c[i ^ flip] >> 7; i += 1; } }
            }
            0xA000 => if self.mapper == 64 { self.nt = mirror(v & 1) },
            0xC000 => self.irq_latch = v,
            0xC001 => {
                // Bit 4 of `msel`: counts every fourth CPU cycle instead of lines.
                self.msel = v << 4 & 0x10;
                self.irq_reload = true;
                self.timer_every = (self.irq_latch as u64 + 1) * 4;
                self.timer_at = if v & 1 != 0 { self.cyc + self.timer_every + if self.irq_latch > 1 { 4 } else { 0 } } else { u64::MAX };
                self.set_next();
            }
            0xE000 => { self.irq_en = false; self.irq &= !9; self.set_next(); }
            0xE001 => { self.irq_en = true; self.set_next(); }
            _ => {}
        }
    }

    /// Taito X1-005 (80, 207) and X1-017 (82): registers at $7EF0, over a little RAM.
    const fn taito_x1(&mut self, a: u16, v: u8) {
        let b = v as usize;
        if a >= 0x8000 { return; }
        if a & 0xFFF0 != 0x7EF0 {
            // The X1-005 mirrors its 128 bytes.
            self.wram[(a & 0x1FFF) as usize] = v;
            if self.mapper != 82 && a >= 0x7F00 { self.wram[(a & 0x1FFF ^ 0x80) as usize] = v; }
            return;
        }
        let r = (a & 15) as usize;
        if self.mapper == 82 {
            match r {
                0..=6 => {
                    self.m5[r] = v;
                    let (m, flip) = (self.m5, if self.m5[6] & 2 != 0 { 4 } else { 0 });
                    let mut i = 0;
                    while i < 8 { self.chr(i ^ flip, 1, if i < 4 { m[i / 2] as usize & !1 | i & 1 } else { m[i - 2] as usize }); i += 1; }
                    if r == 6 { self.nt = if v & 1 != 0 { VERTICAL } else { HORIZONTAL }; }
                }
                10..=12 => self.prg(r - 10, 1, b >> 2),
                _ => {}
            }
            return;
        }
        match r {
            0 | 1 => {
                self.chr(r * 2, 2, if self.mapper == 207 { b & 0x7F } else { b });
                if self.mapper == 207 { self.nt[r * 2] = v >> 7; self.nt[r * 2 + 1] = v >> 7; }
            }
            2..=5 => self.chr(r + 2, 1, b),
            6 | 7 => if self.mapper == 80 { self.nt = if v & 1 != 0 { VERTICAL } else { HORIZONTAL }; },
            10..=15 => self.prg((r - 10) / 2, 1, b),
            _ => {}
        }
    }

    const fn vrc7(&mut self, a: u16, v: u8) {
        let b = v as usize;
        let hi = a & 0x18 != 0;
        match (a >> 12, hi) {
            (8, _) => self.prg(hi as usize, 1, b & 0x3F),
            (9, false) => self.prg(2, 1, b & 0x3F),
            (9, true) => self.fm_wr(a & 0x20 != 0, v),
            (r @ 0xA..=0xD, _) => self.chr((r as usize - 0xA) * 2 + hi as usize, 1, b),
            (0xE, false) => self.nt = mirror(v),
            (0xE, true) => self.irq_latch = v,
            (0xF, false) => self.vrc_irq(v),
            (0xF, true) => self.vrc_ack(),
            _ => {}
        }
    }

    /// Chooses a register of the FM chip, or writes to it.
    pub(crate) const fn fm_wr(&mut self, data: bool, v: u8) {
        self.apu_run();
        if data { self.apu.fm.write(v); } else { self.apu.fm.at = v; }
    }

    // MMC5. Registers $5100-$5130 are kept as written in `m5`, then $5200-$5202 at its end.
    const fn mmc5_wr(&mut self, a: u16, v: u8) {
        match a {
            0x5000..=0x5015 => self.mmc5_sound(a, v),
            0x8000..=0xDFFF => {
                let o = self.prg_map[(a >> 13 & 3) as usize];
                if o >= self.prg.len() { self.wram[(o - self.prg.len() + (a & 0x1FFF) as usize) & (WRAM - 1)] = v; }
            }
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
            0x5200..=0x5202 => self.m5[(a - 0x5200) as usize + 0x3D] = v,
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
    pub(crate) const fn board_rd(&mut self, a: u16) -> u8 {
        self.sync();
        if !matches!(self.mapper, 5 | 19) { return self.unlicensed_rd(a); }
        if self.mapper == 19 {
            return match a >> 11 { 9 => self.namco_sound_rd(), 10 => self.namco_count() as u8, 11 => (self.namco_count() >> 8) as u8, _ => 0 };
        }
        let product = self.m5_mul[0] as u16 * self.m5_mul[1] as u16;
        match a {
            0x5015 => self.mmc5_sound_status(),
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
    const fn mmc5_ram(&self, bank: u8) -> usize {
        // 16K boards have two chips, selected by bit 2.
        (if self.ram_len == 0x4000 { bank >> 2 & 1 } else { bank & 7 }) as usize * 0x2000 % self.ram_len
    }
    const fn mmc5_banks(&mut self) {
        let m = self.m5;
        match m[0] & 3 {
            0 => self.prg(0, 4, (m[0x17] & 0x7C) as usize),
            1 => { self.prg(0, 2, (m[0x15] & 0x7E) as usize); self.prg(2, 2, (m[0x17] & 0x7E) as usize); }
            2 => { self.prg(0, 2, (m[0x15] & 0x7E) as usize); self.prg(2, 1, (m[0x16] & 0x7F) as usize); self.prg(3, 1, (m[0x17] & 0x7F) as usize); }
            _ => { let mut i = 0; while i < 4 { self.prg(i, 1, (m[0x14 + i] & 0x7F) as usize); i += 1; } }
        }
        // Bit 7 clear: RAM. The register in charge of each slot depends on the mode.
        self.wmap = self.mmc5_ram(m[0x13]);
        let owner: [usize; 3] = match m[0] & 3 { 0 => [0x17; 3], 1 => [0x15, 0x15, 0x17], 2 => [0x15, 0x15, 0x16], _ => [0x14, 0x15, 0x16] };
        let mut i = 0;
        while i < 3 {
            if owner[i] != 0x17 && m[owner[i]] & 0x80 == 0 {
                let pair = owner[i] == 0x15 && m[0] & 3 != 3;
                self.prg_map[i] = self.prg.len() + self.mmc5_ram(if pair { m[0x15] & 0x7E | i as u8 } else { m[owner[i]] });
            }
            i += 1;
        }
        let size = 8 >> (m[1] & 3);
        let high = (m[0x30] as usize & 3) << 8;
        i = 0;
        // Background set first: `chr` works on `chr_map`, which ends up holding the sprite set.
        while i < 8 { let r = i | (size - 1); self.chr(i, 1, (high | m[0x28 + (r & 3)] as usize) * size + i % size); i += 1; }
        self.chr_b = self.chr_map;
        i = 0;
        while i < 8 { let r = i | (size - 1); self.chr(i, 1, (high | m[0x20 + r] as usize) * size + i % size); i += 1; }
    }
}
