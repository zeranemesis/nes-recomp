//! Cheat codes: Game Genie (6 or 8 letters), or an address and a value, `0075:09`, with an optional comparison, `91D9?CE:AD`; several joined by `+` make one cheat.

/// One line of the file of a game, as it was written: codes that make no sense are kept.
#[derive(Clone, PartialEq, Debug)]
pub struct Cheat { pub code: String, pub name: String, pub on: bool }
/// `to` is seen at `at`; only over `was`, if given.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Poke { pub at: u16, pub was: Option<u8>, pub to: u8 }
impl Poke { pub fn over(&self, v: u8) -> u8 { if self.was.is_none_or(|w| w == v) { self.to } else { v } } }

pub fn decode(code: &str) -> Option<Vec<Poke>> { code.split(['+', ',']).map(|c| plain(c).or_else(|| genie(c)).filter(|p| p.at < 0x800 || p.at >= 0x6000)).collect() }
fn genie(t: &str) -> Option<Poke> {
    let n: Vec<u16> = t.chars().map(|c| "APZLGITYEOXUKSVN".find(c.to_ascii_uppercase()).map(|i| i as u16)).collect::<Option<_>>()?;
    if !matches!(n.len(), 6 | 8) { return None; }
    let at = 0x8000 | (n[3] & 7) << 12 | (n[5] & 7) << 8 | (n[4] & 8) << 8 | (n[2] & 7) << 4 | (n[1] & 8) << 4 | n[4] & 7 | n[3] & 8;
    let to = (n[1] & 7) << 4 | (n[0] & 8) << 4 | n[0] & 7 | n[if n.len() == 8 { 7 } else { 5 }] & 8;
    let was = (n.len() == 8).then(|| ((n[7] & 7) << 4 | (n[6] & 8) << 4 | n[6] & 7 | n[5] & 8) as u8);
    Some(Poke { at, was, to: to as u8 })
}
fn plain(t: &str) -> Option<Poke> {
    let (at, to) = t.split_once(':')?;
    let (at, was) = match at.split_once('?') { Some((a, w)) => (a, Some(u8::from_str_radix(w, 16).ok()?)), None => (at, None) };
    Some(Poke { at: u16::from_str_radix(at, 16).ok()?, was, to: u8::from_str_radix(to, 16).ok()? })
}
/// Those turned on.
pub fn pokes(l: &[Cheat]) -> Vec<Poke> { l.iter().filter(|c| c.on).filter_map(|c| decode(&c.code)).flatten().collect() }

/// A code and its name on each line; `- ` before those turned off.
pub fn read(t: &str) -> Vec<Cheat> {
    t.trim_start_matches('\u{FEFF}').lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| {
        let (on, l) = l.strip_prefix("- ").map_or((true, l), |l| (false, l.trim_start()));
        let (code, name) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
        Cheat { code: code.into(), name: name.trim_start().into(), on }
    }).collect()
}
pub fn write(l: &[Cheat]) -> String { l.iter().map(|c| format!("{}{}\n", if c.on { "" } else { "- " }, format!("{} {}", c.code, c.name).trim_end())).collect() }

#[test]
fn codes_are_understood() {
    let poke = |at, was, to| Some(Poke { at, was, to });
    for (code, is) in [("0075:09", poke(0x75, None, 9)), ("91D9?CE:AD", poke(0x91D9, Some(0xCE), 0xAD)), ("SXIOPO", poke(0x91D9, None, 0xAD)), ("sxiopo", poke(0x91D9, None, 0xAD)),
        ("SXIOPOAA", poke(0x91D9, Some(8), 0xA5)), ("", None), ("BONJOUR", None), ("5000:00", None), ("0075?:09", None), ("0075:", None), ("éXIOPO", None)] { assert_eq!(decode(code), is.map(|p| vec![p]), "{code}"); }
    assert_eq!(decode("SXIOPO+0075:09").unwrap().len(), 2);
    for code in ["SXIOPO+", "+", "SXIOPO+BONJOUR"] { assert_eq!(decode(code), None, "{code}"); }
    let t = "0075:09 Vies infinies\n- SXIOPO\n# une note\n";
    let l = read(&format!("\u{FEFF}{}", t.replace('\n', "\r\n\r\n")));
    assert_eq!((write(&l).as_str(), pokes(&l)), (t, vec![Poke { at: 0x75, was: None, to: 9 }]));
}
