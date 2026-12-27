//! Launcher, pause menu, saved states, achievements and settings.
//! Nothing here depends on Windows, so that every screen can be drawn and tested anywhere.
use crate::lang::{self, tr, trf};
use crate::{filter::{blend, forces, names, palettes, share, Source}, mods::{self, Ask, Page as Mods, Pick}, net::{decode, CODE}, pause::{Board, Wish}, zip::Entry};
use std::{collections::HashMap, path::{Path, PathBuf}};

pub const W: usize = 640;
pub const H: usize = 360;
/// Places are given on 640 x 360 points, each drawn with 2 x 2 dots: covers need the detail.
pub const DOTS: usize = 2;
pub const PW: usize = W * DOTS;
pub const PH: usize = H * DOTS;
pub type Screen = [u32; PW * PH];
const D: i32 = DOTS as i32;

const BLACK: u32 = 0x08090D;
const WHITE: u32 = 0xFFFFFF;
const PANEL: u32 = 0x1D202B;
const EDGE: u32 = 0x3A4056;
const PALE: u32 = 0xC8CCDC;
const GREY: u32 = 0x868CA0;
const GOLD: u32 = 0xF2C14E;
/// The red of the console.
const COLOR: u32 = 0xE0382E;
/// One for each place of a saved state.
pub const SLOTS: usize = 6;
const CARD: [u32; SLOTS] = [0xE0488C, 0xF2C14E, 0x9BBC0F, 0x35B8C8, 0x7C78E8, 0xF07A3C];

const STAR: u8 = 97;
#[rustfmt::skip]
static FONT: [u64; 67] = [
    0,0x183C3C1818001800,0x6C6C480000000000,0x6CFE6C6CFE6C0000,0x107CD07C16FC1000,0xC6CC183066C60000,0x386C3876DCCC7600,0x1818300000000000,
    0x0C18303030180C00,0x30180C0C0C183000,0x00663CFF3C660000,0x0018187E18180000,0x0000000000181830,0x0000007E00000000,0x0000000000181800,0x060C183060C08000,
    0x384CC6C6C6643800,0x1838181818187E00,0x7CC60E3C78E0FE00,0x7E0C183C06C67C00,0x1C3C6CCCFE0C0C00,0xFCC0FC0606C67C00,0x3C60C0FCC6C67C00,0xFEC60C1830303000,
    0x7CC6C67CC6C67C00,0x7CC6C67E060C7800,0x0018180018180000,0x0018180018183000,0x0C18306030180C00,0x00007E007E000000,0x6030180C18306000,0x7CC60C1818001800,
    0x7CC6DEDEDEC07C00,0x386CC6C6FEC6C600,0xFCC6C6FCC6C6FC00,0x3C66C0C0C0663C00,0xF8CCC6C6C6CCF800,0xFEC0C0FCC0C0FE00,0xFEC0C0FCC0C0C000,0x3E60C0CEC6663E00,
    0xC6C6C6FEC6C6C600,0x7E18181818187E00,0x1E060606C6C67C00,0xC6CCD8F0F8DCCE00,0x6060606060607E00,0xC6EEFEFED6C6C600,0xC6E6F6FEDECEC600,0x7CC6C6C6C6C67C00,
    0xFCC6C6C6FCC0C000,0x7CC6C6C6DECC7A00,0xFCC6C6CEF8DCCE00,0x78CCC07C06C67C00,0x7E18181818181800,0xC6C6C6C6C6C67C00,0xC6C6C6EE7C381000,0xC6C6D6FEFEEEC600,
    0xC6EE7C387CEEC600,0x6666663C18181800,0xFE0E1C3870E0FE00,0x3C30303030303C00,0xC06030180C060200,0x3C0C0C0C0C0C3C00,0x10386CC600000000,0x00000000000000FE,
    0x4060707870604000,0x1038FE7C386C4400,0x02060CD870200000,
];

/// In a picture `wide` dots wide.
fn fill(s: &mut [u32], wide: usize, x: i32, y: i32, w: i32, h: i32, c: u32) {
    let (from, to) = (x.clamp(0, wide as i32) as usize, (x + w).clamp(0, wide as i32) as usize);
    if from < to { for row in s.chunks_exact_mut(wide).take((y + h).max(0) as usize).skip(y.max(0) as usize) { row[from..to].fill(c); } }
}
fn rect(s: &mut Screen, x: i32, y: i32, w: i32, h: i32, c: u32) { fill(s, PW, x * D, y * D, w * D, h * D, c); }
fn letter(s: &mut [u32], wide: usize, x: i32, y: i32, g: u8, c: u32, size: i32) {
    let bits = FONT[(g as usize).wrapping_sub(32).min(66)];
    for k in 0..64 { if bits >> (63 - k) & 1 != 0 { fill(s, wide, x + k % 8 * size, y + k / 8 * size, size, size, c); } }
}
/// A letter with its accent, over it or below.
fn print(s: &mut [u32], wide: usize, x: i32, y: i32, ch: char, c: u32, size: i32) {
    letter(s, wide, x, y, fold(ch), c, size);
    let (over, high): (&[(i32, i32)], i32) = match ch {
        'é' | 'É' => (&[(4, 1), (3, 2)], -4), 'à' | 'À' | 'è' | 'È' | 'ù' | 'Ù' => (&[(2, 1), (3, 2)], -4),
        'â' | 'Â' | 'ê' | 'Ê' | 'î' | 'Î' | 'ô' | 'Ô' | 'û' | 'Û' => (&[(3, 1), (2, 2), (4, 2)], -4), 'ä' | 'ë' | 'ï' | 'ö' | 'ü' => (&[(1, 2), (5, 2)], -4), 'ç' | 'Ç' => (&[(4, 0), (3, 1)], 7), _ => return,
    };
    for &(i, j) in over { fill(s, wide, x + i * size, y + (high + j) * size, 2 * size, size, c); }
}
fn glyph(s: &mut Screen, x: i32, y: i32, g: u8, c: u32, size: i32) { letter(s, PW, x * D, y * D, g, c, size * D); }
/// A picture `from`, `fw` dots wide, at any size and place: the same dots when the size is the same.
fn paste(s: &mut [u32], wide: usize, [x, y, w, h]: [i32; 4], from: &[u32], fw: usize) {
    if w <= 0 || h <= 0 || fw == 0 || from.len() < fw { return; }
    let fh = from.len() / fw;
    // Two points for each dot, both ways: smooth enough when it shrinks.
    let two = |k: i32, n: i32, of: usize| [1, 3].map(|q| (k as usize * 4 + q) * of / (n as usize * 4));
    let columns: Vec<[usize; 2]> = (x.max(0)..(x + w).min(wide as i32)).map(|i| two(i - x, w, fw)).collect();
    let half = |a: u32, b: u32| (a & b) + ((a ^ b) >> 1 & 0x7F7F7F);
    let (top, end) = (y.max(0) as usize, (y + h).clamp(0, (s.len() / wide) as i32) as usize);
    if top >= end || columns.is_empty() { return; }
    share(&mut s[top * wide..end * wide], wide, |first, part| for (j, row) in part.chunks_exact_mut(wide).enumerate() {
        let [a, b] = two((top + first + j) as i32 - y, h, fh).map(|r| &from[r * fw..][..fw]);
        let row = &mut row[x.max(0) as usize..];
        if x == 0 && w as usize == fw && std::ptr::eq(a, b) { row[..fw].copy_from_slice(a); continue; }
        for (o, &[l, r]) in row.iter_mut().zip(&columns) { *o = half(half(a[l], a[r]), half(b[l], b[r])); }
    });
}
crate::filter::wide! { fn tint(dots: &mut [u32], c: u32, n: u32) { for d in dots.iter_mut() { *d = blend(*d, c, n); } } }
/// `n` 256ths of black over a part of the screen, in dots.
fn shade(s: &mut Screen, [x, y, w, h]: [i32; 4], n: u32) {
    if n == 0 { return; }
    let (from, to) = (x.clamp(0, PW as i32) as usize, (x + w).clamp(0, PW as i32) as usize);
    for row in s.chunks_exact_mut(PW).take((y + h).max(0) as usize).skip(y.max(0) as usize) { tint(&mut row[from..to.max(from)], BLACK, n); }
}
/// Upper case, like most cartridges; `print` adds the accents.
fn fold(c: char) -> u8 {
    match c {
        'à' | 'â' | 'ä' | 'À' | 'Â' => b'A', 'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' => b'E', 'î' | 'ï' | 'Î' => b'I',
        'ô' | 'ö' | 'ō' | 'Ô' => b'O', 'ù' | 'û' | 'ü' | 'ū' | 'Ù' | 'Û' => b'U', 'ç' | 'Ç' => b'C', '’' | '`' => b'\'', '~' | '–' => b'-',
        ' '..='z' => c.to_ascii_uppercase() as u8, _ => b'?',
    }
}
fn text(s: &mut Screen, x: i32, y: i32, t: &str, c: u32) { for (i, ch) in t.chars().enumerate() { print(s, PW, (x + i as i32 * 8) * D, y * D, ch, c, D); } }
/// At most `n` characters; a selected line that is too long slides.
fn fitted(t: &str, n: usize, slide: Option<u32>) -> String {
    let len = t.chars().count();
    if len <= n { return t.into(); }
    let Some(tick) = slide else { return t.chars().take(n - 1).chain(['.']).collect() };
    let turn = len - n + 8;
    t.chars().skip((tick as usize / 10 % turn).saturating_sub(4).min(len - n)).take(n).collect()
}

/// Rounded corners.
fn round(s: &mut Screen, x: i32, y: i32, w: i32, h: i32, r: i32, c: u32) { curved(s, [x, y, w, h].map(|v| v * D), r * D, c); }
/// The same, placed on the dots.
fn curved(s: &mut Screen, [x, y, w, h]: [i32; 4], r: i32, c: u32) {
    for j in 0..h {
        // How far the line starts from the side, in the corners.
        let d = (r - 1 - j).max(j - (h - r)).max(0);
        let cut = if d == 0 { 0 } else { r - ((r * r - d * d).max(0) as f32).sqrt().round() as i32 };
        fill(s, PW, x + cut, y + j, w - 2 * cut, 1, c);
    }
}
fn panel(s: &mut Screen, x: i32, y: i32, w: i32, h: i32, edge: u32) { round(s, x, y, w, h, 6, edge); round(s, x + 1, y + 1, w - 2, h - 2, 5, PANEL); }
fn middle(s: &mut Screen, x: i32, y: i32, t: &str, c: u32) { text(s, x - t.chars().count() as i32 * 4, y, t, c); }

/// `n` 256ths of a colour over a part of the screen.
fn veil(s: &mut Screen, x: i32, y: i32, w: i32, h: i32, c: u32, n: u32) {
    let (from, to) = ((x * D).clamp(0, PW as i32) as usize, ((x + w) * D).clamp(0, PW as i32) as usize);
    for row in s.chunks_exact_mut(PW).take(((y + h) * D).max(0) as usize).skip((y * D).max(0) as usize) { tint(&mut row[from..to.max(from)], c, n); }
}
/// The keys that do something here, written KEY:WORDS with two spaces between.
fn hints(s: &mut Screen, t: &str) {
    veil(s, 0, 338, W as i32, 22, BLACK, 215);
    let mut x = 12;
    for (key, words) in t.split("  ").filter_map(|p| p.split_once(':')) {
        let n = key.chars().count() as i32 * 8;
        round(s, x, 342, n + 8, 14, 3, EDGE);
        text(s, x + 4, 346, key, WHITE);
        text(s, x + n + 12, 346, words, PALE);
        x += n + 12 + words.chars().count() as i32 * 8 + 10;
    }
    debug_assert!(x <= W as i32, "{t}");
}

thread_local! {
    /// What the mouse can point at on the last screen drawn, and its number there.
    static SPOTS: std::cell::RefCell<Vec<([i32; 4], usize)>> = const { std::cell::RefCell::new(vec![]) };
}
fn spot(x: i32, y: i32, w: i32, h: i32, n: usize) { SPOTS.with_borrow_mut(|l| l.push(([x, y, w, h], n))); }
fn no_spots() { SPOTS.with_borrow_mut(Vec::clear); }
/// Tabs of the launcher, among the spots.
const TABS: usize = 1 << 20;

#[derive(Default, Clone)]
pub struct Input {
    pub up: bool, pub down: bool, pub left: bool, pub right: bool, pub ok: bool, pub back: bool, pub menu: bool,
    pub page_up: bool, pub page_down: bool, pub erase: bool,
    pub text: String,
    /// Last key pressed, as a Windows virtual key.
    pub key: Option<u16>,
    /// Buttons of the pad just pressed: see `Config::pad`.
    pub pad: u32,
    /// F1, which opens and closes the menu.
    pub f1: bool,
    /// The mouse, when it moves or a button goes down, in points of the screen; its left and right buttons; what it points at.
    pub mouse: Option<(i32, i32)>, pub click: bool, pub leave: bool, aim: Option<usize>,
}
impl Input {
    /// With what the mouse means on the last screen drawn.
    fn aimed(&self) -> Input {
        let mut i = self.clone();
        // The last one drawn is on top.
        i.aim = i.mouse.and_then(|(x, y)| SPOTS.with_borrow(|l| l.iter().rev().find(|([a, b, w, h], _)| (*a..a + w).contains(&x) && (*b..b + h).contains(&y)).map(|p| p.1)));
        i.ok |= i.click && i.aim.is_some();
        i.back |= i.leave;
        i
    }
    /// In a list that stays still, what the mouse points at is chosen.
    fn over(&self, at: &mut usize, n: usize) { if let Some(k) = self.aim.filter(|&k| k < n) { *at = k; } }
    /// In one that slides, a first click chooses and the next one opens.
    fn pick(&mut self, at: &mut usize, n: usize) { if let (true, Some(k)) = (self.click, self.aim.filter(|&k| k < n)) { if *at != k { (*at, self.ok) = (k, false); } } }
}

pub const DEFAULT_KEYS: [u16; 8] = [0x58, 0x57, 0x10, 0x0D, 0x26, 0x28, 0x25, 0x27];
/// Second player: IJKL, G, F, T and Y, at the same place on French and English keyboards.
pub const DEFAULT_KEYS_2: [u16; 8] = [0x47, 0x46, 0x54, 0x59, 0x49, 0x4B, 0x4A, 0x4C];
/// Buttons in the order of the console, from the lowest bit up.
pub fn buttons() -> [&'static str; 8] { ["A", "B", "Select", "Start", tr("Haut", "Up"), tr("Bas", "Down"), tr("Gauche", "Left"), tr("Droite", "Right")] }

/// A, B, Select and Start. Low half: buttons of an Xbox pad; high half: buttons of any other, here those of a PlayStation.
pub const DEFAULT_PAD: [u32; 4] = [1 << 17 | 0x1000, 1 << 16 | 1 << 18 | 0x6000, 1 << 24 | 0x20, 1 << 25 | 0x10];
const XBOX: [(u32, &str); 10] = [(0x1000, "A"), (0x2000, "B"), (0x4000, "X"), (0x8000, "Y"), (0x100, "LB"), (0x200, "RB"), (0x10, "Start"), (0x20, "Back"), (0x40, "L3"), (0x80, "R3")];
pub fn pad_name(b: u32) -> String {
    let xbox: Vec<_> = XBOX.iter().filter(|x| b & x.0 != 0).map(|x| x.1.to_string()).collect();
    let other: Vec<_> = (0..16).filter(|i| b >> 16 >> i & 1 != 0).map(|i| format!("N{}", i + 1)).collect();
    format!("{} / {}", xbox.join(" "), other.join(" "))
}

pub fn key_name(k: u16) -> String {
    match k {
        0x30..=0x39 | 0x41..=0x5A => (k as u8 as char).to_string(),
        0x60..=0x69 => trf!("Pavé {}", "Numpad {}", k - 0x60), 0x70..=0x7B => format!("F{}", k - 0x6F),
        0x0D => tr("Entrée", "Enter").into(), 0x10 => tr("Maj", "Shift").into(), 0x11 => "Ctrl".into(), 0x12 => "Alt".into(), 0x20 => tr("Espace", "Space").into(), 0x09 => "Tab".into(), 0x08 => tr("Retour", "Backspace").into(),
        0x25 => tr("Gauche", "Left").into(), 0x26 => tr("Haut", "Up").into(), 0x27 => tr("Droite", "Right").into(), 0x28 => tr("Bas", "Down").into(),
        _ => trf!("Touche {k}", "Key {k}"),
    }
}

/// Choices of the settings: what they say, and what they do.
pub fn ahead() -> [&'static str; 3] { [tr("D'origine", "Default"), tr("1 image plus tôt", "1 frame earlier"), tr("2 images plus tôt", "2 frames earlier")] }
pub const FAST: [u32; 3] = [2, 4, 8];
/// Empty lines added to each picture, out of 262: the slowdowns of the games go.
pub fn speeds() -> [(&'static str, u64); 3] { [(tr("D'origine", "Default"), 0), (tr("Réduits", "Reduced"), 131), (tr("Supprimés", "Removed"), 262)] }

/// An achievement won that the server does not know yet: player, number, hash of the game, and when.
#[derive(Clone, PartialEq, Debug)]
pub struct Waiting { pub user: String, pub id: u32, pub hash: String, pub when: u64 }

/// How far a stick goes before it counts, in hundredths.
pub const DEAD: [u8; 5] = [15, 25, 37, 50, 65];
/// Where a game starts from: its beginning, a state of the player, or where it was left.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum From { Start, State, Left }

/// What became of the texture pack of the game being played.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hd { Unknown, None, Bad, Ready }

#[derive(Clone, PartialEq, Debug)]
pub struct Config {
    pub dir: PathBuf, pub full: bool,
    /// Numbers in `filter::names`, `filter::palettes`, `speeds`, `FAST`.
    pub filter: u8, pub palette: u8, pub speed: u8, pub fast: u8,
    /// Pictures computed ahead, to answer the buttons sooner: 0 to 2. Nine games in ten take one picture or more to react.
    pub ahead: u8,
    /// Use the texture pack of the game; what became of it, never written.
    pub textures: bool, pub pack: Hd,
    /// Number in `filter::forces`; dots all of the same size, even if the picture gets smaller; and the beam of a television, on a quick screen.
    pub force: u8, pub exact: bool, pub beam: bool,
    /// Voices a little apart, and how loud each is, 0 to 10: see `Console::voices`; sound with little delay.
    pub stereo: bool, pub loud: [u8; 6], pub quick: bool,
    /// Number in `DEAD`; games start again where they were left.
    pub dead: u8, pub resume: bool,
    /// Music of the texture packs.
    pub tunes: bool,
    /// Pictures in step with the screen.
    pub sync: bool,
    /// Pause when another window comes to the front.
    pub rest: bool,
    /// White border around the light gun games: camera guns such as the Sinden look for it.
    pub border: bool,
    /// Texts in English, or in French.
    pub english: bool,
    /// Covers of the games, from the Internet.
    pub covers: bool,
    /// 0 to 10.
    pub volume: u8,
    /// Of both players.
    pub keys: [[u16; 8]; 2],
    /// Buttons that stand for A, B, Select and Start: see `DEFAULT_PAD`.
    pub pad: [u32; 4],
    /// A and B that fire again and again while held: keys of both players, then buttons of the pads as in `pad`; 0 for none.
    pub turbo_keys: [[u16; 2]; 2], pub turbo_pad: [u32; 2],
    /// In a game: whether it has settings of its own. Never written.
    pub own: Option<bool>,
    pub favorites: Vec<String>, pub recents: Vec<String>,
    /// RetroAchievements: the token stands for the password, which is never kept.
    pub user: String, pub token: String, pub waiting: Vec<Waiting>,
    /// Not written: name and password to try, and what the server said.
    pub ask: Option<(String, String)>, pub said: String,
}
impl Default for Config {
    fn default() -> Config {
        Config { dir: PathBuf::new(), full: true, filter: 1, palette: 0, speed: 0, fast: 1, ahead: 1, textures: true, pack: Hd::Unknown, force: 2, exact: false, beam: false, stereo: false, loud: [10; 6], quick: true, dead: 2, resume: true, tunes: true, sync: true, rest: true, border: false, english: lang::usual(), covers: true, volume: 10,
            keys: [DEFAULT_KEYS, DEFAULT_KEYS_2], pad: DEFAULT_PAD, turbo_keys: [[0; 2]; 2], turbo_pad: [0; 2], own: None, favorites: vec![], recents: vec![], user: String::new(), token: String::new(), waiting: vec![], ask: None, said: String::new() }
    }
}
impl Config {
    pub fn read(t: &str) -> Config { let mut c = Config::default(); c.apply(t); c }
    /// What a game may keep for itself.
    pub fn look(&self) -> String {
        format!("filtre={}\nvitesse={}\ntextures={}\npalette={}\navance={}\nlissage={}\nentiers={}\nfaisceau={}\nstereo={}\nvoix={}\nmusique_hd={}\n", self.filter, self.speed, self.textures as u8, self.palette, self.ahead,
            self.force, self.exact as u8, self.beam as u8, self.stereo as u8, self.loud.map(|v| v.to_string()).join(" "), self.tunes as u8)
    }
    pub fn apply(&mut self, t: &str) {
        let c = self;
        for (k, v) in t.lines().filter_map(|l| l.split_once('=')) {
            let below = |n: usize, or: u8| v.parse().ok().filter(|&f: &u8| (f as usize) < n).unwrap_or(or);
            match k {
                "dossier" => c.dir = v.into(),
                "plein_ecran" => c.full = v == "1",
                "filtre" => c.filter = below(names().len(), 1),
                "palette" => c.palette = below(palettes().len(), 0),
                "vitesse" => c.speed = below(speeds().len(), 0),
                "rapide" => c.fast = below(FAST.len(), 1),
                "avance" => c.ahead = below(ahead().len(), 0),
                "textures" => c.textures = v == "1",
                "lissage" => c.force = below(forces().len(), 2),
                "entiers" => c.exact = v == "1",
                "faisceau" => c.beam = v == "1",
                "stereo" => c.stereo = v == "1",
                "voix" => if let Ok(l) = v.split(' ').filter_map(|k| k.parse().ok().filter(|&k| k <= 10)).collect::<Vec<u8>>().try_into() { c.loud = l; },
                "musique_hd" => c.tunes = v == "1",
                "son_court" => c.quick = v == "1",
                "stick" => c.dead = below(DEAD.len(), 2),
                "reprise" => c.resume = v == "1",
                "synchro" => c.sync = v == "1",
                "pause" => c.rest = v == "1",
                "cadre" => c.border = v == "1",
                "langue" => c.english = v == "en",
                "jaquettes" => c.covers = v == "1",
                "volume" => c.volume = below(11, 10),
                "touches" | "touches2" => if let Ok(l) = <[u16; 8]>::try_from(v.split(' ').filter_map(|k| k.parse().ok()).collect::<Vec<_>>()) { c.keys[(k == "touches2") as usize] = l; },
                "manette" => if let Ok(l) = v.split(' ').filter_map(|k| k.parse().ok()).collect::<Vec<u32>>().try_into() { c.pad = l; },
                "repetes" | "repetes2" => if let Ok(l) = <[u16; 2]>::try_from(v.split(' ').filter_map(|k| k.parse().ok()).collect::<Vec<_>>()) { c.turbo_keys[(k == "repetes2") as usize] = l; },
                "repetes_manette" => if let Ok(l) = v.split(' ').filter_map(|k| k.parse().ok()).collect::<Vec<u32>>().try_into() { c.turbo_pad = l; },
                "favori" => c.favorites.push(v.into()),
                "recent" => c.recents.push(v.into()),
                "compte" => c.user = v.into(),
                "jeton" => c.token = v.into(),
                "attente" => if let [user, id, hash, when] = v.split(' ').collect::<Vec<_>>()[..] {
                    if let (Ok(id), Ok(when)) = (id.parse(), when.parse()) { c.waiting.push(Waiting { user: user.into(), id, hash: hash.into(), when }); }
                },
                _ => {}
            }
        }
    }
    pub fn write(&self) -> String {
        let keys = self.keys.map(|k| k.map(|k| k.to_string()).join(" "));
        let mut t = format!("dossier={}\nplein_ecran={}\n{}rapide={}\nsynchro={}\npause={}\ncadre={}\nlangue={}\njaquettes={}\nvolume={}\nson_court={}\nstick={}\nreprise={}\ntouches={}\ntouches2={}\nmanette={}\ncompte={}\njeton={}\n", self.dir.display(), self.full as u8, self.look(), self.fast, self.sync as u8, self.rest as u8, self.border as u8,
            if self.english { "en" } else { "fr" }, self.covers as u8, self.volume, self.quick as u8, self.dead, self.resume as u8, keys[0], keys[1], self.pad.map(|k| k.to_string()).join(" "), self.user, self.token);
        let turbo = self.turbo_keys.map(|k| k.map(|k| k.to_string()).join(" "));
        t += &format!("repetes={}\nrepetes2={}\nrepetes_manette={}\n", turbo[0], turbo[1], self.turbo_pad.map(|k| k.to_string()).join(" "));
        for f in &self.favorites { t += &format!("favori={f}\n"); }
        for r in &self.recents { t += &format!("recent={r}\n"); }
        for w in &self.waiting { t += &format!("attente={} {} {} {}\n", w.user, w.id, w.hash, w.when); }
        t
    }
}

fn step(at: usize, n: usize, i: &Input) -> usize {
    if n == 0 { return 0; }
    if i.down { (at + 1) % n } else if i.up { (at + n - 1) % n } else { at }
}
/// Writes a message at the bottom left of a finished picture, `w` dots wide.
pub fn stamp(dots: &mut [u32], w: usize, t: &str) {
    let h = (dots.len() / w) as i32;
    let size = (h / 240).max(1);
    fill(dots, w, 8 * size, h - 22 * size, (t.chars().count() as i32 * 8 + 4) * size, 14 * size, BLACK);
    for (k, c) in t.chars().enumerate() { print(dots, w, (10 + k as i32 * 8) * size, h - 18 * size, c, WHITE, size); }
}

/// Pictures by name: achievements, covers, mods. Width, then dots; none when they cannot be had.
pub type Pictures = HashMap<String, Option<(usize, Vec<u32>)>>;
/// An achievement just won: slides in at the top, stays, and leaves.
pub struct Toast { pub title: String, pub text: String, pub badge: String, pub at: u32 }
impl Toast {
    const MOVE: u32 = 20;
    const STAY: u32 = 240;
    pub fn new(title: String, text: String, badge: String) -> Toast { Toast { title, text, badge, at: 0 } }
    /// Over a finished picture, `w` dots wide; false once it is over.
    pub fn draw(&mut self, dots: &mut [u32], w: usize, badges: &Pictures) -> bool {
        let (wide, size) = (w as i32, (dots.len() as i32 / w as i32 / 240).max(1));
        // On a narrow window the end of the words goes.
        let n = (((wide / size - 60) / 8).max(4) as usize).min(self.title.chars().count().max(self.text.chars().count()).clamp(16, 38));
        let (tw, th) = ((n as i32 * 8 + 48) * size, 40 * size);
        let shown = slow(self.at + 1, Self::MOVE) - slow(self.at.saturating_sub(Self::MOVE + Self::STAY), Self::MOVE);
        let (x, y) = ((wide - tw) / 2, (shown * (th + 8 * size) as f32) as i32 - th);
        fill(dots, w, x - size, y - size, tw + 2 * size, th + 2 * size, GOLD);
        fill(dots, w, x, y, tw, th, BLACK);
        match badges.get(&self.badge) {
            // It turns twice on itself.
            Some(Some((bw, b))) => { let bs = ((32 * size) as f32 * (slow(self.at.saturating_sub(Self::MOVE / 2), 50) * std::f32::consts::TAU).cos().abs()) as i32; paste(dots, w, [x + 20 * size - bs / 2, y + 4 * size, bs, 32 * size], b, *bw); }
            _ => letter(dots, w, x + 8 * size, y + 8 * size, STAR, GOLD, 3 * size),
        }
        for (t, dy, c) in [(&self.title, 9, GOLD), (&self.text, 23, WHITE)] {
            for (k, ch) in fitted(t, n, Some(self.at)).chars().enumerate() { print(dots, w, x + (42 + k as i32 * 8) * size, y + dy * size, ch, c, size); }
        }
        // A light crosses it, and stars fly out of the badge.
        let gleam = x + (self.at as i32 - Self::MOVE as i32) * 9 * size;
        let tall = (dots.len() / w) as i32;
        for j in (-y).max(0)..th.min(tall - y) {
            let row = (y + j) as usize * w;
            let at = |v: i32| row + v.clamp(x.max(0), (x + tw).min(wide)) as usize;
            for c in &mut dots[at(gleam - j)..at(gleam - j + 14 * size)] { *c = blend(*c, WHITE, 90); }
        }
        let t = slow(self.at.saturating_sub(Self::MOVE), 45);
        if t > 0.0 && t < 0.98 {
            for k in 0..12 {
                let (sin, cos) = (k as f32 * std::f32::consts::TAU / 12.0).sin_cos();
                let far = t * (if k % 2 == 0 { 70 } else { 46 } * size) as f32;
                letter(dots, w, x + 16 * size + (cos * far) as i32, y + 16 * size + (sin * far) as i32, STAR, if k % 2 == 0 { GOLD } else { WHITE }, size);
            }
        }
        self.at += 1;
        self.at < 2 * Self::MOVE + Self::STAY
    }
}

/// The picture kept with a state, of the size of the screen of the console.
pub struct Slot { pub shot: Vec<u32>, pub wide: usize, /** Seconds since then. */ pub age: u64 }
pub type Slots = [Option<Slot>; SLOTS];

/// Two notes going up, for an achievement, `rate` samples a second.
pub fn chime(rate: u32) -> Vec<[i16; 2]> {
    let n = rate / 5;
    (0..n).map(|k| {
        let first = k < n / 3;
        let t = (if first { k } else { k - n / 3 }) as f32 / rate as f32;
        let v = (t * if first { 784.0 } else { 1175.0 } * std::f32::consts::TAU).sin() * (-t * 22.0).exp() * 5000.0;
        [v as i16; 2]
    }).collect()
}

/// From 0 to 1, slower and slower.
fn slow(at: u32, n: u32) -> f32 { let t = 1.0 - (at as f32 / n as f32).min(1.0); 1.0 - t * t * t }
/// Size of the `k`th picture of a page opened `open` pictures ago: one after the other, each a little too large before it settles.
fn pop(open: u32, k: usize) -> f32 { let t = ((open as f32 - k as f32 * 2.0) / 16.0).clamp(0.0, 1.0) - 1.0; 1.0 + 2.7 * t * t * t + 1.7 * t * t }
fn between(a: [i32; 4], b: [i32; 4], t: f32) -> [i32; 4] { std::array::from_fn(|k| a[k] + ((b[k] - a[k]) as f32 * t).round() as i32) }

/// Over the game: the picture shrinks into a card when a state is saved, and grows out of it when it comes back.
/// Each picture comes with its width.
pub struct Effect { save: bool, slot: usize, before: (Vec<u32>, usize), after: (Vec<u32>, usize), at: u32 }
impl Effect {
    /// Pictures for the card to move, for it to be read, and to leave.
    const MOVE: u32 = 24;
    const STAY: u32 = 80;
    const LEAVE: u32 = 14;
    pub fn saved(slot: usize, shot: (Vec<u32>, usize)) -> Effect { Effect { save: true, slot, before: (vec![], 0), after: shot, at: 0 } }
    /// From the picture that is left to the one of the state.
    pub fn loaded(slot: usize, mut before: (Vec<u32>, usize), after: (Vec<u32>, usize)) -> Effect { tint(&mut before.0, 0, 128); Effect { save: false, slot, before, after, at: 0 } }
    /// The game waits until its picture is there.
    pub fn holds(&self) -> bool { !self.save && self.at < Self::MOVE }
    /// Over a finished picture, `w` dots wide; false once it is over.
    pub fn draw(&mut self, dots: &mut [u32], w: usize) -> bool {
        let (wide, h) = (w as i32, (dots.len() / w) as i32);
        let size = (h / 240).max(1);
        let color = CARD[self.slot % SLOTS];
        // The name goes below the card.
        let name = trf!("ÉTAT {} {}", "STATE {} {}", self.slot + 1, if self.save { tr("SAUVÉ", "SAVED") } else { tr("CHARGÉ", "LOADED") });
        let cw = (name.chars().count() as i32 * 8 + 28) * size;
        let (bar, ch) = (16 * size, cw * h / wide);
        let away = slow((self.at + 1).saturating_sub(Self::MOVE + Self::STAY), Self::LEAVE);
        let x = wide - cw - 8 * size + (away * (cw + 12 * size) as f32) as i32;
        let (full, card) = ([0, 0, wide, h], [x, h - ch - bar - 8 * size, cw, ch]);
        let t = slow(self.at, Self::MOVE);
        let place = if self.save { between(full, card, t) } else { between(card, full, t * t) };
        if self.holds() {
            paste(dots, w, full, &self.before.0, self.before.1);
        }
        if self.save || self.holds() {
            let [x, y, cw, ch] = place;
            let edge = 2 * size;
            fill(dots, w, x - edge, y - edge, cw + 2 * edge, ch + 2 * edge, color);
            paste(dots, w, place, &self.after.0, self.after.1);
        }
        if !self.holds() && self.at >= Self::MOVE * 2 / 3 {
            let (x, y) = (card[0] - 2 * size, h - bar - 8 * size);
            fill(dots, w, x, y, cw + 4 * size, bar, color);
            fill(dots, w, x + 2 * size, y + 2 * size, cw, bar - 4 * size, BLACK);
            for (k, c) in name.chars().enumerate() { print(dots, w, x + (8 + k as i32 * 8) * size, y + 5 * size, c, WHITE, size); }
        }
        // A single soft flash.
        let flash = if self.save { 8u32.saturating_sub(self.at) * 14 } else { 0 };
        if flash > 0 { share(dots, w, |_, part| tint(part, WHITE, flash)); }
        self.at += 1;
        self.at < Self::MOVE + Self::STAY + Self::LEAVE
    }
}

/// What is behind the menu, on a picture `wide` dots wide.
pub fn behind(s: &mut [u32], wide: usize, place: [i32; 4], (dots, w): &(Vec<u32>, usize)) { s.fill(0); paste(s, wide, place, dots, *w); }
/// The picture of a game among the menus.
pub fn picture(s: &mut Screen, from: &Source, (x, y, w, h): (usize, usize, usize, usize)) {
    let d: Vec<u32> = (0..from.w * from.h).map(|k| from.small(k % from.w, k / from.w, from.w, from.h)).collect();
    paste(s, PW, [x, y, w, h].map(|v| (v * DOTS) as i32), &d, from.w);
}

/// Width of the panel of a menu, on the left: what is behind stays in sight.
const SIDE: i32 = 344;
/// Letters on a line of it.
const SIDE_TEXT: usize = 39;
/// A list on that panel, with `about` below it; `from`: number of its first line. Returns where the values end, the first line and the space from one to the next.
fn menu(s: &mut Screen, title: &str, lines: &[(String, String)], (at, from): (usize, usize), tick: u32, about: &str) -> (i32, i32, i32) {
    veil(s, 0, 0, SIDE, 338, PANEL, 244);
    rect(s, SIDE, 0, 1, 338, COLOR);
    rect(s, 14, 15, 3, 16, COLOR);
    if title.chars().count() <= 19 { for (k, c) in title.chars().enumerate() { print(s, PW, (24 + k as i32 * 16) * D, 16 * D, c, WHITE, 2 * D); } } else { text(s, 24, 20, &fitted(title, 38, Some(tick)), WHITE); }
    let (top, row) = (48, (236 / lines.len().max(1) as i32).clamp(15, 22));
    for (k, (name, value)) in lines.iter().enumerate() {
        let (ly, on) = (top + k as i32 * row + (row - 8) / 2, from + k == at);
        if on { round(s, 8, top + k as i32 * row, SIDE - 16, row - 1, 5, COLOR); }
        let c = if on { WHITE } else { PALE };
        text(s, 18, ly, name, c);
        text(s, SIDE - 18 - value.chars().count() as i32 * 8, ly, value, c);
        spot(0, top + k as i32 * row, SIDE, row, from + k);
    }
    if !about.is_empty() {
        rect(s, 14, 290, SIDE - 28, 1, EDGE);
        for (k, l) in about.lines().flat_map(|l| wrapped(l, SIDE_TEXT)).take(3).enumerate() { text(s, 16, 298 + k as i32 * 13, &l, PALE); }
    }
    (SIDE - 18, top + (row - 8) / 2, row)
}

/// A television and the console under it, drawn around the place of the picture, which is returned. `on`: its light.
fn television(s: &mut Screen, on: bool) -> (usize, usize, usize, usize) {
    round(s, 322, 56, 306, 206, 12, 0x15161C);
    round(s, 322, 56, 306, 203, 12, 0x34363F);
    round(s, 332, 64, 286, 184, 8, 0x0C0D11);
    for k in 0..6 { rect(s, 340 + k * 6, 251, 3, 4, 0x15161C); }
    rect(s, 606, 251, 5, 4, if on { 0x60F060 } else { 0x15161C });
    for x in [360, 566] { rect(s, x, 262, 24, 5, 0x15161C); }
    // The console: two greys, its flap, its dark stripe, its red light, two buttons and two sockets.
    round(s, 356, 304, 238, 8, 3, 0x2E2E33);
    round(s, 346, 268, 258, 22, 3, 0xD0CEC8);
    round(s, 346, 286, 258, 22, 3, 0x9A9894);
    rect(s, 346, 286, 258, 2, 0x5A5A60);
    round(s, 362, 271, 150, 13, 2, 0xBAB8B2);
    rect(s, 520, 268, 84, 20, 0x2E2E33);
    for (k, c) in "NES RECOMP".chars().enumerate() { glyph(s, 523 + k as i32 * 8, 274, c as u8, COLOR, 1); }
    rect(s, 360, 293, 5, 5, if on { 0xFF4030 } else { 0x501410 });
    for x in [372, 400] { round(s, x, 291, 24, 9, 2, 0x5A5A60); round(s, x + 1, 292, 22, 6, 2, 0x44444A); }
    for x in [520, 556] { round(s, x, 291, 26, 12, 3, 0x2E2E33); rect(s, x + 7, 295, 12, 4, 0x101014); }
    (339, 68, 272, 178)
}

pub struct Game {
    pub entry: Entry,
    /// Has a saved state: only known for the selected game.
    pub state: bool,
    /// Was left in the middle: known likewise.
    pub left: bool,
}
#[derive(Clone, Copy)]
enum Action { Play, Go, Resume, Star, Mods, Online }

enum View { List, Actions(usize), Settings(Board),
    /// An empty page: the answer is awaited. `sure`: asks before it deletes. `read`: lines already read of the description. `past`: pages to go back to.
    Mods { page: Mods, at: usize, sure: bool, read: usize, past: Vec<(Mods, usize)> }, Folder { path: PathBuf, list: Vec<String>, at: usize },
    /// Playing with another PC: which game, on the local network or not, our code and the one being typed, whether it was called.
    Online { game: Entry, local: Option<bool>, at: usize, code: String, typed: String, called: bool } }
/// `Play`: from its saved state or not.
#[derive(PartialEq, Debug)]
pub enum Order { Nothing, Play(Entry, From), Ask(Entry, Ask), Rescan, Quit,
    /// Looks for another player, on the local network or not; no longer; at this address.
    Online(Entry, bool), Alone, Call(std::net::SocketAddrV4) }

fn tabs() -> [(&'static str, u32); 3] { [(tr("TOUS", "ALL"), PALE), (tr("FAVORIS", "FAVORITES"), GOLD), (tr("RÉCENTS", "RECENT"), 0x35B8C8)] }
/// Covers side by side, then pictures of mods.
const COLUMNS: usize = 3;
const MODS: usize = 5;
/// Lines of a description seen at once, and letters on each.
const LINES: usize = 11;
const WIDE: usize = 44;
fn described(page: &Mods, at: usize) -> Vec<String> { let t = page.list.get(at).map(|i| i.about.as_str()).filter(|t| !t.is_empty()).unwrap_or(&page.about); t.lines().flat_map(|l| wrapped(l, WIDE)).collect() }
fn waiting(page: Mods, past: Vec<(Mods, usize)>) -> View { View::Mods { page, at: 0, sure: false, read: 0, past } }
/// Colours of a few places of a picture, for the background: 4 across, 3 down.
type Mood = [[f32; 3]; 12];
fn mood(p: Option<&(usize, Vec<u32>)>, color: u32) -> Mood {
    std::array::from_fn(|k| {
        let mut sum = [0.0; 3];
        for n in 0..64 {
            let c = p.map_or(color, |(w, d)| { let h = d.len() / w; d[((k / 4 * 8 + n / 8) * h / 24) * w + (k % 4 * 8 + n % 8) * w / 32] });
            for (q, s) in sum.iter_mut().enumerate() { *s += (c >> (16 - q * 8) & 255) as f32; }
        }
        // Without a cover, the light comes from the top.
        let light = if p.is_some() { 0.42 } else { [0.34, 0.2, 0.1][k / 4] } / 64.0;
        sum.map(|s| s * light + 9.0)
    })
}
/// The background, from one row of dots to another.
fn wash(s: &mut Screen, m: &Mood, from: usize, to: usize) {
    let between = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] { std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t) };
    // By squares of 4 dots: no one sees them.
    for (y, rows) in s[from * PW..to * PW].chunks_mut(PW * 4).enumerate() {
        let v = ((from + y * 4) as f32 / PH as f32 * 3.0 - 0.5).clamp(0.0, 2.0);
        let j = (v as usize).min(1);
        let line: [[f32; 3]; 4] = std::array::from_fn(|i| between(m[j * 4 + i], m[j * 4 + 4 + i], v - j as f32));
        let (first, rest) = rows.split_at_mut(PW);
        for (x, o) in first.chunks_mut(4).enumerate() {
            let u = (x as f32 * 16.0 / PW as f32 - 0.5).clamp(0.0, 3.0);
            let i = (u as usize).min(2);
            let c = between(line[i], line[i + 1], u - i as f32);
            o.fill((c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32);
        }
        for r in rest.chunks_mut(PW) { r.copy_from_slice(first); }
    }
}
/// Words on lines of `n` letters at most.
fn wrapped(t: &str, n: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for w in t.split_whitespace() {
        match out.last_mut() { Some(l) if l.chars().count() + 1 + w.chars().count() <= n => { l.push(' '); l.push_str(w); } _ => out.push(w.chars().take(n).collect()) }
    }
    out
}
/// A game without a cover: its cartridge, in dots.
fn cartridge(s: &mut Screen, [x, y, w, h]: [i32; 4], name: &str) {
    let cw = w * 9 / 10;
    let x = x + (w - cw) / 2;
    curved(s, [x, y, cw, h], 6, 0x86868C);
    // Its ridges on the left, the label on the right.
    for k in 0..(h - 24).max(0) / 7 { fill(s, PW, x + 5, y + 12 + k * 7, cw / 7, 3, 0x5E5E66); }
    let (lx, ly, lw, lh) = (x + cw / 5 + 2, y + 8, cw * 3 / 4, h - 28);
    // Too small to be read while it comes.
    if lh < 32 || lw < 32 { return; }
    curved(s, [lx, ly, lw, lh], 4, 0x16161C);
    fill(s, PW, lx, ly + 6, lw, 5, COLOR);
    fill(s, PW, lx, ly + lh - 9, lw, 2, 0x3C5AA8);
    let lines = wrapped(name.split(" (").next().unwrap_or(name), (lw as usize / 16).max(1));
    let n = lines.len().min((lh as usize - 20) / 18);
    let top = ly + 13 + (lh - 22 - n as i32 * 18) / 2;
    for (k, l) in lines.iter().take(n).enumerate() {
        let left = lx + (lw - l.chars().count() as i32 * 16) / 2;
        for (i, c) in l.chars().enumerate() { print(s, PW, left + i as i32 * 16, top + k as i32 * 18, c, WHITE, 2); }
    }
}
/// A picture as large as its place allows, over its shadow, in dots.
fn framed(s: &mut Screen, [x, y, w, h]: [i32; 4], (pw, d): &(usize, Vec<u32>), edge: Option<u32>) {
    let (pw, ph) = (*pw as i32, (d.len() / pw) as i32);
    let (fw, fh) = if pw * h > ph * w { (w, (ph * w / pw).max(1)) } else { ((pw * h / ph).max(1), h) };
    let (x, y) = (x + (w - fw) / 2, y + (h - fh) / 2);
    shade(s, [x + 5, y + 6, fw, fh], 120);
    if let Some(c) = edge { fill(s, PW, x - 4, y - 4, fw + 8, fh + 8, c); }
    paste(s, PW, [x, y, fw, fh], d, pw as usize);
}

pub struct Launcher {
    pub cfg: Config, pub games: Vec<Game>,
    /// Folder of the mods.
    pub mods: PathBuf,
    /// Games of the current tab that match the search.
    shown: Vec<usize>, at: usize, tab: usize, search: String,
    view: View, pub status: String, pub tick: u32,
    /// Ticks since the selection last moved.
    pub still: u32,
    /// Pictures since the tab, or the page of mods, was opened.
    open: u32,
    /// First rows shown, games then mods, on their way.
    slide: f32, turn: f32,
    mood: Mood,
}
/// Moves among `n` things on lines of `wide`.
fn walk(at: usize, n: usize, wide: usize, i: &Input) -> usize {
    let last = n.saturating_sub(1);
    if i.right { (at + 1).min(last) } else if i.left { at.saturating_sub(1) }
    else if i.down { if at + wide <= last { at + wide } else if at / wide < last / wide { last } else { at } }
    else if i.up { if at >= wide { at - wide } else { at } } else { at }
}
/// First line to show for the selected one to be in the middle of three.
fn first(at: usize, n: usize, wide: usize) -> usize { (at / wide).saturating_sub(1).min(n.div_ceil(wide).saturating_sub(3)) }

fn folders(p: &Path) -> Vec<String> {
    // Without a parent: the drives.
    #[cfg(not(windows))]
    if p.as_os_str().is_empty() { return crate::linux::drives(); }
    if p.as_os_str().is_empty() { return ('A'..='Z').map(|d| format!("{d}:\\")).filter(|d| Path::new(d).is_dir()).collect(); }
    let mut l: Vec<String> = std::fs::read_dir(p).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| cfg!(windows) || !n.starts_with('.')).collect();
    l.sort_by_key(|n| n.to_lowercase());
    l.insert(0, "..".into());
    l.insert(0, tr("CHOISIR CE DOSSIER", "CHOOSE THIS FOLDER").into());
    l
}

impl Launcher {
    pub fn new(cfg: Config, games: Vec<Game>) -> Launcher {
        let mut l = Launcher { cfg, games, mods: PathBuf::new(), shown: vec![], at: 0, tab: 0, search: String::new(), view: View::List, status: String::new(), tick: 0, still: 0, open: 0, slide: 0.0, turn: 0.0, mood: mood(None, 0) };
        l.filter();
        if l.games.is_empty() { l.browse(); }
        l
    }
    fn browse(&mut self) {
        let path = if self.cfg.dir.is_dir() { self.cfg.dir.clone() } else { PathBuf::new() };
        self.view = View::Folder { list: folders(&path), path, at: 0 };
    }
    pub fn filter(&mut self) {
        let words: Vec<String> = self.search.to_lowercase().split_whitespace().map(String::from).collect();
        let keep = |g: &Game| {
            let name = g.entry.name.to_lowercase();
            words.iter().all(|w| name.contains(w)) && match self.tab { 0 => true, 1 => self.cfg.favorites.contains(&g.entry.id()), _ => self.cfg.recents.contains(&g.entry.id()) }
        };
        self.shown = (0..self.games.len()).filter(|&i| keep(&self.games[i])).collect();
        if self.tab == 2 { let r = &self.cfg.recents; let g = &self.games; self.shown.sort_by_cached_key(|&i| { let id = g[i].entry.id(); r.iter().position(|n| *n == id) }); }
        self.at = self.at.min(self.shown.len().saturating_sub(1));
        self.still = 0;
    }
    pub fn selected(&self) -> Option<&Game> { self.shown.get(self.at).map(|&i| &self.games[i]) }
    pub fn selected_mut(&mut self) -> Option<&mut Game> { self.shown.get(self.at).map(|&i| &mut self.games[i]) }
    /// What can be done with a game.
    fn actions(&self, g: &Game) -> Vec<(Action, &'static str)> {
        let mut l = if g.left && self.cfg.resume { vec![(Action::Go, tr("REPRENDRE LA PARTIE", "CONTINUE THE GAME")), (Action::Play, tr("RECOMMENCER LE JEU", "START AGAIN"))] } else { vec![(Action::Play, tr("JOUER", "PLAY"))] };
        if g.state { l.push((Action::Resume, tr("REPRENDRE L'ÉTAT SAUVÉ", "RESUME SAVED STATE"))); }
        l.push((Action::Star, if self.cfg.favorites.contains(&g.entry.id()) { tr("RETIRER DES FAVORIS", "REMOVE FROM FAVORITES") } else { tr("AJOUTER AUX FAVORIS", "ADD TO FAVORITES") }));
        l.push((Action::Mods, tr("MODS ET TEXTURES HD...", "MODS AND HD TEXTURES...")));
        l.push((Action::Online, tr("JOUER À DEUX EN RÉSEAU...", "PLAY ONLINE WITH A FRIEND...")));
        l
    }
    /// What GameBanana or the disk answered, unless the player went on to something else.
    pub fn found(&mut self, r: Result<Mods, String>) {
        let View::Mods { page, at, past, .. } = &mut self.view else { return };
        if !page.list.is_empty() { return; }
        (self.turn, self.open) = (0.0, 0);
        match r {
            Ok(p) => (*page, *at) = (p, 0),
            Err(why) => { self.status = why; match past.pop() { Some(p) => (*page, *at) = p, None => self.view = View::List } }
        }
    }
    /// Our own code for the Internet.
    pub fn known(&mut self, own: &str) { if let View::Online { code, .. } = &mut self.view { *code = own.into(); } }
    /// The other player is there, or never will be.
    pub fn found_player(&mut self) { if matches!(self.view, View::Online { .. }) { self.view = View::List; } }
    pub fn played(&mut self, id: String) {
        self.cfg.recents.retain(|n| *n != id);
        self.cfg.recents.insert(0, id);
        self.cfg.recents.truncate(30);
    }
    /// Pictures to look for, those on the screen and just below, once the player stops there.
    pub fn wanted(&self) -> Vec<String> {
        if let View::Mods { page, at, .. } = &self.view {
            let (from, n) = if page.gallery { (first(*at, page.list.len(), MODS) * MODS, 4 * MODS) } else { (at.saturating_sub(1), 3) };
            return page.list.iter().skip(from).take(n).map(|i| &i.picture).chain([&page.picture]).filter(|p| !p.is_empty()).cloned().collect();
        }
        if !self.cfg.covers || self.still < 8 { return vec![]; }
        self.shown.iter().skip(first(self.at, self.shown.len(), COLUMNS) * COLUMNS).take(4 * COLUMNS).map(|&g| self.cover(&self.games[g])).collect()
    }
    fn cover(&self, g: &Game) -> String { format!("0/{}", g.entry.name) }

    pub fn update(&mut self, i: &Input) -> Order {
        let keys = i.ok;
        let i = &mut i.aimed();
        // Under the settings, the covers are still drawn but no longer listen.
        if let View::Settings(_) = self.view { i.ok = keys; }
        self.tick = self.tick.wrapping_add(1);
        self.still = self.still.saturating_add(1);
        self.open = self.open.saturating_add(1);
        self.slide += (first(self.at, self.shown.len(), COLUMNS) as f32 - self.slide) * 0.25;
        if let View::Mods { page, at, .. } = &self.view { self.turn += (first(*at, page.list.len(), MODS) as f32 - self.turn) * 0.25; }
        match &mut self.view {
            View::Settings(b) => match b.update(i, &mut self.cfg) { Wish::Nothing => {} Wish::Close => self.view = View::List, Wish::Folder => self.browse() },
            View::Folder { path, list, at } => {
                let n = list.len();
                i.pick(at, n);
                if i.back { self.view = View::List; if self.games.is_empty() { return Order::Quit; } return Order::Nothing; }
                if i.page_down { *at = (*at + 10).min(n.saturating_sub(1)); } else if i.page_up { *at = at.saturating_sub(10); } else { *at = step(*at, n, i); }
                if i.ok && n > 0 {
                    let drives = path.as_os_str().is_empty();
                    match (*at, drives) {
                        (0, false) => { self.cfg.dir = path.clone(); self.view = View::List; return Order::Rescan; }
                        (1, false) => *path = path.parent().map(PathBuf::from).unwrap_or_default(),
                        _ => *path = path.join(&list[*at]),
                    }
                    *list = folders(path);
                    *at = 0;
                }
            }
            View::Mods { page, at, sure, read, past } => {
                let n = page.list.len();
                if *sure {
                    if i.back { *sure = false; }
                    if !i.ok { return Order::Nothing; }
                    let Some((entry, item)) = self.shown.get(self.at).map(|&g| self.games[g].entry.clone()).zip(page.list.get(*at)) else { self.view = View::List; return Order::Nothing };
                    let ask = match &item.pick { Pick::Play(p) => Ask::Delete(p.clone(), false), Pick::Delete(p) => Ask::Delete(p.clone(), true), Pick::Ask(_) => { *sure = false; return Order::Nothing } };
                    self.view = waiting(Mods::default(), vec![]);
                    return Order::Ask(entry, ask);
                }
                if i.back {
                    match past.pop() { Some(p) => { (*page, *at) = p; (*read, self.turn, self.open, self.still) = (0, first(*at, page.list.len(), MODS) as f32, 0, 0); } None => self.view = View::List }
                    return Order::Nothing;
                }
                let was = *at;
                i.pick(at, n);
                if *at != was { (self.still, *read) = (0, 0); self.status.clear(); }
                let Some(item) = page.list.get(*at).cloned() else { return Order::Nothing };
                let ours = match &item.pick { Pick::Play(p) => p.starts_with(&self.mods), Pick::Delete(_) => true, Pick::Ask(_) => false };
                if (i.erase || i.menu || i.key == Some(0x2E)) && !matches!(item.pick, Pick::Ask(_)) || i.ok && matches!(item.pick, Pick::Delete(_)) {
                    if ours { *sure = true; } else { self.status = tr("CE MOD EST À CÔTÉ DU JEU: SEULS CEUX DU PROGRAMME SONT SUPPRIMÉS ICI", "THIS MOD IS BESIDE THE GAME: ONLY THOSE OF THE PROGRAM ARE DELETED HERE").into(); }
                    return Order::Nothing;
                }
                if i.ok {
                    self.status.clear();
                    let Some(mut entry) = self.shown.get(self.at).map(|&g| self.games[g].entry.clone()) else { self.view = View::List; return Order::Nothing };
                    match item.pick {
                        Pick::Play(patch) => { self.view = View::List; self.played(entry.id()); entry.patch = Some(patch); return Order::Play(entry, From::Start); }
                        Pick::Ask(ask) => {
                            let next = Mods { picture: if item.picture.is_empty() { page.picture.clone() } else { item.picture }, title: item.name, ..Mods::default() };
                            let mut past = std::mem::take(past);
                            // What is installed or deleted changes the pages before.
                            if matches!(ask, Ask::Install { .. }) { past.clear(); } else { past.push((std::mem::take(page), *at)); }
                            self.view = waiting(next, past);
                            return Order::Ask(entry, ask);
                        }
                        Pick::Delete(_) => return Order::Nothing,
                    }
                }
                let last = *at;
                // The description turns its pages where the gallery turns its own.
                *at = if !page.gallery { let long = described(page, *at).len(); if i.page_down && *read + LINES < long { *read += LINES; } else if i.page_up { *read = read.saturating_sub(LINES); } step(*at, n, i) }
                    else if i.page_down { (*at + 3 * MODS).min(n - 1) } else if i.page_up { at.saturating_sub(3 * MODS) } else { walk(*at, n, MODS, i) };
                if *at != last { (self.still, *read) = (0, 0); self.status.clear(); }
            }
            View::Online { game, local, at, typed, called, .. } => {
                if i.back { let wait = local.is_some(); self.view = View::List; self.status.clear(); return if wait { Order::Alone } else { Order::Nothing }; }
                let Some(near) = *local else {
                    i.over(at, 2);
                    *at = step(*at, 2, i);
                    if i.ok { *local = Some(*at == 0); return Order::Online(game.clone(), *at == 0); }
                    return Order::Nothing;
                };
                if near { return Order::Nothing; }
                if i.erase { typed.pop(); }
                for c in i.text.chars().filter(char::is_ascii_alphanumeric) { if typed.len() < CODE { typed.push(c.to_ascii_uppercase()); } }
                if i.ok && typed.len() == CODE {
                    if let Some(a) = decode(typed) { *called = true; self.status.clear(); return Order::Call(a); }
                    self.status = tr("CE CODE EST FAUX", "THIS CODE IS WRONG").into();
                }
            }
            View::Actions(k) => {
                let k = *k;
                let Some(g) = self.selected() else { self.view = View::List; return Order::Nothing };
                let list = self.actions(g);
                let mut k = k;
                i.over(&mut k, list.len());
                let (id, entry) = (g.entry.id(), g.entry.clone());
                self.view = if i.back || i.ok { View::List } else { View::Actions(step(k, list.len(), i)) };
                if i.ok {
                    let action = list[k.min(list.len() - 1)].0;
                    match action {
                        Action::Play | Action::Go | Action::Resume => {
                            self.played(id);
                            return Order::Play(entry, match action { Action::Go => From::Left, Action::Resume => From::State, _ => From::Start });
                        }
                        Action::Mods => self.view = View::Mods { page: mods::local(&entry, &self.mods), at: 0, sure: false, read: 0, past: vec![] },
                        Action::Online => { self.status.clear(); self.view = View::Online { game: entry, local: None, at: 0, code: String::new(), typed: String::new(), called: false }; }
                        Action::Star => {
                            if self.cfg.favorites.contains(&id) { self.cfg.favorites.retain(|n| *n != id); } else { self.cfg.favorites.push(id); }
                            self.filter();
                        }
                    }
                }
            }
            View::List => {
                let (at, tab) = (self.at, self.tab);
                let last = self.shown.len().saturating_sub(1);
                if let (true, Some(t)) = (i.click, i.aim.and_then(|k| k.checked_sub(TABS))) { (self.tab, i.ok) = (t, false); }
                i.pick(&mut self.at, last + 1);
                if i.menu || i.f1 { self.view = View::Settings(Board::launcher(&self.cfg, i.pad != 0)); return Order::Nothing; }
                if i.back { if self.search.is_empty() { return Order::Quit; } self.search.clear(); self.filter(); }
                if i.erase { self.search.pop(); self.filter(); }
                if !i.text.is_empty() { self.search += &i.text; self.at = 0; self.filter(); }
                if i.page_down { self.tab = (self.tab + 1) % tabs().len(); } else if i.page_up { self.tab = (self.tab + tabs().len() - 1) % tabs().len(); }
                if self.tab != tab { (self.at, self.slide, self.open) = (0, 0.0, 0); self.filter(); return Order::Nothing; }
                self.at = walk(self.at, last + 1, COLUMNS, i);
                if self.at != at { self.still = 0; }
                if i.ok && !self.shown.is_empty() { self.status.clear(); self.view = View::Actions(0); }
            }
        }
        Order::Nothing
    }

    /// The settings, drawn over the launcher at the size of the window.
    pub fn board(&self) -> Option<&Board> { if let View::Settings(b) = &self.view { Some(b) } else { None } }
    /// `preview`: the selected game being played, or why it cannot be. `art`: covers and pictures of the mods, by name.
    pub fn draw(&mut self, s: &mut Screen, preview: Result<&Source, &str>, art: &Pictures) {
        let w = W as i32;
        let picture = |name: &str| art.get(name).and_then(|p| p.as_ref());
        let color = COLOR;
        // The room takes the colours of the game.
        let cover = self.selected().and_then(|g| picture(&self.cover(g)));
        for (m, to) in self.mood.iter_mut().flatten().zip(mood(cover, color).iter().flatten()) { *m += (to - *m) * 0.08; }
        wash(s, &self.mood, 0, PH);
        no_spots();
        // The selected one last: it covers its neighbours.
        let from = self.slide.floor() as usize * COLUMNS;
        let near = |k: &usize| *k != self.at;
        for k in (from..(from + 4 * COLUMNS).min(self.shown.len())).filter(near).chain((!self.shown.is_empty()).then_some(self.at)) {
            let g = &self.games[self.shown[k]];
            let on = k == self.at;
            let (cx, cy) = ((8 + (k % COLUMNS) as i32 * 99 + 48) * D, 60 * D + (((k / COLUMNS) as f32 - self.slide) * 89.0 * D as f32) as i32 + 43 * D);
            let grow = if on { 1.0 + 0.13 * slow(self.still, 12) } else { 1.0 } * if matches!(self.view, View::List) { pop(self.open, k.saturating_sub(from)) } else { 1.0 };
            let (tw, th) = ((92.0 * D as f32 * grow) as i32, (82.0 * D as f32 * grow) as i32);
            if th < 24 { continue; }
            let place = [cx - tw / 2, cy - th / 2, tw, th];
            spot(cx / D - 48, (cy / D - 43).max(56), 96, 86, k);
            // Its edge breathes.
            let edge = on.then(|| blend(color, WHITE, (64.0 + 64.0 * (self.tick as f32 * 0.08).sin()) as u32));
            match picture(&self.cover(g)) {
                Some(p) => { framed(s, place, p, edge); }
                None => {
                    if let Some(c) = edge { let cw = tw * 9 / 10; curved(s, [cx - cw / 2 - 4, cy - th / 2 - 4, cw + 8, th + 8], 13, c); }
                    cartridge(s, place, &g.entry.name);
                }
            }
            if self.cfg.favorites.contains(&g.entry.id()) { curved(s, [cx + tw / 2 - 26, cy - th / 2 - 2, 26, 26], 13, BLACK); letter(s, PW, cx + tw / 2 - 21, cy - th / 2 + 3, STAR, GOLD, 2); }
        }
        if self.shown.is_empty() { middle(s, 155, 180, tr("AUCUN JEU ICI", "NO GAMES HERE"), PALE); }
        // Where the list is.
        let lines = self.shown.len().div_ceil(COLUMNS);
        if lines > 3 { let h = (270 * 3 / lines as i32).max(10); round(s, 306, 60, 3, 270, 1, BLACK); round(s, 306, 60 + ((270 - h) as f32 * self.slide / (lines - 3) as f32) as i32, 3, h, 1, color); }
        // Covers go under both ends of the screen.
        wash(s, &self.mood, 0, 56 * DOTS);
        shade(s, [0, 0, PW as i32, 30 * D], 150);
        rect(s, 0, 30, w, 1, color);
        for (k, c) in "NES RECOMP".chars().enumerate() { glyph(s, 12 + k as i32 * 17, 8, c as u8, if k < 3 { color } else { WHITE }, 2); }
        let count = match self.shown.len() { 1 => tr("1 JEU", "1 GAME").into(), n => trf!("{n} JEUX", "{n} GAMES") };
        text(s, w - 12 - count.chars().count() as i32 * 8, 12, &count, PALE);
        let mut x = 8;
        for (k, (t, c)) in tabs().iter().enumerate() {
            let width = t.chars().count() as i32 * 8 + 10;
            if k == self.tab { round(s, x, 37, width, 14, 7, *c); }
            spot(x, 34, width, 20, TABS + k);
            text(s, x + 5, 40, t, if k == self.tab { BLACK } else { PALE });
            x += width + 3;
        }
        let (px, py, pw, ph) = television(s, preview.is_ok());
        if !self.shown.is_empty() { spot(px as i32, py as i32, pw as i32, ph as i32, self.at); }
        match preview {
            Ok(p) => crate::ui::picture(s, p, (px, py, pw, ph)),
            Err(why) => {
                rect(s, px as i32, py as i32, pw as i32, ph as i32, BLACK);
                for (k, l) in why.lines().enumerate() { middle(s, (px + pw / 2) as i32, (py + ph / 2) as i32 - 4 + k as i32 * 12, l, GREY); }
            }
        }
        wash(s, &self.mood, 332 * DOTS, PH);
        if let Some(g) = self.selected() {
            text(s, 316, 322, &fitted(&g.entry.name, 39, Some(self.still)), WHITE);
        }
        let find = trf!("CHERCHER: {}{}", "SEARCH: {}{}", fitted(&self.search, 40, None), if self.tick / 20 % 2 == 0 { "_" } else { " " });
        let help = match &self.view { View::Mods { sure: true, .. } => tr("ENTRÉE:SUPPRIMER  ÉCHAP:GARDER", "ENTER:DELETE  ESC:KEEP"), View::Mods { page, at, .. } => match page.list.get(*at).map(|i| &i.pick) { Some(Pick::Play(_)) => tr("ENTRÉE:JOUER  SUPPR:SUPPRIMER  PAGE HAUT/BAS:LIRE  ÉCHAP:RETOUR", "ENTER:PLAY  DEL:DELETE  PAGE UP/DOWN:READ  ESC:BACK"), Some(Pick::Delete(_)) => tr("ENTRÉE:SUPPRIMER  PAGE HAUT/BAS:LIRE  ÉCHAP:RETOUR", "ENTER:DELETE  PAGE UP/DOWN:READ  ESC:BACK"), _ if page.gallery => tr("ENTRÉE:VOIR LE MOD  ÉCHAP:RETOUR", "ENTER:VIEW MOD  ESC:BACK"), _ => tr("ENTRÉE:CHOISIR  PAGE HAUT/BAS:LIRE  ÉCHAP:RETOUR", "ENTER:CHOOSE  PAGE UP/DOWN:READ  ESC:BACK") }, View::Actions(_) | View::Folder { .. } | View::Online { .. } => tr("ENTRÉE:CHOISIR  ÉCHAP:RETOUR", "ENTER:CHOOSE  ESC:BACK"), _ => tr("ENTRÉE:JOUER  PAGE:ONGLETS  F1:RÉGLAGES  LETTRES:CHERCHER  ÉCHAP:QUITTER", "ENTER:PLAY  PAGE:TABS  F1:SETTINGS  LETTERS:SEARCH  ESC:QUIT") };
        // Over the menus too, which come after.
        let foot = |s: &mut Screen| {
            if !self.status.is_empty() { veil(s, 0, 338, w, 22, BLACK, 215); text(s, 12, 346, &fitted(&self.status, 76, Some(self.tick)), GOLD); }
            else if matches!(self.view, View::List) && !self.search.is_empty() { veil(s, 0, 338, w, 22, BLACK, 215); text(s, 12, 346, &find, WHITE); }
            else { hints(s, help); }
        };
        foot(s);
        if !matches!(self.view, View::List | View::Settings(_)) { shade(s, [0, 31 * D, PW as i32, 307 * D], 130); no_spots(); }
        match &self.view {
            View::List | View::Settings(_) => {}
            View::Actions(k) => {
                let Some(g) = self.selected() else { return };
                let list = self.actions(g);
                let up = (1.0 - slow(self.still, 10)) * 16.0;
                let high = (64 + list.len() as i32 * 25).max(196);
                let y = 92 - (high - 196) / 2 + up as i32;
                panel(s, 110, y, 420, high, color);
                match cover { Some(p) => framed(s, [124, y + 14, 140, 142].map(|v| v * D), p, None), None => cartridge(s, [130, y + 20, 128, 130].map(|v| v * D), &g.entry.name) }
                for (k, l) in wrapped(&g.entry.name, 29).iter().take(3).enumerate() { text(s, 280, y + 16 + k as i32 * 12, l, WHITE); }
                for (n, (_, l)) in list.iter().enumerate() {
                    let (by, on) = (y + 60 + n as i32 * 25, n == *k);
                    spot(280, by, 236, 25, n);
                    round(s, 280, by, 236, 21, 6, if on { color } else { EDGE });
                    text(s, 290, by + 7, l, WHITE);
                }
            }
            View::Mods { page, at, .. } if page.gallery => {
                shade(s, [0, 31 * D, PW as i32, 307 * D], 150);
                let n = page.list.len();
                let from = self.turn.floor() as usize * MODS;
                for k in (from..(from + 4 * MODS).min(n)).filter(|k| k != at).chain([*at]) {
                    let (i, on) = (&page.list[k], k == *at);
                    let grow = if on { slow(self.still, 10) * 8.0 } else { 0.0 } as i32;
                    let (x, y) = ((14 + (k % MODS) as i32 * 124) * D, 56 * D + (((k / MODS) as f32 - self.turn) * 92.0 * D as f32) as i32);
                    let (pw, ph) = { let p = pop(self.open, k.saturating_sub(from)); (((116 * D + 2 * grow) as f32 * p) as i32, ((74 * D + 2 * grow) as f32 * p) as i32) };
                    if ph < 24 { continue; }
                    spot(x / D, y / D, 116, 90, k);
                    let place = [x + 58 * D - pw / 2, y + 37 * D - ph / 2, pw, ph];
                    match picture(&i.picture) { Some(p) => framed(s, place, p, on.then_some(GOLD)), None => { if on { curved(s, [place[0] - 4, place[1] - 4, place[2] + 8, place[3] + 8], 12, GOLD); } curved(s, place, 8, PANEL); } }
                    let name = fitted(&i.name, 14, on.then_some(self.still));
                    let (tx, ty) = (x / D + 58 - name.chars().count() as i32 * 4, y / D + 79);
                    text(s, tx, ty, &name, if on { WHITE } else { PALE });
                }
                // Under both ends too.
                rect(s, 0, 31, w, 18, BLACK);
                text(s, 12, 36, &page.title, GOLD);
                let count = trf!("{} SUR {n}", "{} OF {n}", at + 1);
                text(s, w - 12 - count.chars().count() as i32 * 8, 36, &count, PALE);
                rect(s, 0, 328, w, 10, BLACK);
                foot(s);
                middle(s, 320, 329, &fitted(&page.list[*at].name, 76, Some(self.still)), WHITE);
            }
            // The chosen one with its picture and its words, above the list.
            View::Mods { page, at, sure, read, .. } => {
                shade(s, [0, 31 * D, PW as i32, 307 * D], 225);
                let item = page.list.get(*at);
                match item.map(|i| &i.picture).filter(|p| !p.is_empty()).or(Some(&page.picture)).and_then(|p| picture(p)).or(cover) {
                    Some(p) => framed(s, [12, 56, 246, 140].map(|v| v * D), p, None),
                    None => if let Some(g) = self.selected() { cartridge(s, [70, 58, 130, 134].map(|v| v * D), &g.entry.name) },
                }
                let words = described(page, *at);
                text(s, 272, 58, &fitted(item.map_or(&page.title, |i| &i.name), WIDE, Some(self.still)), GOLD);
                for (k, l) in words.iter().skip(*read).take(LINES).enumerate() { text(s, 272, 74 + k as i32 * 11, l, PALE); }
                if words.len() > LINES { round(s, 630, 74, 3, 118, 1, BLACK); let h = (118 * LINES / words.len()).max(8); round(s, 630, 74 + ((118 - h) * read / (words.len() - LINES).max(1)).min(118 - h) as i32, 3, h as i32, 1, color); }
                rect(s, 0, 204, w, 1, EDGE);
                if page.list.is_empty() { text(s, 26, 214, &trf!("UN INSTANT{}", "ONE MOMENT{}", ".".repeat(self.tick as usize / 16 % 4)), WHITE); }
                let from = at.saturating_sub(3).min(page.list.len().saturating_sub(7));
                for (k, i) in page.list.iter().enumerate().skip(from).take(7) {
                    let (y, on) = (214 + (k - from) as i32 * 16, k == *at);
                    spot(8, y - 4, w - 16, 16, k);
                    if on { round(s, 8, y - 4, w - 16, 15, 5, COLOR); }
                    text(s, 26, y, &fitted(&i.name, 62, on.then_some(self.still)), if on { WHITE } else { PALE });
                    text(s, w - 16 - i.note.chars().count() as i32 * 8, y, &i.note, if on { WHITE } else { GREY });
                }
                rect(s, 0, 31, w, 18, BLACK);
                text(s, 12, 36, &fitted(&page.title, 66, Some(self.still)), GOLD);
                if page.list.len() > 7 { let count = format!("{}/{}", at + 1, page.list.len()); text(s, w - 12 - count.chars().count() as i32 * 8, 36, &count, PALE); }
                if let (true, Some(i)) = (*sure, item) {
                    shade(s, [0, 31 * D, PW as i32, 307 * D], 150);
                    panel(s, 130, 130, 380, 92, GOLD);
                    middle(s, 320, 144, tr("SUPPRIMER DU DISQUE ?", "DELETE FROM THE DISK?"), GOLD);
                    middle(s, 320, 162, &fitted(&i.name, 44, Some(self.tick)), WHITE);
                    middle(s, 320, 178, &trf!("{} LIBÉRÉS, SANS RETOUR POSSIBLE", "{} FREED, CANNOT BE UNDONE", i.note), PALE);
                    middle(s, 320, 200, tr("ENTRÉE: SUPPRIMER    ÉCHAP: GARDER", "ENTER: DELETE    ESC: KEEP"), WHITE);
                }
            }
            View::Online { local, at, code, typed, called, .. } => {
                let line = |a: &str, b: String| (a.to_string(), b);
                let split = |c: &str| { let c: String = format!("{c:_<CODE$}"); format!("{}-{}", &c[..CODE / 2], &c[CODE / 2..]) };
                let dots = ".".repeat(self.tick as usize / 20 % 4);
                let lines = match local {
                    None => vec![line(tr("MÊME RÉSEAU (LOCAL)", "SAME NETWORK (LOCAL)"), String::new()), line(tr("PAR INTERNET", "OVER THE INTERNET"), String::new())],
                    Some(true) => vec![line(&trf!("RECHERCHE{dots}", "SEARCHING{dots}"), String::new()), line(tr("SUR L'AUTRE PC, CHOISISSEZ", "ON THE OTHER PC, CHOOSE"), String::new()), line(tr("LE MÊME JEU ET CE MENU", "THE SAME GAME AND THIS MENU"), String::new())],
                    Some(false) => vec![line(tr("VOTRE CODE", "YOUR CODE"), if code.is_empty() { dots } else { split(code) }), line(tr("SON CODE", "THEIR CODE"), split(typed)),
                        line(&if *called { trf!("APPEL{}", "CALLING{}", ".".repeat(self.tick as usize / 20 % 4)) } else { tr("TAPEZ SON CODE PUIS ENTRÉE", "TYPE THEIR CODE THEN ENTER").into() }, String::new())],
                };
                menu(s, tr("JOUER À DEUX EN RÉSEAU", "PLAY ONLINE WITH A FRIEND"), &lines, (match local { None => *at, Some(true) => 0, _ => 1 }, 0), self.tick, tr("Les deux PC ont le même jeu et la même version du programme.", "Both PCs have the same game and the same version of the program."));
            }
            View::Folder { path, list, at } => {
                let from = at.saturating_sub(6).min(list.len().saturating_sub(14));
                let lines: Vec<_> = list.iter().skip(from).take(14).map(|l| (fitted(l, SIDE_TEXT, None), String::new())).collect();
                let title = if path.as_os_str().is_empty() { tr("OÙ SONT VOS JEUX ?", "WHERE ARE YOUR GAMES?").into() } else { path.to_string_lossy() };
                menu(s, &title, &lines, (*at, from), self.tick, "");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::Item;
    fn blank() -> Box<Screen> { vec![0; PW * PH].into_boxed_slice().try_into().unwrap() }
    fn press(l: &mut Launcher, f: impl Fn(&mut Input)) -> Order { let mut i = Input::default(); f(&mut i); l.update(&i) }
    fn entry(n: &str, kind: u8) -> Entry { Entry { name: n.into(), kind, place: crate::zip::Place::File(n.into()), patch: None } }
    fn launcher() -> Launcher {
        let g = |n: &str, k: u8| Game { entry: entry(n, k), state: false, left: false };
        Launcher::new(Config::default(), vec![g("Kirby", 0), g("Metroid Fusion", 0), g("Metroid II", 0), g("Zelda", 0)])
    }

    #[test]
    fn search_then_play() {
        let mut l = launcher();
        press(&mut l, |i| i.text = "oid met".into());
        assert_eq!(l.shown, [1, 2]);
        press(&mut l, |i| i.right = true);
        press(&mut l, |i| i.ok = true);
        assert_eq!(press(&mut l, |i| i.ok = true), Order::Play(entry("Metroid II", 0), From::Start));
        assert_eq!(l.cfg.recents, ["Metroid II"]);
        // A saved state adds a line below.
        l.selected_mut().unwrap().state = true;
        press(&mut l, |i| i.ok = true); press(&mut l, |i| i.down = true);
        assert_eq!(press(&mut l, |i| i.ok = true), Order::Play(entry("Metroid II", 0), From::State));
        // Escape clears the search before leaving.
        assert_eq!(press(&mut l, |i| i.back = true), Order::Nothing);
        assert_eq!((l.shown.len(), press(&mut l, |i| i.back = true)), (4, Order::Quit));
    }

    #[test]
    fn tabs_and_favorites() {
        let mut l = launcher();
        press(&mut l, |i| i.ok = true); press(&mut l, |i| i.down = true); press(&mut l, |i| i.ok = true);
        assert_eq!(l.cfg.favorites, ["Kirby"]);
        for shown in [&[0][..], &[], &[0, 1, 2, 3]] { press(&mut l, |i| i.page_down = true); assert_eq!(l.shown, shown); }
    }

    #[test]
    fn a_mod_is_found_then_played() {
        let mut l = launcher();
        let open = |l: &mut Launcher| { press(l, |i| i.ok = true); for _ in 0..2 { press(l, |i| i.up = true); } press(l, |i| i.ok = true); };
        l.mods = "mods".into();
        open(&mut l);
        assert_eq!(press(&mut l, |i| i.ok = true), Order::Ask(entry("Kirby", 0), Ask::Mods));
        // Nothing to choose until the answer comes.
        assert_eq!(press(&mut l, |i| i.ok = true), Order::Nothing);
        let page = || Mods { title: "t".into(), list: ["mods/k/Autre.ips", "Kirby - Bleu.ips"].map(|p| Item { name: p.into(), note: "1 KO".into(), pick: Pick::Play(p.into()), picture: String::new(), about: "Des mots. ".repeat(90) }).into(), ..Mods::default() };
        l.found(Ok(page()));
        // Deleting asks first, and only what is ours.
        press(&mut l, |i| i.erase = true);
        press(&mut l, |i| i.back = true);
        press(&mut l, |i| i.menu = true);
        assert_eq!(press(&mut l, |i| i.ok = true), Order::Ask(entry("Kirby", 0), Ask::Delete("mods/k/Autre.ips".into(), false)));
        l.found(Ok(page()));
        press(&mut l, |i| i.down = true); press(&mut l, |i| i.erase = true);
        assert!(l.status.starts_with("CE MOD EST"));
        press(&mut l, |i| i.down = true);
        press(&mut l, |i| i.down = true);
        let Order::Play(e, From::Start) = press(&mut l, |i| i.ok = true) else { panic!() };
        assert_eq!((e.id().as_str(), &l.cfg.recents[..]), ("Kirby + Kirby - Bleu", &["Kirby".to_string()][..]));
        // An answer that comes too late, then a refusal.
        l.found(Err("tard".into()));
        assert!(l.status.is_empty());
        open(&mut l); press(&mut l, |i| i.ok = true); l.found(Err("non".into()));
        assert_eq!(l.status, "non");
        // Back to the page before, then to the list.
        assert!(matches!(&l.view, View::Mods { page, .. } if page.list.len() == 3));
        press(&mut l, |i| i.back = true);
        assert_eq!(press(&mut l, |i| i.back = true), Order::Quit);
    }

    #[test]
    fn another_player_is_called() {
        let mut l = launcher();
        press(&mut l, |i| i.ok = true); press(&mut l, |i| i.up = true); press(&mut l, |i| i.ok = true);
        press(&mut l, |i| i.down = true);
        assert_eq!(press(&mut l, |i| i.ok = true), Order::Online(entry("Kirby", 0), false));
        press(&mut l, |i| i.text = "zzzzz-zzzzzz".into());
        assert_eq!((press(&mut l, |i| i.ok = true), l.status.as_str()), (Order::Nothing, "CE CODE EST FAUX"));
        l.known("ABCDEFGHJK");
        l.draw(&mut blank(), Err(""), &Pictures::new());
        assert_eq!(press(&mut l, |i| i.back = true), Order::Alone);
        assert!(matches!(l.view, View::List));
    }

    #[test]
    fn f1_and_the_mouse_lead_through_the_launcher() {
        let art = Pictures::new();
        // In the launcher: a first click chooses a cover, the next one opens it.
        let mut l = launcher();
        (l.at, l.open) = (0, 99);
        l.draw(&mut blank(), Err(""), &art);
        let [x, y, w, h] = SPOTS.with_borrow(|s| s.iter().find(|s| s.1 == 1).unwrap().0);
        for list in [true, false] {
            press(&mut l, |i| (i.mouse, i.click) = (Some((x + w / 2, y + h / 2)), true));
            assert!(l.at == 1 && matches!(l.view, View::List) == list);
        }
        press(&mut l, |i| i.back = true);
        press(&mut l, |i| i.f1 = true);
        l.board().unwrap().draw(&mut [0; 64 * 36], 64, &l.cfg);
        press(&mut l, |i| i.f1 = true);
        assert!(matches!(l.view, View::List));
    }

    #[test]
    fn effects_end_on_the_game() {
        // Small, usual and large windows, then one resized in the middle.
        for (w, h) in [(1, 1), (160, 144), (1080, 720), (2160, 1440)] {
            let (old, new) = (vec![0x202020; w * h], (0..(w * h) as u32).collect::<Vec<_>>());
            let mut e = Effect::loaded(1, (old.clone(), w), (new.clone(), w));
            let mut last = vec![];
            while e.holds() { last = old.clone(); assert!(e.draw(&mut last, w)); }
            // Nearly full when the game goes on, and no trace once it is over.
            assert!(last.iter().zip(&new).filter(|(a, b)| a == b).count() * 10 >= w * h * 8 || w < 200, "{w}");
            let mut n = 0;
            while e.draw(&mut vec![0; 64 * 48], 64) { n += 1; assert!(n < 200); }
            let mut e = Effect::saved(0, (new, w));
            assert!(!e.holds());
            while e.draw(&mut last, w) {}
            let mut t = Toast::new("Bravo".into(), "Un succès".into(), String::new());
            let mut n = 0;
            while t.draw(&mut old.clone(), w, &Pictures::new()) { n += 1; assert!(n < 400); }
        }
        let c = chime(48000);
        assert!(c.len() == 9600 && c.iter().any(|s| s[0] > 2000) && c[9599][0].abs() < 700);
    }

    #[test]
    fn every_screen_can_be_drawn() { for english in [false, true] { lang::set(english); draw_all(); } }
    fn draw_all() {
        let mut s = blank();
        let mut l = launcher();
        // Very narrow and very flat ones too.
        let art: Pictures = [("/a", 1), ("0/Metroid II", 300), ("0/Zelda", 20)].into_iter().map(|(n, w)| (n.to_string(), Some((w, vec![0xABCDEF; 300])))).collect();
        assert_eq!([0, 4, 6, 8, 299].map(|at| first(at, 300, 3)), [0, 0, 1, 1, 97]);
        l.games[0].entry.name = "Une très longue ligne ~ qui dépasse largement la place prévue [!] 日本".into();
        assert_eq!([(0, 0), (6, 3), (99, 0)].map(|(o, k)| (pop(o, k) * 100.0).round()), [0.0, 0.0, 100.0]);
        assert!((0..60).any(|o| pop(o, 0) > 1.05));
        let mut windows = 0;
        for k in 0..600 {
            let i = Input { ok: k % 7 == 0, down: k % 3 == 0, menu: k % 41 == 0, back: k % 23 == 0, right: k % 11 == 0, ..Default::default() };
            l.update(&i);
            if k == 300 || k == 400 { l.view = waiting(Mods { title: "t".into(), list: (0..40).map(|_| Item { name: "Mod".into(), note: "1 KO".into(), pick: Pick::Delete("m".into()), picture: "/a".into(), about: "Un mot ".repeat(200) }).collect(), gallery: k == 300, ..Mods::default() }, vec![]); }
            l.draw(&mut s, Err("PAS\nD'APERCU"), &art);
            windows += (s.contains(&WHITE) && s.contains(&PANEL)) as u32;
        }
        assert!(windows > 20, "{windows}");
    }
}
