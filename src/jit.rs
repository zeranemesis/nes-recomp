//! Games turned into native code, in memory, as they are played.
//! Nothing is written to the disk, and no instruction of a game is ever interpreted: even alone, next to an event, it is translated first.
//! RBX: the console. ESI, EDI, EBP: A, X, Y. The clock and the flags stay in the console.
use crate::{asm::*, blocks::{self, moving, piece, Ins, Piece}, cpu::*, Nes, MAX_CYCLES, WRAM};
use std::{collections::HashMap, mem::offset_of};

pub const CODE: usize = 16 << 20;

#[cfg(windows)]
unsafe fn executable() -> *mut u8 {
    #[cfg_attr(windows, link(name = "kernel32"))]
    extern "system" { fn VirtualAlloc(at: usize, size: usize, kind: u32, how: u32) -> *mut u8; }
    VirtualAlloc(0, CODE, 0x3000, 0x40)
}
#[cfg(windows)]
unsafe fn give_back(p: *mut u8) {
    #[cfg_attr(windows, link(name = "kernel32"))]
    extern "system" { fn VirtualFree(at: *mut u8, size: usize, kind: u32) -> i32; }
    VirtualFree(p, 0, 0x8000);
}
#[cfg(not(windows))]
unsafe fn executable() -> *mut u8 {
    extern "C" { fn mmap(at: usize, size: usize, how: i32, flags: i32, fd: i32, off: isize) -> *mut u8; }
    let p = mmap(0, CODE, 7, 0x22, -1, 0);
    if p as isize == -1 { std::ptr::null_mut() } else { p }
}
#[cfg(not(windows))]
unsafe fn give_back(p: *mut u8) { extern "C" { fn munmap(at: *mut u8, size: usize) -> i32; } munmap(p, CODE); }

/// Functions called from the native code: the console, one number, and a number back.
macro_rules! far { ($($(#[$doc:meta])* $name:ident($n:ident, $v:ident) $body:block)*) => { $(
    $(#[$doc])*
    #[cfg(target_arch = "x86_64")]
    extern "win64" fn $name($n: &mut Nes, $v: u32) -> u32 $body
    #[cfg(target_arch = "x86")]
    extern "fastcall" fn $name($n: &mut Nes, $v: u32) -> u32 $body
)* } }
#[cfg(target_arch = "x86_64")]
type Enter = extern "win64" fn(usize, *mut Nes);
#[cfg(target_arch = "x86_64")]
type Far = extern "win64" fn(&mut Nes, u32) -> u32;
#[cfg(target_arch = "x86")]
type Enter = extern "fastcall" fn(usize, *mut Nes);
#[cfg(target_arch = "x86")]
type Far = extern "fastcall" fn(&mut Nes, u32) -> u32;

/// The processor first reads the address without its carry: that acknowledges some interrupts.
fn first(n: &mut Nes, base: u16, a: u16, read: bool) {
    if (0x2000..0x4100).contains(&base) && (!read || (a ^ base) & 0xFF00 != 0) {
        let first = base & 0xFF00 | a & 0xFF;
        if first < 0x4018 { n.rd_far(first); }
    }
}
far! {
    /// `v`: the address, and from bit 16 the one before indexing.
    read(n, v) { let (a, base) = (v as u16, (v >> 16) as u16); first(n, base, a, true); n.rd_far(a) as u32 }
    /// A load by its whole address: some boards switch banks then.
    read_odd(n, v) { let a = v as u16; let v = n.rd_far(a); n.odd_rd(a, v) as u32 }
    /// Only the reading that comes before.
    touch(n, v) { first(n, (v >> 16) as u16, v as u16, true); 0 }
    write(n, v) { n.wr_far(v as u16, (v >> 16) as u8); 0 }
    /// `v`: the address before indexing, the index, the value.
    write_at(n, v) { let base = v as u16; let a = base.wrapping_add((v >> 16 & 0xFF) as u16); first(n, base, a, false); n.wr_far(a, (v >> 24) as u8); 0 }
    /// `v`: the address before indexing, the index, the instruction.
    modify_at(n, v) {
        let (base, op) = (v as u16, (v >> 24) as u8);
        let a = base.wrapping_add((v >> 16 & 0xFF) as u16);
        if matches!(mode(op), ABX | ABY | IZY) { first(n, base, a, false); }
        n.modify_far(op, a) as u32
    }
    /// SHY, SHX, SHA, TAS: `v` is the address before indexing, then the instruction.
    odd_store(n, v) { n.store_high((v >> 16) as u8, v as u16); 0 }
    idle(n, len) { n.idle(len as u64); 0 }
    brk(n, back) { n.trap(back as u16); n.pc as u32 }
    rti(n, _v) { n.back(); n.pc as u32 }
    php(n, _v) { n.push_flags(); 0 }
    plp(n, _v) { n.pop_flags(); 0 }
    cli(n, _v) { n.allow(); 0 }
    sei(n, _v) { n.refuse(); 0 }
}

macro_rules! field { ($f:ident) => { offset_of!(Nes, $f) as i32 } }
const A: Rm = At(RBX, field!(a)); const X: Rm = At(RBX, field!(x)); const Y: Rm = At(RBX, field!(y)); const SP: Rm = At(RBX, field!(sp)); const PC: Rm = At(RBX, field!(pc));
const NR: Rm = At(RBX, field!(nr)); const ZR: Rm = At(RBX, field!(zr)); const CY: Rm = At(RBX, field!(c)); const V: Rm = At(RBX, field!(v)); const I: Rm = At(RBX, field!(i));
const CYC: i32 = field!(cyc); const LIMIT: i32 = field!(limit); const DUE: Rm = At(RBX, field!(nmi));
const RAM: i32 = field!(ram); const CART: i32 = field!(wram); const BANKS: i32 = field!(prg_map); const WMAP: Rm = At(RBX, field!(wmap)); const LOW: Rm = At(RBX, field!(low));
const RA: u8 = RSI; const RX: u8 = RDI; const RY: u8 = RBP;
const KEPT: [u8; 4] = [RBX, RSI, RDI, RBP];
/// Aligns the stack, with the room the callee expects: from the entry, which kept four registers, and from a shared routine.
const ROOM: u32 = if P == 8 { 40 } else { 12 };

/// Keys are places: one multiplication spreads them enough.
#[derive(Default, Clone, Copy)]
struct Mix(u64);
impl std::hash::Hasher for Mix {
    fn finish(&self) -> u64 { self.0 }
    fn write(&mut self, b: &[u8]) { for &b in b { self.write_u64(b as u64); } }
    fn write_u32(&mut self, v: u32) { self.write_u64(v as u64); }
    fn write_u64(&mut self, v: u64) { self.0 = (self.0 ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29); }
}
type Map<K, V> = HashMap<K, V, std::hash::BuildHasherDefault<Mix>>;

/// Code in RAM: the same place may hold several in turn. `fixed` is 0 for the operands that the game rewrites.
struct Version { bytes: Vec<u8>, fixed: Vec<u8>, entry: u32 }

/// Native code of one game, shared by all the copies of its console.
pub struct Table {
    code: *mut u8, pos: usize,
    /// End of the shared routines, which stay.
    floor: usize,
    /// Program the code was made from, and its board.
    prg: (usize, usize), mapper: u16,
    /// Entries, from the start of `code`, or 0: four for each byte of the program and of the cartridge RAM, one for each 8K window; then those of `place`.
    at: Vec<u32>,
    /// Jumps to blocks that do not exist yet: where to write their distance.
    open: Map<u32, Vec<u32>>,
    /// Blocks of the program seen at $6000.
    low: Map<u32, u32>,
    /// Instructions alone: from the program, then from anywhere, by address and contents.
    one: Map<u32, u32>, any: Map<u64, u32>,
    ram: Map<u32, Vec<Version>>,
    enter: usize, exit: usize, indirect: usize, reader: usize, writer: usize, plain: usize,
    /// Blocks made since the beginning.
    pub made: usize,
}
// The code belongs to the table, and runs only through it.
unsafe impl Send for Table {}
impl Default for Table {
    fn default() -> Table {
        Table { code: std::ptr::null_mut(), pos: 0, floor: 0, prg: (0, 0), mapper: 0, at: vec![], open: Map::default(), low: Map::default(), one: Map::default(), any: Map::default(), ram: Map::default(),
            enter: 0, exit: 0, indirect: 0, reader: 0, writer: 0, plain: 0, made: 0 }
    }
}
impl Drop for Table { fn drop(&mut self) { if !self.code.is_null() { unsafe { give_back(self.code); } } } }

/// Keys of `open` for the blocks of `low`.
const LOWER: u32 = 1 << 31;
/// Room for one more block, whatever it is.
const LONGEST: usize = 1 << 16;

impl Table {
    fn here(&self) -> usize { self.code as usize + self.pos }
    fn write(&mut self, b: &[u8]) -> usize {
        assert!(self.pos + b.len() <= CODE);
        let at = self.here();
        unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), at as *mut u8, b.len()); }
        self.pos += b.len();
        at
    }
    /// Where the native code is, once a first picture was played.
    pub fn start(&self) -> usize { self.code as usize }
    #[cfg(test)]
    pub(crate) fn add(&mut self, f: impl FnOnce(&mut Asm)) -> usize { self.shared(f) }
    fn shared(&mut self, f: impl FnOnce(&mut Asm)) -> usize { let mut a = Asm::new(self.here()); f(&mut a); self.write(&a.buf) }
    /// First of the entries for the code in RAM.
    fn loose(&self) -> usize { (self.prg.1 + 2 * WRAM) * 4 }

    /// Another program: a new game, or the same with other cheat codes.
    fn begin(&mut self, n: &Nes) {
        if self.code.is_null() {
            self.code = unsafe { executable() };
            assert!(!self.code.is_null(), "Windows refuse la memoire executable");
        }
        self.prg = (n.prg.as_ptr() as usize, n.prg.len());
        self.mapper = n.mapper;
        self.at = vec![0; self.loose() + 0x2800];
        // An entry is never at 0: the shared routines come first.
        self.pos = 16;
        self.exit = self.shared(|a| {
            for (r, to) in [(RA, A), (RX, X), (RY, Y)] { a.mov(4, RAX, r); a.st(1, to, RAX); }
            a.alui(ADD, P, R(RSP), ROOM);
            for r in KEPT.iter().rev() { a.pop(*r); }
            a.ret();
        });
        self.enter = self.shared(|a| {
            for r in KEPT { a.push(r); }
            a.alui(SUB, P, R(RSP), ROOM);
            a.mov(P, RBX, RDX);
            for (r, from) in [(RA, A), (RX, X), (RY, Y)] { a.ld(1, r, from); }
            a.jmp_m(R(RCX));
        });
        let (prg, exit, table, code, loose) = (self.prg, self.exit, self.at.as_ptr() as usize, self.code as usize, self.loose());
        // To the address in EAX.
        self.indirect = self.shared(|a| {
            a.st(2, PC, RAX);
            a.alui(CMP, 4, R(RAX), 0x8000);
            let low = a.jcc(C);
            a.mov(4, RCX, RAX); a.sh(SHR, 4, R(RCX), 13); a.alui(AND, 4, R(RAX), 0x1FFF);
            a.alu(ADD, P, RAX, Ix(RBX, RCX, P.ilog2() as u8, BANKS - 4 * P as i32));
            a.lea(P, RCX, Ix(RCX, RAX, 2, -4));
            a.movp(RDX, table);
            let go = a.here();
            a.ld(4, RAX, Ix(RDX, RCX, 2, 0));
            a.test(4, RAX, RAX); a.jcc_to(Z, exit);
            a.movp(RDX, code); a.alu(ADD, P, RAX, R(RDX)); a.jmp_m(R(RAX));
            a.land(low);
            a.alui(CMP, 4, R(RAX), 0x800);
            let own = a.jcc(C);
            a.alui(SUB, 4, R(RAX), 0x6000); a.jcc_to(C, exit);
            a.alui(ADD, 4, R(RAX), 0x800);
            a.land(own);
            a.mov(4, RCX, RAX); a.movp(RDX, table + loose * 4); a.jmp_to(go);
        });
        // Reads at EAX, ECX being the address before indexing, into EAX. The clock is right.
        self.reader = self.shared(|a| {
            a.alui(CMP, 4, R(RAX), 0x8000);
            let rom = a.jcc(NC);
            a.alui(CMP, 4, R(RAX), 0x2000);
            let slow = a.jcc(NC);
            a.alui(AND, 4, R(RAX), 0x7FF); a.ld(1, RAX, Ix(RBX, RAX, 0, RAM)); a.ret();
            a.land(rom);
            a.mov(4, RDX, RAX); a.sh(SHR, 4, R(RDX), 13);
            a.ld(P, RDX, Ix(RBX, RDX, P.ilog2() as u8, BANKS - 4 * P as i32));
            a.alui(CMP, P, R(RDX), prg.1 as u32);
            let other = a.jcc(NC);
            a.alui(AND, 4, R(RAX), 0x1FFF); a.alu(ADD, P, RAX, R(RDX)); a.movp(RDX, prg.0); a.ld(1, RAX, Ix(RDX, RAX, 0, 0)); a.ret();
            a.land(slow); a.land(other);
            a.sh(SHL, 4, R(RCX), 16); a.alu(OR, 4, RAX, R(RCX)); a.mov(4, RDX, RAX);
            a.mov(P, RCX, RBX); a.alui(SUB, P, R(RSP), ROOM); a.call_far(read as Far as usize); a.alui(ADD, P, R(RSP), ROOM); a.ret();
        });
        // Writes DL at EAX: with the reading that comes before, ECX being the address before indexing, or without.
        let mut writer = |indexed: bool| self.shared(|a| {
            a.alui(CMP, 4, R(RAX), 0x2000);
            let far = a.jcc(NC);
            a.alui(AND, 4, R(RAX), 0x7FF); a.st(1, Ix(RBX, RAX, 0, RAM), RDX); a.ret();
            a.land(far);
            // Cartridge RAM without surprises.
            a.alui(CMP, 4, R(RAX), 0x8000);
            let rom = a.jcc(NC);
            a.alui(CMP, 4, R(RAX), 0x6000);
            let ports = a.jcc(C);
            a.alui(CMP, 1, LOW, 0);
            let board = a.jcc(NZ);
            a.push(RAX);
            a.alui(AND, 4, R(RAX), 0x1FFF); a.alu(ADD, P, RAX, WMAP); a.alui(CMP, P, R(RAX), WRAM as u32);
            let none = a.jcc(NC);
            a.st(1, Ix(RBX, RAX, 0, CART), RDX); a.pop(RAX); a.ret();
            a.land(none); a.pop(RAX);
            a.land(rom); a.land(ports); a.land(board);
            if indexed { a.alu(SUB, 4, RAX, R(RCX)); a.sh(SHL, 4, R(RDX), 8); a.ld(1, RAX, R(RAX)); a.alu(OR, 4, RDX, R(RAX)); a.sh(SHL, 4, R(RDX), 16); a.alu(OR, 4, RDX, R(RCX)); }
            else { a.sh(SHL, 4, R(RDX), 16); a.alu(OR, 4, RDX, R(RAX)); }
            a.mov(P, RCX, RBX); a.alui(SUB, P, R(RSP), ROOM); a.call_far(if indexed { write_at } else { write } as Far as usize); a.alui(ADD, P, R(RSP), ROOM); a.ret();
        });
        (self.writer, self.plain) = (writer(true), writer(false));
        self.floor = self.pos;
        self.clear();
    }
    /// Forgets every block.
    fn forget(&mut self) {
        self.pos = self.floor;
        self.at.fill(0);
        self.clear();
    }
    fn clear(&mut self) {
        self.open.clear(); self.low.clear(); self.one.clear(); self.any.clear(); self.ram.clear();
    }

    fn enter(&self, n: &mut Nes, entry: usize) {
        // Sound: `entry` was written by `make`, for this layout of `Nes`, and the program it reads is the one of `n`.
        unsafe { std::mem::transmute::<usize, Enter>(self.enter)(entry, n); }
    }
    /// Longest time of a block, kept before its entry.
    fn time(&self, entry: u32) -> u64 { unsafe { *self.code.add(entry as usize - 1) as u64 } }

    /// Goes on from where the console is, until native code has nowhere to go. `Nes::service` was called if it had to.
    pub(crate) fn run(&mut self, n: &mut Nes) {
        if self.prg != (n.prg.as_ptr() as usize, n.prg.len()) { self.begin(n); }
        if self.pos + LONGEST > CODE { self.forget(); }
        if n.limit != 0 {
            if let Some(entry) = self.block(n) {
                // `limit` keeps room for the longest block: this one may be short enough.
                if n.cyc < n.limit || n.cyc + self.time(entry) <= n.next { return self.enter(n, self.code as usize + entry as usize + CHECK); }
            }
        }
        self.alone(n);
    }

    /// Entry of the block where the console is.
    fn block(&mut self, n: &Nes) -> Option<u32> {
        let (pc, off) = (n.pc, n.code_offset());
        if off < self.prg.1 {
            let seen = if pc >= 0x8000 { self.at[off * 4 + (pc as usize >> 13 & 3)] } else { self.low.get(&(off as u32)).copied().unwrap_or(0) };
            if seen != 0 { return Some(seen); }
            let p = piece(n.mapper, n.prg, off, pc, &[])?;
            let e = self.make(&p, pc, &[], &[], Some(off), false);
            let key = if pc >= 0x8000 { let k = off * 4 + (pc as usize >> 13 & 3); self.at[k] = e; k as u32 } else { self.low.insert(off as u32, e); LOWER | off as u32 };
            for site in self.open.remove(&key).unwrap_or_default() {
                let d = e.wrapping_sub(site + 4);
                unsafe { (self.code.add(site as usize) as *mut u32).write_unaligned(d); }
            }
            return Some(e);
        }
        if pc >= 0x8000 { return None; }
        let memory = n.memory(pc);
        if memory.is_empty() { return None; }
        let slot = self.loose() + crate::place(pc);
        let list = self.ram.entry(pc as u32).or_default();
        if let Some(v) = list.iter().find(|v| n.same(pc, &v.bytes, &v.fixed)) { self.at[slot] = v.entry; return Some(v.entry); }
        // 255 instructions at most fit in a block.
        let window = memory.len().min(MAX_CYCLES as usize * 3);
        let mut p = piece(n.mapper, memory, 0, pc, &vec![255; window])?;
        let long = |p: &Piece| p.code.iter().map(|(i, _)| len(i.op) as usize).sum::<usize>();
        let mut bytes = memory[..long(&p)].to_vec();
        let mut fixed = vec![255; bytes.len()];
        // The same instructions as before with other operands: the game rewrites those.
        let ops = |b: &[u8]| { let mut at = 0; std::iter::from_fn(move || { let op = *b.get(at)?; at += len(op) as usize; Some(op) }).collect::<Vec<_>>() };
        if let Some(k) = list.iter().position(|v| v.bytes.len() == bytes.len() && ops(&v.bytes) == ops(&bytes)) {
            let old = &list[k];
            for (k, f) in fixed.iter_mut().enumerate() { if old.fixed[k] == 0 || old.bytes[k] != bytes[k] { *f = 0; } }
            if let Some(q) = piece(n.mapper, memory, 0, pc, &fixed) {
                p = q;
                bytes.truncate(long(&p)); fixed.truncate(long(&p));
                list.remove(k);
            } else { fixed.fill(255); }
        }
        // shortcut: 64 versions of the code at one address, raise it if a game loads more there.
        if list.len() >= 64 { list.remove(0); }
        let entry = self.make(&p, pc, &bytes, &fixed, None, false);
        self.ram.get_mut(&(pc as u32)).expect("liste").push(Version { bytes, fixed, entry });
        self.at[slot] = entry;
        Some(entry)
    }

    /// One instruction, then back: next to an event, astride two banks, or where the memory is not plain.
    pub fn alone(&mut self, n: &mut Nes) {
        if self.prg != (n.prg.as_ptr() as usize, n.prg.len()) { self.begin(n); }
        if self.pos + LONGEST > CODE { self.forget(); }
        let (pc, off) = (n.pc, n.code_offset());
        let known = pc >= 0x8000 && off < self.prg.1 && off & 0x1FFF < 0x1FFE;
        let key = if known { (off * 4 + (pc as usize >> 13 & 3)) as u32 } else { 0 };
        if known { if let Some(&e) = self.one.get(&key) { return self.enter(n, self.code as usize + e as usize); } }
        let op = n.rd_far(pc);
        let arg = match len(op) { 1 => 0, 2 => n.rd_far(pc.wrapping_add(1)) as u16, _ => n.rd_far(pc.wrapping_add(1)) as u16 | (n.rd_far(pc.wrapping_add(2)) as u16) << 8 };
        let name = (pc as u64) << 32 | (op as u64) << 16 | arg as u64;
        let e = match self.any.get(&name) {
            Some(&e) if !known => e,
            _ => {
                let i = Ins { op, pc, nx: pc.wrapping_add(len(op)), arg };
                let e = self.make(&Piece { next: (!blocks::ends(op)).then_some((i.nx, true)), code: vec![(i, None)], time: 0 }, pc, &[], &[], None, true);
                if known { self.one.insert(key, e); } else { self.any.insert(name, e); }
                e
            }
        };
        self.enter(n, self.code as usize + e as usize);
    }

    /// Translates. `from`: place in the program, unless the code is in RAM or `alone`.
    fn make(&mut self, p: &Piece, pc: u16, bytes: &[u8], fixed: &[u8], from: Option<usize>, alone: bool) -> u32 {
        self.made += 1;
        self.write(&[p.time]);
        let mut t = Tr { a: Asm::new(self.here()), late: 0, live: ALL, i: p.code[0].0, pc, from, alone, table: self, sites: vec![], port: false, outs: vec![] };
        if !alone { t.check(bytes, fixed); }
        // What later instructions may still look at.
        let mut live = vec![ALL; p.code.len() + 1];
        for k in (0..p.code.len()).rev() { let i = &p.code[k].0; let (uses, sets) = flags(i.op); if port(i) || !alone && moving(fixed, (i.pc - pc) as usize, i) { live[k + 1] = ALL; } live[k] = live[k + 1] & !sets | uses; }
        let mut open = true;
        for (k, &(i, wait)) in p.code.iter().enumerate() {
            (t.i, t.live) = (i, live[k + 1]);
            t.late += cycles(i.op) as u32;
            t.port = false;
            open = t.one(moving(fixed, (i.pc - pc) as usize * !alone as usize, &i), wait);
            debug_assert!(!t.port || port(&i) || moving(fixed, (i.pc - pc) as usize, &i) || blocks::ends(i.op) || i.op & 0x1F == 0x10);
            if t.port && open && k + 1 < p.code.len() {
                t.settle();
                t.a.alui(CMP, 4, DUE, 0);
                let out = t.a.jcc(NZ);
                t.outs.push((out, t.a.here(), i.nx));
            }
        }
        if let (true, Some((to, moved))) = (open, p.next) { t.settle(); t.link(to, moved); }
        for (out, back, to) in std::mem::take(&mut t.outs) {
            t.a.land(out);
            let stop = t.busy();
            t.a.jmp_to(back);
            t.a.land(stop.0); t.a.land(stop.1);
            t.a.sti(2, PC, to as u32);
            let exit = t.table.exit;
            t.a.jmp_to(exit);
        }
        let Tr { a, sites, .. } = t;
        let entry = self.pos as u32;
        self.write(&a.buf);
        for (key, at) in sites { self.open.entry(key).or_default().push(entry + at as u32); }
        entry
    }
}

/// Flags: sign and zero, carry, overflow.
const S: u8 = 1; const CARRY: u8 = 2; const OVER: u8 = 4; const ALL: u8 = 7;
/// Those an instruction needs, and those it always replaces.
fn flags(op: u8) -> (u8, u8) {
    match op {
        0x18 | 0x38 => (0, CARRY), 0xB8 => (0, OVER),
        0x24 | 0x2C => (0, S | OVER),
        0x6B => (CARRY, ALL), 0xEB => (CARRY, ALL),
        0x0B | 0x2B | 0x4B | 0xCB => (0, S | CARRY),
        0xC0 | 0xC4 | 0xCC | 0xE0 | 0xE4 | 0xEC => (0, S | CARRY),
        0x88 | 0xC8 | 0xCA | 0xE8 | 0x8A | 0x98 | 0xA8 | 0xAA | 0xBA | 0x68 | 0xA0 | 0xA2 | 0xA4 | 0xA6 | 0xAC | 0xAE | 0xB4 | 0xB6 | 0xBC | 0xBE | 0xAB => (0, S),
        0x0A | 0x4A => (0, S | CARRY), 0x2A | 0x6A => (CARRY, S | CARRY),
        0x89 | 0x9A | 0x48 | 0xEA | 0xD8 | 0xF8 => (0, 0),
        _ if op & 0xE3 == 0x81 || matches!(op, 0x84 | 0x86 | 0x8C | 0x8E | 0x94 | 0x96) => (0, 0),
        _ if op & 3 == 1 => match op >> 5 { 3 | 7 => (CARRY, ALL), 6 => (0, S | CARRY), _ => (0, S) },
        _ if op & 7 == 6 && op & 0xC0 != 0x80 => match op >> 5 { 0 | 2 => (0, S | CARRY), 1 | 3 => (CARRY, S | CARRY), _ => (0, S) },
        _ => (ALL, 0),
    }
}

/// May touch something else than plain memory: the block may have to stop after it.
fn port(i: &Ins) -> bool {
    match mode(i.op) { IMP => matches!(i.op, 0x28 | 0x58 | 0x78), IZX | IZY => true, ABS => i.arg >= 0x2000, ABX | ABY => i.arg > 0x1F00 || matches!(i.op, 0x9B | 0x9C | 0x9E | 0x9F), _ => false }
}

/// Bytes of the check at the start of a block, which Rust jumps over.
const CHECK: usize = if P == 8 { 14 + 6 + 7 + 6 } else { 24 + 6 + 7 + 6 };

struct Tr<'a> { a: Asm, /** Clocks not counted yet. */ late: u32, live: u8, i: Ins, pc: u16, from: Option<usize>, alone: bool, table: &'a Table, sites: Vec<(u32, usize)>,
    /// This instruction may have met a port: an interrupt may wait from there on. Where the block leaves then, and comes back if nothing does.
    port: bool, outs: Vec<(usize, usize, u16)> }
impl Tr<'_> {
    /// Is there time for a block, and nothing to do first? Then, for code in RAM, is it still the same?
    fn check(&mut self, bytes: &[u8], fixed: &[u8]) {
        let a = &mut self.a;
        let start = a.here();
        // Long distances, for a constant length.
        for k in 0..8 / P as i32 {
            a.long(P, 0x8B, RAX, RBX, CYC + k * 4);
            a.long(P, if k == 0 { 0x3B } else { 0x1B }, RAX, RBX, LIMIT + k * 4);
        }
        let late = a.jcc(NC);
        a.long(4, 0x83, CMP, RBX, field!(nmi)); a.buf.push(0);
        let busy = a.jcc(NZ);
        debug_assert_eq!(a.here() - start, CHECK);
        let body = a.here();
        let mut bad = vec![];
        if !bytes.is_empty() {
            // Same memory as `Nes::memory`.
            let (base, at) = if self.pc < 0x2000 { (RBX, RAM + self.pc as i32) } else {
                a.ld(P, RCX, WMAP); a.alui(CMP, P, R(RCX), WRAM as u32); bad.push(a.jcc(NC));
                a.alu(ADD, P, RCX, R(RBX));
                (RCX, CART + (self.pc & 0x1FFF) as i32)
            };
            let mut k = 0;
            while k < bytes.len() {
                let w = match bytes.len() - k { 4.. => 4, 2.. => 2, _ => 1 };
                let word = |b: &[u8]| b[k..k + w].iter().rev().fold(0, |v, &b| v << 8 | b as u32);
                let (want, mask, full) = (word(bytes) & word(fixed), word(fixed), u32::MAX >> (32 - 8 * w as u32));
                if mask == full { a.alui(CMP, w as u8, At(base, at + k as i32), want); bad.push(a.jcc(NZ)); }
                else if mask != 0 { a.ld(w as u8, RAX, At(base, at + k as i32)); a.alui(AND, 4, R(RAX), mask); a.alui(CMP, 4, R(RAX), want); bad.push(a.jcc(NZ)); }
                k += w;
            }
        }
        let go = a.jmp();
        // Out of the way.
        a.land(busy);
        let stop = self.busy();
        let a = &mut self.a;
        a.jmp_to(body);
        a.land(stop.0); a.land(stop.1); a.land(late);
        for b in bad { a.land(b); }
        a.sti(2, PC, self.pc as u32);
        a.jmp_to(self.table.exit);
        a.land(go);
    }

    /// Something waits: jumps to be landed if it must be seen to. Interrupts that are forbidden change nothing.
    fn busy(&mut self) -> (usize, usize) {
        self.a.testi(4, DUE, 0xFFFF_00FF);
        let stop = self.a.jcc(NZ);
        self.a.alui(CMP, 1, I, 0);
        (stop, self.a.jcc(Z))
    }

    fn settle(&mut self) { let n = std::mem::take(&mut self.late); if n > 0 { self.count(n); } }
    fn count(&mut self, n: u32) { self.a.alui(ADD, P, At(RBX, CYC), n); if P == 4 { self.a.alui(ADC, 4, At(RBX, CYC + 4), 0); } }
    /// One more clock if indexing `base` by `r` leaves its page.
    fn cross(&mut self, base: u16, r: u8) {
        if base & 0xFF == 0 { return; }
        self.a.lea(4, RAX, At(r, (base & 0xFF) as i32)); self.a.sh(SHR, 4, R(RAX), 8);
        self.count_rax();
    }
    fn count_rax(&mut self) {
        if self.late > 0 { let n = std::mem::take(&mut self.late); self.a.alui(ADD, 4, R(RAX), n); }
        self.a.add_to(P, At(RBX, CYC), RAX);
        if P == 4 { self.a.alui(ADC, 4, At(RBX, CYC + 4), 0); }
    }
    /// Calls Rust with the console and EDX.
    fn far(&mut self, f: Far) { self.port = true; self.a.mov(P, RCX, RBX); self.a.call_far(f as usize); }
    fn far_with(&mut self, f: Far, v: u32) { self.a.movi(RDX, v); self.far(f); }

    /// Sign and zero from AL, CL or DL.
    fn nz(&mut self, r: u8) { if self.live & S != 0 { self.a.st(1, NR, r); self.a.st(1, ZR, r); } }
    fn set(&mut self, flag: u8, cc: u8, to: Rm) { if self.live & flag != 0 { self.a.set(cc, to); } }
    /// The carry of the console into that of the processor, through DL.
    fn carry(&mut self) { self.a.ld(1, RDX, CY); self.a.alui(ADD, 1, R(RDX), 0xFF); }

    fn index(&self) -> u8 { if matches!(mode(self.i.op), ZPY | ABY | IZY) { RY } else { RX } }
    /// Bank of the program holding `at` for sure while this block runs.
    fn known(&self, at: u16) -> Option<usize> {
        let from = self.from.filter(|_| at >= 0x8000)?;
        if at >> 13 == self.pc >> 13 { return Some((from & !0x1FFF) + (at & 0x1FFF) as usize); }
        None
    }
    /// The operand, when it is in the RAM of the console. Uses RCX.
    fn in_ram(&mut self) -> Option<Rm> {
        let (arg, r) = (self.i.arg, self.index());
        Some(match mode(self.i.op) {
            ZP => At(RBX, RAM + arg as i32),
            ABS if arg < 0x2000 => At(RBX, RAM + (arg & 0x7FF) as i32),
            ZPX | ZPY => { self.a.mov(4, RCX, r); self.a.alui(ADD, 1, R(RCX), arg as u32); Ix(RBX, RCX, 0, RAM) }
            ABX | ABY if arg < 0x1F00 || arg == 0x1F00 => {
                let low = (arg & 0x7FF) as i32;
                if low <= 0x700 { return Some(Ix(RBX, r, 0, RAM + low)); }
                self.a.lea(4, RCX, At(r, low)); self.a.alui(AND, 4, R(RCX), 0x7FF);
                Ix(RBX, RCX, 0, RAM)
            }
            _ => return None,
        })
    }
    /// The pointer of an indirect access in ECX.
    fn pointer(&mut self) {
        let arg = self.i.arg as u8;
        if mode(self.i.op) == IZY && arg != 0xFF { return self.a.ld(2, RCX, At(RBX, RAM + arg as i32)); }
        if mode(self.i.op) == IZY { self.a.movi(RAX, 0xFF); } else { self.a.mov(4, RAX, RX); self.a.alui(ADD, 1, R(RAX), arg as u32); }
        self.pointer_at();
    }
    /// The same from the place in AL.
    fn pointer_at(&mut self) {
        self.a.ld(1, RCX, Ix(RBX, RAX, 0, RAM)); self.a.alui(ADD, 1, R(RAX), 1);
        self.a.ld(1, RAX, Ix(RBX, RAX, 0, RAM)); self.a.sh(SHL, 4, R(RAX), 8); self.a.alu(OR, 4, RCX, R(RAX));
    }
    /// The address of the operand in EAX, the one before indexing in ECX, where it comes from already.
    fn indexed(&mut self) { let r = self.index(); self.a.lea(4, RAX, Ix(RCX, r, 0, 0)); self.a.ld(2, RAX, R(RAX)); }
    /// The operand that moves in EAX.
    fn operand(&mut self) {
        let w = len(self.i.op) as u8 - 1;
        let at = self.i.pc.wrapping_add(1);
        // `check` left the bank as it was.
        if at < 0x2000 { self.a.ld(w, RAX, At(RBX, RAM + at as i32)); }
        else { self.a.ld(P, RAX, WMAP); self.a.ld(w, RAX, Ix(RBX, RAX, 0, CART + (at & 0x1FFF) as i32)); }
    }

    /// The value the instruction reads, in EAX.
    fn load(&mut self, moving: bool) {
        let (op, arg, m) = (self.i.op, self.i.arg, mode(self.i.op));
        let r = self.index();
        if moving {
            self.operand();
            match m {
                IMM => return,
                ZP => { self.a.ld(1, RAX, Ix(RBX, RAX, 0, RAM)); return; }
                ZPX | ZPY => { self.a.mov(4, RCX, r); self.a.alu(ADD, 1, RAX, R(RCX)); }
                ABS => { self.settle(); self.a.mov(4, RCX, RAX); }
                IZX | IZY => {
                    if m == IZX { self.a.mov(4, RCX, RX); self.a.alu(ADD, 1, RAX, R(RCX)); }
                    self.pointer_at();
                    if m == IZX { self.settle(); self.a.mov(4, RAX, RCX); } else { self.crossing(r); self.indexed(); }
                }
                _ => { self.a.mov(4, RCX, RAX); self.crossing(r); self.indexed(); }
            }
            self.port = true; let to = self.table.reader;
            return self.a.call_to(to);
        }
        if m == IMM { return self.a.movi(RAX, arg as u32 & 0xFF); }
        // Loads that some boards see.
        let odd = matches!(self.table.mapper, 234 | 547) && (arg >= 0xFE81 || arg & 0xFEFF == 0xDC00) && matches!(m, ABS | ABX | ABY);
        if matches!(m, ABX | ABY) { self.cross(arg, r); }
        if odd {
            self.settle();
            self.a.movi(RCX, arg as u32);
            if m == ABS { self.a.movi(RDX, arg as u32); } else { self.indexed(); self.a.mov(4, RDX, RAX); }
            return self.far(read_odd);
        }
        if let Some(from) = self.in_ram() { return self.a.ld(1, RAX, from); }
        let low = (arg & 0x1FFF) as i32;
        match m {
            ABS if arg >= 0x8000 => {
                if let Some(at) = self.known(arg) { let v = unsafe { *(self.table.prg.0 as *const u8).add(at) }; return self.a.movi(RAX, v as u32); }
                self.settle();
                self.a.movi(RAX, arg as u32); self.a.mov(4, RCX, RAX);
                self.port = true; let to = self.table.reader; self.a.call_to(to);
            }
            ABS if arg >= 0x6000 => {
                self.settle();
                self.a.ld(P, RAX, WMAP); self.a.alui(CMP, P, R(RAX), WRAM as u32);
                let far = self.a.jcc(NC);
                self.a.ld(1, RAX, Ix(RBX, RAX, 0, CART + low));
                let done = self.a.jmp();
                self.a.land(far);
                self.far_with(read, arg as u32 | (arg as u32) << 16);
                self.a.land(done);
            }
            ABS => { self.settle(); self.far_with(read, arg as u32 | (arg as u32) << 16); }
            ABX | ABY => {
                if let (Some(at), true) = (self.known(arg), low <= 0x1F00) { self.a.movp(RCX, self.table.prg.0 + at); return self.a.ld(1, RAX, Ix(RCX, r, 0, 0)); }
                self.settle();
                self.a.movi(RCX, arg as u32); self.indexed();
                self.port = true; let to = self.table.reader; self.a.call_to(to);
            }
            _ => {
                self.pointer();
                if m == IZX { self.settle(); self.a.mov(4, RAX, RCX); } else { self.crossing(r); self.indexed(); }
                self.port = true; let to = self.table.reader; self.a.call_to(to);
            }
        }
        debug_assert!(op & 0x1F != 0x10);
    }
    /// As `cross`, for the address in ECX. Everything is counted afterwards.
    fn crossing(&mut self, r: u8) {
        self.a.ld(1, RAX, R(RCX)); self.a.alu(ADD, 4, RAX, R(r)); self.a.sh(SHR, 4, R(RAX), 8);
        self.count_rax();
    }

    /// Stores the register `v`.
    fn store(&mut self, moving: bool, v: u8) {
        let (arg, m, r) = (self.i.arg, mode(self.i.op), self.index());
        if !moving { if let Some(to) = self.in_ram() { self.a.mov(4, RAX, v); return self.a.st(1, to, RAX); } }
        self.settle();
        self.port = true;
        let (writer, plain) = (self.table.writer, self.table.plain);
        if moving {
            self.operand();
            match m {
                ZP => { self.a.mov(4, RDX, v); return self.a.st(1, Ix(RBX, RAX, 0, RAM), RDX); }
                ZPX | ZPY => { self.a.mov(4, RCX, r); self.a.alu(ADD, 1, RAX, R(RCX)); self.a.mov(4, RDX, v); return self.a.st(1, Ix(RBX, RAX, 0, RAM), RDX); }
                ABS => {}
                IZX | IZY => { if m == IZX { self.a.mov(4, RCX, RX); self.a.alu(ADD, 1, RAX, R(RCX)); } self.pointer_at(); self.a.mov(4, RAX, RCX); }
                _ => self.a.mov(4, RCX, RAX),
            }
        } else {
            match m { ABS => self.a.movi(RAX, arg as u32), ABX | ABY => self.a.movi(RCX, arg as u32), _ => { self.pointer(); self.a.mov(4, RAX, RCX); } }
        }
        if matches!(m, ABS | IZX) { self.a.mov(4, RDX, v); return self.a.call_to(plain); }
        self.indexed();
        self.a.mov(4, RDX, v);
        self.a.call_to(writer);
    }

    /// The operation of the first five columns, with EAX.
    fn alu(&mut self, group: u8) {
        match group {
            0..=2 => { self.a.alu([OR, AND, XOR][group as usize], 4, RA, R(RAX)); if self.live & S != 0 { self.a.mov(4, RAX, RA); self.nz(RAX); } }
            5 => { self.a.mov(4, RA, RAX); self.nz(RAX); }
            6 => self.compare(RA),
            _ => {
                if group != 3 { self.a.alui(XOR, 4, R(RAX), 0xFF); }
                self.a.mov(4, RCX, RA);
                self.carry();
                self.a.alu(ADC, 1, RCX, R(RAX));
                self.set(CARRY, C, CY); self.set(OVER, O, V);
                self.a.ld(1, RA, R(RCX));
                self.nz(RCX);
            }
        }
    }
    fn compare(&mut self, r: u8) { self.a.mov(4, RCX, r); self.a.alu(SUB, 1, RCX, R(RAX)); self.set(CARRY, NC, CY); self.nz(RCX); }
    /// Shifts, and steps, of AL. Keeps RCX.
    fn modify(&mut self, group: u8) {
        if matches!(group, 1 | 3) { self.carry(); }
        match group {
            0..=3 => { self.a.sh([SHL, RCL, SHR, RCR][group as usize], 1, R(RAX), 1); self.set(CARRY, C, CY); }
            6 => self.a.alui(SUB, 1, R(RAX), 1),
            _ => self.a.alui(ADD, 1, R(RAX), 1),
        }
        self.nz(RAX);
    }
    /// The same in memory; what was written is left in EAX.
    fn modify_memory(&mut self) {
        let (op, arg, m) = (self.i.op, self.i.arg, mode(self.i.op));
        // The operation that follows may need the carry.
        let live = self.live;
        if op & 3 == 3 && op >> 5 == 3 { self.live |= CARRY; }
        if let Some(at) = self.in_ram() {
            self.a.ld(1, RAX, at);
            self.modify(op >> 5);
            self.a.st(1, at, RAX);
        } else {
            self.settle();
            match m { ABS | ABX | ABY => self.a.movi(RCX, arg as u32), _ => self.pointer() }
            self.a.movi(RDX, (op as u32) << 8);
            if matches!(m, ABX | ABY | IZY) { let r = self.index(); self.a.alu(OR, 4, RDX, R(r)); }
            self.a.sh(SHL, 4, R(RDX), 16); self.a.alu(OR, 4, RDX, R(RCX));
            self.far(modify_at);
            self.a.ld(1, RAX, R(RAX));
        }
        self.live = live;
    }

    fn push(&mut self, r: u8) { self.a.ld(1, RCX, SP); self.a.st(1, Ix(RBX, RCX, 0, RAM + 0x100), r); self.a.alui(SUB, 1, SP, 1); }
    /// Into EAX.
    fn pop(&mut self) { self.a.ld(1, RCX, SP); self.a.alui(ADD, 1, R(RCX), 1); self.a.st(1, SP, RCX); self.a.ld(1, RAX, Ix(RBX, RCX, 0, RAM + 0x100)); }

    /// One instruction. False if nothing follows.
    fn one(&mut self, moving: bool, wait: Option<u64>) -> bool {
        let Ins { op, nx, arg, pc } = self.i;
        match op {
            0x00 => { self.settle(); self.far_with(brk, nx.wrapping_add(1) as u32); self.go(); return false; }
            0x20 | 0x4C => {
                self.settle();
                // Read first: what is pushed may land on it.
                if moving { self.operand(); }
                if op == 0x20 {
                    let back = nx.wrapping_sub(1) as u32;
                    self.a.ld(1, RCX, SP);
                    self.a.sti(1, Ix(RBX, RCX, 0, RAM + 0x100), back >> 8); self.a.alui(SUB, 1, R(RCX), 1);
                    self.a.sti(1, Ix(RBX, RCX, 0, RAM + 0x100), back & 0xFF); self.a.alui(SUB, 1, R(RCX), 1);
                    self.a.st(1, SP, RCX);
                }
                if moving {
                    if op == 0x4C {
                        self.a.alui(CMP, 4, R(RAX), pc as u32);
                        let on = self.a.jcc(NZ);
                        self.far_with(idle, 3); self.a.movi(RAX, pc as u32);
                        self.a.land(on);
                    }
                    self.go();
                } else {
                    // Jump to itself = waiting for an interrupt: skip straight to the next event.
                    if op == 0x4C && arg == pc { self.far_with(idle, 3); }
                    self.link(arg, false);
                }
                return false;
            }
            0x40 => { self.settle(); self.far_with(rti, 0); self.go(); return false; }
            0x60 => {
                self.settle();
                self.a.ld(1, RCX, SP);
                self.a.alui(ADD, 1, R(RCX), 1); self.a.ld(1, RAX, Ix(RBX, RCX, 0, RAM + 0x100));
                self.a.alui(ADD, 1, R(RCX), 1); self.a.ld(1, RDX, Ix(RBX, RCX, 0, RAM + 0x100));
                self.a.st(1, SP, RCX);
                self.a.sh(SHL, 4, R(RDX), 8); self.a.lea(4, RAX, Ix(RAX, RDX, 0, 1)); self.a.ld(2, RAX, R(RAX));
                self.go();
                return false;
            }
            0x6C => {
                // Both halves come from the same page.
                self.settle();
                let far = arg & 0xFF00 | arg.wrapping_add(1) & 0xFF;
                if arg < 0x2000 {
                    self.a.ld(1, RAX, At(RBX, RAM + (arg & 0x7FF) as i32)); self.a.ld(1, RCX, At(RBX, RAM + (far & 0x7FF) as i32));
                    self.a.sh(SHL, 4, R(RCX), 8); self.a.alu(OR, 4, RAX, R(RCX));
                } else {
                    self.far_with(read, arg as u32 | (arg as u32) << 16);
                    // Kept in the program counter meanwhile.
                    self.a.st(2, PC, RAX);
                    self.far_with(read, far as u32 | (far as u32) << 16);
                    self.a.sh(SHL, 4, R(RAX), 8); self.a.ld(1, RCX, PC); self.a.alu(OR, 4, RAX, R(RCX));
                }
                self.go();
                return false;
            }
            0x08 => { self.far_with(php, 0); self.port = false; }
            0x28 => { self.settle(); self.far_with(plp, 0); }
            0x58 => { self.settle(); self.far_with(cli, 0); }
            0x78 => { self.settle(); self.far_with(sei, 0); }
            0x48 => { self.a.mov(4, RAX, RA); self.push(RAX); }
            0x68 => { self.pop(); self.a.mov(4, RA, RAX); self.nz(RAX); }
            0x18 | 0x38 => if self.live & CARRY != 0 { self.a.sti(1, CY, (op == 0x38) as u32); },
            0xB8 => if self.live & OVER != 0 { self.a.sti(1, V, 0); },
            0xD8 | 0xF8 => self.a.sti(1, At(RBX, field!(d)), (op == 0xF8) as u32),
            0x88 | 0xC8 | 0xCA | 0xE8 => {
                let r = if matches!(op, 0x88 | 0xC8) { RY } else { RX };
                self.a.lea(4, RAX, At(r, if matches!(op, 0xC8 | 0xE8) { 1 } else { -1 }));
                self.a.ld(1, r, R(RAX)); self.nz(RAX);
            }
            0x8A | 0x98 | 0xA8 | 0xAA => {
                let (to, from) = match op { 0x8A => (RA, RX), 0x98 => (RA, RY), 0xA8 => (RY, RA), _ => (RX, RA) };
                self.a.mov(4, to, from);
                if self.live & S != 0 { self.a.mov(4, RAX, from); self.nz(RAX); }
            }
            0x9A => { self.a.mov(4, RAX, RX); self.a.st(1, SP, RAX); }
            0xBA => { self.a.ld(1, RAX, SP); self.a.mov(4, RX, RAX); self.nz(RAX); }
            0x0A | 0x2A | 0x4A | 0x6A => { self.a.mov(4, RAX, RA); self.modify(op >> 5); self.a.ld(1, RA, R(RAX)); }
            0x24 | 0x2C => {
                self.load(false);
                if self.live & S != 0 { self.a.st(1, NR, RAX); }
                if self.live & OVER != 0 { self.a.mov(4, RCX, RAX); self.a.sh(SHR, 4, R(RCX), 6); self.a.alui(AND, 4, R(RCX), 1); self.a.st(1, V, RCX); }
                if self.live & S != 0 { self.a.alu(AND, 4, RAX, R(RA)); self.a.st(1, ZR, RAX); }
            }
            0x84 | 0x8C | 0x94 => self.store(moving, RY),
            0x86 | 0x8E | 0x96 => self.store(moving, RX),
            0xA0 | 0xA4 | 0xAC | 0xB4 | 0xBC => { self.load(moving); self.a.ld(1, RY, R(RAX)); self.nz(RAX); }
            0xA2 | 0xA6 | 0xAE | 0xB6 | 0xBE => { self.load(moving); self.a.ld(1, RX, R(RAX)); self.nz(RAX); }
            0xC0 | 0xC4 | 0xCC => { self.load(moving); self.compare(RY); }
            0xE0 | 0xE4 | 0xEC => { self.load(moving); self.compare(RX); }
            0x0B | 0x2B => { self.a.alui(AND, 4, R(RA), arg as u32); self.a.mov(4, RAX, RA); self.nz(RAX); if self.live & CARRY != 0 { self.a.sh(SHR, 4, R(RAX), 7); self.a.st(1, CY, RAX); } }
            0x4B => { self.a.mov(4, RAX, RA); self.a.alui(AND, 4, R(RAX), arg as u32); self.modify(2); self.a.ld(1, RA, R(RAX)); }
            0x6B => {
                self.a.mov(4, RAX, RA); self.a.alui(AND, 4, R(RAX), arg as u32); self.modify(3); self.a.ld(1, RA, R(RAX));
                // Carry: bit 6. Overflow: bits 6 and 5 differ.
                self.a.sh(SHR, 4, R(RAX), 5); self.a.mov(4, RCX, RAX); self.a.sh(SHR, 4, R(RCX), 1); self.a.alu(XOR, 4, RAX, R(RCX));
                self.a.alui(AND, 4, R(RCX), 1); self.a.alui(AND, 4, R(RAX), 1);
                self.a.st(1, CY, RCX); self.a.st(1, V, RAX);
            }
            0xAB => { self.a.movi(RAX, arg as u32); self.a.mov(4, RA, RAX); self.a.mov(4, RX, RAX); self.nz(RAX); }
            0xCB => { self.a.mov(4, RCX, RA); self.a.alu(AND, 4, RCX, R(RX)); self.a.alui(SUB, 1, R(RCX), arg as u32); self.set(CARRY, NC, CY); self.a.ld(1, RX, R(RCX)); self.nz(RCX); }
            0x93 | 0x9B | 0x9C | 0x9E | 0x9F => {
                self.settle();
                for (r, to) in [(RA, A), (RX, X), (RY, Y)] { self.a.mov(4, RAX, r); self.a.st(1, to, RAX); }
                if op == 0x93 { self.pointer(); } else { self.a.movi(RCX, arg as u32); }
                self.a.lea(4, RDX, At(RCX, (op as i32) << 16));
                self.far(odd_store);
            }
            0x8B | 0x89 => {}
            0xEB => { self.a.movi(RAX, arg as u32 & 0xFF); self.alu(7); }
            _ if op & 0x1F == 0x10 => {
                match op >> 6 { 0 => self.a.testi(1, NR, 0x80), 1 => self.a.alui(CMP, 1, V, 0), 2 => self.a.alui(CMP, 1, CY, 0), _ => self.a.alui(CMP, 1, ZR, 0) }
                // Z is set when that byte is 0.
                let on = (op >> 5 & 1 != 0) != (op >> 6 == 3);
                let over = self.a.jcc(if on { Z } else { NZ });
                let to = nx.wrapping_add(arg as u8 as i8 as u16);
                let late = self.late;
                self.late += 1 + ((to ^ nx) & 0xFF00 != 0) as u32;
                self.settle();
                if let Some(len) = wait { self.far_with(idle, len as u32); }
                self.link(to, false);
                self.late = late;
                self.a.land(over);
            }
            _ if op & 0xE3 == 0x81 => self.store(moving, RA),
            _ if op & 3 == 1 => { self.load(moving); self.alu(op >> 5); }
            _ if op & 0xE3 == 0x83 => { self.a.mov(4, RDX, RA); self.a.alu(AND, 4, RDX, R(RX)); self.store_dl(); }
            _ if op & 0xE3 == 0xA3 => { self.load(false); self.a.ld(1, RA, R(RAX)); self.a.mov(4, RX, RA); self.nz(RAX); }
            _ if op & 3 == 3 => { self.modify_memory(); self.alu(op >> 5); }
            _ if op & 7 == 6 && op & 0xC0 != 0x80 => self.modify_memory(),
            // NOPs, whose indexed forms still pay the page-cross cycle.
            _ => if matches!(mode(op), ABX | ABY) {
                self.cross(arg, RX);
                if (0x2000..0x4100).contains(&arg) { self.settle(); self.a.movi(RCX, arg as u32); self.indexed(); self.a.sh(SHL, 4, R(RCX), 16); self.a.alu(OR, 4, RAX, R(RCX)); self.a.mov(4, RDX, RAX); self.far(touch); }
            },
        }
        true
    }
    /// SAX: A and X together, in EDX. Never indexed by X, nor a page away.
    fn store_dl(&mut self) {
        let (arg, m) = (self.i.arg, mode(self.i.op));
        if let Some(to) = self.in_ram() { return self.a.st(1, to, RDX); }
        self.settle();
        if m == ABS { self.a.movi(RAX, arg as u32); }
        else { self.pointer(); self.a.mov(4, RAX, RCX); self.a.mov(4, RDX, RA); self.a.alu(AND, 4, RDX, R(RX)); }
        self.port = true;
        let to = self.table.plain;
        self.a.call_to(to);
    }

    /// To the address in EAX.
    fn go(&mut self) {
        if self.alone { self.a.st(2, PC, RAX); let e = self.table.exit; return self.a.jmp_to(e); }
        let to = self.table.indirect; self.a.jmp_to(to);
    }
    /// To a known address. `moved`: the banks may be others by now. Everything is counted.
    fn link(&mut self, to: u16, moved: bool) {
        let exit = self.table.exit;
        if self.alone { self.a.sti(2, PC, to as u32); return self.a.jmp_to(exit); }
        if self.from.is_none() && to == self.pc { let start = self.a.base; return self.a.jmp_to(start); }
        let same = !moved || blocks::still(self.table.mapper);
        // The same bank as this block.
        let near = if let (true, Some(from), true) = (same, self.from, to >> 13 == self.pc >> 13) { Some((from & !0x1FFF) + (to & 0x1FFF) as usize) } else { None };
        let Some(off) = near else { self.a.movi(RAX, to as u32); let go = self.table.indirect; return self.a.jmp_to(go) };
        let (key, seen) = if to >= 0x8000 { let k = off * 4 + (to as usize >> 13 & 3); (k as u32, self.table.at[k]) } else { (LOWER | off as u32, self.table.low.get(&(off as u32)).copied().unwrap_or(0)) };
        if seen != 0 { return self.a.jmp_to(self.table.code as usize + seen as usize); }
        if self.from == Some(off) { let start = self.a.base; return self.a.jmp_to(start); }
        // Leaves until that block exists.
        let site = self.a.jmp();
        self.a.land(site);
        self.sites.push((key, site - 4));
        self.a.sti(2, PC, to as u32);
        self.a.jmp_to(exit);
    }
}
