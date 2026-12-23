use crate::Nes;

pub const IMP: u8 = 0; pub const IMM: u8 = 1; pub const ZP: u8 = 2; pub const ZPX: u8 = 3; pub const ZPY: u8 = 4;
pub const ABS: u8 = 5; pub const ABX: u8 = 6; pub const ABY: u8 = 7; pub const IZX: u8 = 8; pub const IZY: u8 = 9;
pub const REL: u8 = 10;

pub const fn mode(op: u8) -> u8 {
    match op & 0x1F {
        0x00 => if op == 0x20 { ABS } else if op >= 0x80 { IMM } else { IMP },
        0x02 => if op >= 0x80 { IMM } else { IMP },
        0x01 | 0x03 => IZX,
        0x04..=0x07 => ZP,
        0x09 | 0x0B => IMM,
        0x0C..=0x0F => ABS,
        0x10 => REL,
        0x11 | 0x13 => IZY,
        0x14..=0x17 => if matches!(op, 0x96 | 0x97 | 0xB6 | 0xB7) { ZPY } else { ZPX },
        0x19 | 0x1B => ABY,
        0x1C..=0x1F => if matches!(op, 0x9E | 0x9F | 0xBE | 0xBF) { ABY } else { ABX },
        _ => IMP,
    }
}

pub const fn len(op: u8) -> u16 {
    match mode(op) { IMP => 1, ABS | ABX | ABY => 3, _ => 2 }
}

pub const fn official(op: u8) -> bool {
    op & 3 != 3 && op & 0x1F != 0x12 && !matches!(op,
        0x02 | 0x22 | 0x42 | 0x62 | 0x82 | 0xC2 | 0xE2 | 0x80 | 0x89 | 0x9C | 0x9E
        | 0x04 | 0x44 | 0x64 | 0x14 | 0x34 | 0x54 | 0x74 | 0xD4 | 0xF4
        | 0x0C | 0x1C | 0x3C | 0x5C | 0x7C | 0xDC | 0xFC | 0x1A | 0x3A | 0x5A | 0x7A | 0xDA | 0xFA)
}

#[rustfmt::skip]
const CYC: [u8; 256] = [
    7,6,2,8,3,3,5,5,3,2,2,2,4,4,6,6, 2,5,2,8,4,4,6,6,2,4,2,7,4,4,7,7,
    6,6,2,8,3,3,5,5,4,2,2,2,4,4,6,6, 2,5,2,8,4,4,6,6,2,4,2,7,4,4,7,7,
    6,6,2,8,3,3,5,5,3,2,2,2,3,4,6,6, 2,5,2,8,4,4,6,6,2,4,2,7,4,4,7,7,
    6,6,2,8,3,3,5,5,4,2,2,2,5,4,6,6, 2,5,2,8,4,4,6,6,2,4,2,7,4,4,7,7,
    2,6,2,6,3,3,3,3,2,2,2,2,4,4,4,4, 2,6,2,6,4,4,4,4,2,5,2,5,5,5,5,5,
    2,6,2,6,3,3,3,3,2,2,2,2,4,4,4,4, 2,5,2,5,4,4,4,4,2,4,2,4,4,4,4,4,
    2,6,2,8,3,3,5,5,2,2,2,2,4,4,6,6, 2,5,2,8,4,4,6,6,2,4,2,7,4,4,7,7,
    2,6,2,8,3,3,5,5,2,2,2,2,4,4,6,6, 2,5,2,8,4,4,6,6,2,4,2,7,4,4,7,7,
];

pub const fn cycles(op: u8) -> u64 { CYC[op as usize] as u64 }

impl Nes {
    /// One recompiled instruction: with OP constant, only its own arm of `exec` survives.
    /// Only jumps and branches update `pc`; the generated block sets it when it falls through.
    #[inline]
    pub const fn x<const OP: u8>(&mut self, nx: u16, arg: u16) { self.exec(OP, nx, arg) }

    /// The same shared by all the blocks, for the code never seen running: light, and quick to compile.
    #[inline(never)]
    pub const fn y<const OP: u8>(&mut self, nx: u16, arg: u16) { self.exec(OP, nx, arg) }

    /// The same alone, shared by all the blocks to stay light: see `One`.
    #[inline(never)]
    pub const fn z<const OP: u8>(&mut self, nx: u16, arg: u16) -> u16 {
        self.pc = nx;
        self.exec(OP, nx, arg);
        self.after(OP, nx)
    }

    /// `One` met an address in the middle of its instructions.
    pub const fn other(&mut self) -> u16 { self.steps[0] += 1; self.step() }

    /// Interprets one instruction; returns the address that follows it.
    pub const fn step(&mut self) -> u16 {
        let pc = self.pc;
        let op = self.rd(pc);
        let arg = match len(op) {
            1 => 0,
            2 => self.rd(pc.wrapping_add(1)) as u16,
            _ => self.rd16(pc.wrapping_add(1)),
        };
        let nx = pc.wrapping_add(len(op));
        self.pc = nx;
        self.exec(op, nx, arg);
        self.after(op, nx)
    }

    /// An interrupt gives back control anywhere: that place is no block start. A jump always leads to one, even the next address.
    pub const fn after(&self, op: u8, nx: u16) -> u16 {
        match op { 0x40 => self.pc, _ if crate::ends(op) => !self.pc, _ => nx }
    }

    const fn nz(&mut self, v: u8) { self.nr = v; self.zr = v; }
    const fn push(&mut self, v: u8) { self.ram[0x100 | self.sp as usize] = v; self.sp = self.sp.wrapping_sub(1); }
    const fn pop(&mut self) -> u8 { self.sp = self.sp.wrapping_add(1); self.ram[0x100 | self.sp as usize] }
    const fn push16(&mut self, v: u16) { self.push((v >> 8) as u8); self.push(v as u8); }
    const fn pop16(&mut self) -> u16 { self.pop() as u16 | (self.pop() as u16) << 8 }
    pub const fn flags(&self) -> u8 {
        self.nr & 0x80 | self.v << 6 | 0x20 | self.d << 3 | self.i << 2 | ((self.zr == 0) as u8) << 1 | self.c
    }
    const fn set_flags(&mut self, p: u8) {
        self.nr = p & 0x80; self.v = p >> 6 & 1; self.d = p >> 3 & 1; self.i = p >> 2 & 1;
        self.zr = !p & 2; self.c = p & 1;
    }
    pub(crate) const fn interrupt(&mut self, vector: u16) {
        self.push16(self.pc);
        self.push(self.flags());
        self.i = 1;
        self.pc = self.rd16(vector);
        self.cyc += 7;
    }

    const fn ea(&mut self, op: u8, arg: u16) -> u16 {
        let (base, idx) = match mode(op) {
            ZPX => return arg.wrapping_add(self.x as u16) & 0xFF,
            ZPY => return arg.wrapping_add(self.y as u16) & 0xFF,
            IZX => return self.zp16(arg as u8, self.x),
            ABX => (arg, self.x),
            ABY => (arg, self.y),
            IZY => (self.zp16(arg as u8, 0), self.y),
            _ => return arg,
        };
        let a = base.wrapping_add(idx as u16);
        // Only reads have these base costs; stores and read-modify-writes already include the extra cycle.
        let read = CYC[op as usize] == if mode(op) == IZY { 5 } else { 4 };
        let crossed = (a ^ base) & 0xFF00 != 0;
        if read && crossed { self.cyc += 1; }
        // The processor first reads the address without its carry: that acknowledges some interrupts.
        if base >= 0x2000 && base < 0x4100 && (!read || crossed) {
            let first = base & 0xFF00 | a & 0xFF;
            if first < 0x4018 { self.rd_far(first); }
        }
        a
    }
    const fn zp16(&mut self, p: u8, idx: u8) -> u16 {
        let p = p.wrapping_add(idx);
        self.ram[p as usize] as u16 | (self.ram[p.wrapping_add(1) as usize] as u16) << 8
    }
    const fn load(&mut self, op: u8, arg: u16) -> u8 {
        if mode(op) == IMM { return arg as u8; }
        let a = self.ea(op, arg);
        if matches!(mode(op), IZX | IZY) { return self.rd_far(a); }
        let v = self.rd(a);
        if arg >= 0xFE81 || arg & 0xFEFF == 0xDC00 { self.odd_rd(a, v) } else { v }
    }
    const fn store(&mut self, op: u8, arg: u16, v: u8) {
        let a = self.ea(op, arg);
        if matches!(mode(op), IZX | IZY) { self.wr_far(a, v) } else { self.wr(a, v) }
    }
    const fn cmp(&mut self, r: u8, v: u8) { self.c = (r >= v) as u8; self.nz(r.wrapping_sub(v)); }
    const fn adc(&mut self, v: u8) {
        let s = self.a as u16 + v as u16 + self.c as u16;
        self.v = ((self.a ^ s as u8) & (v ^ s as u8)) >> 7;
        self.c = (s >> 8) as u8;
        self.a = s as u8;
        self.nz(self.a);
    }
    const fn alu(&mut self, group: u8, v: u8) {
        match group {
            0 => { self.a |= v; self.nz(self.a) }
            1 => { self.a &= v; self.nz(self.a) }
            2 => { self.a ^= v; self.nz(self.a) }
            3 => self.adc(v),
            5 => { self.a = v; self.nz(v) }
            6 => self.cmp(self.a, v),
            _ => self.adc(!v),
        }
    }
    const fn modify(&mut self, group: u8, v: u8) -> u8 {
        let r = match group {
            0 => { self.c = v >> 7; v << 1 }
            1 => { let r = v << 1 | self.c; self.c = v >> 7; r }
            2 => { self.c = v & 1; v >> 1 }
            3 => { let r = v >> 1 | self.c << 7; self.c = v & 1; r }
            6 => v.wrapping_sub(1),
            _ => v.wrapping_add(1),
        };
        self.nz(r);
        r
    }
    const fn rmw(&mut self, op: u8, arg: u16) -> u8 {
        let a = self.ea(op, arg);
        let v = self.rd(a);
        // The real CPU writes the old value first; MMC1 games rely on it.
        if a >= 0x8000 { self.wr(a, v); }
        let r = self.modify(op >> 5, v);
        self.wr(a, r);
        r
    }

    #[inline(always)]
    pub const fn exec(&mut self, op: u8, nx: u16, arg: u16) {
        self.cyc += CYC[op as usize] as u64;
        match op {
            0x00 => {
                self.push16(nx.wrapping_add(1));
                self.push(self.flags() | 0x10);
                self.i = 1;
                self.pc = self.rd16(0xFFFE);
            }
            0x20 => { self.push16(nx.wrapping_sub(1)); self.pc = arg; }
            0x40 => { let p = self.pop(); self.set_flags(p); self.pc = self.pop16(); self.set_limit(); }
            0x60 => self.pc = self.pop16().wrapping_add(1),
            0x4C => {
                self.pc = arg;
                // Jump to itself = waiting for an interrupt: skip straight to the next event.
                if arg == nx.wrapping_sub(3) { self.idle(3); }
            }
            0x6C => self.pc = self.rd(arg) as u16 | (self.rd(arg & 0xFF00 | arg.wrapping_add(1) & 0xFF) as u16) << 8,
            0x08 => self.push(self.flags() | 0x10),
            0x28 => { let p = self.pop(); let was = self.i; self.set_flags(p); self.set_limit(); if was > self.i { self.late_at = self.cyc; } else if was < self.i { self.forbid(); } }
            0x48 => self.push(self.a),
            0x68 => { self.a = self.pop(); self.nz(self.a); }
            0x18 => self.c = 0, 0x38 => self.c = 1,
            0x58 => { if self.i != 0 { self.late_at = self.cyc; } self.i = 0; self.set_limit(); }
            0x78 => { if self.i == 0 { self.forbid(); } self.i = 1; }
            0xB8 => self.v = 0,
            0xD8 => self.d = 0, 0xF8 => self.d = 1,
            0x88 => { self.y = self.y.wrapping_sub(1); self.nz(self.y); }
            0xC8 => { self.y = self.y.wrapping_add(1); self.nz(self.y); }
            0xCA => { self.x = self.x.wrapping_sub(1); self.nz(self.x); }
            0xE8 => { self.x = self.x.wrapping_add(1); self.nz(self.x); }
            0x8A => { self.a = self.x; self.nz(self.a); }
            0x98 => { self.a = self.y; self.nz(self.a); }
            0x9A => self.sp = self.x,
            0xA8 => { self.y = self.a; self.nz(self.y); }
            0xAA => { self.x = self.a; self.nz(self.x); }
            0xBA => { self.x = self.sp; self.nz(self.x); }
            0x0A | 0x2A | 0x4A | 0x6A => self.a = self.modify(op >> 5, self.a),
            0x24 | 0x2C => {
                let v = self.load(op, arg);
                self.nr = v; self.v = v >> 6 & 1; self.zr = v & self.a;
            }
            0x84 | 0x8C | 0x94 => self.store(op, arg, self.y),
            0x86 | 0x8E | 0x96 => self.store(op, arg, self.x),
            0xA0 | 0xA4 | 0xAC | 0xB4 | 0xBC => { self.y = self.load(op, arg); self.nz(self.y); }
            0xA2 | 0xA6 | 0xAE | 0xB6 | 0xBE => { self.x = self.load(op, arg); self.nz(self.x); }
            0xC0 | 0xC4 | 0xCC => { let v = self.load(op, arg); self.cmp(self.y, v); }
            0xE0 | 0xE4 | 0xEC => { let v = self.load(op, arg); self.cmp(self.x, v); }
            0x0B | 0x2B => { self.alu(1, arg as u8); self.c = self.a >> 7; }
            0x4B => self.a = self.modify(2, self.a & arg as u8),
            0x6B => {
                self.a = self.modify(3, self.a & arg as u8);
                self.c = self.a >> 6 & 1;
                self.v = self.c ^ self.a >> 5 & 1;
            }
            0xAB => { self.alu(5, arg as u8); self.x = self.a; }
            0xCB => { let t = self.a & self.x; self.cmp(t, arg as u8); self.x = t.wrapping_sub(arg as u8); }
            0x93 | 0x9B | 0x9C | 0x9E | 0x9F => {
                // SHY, SHX, SHA, TAS: the stored value is ANDed with the high byte, which also corrupts a crossing address.
                let (base, idx) = (if op == 0x93 { self.zp16(arg as u8, 0) } else { arg }, if op == 0x9C { self.x } else { self.y });
                let r = match op { 0x9C => self.y, 0x9E => self.x, _ => self.a & self.x };
                if op == 0x9B { self.sp = r; }
                let v = r & ((base >> 8) as u8).wrapping_add(1);
                let a = base.wrapping_add(idx as u16);
                let first = base & 0xFF00 | a & 0xFF;
                if first >= 0x2000 && first < 0x4018 { self.rd_far(first); }
                self.wr_far(if (a ^ base) & 0xFF00 != 0 { a & 0xFF | (v as u16) << 8 } else { a }, v);
            }
            // shortcut: the unstable XAA acts as NOP, add if a game needs it.
            0x8B | 0x89 => {}
            0xEB => { self.adc(!(arg as u8)); }
            _ if op & 0x1F == 0x10 => {
                let flag = match op >> 6 { 0 => self.nr >> 7, 1 => self.v, 2 => self.c, _ => (self.zr == 0) as u8 };
                self.pc = nx;
                if flag == op >> 5 & 1 {
                    self.pc = nx.wrapping_add(arg as u8 as i8 as u16);
                    self.cyc += 1 + ((self.pc ^ nx) & 0xFF00 != 0) as u64;
                }
            }
            _ if op & 0xE3 == 0x81 => self.store(op, arg, self.a),
            _ if op & 3 == 1 => { let v = self.load(op, arg); self.alu(op >> 5, v); }
            _ if op & 0xE3 == 0x83 => self.store(op, arg, self.a & self.x),
            _ if op & 0xE3 == 0xA3 => { self.a = self.load(op, arg); self.x = self.a; self.nz(self.a); }
            _ if op & 3 == 3 => { let v = self.rmw(op, arg); self.alu(op >> 5, v); }
            _ if op & 7 == 6 && op & 0xC0 != 0x80 => { self.rmw(op, arg); }
            // NOPs, whose indexed forms still pay the page-cross cycle.
            _ => { self.ea(op, arg); }
        }
    }
}
