//! What the player can do and change, as lines of the menu: over a game with F1, and in the launcher.
use crate::{cheats::{self, Cheat}, filter::{forces, names, palettes}, lang::{self, tr, trf}, menu::{Act, Clock, Info, Is, Keys, Menu, Page, Prize, Row, Shot}, ra::Book,
    ui::{ahead, buttons, key_name, pad_name, speeds, Config, Hd, Input, Pictures, Slots, DEAD, DEFAULT_KEYS, DEFAULT_KEYS_2, DEFAULT_PAD, FAST}};

/// A setting.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Set { Full, Volume, Filter, Force, Exact, Beam, Stereo, Tunes, Quick, Loud(usize), Dead, Resume, Palette, Textures, Sync, Border, Speed, Ahead, Fast, Rest, Covers, Language, Reset, Own }
impl Set {
    fn name(self) -> &'static str {
        match self {
            Set::Full => tr("Plein écran", "Full screen"), Set::Volume => "Volume", Set::Filter => tr("Filtre", "Filter"), Set::Palette => tr("Couleurs", "Colors"),
            Set::Textures => tr("Textures HD", "HD textures"), Set::Sync => tr("Image calée sur l'écran", "Sync to the screen"), Set::Border => tr("Cadre pistolet", "Light gun border"), Set::Speed => tr("Ralentissements", "Slowdowns"),
            Set::Force => tr("Force du lissage", "Smoothing strength"), Set::Exact => tr("Pixels tous identiques", "Equal pixels"), Set::Beam => tr("Mouvement net (120 Hz et +)", "Clear motion (120 Hz+)"),
            Set::Tunes => tr("Musique des packs HD", "Music of HD packs"),
            Set::Stereo => tr("Stéréo légère", "Light stereo"), Set::Quick => tr("Son sans retard", "Short sound delay"), Set::Dead => tr("Zone morte du stick", "Stick dead zone"), Set::Resume => tr("Reprendre où j'ai quitté", "Resume where I left"),
            Set::Loud(k) => [tr("Voix 1 (carré)", "Voice 1 (pulse)"), tr("Voix 2 (carré)", "Voice 2 (pulse)"), tr("Basse (triangle)", "Bass (triangle)"), tr("Bruits", "Noise"), tr("Échantillons", "Samples"), tr("Puce de la cartouche", "Cartridge chip")][k],
            Set::Ahead => tr("Réponse des boutons", "Button response"), Set::Fast => tr("Avance rapide", "Fast forward"), Set::Rest => tr("Pause hors fenêtre", "Pause in background"), Set::Covers => tr("Jaquettes (Internet)", "Covers (Internet)"),
            Set::Language => "Langue / Language", Set::Reset => tr("Réglages d'origine", "Default settings"), Set::Own => tr("Réglages à part pour ce jeu", "Own settings for this game"),
        }
    }
    /// What it does.
    fn about(self, c: &Config) -> &'static str {
        match self {
            Set::Full => tr("Un jeu s'ouvre toujours en plein écran. F11 change aussi.", "A game always opens in full screen. F11 changes it too."),
            Set::Volume => tr("Son du jeu et des menus.", "Sound of the game and of the menus."),
            // The menu is mixed by the processor, which has only the flat television.
            Set::Filter if c.filter == crate::filter::CURVED => tr("L'aspect de l'image. L'arrondi et le halo se voient en revenant au jeu.", "How the picture looks. The curve and the glow show once back in the game."),
            Set::Filter => tr("L'aspect de l'image. Le jeu à droite montre le résultat.", "How the picture looks. The game on the right shows the result."),
            Set::Force => tr("Ne sert qu'avec le filtre lissé. Moins fort, les petites lettres restent plus lisibles.", "Only for the smooth filter. When lighter, small letters stay easier to read."),
            Set::Exact => tr("Chaque pixel du jeu a la même taille. L'image peut être plus petite.", "Every pixel of the game has the same size. The picture may be smaller."),
            Set::Palette => tr("palette.pal utilise le fichier de ce nom placé à côté des réglages.", "palette.pal uses the file of that name beside the settings."),
            Set::Textures => tr("Affiche le pack de textures installé pour ce jeu.", "Shows the texture pack installed for this game."),
            Set::Sync => tr("Mouvements réguliers, sans image coupée en deux.", "Even motion, without torn pictures."),
            Set::Beam => tr("Imite le balayage d'une télé : moins de flou, image plus sombre. Écran réglé sur 120 Hz au moins.", "Imitates the beam of a television: less blur, darker picture. Screen set to 120 Hz at least."),
            Set::Border => tr("Cadre blanc autour de l'image, demandé par certains pistolets USB comme le Sinden.", "White border around the picture, needed by some USB light guns such as the Sinden."),
            Set::Tunes => tr("Joue les musiques et les bruitages des packs qui en ont.", "Plays the music and the sound effects of the packs that have some."),
            Set::Stereo => tr("Écarte un peu les voix à gauche et à droite. La console n'avait qu'un son mono.", "Moves the voices a little to the left and the right. The console was mono."),
            Set::Quick => tr("Le son suit l'action de plus près. À couper s'il craque.", "The sound follows the action more closely. Turn it off if it crackles."),
            Set::Loud(5) => tr("Voix ajoutées par la puce de certaines cartouches.", "Voices added by the chip of some cartridges."),
            Set::Loud(_) => tr("Volume de cette voix de la console.", "Volume of this voice of the console."),
            Set::Resume => tr("Garde la partie quand vous quittez, et propose de la reprendre.", "Keeps the game when you leave, and offers to continue it."),
            Set::Speed => tr("Aide la console quand trop de choses bougent. Peut gêner quelques jeux.", "Helps the console when too much moves. May upset a few games."),
            Set::Ahead => tr("Montre plus tôt l'effet des boutons. Demande un PC plus rapide.", "Shows the effect of the buttons earlier. Needs a faster PC."),
            Set::Fast => tr("Vitesse quand on tient Tab ou la gâchette droite.", "Speed while Tab or the right trigger is held."),
            Set::Rest => tr("Le jeu s'arrête quand vous passez à une autre fenêtre.", "The game stops when you go to another window."),
            Set::Dead => tr("Augmentez si le personnage avance tout seul.", "Raise it if the character moves by itself."),
            Set::Covers => tr("Cherche les jaquettes sur Internet d'après le nom du jeu.", "Looks for covers on the Internet by the name of the game."),
            Set::Language => tr("Langue des menus.", "Language of the menus."),
            Set::Reset => tr("Remet tout comme au départ, sauf les touches, le dossier et le compte.", "Puts everything back, except the keys, the folder and the account."),
            Set::Own => tr("Les réglages d'image, de son et de vitesse ne valent plus que pour ce jeu.", "The picture, sound and speed settings are for this game only."),
        }
    }
    fn switch(self, c: &mut Config) -> Option<&mut bool> {
        Some(match self { Set::Full => &mut c.full, Set::Textures => &mut c.textures, Set::Exact => &mut c.exact, Set::Beam => &mut c.beam, Set::Stereo => &mut c.stereo, Set::Tunes => &mut c.tunes, Set::Quick => &mut c.quick, Set::Resume => &mut c.resume, Set::Sync => &mut c.sync, Set::Border => &mut c.border, Set::Rest => &mut c.rest, Set::Covers => &mut c.covers, Set::Own => c.own.as_mut()?, _ => return None })
    }
    /// Where a choice is kept, and what it can be.
    fn choice(self, c: &mut Config) -> Option<(&mut u8, Vec<String>)> {
        let words = |l: &[&str]| l.iter().map(|w| w.to_string()).collect();
        Some(match self {
            Set::Filter => (&mut c.filter, words(&names())), Set::Force => (&mut c.force, words(&forces().map(|f| f.0))), Set::Palette => (&mut c.palette, words(&palettes())), Set::Speed => (&mut c.speed, words(&speeds().map(|s| s.0))),
            Set::Ahead => (&mut c.ahead, words(&ahead())), Set::Fast => (&mut c.fast, FAST.map(|n| format!("×{n}")).into()), Set::Dead => (&mut c.dead, DEAD.map(|n| format!("{n} %")).into()), _ => return None,
        })
    }
    fn is(self, c: &Config) -> Is {
        // Nothing to turn on without a pack.
        if self == Set::Textures { match c.pack { Hd::None => return Is::Choice(tr("Aucun pack", "No pack").into(), false), Hd::Bad => return Is::Choice(tr("Pack illisible", "Unreadable pack").into(), true), _ => {} } }
        let (mut c, mut usual) = (c.clone(), Config::default());
        if let Some(&mut on) = self.switch(&mut c) { return Is::Switch(on); }
        if let (Some((&mut at, words)), Some((&mut first, _))) = (self.choice(&mut c), self.choice(&mut usual)) { return Is::Choice(words[at as usize].clone(), at != first); }
        match self { Set::Volume => Is::Level(c.volume), Set::Loud(k) => Is::Level(c.loud[k]), Set::Language => Is::Choice(tr("Français", "English").into(), false), _ => Is::Button(String::new()) }
    }
    fn change(self, c: &mut Config, back: bool) {
        if let Some(on) = self.switch(c) { *on = !*on; }
        else if let Some((at, words)) = self.choice(c) { let n = words.len(); *at = ((*at as usize + if back { n - 1 } else { 1 }) % n) as u8; }
        else if self == Set::Language { c.english = !c.english; lang::set(c.english); }
        // Neither the folder, nor the keys, nor the account.
        else if self == Set::Reset { let d = Config::default(); c.apply(&d.look()); (c.volume, c.sync, c.border, c.fast, c.rest, c.quick, c.dead, c.resume) = (d.volume, d.sync, d.border, d.fast, d.rest, d.quick, d.dead, d.resume); }
    }
}

/// What a line of the menu does.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Line { Words, Set(Set), Looks, Button(usize), /** The button that fires again and again for A, or B. */ Auto(usize), Keys, Folder, Cheat(usize), Code, Name, Add, User, Pass, Connect, Leave }
/// Filters of the three pictures.
const LOOKS: [u8; 3] = [0, 1, 2];
/// The other keys, on the keyboard and on the pad.
fn help() -> [[&'static str; 3]; 12] {
    [[tr("Menu", "Menu"), tr("F1 ou Échap", "F1 or Esc"), "Select + Start"], [tr("Plein écran", "Full screen"), "F11", ""], [tr("Sauver l'état", "Save state"), "F5", ""], [tr("Charger l'état", "Load state"), "F7", ""], [tr("Changer de place", "Next slot"), "F6", ""], [tr("Photo de l'écran", "Screenshot"), "F12", ""],
    [tr("Avance rapide", "Fast forward"), tr("Tenir Tab", "Hold Tab"), tr("Gâchette droite", "Right trigger")], [tr("Revenir en arrière", "Rewind"), tr("Tenir Retour", "Hold Backspace"), tr("Gâchette gauche", "Left trigger")],
    [tr("Ralenti", "Slow motion"), "F8", ""], [tr("Image par image", "Frame by frame"), "F9", ""], [tr("Pistolet, tirer", "Gun, shoot"), tr("Clic gauche", "Left click"), ""], [tr("Pistolet hors écran", "Gun off screen"), tr("Clic droit", "Right click"), ""]]
}

/// The menu and what is being typed in it.
pub struct Board {
    menu: Menu,
    /// The key of this button, for a player or for the pads, is about to be pressed: from 8, those that repeat.
    waiting: Option<(usize, usize)>,
    /// Name and password of the account; a code and its name.
    user: String, pass: String, code: String, name: String, wrong: bool,
}
/// What the launcher has to do.
#[derive(PartialEq, Debug)]
pub enum Wish { Nothing, Close, Folder }
impl Board {
    fn new(pages: &[Page], game: bool, c: &Config, pad: bool) -> Board { Board { menu: Menu::new(pages, game, pad), waiting: None, user: c.user.clone(), pass: String::new(), code: String::new(), name: String::new(), wrong: false } }
    /// The settings of the launcher.
    pub fn launcher(c: &Config, pad: bool) -> Board { Board::new(&[Page::Resume, Page::General, Page::Picture, Page::Smooth, Page::Sound, Page::Controls, Page::Success], false, c, pad) }

    /// The lines of the page.
    fn lines(&self, c: &Config, l: &[Cheat]) -> Vec<(Line, Row)> {
        let set = |s: Set| (Line::Set(s), Row::new(s.name(), s.is(c), s.about(c)));
        let title = |t: &str| (Line::Words, Row::new(t, Is::Title, ""));
        let texts = |l: &[&str]| l.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        use Set::*;
        match self.menu.page() {
            Page::Picture => {
                let cards = [[tr("Pixels nets", "Sharp pixels"), tr("Comme les données", "As the data"), tr("du jeu", "of the game")], [tr("Lissé", "Smooth"), tr("Contours arrondis", "Rounded edges"), "xBR"], [tr("Télé", "Television"), tr("Lignes et halo", "Lines and glow"), tr("d'un tube", "of a tube")]];
                let mut l = vec![(Line::Looks, Row::new("", Is::Cards(cards.map(|c| c.map(String::from)), LOOKS.iter().position(|&f| f == c.filter)), Filter.about(c)))];
                l.extend([Filter, Force, Full, Exact, Palette, Textures, Beam, Border].map(set));
                if c.own.is_some() { l.extend([Own, Reset, Language].map(set)); }
                l
            }
            Page::Smooth => [Sync, Ahead, Speed, Fast, Rest, Resume].map(set).into(),
            Page::Sound => [Volume, Quick, Stereo, Tunes].map(set).into_iter().chain([title(tr("Voix de la console", "Voices of the console"))]).chain((0..6).map(|k| set(Loud(k)))).collect(),
            Page::Controls => {
                let press = |b: usize, who: usize, name: String| if self.waiting == Some((b, who)) { tr("Appuyez…", "Press…").into() } else { name };
                let mut l = vec![(Line::Words, Row::new("", Is::Heads(texts(&[tr("Joueur 1", "Player 1"), tr("Joueur 2", "Player 2"), tr("Manettes", "Pads")])), ""))];
                l.extend((0..8).map(|b| {
                    let pad = if b < 4 { press(b, 2, pad_name(c.pad[b])) } else { tr("Croix, stick", "Pad, stick").into() };
                    (Line::Button(b), Row::new(buttons()[b], Is::Cells(vec![press(b, 0, key_name(c.keys[0][b])), press(b, 1, key_name(c.keys[1][b])), pad]), tr("Entrée, puis la touche ou le bouton voulu. Échap annule. Pour les manettes : Xbox, puis les autres (N2 : bouton numéro 2).", "Enter, then the key or the button you want. Esc cancels. For pads: Xbox, then the others (N2: button number 2).")))
                }));
                l.extend([tr("A répété", "A auto"), tr("B répété", "B auto")].into_iter().enumerate().map(|(k, name)| {
                    let key = |who: usize| match c.turbo_keys[who][k] { 0 => "—".into(), key => key_name(key) };
                    let pad = match c.turbo_pad[k] { 0 => "—".into(), pad => pad_name(pad) };
                    (Line::Auto(k), Row::new(name, Is::Cells(vec![press(8 + k, 0, key(0)), press(8 + k, 1, key(1)), press(8 + k, 2, pad)]), tr("Tir automatique tant qu'on le tient. Entrée, puis la touche ou le bouton voulu. Échap annule, Retour arrière l'enlève.", "Fires again and again while held. Enter, then the key or the button you want. Esc cancels, Backspace removes it.")))
                }));
                l.push(set(Dead));
                l.push((Line::Keys, Row::new(tr("Remettre les touches d'origine", "Default keys"), Is::Button(String::new()), tr("Celles des deux joueurs et des manettes.", "Those of both players and of the pads."))));
                l.push(title(tr("Pendant le jeu", "During the game")));
                l.push((Line::Words, Row::new("", Is::Heads(texts(&[tr("Clavier, souris", "Keyboard, mouse"), tr("Manette", "Pad")])), "")));
                l.extend(help().map(|[name, key, pad]| (Line::Words, Row::new(name, Is::Show(texts(&[key, pad])), ""))));
                l
            }
            Page::Codes => {
                let mut rows: Vec<_> = l.iter().enumerate().map(|(k, c)| {
                    let is = if cheats::decode(&c.code).is_none() { Is::Choice(tr("Illisible", "Unreadable").into(), true) } else { Is::Switch(c.on) };
                    (Line::Cheat(k), Row::new(if c.name.is_empty() { &c.code } else { &c.name }, is, trf!("Code : {}", "Code: {}", c.code)))
                }).collect();
                let shapes = tr("Game Genie : SXIOPO, SXIOPOAA. Adresse et valeur : 0075:09, ou avec comparaison 91D9?CE:AD. Plusieurs ensemble : SXIOPO+0075:09.", "Game Genie: SXIOPO, SXIOPOAA. Address and value: 0075:09, or with a comparison 91D9?CE:AD. Several together: SXIOPO+0075:09.");
                rows.push(title(if self.wrong { tr("Ce code n'est pas valable", "This code is not valid") } else { tr("Nouveau code", "New code") }));
                rows.push((Line::Code, Row::new("Code", Is::Field(self.code.clone()), shapes)));
                rows.push((Line::Name, Row::new(tr("Nom", "Name"), Is::Field(self.name.clone()), tr("Ce que fait le code, pour vous y retrouver.", "What the code does, to find it again."))));
                rows.push((Line::Add, Row::new(tr("Ajouter ce code", "Add this code"), Is::Button(String::new()), tr("Il sert tout de suite, et reste d'une partie à l'autre.", "It works at once, and stays from one game to the next."))));
                rows
            }
            Page::Success => {
                let about = tr("Les succès de RetroAchievements se gagnent en mode normal (softcore). Le mot de passe n'est pas conservé.", "The achievements of RetroAchievements are won in softcore mode. The password is not kept.");
                let mut l = if c.token.is_empty() { vec![title(tr("Votre compte RetroAchievements", "Your RetroAchievements account")), (Line::User, Row::new(tr("Nom", "Name"), Is::Field(self.user.clone()), about)), (Line::Pass, Row::new(tr("Mot de passe", "Password"), Is::Field("•".repeat(self.pass.chars().count())), about)), (Line::Connect, Row::new(tr("Se connecter", "Log in"), Is::Button(String::new()), about))] }
                    else { vec![(Line::Leave, Row::new(tr("Se déconnecter", "Log out"), Is::Button(c.user.clone()), about))] };
                if !c.said.is_empty() { l.push(title(&c.said)); }
                l
            }
            Page::General => {
                let mut l = vec![(Line::Folder, Row::new(tr("Dossier des jeux", "Games folder"), Is::Button(c.dir.file_name().unwrap_or(c.dir.as_os_str()).to_string_lossy().into()), c.dir.to_string_lossy()))];
                l.extend([Language, Covers, Reset].map(set));
                l
            }
            _ => vec![],
        }
    }
    /// True if the key or the button that was waited for came, or anything else was done with it.
    fn wait(&mut self, i: &Input, c: &mut Config) -> bool {
        let Some((b, who)) = self.waiting else { return false };
        match i.key {
            Some(0x1B) => self.waiting = None,
            // F1 stays the key of the menu.
            Some(k) if who < 2 && k != 0x70 => { *(if b < 8 { &mut c.keys[who][b] } else { &mut c.turbo_keys[who][b - 8] }) = k; self.waiting = None; }
            _ if who == 2 && i.pad != 0 => {
                // The other kind of pad keeps its own button.
                let (new, half) = (1 << i.pad.trailing_zeros(), if i.pad & 0xFFFF != 0 { 0xFFFF } else { 0xFFFF_0000 });
                let to = if b < 8 { &mut c.pad[b] } else { &mut c.turbo_pad[b - 8] };
                *to = *to & !half | new;
                self.waiting = None;
            }
            _ => {}
        }
        true
    }
    /// Does what the menu asks for, unless it is not for the settings; true if the launcher has to look for games.
    fn apply(&mut self, act: Act, what: &[Line], c: &mut Config, l: &mut Vec<Cheat>) -> bool {
        let line = |k: usize| what.get(k).copied().unwrap_or(Line::Words);
        match act {
            Act::Change(k, back) => match line(k) {
                Line::Set(s) => s.change(c, back),
                Line::Keys => (c.keys, c.pad, c.turbo_keys, c.turbo_pad) = ([DEFAULT_KEYS, DEFAULT_KEYS_2], DEFAULT_PAD, [[0; 2]; 2], [0; 2]),
                Line::Cheat(k) => l[k].on ^= true,
                Line::Add => {
                    self.wrong = cheats::decode(&self.code).is_none();
                    if !self.wrong { l.push(Cheat { code: std::mem::take(&mut self.code).to_uppercase(), name: std::mem::take(&mut self.name).trim().into(), on: true }); }
                }
                Line::Connect => c.said = if self.user.trim().is_empty() || self.pass.is_empty() { tr("Nom et mot de passe, s'il vous plaît", "Name and password, please") } else { c.ask = Some((self.user.trim().into(), std::mem::take(&mut self.pass))); tr("Connexion…", "Connecting…") }.into(),
                Line::Leave => { c.token.clear(); c.said.clear(); }
                Line::Folder => return true,
                _ => {}
            },
            Act::Pick(_, k) => c.filter = LOOKS[k],
            Act::Level(k, v) => match line(k) { Line::Set(Set::Volume) => c.volume = v, Line::Set(Set::Loud(k)) => c.loud[k] = v, _ => {} },
            Act::Cell(k, who) => match line(k) { Line::Button(b) if who < 2 || b < 4 => self.waiting = Some((b, who)), Line::Auto(a) => self.waiting = Some((8 + a, who)), _ => {} },
            Act::Type(k, text, erase) => {
                let (field, most) = match line(k) { Line::Code => (&mut self.code, 400), Line::Name => (&mut self.name, 40), Line::User => (&mut self.user, 64), Line::Pass => (&mut self.pass, 64), _ => return false };
                if erase { field.pop(); }
                let room = most - field.chars().count().min(most);
                field.extend(text.chars().filter(|c| most != 400 || !c.is_whitespace()).take(room));
            }
            Act::Delete(k, who) => match line(k) { Line::Cheat(k) => { l.remove(k); } Line::Auto(a) => if who < 2 { c.turbo_keys[who][a] = 0 } else { c.turbo_pad[a] = 0 }, _ => {} },
            _ => {}
        }
        false
    }
    /// One picture of the settings of the launcher.
    pub fn update(&mut self, i: &Input, c: &mut Config) -> Wish {
        let waited = self.wait(i, c);
        if i.f1 && !waited { return Wish::Close; }
        let (what, rows): (Vec<_>, _) = self.lines(c, &[]).into_iter().unzip();
        let act = self.menu.update(&keys(i, waited), &Info { rows, ..Info::default() });
        if act == Act::Close { Wish::Close } else if self.apply(act, &what, c, &mut vec![]) { Wish::Folder } else { Wish::Nothing }
    }
    pub fn moves(&self) -> bool { self.waiting.is_some() || self.menu.moves() }
    pub fn draw(&self, dots: &mut [u32], wide: usize, c: &Config) {
        let rows = self.lines(c, &[]).into_iter().map(|l| l.1).collect();
        self.menu.draw(dots, wide, &Info { title: "NES Recomp", rows, ..Info::default() });
    }
}
/// For the menu. `waited`: they were for a button to choose.
fn keys(i: &Input, waited: bool) -> Keys {
    if waited { return Keys { key: i.key.is_some(), pad: i.pad != 0, ..Keys::default() }; }
    let delete = i.key == Some(0x2E);
    // Letters are typed with the arrows still free; the points of the launcher are 360 for the height of the screen.
    Keys { up: i.up, down: i.down, left: i.left, right: i.right, ok: i.ok, back: i.back || i.leave, page_up: i.page_up, page_down: i.page_down, erase: i.erase, delete, tab: i.menu, text: i.text.clone(), key: i.key.is_some(), pad: i.pad != 0, mouse: i.mouse.map(|(x, y)| (x as f32 * 16.0 / 9.0, y as f32 * 16.0 / 9.0)), click: i.click }
}

#[derive(PartialEq, Debug)]
pub enum Choice { Stay, Resume, Save(usize), Load(usize), Reset, Quit }
/// Menu shown over a paused game.
pub struct Pause { board: Board, game: Game, /** Cheat codes of the game. */ pub cheats: Vec<Cheat> }
/// Its saved states, its name, and its cover among the pictures.
struct Game { slots: Slots, title: String, cover: String }
impl Game {
    fn info<'a>(&'a self, page: Page, rows: Vec<Row>, c: &Config, (book, art): (&'a Book, &'a Pictures), clock: &Clock) -> Info<'a> {
        let picture = |name: &str| art.get(name).and_then(|p| p.as_ref());
        let shots = self.slots.iter().map(|s| s.as_ref().map(|s| Shot { dots: &s.shot, wide: s.wide, age: s.age })).collect();
        let prizes = if page != Page::Success || c.token.is_empty() { vec![] } else {
            book.list.iter().map(|t| Prize { title: &t.title, text: &t.text, points: t.points, got: t.got, badge: picture(&t.badge), known: t.trigger.is_some(), far: t.trigger.as_ref().and_then(|t| t.measured).map(|(n, of)| (n as u64, of as u64)) }).collect()
        };
        Info { title: &self.title, cover: picture(&self.cover), played: Some(clock.told()), rows, shots, prizes, won: (!book.list.is_empty()).then(|| (book.got(), book.list.len())), kept: c.resume }
    }
}
impl Pause {
    /// `slot`: the last place used. `pad`: opened with one.
    pub fn new(title: String, cover: String, slots: Slots, slot: usize, cheats: Vec<Cheat>, c: &Config, pad: bool) -> Pause {
        let mut board = Board::new(&[Page::Resume, Page::States, Page::Picture, Page::Smooth, Page::Sound, Page::Controls, Page::Codes, Page::Success, Page::Restart, Page::Quit], true, c, pad);
        board.menu.last = slot;
        Pause { board, game: Game { slots, title, cover }, cheats }
    }
    pub fn update(&mut self, i: &Input, c: &mut Config, seen: (&Book, &Pictures), clock: &Clock) -> Choice {
        // From anywhere, straight back to the game.
        if i.f1 { return Choice::Resume; }
        let waited = self.board.wait(i, c);
        let (what, rows): (Vec<_>, _) = self.board.lines(c, &self.cheats).into_iter().unzip();
        let info = self.game.info(self.board.menu.page(), rows, c, seen, clock);
        let act = self.board.menu.update(&keys(i, waited), &info);
        match act {
            Act::Close => Choice::Resume, Act::Save(k) => Choice::Save(k), Act::Load(k) => Choice::Load(k), Act::Restart => Choice::Reset, Act::Quit => Choice::Quit,
            act => { self.board.apply(act, &what, c, &mut self.cheats); Choice::Stay }
        }
    }
    /// The saved state being looked at.
    pub fn chosen(&self) -> Option<usize> { self.board.menu.shot().filter(|&k| self.game.slots[k].is_some()) }
    /// It plays on in its card.
    pub fn alive(&mut self, (shot, wide): (Vec<u32>, usize)) { if let Some(s) = self.chosen().and_then(|k| self.game.slots[k].as_mut()) { (s.shot, s.wide) = (shot, wide); } }
    /// Pictures to look for: the badges on the screen and just below.
    pub fn wanted(&self, c: &Config, book: &Book) -> Vec<String> {
        let rows: Vec<Row> = self.board.lines(c, &self.cheats).into_iter().map(|l| l.1).collect();
        let seen = self.board.menu.seen(&rows);
        [&self.game.cover].into_iter().chain(book.list.iter().skip(seen.start).take(seen.len()).map(|t| &t.badge)).filter(|n| !n.is_empty()).cloned().collect()
    }
    pub fn moves(&self) -> bool { self.board.moves() }
    /// Over the picture of the game, `wide` dots wide.
    pub fn draw(&self, dots: &mut [u32], wide: usize, c: &Config, seen: (&Book, &Pictures), clock: &Clock) {
        let rows = self.board.lines(c, &self.cheats).into_iter().map(|l| l.1).collect();
        self.board.menu.draw(dots, wide, &self.game.info(self.board.menu.page(), rows, c, seen, clock));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ra::Trophy, ui::{Slot, Waiting}};
    struct Player { p: Pause, c: Config, b: Book }
    impl Player {
        fn new(slots: Slots, cheats: &str) -> Player { let c = Config::default(); Player { p: Pause::new("Jeu".into(), String::new(), slots, 0, cheats::read(cheats), &c, false), c, b: Book::default() } }
        fn act(&mut self, f: impl Fn(&mut Input)) -> Choice {
            let mut i = Input::default(); f(&mut i);
            let (art, clock) = (Pictures::new(), Clock::default());
            let r = self.p.update(&i, &mut self.c, (&self.b, &art), &clock);
            self.p.draw(&mut vec![0; 160 * 90], 160, &self.c, (&self.b, &art), &clock);
            r
        }
        fn open(&mut self, page: Page) { while self.p.board.menu.page() != page { self.act(|i| i.down = true); } self.act(|i| i.ok = true); }
        fn to(&mut self, line: Line) { let k = self.p.board.lines(&self.c, &self.p.cheats).iter().position(|l| l.0 == line).unwrap(); while self.p.board.menu.row() != k { self.act(|i| i.down = true); } }
        fn pages(&self) -> Vec<Page> { vec![Page::States, Page::Picture, Page::Smooth, Page::Sound, Page::Controls, Page::Codes, Page::Success] }
    }

    #[test]
    fn settings_survive_a_restart() {
        let mut p = Player::new(Default::default(), "");
        p.c.dir = "C:\\Jeux = NES".into();
        p.open(Page::Picture);
        assert_eq!(p.act(|i| i.left = true), Choice::Stay);
        p.to(Line::Set(Set::Full)); p.act(|i| i.ok = true);
        assert!(p.c.filter == 0 && !p.c.full);
        p.act(|i| i.back = true); p.open(Page::Sound); p.act(|i| i.left = true);
        p.act(|i| i.back = true); p.open(Page::Controls);
        // A = Q for the first player; F1 stays the key of the menu, and Escape leaves the key as it was.
        p.act(|i| i.ok = true); p.act(|i| i.key = Some(0x51));
        p.act(|i| i.ok = true); p.act(|i| i.key = Some(0x70)); p.act(|i| (i.key, i.back) = (Some(0x1B), true));
        assert!(p.c.volume == 9 && p.c.keys[0][0] == 0x51 && p.c.keys[0][1..] == DEFAULT_KEYS[1..] && p.c.keys[1] == DEFAULT_KEYS_2);
        // Another button for B on an Xbox pad: that of the other pads stays.
        for _ in 0..2 { p.act(|i| i.right = true); } p.act(|i| i.down = true); p.act(|i| i.ok = true); p.act(|i| (i.pad, i.back) = (0x8000, true));
        assert!(p.c.pad[1] == 1 << 16 | 1 << 18 | 0x8000 && pad_name(p.c.pad[1]) == "Y / N1 N3");
        // Connecting: the password goes to the server only.
        p.act(|i| i.back = true); p.open(Page::Success);
        p.act(|i| i.text = "Moi".into()); p.act(|i| i.ok = true); p.act(|i| i.text = "secrets".into()); p.act(|i| i.erase = true); p.act(|i| i.ok = true); p.act(|i| i.ok = true);
        assert!(p.c.ask == Some(("Moi".into(), "secret".into())) && !p.c.write().contains("secret"));
        p.act(|i| i.back = true);
        assert_eq!(p.act(|i| i.back = true), Choice::Resume);

        let mut c = p.c;
        (c.ask, c.said) = (None, String::new());
        (c.user, c.token) = ("Moi".into(), "abc".into());
        (c.palette, c.ahead, c.rest, c.border, c.fast, c.english) = (2, 2, false, true, 2, true);
        (c.force, c.exact, c.beam, c.stereo, c.loud, c.quick, c.dead, c.resume, c.tunes) = (0, true, true, true, [10, 9, 0, 3, 10, 5], false, 4, false, false);
        c.waiting.push(Waiting { user: "Moi".into(), id: 5, hash: "ff".into(), when: 9 });
        assert_eq!(Config::read(&c.write()), c);
        // Files written when there were more settings still load.
        assert_eq!(Config::read(&format!("large=1\n{}", c.write())), c);
        // The settings of a game replace its own share only.
        let mut game = Config { volume: 3, ..Config::default() };
        game.apply(&c.look());
        assert!(game.palette == 2 && game.ahead == 2 && game.volume == 3 && game.rest && game.loud == c.loud && game.quick);
        // Everything but the keys and the account goes back as it was.
        Set::Reset.change(&mut c, false);
        assert!(c.look() == Config::default().look() && c.quick && c.resume && c.token == "abc" && c.keys[0][0] == 0x51);
    }

    #[test]
    fn buttons_that_repeat_are_chosen_and_removed() {
        let mut p = Player::new(Default::default(), "");
        p.open(Page::Controls);
        assert!(p.c.turbo_keys == [[0; 2]; 2] && p.c.turbo_pad == [0; 2]);
        // B for the first player on Q, then the X of an Xbox pad and the third button of another.
        p.to(Line::Auto(1)); p.act(|i| i.ok = true); p.act(|i| i.key = Some(0x51));
        p.act(|i| i.right = true); p.act(|i| i.right = true);
        p.act(|i| i.ok = true); p.act(|i| i.pad = 0x4000); p.act(|i| i.ok = true); p.act(|i| i.pad = 1 << 18);
        assert!(p.c.turbo_keys == [[0, 0x51], [0, 0]] && p.c.turbo_pad == [0, 0x4000 | 1 << 18] && p.c.keys == [DEFAULT_KEYS, DEFAULT_KEYS_2] && p.c.pad == DEFAULT_PAD);
        assert_eq!(Config::read(&p.c.write()), p.c);
        // Backspace removes; the line for the usual keys removes them all.
        p.act(|i| i.erase = true);
        assert!(p.c.turbo_pad == [0; 2] && p.c.turbo_keys[0][1] == 0x51);
        p.to(Line::Keys); p.act(|i| i.ok = true);
        assert!(p.c.turbo_keys == [[0; 2]; 2]);
    }

    #[test]
    fn every_setting_has_a_line_that_changes_it() {
        for english in [false, true] {
            lang::set(english);
            let mut p = Player::new(Default::default(), "");
            (p.c.own, p.c.english) = (Some(true), english);
            for page in p.pages() {
                p.act(|i| i.back = true);
                p.open(page);
                for (k, (line, row)) in p.p.board.lines(&p.c, &[]).into_iter().enumerate() {
                    if let Line::Set(s) = line {
                        assert!(!row.name.is_empty() && !row.about.is_empty());
                        let mut c = Config { english, volume: 5, loud: [5; 6], ..p.c.clone() };
                        let act = if let Is::Level(v) = row.is { Act::Level(k, v / 3) } else { Act::Change(k, false) };
                        p.p.board.apply(act, &vec![line; k + 1], &mut c, &mut vec![]);
                        assert!(s == Set::Reset || c != Config { english, volume: 5, loud: [5; 6], ..p.c.clone() }, "{s:?}");
                        lang::set(english);
                    }
                }
            }
        }
    }

    #[test]
    fn f1_leaves_from_any_page_and_the_game_is_not_lost_at_once() {
        let mut p = Player::new(Default::default(), "");
        for page in p.pages() { p.open(page); assert_eq!(p.act(|i| i.f1 = true), Choice::Resume); p.act(|i| i.back = true); }
        p.open(Page::Restart);
        assert_eq!(p.act(|i| i.ok = true), Choice::Reset);
        p.open(Page::Quit);
        assert_eq!(p.act(|i| i.ok = true), Choice::Quit);
        // In the launcher, the folder is for the launcher.
        let mut b = Board::launcher(&p.c, false);
        let mut act = |f: fn(&mut Input)| { let mut i = Input::default(); f(&mut i); b.update(&i, &mut p.c) };
        act(|i| i.down = true); act(|i| i.ok = true);
        assert_eq!((act(|i| i.ok = true), act(|i| i.f1 = true)), (Wish::Folder, Wish::Close));
    }

    #[test]
    fn a_state_goes_to_its_place() {
        let slot = || Some(Slot { shot: vec![0x123456; 160 * 144], wide: 160, age: 90 });
        let mut p = Player::new([slot(), None, slot(), None, None, None], "");
        p.open(Page::States);
        assert_eq!(p.p.chosen(), Some(0));
        p.act(|i| i.right = true);
        // Nothing to load in the second place: it can only be filled.
        assert_eq!((p.p.chosen(), p.act(|i| i.ok = true)), (None, Choice::Save(1)));
        p.act(|i| i.right = true); p.act(|i| i.ok = true);
        assert_eq!(p.act(|i| i.ok = true), Choice::Load(2));
        p.act(|i| i.right = true);
        assert_eq!(p.act(|i| i.ok = true), Choice::Save(2));
        // The badges in sight, after the cover.
        (p.p.game.cover, p.c.token) = ("0/Jeu".into(), "abc".into());
        p.b = Book { game: 1, title: "Jeu".into(), icon: "Images/1".into(), list: (0..30).map(|n| Trophy { id: n, title: format!("Succès {n}"), text: "Une description plutôt longue".into(), points: 5, badge: "1".into(), got: n % 3 == 0, trigger: None }).collect() };
        p.act(|i| i.back = true); p.act(|i| i.back = true);
        p.open(Page::Success);
        for _ in 0..40 { p.act(|i| i.down = true); }
        assert_eq!(p.p.wanted(&p.c, &p.b)[..2], ["0/Jeu", "1"]);
    }

    #[test]
    fn a_cheat_code_is_typed_then_deleted() {
        let mut p = Player::new(Default::default(), "0100:07 Un nom vraiment trop long pour tenir sur la ligne\n- BONJOUR");
        let codes = |p: &Player| cheats::write(&p.p.cheats);
        p.open(Page::Codes);
        p.act(|i| i.ok = true);
        assert!(codes(&p).starts_with("- 0100:07 Un"));
        // A wrong one is not added.
        p.to(Line::Code); p.act(|i| i.text = "c0a1:".into()); p.to(Line::Add); p.act(|i| i.ok = true);
        assert_eq!(codes(&p).lines().count(), 2);
        p.to(Line::Code); p.act(|i| i.text = " 03".into()); p.act(|i| i.ok = true); p.act(|i| i.text = "Vies infinies".into()); p.act(|i| i.ok = true); p.act(|i| i.ok = true);
        assert!(codes(&p).ends_with("- BONJOUR\nC0A1:03 Vies infinies\n"));
        p.to(Line::Cheat(1)); p.act(|i| i.key = Some(0x2E)); p.to(Line::Cheat(0)); p.act(|i| i.erase = true);
        assert_eq!(codes(&p), "C0A1:03 Vies infinies\n");
    }
}
