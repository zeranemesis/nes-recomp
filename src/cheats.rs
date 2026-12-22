//! Cheat codes: Game Genie (6 or 8 letters), or an address and a value, `0075:09`, with an optional comparison, `91D9?CE:AD`.
use crate::{Nes, Table};

#[derive(Default, Debug, PartialEq)]
pub struct Cheats { codes: Vec<(u16, Option<u8>, u8)>, /** Lines not understood. */ pub bad: usize }

fn genie(t: &str) -> Option<(u16, Option<u8>, u8)> {
    let n: Vec<u16> = t.chars().map(|c| "APZLGITYEOXUKSVN".find(c.to_ascii_uppercase()).map(|i| i as u16)).collect::<Option<_>>()?;
    if !matches!(n.len(), 6 | 8) { return None; }
    let at = 0x8000 | (n[3] & 7) << 12 | (n[5] & 7) << 8 | (n[4] & 8) << 8 | (n[2] & 7) << 4 | (n[1] & 8) << 4 | n[4] & 7 | n[3] & 8;
    let value = (n[1] & 7) << 4 | (n[0] & 8) << 4 | n[0] & 7 | n[if n.len() == 8 { 7 } else { 5 }] & 8;
    let with = (n.len() == 8).then(|| ((n[7] & 7) << 4 | (n[6] & 8) << 4 | n[6] & 7 | n[5] & 8) as u8);
    Some((at, with, value as u8))
}
fn plain(t: &str) -> Option<(u16, Option<u8>, u8)> {
    let (at, value) = t.split_once(':')?;
    let (at, with) = match at.split_once('?') { Some((a, w)) => (a, Some(u8::from_str_radix(w, 16).ok()?)), None => (at, None) };
    Some((u16::from_str_radix(at, 16).ok()?, with, u8::from_str_radix(value, 16).ok()?))
}

impl Cheats {
    /// One code per line; what follows it is a comment, and so is a line that starts with #.
    pub fn read(t: &str) -> Cheats {
        let mut c = Cheats::default();
        for w in t.trim_start_matches('\u{FEFF}').lines().filter_map(|l| l.split_whitespace().next()).filter(|w| !w.starts_with('#')) {
            match plain(w).or_else(|| genie(w)) { Some(code) if code.0 < 0x800 || code.0 >= 0x6000 => c.codes.push(code), _ => c.bad += 1 }
        }
        c
    }
    pub fn count(&self) -> usize { self.codes.len() }

    /// The program with its codes in, if one changes it. The blocks made from what changes are dropped: the interpreter runs those.
    pub(crate) fn rom(&self, n: &Nes, table: &mut Table) -> Option<Vec<u8>> {
        let mut prg = n.prg.to_vec();
        for &(at, with, value) in self.codes.iter().filter(|c| c.0 >= 0x8000) {
            let low = (at & 0x1FFF) as usize;
            // Without a comparison, only the bank there when the console starts: elsewhere it would break other code.
            // shortcut: a 6-letter code aimed at a bank that comes later does nothing, use its 8-letter form.
            let places: Vec<usize> = match with { Some(w) => (low..prg.len()).step_by(0x2000).filter(|&o| n.prg[o] == w).collect(), None => vec![n.prg_map[(at >> 13 & 3) as usize] + low] };
            for o in places { if let Some(b) = prg.get_mut(o) { *b = value; table.forget(o); } }
        }
        (prg != n.prg).then_some(prg)
    }
    /// Those in RAM, before each picture.
    pub(crate) fn hold(&self, n: &mut Nes) {
        for &(at, with, value) in self.codes.iter().filter(|c| c.0 < 0x8000) {
            let b = if at < 0x800 { &mut n.ram[at as usize] } else { &mut n.wram[(at & 0x1FFF) as usize] };
            if with.is_none_or(|w| w == *b) { *b = value; }
        }
    }
}

#[test]
fn codes() {
    let c = Cheats::read("# vies\nSXIOPO  infinies\n0075:09\r\n\n91D9?CE:AD\nBONJOUR\n5000:00\n");
    assert_eq!(c, Cheats { codes: vec![(0x91D9, None, 0xAD), (0x75, None, 9), (0x91D9, Some(0xCE), 0xAD)], bad: 2 });
    // The same as SXIOPO, with its comparison.
    assert!(genie("SXIOPOAA").is_some_and(|g| g.0 == 0x91D9 && g.1 == Some(8)));
    // LDA #1; STA 0; JMP 8004: the code changes the 1, and its block goes.
    let mut rom = vec![0u8; 16 + 0x4000];
    rom[..5].copy_from_slice(b"NES\x1a\x01");
    rom[16..23].copy_from_slice(&[0xA9, 1, 0x85, 0, 0x4C, 4, 0x80]);
    rom[16 + 0x3FFD] = 0x80;
    fn never(_: &mut Nes) { panic!("bloc perime") }
    let (mut n, mut table) = crate::load(rom.leak(), &[(0, 0x8000, 9, never, 7, Nes::step)]).unwrap();
    n.prg = Cheats::read("8001?01:63\n0010:07").rom(&n, &mut table).unwrap().leak();
    let mut miss = table.misses();
    n.run_frame(&table, &mut miss);
    Cheats::read("0010:07").hold(&mut n);
    assert_eq!((n.ram[0], n.ram[0x10]), (0x63, 7));
}
