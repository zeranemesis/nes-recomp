//! nes-recomp <dossier_sortie> <jeu.nes>... : one Rust crate per game, in one workspace so that they share the runtime build.
use nes_recomp::{COPIER, cycles, ends, len, missed, mode, official, load, parse, place, repair, Loose, Misses, Rom, MAX_CYCLES, RAN, REL};
use std::{collections::{BTreeMap, BTreeSet}, fmt::Write, fs, path::{Path, PathBuf}, process::ExitCode};

const MAX_BLOCK: usize = 32;

/// Worst case: page-crossing reads and taken branches cost up to two more cycles.
fn cost(op: u8) -> u64 { cycles(op) + if mode(op) == REL || cycles(op) <= 5 && len(op) > 1 { 2 } else { 0 } }

pub struct Ins { pub op: u8, pub pc: u16, pub nx: u16, pub arg: u16 }

/// `odd`: unofficial instructions too, never those that stop the processor.
fn decode(prg: &[u8], off: usize, pc: u16, odd: bool) -> Option<Ins> {
    let op = prg[off];
    let l = len(op) as usize;
    // An instruction straddling an 8K bank: see `piece`.
    if !official(op) && (!odd || matches!(op & 0x9F, 0x02 | 0x12 | 0x92)) || (off & 0x1FFF) + l > 0x2000 { return None; }
    let arg = match l { 1 => 0, 2 => prg[off + 1] as u16, _ => prg[off + 1] as u16 | (prg[off + 2] as u16) << 8 };
    Some(Ins { op, pc, nx: pc.wrapping_add(l as u16), arg })
}

/// Instructions after which the bank being executed or the pending interrupts may have changed.
fn may_switch(r: &Rom, i: &Ins) -> bool {
    let store = matches!(i.op, 0x81 | 0x8C | 0x8D | 0x8E | 0x91 | 0x99 | 0x9D | 0x93 | 0x9B | 0x9C | 0x9E | 0x9F)
        || i.op & 7 == 6 && i.op & 0xC0 != 0x80 && len(i.op) == 3
        || i.op & 3 == 3 && i.op & 0xE0 != 0xA0 && (len(i.op) == 3 || i.op & 0xF == 3);
    if matches!(i.op, 0x28 | 0x58) || store && len(i.op) == 3 && matches!(i.arg, 0x2000 | 0x4010 | 0x4014 | 0x4015 | 0x4017) { return true; }
    // The address given to the PPU clocks the interrupt counter of these: same list as `mmc3_clock`.
    if len(i.op) == 3 && i.arg & 0xE006 == 0x2006 && matches!(r.mapper, 4 | 37 | 47 | 48 | 115 | 116 | 118 | 119 | 176 | 189 | 192 | 250 | 262 | 268 | 512 | 516) { return true; }
    // Here loads switch too.
    if r.mapper == 234 && len(i.op) == 3 && i.arg >= 0xFE81 { return true; }
    // Lowest register of the board, minus the reach of an index.
    let first = match r.mapper { COPIER | 5 | 19 | 36 | 79 | 113 | 115 | 116 | 176 | 262 | 512 | 521 | 132 | 133 | 136..=139 | 141 | 143 | 145 | 147 | 150 | 172 | 173 | 178 | 189 | 216 | 240 | 243 => 0x4020, 268 | 515 | 547 | 16 | 34 | 37 | 38 | 41 | 46 | 47 | 80 | 82 | 86 | 140 | 193 | 207 | 246 => 0x5F01, _ => 0x7F01 };
    store && !matches!(r.mapper, 0 | 355 | 553 | 3 | 13 | 87 | 184 | 185) && (len(i.op) == 2 || i.arg >= first)
}

/// Several games in one cartridge: no bank is fixed.
fn several(r: &Rom) -> bool { matches!(r.mapper, COPIER | 105 | 176 | 268 | 389 | 516 | 15 | 37 | 47 | 62 | 115 | 153 | 178 | 189 | 190 | 225 | 228 | 232) }

/// PRG offsets where `t` may live when reached from `from` (every bank if unknown), and whether that is certain.
fn resolve(r: &Rom, from: Option<(usize, u16)>, t: u16) -> (Vec<usize>, bool) {
    if t < 0x8000 { return (vec![], false); }
    let (t, size) = (t as usize, r.prg.len());
    if matches!(r.mapper, 0 | 355) || size <= 0x4000 { return (vec![(t - 0x8000) % size], true); }
    let win = window(r);
    if let Some((off, pc)) = from {
        if pc as usize / win == t / win { return (vec![off - pc as usize % win + t % win], true); }
    }
    if matches!(r.mapper, 92 | 180) { if t < 0xC000 { return (vec![t - 0x8000], false); } }
    else if r.mapper == 97 { if t < 0xC000 { return (vec![size - 0x4000 + t - 0x8000], false); } }
    else if !several(r) && win < 0x8000 && t >= 0x10000 - win { return (vec![size - win + t % win], from.is_none()); }
    ((0..size / win).map(|b| b * win + t % win).collect(), false)
}
/// Size of the banks switched by the board.
fn window(r: &Rom) -> usize {
    match r.mapper {
        105 | 168 | 188 | 389 | 515 | 517 | 521 | 553 | 1 | 2 | 10 | 16 | 67 | 68 | 70..=73 | 78 | 89 | 92 | 93 | 94 | 97 | 152 | 153 | 155..=157 | 159 | 178 | 180 | 190 | 225 | 228 | 62 | 232 => 0x4000,
        COPIER | 116 | 176 | 192 | 262 | 268 | 512 | 516 | 547 | 4 | 5 | 9 | 15 | 18 | 19 | 21..=26 | 32 | 33 | 37 | 47 | 48 | 64 | 65 | 69 | 75 | 76 | 80 | 82 | 85 | 88 | 95 | 112 | 115 | 118 | 119 | 151 | 154 | 158 | 189 | 193 | 206 | 207 | 210 | 246 | 250 => 0x2000,
        _ => 0x8000 }.min(r.prg.len())
}

/// Whatever looks like code and was not reached: jumps through tables, places nobody played to.
/// Mistaking data for code only costs room, as a block runs when the game gets there and never otherwise.
fn sweep(r: &Rom, leaders: &BTreeSet<(usize, u16)>, odd: bool) -> Vec<(usize, u16)> {
    let win = window(r);
    let (mut done, mut at) = (vec![false; r.prg.len()], vec![None; r.prg.len().div_ceil(win)]);
    for &(start, pc) in leaders {
        at[start / win] = Some(pc as usize / win * win);
        let mut off = start;
        while let Some(i) = (off < r.prg.len() && !(done[off] && off != start)).then(|| decode(r.prg, off, 0, odd)).flatten() {
            done[off..off + i.nx as usize].fill(true);
            off += i.nx as usize;
            if ends(i.op) { break; }
        }
    }
    let mut out = vec![];
    for (b, known) in at.into_iter().enumerate() {
        // A bank never seen: anywhere the board can put it.
        let w = known.or_else(|| (0x8000..0x10000).step_by(win).find(|&w| resolve(r, None, w as u16).0.contains(&(b * win)))).unwrap_or(0x8000);
        let mut off = b * win;
        while off < ((b + 1) * win).min(r.prg.len()) {
            if done[off] || !plausible(r.prg, off) { off += 1; continue; }
            out.push((off, (w + off % win) as u16));
            while let Some(i) = (off < r.prg.len() && !done[off]).then(|| decode(r.prg, off, 0, false)).flatten() {
                off += i.nx as usize;
                if ends(i.op) { break; }
            }
        }
    }
    out
}

/// Reads RAM or an immediate and changes nothing but A and the flags.
fn passive(i: &Ins) -> bool {
    let read = matches!(i.op, 0xA5 | 0xAD | 0x24 | 0x2C | 0xC5 | 0xCD | 0xC4 | 0xCC | 0xE4 | 0xEC);
    read && i.arg < 0x2000 || matches!(i.op, 0xA9 | 0xC9 | 0xC0 | 0xE0)
}

/// The code from here only waits, and goes back to `start`.
fn waits(prg: &[u8], mut off: usize, mut pc: u16, start: u16) -> bool {
    while let Some(i) = decode(prg, off, pc, false) {
        if mode(i.op) == REL { return i.nx.wrapping_add(i.arg as u8 as i8 as u16) == start; }
        if !passive(&i) { break; }
        off += (i.nx - i.pc) as usize;
        pc = i.nx;
    }
    false
}

fn plausible(prg: &[u8], mut off: usize) -> bool {
    for _ in 0..MAX_BLOCK {
        match decode(prg, off, 0, false) {
            None | Some(Ins { op: 0, .. }) => return false,
            Some(i) if ends(i.op) => return true,
            Some(i) => off += i.nx as usize,
        }
        if off & 0x1FFF == 0 { return true; }
    }
    true
}

/// The game was seen running unofficial instructions. Elsewhere they are a sign of data.
fn odd(r: &Rom, seeds: &[(usize, u16)]) -> bool { seeds.iter().any(|s| r.prg.get(s.0).is_some_and(|&op| !official(op))) }

/// Block starts: PRG offset, CPU address.
fn discover(r: &Rom, seeds: &[(usize, u16)]) -> BTreeSet<(usize, u16)> {
    let odd = odd(r, seeds);
    let mut leaders = BTreeSet::new();
    // Guesses wait until everything certain is known, and yield to it.
    let (mut todo, mut guesses) = (seeds.to_vec(), vec![]);
    let add = |todo: &mut Vec<_>, guesses: &mut Vec<_>, sure: bool, from, t: u16| {
        let (c, known) = resolve(r, from, t);
        if known && sure { todo.extend(c.into_iter().map(|o| (o, t))); }
        else { let one = c.len() == 1; guesses.extend(c.into_iter().filter(|&o| one || plausible(r.prg, o)).map(|o| (o, t))); }
    };
    // Every bank as large as the whole window carries its own vectors.
    let step = if several(r) { 0x10000 } else { 0x8000 };
    let banks = if several(r) || matches!(r.mapper, 96 | 234 | 7 | 11 | 34 | 36 | 38 | 41 | 46 | 66 | 77 | 79 | 86 | 113 | 132 | 133 | 137..=141 | 144 | 147 | 148 | 150 | 177 | 216 | 240..=244) { r.prg.len().div_ceil(step) } else { 1 };
    for b in 0..banks {
        let end = r.prg.len() - b * step;
        for v in [6, 4, 2] {
            let t = u16::from_le_bytes([r.prg[end - v], r.prg[end - v + 1]]);
            add(&mut todo, &mut guesses, true, if banks > 1 { Some((end - 1, 0xFFFF)) } else { None }, t);
        }
    }
    let mut swept = None;
    loop {
        let sure = !todo.is_empty();
        if !sure && guesses.is_empty() && swept.is_none() { swept = Some(sweep(r, &leaders, odd)); }
        let Some((start, pc0)) = todo.pop().or_else(|| guesses.pop()).or_else(|| swept.as_mut()?.pop()) else { break };
        if start >= r.prg.len() || !sure && leaders.range((start, 0)..=(start, 0xFFFF)).next().is_some() || !leaders.insert((start, pc0)) { continue; }
        let (mut off, mut pc) = (start, pc0);
        let mut spent = 0;
        loop {
            if off != start && leaders.contains(&(off, pc)) { break; }
            let Some(i) = decode(r.prg, off, pc, odd) else {
                // After an instruction astride two banks, the code goes on.
                let (op, left) = (r.prg[off], 0x2000 - (off & 0x1FFF));
                if official(op) && !ends(op) && len(op) as usize > left { add(&mut todo, &mut guesses, sure, Some((off, pc)), pc.wrapping_add(len(op) as u16)); }
                break
            };
            spent += cost(i.op);
            if spent > MAX_CYCLES { if sure { &mut todo } else { &mut guesses }.push((off, pc)); break; }
            let here = Some((off, pc));
            if mode(i.op) == REL { add(&mut todo, &mut guesses, sure, here, i.nx.wrapping_add(i.arg as u8 as i8 as u16)); }
            if matches!(i.op, 0x20 | 0x4C) { add(&mut todo, &mut guesses, sure, here, i.arg); }
            off += (i.nx - i.pc) as usize;
            pc = i.nx;
            if i.op == 0x20 || !ends(i.op) && (may_switch(r, &i) || off & 0x1FFF == 0) { add(&mut todo, &mut guesses, sure, here, pc); break; }
            if ends(i.op) { break; }
        }
    }
    leaders
}

pub struct Piece {
    pub start: usize, pub pc: u16,
    /// Each instruction, with the length of the waiting loop it closes, if any.
    pub code: Vec<(Ins, Option<u64>)>,
    /// Address to leave in `pc` when the last instruction does not set it.
    pub next: Option<u16>,
    /// Longest time of one turn, in cycles.
    pub time: u8,
    /// In RAM only: the bytes, and 0 for those the game rewrites, 255 for the others.
    pub bytes: Vec<u8>, pub fixed: Vec<u8>,
}
impl Piece {
    /// The operand is to be read when the instruction runs.
    pub fn moving(&self, i: &Ins) -> bool { if self.fixed.is_empty() { astride(self.start + (i.pc - self.pc) as usize, i.op) } else { moving(&self.fixed, (i.pc - self.pc) as usize, i) } }
}
fn astride(off: usize, op: u8) -> bool { (off & 0x1FFF) + len(op) as usize > 0x2000 }
fn moving(fixed: &[u8], at: usize, i: &Ins) -> bool { !fixed.is_empty() && fixed[at + 1..at + len(i.op) as usize].contains(&0) }

/// May write over the fixed bytes of the code at `pc`, or anywhere if the operand moves.
fn overwrites(i: &Ins, moving: bool, pc: u16, fixed: &[u8]) -> bool {
    let hit = |a: u16| fixed.get((if a < 0x2000 { a & 0x7FF } else { a }).wrapping_sub(pc) as usize).is_some_and(|&f| f != 0);
    if matches!(i.op, 0x08 | 0x48) { return (0x100..0x200).any(hit); }
    if !(matches!(i.op, 0x81 | 0x84..=0x86 | 0x8C..=0x8E | 0x91 | 0x94..=0x96 | 0x99 | 0x9D) || i.op & 7 == 6 && i.op & 0xC0 != 0x80) { return false; }
    if moving || matches!(i.op, 0x81 | 0x91) { return true; }
    if i.op & 0x10 == 0 { hit(i.arg) } else if len(i.op) == 2 { (0..0x100).any(hit) } else { (0..0x100).any(|x| hit(i.arg.wrapping_add(x))) }
}

/// One block. `fixed` is empty in ROM; `cut` tells where another one starts, given whether this one only waits so far.
fn piece(r: &Rom, bytes: &[u8], start: usize, pc0: u16, odd: bool, fixed: &[u8], cut: impl Fn(usize, u16, bool) -> bool) -> Option<Piece> {
    let (mut off, mut pc, mut code, mut idle, mut next, mut turn, mut spent) = (start, pc0, vec![], true, None, 0, 0);
    while off < bytes.len() {
        if off != start && cut(off, pc, idle) { break; }
        let Some(i) = decode(bytes, off, pc, odd) else {
            // Astride two banks: the second one is only known when it runs.
            let op = bytes[off];
            if fixed.is_empty() && official(op) && astride(off, op) && spent + cost(op) <= MAX_CYCLES {
                let nx = pc.wrapping_add(len(op) as u16);
                (spent, next) = (spent + cost(op), (!ends(op) && mode(op) != REL).then_some(nx));
                code.push((Ins { op, pc, nx, arg: 0 }, None));
            }
            break
        };
        // `discover` cuts here too, but may have dropped that place for a surer one.
        if spent + cost(i.op) > MAX_CYCLES { break; }
        spent += cost(i.op);
        turn += cycles(i.op);
        let moving = moving(fixed, off - start, &i);
        // Waiting on RAM that only an interrupt can change: jump to the next event.
        let target = i.nx.wrapping_add(i.arg as u8 as i8 as u16);
        let wait = (idle && !moving && mode(i.op) == REL && target == pc0).then(|| turn + 1 + ((target ^ i.nx) & 0xFF00 != 0) as u64);
        idle &= passive(&i) && !moving;
        off += (i.nx - i.pc) as usize;
        pc = i.nx;
        next = (!ends(i.op) && mode(i.op) != REL).then_some(pc);
        let last = ends(i.op) || may_switch(r, &i) || off & 0x1FFF == 0 || !fixed.is_empty() && overwrites(&i, moving, pc0, fixed);
        code.push((i, wait));
        if last { break; }
    }
    (!code.is_empty()).then_some(Piece { start, pc: pc0, code, next, time: spent as u8, bytes: vec![], fixed: vec![] })
}

/// Blocks in the order of their places: ROM, then RAM where several may share one.
pub fn pieces(r: &Rom, seeds: &[(usize, u16)], seen: &Loose) -> Vec<Piece> {
    let odd = odd(r, seeds);
    // Whatever the address a bank runs at.
    let leaders: BTreeMap<_, _> = discover(r, seeds).into_iter().collect();
    // An interrupt may return inside a waiting loop: that must not cut it, or the wait could no longer be skipped.
    let mut out: Vec<_> = leaders.iter().filter_map(|(&start, &pc0)|
        piece(r, r.prg, start, pc0, odd, &[], |off, pc, idle| leaders.contains_key(&off) && !(idle && waits(r.prg, off, pc, pc0)))).collect();
    // Same instructions at the same address: the operands that differ are rewritten by the game.
    let mut versions = BTreeMap::<_, Vec<&[u8]>>::new();
    for (pc, code) in seen {
        let (mut ops, mut at) = (vec![], 0);
        while at < code.len() { ops.push(code[at]); at += len(code[at]) as usize; }
        versions.entry((*pc, ops)).or_default().push(code);
    }
    let mut loose = BTreeMap::new();
    for ((pc0, _), all) in versions {
        let fixed: Vec<u8> = (0..all[0].len()).map(|k| if all.iter().all(|c| c[k] == all[0][k]) { 255 } else { 0 }).collect();
        // Then a slower version for operands never seen: only the instructions have to be the same.
        let (mut any, mut at) = (vec![0; fixed.len()], 0);
        while at < any.len() { any[at] = 255; at += len(all[0][at]) as usize; }
        for (late, fixed) in [fixed, any].into_iter().enumerate() {
            let mut at = 0;
            while let Some(mut p) = piece(r, &all[0][at..], 0, pc0 + at as u16, false, &fixed[at..], |_, _, _| false) {
                let end = at + p.code.iter().map(|(i, _)| len(i.op) as usize).sum::<usize>();
                (p.start, p.bytes, p.fixed) = (r.prg.len() + place(p.pc), all[0][at..end].to_vec(), fixed[at..end].to_vec());
                at = end;
                loose.insert((p.pc, late, p.bytes.clone(), p.fixed.clone()), p);
            }
        }
    }
    out.extend(loose.into_values());
    out
}

/// `ran`: PRG offsets seen running, whose blocks are made as fast as can be.
pub fn generate(r: &Rom, title: &str, seeds: &[(usize, u16)], seen: &Loose, ran: &BTreeSet<usize>) -> (String, usize) {
    let mut s = String::from("// Genere par nes-recomp, ne pas modifier.\n#![windows_subsystem = \"windows\"]\nuse nes_recomp::{Entry, Nes as N};\n");
    let mut table = String::new();
    let pieces = pieces(r, seeds, seen);
    // Blocks may overlap: whichever is asked, it knows the instructions of all.
    let known: BTreeMap<usize, (&Piece, &Ins)> = pieces.iter().filter(|p| p.bytes.is_empty()).flat_map(|p| p.code.iter().map(move |(i, _)| (p.start + (i.pc - p.pc) as usize, (p, i)))).collect();
    // In RAM, the instructions one by one of all the versions at one place, and the longest.
    let (mut each, mut far) = (String::new(), 0);
    for (k, p) in pieces.iter().enumerate() {
        let Piece { start, pc, code, next, bytes, fixed, .. } = p;
        let rom = bytes.is_empty();
        let x = if !rom || ran.contains(start) { 'x' } else { 'y' };
        // In ROM, places are told from the 8K window the block runs in, `w`.
        let at = |a: u16| if rom { format!("w+{:#x}", (start & 0x1FFF) as u16 + (a - pc)) } else { format!("{a:#x}") };
        let mut body = String::new();
        for (i, wait) in code {
            let moving = p.moving(i);
            if moving { write!(body, "let a=n.{}({});n.{x}::<{:#x}>({},a);", if len(i.op) == 2 { "rd8" } else { "rd16" }, at(i.pc + 1), i.op, at(i.nx)).unwrap(); }
            else { write!(body, "n.{x}::<{:#x}>({},{:#x});", i.op, at(i.nx), i.arg).unwrap(); }
            // Loops back to the block start stay inside the function.
            if mode(i.op) == REL {
                let wait = wait.map(|len| format!("n.idle({len});")).unwrap_or_default();
                let again = if moving || i.nx.wrapping_add(i.arg as u8 as i8 as u16) == *pc { format!("if n.pc=={}&&n.go(){{continue}}", at(*pc)) } else { String::new() };
                write!(body, "if n.pc!={}{{{wait}{again}return}}", at(i.nx)).unwrap();
            }
            if i.op == 0x4C && !moving && if rom { (i.arg ^ pc) & 0x1FFF == 0 } else { i.arg == *pc } { write!(body, "if n.pc=={}&&n.go(){{continue}}", at(*pc)).unwrap(); }
        }
        if let Some(next) = next { write!(body, "n.pc={};", at(*next)).unwrap(); }
        if rom {
            let long: u16 = code.iter().map(|(i, _)| len(i.op)).sum();
            write!(table, "({start:#x},{},b{start:x},{long},o{start:x}),", p.time).unwrap();
            write!(s, "fn b{start:x}(n:&mut N){{let w=n.pc&0xe000;loop{{{body}return}}}}\nfn o{start:x}(n:&mut N)->u16{{match n.pc&0x1fff{{").unwrap();
            for (off, (p, i)) in known.range(start..&(start + long as usize)) {
                let low = off & 0x1FFF;
                if p.moving(i) { write!(s, "{low:#x}=>{{let a=n.{}(n.pc+1);n.z::<{:#x}>(n.pc+{},a)}}", if len(i.op) == 2 { "rd8" } else { "rd16" }, i.op, len(i.op)).unwrap(); }
                else { write!(s, "{low:#x}=>n.z::<{:#x}>(n.pc+{},{:#x}),", i.op, len(i.op), i.arg).unwrap(); }
            }
            s.push_str("_=>n.other()}}\n");
            continue;
        }
        let same = |q: Option<&Piece>| q.is_some_and(|q| q.start == *start);
        if k == 0 || !same(pieces.get(k - 1)) {
            // Several versions: the time of the longest. A function that finds none of them does nothing.
            let time = pieces[k..].iter().take_while(|q| same(Some(q))).map(|q| q.time).max().unwrap();
            write!(s, "fn b{start:x}(n:&mut N){{").unwrap();
            write!(table, "({start:#x},{time},b{start:x},").unwrap();
            (each, far) = (format!("fn o{start:x}(n:&mut N)->u16{{"), 0);
        }
        write!(s, "if n.same({pc:#x},&{bytes:?},&{fixed:?}){{loop{{{body}return}}}}").unwrap();
        write!(each, "if n.same({pc:#x},&{bytes:?},&{fixed:?}){{match n.pc{{").unwrap();
        for (i, _) in code {
            if p.moving(i) { write!(each, "{:#x}=>{{let a=n.{}({:#x});return n.z::<{:#x}>({:#x},a)}}", i.pc, if len(i.op) == 2 { "rd8" } else { "rd16" }, i.pc + 1, i.op, i.nx).unwrap(); }
            else { write!(each, "{:#x}=>return n.z::<{:#x}>({:#x},{:#x}),", i.pc, i.op, i.nx, i.arg).unwrap(); }
        }
        each.push_str("_=>{}}}");
        far = far.max(bytes.len());
        if !same(pieces.get(k + 1)) { write!(s, "}}\n{each}n.other()}}\n").unwrap(); write!(table, "{far},o{start:x}),").unwrap(); }
    }
    writeln!(s, "static BLOCKS:&[Entry]=&[{table}];\nfn main(){{nes_recomp::run(include_bytes!(\"../rom.nes\"),BLOCKS,{title:?})}}").unwrap();
    (s, pieces.len())
}

/// Plays the game alone, interpreted, to find the code that only runs through computed jumps.
/// Four ways of playing, repeatable: the first one leaves the title and runs right, the others press at random.
pub fn explore(rom: &'static [u8], way: u32, pictures: u32) -> Misses {
    let Ok((mut n, table)) = load(rom, &[]) else { return Misses::default() };
    let mut seen = table.misses();
    let mut dice = way.wrapping_mul(0x9E37_79B9) | 1;
    let mut held = 0;
    for f in 0..pictures {
        if f % 12 == 0 {
            dice ^= dice << 13; dice ^= dice >> 17; dice ^= dice << 5;
            // Start now and then, a direction and the two buttons most of the time.
            held = match (way, dice % 16) {
                (0, _) => if f < pictures / 3 { if f % 60 < 12 { 8 } else { (f % 60 > 35 && f % 60 < 48) as u8 } } else { 128 | (f % 48 < 24) as u8 | ((f % 96 < 12) as u8) << 1 },
                (_, 0) => 8, (_, 1) => 4, (_, 2) => 0,
                _ => (1 << (4 + (dice >> 8) % 4)) | (dice >> 16) as u8 & 3,
            };
        }
        n.pad = [held; 4];
        // Other devices: a key at a time, the mouse anywhere.
        (n.keys, n.trigger, n.aim) = (1 << (dice >> 9) % 104, held & 1 != 0, ((dice >> 3) as i32 % 428, (dice >> 12) as i32 % 240));
        n.run_frame(&table, &mut seen);
    }
    seen
}

/// Crate of a game. Long titles are cut, with a checksum, to stay within the path length of Windows.
fn crate_name(path: &Path) -> String {
    let title = path.file_stem().unwrap_or_default().to_string_lossy();
    let mut name: String = title.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    if name.len() > 56 {
        let sum = title.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
        name.truncate(47);
        write!(name, "-{sum:08x}").unwrap();
    }
    format!("nes-{name}")
}

/// Sources the games are compiled with: in `moteur` beside the program once given to someone, above it while developing.
fn home() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    exe.ancestors().skip(1).flat_map(|d| [d.join("moteur"), d.into()]).find(|d| d.join("src/boards.rs").is_file()).unwrap_or_default()
}

/// Workspace shared by the games.
fn workspace(root: &Path) -> std::io::Result<()> {
    let workspace = "[workspace]\nmembers = [\"nes-*\"]\nresolver = \"2\"\n\n[profile.release]\nopt-level = 3\ncodegen-units = 1\nlto = \"fat\"\npanic = \"abort\"\n";
    // No DLL to install: the C runtime goes into the game. Baseline CPU on purpose, so that it runs on every PC.
    let config = "[target.'cfg(target_env = \"msvc\")']\nrustflags = [\"-C\", \"target-feature=+crt-static\"]\n";
    fs::create_dir_all(root.join(".cargo"))?;
    fs::write(root.join("Cargo.toml"), workspace)?;
    fs::write(root.join(".cargo/config.toml"), config)
}

fn build(out: &Path, path: &Path) -> Result<String, String> {
    workspace(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut rom = fs::read(path).map_err(|e| e.to_string())?;
    let title = path.file_stem().ok_or("nom de fichier")?.to_string_lossy();
    // Few headers tell European games apart, but file names do.
    if ["(E)", "(Europe", "(PAL", "(Germany", "(France", "(Spain", "(Italy", "(Sweden", "(Australia"].iter().any(|k| title.contains(k))
        && rom.len() > 16 && rom[7] & 0x0C != 8 { rom[9] |= 1; }
    repair(&mut rom);
    let r = parse(&rom)?;
    let name = crate_name(path);
    let dir = out.join(&name);
    // Code met while playing: during earlier builds, in the launcher, and in the last recompiled game.
    let known = [dir.join("misses.txt"), dir.join("vus.txt"), out.join("target/release").join(format!("{name}.misses.txt"))];
    let lines: BTreeSet<String> = known.iter().flat_map(|f| fs::read_to_string(f).unwrap_or_default().lines().map(String::from).collect::<Vec<_>>()).collect();
    let mut seeds: Vec<_> = lines.iter().filter_map(|l| {
        let (o, p) = l.split_once(' ')?;
        Some((usize::from_str_radix(o, 16).ok()?, u16::from_str_radix(p, 16).ok()?))
    }).collect();
    let mut seen: Loose = lines.iter().filter_map(|l| {
        let (pc, code) = l.strip_prefix('r')?.split_once(' ')?;
        Some((u16::from_str_radix(pc, 16).ok()?, code.as_bytes().chunks(2).map(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()).collect::<Option<_>>()?))
    }).collect();
    let mut ran: BTreeSet<usize> = seeds.iter().map(|s| s.0).collect();
    let misses: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let played: &'static [u8] = rom.clone().leak();
    // shortcut: three minutes of play in each way, the rest comes from `misses.txt`.
    std::thread::scope(|s| {
        let runs: Vec<_> = (0..4).map(|way| std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(s, move || explore(played, way, 10800))).collect();
        for t in runs.into_iter().flatten() {
            let met = t.join().unwrap_or_default();
            seeds.extend(missed(&met.rom));
            ran.extend(met.rom.iter().enumerate().filter(|m| m.1 & RAN != 0).map(|m| m.0));
            seen.extend(met.ram);
        }
    });
    let (code, count) = generate(&r, &title, &seeds, &seen, &ran);
    let manifest = format!("[package]\nname = {name:?}\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nnes-recomp = {{ path = {:?} }}\n", home());
    fs::create_dir_all(dir.join("src")).map_err(|e| e.to_string())?;
    for (f, d) in [("rom.nes", &rom[..]), ("Cargo.toml", manifest.as_bytes()), ("src/main.rs", code.as_bytes()), ("misses.txt", misses.as_bytes())] {
        fs::write(dir.join(f), d).map_err(|e| format!("{f}: {e}"))?;
    }
    Ok(format!("{count} blocs -> {}", dir.display()))
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    #[cfg(windows)]
    if args.is_empty() {
        let out = home().join("games");
        nes_recomp::with_room(|| nes_recomp::launcher(nes_recomp::Tools { out, name: crate_name, build }));
        return ExitCode::SUCCESS;
    }
    let [out, roms @ ..] = &args[..] else { eprintln!("usage: nes-recomp <dossier_sortie> <jeu.nes>..."); return ExitCode::FAILURE };
    let mut failed = roms.is_empty();

    for p in roms {
        match build(Path::new(out), Path::new(p)) {
            Ok(m) => println!("OK     {}: {m}", p.to_string_lossy()),
            Err(e) => { failed = true; eprintln!("ECHEC  {}: {e}", p.to_string_lossy()); }
        }
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn all() -> BTreeSet<usize> { (0..0x4000).collect() }

    #[test]
    fn loop_and_call_become_blocks() {
        let mut prg = vec![0u8; 0x4000];
        // 8000: LDX #3; 8002: DEX; BNE 8002; JSR 8010; JMP 8008   8010: RTS
        prg[..11].copy_from_slice(&[0xA2, 3, 0xCA, 0xD0, 0xFD, 0x20, 0x10, 0x80, 0x4C, 0x08, 0x80]);
        prg[0x10] = 0x60;
        for v in [0x3FFA, 0x3FFC, 0x3FFE] { prg[v + 1] = 0x80; }
        let r = Rom { prg: &prg, chr: &[], mapper: 0, flags: 0, region: 0, ram: 0x2000, device: 1 };
        let got: Vec<_> = discover(&r, &[]).into_iter().collect();
        assert_eq!(got, [(0, 0x8000), (2, 0x8002), (8, 0x8008), (0x10, 0x8010)]);
        // LAX $45; SAX $46; RTS: code only once seen running.
        prg[0x20..0x25].copy_from_slice(&[0xA7, 0x45, 0x87, 0x46, 0x60]);
        let r = Rom { prg: &prg, chr: &[], mapper: 0, flags: 0, region: 0, ram: 0x2000, device: 1 };
        let list = pieces(&r, &[(0x20, 0x8020)], &Loose::new());
        assert_eq!(list.iter().find(|p| p.pc == 0x8020).unwrap().code.len(), 3);
        assert!(decode(&[0x12], 0, 0, true).is_none());
        // LDA $1234 astride two banks: the code goes on behind it.
        let mut wide = prg.clone();
        wide[0x1FFE..0x2002].copy_from_slice(&[0xAD, 0x34, 0x12, 0x60]);
        assert!(discover(&Rom { prg: &wide, ..r }, &[(0x1FFE, 0x9FFE)]).contains(&(0x2001, 0xA001)));
        assert!(generate(&Rom { prg: &wide, ..r }, "t", &[(0x1FFE, 0x9FFE)], &Loose::new(), &all()).0.contains("let a=n.rd16(w+0x1fff);n.x::<0xad>(w+0x2001,a);n.pc=w+0x2001;"));
        // Code that nothing leads to is found all the same, and serves at any address.
        let mut lost = prg.clone();
        lost[0x100..0x106].copy_from_slice(&[0xA9, 1, 0x85, 0x10, 0x60, 0xFF]);
        assert!(discover(&Rom { prg: &lost, ..r }, &[]).contains(&(0x100, 0x8100)));
        let (code, n) = generate(&r, "t", &[], &Loose::new(), &all());
        // The last byte of the instructions above is an RTS.
        assert_eq!(n, 5);
        assert!(code.contains("fn o2(n:&mut N)->u16{match n.pc&0x1fff{0x2=>n.z::<0xca>(n.pc+1,0x0),0x3=>n.z::<0xd0>(n.pc+2,0xfd),0x5=>n.z::<0x20>(n.pc+3,0x8010),_=>n.other()}}"));
        assert!(!code.contains("idle"));
        assert!(generate(&r, "t", &[], &Loose::new(), &BTreeSet::from([0])).0.contains("n.x::<0xa2>(w+0x2,0x3);n.pc=w+0x2;return}}") && !generate(&r, "t", &[], &Loose::new(), &BTreeSet::new()).0.contains("n.x::"));
        // Setting the address of the PPU may interrupt an MMC3 game at once.
        let ppu = [0x8D, 6, 0x20, 0xEA, 0x60];
        for (mapper, count) in [(0, 3), (4, 1)] { assert_eq!(piece(&Rom { mapper, ..r }, &ppu, 0, 0x8000, false, &[], |_, _, _| false).unwrap().code.len(), count); }
        // A write through a pointer does not cut a block of the ROM.
        let mut prg = prg.clone();
        prg[..4].copy_from_slice(&[0x91, 4, 0xC8, 0x60]);
        let r = Rom { prg: &prg, ..r };
        assert!(generate(&r, "t", &[], &Loose::new(), &all()).0.contains("n.x::<0x91>(w+0x2,0x4);n.x::<0xc8>(w+0x3,0x0);"));
        assert!(code.contains("fn b0(n:&mut N){let w=n.pc&0xe000;loop{n.x::<0xa2>(w+0x2,0x3);n.pc=w+0x2;return}}"));
        assert!(code.contains("fn b2(n:&mut N){let w=n.pc&0xe000;loop{n.x::<0xca>(w+0x3,0x0);n.x::<0xd0>(w+0x5,0xfd);if n.pc!=w+0x5{if n.pc==w+0x2&&n.go(){continue}return}"));
    }

    #[test]
    fn waiting_on_ram_is_skipped() {
        let mut prg = vec![0u8; 0x4000];
        prg[..5].copy_from_slice(&[0xA5, 0x10, 0xF0, 0xFC, 0x60]); // LDA $10; BEQ $8000; RTS
        for v in [0x3FFA, 0x3FFC, 0x3FFE] { prg[v + 1] = 0x80; }
        let r = Rom { prg: &prg, chr: &[], mapper: 0, flags: 0, region: 0, ram: 0x2000, device: 1 };
        for seeds in [&[][..], &[(2, 0x8002)]] { assert!(generate(&r, "t", seeds, &Loose::new(), &all()).0.contains("if n.pc!=w+0x4{n.idle(6);if n.pc==w+0x0")); }
        // The same in RAM; then a copy whose source moves, ended by a write over its own code.
        let copy = |from| vec![0xAD, from, 3, 0x8D, 7, 0x20, 0xEE, 1, 6, 0xEE, 0, 6, 0x60];
        let seen = Loose::from([(0x10, vec![0xA5, 2, 0xF0, 0xFC, 0x60]), (0x600, copy(4)), (0x600, copy(5))]);
        let code = generate(&r, "t", &[], &seen, &all()).0;
        for part in ["fn b4010(n:&mut N){if n.same(0x10,&[165, 2, 240, 252, 96],&[255, 255, 255, 255, 255]){loop{n.x::<0xa5>(0x12,0x2);n.x::<0xf0>(0x14,0xfc);if n.pc!=0x14{n.idle(6);",
            "let a=n.rd16(0x601);n.x::<0xad>(0x603,a);n.x::<0x8d>(0x606,0x2007);n.x::<0xee>(0x609,0x601);n.x::<0xee>(0x60c,0x600);n.pc=0x60c;return}}", "fn b460c(",
            // The same with operands never seen, and one by one.
            "&[255, 0, 0, 255, 0, 0]){loop{let a=n.rd16(0x601);", "0x600=>{let a=n.rd16(0x601);return n.z::<0xad>(0x603,a)}"] { assert!(code.contains(part), "{part}\n{code}"); }
    }
}
