//! Mods: patches laid over a game in memory, never on its file, or whole games that take its place.
//! Beside the game, in the folder of the mods, or from GameBanana; and the room they take on the disk.
//! Texture packs go to their own folder, one for each game.
use crate::lang::{english, tr, trf};
use crate::{png::crc, ra::Json, win::write_whole, xdelta, zip::{self, Entry}};
use std::{fs, io::Read, path::{Path, PathBuf}, process::{Command, Stdio}};

// ---- Patches ----
const KINDS: [&str; 5] = ["ips", "bps", "ups", "xdelta", "vcdiff"];
/// Larger than any game.
const MOST: u64 = 64 << 20;
fn is_patch(name: &str) -> bool { name.trim_end().rsplit_once('.').is_some_and(|e| KINDS.contains(&e.1.to_ascii_lowercase().as_str())) }

/// What a mod may be, by its name; Macs put a shadow beside each file.
fn wanted(name: &str) -> bool { let n = name.trim_end().rsplit(['/', '\\']).next().unwrap_or(""); !n.starts_with("._") && (is_patch(n) || n.to_ascii_lowercase().ends_with(".nes")) }
/// Whether it is a whole game: neither a page of text, nor data for the tools of the author.
fn game(d: &[u8]) -> bool { d.starts_with(b"NES\x1a") }
/// The list of a texture pack.
fn textures(name: &str) -> bool { name.trim_end().rsplit(['/', '\\']).next().is_some_and(|n| n.eq_ignore_ascii_case("hires.txt")) }
fn patch(d: &[u8]) -> bool { [&b"PATCH"[..], b"BPS1", b"UPS1", xdelta::HEAD].iter().any(|h| d.starts_with(h)) }

/// The game to play with this mod.
pub fn play(rom: &[u8], with: Vec<u8>) -> Result<Vec<u8>, String> { 
    if !patch(&with) && game(&with) { return Ok(with); }
    // Some are made for the game without the header of its file.
    let bare = |why: String| match rom.split_at_checked(16) { Some((head, body)) if game(head) && !with.starts_with(b"PATCH") => apply(body, &with).map(|b| [head, &b].concat()).map_err(|_| why), _ => Err(why) };
    apply(rom, &with).or_else(bare)
}

/// The game once changed by a patch.
fn apply(rom: &[u8], patch: &[u8]) -> Result<Vec<u8>, String> {
    if let Some(p) = patch.strip_prefix(b"PATCH") { return ips(rom, p).ok_or(tr("PATCH ILLISIBLE", "PATCH CANNOT BE READ").into()); }
    if patch.starts_with(xdelta::HEAD) { return xdelta::apply(rom, patch, MOST as usize); }
    let beat = patch.starts_with(b"BPS1");
    if !beat && !patch.starts_with(b"UPS1") || patch.len() < 16 { return Err(tr("PATCH ILLISIBLE", "PATCH CANNOT BE READ").into()); }
    // Both end with the sums of the game before, the game after, and the patch itself.
    let end = patch.len() - 12;
    let sum = |k: usize| patch[end + k * 4..].iter().take(4).rev().fold(0, |v, &b| v << 8 | b as u32);
    if sum(2) != crc(&patch[..end + 8]) { return Err(tr("PATCH ILLISIBLE", "PATCH CANNOT BE READ").into()); }
    if sum(0) != crc(rom) { return Err(tr("CE PATCH EST POUR UNE AUTRE VERSION DU JEU", "THIS PATCH IS FOR ANOTHER VERSION OF THE GAME").into()); }
    let p = &patch[4..end];
    if beat { bps(rom, p) } else { ups(rom, p) }.filter(|o| crc(o) == sum(1)).ok_or(tr("PATCH ILLISIBLE", "PATCH CANNOT BE READ").into())
}
/// Places and what goes there; no sum to tell whether it is the right game.
fn ips(rom: &[u8], mut p: &[u8]) -> Option<Vec<u8>> {
    let mut out = rom.to_vec();
    let mut take = |n: usize| { let (a, b) = p.split_at_checked(n)?; p = b; Some(a) };
    let big = |b: &[u8]| b.iter().fold(0, |v, &b| v << 8 | b as usize);
    loop {
        let at = take(3)?;
        if at == b"EOF" {
            // The game may be cut there.
            if let Some(n) = take(3) { out.truncate(big(n)); }
            return Some(out);
        }
        let at = big(at);
        let n = big(take(2)?);
        let (n, d) = if n == 0 { (big(take(2)?), take(1)?) } else { (n, take(n)?) };
        if out.len() < at + n { out.resize(at + n, 0); }
        for (o, v) in out[at..at + n].iter_mut().zip(d.iter().cycle()) { *o = *v; }
    }
}
/// A number of BPS and UPS.
fn number(p: &mut &[u8]) -> Option<u64> {
    let (mut v, mut unit) = (0u64, 1u64);
    loop {
        let (&b, rest) = p.split_first()?;
        *p = rest;
        v = v.checked_add((b as u64 & 127).checked_mul(unit)?)?;
        if b & 128 != 0 { return Some(v); }
        unit = unit.checked_mul(128)?;
        v = v.checked_add(unit)?;
    }
}
fn bps(rom: &[u8], mut p: &[u8]) -> Option<Vec<u8>> {
    let p = &mut p;
    let (from, to, note) = (number(p)?, number(p)?, number(p)?);
    if from != rom.len() as u64 || to > MOST { return None; }
    *p = p.get(note as usize..)?;
    let mut out = Vec::with_capacity(to as usize);
    // Where the last copies from the game and from the result ended.
    let mut at = [0i64; 2];
    while !p.is_empty() {
        let v = number(p)?;
        let n = (v >> 2) as usize + 1;
        if n as u64 > to - out.len() as u64 { return None; }
        match v & 3 {
            0 => out.extend(rom.get(out.len()..out.len() + n)?),
            1 => { out.extend(p.get(..n)?); *p = &p[n..]; }
            k => {
                let (d, a) = (number(p)?, &mut at[k as usize - 2]);
                *a = a.checked_add(if d & 1 != 0 { -((d >> 1) as i64) } else { (d >> 1) as i64 })?;
                let start = usize::try_from(*a).ok()?;
                if k == 2 { out.extend(rom.get(start..start.checked_add(n)?)?); }
                // It may read what it has just written.
                else { for i in start..start.checked_add(n)? { out.push(*out.get(i)?); } }
                *a += n as i64;
            }
        }
    }
    (out.len() as u64 == to).then_some(out)
}
fn ups(rom: &[u8], mut p: &[u8]) -> Option<Vec<u8>> {
    let p = &mut p;
    let (from, to) = (number(p)?, number(p)?);
    if from != rom.len() as u64 || to > MOST { return None; }
    let mut out = rom.to_vec();
    out.resize(to as usize, 0);
    let mut at = 0usize;
    while !p.is_empty() {
        at = at.checked_add(number(p)? as usize)?;
        loop {
            let (&x, rest) = p.split_first()?;
            *p = rest;
            // Past the end, only what the game had there.
            if let Some(o) = out.get_mut(at) { *o ^= x; }
            at += 1;
            if x == 0 { break; }
        }
    }
    Some(out)
}

// ---- Choosing ----
/// What a line of the menu does.
#[derive(Clone, PartialEq, Debug)]
pub enum Pick { Play(PathBuf), Ask(Ask), Delete(PathBuf) }
/// What takes a while: the mods of the game at GameBanana, a mod and its files, one of them; what fills the disk, or less of it.
#[derive(Clone, PartialEq, Debug)]
pub enum Ask { Mods, /** The folder for the textures of the game. */ Folder, Files(u32, String), Install { id: u32, file: String, title: String, picture: String, about: String }, Disk, /** Then the page of the disk, or the one of the game. */ Delete(PathBuf, bool) }
/// `picture`: its path at GameBanana, `disk:` and a file, or nothing. `note`: at the end of the line.
#[derive(Clone, PartialEq, Debug)]
pub struct Item { pub name: String, pub note: String, pub pick: Pick, pub picture: String, pub about: String }
/// Its picture and its words stand for the lines that have none.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Page { pub title: String, pub list: Vec<Item>, pub picture: String, pub about: String, /** Pictures side by side. */ pub gallery: bool }
fn line(name: &str, about: &str, pick: Pick) -> Item { Item { name: name.into(), note: String::new(), pick, picture: String::new(), about: about.into() } }
/// Text as part of an address.
pub fn code(t: &str) -> String { t.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
fn stem(p: &Path) -> String { p.file_stem().unwrap_or_default().to_string_lossy().into_owned() }
fn inside(d: &Path) -> Vec<PathBuf> { let mut l: Vec<PathBuf> = fs::read_dir(d).into_iter().flatten().flatten().map(|f| f.path()).collect(); l.sort(); l }

// ---- On the disk ----
fn size(n: u64) -> String { match n { 0..1_024_000 => format!("{} KO", n.div_ceil(1024)), 1_024_000..1_048_576_000 => format!("{:.1} MO", n as f64 / 1_048_576.0), _ => format!("{:.1} GO", n as f64 / 1_073_741_824.0) }.replace(if english() { 'O' } else { '.' }, tr(",", "B")) }
fn weight(p: &Path) -> u64 { let Ok(m) = fs::symlink_metadata(p) else { return 0 }; if m.is_dir() { inside(p).iter().map(|f| weight(f)).sum() } else { m.len() } }
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(not(windows))]
use crate::linux::OsStrExt;
/// Bytes left on the disk of a folder.
fn free(dir: &Path) -> u64 {
    #[cfg_attr(windows, link(name = "kernel32"))]
    extern "system" { fn GetDiskFreeSpaceExW(dir: *const u16, mine: *mut u64, all: *mut u64, left: *mut u64) -> i32; }
    // The folder may not be there yet: its disk is.
    let at = dir.ancestors().find(|p| p.is_dir()).unwrap_or(dir);
    let name: Vec<u16> = at.as_os_str().encode_wide().chain([0]).collect();
    let (mut mine, mut all, mut left) = (0, 0, 0);
    unsafe { GetDiskFreeSpaceExW(name.as_ptr(), &mut mine, &mut all, &mut left); }
    mine
}
/// The words and the picture kept beside a mod.
fn beside(p: &Path) -> [PathBuf; 2] { ["txt", "jpg"].map(|e| p.with_extension(e)) }
/// A mod at hand, with all it takes on the disk.
fn kept(p: PathBuf, name: String, pick: Pick) -> Item {
    let [words, picture] = beside(&p);
    let about = fs::read(&words).map(|d| String::from_utf8_lossy(&d[..d.len().min(8000)]).into_owned()).unwrap_or_default();
    Item { name, note: size(weight(&p) + weight(&words) + weight(&picture)), pick, picture: if picture.is_file() { format!("disk:{}", picture.display()) } else { String::new() }, about }
}
/// Where the texture packs are.
fn packs(dir: &Path) -> PathBuf { dir.with_file_name("textures") }
/// Mods at hand: `Game.ips` or `Game - Name.bps` beside the game, or anything in its own folder below `dir`.
pub fn local(e: &Entry, dir: &Path) -> Page {
    let mut all: Vec<_> = inside(&dir.join(e.id())).into_iter().filter(|p| wanted(&p.to_string_lossy())).collect();
    all.extend(inside(e.file().parent().unwrap_or(Path::new(""))).into_iter().filter(|p| is_patch(&p.to_string_lossy()) && stem(p).strip_prefix(e.name.as_str()).is_some_and(|r| r.is_empty() || r.starts_with(" - "))));
    let mut list: Vec<_> = all.into_iter().map(|p| kept(p.clone(), stem(&p), Pick::Play(p))).collect();
    let hd = packs(dir).join(&e.name);
    if hd.join("hires.txt").is_file() { list.push(kept(hd.clone(), tr("TEXTURES HD INSTALLÉES", "HD TEXTURES INSTALLED").into(), Pick::Delete(hd))); }
    list.push(line(tr("CHERCHER SUR GAMEBANANA", "SEARCH GAMEBANANA"), tr("Les mods de ce jeu et ses textures HD, avec leur image et leur description.\n\nRien n'est téléchargé avant d'avoir choisi un fichier, et le jeu d'origine n'est jamais modifié.", "The mods of this game and its HD textures, with their picture and description.\n\nNothing is downloaded before you choose a file, and the original game is never changed."), Pick::Ask(Ask::Mods)));
    list.push(line(tr("OUVRIR LE DOSSIER DES TEXTURES", "OPEN THE TEXTURES FOLDER"), tr("Pour un pack au format de Mesen que vous avez déjà: mettez son fichier hires.txt et ses images dans ce dossier.", "For a pack in the format of Mesen that you already have: put its file hires.txt and its pictures in this folder."), Pick::Ask(Ask::Folder)));
    list.push(line(tr("ESPACE DISQUE", "DISK SPACE"), tr("Ce que prennent les mods de tous les jeux et les images gardées, et de quoi faire de la place.", "What the mods of all games and the stored pictures take, and a way to make room."), Pick::Ask(Ask::Disk)));
    Page { title: tr("JOUER AVEC UN MOD", "PLAY WITH A MOD").into(), list, ..Page::default() }
}
/// The mods of all the games, the heaviest first, then the pictures. `dir`: folder of the mods, beside the others.
fn disk(dir: &Path) -> Page {
    let mut all: Vec<_> = inside(dir).iter().flat_map(|g| inside(g)).filter(|p| wanted(&p.to_string_lossy())).map(|p| {
        let i = kept(p.clone(), stem(&p), Pick::Delete(p.clone()));
        let of = p.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().to_string();
        (weight(&p), Item { about: format!("{of}\n{}", i.about), ..i })
    }).collect();
    all.extend(inside(&packs(dir)).into_iter().filter(|p| p.is_dir()).map(|p| (weight(&p), Item { about: tr("Textures HD", "HD textures").into(), ..kept(p.clone(), p.file_name().unwrap_or_default().to_string_lossy().into(), Pick::Delete(p)) })));
    all.sort_by_key(|i| std::cmp::Reverse(i.0));
    let mut list: Vec<_> = all.into_iter().map(|i| i.1).collect();
    let (images, games) = (dir.with_file_name("images"), dir.with_file_name("sauvegardes"));
    list.push(Item { note: size(weight(&images)), ..line(tr("VIDER LES IMAGES GARDÉES", "CLEAR STORED PICTURES"), tr("Jaquettes des jeux et badges des succès. Elles reviennent d'Internet quand elles sont affichées.", "Covers of the games and badges of the achievements. They come back from the Internet when they are shown."), Pick::Delete(images.clone())) });
    let title = trf!("DISQUE: MODS {}  IMAGES {}  PARTIES {}  LIBRE {}", "DISK: MODS {}  PICTURES {}  SAVES {}  FREE {}", size(weight(dir) + weight(&packs(dir))), size(weight(&images)), size(weight(&games)), size(free(dir)));
    Page { title, list, ..Page::default() }
}
/// Only a mod in the folder of the mods, a texture pack in its own, or all the pictures.
fn delete(dir: &Path, p: &Path) -> Result<(), String> {
    let done = if p == dir.with_file_name("images") { if p.exists() { fs::remove_dir_all(p) } else { Ok(()) } }
        else if p.parent() == Some(&*packs(dir)) && p.file_name().is_some() && !p.is_symlink() { fs::remove_dir_all(p) }
        else if p.parent().and_then(Path::parent) == Some(dir) && wanted(&p.to_string_lossy()) {
            fs::remove_file(p).map(|_| { for f in beside(p) { let _ = fs::remove_file(f); } if let Some(d) = p.parent() { let _ = fs::remove_dir(d); } })
        } else { return Err(tr("CE FICHIER N'EST PAS DANS LE DOSSIER DES MODS", "THIS FILE IS NOT IN THE FOLDER OF THE MODS").into()) };
    done.map_err(|e| trf!("SUPPRESSION IMPOSSIBLE: {e}", "CANNOT DELETE: {e}"))
}

// ---- GameBanana ----
/// "Mega Man 2 (USA)" and "Mega Man 2 (NES)" are the same game.
fn words(title: &str) -> Vec<String> {
    let end = title.find(" (").or(title.find(" [")).unwrap_or(title.len());
    title[..end].to_lowercase().replace('é', "e").replace('\'', "").split(|c: char| !c.is_alphanumeric()).filter(|w| !matches!(*w, "" | "the" | "and")).map(String::from).collect()
}
/// The pages of the site about a game: those of this console, or else those that name none.
fn about(pages: &[Record], game: &[String]) -> Vec<u32> {
    let of = |ours: bool| pages.iter().filter(|p| words(&p.0) == game && if ours { p.0.contains("(NES)") } else { !p.0.contains('(') }).map(|p| p.1).take(3).collect::<Vec<_>>();
    let l = of(true);
    if l.is_empty() { of(false) } else { l }
}
/// Name, number, picture.
type Record = (String, u32, String);
/// Names from the site become names of files: nothing that leads elsewhere.
fn safe(name: &str) -> String { let t: String = name.chars().filter(|c| c.is_alphanumeric() || " -_()".contains(*c)).take(40).collect(); t.trim().into() }
/// The words of a page of the site, without what lays them out.
fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(c) = rest.chars().next() {
        if c == '<' {
            let end = rest.find('>').map_or(rest.len(), |k| k + 1);
            let tag = rest[1..end].trim_start_matches('/').to_ascii_lowercase();
            if ["br", "p", "li", "h1", "h2", "h3", "h4", "div", "tr"].iter().any(|t| tag.strip_prefix(t).is_some_and(|r| r.starts_with(['>', ' ', '/']))) { out.push('\n'); }
            rest = &rest[end..];
        } else {
            let (mut c, mut n) = (c, c.len_utf8());
            if let Some((name, _)) = rest.strip_prefix('&').and_then(|r| r.split_once(';')).filter(|e| e.0.len() < 9) {
                let known = match name { "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'), "quot" => Some('"'), "apos" | "rsquo" => Some('\''), "nbsp" => Some(' '), _ => name.strip_prefix('#').and_then(|v| match v.strip_prefix('x') { Some(h) => u32::from_str_radix(h, 16).ok(), None => v.parse().ok() }).and_then(char::from_u32) };
                if let Some(k) = known { (c, n) = (k, name.len() + 2); }
            }
            // The letters of the menus know no other alphabet, nor small pictures.
            if (c as u32) < 0x250 || "’–…".contains(c) { out.push(if c.is_whitespace() { ' ' } else { c }); }
            rest = &rest[n..];
        }
    }
    let lines: Vec<String> = out.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect();
    lines.join("\n").chars().take(4000).collect()
}
#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(not(windows))]
use crate::linux::CommandExt;
/// The `tar` of Windows, by its full path: no other one of that name, and no console window.
fn tar() -> Option<Command> {
    #[cfg(windows)]
    let mut c = Command::new(PathBuf::from(std::env::var_os("SystemRoot")?).join("System32").join("tar.exe"));
    #[cfg(not(windows))]
    let mut c = crate::linux::tar();
    c.stdin(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0800_0000);
    Some(c)
}
/// What an archive holds. Zips are read here; the program `tar` of Windows reads the 7z and rar, one file at a time, into memory.
fn unpacked(data: &[u8], file: &Path) -> Vec<(String, Vec<u8>)> {
    if data.starts_with(b"PK") { return zip::files(data.to_vec(), wanted).unwrap_or_default(); }
    let tar = |args: &[&str]| -> Option<Vec<u8>> {
        let mut run = tar()?.arg(args[0]).arg(file).args(&args[1..]).stdout(Stdio::piped()).spawn().ok()?;
        let mut d = vec![];
        let read = run.stdout.take()?.take(MOST).read_to_end(&mut d);
        let _ = run.kill();
        let _ = run.wait();
        read.ok().map(|_| d)
    };
    let names = tar(&["-tf"]).unwrap_or_default();
    // Names are patterns there: what could mean something else stands for any letter.
    String::from_utf8_lossy(&names).lines().filter(|n| wanted(n)).take(40).filter_map(|n| { let p: String = n.chars().map(|c| if c.is_ascii_alphanumeric() || " /._-()".contains(c) { c } else { '?' }).collect(); Some((n.to_string(), tar(&["-xOf", "--", &p])?)) }).collect()
}
/// Every file below a folder; links are not followed.
fn below(dir: &Path, deep: u32, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        match e.file_type() { Ok(t) if t.is_dir() && deep < 12 => below(&e.path(), deep + 1, out), Ok(t) if t.is_file() => out.push(e.path()), _ => {} }
    }
}
/// The texture pack of an archive, if it holds one: unpacked beside its place, then moved there.
fn dress(file: &Path, game: &str, all: &Path) -> Result<bool, String> {
    let to = all.join(game);
    let out = all.join(format!("{}.tmp", std::process::id()));
    let bad = |e: std::io::Error| trf!("ÉCRITURE IMPOSSIBLE: {e}", "CANNOT WRITE: {e}");
    fs::create_dir_all(&out).map_err(bad)?;
    // It refuses by itself the names that lead out of the folder.
    let ok = tar().and_then(|mut c| c.arg("-xf").arg(file).arg("-C").arg(&out).stdout(Stdio::null()).status().ok()).is_some_and(|s| s.success());
    let done = if ok { settle(&out, &to) } else { Ok(false) };
    let _ = fs::remove_dir_all(&out);
    done
}
/// Puts the pack found somewhere in `from` where its game looks for it. One already there is never replaced.
fn settle(from: &Path, to: &Path) -> Result<bool, String> {
    let mut all = vec![];
    below(from, 0, &mut all);
    let Some(list) = all.iter().find(|p| textures(&p.to_string_lossy())) else { return Ok(false) };
    if to.join("hires.txt").exists() { return Err(tr("CE JEU A DÉJÀ DES TEXTURES HD: SUPPRIMEZ-LES D'ABORD", "THIS GAME ALREADY HAS HD TEXTURES: DELETE THEM FIRST").into()); }
    let top = list.parent().unwrap_or(from);
    let fresh = !to.exists();
    // The list last: without it, the pack does not exist.
    let copy = || { for f in all.iter().filter(|f| *f != list).chain([list]) {
        let Ok(end) = f.strip_prefix(top) else { continue };
        let end = to.join(if f == list { Path::new("hires.txt") } else { end });
        fs::create_dir_all(end.parent().unwrap_or(to)).and_then(|_| fs::rename(f, end)).map_err(|e| trf!("ÉCRITURE IMPOSSIBLE: {e}", "CANNOT WRITE: {e}"))?;
    } Ok(true) };
    // Half a pack only takes room; what was there before is not ours to remove.
    copy().inspect_err(|_: &String| if fresh { let _ = fs::remove_dir_all(to); })
}

/// A text of JSON that stops too soon, up to its last whole value, with everything closed.
fn closed(t: &str) -> String {
    let (mut open, mut good) = (vec![], (0, vec![]));
    let (mut quoted, mut escaped) = (false, false);
    for (k, c) in t.char_indices() {
        if quoted { if escaped { escaped = false; } else if c == '\\' { escaped = true; } else if c == '"' { quoted = false; } continue; }
        match c { '"' => quoted = true, '{' => open.push('}'), '[' => open.push(']'), '}' | ']' => { open.pop(); } ',' => good = (k, open.clone()), _ => {} }
    }
    t[..good.0].chars().chain(good.1.into_iter().rev()).collect()
}

/// Runs away from the window: every step may take a while. `get`: a page of GameBanana, or a picture.
pub fn answer(e: &Entry, dir: &Path, ask: Ask, get: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Page, String> {
    // The site cuts the end of some pages: what came before is enough.
    let api = |path: &str| get(&format!("/apiv11/{path}")).and_then(|d| { let t = String::from_utf8_lossy(&d); Json::read(&t).or_else(|| Json::read(&closed(&t))) }).ok_or(tr("GAMEBANANA NE RÉPOND PAS", "GAMEBANANA DOES NOT ANSWER").to_string());
    let picture = |r: &Json, large: bool| r.at("_aPreviewMedia").at("_aImages").list().first().and_then(|i| {
        let file = [if large { "_sFile530" } else { "_sFile220" }, "_sFile"].map(|k| i.at(k).text()).into_iter().find(|f| !f.is_empty())?;
        Some(format!("{}/{file}", i.at("_sBaseUrl").text().strip_prefix("https://images.gamebanana.com")?))
    }).unwrap_or_default();
    let records = |j: &Json| -> Vec<Record> { j.at("_aRecords").list().iter().map(|r| (r.at("_sName").text().to_string(), r.at("_idRow").num(), picture(r, false))).filter(|r| r.1 != 0).collect() };
    match ask {
        Ask::Mods => {
            let name = words(&e.name);
            let games = api(&format!("Util/Search/Results?_sModelName=Game&_sOrder=best_match&_sSearchString={}&_nPage=1&_nPerpage=50", code(&name.join(" "))))?;
            let mut list = vec![];
            for id in about(&records(&games), &name) {
                // shortcut: the 200 latest mods of a game, ask for more pages if one ever has more.
                for page in 1..=4 {
                    let l = records(&api(&format!("Mod/Index?_nPerpage=50&_nPage={page}&_aFilters%5BGeneric_Game%5D={id}"))?);
                    let last = l.len() < 50;
                    list.extend(l);
                    if last { break; }
                }
            }
            if list.is_empty() { return Err(tr("AUCUN MOD DE CE JEU SUR GAMEBANANA", "NO MOD OF THIS GAME ON GAMEBANANA").into()); }
            Ok(Page { title: tr("MODS DE GAMEBANANA", "GAMEBANANA MODS").into(), list: list.into_iter().map(|(n, id, picture)| Item { picture, ..line(&n, "", Pick::Ask(Ask::Files(id, n.clone()))) }).collect(), gallery: true, ..Page::default() })
        }
        Ask::Files(id, title) => {
            let page = api(&format!("Mod/{id}/ProfilePage"))?;
            let picture = picture(&page, true);
            let mut text = trf!("PAR {} - {} TÉLÉCHARGEMENTS - {} J'AIME\n{}\n{}", "BY {} - {} DOWNLOADS - {} LIKES\n{}\n{}", plain(page.at("_aSubmitter").at("_sName").text()), page.at("_nDownloadCount").num(), page.at("_nLikeCount").num(), plain(page.at("_sDescription").text()), plain(page.at("_sText").text()));
            if inside(&dir.join(e.id())).iter().any(|p| wanted(&p.to_string_lossy()) && stem(p).strip_prefix(&safe(&title)).is_some_and(|r| r.is_empty() || r.starts_with(" - "))) { text = trf!("DÉJÀ INSTALLÉ\n{text}", "ALREADY INSTALLED\n{text}"); }
            // Only what the antivirus of the site found clean and that holds a patch or a game: the contents are known before any download.
            let mut list: Vec<_> = page.at("_aFiles").list().iter().filter(|f| f.at("_sAvResult").text() == "clean").filter_map(|f| {
                let (name, id) = (f.at("_sFile").text(), f.at("_idRow").num());
                let packed = [".zip", ".7z", ".rar"].iter().any(|k| name.to_ascii_lowercase().ends_with(k));
                let useful = wanted(name) || packed && get(&format!("/apiv11/File/{id}/RawFileList")).is_some_and(|l| String::from_utf8_lossy(&l).lines().any(|n| wanted(n) || textures(n)));
                useful.then(|| Item { note: size(f.at("_nFilesize").num() as u64), ..line(&trf!("INSTALLER {name}", "INSTALL {name}"), "", Pick::Ask(Ask::Install { id, file: name.into(), title: title.clone(), picture: picture.clone(), about: text.clone() })) })
            }).collect();
            if list.is_empty() { list.push(line(tr("NI PATCH NI JEU NES ICI: RETOUR", "NO PATCH OR NES GAME HERE: BACK"), "", Pick::Ask(Ask::Mods))); }
            Ok(Page { title, list, picture, about: text, gallery: false })
        }
        Ask::Install { id, file, title, picture, about } => {
            let data = get(&format!("/dl/{id}")).ok_or(tr("GAMEBANANA NE RÉPOND PAS", "GAMEBANANA DOES NOT ANSWER"))?;
            // A mod and its picture, unpacked, and some air.
            if free(dir) < (32 * data.len() as u64).min(3 * data.len() as u64 + (1 << 30)) + (16 << 20) { return Err(tr("DISQUE PLEIN: RIEN N'EST INSTALLÉ", "DISK FULL: NOTHING WAS INSTALLED").into()); }
            let mut dressed = false;
            let files = if wanted(&file) { vec![(file, data)] } else {
                let kept = dir.join(format!("{}.tmp", std::process::id()));
                write_whole(&kept, &data).map_err(|e| trf!("ÉCRITURE IMPOSSIBLE: {e}", "CANNOT WRITE: {e}"))?;
                let files = unpacked(&data, &kept);
                drop(data);
                let hd = dress(&kept, &e.name, &packs(dir));
                let _ = fs::remove_file(&kept);
                dressed = hd?;
                files
            };
            let files: Vec<_> = files.into_iter().filter(|(_, d)| patch(d) || game(d)).collect();
            // Otherwise a page of the site, for instance.
            if files.is_empty() && !dressed { return Err(tr("NI MOD NI TEXTURES NES DANS CE TÉLÉCHARGEMENT", "NO NES MOD OR TEXTURES IN THIS DOWNLOAD").into()); }
            let shot = if picture.is_empty() { None } else { get(&picture) };
            for (name, d) in files {
                let name = name.trim_end().rsplit(['/', '\\']).next().unwrap_or("");
                let Some((stem, kind)) = name.rsplit_once('.') else { continue };
                let (title, stem) = (safe(&title), safe(stem));
                let name = if title == stem { title } else { format!("{title} - {stem}") };
                let path = dir.join(e.id()).join(format!("{name}.{}", kind.to_ascii_lowercase()));
                write_whole(&path, &d).map_err(|e| trf!("ÉCRITURE IMPOSSIBLE: {e}", "CANNOT WRITE: {e}"))?;
                let [words, picture] = beside(&path);
                // Only for the eye: the mod is there without them.
                let _ = write_whole(&words, about.trim_start_matches(tr("DÉJÀ INSTALLÉ\n", "ALREADY INSTALLED\n")).as_bytes());
                if let Some(d) = &shot { let _ = write_whole(&picture, d); }
            }
            Ok(local(e, dir))
        }
        Ask::Folder => {
            let to = packs(dir).join(&e.name);
            fs::create_dir_all(&to).and_then(|_| Command::new(if cfg!(windows) { "explorer" } else { "xdg-open" }).arg(&to).spawn()).map_err(|e| trf!("DOSSIER IMPOSSIBLE: {e}", "CANNOT OPEN THE FOLDER: {e}"))?;
            Ok(local(e, dir))
        }
        Ask::Disk => Ok(disk(dir)),
        Ask::Delete(path, all) => { delete(dir, &path)?; Ok(if all { disk(dir) } else { local(e, dir) }) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zip::Place;
    fn sealed(mut p: Vec<u8>, rom: &[u8], out: &[u8]) -> Vec<u8> { p.extend(crc(rom).to_le_bytes()); p.extend(crc(out).to_le_bytes()); p.extend(crc(&p).to_le_bytes()); p }

    #[test]
    fn sizes_in_both_languages() {
        for (english, small, large) in [(false, "2 KO", "1,5 MO"), (true, "2 KB", "1.5 MB")] { crate::lang::set(english); assert_eq!((size(2048).as_str(), size(1_572_864).as_str()), (small, large)); }
    }

    #[test]
    fn patches() {
        assert_eq!(crc(b"123456789"), 0xCBF4_3926);
        // Two bytes, a repetition past the end, then a cut.
        let p = b"PATCH\0\0\x01\0\x02XY\0\0\x05\0\0\0\x04ZEOF";
        assert_eq!(apply(b"abcdef", p).as_deref(), Ok(&b"aXYdeZZZZ"[..]));
        assert_eq!(apply(b"abcdef", &[&p[..], b"\0\0\x03"].concat()).as_deref(), Ok(&b"aXY"[..]));
        assert!(apply(b"abcdef", &p[..p.len() - 1]).is_err() && apply(b"abcdef", b"<html>").is_err() && apply(b"", b"BPS1").is_err());
        // From the game "ab", new "X", from the game at 4 "ef", then "ef" again and again.
        let out = b"abXefefef";
        let p = sealed([b"BPS1", &[0x86, 0x89, 0x80, 0x84, 0x81, b'X', 0x86, 0x88, 0x8F, 0x86][..]].concat(), b"abcdef", out);
        assert_eq!(apply(b"abcdef", &p).as_deref(), Ok(&out[..]));
        assert_eq!(apply(b"abcdeg", &p), Err("CE PATCH EST POUR UNE AUTRE VERSION DU JEU".into()));
        for k in 0..p.len() { let mut bad = p.clone(); bad[k] ^= 1; assert!(apply(b"abcdef", &bad).is_err()); assert!(apply(b"abcdef", &p[..k]).is_err()); }
        // Odd contents under a right sum: refused, without a crash.
        for a in 0..=255 { for b in 0..=255 { let _ = apply(b"abcdef", &sealed(vec![b'B', b'P', b'S', b'1', 0x86, 0x89, 0x80, a, b, 0xFF], b"abcdef", out)); let _ = apply(b"abcdef", &sealed(vec![b'U', b'P', b'S', b'1', 0x86, 0x88, a, b, 0], b"abcdef", out)); } }
        let p = sealed([b"UPS1", &[0x86, 0x88, 0x81, b'b' ^ b'B', 0, 0x83, b'!', 0][..]].concat(), b"abcdef", b"aBcdef!\0");
        assert_eq!(apply(b"abcdef", &p).as_deref(), Ok(&b"aBcdef!\0"[..]));
        assert_eq!(number(&mut &[0x00, 0x80][..]), Some(128));
    }

    #[test]
    fn a_whole_game_or_a_patch() {
        let (rom, mut new) = (vec![0; 0x8000], vec![1u8, 0].repeat(0x4000));
        new[..4].copy_from_slice(b"NES\x1a");
        // Made for the game without its header.
        let ours = [&b"NES\x1a"[..], &[0; 12], b"abcdef"].concat();
        let p = sealed([b"BPS1", &[0x86, 0x86, 0x80, 0x95, b'X', b'Y', b'Z', b'x', b'y', b'z'][..]].concat(), b"abcdef", b"XYZxyz");
        assert_eq!(play(&ours, p).map(|o| o[12..].to_vec()), Ok(b"\0\0\0\0XYZxyz".to_vec()));
        assert_eq!(play(&rom, new.clone()), Ok(new));
        assert_eq!(play(&rom, b"PATCH\0\0\x01\0\x01XEOF".to_vec()).unwrap()[..3], [0, b'X', 0]);
        assert!(play(&rom, b"<html>".repeat(0x2000)).is_err() && !game(&[0; 163]));
        assert!(wanted("a/Jeu.NES") && wanted("b.ips") && !wanted("__MACOSX/._Jeu.nes") && !wanted("lis.txt"));
    }

    #[test]
    fn answers_of_the_site() {
        let root = std::env::temp_dir().join(format!("nes-recomp-mods-{}", std::process::id()));
        let dir = root.join("mods");
        let e = Entry { name: "Sonic The Hedgehog 2 (Europe)".into(), kind: 0, place: Place::File(root.join("x.nes")), patch: None };
        let get = |p: &str| Some(match p {
            p if p.contains("Search") => { assert!(p.contains("=sonic%20hedgehog%202&")); r#"{"_aRecords":[{"_idRow":1,"_sName":"Sonic the Hedgehog 2"},{"_idRow":2,"_sName":"Sonic the Hedgehog 2 (NES)"}]}"# }
            p if p.contains("Mod/Index") => { assert!(p.contains("_nPage=1&") && p.ends_with("=2")); r#"{"_aRecords":[{"_idRow":7,"_sName":"Mon mod","_aPreviewMedia":{"_aImages":[{"_sBaseUrl":"https://images.gamebanana.com/img/ss","_sFile":"a.jpg","_sFile220":"220_a.jpg"}]}}]}"# }
            "/apiv11/Mod/7/ProfilePage" => r#"{"_sText":"Un <b>beau</b> mod<br>&amp; rapide","_nLikeCount":3,"_aSubmitter":{"_sName":"Moi"},"_aPreviewMedia":{"_aImages":[{"_sBaseUrl":"https://images.gamebanana.com/img/ss","_sFile":"a.jpg","_sFile530":"530_a.jpg"}]},
                "_aFiles":[{"_idRow":8,"_sFile":"a.7z","_nFilesize":2000,"_sAvResult":"clean"},{"_idRow":9,"_sFile":"b.zip","_nFilesize":1,"_sAvResult":"clean"},{"_idRow":10,"_sFile":"c.ips","_nFilesize":1,"_sAvResult":"infected"},{"_idRow":11,"_sFile":"d.ips","_nFilesize":1,"_sAvResult":"clean"}]}"#,
            "/apiv11/File/8/RawFileList" => "lis.txt\ndossier/a.NES\n",
            "/apiv11/File/9/RawFileList" => "__MACOSX/._a.nes\nmusique.wav",
            "/dl/11" => "PATCHEOF",
            "/img/ss/530_a.jpg" => "image",
            _ => return None,
        }.as_bytes().to_vec());
        let go = |ask: Ask| answer(&e, &dir, ask, &get);
        let p = go(Ask::Mods).unwrap();
        assert!(p.gallery && p.list.len() == 1 && p.list[0].picture == "/img/ss/220_a.jpg" && p.list[0].pick == Pick::Ask(Ask::Files(7, "Mon mod".into())));
        let p = go(Ask::Files(7, "Mon mod".into())).unwrap();
        assert_eq!((p.picture.as_str(), p.about.as_str()), ("/img/ss/530_a.jpg", "PAR Moi - 0 TÉLÉCHARGEMENTS - 3 J'AIME\n\nUn beau mod\n& rapide"));
        assert_eq!(p.list.iter().map(|i| (i.name.as_str(), i.note.as_str())).collect::<Vec<_>>(), [("INSTALLER a.7z", "2 KO"), ("INSTALLER d.ips", "1 KO")]);
        // Installed with its words and its picture, then seen on the disk, then gone with them.
        let Pick::Ask(install) = p.list[1].pick.clone() else { panic!() };
        let l = go(install).unwrap();
        let path = dir.join(e.id()).join("Mon mod - d.ips");
        assert!(l.list[0].pick == Pick::Play(path.clone()) && l.list[0].about.ends_with("rapide") && l.list[0].picture.ends_with("Mon mod - d.jpg"));
        assert!(go(Ask::Files(7, "Mon mod".into())).unwrap().about.starts_with("DÉJÀ INSTALLÉ"));
        let d = go(Ask::Disk).unwrap();
        assert!(d.list[0].pick == Pick::Delete(path.clone()) && d.list.len() == 2 && d.title.contains("MODS 1 KO") && !d.title.contains("LIBRE 0 KO"));
        for bad in [root.clone(), dir.clone(), root.join("x.nes"), dir.join("a/b/c.ips")] { assert!(go(Ask::Delete(bad, true)).is_err()); }
        assert_eq!(go(Ask::Delete(path.clone(), true)).unwrap().list.len(), 1);
        assert!(!path.exists() && inside(&dir).is_empty());
        assert!(answer(&e, &dir, Ask::Install { id: 8, file: "a.ips".into(), title: "m".into(), picture: String::new(), about: String::new() }, &|_| Some(b"<html>".to_vec())).is_err());
        let _ = fs::remove_dir_all(&root);
        // Without a page of this console, one that names none; never one of another.
        let page = |n: &str| (n.to_string(), n.len() as u32, String::new());
        assert_eq!(about(&[page("Alex Kidd"), page("Alex Kidd 2")], &words("Alex Kidd (USA)")), [9]);
        assert!(about(&[page("Sonic (Game Gear)")], &words("Sonic (USA)")).is_empty());
        assert_eq!(safe("../..\\C:\\Windows?*"), "CWindows");
        assert_eq!([500, 3 << 20, 5 << 30].map(size), ["1 KO", "3,0 MO", "5,0 GO"]);
        assert_eq!(plain("<p>A&nbsp;&#233;</p><script>x</p>😀 & <"), "A é\nx\n&");
    }

    #[test]
    fn a_pack_joins_its_game() {
        let root = std::env::temp_dir().join(format!("nes-recomp-hd-{}", std::process::id()));
        let (from, dir) = (root.join("mod/Sous dossier"), root.join("mods"));
        let e = Entry { name: "Jeu (USA)".into(), kind: 0, place: Place::File(root.join("x.nes")), patch: None };
        let to = packs(&dir).join(&e.name);
        fs::create_dir_all(from.join("img")).unwrap();
        fs::write(from.join("img/a.png"), b"x").unwrap();
        assert_eq!(settle(&root.join("mod"), &to), Ok(false));
        for again in [false, true] {
            fs::write(from.join("HiRes.txt"), b"<ver>103").unwrap();
            assert_eq!(settle(&root.join("mod"), &to).is_err(), again);
        }
        assert!(to.join("hires.txt").exists() && to.join("img/a.png").exists());
        // Seen with the game and on the disk, then gone.
        let none = |_: &str| None;
        assert!(local(&e, &dir).list[0].pick == Pick::Delete(to.clone()) && disk(&dir).list[0].name == "Jeu (USA)");
        for bad in [packs(&dir), to.join("img"), packs(&dir).join("..")] { assert!(answer(&e, &dir, Ask::Delete(bad, true), &none).is_err()); }
        assert!(answer(&e, &dir, Ask::Delete(to.clone(), true), &none).is_ok() && !to.exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_page_cut_short() {
        let j = Json::read(&closed(r#"{"a": [1, {"b": "x, \"]", "c": {}}, 2], "d": [{"e": 3, "f": "lo"#)).unwrap();
        assert!(j.at("a").list()[1].at("b").text() == "x, \"]" && j.at("a").list().len() == 3 && j.at("d").list()[0].at("e").num() == 3);
        assert!(Json::read(&closed("<html>")).is_none() && Json::read(&closed("")).is_none());
    }
    /// Reads the real site: `cargo test --release -- --ignored`.
    #[test]
    #[ignore]
    fn the_real_site() {
        let dir = std::env::temp_dir().join(format!("nes-recomp-site-{}", std::process::id())).join("mods");
        let e = Entry { name: "Super Mario Bros. (World)".into(), kind: 0, place: Place::File("x.nes".into()), patch: None };
        let mut kinds = vec![];
        for m in answer(&e, &dir, Ask::Mods, &crate::web::mods).unwrap().list {
            let Pick::Ask(files) = m.pick else { panic!() };
            // What the site said, if it cannot be understood.
            let said = std::cell::RefCell::new(String::new());
            let get = |p: &str| { let d = crate::web::mods(p); *said.borrow_mut() = format!("{p}: {:?}", d.as_ref().map(|d| (d.len(), String::from_utf8_lossy(&d[d.len().saturating_sub(5000)..]).into_owned()))); d };
            let p = answer(&e, &dir, files, &get).unwrap_or_else(|why| panic!("{why}: {}", said.borrow()));
            println!("{} | {} | {}", p.title, p.list[0].name, p.about.replace('\n', " / ").chars().take(90).collect::<String>());
            let kind = p.list[0].name.rsplit('.').next().unwrap_or("").to_string();
            // One of each kind is enough to know that it opens.
            if kinds.contains(&kind) || !p.list[0].name.starts_with("INSTALLER") { continue; }
            let Pick::Ask(install) = p.list[0].pick.clone() else { panic!() };
            println!("  -> {:?}", answer(&e, &dir, install, &crate::web::mods).map(|l| l.list.iter().map(|i| format!("{} {}", i.name, i.note)).collect::<Vec<_>>()));
            kinds.push(kind);
        }
        let _ = fs::remove_dir_all(dir.parent().unwrap());
    }
}
