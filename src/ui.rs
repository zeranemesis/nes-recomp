//! Famicom-style interface, drawn with the console's own palette: launcher, pause menu, settings.
//! Nothing here depends on Windows, so that every screen can be drawn and tested anywhere.
use crate::{filter::NAMES, parse, H, M, W};
use std::path::{Path, PathBuf};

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
}

pub const DEFAULT_KEYS: [u16; 8] = [0x58, 0x57, 0x10, 0x0D, 0x26, 0x28, 0x25, 0x27];
/// Second player: IJKL, G, F, T and Y, at the same place on French and English keyboards.
pub const DEFAULT_KEYS_2: [u16; 8] = [0x47, 0x46, 0x54, 0x59, 0x49, 0x4B, 0x4A, 0x4C];
const BUTTONS: [&str; 8] = ["A", "B", "SELECT", "START", "HAUT", "BAS", "GAUCHE", "DROITE"];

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
    pub favorites: Vec<String>, pub recents: Vec<String>,
}
impl Default for Config {
    fn default() -> Config { Config { dir: PathBuf::new(), full: false, wide: true, filter: 1, speed: 0, textures: true, pack: "OUI", volume: 10, keys: [DEFAULT_KEYS, DEFAULT_KEYS_2], favorites: vec![], recents: vec![] } }
}
impl Config {
    pub fn read(t: &str) -> Config {
        let mut c = Config::default();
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
                "favori" => c.favorites.push(v.into()),
                "recent" => c.recents.push(v.into()),
                _ => {}
            }
        }
        c
    }
    pub fn write(&self) -> String {
        let keys = self.keys.map(|k| k.map(|k| k.to_string()).join(" "));
        let mut t = format!("dossier={}\nplein_ecran={}\nlarge={}\nfiltre={}\nvitesse={}\ntextures={}\nvolume={}\ntouches={}\ntouches2={}\n", self.dir.display(), self.full as u8, self.wide as u8, self.filter, self.speed, self.textures as u8, self.volume, keys[0], keys[1]);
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
enum Page { Settings, Keys(usize), Help }
struct Settings { page: Page, at: usize, waiting: bool }
const SETTINGS: usize = 9;
/// The other keys, on the keyboard and on the pad.
const HELP: [(&str, &str); 9] = [("MENU", "ECHAP"), ("PLEIN ECRAN", "F11"), ("SAUVER L'ETAT", "F5"), ("CHARGER L'ETAT", "F7"), ("AVANCE RAPIDE", "TENIR TAB"),
    ("REVENIR", "TENIR RETOUR ARR."), ("MANETTE: MENU", "SELECT+START"), ("MANETTE: RAPIDE", "GACHETTE D."), ("MANETTE: REVENIR", "GACHETTE G.")];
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
            if i.back { self.page = Page::Settings; self.at = SETTINGS - 3 + player; return false; }
            if i.ok { if self.at == 8 { c.keys[player] = [DEFAULT_KEYS, DEFAULT_KEYS_2][player]; } else { self.waiting = true; } }
            self.at = step(self.at, 9, i);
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
                4 => c.textures = !c.textures,
                5 => c.speed = turn(c.speed, SPEEDS.len(), less),
                8 => { if i.ok { self.page = Page::Help; } return false; }
                _ => if i.ok { self.page = Page::Keys(self.at + 3 - SETTINGS); self.at = 0; return false; },
            }
        }
        self.at = step(self.at, SETTINGS, i);
        false
    }
    fn draw(&self, s: &mut Screen, c: &Config, tick: u32) {
        let lines: Vec<(String, String)> = match self.page {
            Page::Settings => vec![("PLEIN ECRAN".into(), if c.full { "OUI" } else { "NON" }.into()), ("VOLUME".into(), format!("{}/10", c.volume)),
                ("IMAGE".into(), if c.wide { "16:9 ADAPTATIF" } else { "4:3 D'ORIGINE" }.into()),
                ("FILTRE".into(), NAMES[c.filter as usize].into()), ("TEXTURES HD".into(), if c.textures { c.pack } else { "NON" }.into()),
                ("RALENTISSEMENTS".into(), SPEEDS[c.speed as usize].0.into()), ("TOUCHES JOUEUR 1".into(), "...".into()), ("TOUCHES JOUEUR 2".into(), "...".into()), ("AUTRES COMMANDES".into(), "...".into())],
            Page::Help => HELP.iter().map(|l| (l.0.into(), l.1.into())).collect(),
            Page::Keys(player) => (0..8).map(|b| (BUTTONS[b].into(), if self.waiting && b == self.at { "APPUYEZ...".into() } else { key_name(c.keys[player][b]) }))
                .chain([("REMETTRE A ZERO".to_string(), String::new())]).collect(),
        };
        menu(s, match self.page { Page::Settings => "REGLAGES", Page::Help => "AUTRES COMMANDES", Page::Keys(0) => "TOUCHES DU JOUEUR 1", _ => "TOUCHES DU JOUEUR 2" }, &lines, if self.page == Page::Help { usize::MAX } else { self.at }, tick);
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

/// Centred window of at most 240 pixels: it also fits 4:3 pictures.
fn menu(s: &mut Screen, title: &str, lines: &[(String, String)], at: usize, tick: u32) {
    let h = 40 + lines.len() as i32 * 14;
    let (x, y) = (M as i32 + 8, (H as i32 - h) / 2);
    window(s, x, y, 240, h);
    let title = fitted(title, 26, Some(tick));
    text(s, W as i32 / 2 - title.chars().count() as i32 * 4, y + 10, &title, GOLD);
    for (k, (name, value)) in lines.iter().enumerate() {
        let (ly, on) = (y + 28 + k as i32 * 14, k == at);
        if on && tick / 16 % 4 != 3 { glyph(s, x + 10, ly, ARROW, RED, 1); }
        let c = if on { WHITE } else { GREY };
        text(s, x + 22, ly, name, c);
        text(s, x + 230 - value.chars().count() as i32 * 8, ly, value, c);
    }
}

#[derive(PartialEq, Debug)]
pub enum Choice { Stay, Resume, Save, Load, Reset, Quit }
/// Menu shown over a paused game.
pub struct Pause { at: usize, settings: Option<Settings>, from_launcher: bool }
impl Pause {
    pub fn new(from_launcher: bool) -> Pause { Pause { at: 0, settings: None, from_launcher } }
    pub fn update(&mut self, i: &Input, c: &mut Config) -> Choice {
        if let Some(p) = &mut self.settings { if p.update(i, c) { self.settings = None; } return Choice::Stay; }
        if i.back { return Choice::Resume; }
        if i.ok { match self.at { 0 => return Choice::Resume, 1 => return Choice::Save, 2 => return Choice::Load, 3 => return Choice::Reset, 4 => self.settings = Some(Settings::new()), _ => return Choice::Quit } }
        self.at = step(self.at, 6, i);
        Choice::Stay
    }
    pub fn draw(&self, s: &mut Screen, c: &Config, title: &str, tick: u32) {
        // Darkens the picture: one palette row down.
        for p in s.iter_mut() { *p = if *p >= 0x10 { *p - 0x10 } else { BLACK }; }
        if let Some(p) = &self.settings { return p.draw(s, c, tick); }
        let quit = if self.from_launcher { "RETOUR AU LANCEUR" } else { "QUITTER" };
        let lines: Vec<_> = [("REPRENDRE", ""), ("SAUVER L'ETAT", "F5"), ("CHARGER L'ETAT", "F7"), ("RECOMMENCER", ""), ("REGLAGES", ""), (quit, "")].iter().map(|l| (l.0.to_string(), l.1.to_string())).collect();
        menu(s, title, &lines, self.at, tick);
        for (k, t) in ["EN JEU, TENIR LA TOUCHE:", "TAB: AVANCE RAPIDE", "RETOUR: REVENIR EN ARRIERE"].iter().enumerate() { text(s, M as i32 + 20, 190 + k as i32 * 12, t, CREAM); }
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
enum Action { Play, Resume, Recompile, Star, Textures }

enum View { List, Actions(usize), Settings(Settings), Folder { path: PathBuf, list: Vec<String>, at: usize } }
#[derive(PartialEq, Debug)]
/// `Play`: from its saved state or not.
pub enum Order { Nothing, Play(PathBuf, bool), Textures(PathBuf), Recompile(PathBuf), Rescan, Quit }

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
        let mut l = Launcher { cfg, games, shown: vec![], at: 0, tab: 0, search: String::new(), view: View::List, status: String::new(), tick: 0, still: 0 };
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
        l.push((Action::Textures, "DOSSIER DES TEXTURES HD"));
        l
    }

    pub fn update(&mut self, i: &Input) -> Order {
        self.tick = self.tick.wrapping_add(1);
        self.still = self.still.saturating_add(1);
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
        text(s, 8, 224, &if self.status.is_empty() { help.into() } else { fitted(&self.status, 51, Some(self.tick)) }, if self.status.is_empty() { CREAM } else { GOLD });
        match &self.view {
            View::List => {}
            View::Settings(p) => { p.draw(s, &self.cfg, self.tick); }
            View::Actions(k) => {
                let Some(g) = self.selected() else { return };
                let lines: Vec<_> = self.actions(g).iter().map(|l| (l.1.to_string(), String::new())).collect();
                menu(s, &g.name, &lines, *k, self.tick);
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
        for _ in 0..2 { press(&mut l, |i| i.ok = true); for _ in 0..2 { press(&mut l, |i| i.up = true); } press(&mut l, |i| i.ok = true); press(&mut l, |i| i.down = true); }
        assert_eq!(l.cfg.favorites, ["Contra", "Mega Man"]);
        press(&mut l, |i| i.right = true);
        assert_eq!(l.shown, [0, 1]);
        press(&mut l, |i| i.left = true);
        press(&mut l, |i| i.left = true);
        assert_eq!(l.shown, [3]);
    }

    #[test]
    fn settings_survive_a_restart() {
        let mut c = Config { dir: "C:\\Jeux = NES".into(), ..Config::default() };
        let mut p = Pause::new(false);
        let mut press = |f: fn(&mut Input)| { let mut i = Input::default(); f(&mut i); p.update(&i, &mut c) };
        press(|i| i.up = true); press(|i| i.up = true); press(|i| i.ok = true); // settings
        press(|i| i.ok = true); // full screen
        press(|i| i.down = true); press(|i| i.left = true); // volume
        for _ in 0..4 { press(|i| i.up = true); } press(|i| i.ok = true); // keys of the first player
        press(|i| i.ok = true); press(|i| i.key = Some(0x51)); // A = Q
        press(|i| i.back = true); press(|i| i.back = true);
        assert_eq!(press(|i| i.back = true), Choice::Resume);
        assert!(c.full && c.volume == 9 && c.keys[0][0] == 0x51 && c.keys[0][1..] == DEFAULT_KEYS[1..] && c.keys[1] == DEFAULT_KEYS_2);
        c.keys[1][0] = 0x52;
        assert_eq!(Config::read(&c.write()), c);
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
