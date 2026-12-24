//! Reads the code of a game and cuts it into blocks, for the translator.
use crate::{cpu::{cycles, len, mode, official, REL}, COPIER, MAX_CYCLES};

/// Worst case: page-crossing reads and taken branches cost up to two more cycles.
fn cost(op: u8) -> u64 { cycles(op) + if mode(op) == REL || cycles(op) <= 5 && len(op) > 1 { 2 } else { 0 } }

#[derive(Clone, Copy)]
pub struct Ins { pub op: u8, pub pc: u16, pub nx: u16, pub arg: u16 }

/// None for an instruction that stops the processor, or that is not whole in its 8K bank: those run alone.
fn decode(code: &[u8], off: usize, pc: u16) -> Option<Ins> {
    let op = code[off];
    let l = len(op) as usize;
    if !official(op) && matches!(op & 0x9F, 0x02 | 0x12 | 0x92) || (off & 0x1FFF) + l > 0x2000 || off + l > code.len() { return None; }
    let arg = match l { 1 => 0, 2 => code[off + 1] as u16, _ => code[off + 1] as u16 | (code[off + 2] as u16) << 8 };
    Some(Ins { op, pc, nx: pc.wrapping_add(l as u16), arg })
}

/// Never falls through.
pub const fn ends(op: u8) -> bool { matches!(op, 0x00 | 0x20 | 0x40 | 0x4C | 0x60 | 0x6C) }

/// No write moves the program of these.
pub fn still(mapper: u16) -> bool { matches!(mapper, 0 | 355 | 553 | 3 | 13 | 87 | 184 | 185) }

/// Instructions after which the bank being executed or the pending interrupts may have changed.
pub fn may_switch(mapper: u16, i: &Ins) -> bool {
    let store = matches!(i.op, 0x81 | 0x8C | 0x8D | 0x8E | 0x91 | 0x99 | 0x9D | 0x93 | 0x9B | 0x9C | 0x9E | 0x9F)
        || i.op & 7 == 6 && i.op & 0xC0 != 0x80 && len(i.op) == 3
        || i.op & 3 == 3 && i.op & 0xE0 != 0xA0 && (len(i.op) == 3 || i.op & 0xF == 3);
    if matches!(i.op, 0x28 | 0x58) || store && len(i.op) == 3 && matches!(i.arg, 0x2000 | 0x4010 | 0x4014 | 0x4015 | 0x4017) { return true; }
    // The address given to the PPU clocks the interrupt counter of these: same list as `mmc3_clock`.
    if len(i.op) == 3 && i.arg & 0xE006 == 0x2006 && matches!(mapper, 4 | 37 | 47 | 48 | 115 | 116 | 118 | 119 | 176 | 189 | 192 | 250 | 262 | 268 | 512 | 516) { return true; }
    // Here loads switch too.
    if mapper == 234 && len(i.op) == 3 && i.arg >= 0xFE81 { return true; }
    // Lowest register of the board, minus the reach of an index.
    let first = match mapper { COPIER | 5 | 19 | 36 | 79 | 113 | 115 | 116 | 176 | 262 | 512 | 521 | 132 | 133 | 136..=139 | 141 | 143 | 145 | 147 | 150 | 172 | 173 | 178 | 189 | 216 | 240 | 243 => 0x4020, 268 | 515 | 547 | 16 | 34 | 37 | 38 | 41 | 46 | 47 | 80 | 82 | 86 | 140 | 193 | 207 | 246 => 0x5F01, _ => 0x7F01 };
    store && !still(mapper) && (len(i.op) == 2 || i.arg >= first)
}

/// Reads RAM or an immediate and changes nothing but A and the flags.
fn passive(i: &Ins) -> bool {
    let read = matches!(i.op, 0xA5 | 0xAD | 0x24 | 0x2C | 0xC5 | 0xCD | 0xC4 | 0xCC | 0xE4 | 0xEC);
    read && i.arg < 0x2000 || matches!(i.op, 0xA9 | 0xC9 | 0xC0 | 0xE0)
}

pub struct Piece {
    /// Each instruction, with the length of the waiting loop it closes, if any.
    pub code: Vec<(Ins, Option<u64>)>,
    /// Where to go on when the last instruction does not jump, and whether the banks may have moved by then.
    pub next: Option<(u16, bool)>,
    /// Longest time of one turn, in cycles.
    pub time: u8,
}
/// An operand the game rewrites is read when the instruction runs. `fixed`: empty in ROM; in RAM, 0 for those bytes and 255 for the others.
pub fn moving(fixed: &[u8], at: usize, i: &Ins) -> bool { !fixed.is_empty() && fixed[at + 1..at + len(i.op) as usize].contains(&0) }

/// May write over the fixed bytes of the code at `pc`, or anywhere if the operand moves.
fn overwrites(i: &Ins, moving: bool, pc: u16, fixed: &[u8]) -> bool {
    let hit = |a: u16| fixed.get((if a < 0x2000 { a & 0x7FF } else { a }).wrapping_sub(pc) as usize).is_some_and(|&f| f != 0);
    if matches!(i.op, 0x08 | 0x48) { return (0x100..0x200).any(hit); }
    let store = i.op & 0xE0 == 0x80 && i.op & 0x1F != 0x10 && len(i.op) > 1 && mode(i.op) != crate::cpu::IMM;
    let modify = i.op & 0xC0 != 0x80 && (i.op & 7 == 6 || i.op & 3 == 3 && mode(i.op) != crate::cpu::IMM);
    if !store && !modify { return false; }
    if moving || matches!(mode(i.op), crate::cpu::IZX | crate::cpu::IZY) || matches!(i.op, 0x9B | 0x9C | 0x9E | 0x9F) { return true; }
    if i.op & 0x10 == 0 { hit(i.arg) } else if len(i.op) == 2 { (0..0x100).any(hit) } else { (0..0x100).any(|x| hit(i.arg.wrapping_add(x))) }
}

/// One block of the code at `start`, which runs at `pc0`. None if its first instruction has to run alone.
pub fn piece(mapper: u16, bytes: &[u8], start: usize, pc0: u16, fixed: &[u8]) -> Option<Piece> {
    let (mut off, mut pc, mut code, mut idle, mut next, mut turn, mut spent) = (start, pc0, vec![], true, None, 0, 0);
    while off < bytes.len() && (fixed.is_empty() || off - start < fixed.len()) {
        let Some(i) = decode(bytes, off, pc) else { break };
        if !fixed.is_empty() && off - start + len(i.op) as usize > fixed.len() { break; }
        if spent + cost(i.op) > MAX_CYCLES { break; }
        let moving = moving(fixed, off - start, &i);
        // Those the translator knows with an operand that moves.
        if moving && !(matches!(i.op, 0x20 | 0x4C) || i.op & 3 == 1 && i.op != 0x89 || matches!(i.op, 0x84 | 0x86 | 0x8C | 0x8E | 0xA0 | 0xA2 | 0xA4 | 0xA6 | 0xAC | 0xAE | 0xBC | 0xBE | 0xC0 | 0xE0 | 0xC4 | 0xCC | 0xE4 | 0xEC)) { break; }
        spent += cost(i.op);
        turn += cycles(i.op);
        // Waiting on RAM that only an interrupt can change: jump to the next event.
        let target = i.nx.wrapping_add(i.arg as u8 as i8 as u16);
        let wait = (idle && !moving && mode(i.op) == REL && target == pc0).then(|| turn + 1 + ((target ^ i.nx) & 0xFF00 != 0) as u64);
        idle &= passive(&i) && !moving;
        off += len(i.op) as usize;
        pc = i.nx;
        let switch = may_switch(mapper, &i) || moving && (i.op & 0xE0 == 0x80 || mapper == 234);
        next = (!ends(i.op)).then_some((pc, switch));
        code.push((i, wait));
        if ends(i.op) || switch || off & 0x1FFF == 0 || !fixed.is_empty() && overwrites(&i, moving, pc0, fixed) { break; }
    }
    (!code.is_empty()).then_some(Piece { code, next, time: spent as u8 })
}
