//! The console put into bytes and back: saved states, and going back in time.
//! Written field by field, so that a state does not depend on the compiler or on the PC.
use crate::{apu::{Apu, Chan}, boards::Eeprom, lang::tr, fm::{Fm, Slot}, Band, Nes};
use std::collections::VecDeque;

pub(crate) trait Field: Sized {
    fn put(&self, out: &mut Vec<u8>);
    fn take(&mut self, from: &mut &[u8]) -> Option<()>;
    fn put_all(all: &[Self], out: &mut Vec<u8>) { for v in all { v.put(out); } }
    fn take_all(all: &mut [Self], from: &mut &[u8]) -> Option<()> { all.iter_mut().try_for_each(|v| v.take(from)) }
}
macro_rules! numbers { ($($t:ty)*) => { $(impl Field for $t {
    #[inline(always)]
    fn put(&self, out: &mut Vec<u8>) { out.extend_from_slice(&self.to_le_bytes()); }
    #[inline(always)]
    fn take(&mut self, from: &mut &[u8]) -> Option<()> { let (v, rest) = from.split_first_chunk()?; (*self, *from) = (<$t>::from_le_bytes(*v), rest); Some(()) }
})* } }
numbers!(u16 i16 u32 i32 u64 u128);
impl Field for u8 {
    fn put(&self, out: &mut Vec<u8>) { out.push(*self); }
    fn take(&mut self, from: &mut &[u8]) -> Option<()> { let (v, rest) = from.split_first()?; (*self, *from) = (*v, rest); Some(()) }
    fn put_all(all: &[u8], out: &mut Vec<u8>) { out.extend_from_slice(all); }
    fn take_all(all: &mut [u8], from: &mut &[u8]) -> Option<()> { let (v, rest) = from.split_at_checked(all.len())?; all.copy_from_slice(v); *from = rest; Some(()) }
}
impl Field for bool {
    fn put(&self, out: &mut Vec<u8>) { out.push(*self as u8); }
    fn take(&mut self, from: &mut &[u8]) -> Option<()> { let mut v = 0u8; v.take(from)?; *self = v != 0; Some(()) }
}
impl Field for usize {
    fn put(&self, out: &mut Vec<u8>) { (*self as u64).put(out); }
    fn take(&mut self, from: &mut &[u8]) -> Option<()> { let mut v = 0u64; v.take(from)?; *self = v.try_into().ok()?; Some(()) }
}
impl Field for Option<u8> {
    fn put(&self, out: &mut Vec<u8>) { (self.is_some(), self.unwrap_or(0)).put(out); }
    fn take(&mut self, from: &mut &[u8]) -> Option<()> { let mut v = (false, 0); v.take(from)?; *self = v.0.then_some(v.1); Some(()) }
}
impl<T: Field, const N: usize> Field for [T; N] {
    fn put(&self, out: &mut Vec<u8>) { T::put_all(self, out); }
    fn take(&mut self, from: &mut &[u8]) -> Option<()> { T::take_all(self, from) }
}
macro_rules! tuples { ($(($($t:ident $i:tt)*))*) => { $(impl<$($t: Field),*> Field for ($($t,)*) {
    fn put(&self, out: &mut Vec<u8>) { $(self.$i.put(out);)* }
    fn take(&mut self, from: &mut &[u8]) -> Option<()> { $(self.$i.take(from)?;)* Some(()) }
})* } }
tuples!((A 0 B 1) (A 0 B 1 C 2 D 3));

/// Every field of a structure, then those left out: forgetting one does not compile.
macro_rules! fields { ($t:ident: $($f:ident)*; $($out:ident)*) => {
    impl $t { pub(crate) const FIELDS: &'static str = stringify!($($f)*); }
    impl crate::state::Field for $t {
        fn put(&self, out: &mut Vec<u8>) { let $t { $($f,)* $($out: _,)* } = self; $(crate::state::Field::put($f, out);)* }
        fn take(&mut self, from: &mut &[u8]) -> Option<()> { let $t { $($f,)* $($out: _,)* } = self; $(crate::state::Field::take($f, from)?;)* Some(()) }
    }
} }
pub(crate) use fields;

fn sum(parts: &[&[u8]]) -> u32 { parts.iter().flat_map(|p| p.iter()).fold(0x811C_9DC5, |h, &b| (h ^ b as u32).wrapping_mul(0x0100_0193)) }

impl Nes {
    /// Format of the states, game, and contents: a state is refused unless all three agree.
    fn seal(&self, body: &[u8]) -> [u32; 3] {
        let names = [Nes::FIELDS, Band::FIELDS, Apu::FIELDS, Chan::FIELDS, Fm::FIELDS, Slot::FIELDS, Eeprom::FIELDS];
        [sum(&names.map(str::as_bytes)), sum(&[self.prg, self.chr]), sum(&[body])]
    }
    /// Two PCs may play together if they agree on this.
    pub fn game(&self) -> u32 { let s = self.seal(&[]); s[0].rotate_left(1) ^ s[1] }
    /// The console between two pictures, as kept in a file.
    pub fn state(&self) -> Vec<u8> {
        let (mut out, mut body) = (vec![], vec![]);
        self.put(&mut body);
        self.seal(&body).put(&mut out);
        out.extend(body);
        out
    }
    /// Goes back to a state; nothing changes if it is refused.
    pub fn restore(&mut self, state: &[u8]) -> Result<(), &'static str> {
        let (mut seal, mut body, mut now) = ([0u32; 3], state, vec![]);
        seal.take(&mut body).ok_or(tr("ETAT ILLISIBLE", "STATE CANNOT BE READ"))?;
        let own = self.seal(body);
        if seal[0] != own[0] { return Err(tr("ETAT D'UNE AUTRE VERSION", "STATE OF ANOTHER VERSION")); }
        if seal[1] != own[1] { return Err(tr("ETAT D'UN AUTRE JEU", "STATE OF ANOTHER GAME")); }
        self.put(&mut now);
        if seal[2] != own[2] || now.len() != body.len() { return Err(tr("ETAT ILLISIBLE", "STATE CANNOT BE READ")); }
        self.take(&mut body).ok_or(tr("ETAT ILLISIBLE", "STATE CANNOT BE READ"))
    }
}

/// The last minutes of play: the latest state, and what changed from each one to the next.
#[derive(Default)]
pub struct Rewind { now: Vec<u8>, new: Vec<u8>, past: VecDeque<Vec<u8>>, size: usize }
impl Rewind {
    /// Pictures between two states.
    pub const EVERY: u32 = 6;
    /// Bytes kept.
    const ROOM: usize = 16 << 20;

    pub fn push(&mut self, n: &Nes) {
        self.new.clear();
        n.put(&mut self.new);
        if !self.now.is_empty() {
            let mut d = vec![];
            for (i, (a, b)) in self.now.chunks(32).zip(self.new.chunks(32)).enumerate() {
                if a != b { d.extend((i as u32).to_le_bytes()); d.extend(a.iter().zip(b).map(|(a, b)| a ^ b)); }
            }
            self.size += d.len();
            self.past.push_back(d);
            while self.size > Self::ROOM { self.size -= self.past.pop_front().map_or(0, |d| d.len()); }
        }
        std::mem::swap(&mut self.now, &mut self.new);
    }
    /// One state back; stays on the oldest one.
    pub fn back(&mut self, n: &mut Nes) {
        if self.now.is_empty() { return; }
        n.take(&mut &self.now[..]).expect("etat");
        let Some(d) = self.past.pop_back() else { return };
        self.size -= d.len();
        // Only the last piece may be shorter.
        for p in d.chunks(36) {
            let at = u32::from_le_bytes([p[0], p[1], p[2], p[3]]) as usize * 32;
            for (o, x) in self.now[at..].iter_mut().zip(&p[4..]) { *o ^= x; }
        }
    }
}

#[test]
fn states_come_back() {
    let prg: &'static [u8] = Box::leak(vec![0; 0x8000].into_boxed_slice());
    let mut n = Box::new(Nes::new(prg, &[], 0, 1));
    let mut r = Rewind::default();
    for k in 0..5 { (n.ram[7], n.wram[k * 9000], n.frame) = (k as u8, 1 + k as u8, k as u64); r.push(&n); }
    let mut kept = n.state();
    // The oldest one stays.
    for k in [4, 3, 2, 1, 0, 0] { r.back(&mut n); assert!(n.ram[7] as usize == k && n.wram[k * 9000] == 1 + k as u8 && n.wram[(k + 1) * 9000] == 0); }
    assert!(n.restore(&kept).is_ok() && n.ram[7] == 4 && n.wram[36000] == 5);
    kept[5000] ^= 1;
    n.ram[7] = 9;
    assert_eq!(n.restore(&kept), Err(tr("ETAT ILLISIBLE", "STATE CANNOT BE READ")));
    assert!(n.restore(&kept[..40]).is_err() && n.restore(&[]).is_err() && n.ram[7] == 9);
    kept[4] ^= 1;
    assert_eq!(n.restore(&kept), Err(tr("ETAT D'UN AUTRE JEU", "STATE OF ANOTHER GAME")));
}
