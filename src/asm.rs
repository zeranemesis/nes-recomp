//! The few x86 instructions the recompiler needs, in 64 and in 32 bits.
//! In 32 bits, only the first eight registers exist, bytes only in the first four, and `w` is never 8.
pub const RAX: u8 = 0; pub const RCX: u8 = 1; pub const RDX: u8 = 2; pub const RBX: u8 = 3; pub const RSP: u8 = 4; pub const RBP: u8 = 5; pub const RSI: u8 = 6; pub const RDI: u8 = 7;
/// Size of an address.
pub const P: u8 = size_of::<usize>() as u8;

/// Register, `[base + disp]`, or `[base + index << scale + disp]`.
#[derive(Clone, Copy)]
pub enum Rm { R(u8), At(u8, i32), Ix(u8, u8, u8, i32) }
pub use Rm::*;

pub const ADD: u8 = 0; pub const OR: u8 = 1; pub const ADC: u8 = 2; pub const AND: u8 = 4; pub const SUB: u8 = 5; pub const XOR: u8 = 6; pub const CMP: u8 = 7;
pub const RCL: u8 = 2; pub const RCR: u8 = 3; pub const SHL: u8 = 4; pub const SHR: u8 = 5;
/// Conditions: overflow, carry, zero. The odd number after each is its opposite.
pub const O: u8 = 0; pub const C: u8 = 2; pub const NC: u8 = 3; pub const Z: u8 = 4; pub const NZ: u8 = 5;

pub struct Asm {
    pub buf: Vec<u8>,
    /// Where `buf` will run.
    pub base: usize,
}

impl Asm {
    pub fn new(base: usize) -> Asm { Asm { buf: Vec::with_capacity(2048), base } }
    pub fn here(&self) -> usize { self.base + self.buf.len() }
    fn b(&mut self, v: u8) { self.buf.push(v); }
    pub fn d(&mut self, v: u32) { self.buf.extend(v.to_le_bytes()); }

    /// Operand size `w` in bytes. `bytes`: a byte register is involved, whose number may need a prefix.
    fn op(&mut self, w: u8, code: &[u8], reg: u8, rm: Rm, bytes: bool) {
        if w == 2 { self.b(0x66); }
        let (x, b) = match rm { R(r) => (0, r), At(b, _) => (0, b), Ix(b, i, ..) => (i, b) };
        let rex = ((w == 8) as u8) << 3 | (reg >> 3) << 2 | (x >> 3) << 1 | b >> 3;
        if rex != 0 || bytes && (reg > 3 && code[0] != 0x0F && !matches!(code[0], 0x80 | 0xC0 | 0xC6 | 0xF6) || matches!(rm, R(4..))) {
            assert!(P == 8, "registre absent en 32 bits");
            self.b(0x40 | rex);
        }
        self.buf.extend(code);
        let reg = (reg & 7) << 3;
        match rm {
            R(r) => self.b(0xC0 | reg | r & 7),
            At(b, disp) => { self.b(size(b, disp) | reg | b & 7); if b & 7 == 4 { self.b(0x24); } self.disp(b, disp); }
            Ix(b, i, s, disp) => { self.b(size(b, disp) | reg | 4); self.b(s << 6 | (i & 7) << 3 | b & 7); self.disp(b, disp); }
        }
    }
    fn disp(&mut self, b: u8, d: i32) { match size(b, d) { 0 => {} 0x40 => self.b(d as u8), _ => self.d(d as u32) } }

    pub fn mov(&mut self, w: u8, to: u8, from: u8) { self.op(w.max(4), &[0x8B], to, R(from), false); }
    pub fn movi(&mut self, to: u8, v: u32) {
        if v == 0 { return self.alu(XOR, 4, to, R(to)); }
        if to > 7 { self.b(0x41); }
        self.b(0xB8 | to & 7);
        self.d(v);
    }
    /// An address, whole.
    pub fn movp(&mut self, to: u8, v: usize) {
        if P == 4 { return self.movi(to, v as u32); }
        self.b(0x48 | to >> 3); self.b(0xB8 | to & 7); self.buf.extend((v as u64).to_le_bytes());
    }
    /// Loads `w` bytes, the rest is cleared.
    pub fn ld(&mut self, w: u8, to: u8, from: Rm) { match w { 1 => self.op(4, &[0x0F, 0xB6], to, from, matches!(from, R(4..))), 2 => self.op(4, &[0x0F, 0xB7], to, from, false), _ => self.op(w, &[0x8B], to, from, false) } }
    pub fn st(&mut self, w: u8, to: Rm, from: u8) { self.op(w, &[0x88 | (w > 1) as u8], from, to, w == 1); }
    pub fn sti(&mut self, w: u8, to: Rm, v: u32) { self.op(w, &[0xC6 | (w > 1) as u8], 0, to, w == 1); self.imm(w, v); }
    fn imm(&mut self, w: u8, v: u32) { match w { 1 => self.b(v as u8), 2 => self.buf.extend((v as u16).to_le_bytes()), _ => self.d(v) } }
    pub fn lea(&mut self, w: u8, to: u8, from: Rm) { self.op(w, &[0x8D], to, from, false); }
    pub fn alu(&mut self, op: u8, w: u8, to: u8, from: Rm) { self.op(w, &[op << 3 | 2 | (w > 1) as u8], to, from, w == 1); }
    pub fn alui(&mut self, op: u8, w: u8, to: Rm, v: u32) {
        if w == 1 { self.op(1, &[0x80], op, to, matches!(to, R(4..))); self.b(v as u8); }
        else if v as i32 >= -128 && (v as i32) < 128 { self.op(w, &[0x83], op, to, false); self.b(v as u8); }
        else { self.op(w, &[0x81], op, to, false); self.imm(w, v); }
    }
    pub fn test(&mut self, w: u8, a: u8, b: u8) { self.op(w, &[0x84 | (w > 1) as u8], b, R(a), w == 1); }
    pub fn testi(&mut self, w: u8, a: Rm, v: u32) { self.op(w, &[0xF6 | (w > 1) as u8], 0, a, w == 1); self.imm(w, v); }
    pub fn sh(&mut self, op: u8, w: u8, to: Rm, n: u8) { self.op(w, &[0xC0 | (w > 1) as u8], op, to, w == 1); self.b(n); }
    /// 1 if the condition holds, else 0.
    pub fn set(&mut self, cc: u8, to: Rm) { self.op(1, &[0x0F, 0x90 | cc], 0, to, true); }
    /// Adds a register to the memory.
    pub fn add_to(&mut self, w: u8, to: Rm, from: u8) { self.op(w, &[0x01], from, to, false); }
    /// `code` with a register and `[base + disp]`, whose distance is always written in full.
    pub fn long(&mut self, w: u8, code: u8, reg: u8, base: u8, disp: i32) { if w == 8 { self.b(0x48); } self.b(code); self.b(0x80 | reg << 3 | base); self.d(disp as u32); }
    pub fn push(&mut self, r: u8) { if r > 7 { self.b(0x41); } self.b(0x50 | r & 7); }
    pub fn pop(&mut self, r: u8) { if r > 7 { self.b(0x41); } self.b(0x58 | r & 7); }
    pub fn ret(&mut self) { self.b(0xC3); }

    /// Jumps forward: give the result to `land`.
    #[must_use]
    pub fn jcc(&mut self, cc: u8) -> usize { self.b(0x0F); self.b(0x80 | cc); self.d(0); self.buf.len() }
    #[must_use]
    pub fn jmp(&mut self) -> usize { self.b(0xE9); self.d(0); self.buf.len() }
    pub fn land(&mut self, from: usize) { let d = (self.buf.len() - from) as u32; self.buf[from - 4..from].copy_from_slice(&d.to_le_bytes()); }
    fn rel(&mut self, to: usize) { let d = to.wrapping_sub(self.here() + 4); self.d(d as u32); }
    pub fn jcc_to(&mut self, cc: u8, to: usize) { self.b(0x0F); self.b(0x80 | cc); self.rel(to); }
    pub fn jmp_to(&mut self, to: usize) { self.b(0xE9); self.rel(to); }
    pub fn call_to(&mut self, to: usize) { self.b(0xE8); self.rel(to); }
    pub fn jmp_m(&mut self, to: Rm) { self.op(4, &[0xFF], 4, to, false); }
    /// Calls the function at that address: the stack is aligned, and has the room the callee expects.
    pub fn call_far(&mut self, f: usize) { self.movp(RAX, f); self.op(4, &[0xFF], 2, R(RAX), false); }
}

/// ModRM mode of a displacement.
fn size(b: u8, d: i32) -> u8 { if d == 0 && b & 7 != 5 { 0 } else if (-128..128).contains(&d) { 0x40 } else { 0x80 } }

#[test]
fn encodings() {
    let mut a = Asm::new(0);
    a.ld(1, RAX, At(RBX, 4)); a.st(2, Ix(RBX, RCX, 3, 0x4000), RDI); a.alu(ADC, 1, RDX, R(RAX)); a.alui(CMP, 4, At(RBP, 0), 300); a.set(C, At(RBX, 1)); a.mov(4, RSI, RAX); a.sh(RCL, 1, R(RAX), 1);
    assert_eq!(a.buf, [0x0F, 0xB6, 0x43, 4, 0x66, 0x89, 0xBC, 0xCB, 0, 0x40, 0, 0, 0x12, 0xD0, 0x81, 0x7D, 0, 0x2C, 1, 0, 0, 0x0F, 0x92, 0x43, 1, 0x8B, 0xF0, 0xC0, 0xD0, 1]);
}
