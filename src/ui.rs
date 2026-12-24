//! Famicom-style interface, drawn with the console's own palette: launcher, pause menu, settings.
//! Nothing here depends on Windows, so that every screen can be drawn and tested anywhere.
use crate::net::{decode, CODE};
use crate::{filter::{NAMES, PALETTES}, image::Picture, mods::{size, Ask, Disk, Found, Page as Sheet}, parse, H, M, W};
use std::{path::{Path, PathBuf}, sync::Arc};

pub type Screen = [u8; W * H];

// Colours of the Famicom: burgundy, cream and gold, as NES palette entries.
const BLACK: u8 = 0x0F;
const WHITE: u8 = 0x30;
const BURGUNDY: u8 = 0x06;
const RED: u8 = 0x16;
const CREAM: u8 = 0x37;
const GOLD: u8 = 0x27;
const GREY: u8 = 0x10;

const ARROW: u8 = 96;
const STAR: u8 = 97;
const CHECK: u8 = 98;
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

fn rect(s: &mut Screen, x: i32, y: i32, w: i32, h: i32, c: u8) {
    for j in y.max(0)..(y + h).min(H as i32) { for i in x.max(0)..(x + w).min(W as i32) { s[j as usize * W + i as usize] = c; } }
}
fn glyph(s: &mut Screen, x: i32, y: i32, g: u8, c: u8, size: i32) {
    let bits = FONT[(g as usize).wrapping_sub(32).min(66)];
    for k in 0..64 { if bits >> (63 - k) & 1 != 0 { rect(s, x + k % 8 * size, y + k / 8 * size, size, size, c); } }
}
/// Upper case without accents, like most cartridges.
fn fold(c: char) -> u8 {
    match c {
        'à' | 'â' | 'ä' | 'À' | 'Â' => b'A', 'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' => b'E', 'î' | 'ï' => b'I',
        'ô' | 'ö' | 'ō' => b'O', 'ù' | 'û' | 'ü' | 'ū' => b'U', 'ç' | 'Ç' => b'C', '’' | '`' => b'\'', '~' | '–' => b'-',
        ' '..='z' => c.to_ascii_uppercase() as u8, _ => b'?',
    }
}
fn text(s: &mut Screen, x: i32, y: i32, t: &str, c: u8) { for (i, ch) in t.chars().enumerate() { glyph(s, x + i as i32 * 8, y, fold(ch), c, 1); } }
/// At most `n` characters; a selected line that is too long slides.
fn fitted(t: &str, n: usize, slide: Option<u32>) -> String {
    let len = t.chars().count();
    if len <= n { return t.into(); }
    let Some(tick) = slide else { return t.chars().take(n - 1).chain(['.']).collect() };
    let turn = len - n + 8;
    t.chars().skip((tick as usize / 10 % turn).saturating_sub(4).min(len - n)).take(n).collect()
}
/// Black window with the double border of role-playing games.
fn window(s: &mut Screen, x: i32, y: i32, w: i32, h: i32) {
    rect(s, x + 1, y, w - 2, h, CREAM);
    rect(s, x, y + 1, w, h - 2, CREAM);
    rect(s, x + 2, y + 1, w - 4, h - 2, BLACK);
    rect(s, x + 1, y + 2, w - 2, h - 4, BLACK);
    rect(s, x + 3, y + 3, w - 6, h - 6, GOLD);
    rect(s, x + 4, y + 4, w - 8, h - 8, BLACK);
}

#[derive(Default, Clone)]
pub struct Input {
    pub up: bool, pub down: bool, pub left: bool, pub right: bool, pub ok: bool, pub back: bool, pub menu: bool,
    pub page_up: bool, pub page_down: bool, pub erase: bool,
    pub text: String,
    /// Last key pressed, as a Windows virtual key.
    pub key: Option<u16>,
    /// Buttons of the pad just pressed: see `Config::pad`.
    pub pad: u32,
}

pub const DEFAULT_KEYS: [u16; 8] = [0x58, 0x57, 0x10, 0x0D, 0x26, 0x28, 0x25, 0x27];
/// Second player: IJKL, G, F, T and Y, at the same place on French and English keyboards.
pub const DEFAULT_KEYS_2: [u16; 8] = [0x47, 0x46, 0x54, 0x59, 0x49, 0x4B, 0x4A, 0x4C];
const BUTTONS: [&str; 8] = ["A", "B", "SELECT", "START", "HAUT", "BAS", "GAUCHE", "DROITE"];

/// A, B, Select and Start. Low half: buttons of an Xbox pad; high half: buttons of any other, here those of a PlayStation.
pub const DEFAULT_PAD: [u32; 4] = [1 << 17 | 0x1000, 1 << 16 | 1 << 18 | 0x6000, 1 << 24 | 0x20, 1 << 25 | 0x10];
const XBOX: [(u32, &str); 10] = [(0x1000, "A"), (0x2000, "B"), (0x4000, "X"), (0x8000, "Y"), (0x100, "LB"), (0x200, "RB"), (0x10, "START"), (0x20, "BACK"), (0x40, "L3"), (0x80, "R3")];
fn pad_name(b: u32) -> String {
    let xbox: Vec<_> = XBOX.iter().filter(|x| b & x.0 != 0).map(|x| x.1.to_string()).collect();
    let other: Vec<_> = (0..16).filter(|i| b >> 16 >> i & 1 != 0).map(|i| format!("N{}", i + 1)).collect();
    format!("{} / {}", xbox.join(" "), other.join(" "))
}

fn key_name(k: u16) -> String {
    match k {
        0x30..=0x39 | 0x41..=0x5A => (k as u8 as char).to_string(),
        0x60..=0x69 => format!("PAVE {}", k - 0x60), 0x70..=0x7B => format!("F{}", k - 0x6F),
        0x0D => "ENTREE".into(), 0x10 => "MAJ".into(), 0x11 => "CTRL".into(), 0x12 => "ALT".into(), 0x20 => "ESPACE".into(), 0x09 => "TAB".into(), 0x08 => "RETOUR".into(),
        0x25 => "GAUCHE".into(), 0x26 => "HAUT".into(), 0x27 => "DROITE".into(), 0x28 => "BAS".into(),
        _ => format!("TOUCHE {k}"),
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Config {
    pub dir: PathBuf, pub full: bool, pub wide: bool,
    /// Number in `filter::NAMES`.
    pub filter: u8,
    /// Number in `SPEEDS`.
    pub speed: u8,
    /// Use the texture pack of the game; what became of it, if one is running.
    pub textures: bool, pub pack: &'static str,
    /// 0 to 10.
    pub volume: u8,
    /// Of both players.
    pub keys: [[u16; 8]; 2],
    /// Buttons that stand for A, B, Select and Start: see `DEFAULT_PAD`.
    pub pad: [u32; 4],
    /// Number in `filter::PALETTES`.
    pub palette: u8,
    /// Pictures computed ahead, to answer the buttons sooner: 0 to 2. Nine games in ten take one picture or more to react.
    pub ahead: u8,
    /// Pause when another window comes to the front.
    pub rest: bool,
    /// White border around the light gun games: camera guns such as the Sinden look for it.
    pub border: bool,
    /// In a game: whether it has settings of its own. Never written.
    pub own: Option<bool>,
    pub favorites: Vec<String>, pub recents: Vec<String>,
}
impl Default for Config {
    fn default() -> Config { Config { dir: PathBuf::new(), full: true, wide: true, filter: 1, speed: 0, textures: true, pack: "OUI", volume: 10, keys: [DEFAULT_KEYS, DEFAULT_KEYS_2], pad: DEFAULT_PAD, palette: 0, ahead: 1, rest: true, border: false, own: None, favorites: vec![], recents: vec![] } }
}
impl Config {
    pub fn read(t: &str) -> Config { let mut c = Config::default(); c.apply(t); c }
    /// What a game may keep for itself.
    pub fn look(&self) -> String {
        format!("large={}\nfiltre={}\nvitesse={}\ntextures={}\npalette={}\navance={}\n", self.wide as u8, self.filter, self.speed, self.textures as u8, self.palette, self.ahead)
    }
    pub fn apply(&mut self, t: &str) {
        let c = self;
        for (k, v) in t.lines().filter_map(|l| l.split_once('=')) {
            match k {
                "dossier" => c.dir = v.into(),
                "plein_ecran" => c.full = v == "1",
                "large" => c.wide = v == "1",
                "filtre" => c.filter = v.parse().ok().filter(|&f| (f as usize) < NAMES.len()).unwrap_or(1),
                "vitesse" => c.speed = v.parse().ok().filter(|&f| (f as usize) < SPEEDS.len()).unwrap_or(0),
                "textures" => c.textures = v == "1",
                "volume" => c.volume = v.parse().unwrap_or(10).min(10),
                "touches" | "touches2" => {
                    let list: Vec<u16> = v.split(' ').filter_map(|k| k.parse().ok()).collect();
                    if let Ok(list) = list.try_into() { c.keys[(k == "touches2") as usize] = list; }
                }
                "manette" => if let Ok(l) = v.split(' ').filter_map(|k| k.parse().ok()).collect::<Vec<u32>>().try_into() { c.pad = l; },
                "palette" => c.palette = v.parse().ok().filter(|&f| (f as usize) < PALETTES.len()).unwrap_or(0),
                "avance" => c.ahead = v.parse().ok().filter(|&f| (f as usize) < AHEAD.len()).unwrap_or(0),
                "pause" => c.rest = v == "1",
                "cadre" => c.border = v == "1",
                "favori" => c.favorites.push(v.into()),
                "recent" => c.recents.push(v.into()),
                _ => {}
            }
        }
    }
    pub fn write(&self) -> String {
        let keys = self.keys.map(|k| k.map(|k| k.to_string()).join(" "));
        let mut t = format!("dossier={}\nplein_ecran={}\nlarge={}\nfiltre={}\nvitesse={}\ntextures={}\nvolume={}\ntouches={}\ntouches2={}\n", self.dir.display(), self.full as u8, self.wide as u8, self.filter, self.speed, self.textures as u8, self.volume, keys[0], keys[1]);
        t += &format!("manette={}\npalette={}\navance={}\npause={}\ncadre={}\n", self.pad.map(|k| k.to_string()).join(" "), self.palette, self.ahead, self.rest as u8, self.border as u8);
        for f in &self.favorites { t += &format!("favori={f}\n"); }
        for r in &self.recents { t += &format!("recent={r}\n"); }
        t
    }
}

fn step(at: usize, n: usize, i: &Input) -> usize {
    if n == 0 { return 0; }
    if i.down { (at + 1) % n } else if i.up { (at + n - 1) % n } else { at }
}

/// Settings shared by the launcher and the pause menu.
#[derive(Clone, Copy, PartialEq)]
enum Page { Settings, Keys(usize), Pad, Help }
struct Settings { page: Page, at: usize, waiting: bool }
const SETTINGS: usize = 14;
/// Line of the keys of the first player; the second one, the pad and the help follow.
const KEYS: usize = 10;
const AHEAD: [&str; 3] = ["D'ORIGINE", "+1 IMAGE", "+2 IMAGES"];
/// Saved states of a game.
pub const SLOTS: usize = 4;
/// The other keys, on the keyboard and on the pad.
const HELP: [(&str, &str); 11] = [("MENU", "ECHAP"), ("PLEIN ECRAN", "F11"), ("SAUVER L'ETAT", "F5"), ("CHARGER L'ETAT", "F7"), ("AUTRE EMPLACEMENT", "F6"), ("CAPTURE D'ECRAN", "F9"), ("AVANCE RAPIDE", "TENIR TAB"),
    ("REVENIR", "TENIR RETOUR ARR."), ("MANETTE: MENU", "SEL.+START"), ("  RAPIDE", "GACHETTE DROITE"), ("  REVENIR", "GACHETTE GAUCHE")];
/// Slowdowns, and the empty lines added to each picture against them (262 = twice the time).
pub const SPEEDS: [(&str, u64); 3] = [("D'ORIGINE", 0), ("REDUITS", 131), ("SUPPRIMES", 262)];
/// `at`, one step further or back among `n`.
fn turn(at: u8, n: usize, back: bool) -> u8 { ((at as usize + if back { n - 1 } else { 1 }) % n) as u8 }

impl Settings {
    fn new() -> Settings { Settings { page: Page::Settings, at: 0, waiting: false } }
    /// True once left.
    fn update(&mut self, i: &Input, c: &mut Config) -> bool {
        if let Page::Keys(player) = self.page {
            if self.waiting {
                match i.key { Some(0x1B) => self.waiting = false, Some(k) => { c.keys[player][self.at] = k; self.waiting = false; } None => {} }
                return false;
            }
            if i.back { self.page = Page::Settings; self.at = KEYS + player; return false; }
            if i.ok { if self.at == 8 { c.keys[player] = [DEFAULT_KEYS, DEFAULT_KEYS_2][player]; } else { self.waiting = true; } }
            self.at = step(self.at, 9, i);
            return false;
        }
        if self.page == Page::Pad {
            if self.waiting {
                if i.key == Some(0x1B) { self.waiting = false; }
                else if i.pad != 0 {
                    // The other kind of pad keeps its own button.
                    let (new, half) = (1 << i.pad.trailing_zeros(), if i.pad & 0xFFFF != 0 { 0xFFFF } else { 0xFFFF_0000 });
                    c.pad[self.at] = c.pad[self.at] & !half | new;
                    self.waiting = false;
                }
                return false;
            }
            if i.back { self.page = Page::Settings; self.at = KEYS + 2; return false; }
            if i.ok { if self.at == 4 { c.pad = DEFAULT_PAD; } else { self.waiting = true; } }
            self.at = step(self.at, 5, i);
            return false;
        }
        if self.page == Page::Help { if i.back || i.ok { self.page = Page::Settings; } return false; }
        if i.back { return true; }
        let (more, less) = (i.right || i.ok, i.left);
        if more || less {
            match self.at {
                0 => c.full = !c.full,
                1 => c.volume = if less { c.volume.saturating_sub(1) } else if i.ok && c.volume == 10 { 0 } else { (c.volume + 1).min(10) },
                2 => c.wide = !c.wide,
                3 => c.filter = turn(c.filter, NAMES.len(), less),
                4 => c.palette = turn(c.palette, PALETTES.len(), less),
                5 => c.textures = !c.textures,
                6 => c.speed = turn(c.speed, SPEEDS.len(), less),
                7 => c.ahead = turn(c.ahead, AHEAD.len(), less),
                8 => c.rest = !c.rest,
                9 => c.border = !c.border,
                13 => { if i.ok { self.page = Page::Help; } return false; }
                SETTINGS => c.own = c.own.map(|o| !o),
                k => if i.ok { self.page = if k == KEYS + 2 { Page::Pad } else { Page::Keys(k - KEYS) }; self.at = 0; return false; },
            }
        }
        self.at = step(self.at, SETTINGS + c.own.is_some() as usize, i);
        false
    }
    fn draw(&self, s: &mut Screen, c: &Config, tick: u32) {
        let lines: Vec<(String, String)> = match self.page {
            Page::Settings => [("PLEIN ECRAN".into(), if c.full { "OUI" } else { "NON" }.into()), ("VOLUME".into(), format!("{}/10", c.volume)),
                ("IMAGE".into(), if c.wide { "16:9 ADAPTATIF" } else { "4:3 D'ORIGINE" }.into()),
                ("FILTRE".into(), NAMES[c.filter as usize].into()), ("COULEURS".into(), PALETTES[c.palette as usize].into()), ("TEXTURES HD".into(), if c.textures { c.pack } else { "NON" }.into()),
                ("RALENTISSEMENTS".into(), SPEEDS[c.speed as usize].0.into()),
                ("REPONSE".into(), AHEAD[c.ahead as usize].into()), ("PAUSE HORS FENETRE".into(), if c.rest { "OUI" } else { "NON" }.into()), ("CADRE PISTOLET".into(), if c.border { "OUI" } else { "NON" }.into()), ("TOUCHES JOUEUR 1".into(), "...".into()), ("TOUCHES JOUEUR 2".into(), "...".into()), ("MANETTE".into(), "...".into()), ("AUTRES COMMANDES".into(), "...".into())].into_iter()
                .chain(c.own.map(|o| ("REGLAGES A PART".into(), if o { "OUI" } else { "NON" }.into()))).collect(),
            Page::Help => HELP.iter().map(|l| (l.0.into(), l.1.into())).collect(),
            Page::Pad => (0..4).map(|b| (BUTTONS[b].into(), if self.waiting && b == self.at { "APPUYEZ...".into() } else { pad_name(c.pad[b]) }))
                .chain([("REMETTRE A ZERO".to_string(), String::new())]).collect(),
            Page::Keys(player) => (0..8).map(|b| (BUTTONS[b].into(), if self.waiting && b == self.at { "APPUYEZ...".into() } else { key_name(c.keys[player][b]) }))
                .chain([("REMETTRE A ZERO".to_string(), String::new())]).collect(),
        };
        menu(s, match self.page { Page::Settings => "REGLAGES", Page::Help => "AUTRES COMMANDES", Page::Pad => "MANETTE: XBOX / AUTRES", Page::Keys(0) => "TOUCHES DU JOUEUR 1", _ => "TOUCHES DU JOUEUR 2" }, &lines, if self.page == Page::Help { usize::MAX } else { self.at }, tick);
    }
}

/// Writes a message at the bottom left of a finished picture, `w` dots wide.
pub fn stamp(dots: &mut [u32], w: usize, left: usize, t: &str) {
    let h = dots.len() / w;
    let size = (h / H).max(1);
    for (y, row) in dots.chunks_exact_mut(w).enumerate().skip(h - 20 * size).take(12 * size) {
        for (x, o) in row[left..].iter_mut().skip(8 * size).take((t.chars().count() * 8 + 4) * size).enumerate() {
            let (gx, gy) = ((x / size).wrapping_sub(2), ((y + 20 * size - h) / size).wrapping_sub(2));
            let on = gy < 8 && t.chars().nth(gx / 8).is_some_and(|c| FONT[(fold(c) as usize).wrapping_sub(32).min(66)] >> (63 - gx % 8 - gy * 8) & 1 != 0);
            *o = if on { 0xFF_FFFF } else { 0 };
        }
    }
}

/// The `wide` middle columns of a picture, stretched to a place given by its corner and size.
fn scaled(s: &mut Screen, p: &Screen, (x, y, w, h): (f32, f32, f32, f32), wide: f32) {
    let span = |from: f32, size: f32, end: usize| from.max(0.0) as usize..((from + size).max(0.0) as usize).min(end);
    for v in span(y, h, H) { for u in span(x, w, W) {
        let (a, b) = ((u as f32 + 0.5 - x).max(0.0) / w * wide + (W as f32 - wide) / 2.0, (v as f32 + 0.5 - y).max(0.0) / h * H as f32);
        s[v * W + u] = p[(b as usize).min(H - 1) * W + (a as usize).min(W - 1)];
    } }
}
/// A picture on its way from the whole screen (0) to `to` (1), slower at both ends.
fn shrinking(s: &mut Screen, p: &Screen, to: (f32, f32, f32, f32), t: f32) {
    let t = t * t * (3.0 - 2.0 * t);
    let at = |from: f32, to: f32| from + (to - from) * t;
    let (x, y, w, h) = (at(0.0, to.0), at(0.0, to.1), at(W as f32, to.2), at(H as f32, to.3));
    rect(s, x as i32 - 2, y as i32 - 2, w as i32 + 4, h as i32 + 4, GOLD);
    rect(s, x as i32 - 1, y as i32 - 1, w as i32 + 2, h as i32 + 2, BLACK);
    scaled(s, p, (x, y, w, h), at(W as f32, 256.0));
}
/// Pictures that the effects of F5 and F7 last.
pub const PHOTO: u32 = 64;
pub const IRIS: u32 = 18;
/// Saved while playing: the picture goes to the corner, stays a little, and leaves.
pub fn photo(s: &mut Screen, p: &Screen, t: u32) {
    let away = t.saturating_sub(PHOTO - 12) as f32 * 14.0;
    shrinking(s, p, (M as f32 + 184.0 + away, 172.0, 64.0, 60.0), (t as f32 / 14.0).min(1.0));
}
/// Loaded while playing: the picture opens from its middle.
pub fn iris(s: &mut Screen, t: u32) {
    let r = (t * 250 / IRIS) as i32;
    for (i, o) in s.iter_mut().enumerate() { let (x, y) = ((i % W) as i32 - W as i32 / 2, (i / W) as i32 - H as i32 / 2); if x * x + y * y > r * r { *o = BLACK; } }
}
/// Four short notes of a square wave, up when saving and down when loading, over what is already heard.
pub fn chime(out: &mut [i16], up: bool, t: u32) {
    const NOTES: [u32; 4] = [523, 659, 784, 1047];
    let Some(k) = NOTES.get(t as usize / 4) else { return };
    let (note, rate) = (if up { *k } else { NOTES[3 - t as usize / 4] }, crate::SAMPLE_RATE);
    let from = t % 4 * out.len() as u32;
    for (i, o) in out.iter_mut().enumerate() { *o = o.saturating_add(if (from + i as u32) * note * 2 / rate % 2 == 0 { 2200 } else { -2200 }); }
}
/// How long ago, in words.
pub fn ago(seconds: u64) -> String {
    match seconds { 0..60 => "A L'INSTANT".into(), 60..3600 => format!("IL Y A {} MIN", seconds / 60), 3600..86400 => format!("IL Y A {} H", seconds / 3600), _ => format!("IL Y A {} J", seconds / 86400) }
}

/// Centred window of at most 240 pixels: it also fits 4:3 pictures.
fn menu(s: &mut Screen, title: &str, lines: &[(String, String)], at: usize, tick: u32) {
    let high = if lines.len() > 11 { 12 } else { 14 };
    let h = 40 + lines.len() as i32 * high;
    let (x, y) = (M as i32 + 8, (H as i32 - h) / 2);
    window(s, x, y, 240, h);
    let title = fitted(title, 26, Some(tick));
    text(s, W as i32 / 2 - title.chars().count() as i32 * 4, y + 10, &title, GOLD);
    for (k, (name, value)) in lines.iter().enumerate() {
        let (ly, on) = (y + 28 + k as i32 * high, k == at);
        if on && tick / 16 % 4 != 3 { glyph(s, x + 10, ly, ARROW, RED, 1); }
        let c = if on { WHITE } else { GREY };
        text(s, x + 22, ly, name, c);
        text(s, x + 230 - value.chars().count() as i32 * 8, ly, value, c);
    }
}

#[derive(PartialEq, Debug)]
pub enum Choice { Stay, Resume, Save, Load, Reset, Quit }
/// A saved state: its picture, and when it was made.
#[derive(Default)]
pub struct Card { pub pic: Option<Box<Screen>>, pub when: String }
/// Screen of the saved states. `pos` slides towards the chosen one; `go` counts the pictures since the choice was made.
struct States { saving: bool, pos: f32, go: Option<u32> }
/// Pictures that a state takes to shrink or grow, and until the game goes on after saving.
const GROW: u32 = 22;
const SAVED: u32 = 50;
/// Menu shown over a paused game.
pub struct Pause { at: usize, pub slot: usize, states: Option<States>,
    /// Saved states, once asked for, and the chosen one playing on.
    pub cards: Vec<Card>, pub live: Option<Box<Screen>>, settings: Option<Settings>, from_launcher: bool }
impl Pause {
    pub fn new(from_launcher: bool, slot: usize) -> Pause { Pause { at: 0, slot, states: None, cards: vec![], live: None, settings: None, from_launcher } }
    pub fn update(&mut self, i: &Input, c: &mut Config) -> Choice {
        if let Some(p) = &mut self.settings { if p.update(i, c) { self.settings = None; } return Choice::Stay; }
        if let Some(p) = &mut self.states {
            // The short way round, a quarter of what is left each time.
            let d = (self.slot as f32 - p.pos + 2.0).rem_euclid(SLOTS as f32) - 2.0;
            p.pos = (p.pos + d / 4.0).rem_euclid(SLOTS as f32);
            if let Some(t) = &mut p.go {
                *t += 1;
                return match (p.saving, *t) { (true, SAVED..) => Choice::Resume, (false, GROW..) => Choice::Load, _ => Choice::Stay };
            }
            if i.back { self.states = None; return Choice::Stay; }
            if i.left != i.right { self.slot = turn(self.slot as u8, SLOTS, i.left) as usize; }
            else if i.ok && (p.saving || self.cards.get(self.slot).is_some_and(|c| c.pic.is_some())) {
                (p.pos, p.go) = (self.slot as f32, Some(0));
                if p.saving { return Choice::Save; }
            }
            return Choice::Stay;
        }
        if i.back { return Choice::Resume; }
        if i.ok { match self.at { 0 => return Choice::Resume, 1 | 2 => self.states = Some(States { saving: self.at == 1, pos: self.slot as f32, go: None }), 3 => return Choice::Reset, 4 => self.settings = Some(Settings::new()), _ => return Choice::Quit } }
        self.at = step(self.at, 6, i);
        Choice::Stay
    }
    /// The states are on screen; pictures since one was chosen, and whether it is being saved.
    pub fn states(&self) -> Option<(Option<u32>, bool)> { self.states.as_ref().map(|p| (p.go, p.saving)) }
    fn draw_states(&self, s: &mut Screen, p: &States, game: &Screen, tick: u32) {
        let middle = W as f32 / 2.0;
        for (y, h) in [(14, 38), (184, 46)] { rect(s, 0, y, W as i32, h, GOLD); rect(s, 0, y + 1, W as i32, h - 2, BLACK); }
        // The neighbours first, the chosen one over them.
        let mut order: Vec<(f32, usize)> = (0..SLOTS).map(|k| ((k as f32 - p.pos + 2.0).rem_euclid(SLOTS as f32) - 2.0, k)).filter(|c| c.0.abs() < 1.6).collect();
        order.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
        for (d, k) in order {
            let (big, chosen) = (1.0 - d.abs().min(1.0), k == self.slot);
            let (w, h) = (64.0 + 64.0 * big, 60.0 + 60.0 * big);
            let (x, y) = (middle + d * 100.0 - w / 2.0, 118.0 - h / 2.0);
            let edge = if !chosen { GREY } else if p.go.is_some_and(|t| t > GROW && t / 4 % 2 == 0) { WHITE } else { GOLD };
            rect(s, x as i32 - 3, y as i32 - 3, w as i32 + 6, h as i32 + 6, edge);
            rect(s, x as i32 - 1, y as i32 - 1, w as i32 + 2, h as i32 + 2, BLACK);
            let card = self.cards.get(k);
            // Nothing of the new one before the game has shrunk into it.
            let coming = p.saving && p.go.is_some_and(|t| t < GROW);
            let pic = card.and_then(|c| c.pic.as_deref());
            match if chosen && p.go.is_none() { self.live.as_deref().or(pic) } else { pic } {
                Some(pic) if !(chosen && coming) => scaled(s, pic, (x, y, w, h), 256.0),
                _ => if chosen && !coming { text(s, middle as i32 - 16, 114, "VIDE", GREY); },
            }
        }
        let centre = |s: &mut Screen, y: i32, t: &str, c: u8| text(s, W as i32 / 2 - t.chars().count() as i32 * 4, y, t, c);
        centre(s, 24, if p.saving { "SAUVER L'ETAT" } else { "CHARGER L'ETAT" }, GOLD);
        centre(s, 40, &format!("{} SUR {SLOTS}", self.slot + 1), WHITE);
        centre(s, 190, self.cards.get(self.slot).map_or("", |c| &c.when), CREAM);
        if p.go.is_none() {
            if tick / 16 % 4 != 3 { text(s, M as i32 + 8, 114, "<", RED); text(s, M as i32 + 240, 114, ">", RED); }
            centre(s, 206, "GAUCHE / DROITE: CHOISIR", GREY);
            centre(s, 218, "ENTREE: VALIDER   ECHAP: RETOUR", GREY);
        }
        // The game goes into the card, or comes out of it.
        if let Some(t) = p.go.filter(|&t| t < GROW) {
            let t = t as f32 / GROW as f32;
            let t = if p.saving { t } else { 1.0 - t };
            if let Some(pic) = if p.saving { Some(game) } else { self.cards.get(self.slot).and_then(|c| c.pic.as_deref()) } { shrinking(s, pic, (middle - 64.0, 58.0, 128.0, 120.0), t); }
        }
    }
    pub fn draw(&self, s: &mut Screen, c: &Config, title: &str, tick: u32) {
        let game = self.states.as_ref().map(|p| (p, Box::new(*s)));
        // The darkest shade of each colour: one row down would leave white as it is.
        for p in s.iter_mut() { *p = if *p >= 0x10 { *p & 15 } else { BLACK }; }
        if let Some(p) = &self.settings { return p.draw(s, c, tick); }
        if let Some((p, game)) = game { return self.draw_states(s, p, &game, tick); }
        let quit = if self.from_launcher { "RETOUR AU LANCEUR" } else { "QUITTER" };
        let lines: Vec<_> = [("REPRENDRE", ""), ("SAUVER L'ETAT", "F5"), ("CHARGER L'ETAT", "F7"), ("RECOMMENCER", ""), ("REGLAGES", ""), (quit, "")].iter().map(|l| (l.0.to_string(), l.1.to_string())).collect();
        menu(s, title, &lines, self.at, tick);
        rect(s, M as i32 + 8, 188, 240, 42, BLACK);
        for (k, t) in ["EN JEU, TENIR LA TOUCHE:", "TAB: AVANCE RAPIDE", "RETOUR: REVENIR EN ARRIERE"].iter().enumerate() { text(s, M as i32 + 20, 194 + k as i32 * 12, t, CREAM); }
    }
}

#[derive(Default)]
pub struct Game {
    pub name: String, pub path: PathBuf, pub recompiled: bool,
    /// Recompiled by an earlier version of this program.
    pub old: bool,
    /// Has a saved state, a texture pack: only known for the selected game.
    pub state: bool, pub pack: bool,
}
#[derive(Clone, Copy)]
enum Action { Play, Resume, Online, Recompile, Star, Mods, Disk, Textures, Cheats, All, Stop }

enum View { List, Actions(usize), Settings(Settings), Folder { path: PathBuf, list: Vec<String>, at: usize },
    /// Looking for another player: on the local network or not, once chosen; both codes, and whether theirs was called.
    Online { rom: PathBuf, local: Option<bool>, at: usize, code: String, typed: String, called: bool },
    /// Before recompiling many games.
    Sure { list: Vec<PathBuf>, yes: bool },
    /// Mods of a game. An empty list: the answer is awaited.
    Mods { rom: PathBuf, list: Vec<(String, u64)>, at: usize },
    /// One of them, once known: the picture shown, the first line of its text, and the file pointed at if there is a choice.
    /// `back`: the mods it came from, and its place among them.
    Page { rom: PathBuf, page: Option<Box<Sheet>>, art: usize, top: usize, file: Option<usize>, back: (Vec<(String, u64)>, usize) },
    /// Packs installed, once known, and whether to remove the chosen one.
    Disk { rom: PathBuf, disk: Option<Disk>, at: usize, sure: Option<bool> } }
#[derive(PartialEq, Debug)]
/// `Play`: from its saved state or not.
pub enum Order { Nothing, Play(PathBuf, bool), Textures(PathBuf), Recompile(PathBuf), RecompileAll(Vec<PathBuf>), Stop, Cheats(PathBuf), Mods(PathBuf, Ask),
    /// Looks for another player, on the local network or not; stops looking; calls the one with this code.
    Online(PathBuf, bool), Alone, Call(std::net::SocketAddrV4), Rescan, Quit }

const TABS: [&str; 4] = ["TOUS", "FAVORIS", "RECENTS", "RECOMPILES"];
const ROWS: usize = 15;
const NAME: usize = 22;

pub struct Launcher {
    pub cfg: Config, pub games: Vec<Game>,
    /// Games of the current tab that match the search.
    shown: Vec<usize>, at: usize, tab: usize, search: String,
    view: View, pub status: String, pub tick: u32,
    /// Ticks since the selection last moved.
    pub still: u32,
    /// Games waiting to be recompiled.
    pub busy: usize,
    /// Last picture of a mod received, and whether another is on its way.
    art: Option<(String, Option<Arc<Picture>>)>, loading: bool,
}
/// Where the picture of a mod goes.
const ART: (i32, i32, i32, i32) = (12, 28, 200, 116);
/// Lines of its text on screen, and characters in each.
const TEXT: (usize, usize) = (5, 50);
fn wrapped(t: &str, n: usize) -> Vec<String> {
    let mut out = vec![];
    for line in t.lines() {
        let mut now = String::new();
        for w in line.split_whitespace() {
            // A word longer than a line, an address for example, is cut.
            for part in w.chars().collect::<Vec<_>>().chunks(n) {
                if !now.is_empty() && now.chars().count() + 1 + part.len() > n { out.push(std::mem::take(&mut now)); }
                if !now.is_empty() { now.push(' '); }
                now.extend(part);
            }
        }
        out.push(now);
    }
    out
}

/// Games of a folder, in alphabetical order.
pub fn scan(dir: &Path) -> Vec<Game> {
    let mut list: Vec<Game> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("nes")))
        .map(|path| Game { name: path.file_stem().unwrap_or_default().to_string_lossy().into(), path, ..Default::default() }).collect();
    list.sort_by_cached_key(|g| g.name.to_lowercase());
    list
}

fn folders(p: &Path) -> Vec<String> {
    // Without a parent: the drives.
    if p.as_os_str().is_empty() { return ('A'..='Z').map(|d| format!("{d}:\\")).filter(|d| Path::new(d).is_dir()).collect(); }
    let mut l: Vec<String> = std::fs::read_dir(p).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into()).collect();
    l.sort_by_key(|n| n.to_lowercase());
    l.insert(0, "..".into());
    l.insert(0, "CHOISIR CE DOSSIER".into());
    l
}

impl Launcher {
    pub fn new(cfg: Config, games: Vec<Game>) -> Launcher {
        let mut l = Launcher { cfg, games, shown: vec![], at: 0, tab: 0, search: String::new(), view: View::List, status: String::new(), tick: 0, still: 0, busy: 0, art: None, loading: false };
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
            let name = g.name.to_lowercase();
            words.iter().all(|w| name.contains(w)) && match self.tab { 1 => self.cfg.favorites.contains(&g.name), 2 => self.cfg.recents.contains(&g.name), 3 => g.recompiled, _ => true }
        };
        self.shown = (0..self.games.len()).filter(|&i| keep(&self.games[i])).collect();
        if self.tab == 2 { let r = &self.cfg.recents; let g = &self.games; self.shown.sort_by_key(|&i| r.iter().position(|n| *n == g[i].name)); }
        self.at = self.at.min(self.shown.len().saturating_sub(1));
        self.still = 0;
    }
    pub fn selected(&self) -> Option<&Game> { self.shown.get(self.at).map(|&i| &self.games[i]) }
    pub fn selected_mut(&mut self) -> Option<&mut Game> { self.shown.get(self.at).map(|&i| &mut self.games[i]) }
    /// What can be done with a game.
    fn actions(&self, g: &Game) -> Vec<(Action, &'static str)> {
        let mut l = vec![(Action::Play, "JOUER")];
        if g.state { l.push((Action::Resume, "REPRENDRE L'ETAT SAUVE")); }
        l.push((Action::Recompile, if g.old { "METTRE A JOUR" } else if g.recompiled { "RECOMPILER A NOUVEAU" } else { "RECOMPILER" }));
        l.push((Action::Star, if self.cfg.favorites.contains(&g.name) { "RETIRER DES FAVORIS" } else { "AJOUTER AUX FAVORIS" }));
        l.push((Action::Mods, "TEXTURES DE GAMEBANANA"));
        l.push((Action::Disk, "MODS INSTALLES ET DISQUE"));
        l.push((Action::Textures, "DOSSIER DES TEXTURES HD"));
        l.push((Action::Cheats, "CODES DE TRICHE"));
        l.push((Action::Online, "JOUER A DEUX EN RESEAU"));
        l.push(if self.busy > 0 { (Action::Stop, "ARRETER DE RECOMPILER") } else { (Action::All, "RECOMPILER TOUTE LA LISTE") });
        l
    }

    /// Our code, as soon as it is known.
    pub fn known(&mut self, own: &str) { if let View::Online { code, .. } = &mut self.view { *code = own.into(); } }
    /// The other player is there, or never will be.
    pub fn found_player(&mut self) { if matches!(self.view, View::Online { .. }) { self.view = View::List; } }
    /// What the site answered; too late if the player went elsewhere.
    pub fn found(&mut self, rom: &Path, answer: Result<Found, String>) {
        match (answer, &mut self.view) {
            (Ok(Found::Picture(url, p)), _) => { self.loading = false; self.art = Some((url, p.map(Arc::new))); }
            (Ok(Found::Done(n)), _) => self.status = format!("TEXTURES HD INSTALLEES: {}", size(n)),
            (Ok(Found::Mods(new)), View::Mods { rom: r, list, .. }) if r == rom && list.is_empty() => { *list = new; self.still = 0; }
            (Ok(Found::Page(new)), View::Page { rom: r, page, .. }) if r == rom && page.is_none() => { *page = Some(new); self.still = 0; }
            (Ok(Found::Disk(new)), View::Disk { disk, at, .. }) => { *at = (*at).min(new.packs.len().saturating_sub(1)); *disk = Some(new); self.still = 0; }
            (Ok(_), _) => {}
            (Err(e), v) => {
                self.status = e;
                if matches!(v, View::Mods { list, .. } if list.is_empty()) || matches!(v, View::Page { page: None, .. } | View::Disk { disk: None, .. }) { self.view = View::List; }
            }
        }
    }
    /// The picture to lay over the screen, in its own colours, and its place.
    pub fn art(&self) -> Option<(Arc<Picture>, (i32, i32, i32, i32))> {
        let View::Page { page: Some(p), art, file: None, .. } = &self.view else { return None };
        let (url, Some(pic)) = self.art.as_ref()? else { return None };
        if p.pictures.get(*art) != Some(url) { return None; }
        let (x, y, w, h) = ART;
        let (pw, ph) = (pic.w as i32, pic.h as i32);
        let (sw, sh) = if pw * h > ph * w { (w, (ph * w / pw).max(1)) } else { ((pw * h / ph).max(1), h) };
        Some((pic.clone(), (x + (w - sw) / 2, y + (h - sh) / 2, sw, sh)))
    }

    pub fn update(&mut self, i: &Input) -> Order {
        self.tick = self.tick.wrapping_add(1);
        self.still = if i.up || i.down || i.page_up || i.page_down || i.ok { 0 } else { self.still.saturating_add(1) };
        match &mut self.view {
            View::Settings(p) => {
                // The launcher adds the folder below the shared settings.
                if p.page == Page::Settings && i.menu { self.browse(); return Order::Nothing; }
                if p.update(i, &mut self.cfg) { self.view = View::List; }
            }
            View::Folder { path, list, at } => {
                let n = list.len();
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
            View::Online { rom, local, at, typed, called, .. } => {
                if i.back { let wait = local.is_some(); self.view = View::List; self.status.clear(); return if wait { Order::Alone } else { Order::Nothing }; }
                let Some(near) = *local else {
                    *at = step(*at, 2, i);
                    if i.ok { *local = Some(*at == 0); return Order::Online(rom.clone(), *at == 0); }
                    return Order::Nothing;
                };
                if near { return Order::Nothing; }
                if i.erase { typed.pop(); }
                for c in i.text.chars().filter(char::is_ascii_alphanumeric) { if typed.len() < CODE { typed.push(c.to_ascii_uppercase()); } }
                if i.ok && typed.len() == CODE {
                    if let Some(a) = decode(typed) { *called = true; self.status.clear(); return Order::Call(a); }
                    self.status = "CE CODE EST FAUX".into();
                }
            }
            View::Sure { list, yes } => {
                if i.up || i.down { *yes = !*yes; }
                if i.back || i.ok {
                    let order = if i.ok && *yes { Order::RecompileAll(std::mem::take(list)) } else { Order::Nothing };
                    self.view = View::List;
                    return order;
                }
            }
            View::Mods { rom, list, at } => {
                if i.back { self.view = View::List; return Order::Nothing; }
                if i.page_down { *at = (*at + 10).min(list.len().saturating_sub(1)); } else if i.page_up { *at = at.saturating_sub(10); } else { *at = step(*at, list.len(), i); }
                if let (true, Some(&(_, id))) = (i.ok, list.get(*at)) {
                    let rom = rom.clone();
                    self.view = View::Page { rom: rom.clone(), page: None, art: 0, top: 0, file: None, back: (std::mem::take(list), *at) };
                    return Order::Mods(rom, Ask::Page(id));
                }
            }
            View::Page { rom, page, art, top, file, back } => {
                if i.back {
                    if file.take().is_none() { self.view = View::Mods { rom: std::mem::take(rom), list: std::mem::take(&mut back.0), at: back.1 }; self.status.clear(); }
                    return Order::Nothing;
                }
                let Some(p) = page else { return Order::Nothing };
                let mut chosen = None;
                if let Some(k) = file { *k = step(*k, p.files.len(), i); if i.ok { chosen = p.files.get(*k); } }
                else {
                    let last = wrapped(&p.text, TEXT.1).len().saturating_sub(TEXT.0);
                    if i.down || i.page_down { *top = (*top + if i.down { 1 } else { TEXT.0 }).min(last); } else if i.up || i.page_up { *top = top.saturating_sub(if i.up { 1 } else { TEXT.0 }); }
                    let n = p.pictures.len();
                    if n > 1 && i.left != i.right { *art = (*art + if i.right { 1 } else { n - 1 }) % n; }
                    if i.ok { match p.files.len() {
                        0 => self.status = "PAS DE TEXTURES HD DANS CE MOD".into(),
                        _ if p.installed > 0 => self.status = "CE JEU A DEJA DES TEXTURES HD: ENLEVEZ-LES D'ABORD (MODS ET DISQUE)".into(),
                        1 => chosen = p.files.first(),
                        _ => *file = Some(0),
                    } }
                    if let (false, Some(url)) = (self.loading, p.pictures.get(*art)) {
                        if chosen.is_none() && self.art.as_ref().is_none_or(|a| a.0 != *url) { self.loading = true; return Order::Mods(rom.clone(), Ask::Picture(url.clone())); }
                    }
                }
                if let Some((name, id, n)) = chosen {
                    self.status = format!("TELECHARGEMENT DE {name} ({})...", size(*n));
                    let order = Order::Mods(rom.clone(), Ask::Install(*id));
                    self.view = View::List;
                    return order;
                }
            }
            View::Disk { rom, disk, at, sure } => {
                let Some(d) = disk else { if i.back { self.view = View::List; } return Order::Nothing };
                if let Some(yes) = sure {
                    if i.up || i.down { *yes = !*yes; }
                    if !i.back && !i.ok { return Order::Nothing; }
                    let go = i.ok && *yes;
                    *sure = None;
                    if let (true, Some(p)) = (go, d.packs.get(*at)) { let ask = Ask::Remove(p.0.clone()); *disk = None; return Order::Mods(rom.clone(), ask); }
                    return Order::Nothing;
                }
                if i.back { self.view = View::List; return Order::Nothing; }
                if i.page_down { *at = (*at + 10).min(d.packs.len().saturating_sub(1)); } else if i.page_up { *at = at.saturating_sub(10); } else { *at = step(*at, d.packs.len(), i); }
                if i.ok && !d.packs.is_empty() { *sure = Some(false); }
            }
            View::Actions(k) => {
                let k = *k;
                let Some(g) = self.selected() else { self.view = View::List; return Order::Nothing };
                let list = self.actions(g);
                let (name, path) = (g.name.clone(), g.path.clone());
                self.view = if i.back || i.ok { View::List } else { View::Actions(step(k, list.len(), i)) };
                if i.ok {
                    let action = list[k.min(list.len() - 1)].0;
                    match action {
                        Action::Play | Action::Resume => {
                            self.cfg.recents.retain(|n| *n != name);
                            self.cfg.recents.insert(0, name);
                            self.cfg.recents.truncate(30);
                            return Order::Play(path, matches!(action, Action::Resume));
                        }
                        Action::Recompile => return Order::Recompile(path),
                        Action::Textures => return Order::Textures(path),
                        Action::Cheats => return Order::Cheats(path),
                        Action::Online => { self.status.clear(); self.view = View::Online { rom: path, local: None, at: 0, code: String::new(), typed: String::new(), called: false }; }
                        Action::Stop => return Order::Stop,
                        Action::Mods => { self.view = View::Mods { rom: path.clone(), list: vec![], at: 0 }; return Order::Mods(path, Ask::Mods); }
                        Action::Disk => { self.view = View::Disk { rom: path.clone(), disk: None, at: 0, sure: None }; return Order::Mods(path, Ask::Disk); }
                        Action::All => {
                            let list: Vec<_> = self.shown.iter().map(|&i| &self.games[i]).filter(|g| !g.recompiled || g.old).map(|g| g.path.clone()).collect();
                            if list.is_empty() { self.status = "TOUTE LA LISTE EST DEJA RECOMPILEE".into(); } else { self.view = View::Sure { list, yes: false }; }
                        }
                        Action::Star => {
                            if self.cfg.favorites.contains(&name) { self.cfg.favorites.retain(|n| *n != name); } else { self.cfg.favorites.push(name); }
                            self.filter();
                        }
                    }
                }
            }
            View::List => {
                let (at, tab) = (self.at, self.tab);
                let last = self.shown.len().saturating_sub(1);
                if i.menu { self.view = View::Settings(Settings::new()); return Order::Nothing; }
                if i.back { if self.search.is_empty() { return Order::Quit; } self.search.clear(); self.filter(); }
                if i.erase { self.search.pop(); self.filter(); }
                if !i.text.is_empty() { self.search += &i.text; self.at = 0; self.filter(); }
                if i.right { self.tab = (self.tab + 1) % TABS.len(); } else if i.left { self.tab = (self.tab + TABS.len() - 1) % TABS.len(); }
                if self.tab != tab { self.at = 0; self.filter(); return Order::Nothing; }
                if i.page_down { self.at = (self.at + ROWS).min(last); } else if i.page_up { self.at = self.at.saturating_sub(ROWS); } else { self.at = step(self.at, last + 1, i); }
                if self.at != at { self.still = 0; }
                if i.ok && !self.shown.is_empty() { self.view = View::Actions(0); }
            }
        }
        Order::Nothing
    }

    /// `preview`: the selected game being played, or why it cannot be.
    pub fn draw(&self, s: &mut Screen, preview: Result<&Screen, &str>) {
        let w = W as i32;
        rect(s, 0, 0, w, H as i32, BURGUNDY);
        rect(s, 0, 0, w, 22, CREAM);
        rect(s, 0, 22, w, 2, GOLD);
        for (k, c) in "NES RECOMP".chars().enumerate() { glyph(s, 9 + k as i32 * 16, 4, c as u8, GREY, 2); glyph(s, 8 + k as i32 * 16, 3, c as u8, RED, 2); }
        let count = format!("{} JEUX", self.games.len());
        text(s, w - 8 - count.len() as i32 * 8, 8, &count, BURGUNDY);
        let mut x = 8;
        for (k, t) in TABS.iter().enumerate() {
            let width = t.len() as i32 * 8 + 8;
            if k == self.tab { rect(s, x, 28, width, 12, GOLD); }
            text(s, x + 4, 30, t, if k == self.tab { BLACK } else { CREAM });
            x += width + 6;
        }
        window(s, 4, 44, 198, 168);
        let top = self.at.saturating_sub(ROWS / 2).min(self.shown.len().saturating_sub(ROWS));
        for (row, &g) in self.shown.iter().skip(top).take(ROWS).enumerate() {
            let (g, y, on) = (&self.games[g], 52 + row as i32 * 10, top + row == self.at);
            if on { rect(s, 9, y - 1, 188, 10, RED); }
            text(s, 11, y, &fitted(&g.name, NAME, on.then_some(self.still)), if on { WHITE } else { GREY });
            if self.cfg.favorites.contains(&g.name) { glyph(s, 188, y, STAR, GOLD, 1); } else if g.recompiled { glyph(s, 188, y, CHECK, CREAM, 1); }
        }
        if self.shown.is_empty() { text(s, 20, 120, "AUCUN JEU ICI", GREY); }
        // The preview is the real picture, every other pixel.
        window(s, 205, 44, 220, 126);
        match preview {
            Ok(p) => for y in 0..118 { for x in 0..212 { s[(48 + y) * W + 209 + x] = p[(y * 2 + 2) * W + x * 2 + 2]; } },
            Err(why) => for (k, l) in why.lines().enumerate() { text(s, 315 - l.chars().count() as i32 * 4, 98 + k as i32 * 12, l, GREY); },
        }
        if let Some(g) = self.selected() {
            text(s, 208, 176, &fitted(&g.name, 26, Some(self.still)), WHITE);
            let how = if g.old { "A METTRE A JOUR" } else if g.recompiled { "RECOMPILE" } else { "NON RECOMPILE" };
            text(s, 208, 190, how, if g.recompiled && !g.old { GOLD } else { CREAM });
            text(s, 216 + how.len() as i32 * 8, 190, &format!("{}{}", if g.state { "ETAT " } else { "" }, if g.pack { "HD" } else { "" }), WHITE);
        }
        text(s, 208, 204, &format!("CHERCHER: {}{}", fitted(&self.search, 15, None), if self.tick / 20 % 2 == 0 { "_" } else { "" }), CREAM);
        rect(s, 0, 216, w, 24, BLACK);
        rect(s, 0, 216, w, 1, GOLD);
        let help = "ENTREE:JOUER  TAB:REGLAGES  LETTRES:CHERCHER";
        let help = if let View::Settings(Settings { page: Page::Settings, .. }) = self.view { "TAB:CHANGER DE DOSSIER  ECHAP:RETOUR" } else { help };
        let help = match &self.view {
            View::Page { page: Some(p), file: None, .. } => if p.pictures.len() > 1 { "ENTREE:INSTALLER  GAUCHE/DROITE:IMAGES  ECHAP:RETOUR" } else { "ENTREE:INSTALLER  HAUT/BAS:TEXTE  ECHAP:RETOUR" },
            View::Disk { sure: None, .. } => "ENTREE:ENLEVER CE MOD  ECHAP:RETOUR",
            View::Page { .. } | View::Disk { .. } | View::Mods { .. } => "ENTREE:CHOISIR  ECHAP:RETOUR",
            _ => help,
        };
        text(s, 8, 224, &if self.status.is_empty() { help.into() } else { fitted(&self.status, 51, Some(self.tick)) }, if self.status.is_empty() { CREAM } else { GOLD });
        match &self.view {
            View::List => {}
            View::Settings(p) => { p.draw(s, &self.cfg, self.tick); }
            View::Actions(k) => {
                let Some(g) = self.selected() else { return };
                let lines: Vec<_> = self.actions(g).iter().map(|l| (l.1.to_string(), String::new())).collect();
                menu(s, &g.name, &lines, *k, self.tick);
            }
            View::Online { local, at, code, typed, called, .. } => {
                let line = |a: &str, b: String| (a.to_string(), b);
                let split = |c: &str| { let c: String = format!("{c:_<CODE$}"); format!("{}-{}", &c[..CODE / 2], &c[CODE / 2..]) };
                let dots = ".".repeat(self.tick as usize / 20 % 4);
                let lines = match local {
                    None => vec![line("MEME RESEAU (LOCAL)", String::new()), line("PAR INTERNET", String::new())],
                    Some(true) => vec![line(&format!("RECHERCHE{dots}"), String::new()), line("SUR L'AUTRE PC, CHOISISSEZ", String::new()), line("LE MEME JEU ET CE MENU", String::new())],
                    Some(false) => vec![line("VOTRE CODE", if code.is_empty() { dots } else { split(code) }), line("SON CODE", split(typed)),
                        line(&if *called { format!("APPEL{}", ".".repeat(self.tick as usize / 20 % 4)) } else { "TAPEZ SON CODE PUIS ENTREE".into() }, String::new())],
                };
                menu(s, "JOUER A DEUX EN RESEAU", &lines, match local { None => *at, Some(true) => 0, _ => 1 }, self.tick);
            }
            View::Sure { list, yes } => {
                let lines = [("NON".to_string(), String::new()), ("OUI, CELA PEUT DURER".to_string(), String::new())];
                menu(s, &format!("RECOMPILER {} JEUX ?", list.len()), &lines, *yes as usize, self.tick);
            }
            View::Mods { list, at, .. } => {
                let from = at.saturating_sub(4).min(list.len().saturating_sub(10));
                let mut lines: Vec<_> = list.iter().enumerate().skip(from).take(10).map(|(k, l)| (fitted(&l.0, 25, (k == *at).then_some(self.still)), String::new())).collect();
                if lines.is_empty() { lines.push(("UN INSTANT...".into(), String::new())); }
                menu(s, "MODS DE GAMEBANANA", &lines, at - from, self.still);
            }
            View::Page { page: None, .. } | View::Disk { disk: None, .. } => menu(s, "MODS", &[("UN INSTANT...".into(), String::new())], 0, self.still),
            View::Page { page: Some(p), art, top, file, .. } => {
                window(s, 4, 4, 420, 208);
                text(s, 12, 14, &fitted(&p.name, TEXT.1, Some(self.still)), GOLD);
                let (x, y, w, h) = ART;
                rect(s, x - 1, y - 1, w + 2, h + 2, GREY);
                rect(s, x, y, w, h, BLACK);
                let why = match (p.pictures.get(*art), &self.art) { (None, _) => "PAS D'IMAGE", (Some(u), Some((v, None))) if u == v => "IMAGE ILLISIBLE", _ => "..." };
                text(s, x + w / 2 - why.len() as i32 * 4, y + h / 2 - 4, why, GREY);
                let mut y = 28;
                let mut line = |t: String, c| { text(s, 222, y, &fitted(&t, 24, Some(self.still)), c); y += 13; };
                line(format!("PAR {}", p.author), CREAM);
                line(format!("TELECHARGE {} FOIS", p.count), GREY);
                if p.pictures.len() > 1 { line(format!("IMAGE {} SUR {}", art + 1, p.pictures.len()), GREY); }
                y = 80;
                let mut line = |t: String, c| { text(s, 222, y, &fitted(&t, 24, Some(self.still)), c); y += 13; };
                match &p.files[..] { [] => line("SANS TEXTURES HD".into(), RED), [f] => line(format!("PACK HD: {}", size(f.2)), WHITE), l => line(format!("{} PACKS HD AU CHOIX", l.len()), WHITE) }
                if p.installed > 0 { line(format!("DEJA INSTALLE: {}", size(p.installed)), GOLD); }
                if let Some(n) = p.free { line(format!("PLACE LIBRE: {}", size(n)), GREY); }
                let lines = wrapped(&p.text, TEXT.1);
                for (k, l) in lines.iter().skip(*top).take(TEXT.0).enumerate() { text(s, 12, 154 + k as i32 * 11, l, WHITE); }
                if lines.is_empty() { text(s, 12, 154, "SANS DESCRIPTION", GREY); }
                // More above, more below.
                if *top > 0 { text(s, 412, 154, "^", GOLD); }
                if top + TEXT.0 < lines.len() { text(s, 412, 198, "V", GOLD); }
                if let Some(k) = file {
                    let from = k.saturating_sub(4).min(p.files.len().saturating_sub(10));
                    let lines: Vec<_> = p.files.iter().enumerate().skip(from).take(10).map(|(j, f)| (fitted(&f.0, 17, (j == *k).then_some(self.still)), size(f.2))).collect();
                    menu(s, "QUEL FICHIER ?", &lines, k - from, self.still);
                }
            }
            View::Disk { disk: Some(d), at, sure, .. } => {
                let from = at.saturating_sub(4).min(d.packs.len().saturating_sub(9));
                let mut lines: Vec<_> = d.packs.iter().enumerate().skip(from).take(9).map(|(k, p)| (fitted(&p.0, 17, (k == *at).then_some(self.still)), size(p.1))).collect();
                if lines.is_empty() { lines.push(("AUCUN MOD INSTALLE".into(), String::new())); }
                lines.push((format!("TOTAL ({})", d.packs.len()), size(d.packs.iter().map(|p| p.1).sum())));
                if let Some(n) = d.free { lines.push(("PLACE LIBRE".into(), size(n))); }
                match (sure, d.packs.get(*at)) {
                    (Some(yes), Some(p)) => menu(s, &format!("ENLEVER {} ({}) ?", p.0, size(p.1)), &[("NON".into(), String::new()), ("OUI, POUR DE BON".into(), String::new())], *yes as usize, self.still),
                    _ => menu(s, "MODS INSTALLES", &lines, if d.packs.is_empty() { usize::MAX } else { at - from }, self.still),
                }
            }
            View::Folder { path, list, at } => {
                let from = at.saturating_sub(4).min(list.len().saturating_sub(10));
                let lines: Vec<_> = list.iter().skip(from).take(10).map(|l| (fitted(l, 25, None), String::new())).collect();
                let title = if path.as_os_str().is_empty() { "OU SONT VOS JEUX ?".into() } else { path.to_string_lossy() };
                menu(s, &title, &lines, at - from, self.tick);
            }
        }
    }
}

/// Reason why a ROM cannot be played, on short lines.
pub fn refusal(rom: &[u8]) -> Option<String> { parse(rom).err().map(|e| format!("JEU NON GERE\n{e}")) }

#[cfg(test)]
mod tests {
    use super::*;
    fn press(l: &mut Launcher, f: impl Fn(&mut Input)) -> Order { let mut i = Input::default(); f(&mut i); l.update(&i) }
    fn launcher() -> Launcher {
        let g = |n: &str| Game { name: n.into(), path: format!("{n}.nes").into(), recompiled: n == "Zelda", ..Default::default() };
        Launcher::new(Config::default(), vec![g("Contra"), g("Mega Man"), g("Mega Man 2"), g("Zelda")])
    }

    #[test]
    fn search_then_play() {
        let mut l = launcher();
        press(&mut l, |i| i.text = "man meg".into());
        assert_eq!(l.shown, [1, 2]);
        press(&mut l, |i| i.down = true);
        press(&mut l, |i| i.ok = true);
        assert_eq!(press(&mut l, |i| i.ok = true), Order::Play("Mega Man 2.nes".into(), false));
        assert_eq!(l.cfg.recents, ["Mega Man 2"]);
        // A saved state adds a line below.
        l.selected_mut().unwrap().state = true;
        press(&mut l, |i| i.ok = true); press(&mut l, |i| i.down = true);
        assert_eq!(press(&mut l, |i| i.ok = true), Order::Play("Mega Man 2.nes".into(), true));
        // Escape clears the search before leaving.
        assert_eq!(press(&mut l, |i| i.back = true), Order::Nothing);
        assert_eq!((l.shown.len(), press(&mut l, |i| i.back = true)), (4, Order::Quit));
    }

    #[test]
    fn favorites_and_tabs() {
        let mut l = launcher();
        for _ in 0..2 { press(&mut l, |i| i.ok = true); for _ in 0..2 { press(&mut l, |i| i.down = true); } press(&mut l, |i| i.ok = true); press(&mut l, |i| i.down = true); }
        assert_eq!(l.cfg.favorites, ["Contra", "Mega Man"]);
        press(&mut l, |i| i.right = true);
        assert_eq!(l.shown, [0, 1]);
        press(&mut l, |i| i.left = true);
        press(&mut l, |i| i.left = true);
        assert_eq!(l.shown, [3]);
    }

    #[test]
    fn whole_list_and_mods() {
        let mut l = launcher();
        press(&mut l, |i| i.ok = true); press(&mut l, |i| i.up = true); press(&mut l, |i| i.ok = true);
        press(&mut l, |i| i.down = true);
        let Order::RecompileAll(list) = press(&mut l, |i| i.ok = true) else { panic!() };
        assert_eq!(list.len(), 3); // Zelda is done
        press(&mut l, |i| i.ok = true); for _ in 0..3 { press(&mut l, |i| i.down = true); }
        let Order::Mods(rom, Ask::Mods) = press(&mut l, |i| i.ok = true) else { panic!() };
        l.found(&rom, Ok(Found::Mods(vec![("X".into(), 4), ("HD".into(), 5)])));
        press(&mut l, |i| i.down = true);
        assert_eq!(press(&mut l, |i| i.ok = true), Order::Mods(rom.clone(), Ask::Page(5)));
        let page = |installed, files: &[(&str, u64)]| Ok(Found::Page(Box::new(Sheet { text: "mot ".repeat(100), pictures: vec!["a".into(), "b".into()], installed, files: files.iter().map(|f| (f.0.into(), f.1, 9)).collect(), ..Default::default() })));
        l.found(&rom, page(0, &[("a.zip", 6), ("b.zip", 7)]));
        // Its first picture, then the second one, once each.
        assert_eq!(press(&mut l, |_| ()), Order::Mods(rom.clone(), Ask::Picture("a".into())));
        assert_eq!((press(&mut l, |i| i.right = true), l.art().is_none()), (Order::Nothing, true));
        let pic = || Some(Picture { w: 400, h: 100, dots: vec![0; 40000] });
        l.found(&rom, Ok(Found::Picture("a".into(), pic())));
        assert_eq!(press(&mut l, |_| ()), Order::Mods(rom.clone(), Ask::Picture("b".into())));
        l.found(&rom, Ok(Found::Picture("b".into(), pic())));
        assert_eq!((press(&mut l, |i| i.page_down = true), l.art().unwrap().1), (Order::Nothing, (12, 61, 200, 50)));
        l.draw(&mut [0; W * H], Err(""));
        // Two files: which one?
        press(&mut l, |i| i.ok = true); press(&mut l, |i| i.down = true);
        l.draw(&mut [0; W * H], Err(""));
        assert_eq!(press(&mut l, |i| i.ok = true), Order::Mods(rom.clone(), Ask::Install(7)));
        assert!(matches!(l.view, View::List) && l.status.contains("b.zip"));
        // Back to the same place in the list; nothing to install, or something already there.
        for (installed, files, why) in [(0, &[][..], "PAS DE"), (3, &[("a", 1)][..], "DEJA")] {
            l.view = View::Page { rom: rom.clone(), page: None, art: 0, top: 0, file: None, back: (vec![("X".into(), 4), ("HD".into(), 5)], 1) };
            l.found(&rom, page(installed, files));
            assert!(!matches!(press(&mut l, |i| i.ok = true), Order::Mods(_, Ask::Install(_))) && l.status.contains(why), "{}", l.status);
            press(&mut l, |i| i.back = true);
            assert!(matches!(&l.view, View::Mods { list, at: 1, .. } if list.len() == 2));
        }
        press(&mut l, |i| i.back = true);
        // The disk: nothing goes without a yes.
        press(&mut l, |i| i.ok = true); for _ in 0..4 { press(&mut l, |i| i.down = true); }
        assert_eq!(press(&mut l, |i| i.ok = true), Order::Mods(rom.clone(), Ask::Disk));
        l.found(&rom, Ok(Found::Disk(Disk { packs: vec![("Zelda".into(), 9), ("Contra".into(), 3)], free: Some(1) })));
        press(&mut l, |i| i.down = true); press(&mut l, |i| i.ok = true);
        l.draw(&mut [0; W * H], Err(""));
        assert_eq!(press(&mut l, |i| i.ok = true), Order::Nothing);
        press(&mut l, |i| i.ok = true); press(&mut l, |i| i.down = true);
        assert_eq!(press(&mut l, |i| i.ok = true), Order::Mods(rom.clone(), Ask::Remove("Contra".into())));
        l.found(&rom, Ok(Found::Disk(Disk::default())));
        l.draw(&mut [0; W * H], Err(""));
        press(&mut l, |i| i.back = true);
        // Another player, through the Internet.
        press(&mut l, |i| i.ok = true); for _ in 0..7 { press(&mut l, |i| i.down = true); } press(&mut l, |i| i.ok = true);
        press(&mut l, |i| i.down = true);
        assert!(matches!(press(&mut l, |i| i.ok = true), Order::Online(_, false)));
        press(&mut l, |i| i.text = "zzzzz-zzzzzz".into());
        assert_eq!((press(&mut l, |i| i.ok = true), l.status.as_str()), (Order::Nothing, "CE CODE EST FAUX"));
        l.known("ABCDEFGHJK");
        l.draw(&mut [0; W * H], Err(""));
        assert_eq!(press(&mut l, |i| i.back = true), Order::Alone);
        press(&mut l, |i| i.ok = true); for _ in 0..3 { press(&mut l, |i| i.down = true); }
        press(&mut l, |i| i.ok = true);
        // Left before the answer: nothing opens.
        press(&mut l, |i| i.back = true);
        l.found(&rom, page(0, &[]));
        assert!(matches!(l.view, View::List));
    }

    #[test]
    fn settings_survive_a_restart() {
        let mut c = Config { dir: "C:\\Jeux = NES".into(), ..Config::default() };
        let mut p = Pause::new(false, 0);
        let mut press = |f: fn(&mut Input)| { let mut i = Input::default(); f(&mut i); p.update(&i, &mut c) };
        press(|i| i.up = true); press(|i| i.up = true); press(|i| i.ok = true); // settings
        press(|i| i.ok = true); // out of the full screen
        press(|i| i.down = true); press(|i| i.left = true); // volume
        for _ in 0..5 { press(|i| i.up = true); } press(|i| i.ok = true); // keys of the first player
        press(|i| i.ok = true); press(|i| i.key = Some(0x51)); // A = Q
        press(|i| i.back = true); press(|i| i.back = true);
        assert_eq!(press(|i| i.back = true), Choice::Resume);
        assert!(!c.full && c.volume == 9 && c.keys[0][0] == 0x51 && c.keys[0][1..] == DEFAULT_KEYS[1..] && c.keys[1] == DEFAULT_KEYS_2);
        c.keys[1][0] = 0x52;
        // Another button for B on an Xbox pad: that of the other pads stays.
        let mut s = Settings { page: Page::Pad, at: 1, waiting: true };
        s.update(&Input { pad: 0x8000, back: true, ..Default::default() }, &mut c);
        assert!(!s.waiting && c.pad[1] == 1 << 16 | 1 << 18 | 0x8000 && pad_name(c.pad[1]) == "Y / N1 N3");
        (c.palette, c.ahead, c.rest, c.border) = (2, 2, false, true);
        assert_eq!(Config::read(&c.write()), c);
        // The settings of a game replace its own share only.
        let mut game = Config { volume: 3, ..Config::default() };
        game.apply(&c.look());
        assert!(game.palette == 2 && game.ahead == 2 && game.volume == 3 && game.rest);
    }

    #[test]
    fn states_are_saved_then_loaded() {
        let (mut c, mut s) = (Config::default(), Box::new([0; W * H]));
        let mut p = Pause::new(false, 0);
        let mut press = |p: &mut Pause, f: fn(&mut Input)| { let mut i = Input::default(); f(&mut i); let r = p.update(&i, &mut c); p.draw(&mut s, &Config::default(), "JEU", 0); r };
        press(&mut p, |i| i.down = true); press(&mut p, |i| i.ok = true);
        press(&mut p, |i| i.left = true); // round to the last one
        assert_eq!((press(&mut p, |i| i.ok = true), p.slot), (Choice::Save, 3));
        let wait = (1..).find(|_| press(&mut p, |i| i.ok = true) == Choice::Resume);
        assert_eq!(wait, Some(SAVED));
        // An empty one cannot be loaded.
        let mut p = Pause::new(false, 3);
        p.cards = (0..SLOTS).map(|k| Card { pic: (k == 3).then(|| Box::new([0x30; W * H])), when: ago(4000) }).collect();
        for _ in 0..2 { press(&mut p, |i| i.down = true); }
        press(&mut p, |i| i.ok = true); press(&mut p, |i| i.right = true); press(&mut p, |i| i.ok = true);
        assert_eq!((p.slot, p.states()), (0, Some((None, false))));
        press(&mut p, |i| i.left = true); press(&mut p, |i| i.ok = true);
        assert_eq!((1..).find(|_| press(&mut p, |_| ()) == Choice::Load), Some(GROW));
        for t in 0..PHOTO { photo(&mut s, &[0x30; W * H], t); iris(&mut s, t); chime(&mut [i16::MAX; 800], t % 2 == 0, t); }
        assert_eq!(ago(4000), "IL Y A 1 H");
    }

    #[test]
    fn every_screen_can_be_drawn() {
        let mut s = [0; W * H];
        let mut l = launcher();
        l.games[0].name = "Une très longue ligne ~ qui dépasse largement [!] 日本".into();
        for k in 0..400 {
            let i = Input { ok: k % 7 == 0, down: k % 3 == 0, menu: k % 41 == 0, back: k % 23 == 0, right: k % 11 == 0, ..Default::default() };
            l.update(&i);
            l.draw(&mut s, Err("PAS\nD'APERCU"));
        }
        assert!(s.iter().all(|&c| c < 64));
    }
}
