//! Texture packs from GameBanana.
//! Everything read here comes from strangers: anything odd gives an error, never a crash, and nothing is ever run.
use crate::image::{decode, Picture};
use std::{fs, path::{Path, PathBuf}, process::Command};

/// Just enough JSON for the answers of the site.
#[derive(Debug, PartialEq)]
pub enum Json { Other, Num(f64), Str(String), List(Vec<Json>), Map(Vec<(String, Json)>) }
impl Json {
    pub fn read(t: &str) -> Option<Json> { let mut at = t.trim_start(); let v = Json::value(&mut at, 0)?; at.trim_start().is_empty().then_some(v) }
    fn value(t: &mut &str, deep: u32) -> Option<Json> {
        if deep > 64 { return None; }
        let eat = |t: &mut &str, c: char| { *t = t.trim_start(); match t.strip_prefix(c) { Some(r) => { *t = r; true } None => false } };
        if eat(t, '"') { return Some(Json::Str(Json::text(t)?)); }
        if eat(t, '[') {
            let mut l = vec![];
            if eat(t, ']') { return Some(Json::List(l)); }
            loop { l.push(Json::value(t, deep + 1)?); if eat(t, ']') { return Some(Json::List(l)); } if !eat(t, ',') { return None; } }
        }
        if eat(t, '{') {
            let mut m = vec![];
            if eat(t, '}') { return Some(Json::Map(m)); }
            loop {
                if !eat(t, '"') { return None; }
                let k = Json::text(t)?;
                if !eat(t, ':') { return None; }
                m.push((k, Json::value(t, deep + 1)?));
                if eat(t, '}') { return Some(Json::Map(m)); }
                if !eat(t, ',') { return None; }
            }
        }
        let end = t.find(|c: char| !c.is_ascii_alphanumeric() && !"+-.".contains(c)).unwrap_or(t.len());
        let (word, rest) = t.split_at(end);
        *t = rest;
        match word { "true" | "false" | "null" => Some(Json::Other), _ => word.parse().ok().map(Json::Num) }
    }
    /// After the opening quote.
    fn text(t: &mut &str) -> Option<String> {
        let mut units: Vec<u16> = vec![];
        let mut c = t.chars();
        loop {
            let v = match c.next()? {
                '"' => break,
                '\\' => match c.next()? {
                    'n' => '\n', 't' => '\t', 'r' => '\r', 'b' | 'f' => ' ',
                    'u' => { let h = c.as_str().get(..4)?; units.push(u16::from_str_radix(h, 16).ok()?); c = c.as_str()[4..].chars(); continue }
                    v => v,
                },
                v => v,
            };
            units.extend(v.encode_utf16(&mut [0; 2]).iter());
        }
        *t = c.as_str();
        Some(String::from_utf16_lossy(&units))
    }
    fn get(&self, k: &str) -> &Json { match self { Json::Map(m) => m.iter().find(|e| e.0 == k).map_or(&Json::Other, |e| &e.1), _ => &Json::Other } }
    fn list(&self) -> &[Json] { match self { Json::List(l) => l, _ => &[] } }
    fn str(&self) -> &str { match self { Json::Str(s) => s, _ => "" } }
    fn num(&self) -> Option<u64> { match self { Json::Num(n) if *n >= 0.0 => Some(*n as u64), _ => None } }
}

/// "Legend of Zelda, The (USA)" and "The Legend of Zelda" are the same game.
fn plain(title: &str) -> String {
    words(title).filter(|w| !matches!(w.as_str(), "the" | "and")).collect()
}
fn words(title: &str) -> impl Iterator<Item = String> + '_ {
    let end = title.find(" (").or(title.find(" [")).unwrap_or(title.len());
    title[..end].split(|c: char| !c.is_alphanumeric() && c != '\'').map(|w| w.replace('\'', "").to_lowercase()).filter(|w| !w.is_empty())
}

#[derive(PartialEq, Debug)]
/// `Picture`: one of those of a page. `Remove`: the pack of the game with this name.
pub enum Ask { Mods, Page(u64), Picture(String), Install(u64), Disk, Remove(String) }
/// Names and numbers to choose from, what was asked, or how much was installed.
pub enum Found { Mods(Vec<(String, u64)>), Page(Box<Page>), Picture(String, Option<Picture>), Done(u64), Disk(Disk) }
/// What a mod says of itself. `files`: the packs, with their size; `installed`: what the game has already.
#[derive(Default)]
pub struct Page { pub name: String, pub author: String, pub text: String, pub count: u64, pub pictures: Vec<String>, pub files: Vec<(String, u64, u64)>, pub installed: u64, pub free: Option<u64> }
/// Packs installed, the largest first, and the room left.
#[derive(Default)]
pub struct Disk { pub packs: Vec<(String, u64)>, pub free: Option<u64> }

pub fn size(n: u64) -> String {
    match n { 0 => "0 KO".into(), 1..0x10_0000 => format!("{} KO", n.div_ceil(1024)), 0x10_0000..0x4000_0000 => format!("{},{} MO", n >> 20, (n >> 10 & 1023) * 10 / 1024), _ => format!("{},{} GO", n >> 30, (n >> 20 & 1023) * 10 / 1024) }
}
/// Room left on the disk of a folder.
fn free(dir: &Path) -> Option<u64> {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" { fn GetDiskFreeSpaceExW(dir: *const u16, mine: *mut u64, all: *mut u64, left: *mut u64) -> i32; }
        // The folder itself may not exist yet.
        let dir = dir.ancestors().find(|d| d.is_dir())?;
        let name: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(dir.as_os_str()).chain([0]).collect();
        let mut n = 0;
        (unsafe { GetDiskFreeSpaceExW(name.as_ptr(), &mut n, std::ptr::null_mut(), std::ptr::null_mut()) } != 0).then_some(n)
    }
    #[cfg(not(windows))]
    { let _ = dir; None }
}
fn weight(dir: &Path) -> u64 {
    let mut all = vec![];
    files(dir, 0, &mut all);
    all.iter().filter_map(|f| fs::metadata(f).ok()).map(|m| m.len()).sum()
}
fn disk(textures: &Path) -> Disk {
    let mut packs: Vec<_> = fs::read_dir(textures).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), weight(&e.path()))).filter(|p| p.1 > 0).collect();
    packs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    Disk { packs, free: free(textures) }
}
/// Only a folder that is there, by its own name: nothing that leads elsewhere.
fn remove(name: &str, textures: &Path) -> Result<(), String> {
    let e = fs::read_dir(textures).into_iter().flatten().flatten().find(|e| e.file_name().to_string_lossy() == name && e.file_type().is_ok_and(|t| t.is_dir())).ok_or("CE MOD N'EST PLUS LA")?;
    fs::remove_dir_all(e.path()).map_err(|e| format!("SUPPRESSION IMPOSSIBLE: {e}"))
}

/// Text of a page of the site: a line where it had one, no tag.
fn bare(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(k) = rest.find(['<', '&']) {
        out += &rest[..k];
        let tag = rest.as_bytes()[k] == b'<';
        rest = &rest[k + 1..];
        // An "&" alone is one.
        let Some(end) = rest.find(if tag { '>' } else { ';' }).filter(|&e| tag || e < 9) else { if tag { rest = ""; } else { out.push('&'); } continue };
        let what = rest[..end].to_ascii_lowercase();
        rest = &rest[end + 1..];
        if tag {
            let name = what.trim_start_matches('/').split([' ', '/']).next().unwrap_or("");
            if matches!(name, "br" | "p" | "div" | "li" | "ul" | "ol" | "tr" | "h1" | "h2" | "h3" | "h4") && !out.ends_with('\n') { out.push('\n'); }
            if what == "li" || what.starts_with("li ") { out += "- "; }
            continue;
        }
        let code = what.strip_prefix('#').and_then(|n| n.strip_prefix('x').map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())).and_then(char::from_u32);
        out.push(match what.as_str() { "lt" => '<', "gt" => '>', "quot" => '"', "nbsp" => ' ', "amp" => '&', "apos" | "rsquo" => '\'',
            // &eacute; and the like: the font has no accents.
            w if ["acute", "grave", "circ", "uml", "cedil", "tilde"].iter().any(|a| w.strip_suffix(a).is_some_and(|l| l.len() == 1)) => w.as_bytes()[0] as char,
            _ => code.unwrap_or(' ') });
    }
    (out + rest).trim().into()
}
/// What the site says of a mod, without its files.
pub fn sheet(j: &Json) -> Page {
    Page { name: j.get("_sName").str().into(), author: j.get("_aSubmitter").get("_sName").str().into(), text: bare(j.get("_sText").str()), count: j.get("_nDownloadCount").num().unwrap_or(0), pictures: pictures(j), ..Page::default() }
}
/// Where the pictures of a page are: on the server of the site and nowhere else.
fn pictures(j: &Json) -> Vec<String> {
    j.get("_aPreviewMedia").get("_aImages").list().iter().filter_map(|p| {
        let file = ["_sFile530", "_sFile800", "_sFile"].iter().map(|k| p.get(k).str()).find(|f| !f.is_empty())?;
        let url = format!("{}/{file}", p.get("_sBaseUrl").str());
        (url.starts_with("https://images.gamebanana.com/") && url[8..].bytes().all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b))).then_some(url)
    }).collect()
}

fn tool(name: &str) -> Command {
    // Those of Windows, not others that would come first in the path.
    let mut c = match std::env::var_os("SystemRoot") { Some(r) => Command::new(Path::new(&r).join("System32").join(name)), None => Command::new(name) };
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no console window
    c.stdin(std::process::Stdio::null());
    c
}
/// At most `max` bytes, always from gamebanana.com: `url` is made here or checked by `pictures`.
fn fetch(url: &str, max: u32) -> Result<Vec<u8>, String> {
    let r = tool("curl").args(["-sS", "-g", "-L", "--fail", "--proto", "=https", "--proto-redir", "=https", "--max-time", "120", "-A", "nes-recomp", "--max-filesize", &max.to_string(), url]).output().map_err(|_| "CURL MANQUE: IL FAUT WINDOWS 10 OU PLUS RECENT")?;
    if r.status.success() { Ok(r.stdout) } else { Err(format!("GAMEBANANA NE REPOND PAS ({})", String::from_utf8_lossy(&r.stderr).trim())) }
}
fn api(path: &str) -> Result<Json, String> {
    std::str::from_utf8(&fetch(&format!("https://gamebanana.com/apiv11/{path}"), 20_000_000)?).ok().and_then(Json::read).ok_or("REPONSE ILLISIBLE DE GAMEBANANA".into())
}
fn records(j: &Json) -> Vec<(String, u64)> { j.get("_aRecords").list().iter().filter_map(|r| Some((r.get("_sName").str().to_string(), r.get("_idRow").num()?))).collect() }

/// Runs away from the window: every step may take a while. `textures` receives the packs.
pub fn answer(rom: &Path, ask: Ask, textures: &Path) -> Result<Found, String> {
    let title = rom.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    match ask {
        Ask::Mods => {
            let query: Vec<String> = words(&title).map(|w| w.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()).collect();
            let games = api(&format!("Util/Search/Results?_sModelName=Game&_sOrder=best_match&_sSearchString={}&_nPage=1&_nPerpage=50", query.join("%20")))?;
            let mut list = vec![];
            // shortcut: the 50 latest mods of a game, ask for the next pages if one ever has more.
            for (_, id) in records(&games).iter().filter(|g| plain(&g.0) == plain(&title)).take(4) {
                list.extend(records(&api(&format!("Mod/Index?_nPerpage=50&_nPage=1&_aFilters[Generic_Game]={id}"))?));
            }
            // Those that say what they are come first.
            list.sort_by_key(|m| !words(&m.0.replace(['[', '('], "")).any(|w| matches!(w.as_str(), "hd" | "mesen" | "texture" | "textures")));
            if list.is_empty() { Err("AUCUN MOD DE CE JEU SUR GAMEBANANA".into()) } else { Ok(Found::Mods(list)) }
        }
        Ask::Page(id) => {
            let page = api(&format!("Mod/{id}/ProfilePage"))?;
            // Only what the antivirus of the site found clean, and holds a pack: its contents are known before downloading it.
            let pack = |id| fetch(&format!("https://gamebanana.com/apiv11/File/{id}/RawFileList"), 20_000_000).is_ok_and(|l| String::from_utf8_lossy(&l).lines().any(|l| l.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case("hires.txt"))));
            let files: Vec<_> = page.get("_aFiles").list().iter().filter(|f| f.get("_sAvResult").str() == "clean").filter_map(|f| {
                Some((f.get("_sFile").str().to_string(), f.get("_idRow").num()?, f.get("_nFilesize").num()?))
            }).filter(|f| pack(f.1)).collect();
            Ok(Found::Page(Box::new(Page { files, installed: weight(&textures.join(&title)), free: free(textures), ..sheet(&page) })))
        }
        Ask::Picture(url) => { let p = fetch(&url, 10_000_000).ok().and_then(|d| decode(&d)); Ok(Found::Picture(url, p)) }
        Ask::Disk => Ok(Found::Disk(disk(textures))),
        Ask::Remove(name) => remove(&name, textures).map(|_| Found::Disk(disk(textures))),
        Ask::Install(id) => {
            let dir = std::env::temp_dir().join(format!("nes-recomp-mod-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            let done = (|| {
                let bad = |e: std::io::Error| format!("ECRITURE IMPOSSIBLE: {e}");
                let (data, inside) = (fetch(&format!("https://gamebanana.com/dl/{id}"), 200_000_000)?, dir.join("contenu"));
                fs::create_dir_all(&inside).map_err(bad)?;
                fs::write(dir.join("archive"), data).map_err(bad)?;
                // It refuses by itself the names that lead out of the folder.
                let ok = tool("tar").arg("-xf").arg(dir.join("archive")).arg("-C").arg(&inside).output().is_ok_and(|r| r.status.success());
                if !ok { return Err("ARCHIVE ILLISIBLE (7Z ET RAR DEMANDENT WINDOWS 11)".into()); }
                let need = weight(&inside);
                if free(textures).is_some_and(|f| f < need + (100 << 20)) { return Err(format!("PAS ASSEZ DE PLACE: IL FAUT {}", size(need + (100 << 20)))); }
                install(&title, &inside, textures).map(|_| need)
            })();
            let _ = fs::remove_dir_all(&dir);
            done.map(Found::Done)
        }
    }
}

/// Every file below a folder; links are not followed.
fn files(dir: &Path, deep: u32, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        match e.file_type() { Ok(t) if t.is_dir() && deep < 12 => files(&e.path(), deep + 1, out), Ok(t) if t.is_file() => out.push(e.path()), _ => {} }
    }
}

/// Puts the pack where its game looks for it. One already there is never replaced.
fn install(title: &str, from: &Path, textures: &Path) -> Result<(), String> {
    let mut all = vec![];
    files(from, 0, &mut all);
    let list = all.iter().find(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("hires.txt"))).ok_or("PAS DE TEXTURES HD DANS CE MOD")?;
    let to = textures.join(title);
    if to.join("hires.txt").exists() { return Err("CE JEU A DEJA DES TEXTURES HD: ENLEVEZ-LES D'ABORD (MODS ET DISQUE)".into()); }
    let top = list.parent().unwrap_or(from);
    let fresh = !to.exists();
    let copy = || { for f in all.iter().filter(|f| *f != list).chain([list]) { // the list last: without it, the pack does not exist
        let Ok(end) = f.strip_prefix(top) else { continue };
        let end = to.join(if f == list { Path::new("hires.txt") } else { end });
        fs::create_dir_all(end.parent().unwrap_or(&to)).and_then(|_| fs::copy(f, end)).map_err(|e| format!("ECRITURE IMPOSSIBLE: {e}"))?;
    } Ok(()) };
    // Half a pack only takes room; what was there before is not ours to remove.
    copy().inspect_err(|_: &String| if fresh { let _ = fs::remove_dir_all(&to); })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_of_the_site() {
        let j = Json::read(r#" {"_aRecords":[{"_idRow":6263,"_sName":"Super \u00c9 \"X\"","a":[],"b":{},"c":null,"d":-1.5e3}, {"_sName":"sans numero"}]} "#).unwrap();
        assert_eq!(records(&j), [("Super É \"X\"".to_string(), 6263)]);
        for bad in ["", "{", "[1,", "{\"a\"}", "\"\\u12", "[1] 2", &"[".repeat(1000)] { assert_eq!(Json::read(bad), None); }
        assert_eq!(plain("Legend of Zelda, The (USA) (Rev 1)"), plain("The Legend of Zelda"));
        assert_eq!(plain("Super Mario Bros. (World)"), plain("Super Mario Bros"));
        assert_ne!(plain("Super Mario Bros. 2 (USA)"), plain("Super Mario Bros"));
    }

    #[test]
    fn a_page_becomes_text() {
        assert_eq!(bare("<p>Un &amp; deux&nbsp;!<br />Trois &#39;4&#x27;</p><ul><li>a</li><li class=\"x\">b < c"), "Un & deux !\nTrois '4'\n- a\n- b");
        assert_eq!((bare("AT&T"), bare("a & b; c"), bare("<"), bare("d&eacute;cor")), ("AT&T".into(), "a   c".into(), String::new(), "decor".into()));
        let j = |base: &str, file: &str| pictures(&Json::read(&format!(r#"{{"_aPreviewMedia":{{"_aImages":[{{"_sBaseUrl":"{base}","_sFile":"{file}"}}]}}}}"#)).unwrap());
        assert_eq!(j("https://images.gamebanana.com/img", "a-1_b.jpg"), ["https://images.gamebanana.com/img/a-1_b.jpg"]);
        for (b, f) in [("https://ailleurs.com", "a.jpg"), ("http://images.gamebanana.com", "a.jpg"), ("https://images.gamebanana.com", "a.jpg -o x"), ("https://images.gamebanana.com.x.fr", "a")] { assert!(j(b, f).is_empty()); }
        assert_eq!([0, 1, 1536, 1 << 20, 5 << 29].map(size), ["0 KO", "1 KO", "2 KO", "1,0 MO", "2,5 GO"]);
    }

    #[test]
    #[cfg_attr(target_arch = "wasm32", ignore)] // needs what the sandbox lacks
    fn a_pack_joins_its_game() {
        let dir = std::env::temp_dir().join(format!("nes-recomp-test-{}", std::process::id()));
        let (from, textures) = (dir.join("mod/Sous dossier"), dir.join("textures"));
        fs::create_dir_all(from.join("img")).unwrap();
        fs::write(from.join("img/a.png"), b"x").unwrap();
        let go = || install("Jeu (USA)", &dir.join("mod"), &textures);
        assert!(go().is_err());
        fs::write(from.join("HiRes.txt"), b"<ver>103").unwrap();
        assert_eq!(go(), Ok(()));
        assert!(textures.join("Jeu (USA)/hires.txt").exists() && textures.join("Jeu (USA)/img/a.png").exists());
        assert!(go().unwrap_err().contains("DEJA"));
        fs::create_dir_all(textures.join("Vide")).unwrap();
        assert_eq!(disk(&textures).packs, [("Jeu (USA)".to_string(), 9)]);
        for elsewhere in ["..", "", ".", "../mod", "Jeu (USA)/img"] { assert!(remove(elsewhere, &textures).is_err()); }
        assert!(from.join("HiRes.txt").exists() && remove("Jeu (USA)", &textures).is_ok() && !textures.join("Jeu (USA)").exists());
        #[cfg(windows)]
        assert!(free(&textures.join("pas/encore")).unwrap() > 0);
        fs::remove_dir_all(&dir).unwrap();
    }
}
