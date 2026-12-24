//! NES runtime shared by every recompiled game.
//! Everything but the block dispatcher is `const fn`, so `selftest` runs inside rustc.
use std::collections::BTreeSet;

mod apu;
mod bench;
mod cpu;
mod boards;
#[cfg(any(windows, test))]
mod cheats;
pub mod devices;
mod fm;
pub mod filter;
pub mod pack;
mod png;
#[cfg_attr(not(windows), allow(dead_code))]
pub mod scout;
pub mod mods;
#[cfg_attr(not(windows), allow(dead_code))]
pub mod image;
mod mapper;
#[cfg_attr(not(windows), allow(dead_code))]
pub mod net;
#[cfg(target_arch = "wasm32")]
#[allow(static_mut_refs)]
pub mod air;
mod ppu;
mod rare;
pub mod state;
mod unlicensed;
// Evaluated by `cargo check` and debug builds only: they would slow down every game build.
#[cfg(debug_assertions)]
mod selftest;
pub mod ui;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::{launcher, Tools};

pub use apu::SAMPLE_RATE;
pub use cpu::{cycles, len, mode, official, REL};

/// Framebuffer width: 16:9 at 240 lines is 426.7, rounded up to a 4-byte stride.
pub const W: usize = 428;
pub const H: usize = 240;
/// Extra pixels on each side of the original 256.
pub const M: usize = (W - 256) / 2;

/// Game Master Kid, a cartridge copier: a number no header can give.
pub const COPIER: u16 = 0xFFFF;
/// Longest block, in cycles: shorter than a scanline, so that a block never runs past two events.
pub const MAX_CYCLES: u64 = 100;

pub type Block = fn(&mut Nes);
/// (PRG offset, longest time in cycles, code). The same block serves wherever the game puts its bank.
/// The last two: length in bytes, and its instructions one by one, for those next to an event.
pub type Entry = (u32, u8, Block, u8, One);
/// Runs the instruction at `pc`; same result as `Nes::step`.
pub type One = fn(&mut Nes) -> u16;

crate::state::fields!(Band: start sx sy wy world scrolled left; );
/// Consecutive lines sharing one horizontal scroll: playfield, status bar, parallax layer...
#[derive(Clone, Copy)]
struct Band {
    start: i32, sx: i32,
    /// Vertical scroll of the band brought back to line 0, and its unwrapped position.
    sy: i32, wy: i32,
    /// Unwrapped camera position in pixels; always equals `sx` modulo 512.
    world: i32,
    scrolled: bool, left: bool,
}
const BANDS: usize = 16;
/// 512 columns by 64 rows of remembered tiles.
const SEEN: usize = 512 * 64;
/// Largest cartridge RAM.
const WRAM: usize = 0x10000;
/// Largest cartridge RAM for patterns.
const CHR_RAM: usize = 0x10000;

crate::state::fields!(Nes: a x y sp pc nr zr c v i d cyc next limit ev_at timer_at timer_every low sub wide_regs m5 m5_line m5_status m5_mul chr_b count count_from count_mask counting nt_from chr_off ee steps nmi irq late_at sei_at apu ram wram wmap ram_len chr_ram prg_map chr_map nt mapper four battery mr msel mshift mlast irq_latch irq_cnt irq_reload irq_en a12 vram pal oam ctrl mask status oam_addr buf bus bus_at va ta fx line_fx latch ev frame_start frame tags rows cur cur_n old old_n epoch hit_x pad shift strobe device tint aim trigger keys code serial device_row device_half device_out pal50 dendy boost extra hold unheard seen_at seen open uneven on_line oam_new tall tiles cells cells_for cells_stale; prg chr lines fb pcm pcm_len scout);
#[derive(Clone)]
pub struct Nes {
    pub a: u8, pub x: u8, pub y: u8, pub sp: u8, pub pc: u16,
    nr: u8, zr: u8, c: u8, v: u8, i: u8, d: u8,
    /// CPU clock, the clock of the next PPU event, and the one from which blocks may not start.
    pub cyc: u64, next: u64, limit: u64,
    /// Next PPU event, and next interrupt of a cartridge timer (repeated every `timer_every`, unless 0).
    ev_at: u64, timer_at: u64, timer_every: u64,
    /// Registers of the less common boards (see `boards`). `low`: writes to $6000-$7FFF reach the board.
    low: bool, sub: u8, wide_regs: [u16; 8], m5: [u8; 64], m5_line: u8, m5_status: u8, m5_mul: [u8; 2], chr_b: [usize; 8],
    /// Cartridge down counter: its value at clock `count_from`, the bits that count, and whether it runs.
    count: u16, count_from: u64, count_mask: u16, counting: bool,
    /// ROM bank copied into each of the four extra nametable pages.
    nt_from: [u16; 4], chr_off: bool, ee: boards::Eeprom,
    /// Instructions left to the interpreter: next to an event, ROM code without a block, code in RAM.
    pub steps: [u64; 3],
    /// Interrupt lines: 1 = MMC3/MMC5, 2 = APU frame, 4 = DMC, 8 = cartridge timer.
    nmi: bool, irq: u8,
    /// Clock at which the game allowed interrupts: one more instruction runs before any is taken.
    late_at: u64,
    /// Clock at which the game forbade them, one instruction too late for the one that was waiting.
    sei_at: u64,
    apu: apu::Apu,
    /// Sound of the last frame.
    pub pcm: [i16; 1024], pub pcm_len: usize,
    /// `wmap` is the place of $6000 in `wram`, or that of a ROM bank counted from WRAM.
    ram: [u8; 0x800], pub wram: [u8; WRAM], wmap: usize, pub ram_len: usize,
    prg: &'static [u8], chr: &'static [u8], chr_ram: [u8; CHR_RAM],
    /// Offsets beyond the ROM designate `wram` and `chr_ram`.
    prg_map: [usize; 4], chr_map: [usize; 8], nt: [u8; 4],
    mapper: u16, four: bool, pub battery: bool,
    mr: [u8; 8], msel: u8, mshift: u8, mlast: u64,
    irq_latch: u8, irq_cnt: u8, irq_reload: bool, irq_en: bool, a12: bool,
    vram: [u8; 0x2000], pal: [u8; 32], oam: [u8; 256],
    ctrl: u8, mask: u8, status: u8, oam_addr: u8, buf: u8,
    /// Last byte on the lines of the PPU, and when bits 0-4, 5 and 6-7 were last driven.
    bus: u8, bus_at: [u64; 3],
    /// `line_fx` is the fine scroll in use: it follows `fx` whenever `va` reloads from `ta`.
    va: u16, ta: u16, fx: u8, line_fx: u8, latch: bool,
    ev: u16, frame_start: u64, pub frame: u64,
    /// World column held by each nametable tile: tells real scenery from stale tiles.
    tags: [i16; 0x2000],
    /// Camera column and heading of the band that last showed each tile row.
    rows: [(i32, bool); 32],
    /// Bands of the current and previous frames.
    cur: [Band; BANDS], cur_n: usize, old: [Band; BANDS], old_n: usize, epoch: i32,
    /// First sprite-0 collision on the line being drawn (`NO_HIT` if none).
    hit_x: u64,
    pub pad: [u8; 4], shift: [u8; 2], strobe: bool,
    /// Device of the game (see `devices`), where the mouse points in `fb`, its button, and the other contacts pressed.
    pub device: u8,
    /// Colour emphasis of each line: red, green, blue.
    pub tint: [u8; H],
    /// Where to note each line for a texture pack: 240 of them, or nowhere.
    lines: *mut pack::Line, pub aim: (i32, i32), pub trigger: bool, pub keys: u128,
    /// Bar code being read: its bits, how many, the time of each, and when it began.
    code: ([u128; 2], u64, u64, u64),
    serial: [u32; 2], device_row: u8, device_half: u8, device_out: u8,
    /// European console: slower CPU, 50 pictures per second.
    pub pal50: bool, dendy: bool,
    /// Empty lines added before each vblank, to give slow games more time: wanted, and in use in this picture.
    pub boost: u64, extra: u64,
    /// Copy sent ahead to find scenery.
    scout: bool,
    /// Sound does not hear them: when they begin and how long they last, then the total of the previous ones.
    hold: (u64, u64), unheard: u64,
    /// Scenery already shown, by world position: `seen_at` tells which place a slot holds.
    seen_at: [u32; SEEN], seen: [u16; SEEN],
    /// The row of tiles being drawn, what it was fetched for, and whether video memory changed since.
    /// Sides of a fixed screen that may go on into the margins; rows of the current picture that cannot.
    open: [bool; 2], uneven: [u32; 2],
    /// Sprites of each line, one bit each; sorted again when `oam_new` or the height changes.
    on_line: [u64; 240], oam_new: bool, tall: bool,
    /// Place in the pattern memory of each cell, and its palette.
    tiles: [u32; 56],
    cells: [u16; 56], cells_for: [i32; 3], cells_stale: bool,
    /// NES colour indices (0..64).
    pub fb: [u8; W * H],
}

/// `flags`: byte 6 of the header, then the submapper.
pub struct Rom<'a> { pub prg: &'a [u8], pub chr: &'a [u8], pub mapper: u16, pub flags: u16, pub region: u8, pub ram: usize, pub device: u8 }

/// Virtual Console releases hold opcodes that call Nintendo's emulator: puts the original ones back.
pub fn repair(rom: &mut [u8]) {
    // The copier holds no game to start: it opens its menu instead.
    if parse(rom).is_ok_and(|r| r.mapper == COPIER) { rom[0x2622..0x2625].copy_from_slice(&[0x4C, 0x80, 0xFF]); }
    // Place, what is there now, first byte of what must be there.
    const TRAPS: [&[(usize, [u8; 3], u8)]; 11] = [
        &[(0x3C7E2, [0xCF, 0x01, 0x09], 0x29)], // Final Fantasy (Japan)
        &[(0x3C7E0, [0xCF, 0x01, 0x09], 0x29)], // Final Fantasy (USA)
        &[(0x3C8C9, [0xCF, 0x01, 0x09], 0x29)], // Final Fantasy II
        &[(0x15D8F, [0xCF, 0x01, 0xBD], 0xA2), (0x15DB5, [0xDF, 0xBC, 0xC7], 0x60)], // Mad City
        &[(0x104B, [0xDF, 0xF4, 0x9D], 0xA9), (0x1057, [0x9F, 0xF4, 0xF4], 0x60), (0x3E650, [0xCF, 0x00, 0xA0], 0xA2), (0x3E69C, [0x9F, 0xC8, 0xB1], 0x60)], // Goemon Gaiden
        &[(0x1098B, [0xCF, 0x32, 0xF7], 0x20), (0x1C203, [0xBF, 0x02, 0x20], 0xAD), (0x1C208, [0xBF, 0x02, 0x20], 0xAD), (0x1D7BE, [0xEF, 0xE8, 0x07], 0xAD),
            (0x1D7E7, [0xFF, 0x05, 0x20], 0x8D), (0x1D96C, [0xCF, 0x05, 0xC5], 0x20), (0x1D972, [0xDF, 0x00, 0xA6], 0xA9), (0x1F77D, [0x9F, 0xE0, 0x30], 0x60),
            (0x1F782, [0x9F, 0x85, 0x0A], 0x60)], // Ganbare Goemon 2
        &[(0xBF0E, [0x14, 0x8D, 0x03], 0x8D), (0xBF0F, [0x8D, 0x03, 0xA5], 0x02)], // AV Mei Shao Nv Zhan Shi: damaged, its eight other copies of this routine are not
        &[(0x1C0C8, [0xAD, 0xDA, 0x20], 0xE6), (0x1C0C9, [0xDA, 0x20, 0xE6], 0xFE), (0x1C0CB, [0xE6, 0xFE, 0x40], 0xAD), (0x1C0CC, [0xFE, 0x40, 0x20], 0xDA)], // Dash Yarou: when a pause ends, music before the wait for sprite 0; after it, it may last into the next picture and crash
        &[(0x1A9B, [0x03, 0x0A, 0x10], 0x03), (0x1A9E, [0x02, 0x18, 0x60], 0x00)], // Kyuukyoku Harikiri Koushien: with an empty battery, goes on instead of waiting for the reset button
        &[(0x3CABD, [0x9D, 0x00, 0x05], 0xBD), (0x3CB40, [0x9D, 0x00, 0x05], 0xBD), (0x3DD8C, [0x9D, 0x00, 0x05], 0xBD), (0x3E331, [0x9D, 0x00, 0x05], 0xBD)], // Family School: a second player pressing when a game starts became an object without code, and crashed it
        &[(0x198B3, [0xA9, 0x00, 0x85], 0x85), (0x198B4, [0x00, 0x85, 0x33], 0x32)], // Decathlon: after a game over, clears also the state that made the next game freeze
    ];
    for game in TRAPS {
        if game.iter().all(|(at, now, _)| rom.get(at + 16..at + 19) == Some(now)) { for (at, _, was) in game { rom[at + 16] = *was; } }
    }
}

pub fn parse(rom: &[u8]) -> Result<Rom<'_>, String> {
    // The only dump without a header that runs: two banks of 8K, recognized by how they start.
    if rom.len() == 0x4000 && rom[0x24D6..0x24DE] == [0x78, 0xD8, 0xA2, 0, 0x8E, 0, 0x20, 0x8E] {
        return Ok(Rom { prg: rom, chr: &[], mapper: COPIER, flags: 1, region: 0, device: devices::PADS, ram: 0x2000 });
    }
    if rom.len() < 16 || &rom[..4] != b"NES\x1a" { return Err("pas un fichier iNES".into()); }
    let nes2 = rom[7] & 0x0C == 8;
    // Old dumping tools wrote their name over the end of the header.
    let high = if nes2 || rom[12..16] == [0; 4] { rom[7] & 0xF0 } else { 0 };
    let mapper = (rom[6] >> 4 | high) as u16 | if nes2 { (rom[8] as u16 & 15) << 8 } else { 0 };
    if !matches!(mapper, 0..=5 | 7 | 9 | 10 | 11 | 13 | 15 | 16 | 18 | 19 | 21..=26 | 32 | 33 | 34 | 36..=38 | 41 | 46 | 47 | 48 | 62 | 64..=73 | 75..=80 | 82 | 85..=89 | 92..=97 | 105
        | 112 | 113 | 115 | 116 | 118 | 119 | 132 | 133 | 136..=141 | 143..=145 | 147..=159 | 168 | 172 | 173 | 176 | 177 | 178 | 180 | 184 | 185 | 188 | 189 | 190 | 192 | 193
        | 206 | 207 | 210 | 216 | 225 | 228 | 232 | 234 | 240..=244 | 246 | 250 | 262 | 268 | 355 | 389 | 512 | 515..=517 | 521 | 547 | 553) || mapper == 74 { return Err(format!("mapper {mapper} non gere")); }
    let p = 16 + if rom[6] & 4 != 0 { 512 } else { 0 };
    let more = if nes2 { rom[9] as usize } else { 0 };
    // Odd sizes are written as a power of two and a multiplier.
    let length = |low: u8, high: usize, unit: usize| if high == 15 { (low as usize & 3) * 2 + 1 << (low >> 2).min(28) } else { (low as usize | high << 8) * unit };
    let c = p + length(rom[4], more & 15, 0x4000);
    let e = c + length(rom[5], more >> 4, 0x2000);
    if c == p || (c - p) % 0x2000 != 0 || (e - c) % 0x400 != 0 || rom.len() < e { return Err("ROM tronquee".into()); }
    let size = |n: u8| if n == 0 { 0 } else { 64usize << n };
    let ram = if nes2 { size(rom[10] & 15) + size(rom[10] >> 4) } else { 0 };
    // No RAM at all: only believed for the common boards, which put nothing else at $6000.
    let bare = nes2 && ram == 0 && rom[6] & 6 == 0 && matches!(mapper, 0..=4 | 7 | 9 | 11 | 66 | 71 | 206);
    // Without a submapper, only Fire Hawk's board is guessed.
    let sub = if nes2 { rom[8] >> 4 } else { (mapper == 71) as u8 };
    Ok(Rom { prg: &rom[p..c], chr: &rom[c..e], mapper, flags: rom[6] as u16 | (sub as u16) << 8,
        region: if nes2 { rom[12] & 3 } else { rom[9] & 1 }, device: if nes2 { rom[15] & 0x3F } else { devices::PADS }, ram: if bare { 0 } else { ram.next_power_of_two().clamp(0x2000, WRAM) } })
}

/// Blocks by PRG offset, with their longest time.
/// The code in RAM comes after the ROM: see `place`.
#[derive(Default)]
pub struct Table { first: Vec<Option<(u8, Block)>>, inside: Vec<Option<One>> }
impl Table {
    pub fn new(size: usize, blocks: &[Entry]) -> Table {
        let mut t = Table { first: vec![None; size + 0x2800], inside: vec![None; size + 0x2800] };
        for &(off, time, f, len, one) in blocks {
            for k in 0..len as usize { if let Some(i) = t.inside.get_mut(off as usize + k) { *i = Some(one); } }
            t.first[off as usize] = Some((time, f));
        }
        t
    }
    /// Drops the blocks that may hold this byte of the program, now changed: none is longer than 96.
    pub(crate) fn forget(&mut self, at: usize) {
        for o in at.saturating_sub(95)..=at { self.first[o] = None; }
        let end = (at + 96).min(self.inside.len());
        self.inside[at.saturating_sub(95)..end].fill(None);
    }
    pub fn misses(&self) -> Misses { Misses { rom: vec![0; self.first.len()], ram: BTreeSet::new() } }
}
/// Rank of an address of RAM, console's then cartridge's, among the blocks that follow the ROM.
pub const fn place(pc: u16) -> usize { match pc { 0..=0x7FF => pc as usize, 0x6000..=0x7FFF => pc as usize - 0x5800, _ => usize::MAX >> 1 } }

/// Code seen in RAM: address and bytes, up to the instruction that leaves.
pub type Loose = BTreeSet<(u16, Vec<u8>)>;
/// Code met without a block. In ROM, one bit for each 8K window it was seen in, and `RAN` for each instruction.
pub const RAN: u8 = 0x80;
#[derive(Default)]
pub struct Misses { pub rom: Vec<u8>, pub ram: Loose }
impl Misses {
    // shortcut: 64 versions of the code at one address, raise it if a game loads more there.
    fn note(&mut self, pc: u16, memory: &[u8]) {
        let (mut end, mut ops) = (0, vec![]);
        while end < 250 {
            let Some(&op) = memory.get(end) else { break };
            if !official(op) || end + len(op) as usize > memory.len() { break; }
            ops.push((end, op));
            end += len(op) as usize;
            if ends(op) { break; }
        }
        // Code without a jump for longer than that: the rest is another piece.
        if end >= 250 && !ops.last().is_some_and(|o| ends(o.1)) { self.note(pc.wrapping_add(end as u16), &memory[end..]); }
        let known: Vec<_> = self.ram.range((pc, vec![])..(pc + 1, vec![])).map(|v| &v.1).collect();
        let same: Vec<_> = known.iter().filter(|v| v.len() == end && ops.iter().all(|&(at, op)| v[at] == op)).collect();
        // Kept only if it shows one more operand that moves.
        let new = (0..end).any(|k| same.iter().all(|v| v[k] == same[0][k] && v[k] != memory[k]));
        if new && known.len() < 64 { self.ram.insert((pc, memory[..end].to_vec())); }
    }
    /// As kept in `misses.txt`.
    pub fn lines(&self) -> String {
        let rom = missed(&self.rom).map(|(o, pc)| format!("{o:x} {pc:x}\n"));
        rom.chain(self.ram.iter().map(|(pc, code)| format!("r{pc:x} {}\n", code.iter().map(|b| format!("{b:02x}")).collect::<String>()))).collect()
    }
}
/// Never falls through.
pub const fn ends(op: u8) -> bool { matches!(op, 0x00 | 0x20 | 0x40 | 0x4C | 0x60 | 0x6C) }
/// Offsets and addresses noted by `run_frame`.
pub fn missed(miss: &[u8]) -> impl Iterator<Item = (usize, u16)> + '_ {
    miss.iter().enumerate().filter(|m| *m.1 != 0)
        .flat_map(|(o, &m)| (0..4).filter(move |s| m >> s & 1 != 0).map(move |s| (o, 0x8000 | s << 13 | (o & 0x1FFF) as u16)))
}

pub fn load(rom: &'static [u8], blocks: &[Entry]) -> Result<(Box<Nes>, Table), String> {
    let r = parse(rom)?;
    let table = Table::new(r.prg.len(), blocks);
    let mut n = Box::new(Nes::new(r.prg, r.chr, r.mapper, r.flags));
    if n.ram_len == 0x2000 { n.ram_len = r.ram; }
    if r.ram == 0 { n.wmap = WRAM; }
    n.device = r.device;
    // Made for the consoles of Asia at 50 Hz, which its header does not say: it waits forever for sprite 0 on the others.
    let asian = r.region == 2 && r.prg.get(0xEF..0xF6) == Some(&[0xAD, 0x02, 0x20, 0x29, 0x40, 0xF0, 0xF9]);
    n.region(if asian { 3 } else { r.region });
    // The English texts of Kid Dracula are not in the file, its emulator brought them: empty ones let the game go on.
    if r.prg.get(0x8C80..0x8C84) == Some(&[0xBD, 0x61, 0x82, 0x60]) { n.wram[..0x1000].fill(0xFF); }
    // Minna no Taabou reads a list in RAM before writing it, and hangs unless it finds an end mark: a cold console holds zeros and ones.
    if r.prg.get(0x24E0..0x24E8) == Some(&[0xAC, 0x02, 0x20, 0xA5, 0x10, 0xD0, 0x05, 0xA9]) { for (i, b) in n.ram.iter_mut().enumerate() { if i & 4 != 0 { *b = 0xFF; } } }
    Ok((n, table))
}

/// Entry point of a game: a window, or `--bench <frames> [image.bmp]` without one.
pub fn run(rom: &'static [u8], blocks: &[Entry], title: &str) { with_room(|| run_here(rom, blocks, title)) }

/// The console is built on the stack before moving to the heap: more than the 1 MB that Windows gives.
pub fn with_room<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(s, f).expect("memoire").join().expect("arret imprevu"))
}

fn run_here(rom: &'static [u8], blocks: &[Entry], title: &str) {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--bench") {
        let frames = args.get(2).and_then(|f| f.parse().ok()).unwrap_or(3600);
        return bench::run(rom, blocks, frames, args.get(3).map(String::as_str));
    }
    #[cfg(windows)]
    win::run(rom, blocks, title);
    #[cfg(not(windows))]
    eprintln!("{title}: seul --bench est disponible hors de Windows");
}

#[rustfmt::skip]
pub const COLORS: [u32; 64] = [
    0x666666,0x002A88,0x1412A7,0x3B00A4,0x5C007E,0x6E0040,0x6C0600,0x561D00,0x333500,0x0B4800,0x005200,0x004F08,0x00404D,0,0,0,
    0xADADAD,0x155FD9,0x4240FF,0x7527FE,0xA01ACC,0xB71E7B,0xB53120,0x994E00,0x6B6D00,0x388700,0x0C9300,0x008F32,0x007C8D,0,0,0,
    0xFFFEFF,0x64B0FF,0x9290FF,0xC676FF,0xF36AFF,0xFE6ECC,0xFE8170,0xEA9E22,0xBCBE00,0x88D800,0x5CE430,0x45E082,0x48CDDE,0x4F4F4F,0,0,
    0xFFFEFF,0xC0DFFF,0xD3D2FF,0xE8C8FF,0xFBC2FF,0xFEC4EA,0xFECCC5,0xF7D8A5,0xE4E594,0xCFEF96,0xBDF4AB,0xB3F3CC,0xB5EBF2,0xB8B8B8,0,0,
];

impl Nes {
    pub const fn new(prg: &'static [u8], chr: &'static [u8], mapper: u16, flags: u16) -> Nes {
        let mut n = Nes {
            a: 0, x: 0, y: 0, sp: 0xFD, pc: 0, nr: 0, zr: 1, c: 0, v: 0, i: 1, d: 0,
            cyc: 7, next: 0, limit: 0, ev_at: 0, timer_at: u64::MAX, timer_every: 0,
            low: Nes::low_registers(mapper) || matches!(mapper, 268 | 515 | 547 | 16 | 34 | 37 | 47 | 80 | 82 | 86 | 87 | 140 | 157 | 159 | 184 | 207), sub: (flags >> 8) as u8,
            count: 0, count_from: 0, count_mask: 0xFFFF, counting: false, nt_from: [u16::MAX; 4], chr_off: false, ee: boards::Eeprom::NEW,
            wide_regs: [0; 8], m5: [0; 64], m5_line: 0, m5_status: 0, m5_mul: [0; 2], chr_b: [0; 8], nmi: false, irq: 0, late_at: 0, sei_at: 0, steps: [0; 3],
            apu: apu::Apu::new(), pcm: [0; 1024], pcm_len: 0,
            ram: [0; 0x800], wram: [0; WRAM], wmap: 0, ram_len: 0x2000, prg, chr, chr_ram: [0; CHR_RAM],
            prg_map: [0; 4], chr_map: [0; 8], nt: [0; 4],
            mapper, four: flags & 8 != 0, battery: flags & 2 != 0,
            mr: [0; 8], msel: 0, mshift: 0x10, mlast: 0,
            irq_latch: 0, irq_cnt: 0, irq_reload: false, irq_en: false, a12: false,
            vram: [0; 0x2000], pal: [0; 32], oam: [0; 256],
            ctrl: 0, mask: 0, status: 0, oam_addr: 0, buf: 0, bus: 0, bus_at: [0; 3], va: 0, ta: 0, fx: 0, line_fx: 0, latch: false,
            ev: 0, frame_start: 0, frame: 0,
            tags: [i16::MIN; 0x2000], rows: [(0, false); 32],
            cur: [Band { start: 0, sx: 0, sy: 0, wy: 0, world: 0, scrolled: false, left: false }; BANDS], cur_n: 0,
            old: [Band { start: 0, sx: 0, sy: 0, wy: 0, world: 0, scrolled: false, left: false }; BANDS], old_n: 0, epoch: 0,
            hit_x: ppu::NO_HIT,
            pad: [0; 4], shift: [0; 2], strobe: false, device: devices::PADS, tint: [0; H], lines: std::ptr::null_mut(), aim: (-99, -99), trigger: false, keys: 0,
            code: ([0; 2], 0, 1, 0), serial: [0; 2], device_row: 0, device_half: 0, device_out: 0,
            pal50: false, dendy: false, boost: 0, extra: 0, scout: false, hold: (u64::MAX, 0), unheard: 0, seen_at: [u32::MAX; SEEN], seen: [0; SEEN],
            open: [false; 2], uneven: [0; 2], on_line: [0; 240], oam_new: true, tall: false, tiles: [0; 56],
            cells: [0; 56], cells_for: [0; 3], cells_stale: true, fb: [0x0F; W * H],
        };
        n.set_next();
        n.mapper_reset(flags & 1 != 0);
        n.pc = n.rd16(0xFFFC);
        n
    }

    #[inline]
    pub const fn rd(&mut self, a: u16) -> u8 {
        match a >> 13 {
            0 => self.ram[(a & 0x7FF) as usize],
            1 => self.ppu_rd(a & 7),
            2 => self.io_rd(a),
            3 => {
                let o = self.wmap + (a & 0x1FFF) as usize;
                if o < WRAM { self.wram[o] } else { self.low_rd(a) }
            }
            s => {
                // No panic path here: this is inlined thousands of times.
                let o = self.prg_map[(s & 3) as usize] + (a & 0x1FFF) as usize;
                if o < self.prg.len() { self.prg[o] } else { self.wram[(o - self.prg.len()) & (WRAM - 1)] }
            }
        }
    }

    /// Shared copies for pointer accesses, whose target is unknown when recompiling.
    #[inline(never)]
    pub(crate) const fn rd_far(&mut self, a: u16) -> u8 { self.rd(a) }
    #[inline(never)]
    pub(crate) const fn wr_far(&mut self, a: u16, v: u8) { self.wr(a, v) }

    #[inline]
    pub const fn wr(&mut self, a: u16, v: u8) {
        match a >> 13 {
            0 => self.ram[(a & 0x7FF) as usize] = v,
            1 => self.ppu_wr(a & 7, v),
            2 => self.io_wr(a, v),
            3 if !self.low => {
                let o = self.wmap + (a & 0x1FFF) as usize;
                if o < WRAM { self.wram[o] = v; } else if self.ram_len == 0 { self.ram_after_all(a, v); }
            }
            _ => self.mapper_wr(a, v),
        }
    }

    /// The file says that the cartridge has no RAM, but its game writes there (Tanigawa Kouji no Shougi Shinan III).
    #[cold]
    #[inline(never)]
    const fn ram_after_all(&mut self, a: u16, v: u8) {
        (self.ram_len, self.wmap) = (0x2000, 0);
        self.wram[(a & 0x1FFF) as usize] = v;
    }

    /// Operands rewritten by the game, for its code in RAM.
    pub const fn rd8(&mut self, a: u16) -> u16 { self.rd(a) as u16 }
    pub const fn rd16(&mut self, a: u16) -> u16 { self.rd(a) as u16 | (self.rd(a.wrapping_add(1)) as u16) << 8 }

    #[inline(never)]
    const fn io_rd(&mut self, a: u16) -> u8 {
        if a == 0x4015 { return self.apu_status(); }
        if a >= 0x4020 && self.expansion() { return self.board_rd(a); }
        if a != 0x4016 && a != 0x4017 { return (a >> 8) as u8; } // nothing answers, see `low_rd`
        self.pads_rd((a & 1) as usize)
    }

    #[inline(never)]
    const fn io_wr(&mut self, a: u16, v: u8) {
        if a == 0x4014 {
            self.sync();
            self.oam_new = true;
            let mut i = 0u16;
            while i < 256 {
                self.oam[self.oam_addr.wrapping_add(i as u8) as usize] = self.rd((v as u16) << 8 | i);
                i += 1;
            }
            self.cyc += 513;
        } else if a == 0x4016 {
            self.pads_wr(v);
        } else if a < 0x4018 { self.apu_wr(a, v); }
        else if self.expansion() { self.mapper_wr(a, v); }
    }

    /// Interrupts must land on the exact instruction: just before one may occur, the interpreter takes over.
    pub(crate) const fn set_limit(&mut self) {
        let mmc3 = self.irq_en && (self.irq_cnt <= 1 || self.irq_reload || self.mapper == 5 && self.ev + 1 == self.m5_line as u16);
        let soon = self.ev == 240 || self.i == 0 && (mmc3 || self.timer_at <= self.next + MAX_CYCLES || self.apu_irq_at() <= self.next + MAX_CYCLES);
        self.limit = if soon { self.next.saturating_sub(MAX_CYCLES) } else { self.next };
    }

    pub(crate) const fn set_next(&mut self) {
        self.ev_at = self.clock_at(self.frame_start + self.ev_dot(self.ev));
        self.next = if self.timer_at < self.ev_at { self.timer_at } else { self.ev_at };
        let sound = self.apu_irq_at();
        if sound < self.next { self.next = sound; }
        self.set_limit();
    }

    /// False when a block must hand control back (PPU event or interrupt due).
    #[inline]
    pub const fn go(&self) -> bool { self.cyc < self.limit && !self.nmi && !(self.irq != 0 && self.i == 0) }

    /// What decides of the next interrupt, for investigations.
    pub const fn timing(&self) -> [u64; 10] {
        [self.next, self.limit, self.timer_at, self.apu_irq_at(), self.late_at, self.irq as u64, self.irq_cnt as u64, self.irq_en as u64, self.i as u64, self.ev as u64]
    }

    /// Place in the ROM of the code about to run, or after it if it is in RAM: see `place`.
    pub const fn code_offset(&self) -> usize {
        let low = (self.pc & 0x1FFF) as usize;
        if self.pc >= 0x8000 { return self.prg_map[(self.pc >> 13 & 3) as usize] + low; }
        // A bank of the ROM shown in place of the cartridge RAM, but for the boards that put something else there: see `low_rd`.
        if self.pc >= 0x6000 && self.wmap >= WRAM && self.ram_len != 0 && !matches!(self.mapper, 16 | 157 | 159 | 188 | 515 | 547) { return (self.wmap - WRAM + low) % self.prg.len(); }
        self.prg.len() + place(self.pc)
    }

    /// From now on, what each line shows is noted there too.
    /// # Safety
    /// `lines` must outlive the console, or another call.
    pub unsafe fn note_lines(&mut self, lines: Option<&mut [pack::Line; H]>) { self.lines = lines.map_or(std::ptr::null_mut(), |l| l.as_mut_ptr()); }

    /// RAM from this address to the end of its bank.
    fn memory(&self, pc: u16) -> &[u8] {
        let o = self.wmap + (pc & 0x1FFF) as usize;
        match pc { 0..=0x7FF => &self.ram[pc as usize..], 0x6000..=0x7FFF if o < WRAM => &self.wram[o..(o | 0x1FFF) + 1], _ => &[] }
    }
    /// The code in RAM is still the one a block was made from, but for the operands rewritten by the game (0 in `fixed`).
    #[inline(always)]
    pub fn same(&self, pc: u16, code: &[u8], fixed: &[u8]) -> bool {
        self.memory(pc).get(..code.len()).is_some_and(|m| m.iter().zip(code).zip(fixed).fold(0, |bad, ((a, b), f)| bad | (a ^ b) & f) == 0)
    }

    /// Skips the whole turns, `len` cycles each, of a loop that only an event can end.
    /// The last turn runs normally: the event may fall in the middle of it.
    #[inline(never)]
    /// One already waiting is only a single instruction away: nothing to skip.
    pub const fn idle(&mut self, len: u64) {
        if self.cyc < self.next && !self.nmi && !(self.irq != 0 && self.i == 0) { self.cyc += (self.next - 1 - self.cyc) / len * len; }
    }

    /// An interrupt already waiting is still taken after the instruction that forbids it.
    pub(crate) const fn forbid(&mut self) { if self.irq != 0 { self.sei_at = self.cyc; self.limit = 0; } }

    pub const fn service(&mut self) {
        self.sync();
        let due = self.nmi || self.irq != 0 && (self.i == 0 || self.sei_at == self.cyc);
        if due && self.cyc == self.late_at { self.limit = 0; return; } // keeps blocks out: the interpreter runs that instruction
        if self.limit == 0 { self.set_limit(); }
        if self.nmi { self.nmi = false; self.interrupt(0xFFFA); }
        else if due { self.interrupt(0xFFFE); }
    }

    /// Runs to the next vblank. `miss` receives the code entered without a block.
    pub fn run_frame(&mut self, table: &Table, miss: &mut Misses) {
        let f = self.frame;
        // The last frame stopped anywhere, which is no block start either.
        let (mut fallthrough, mut place_after) = (self.pc, None);
        while self.frame == f {
            if !self.go() {
                self.service();
                // The frame, and its sound, end here whatever comes next.
                if self.frame != f { break; }
            }
            let pc = self.pc;
            let mut why = 2;
            let off = self.code_offset();
            let ram = pc < 0x8000 && off >= self.prg.len();
            // Beyond: cartridge RAM seen in the window of the ROM.
            if ram || off < self.prg.len() {
                if let Some(&(mut block)) = table.first.get(off) {
                    // `limit` keeps room for the longest block: this one may be short enough. None at all if it is 0.
                    if self.cyc < self.limit || self.limit != 0 && block.is_some_and(|b| self.cyc + b.0 as u64 <= self.next) {
                        if let Some((_, b)) = block {
                            let before = self.cyc;
                            b(self);
                            if self.cyc != before { continue; }
                            block = None; // other code in RAM
                        }
                        why = 1 + ram as usize;
                    } else { why = 0; }
                    // Next to an event, the interpreter walks through the middle of a block.
                    // The same address in another bank is new code all the same.
                    if block.is_none() && (pc != fallthrough || place_after.is_some_and(|p| p != off)) {
                        if ram { miss.note(pc, self.memory(pc)); } else { miss.rom[off] |= 1 << (pc >> 13 & 3); }
                    }
                    if block.is_none() { miss.rom[off] |= RAN; }
                }
            }
            fallthrough = match table.inside.get(off) {
                Some(Some(one)) => one(self),
                _ => { self.steps[why] += 1; self.step() }
            };
            // Not after a jump, nor the return of an interrupt.
            let len = fallthrough.wrapping_sub(pc) as usize;
            place_after = if len <= 3 { Some(off + len) } else { None };
        }
        self.mix();
    }
}
