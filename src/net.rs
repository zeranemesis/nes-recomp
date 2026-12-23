//! Two players on two PCs. Each one runs the whole game and only sends buttons: those of the other are guessed
//! until they arrive, then the pictures since are played again. Packets come from strangers: anything odd is dropped.
use crate::Nes;
use std::{io::ErrorKind, net::{Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs}, sync::mpsc, time::{Duration, SystemTime, UNIX_EPOCH}};
#[cfg(not(target_arch = "wasm32"))]
use std::{net::UdpSocket, time::Instant};
#[cfg(target_arch = "wasm32")]
use crate::air::{Instant, UdpSocket};

/// To change whenever two versions could not play together.
const VERSION: u8 = 1;
/// Pictures between a button and its effect: most networks deliver within them, and nothing is guessed.
const DELAY: usize = 2;
/// Pictures played without news from the other.
const GUESSED: usize = 10;
/// Pictures between two comparisons of the games.
pub const CHECK: usize = 60;
const HEAD: usize = 18;
const PORTS: std::ops::Range<u16> = 47800..47804;
const HELLO: u8 = 0;
const PLAY: u8 = 1;
const BYE: u8 = 2;

fn head(game: u32, id: u64, kind: u8) -> Vec<u8> { [&b"NREC"[..], &[VERSION, kind], &game.to_le_bytes(), &id.to_le_bytes()].concat() }
/// Who sent it, what it is, and the rest.
fn read(d: &[u8], game: u32) -> Option<(u64, u8, &[u8])> {
    let (h, rest) = d.split_at_checked(HEAD)?;
    if h[..5] != [b'N', b'R', b'E', b'C', VERSION] || h[6..10] != game.to_le_bytes() { return None; }
    Some((u64::from_le_bytes(h[10..].try_into().ok()?), h[5], rest))
}
/// The next packet waiting, if any.
fn receive(s: &UdpSocket, buf: &mut [u8]) -> Option<(usize, SocketAddr)> {
    // Windows reports here that an earlier packet found nobody: that is no reason to stop.
    for _ in 0..16 { match s.recv_from(buf) { Ok(r) => return Some(r), Err(e) if e.kind() == ErrorKind::ConnectionReset => {} Err(_) => return None } }
    None
}

impl Nes {
    /// What this memory adds up to: two games that agree have the same.
    pub fn digest(&self) -> u32 { self.ram.iter().fold(0x811C_9DC5, |h, &b| (h ^ b as u32).wrapping_mul(0x0100_0193)) }
}

/// The other player, once found. `id` is ours, `other` theirs; the smaller of both plays first.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Peer { pub port: u16, pub addr: SocketAddr, pub me: usize, pub id: u64, pub other: u64 }
impl Peer {
    pub fn args(&self) -> [String; 6] { ["--net".into(), self.port.to_string(), self.addr.to_string(), self.me.to_string(), self.id.to_string(), self.other.to_string()] }
    pub fn from_args(a: &[String]) -> Option<Peer> {
        let k = a.iter().position(|a| a == "--net")?;
        let [port, addr, me, id, other] = a.get(k + 1..k + 6)? else { return None };
        Some(Peer { port: port.parse().ok()?, addr: addr.parse().ok()?, me: me.parse().ok().filter(|&m| m < 2)?, id: id.parse().ok()?, other: other.parse().ok()? })
    }
}

#[derive(PartialEq, Debug)]
pub enum Turn { Go, Wait, Gone, Apart }

pub struct Link {
    socket: UdpSocket, peer: Peer, game: u32,
    /// Buttons of each picture, ours and theirs, and how many of ours they have.
    mine: Vec<u8>, theirs: Vec<u8>, acked: usize,
    /// Pictures played with the right buttons on both sides, and what memory was at some of them.
    sure: usize, sums: Vec<u32>, their_sum: Option<(usize, u32)>,
    /// How far they were ahead of our news at their last packet; by how much we are further, added up over some pictures.
    lead: usize, drift: usize, turns: usize,
    heard: Option<Instant>, begun: Instant, left: bool,
}
impl Link {
    pub fn open(peer: Peer, game: u32) -> std::io::Result<Link> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, peer.port))?;
        socket.set_nonblocking(true)?;
        Ok(Link { socket, peer, game, mine: vec![0; DELAY], theirs: vec![0; DELAY], acked: DELAY, sure: 0, sums: vec![], their_sum: None, lead: 0, drift: 0, turns: 0, heard: None, begun: Instant::now(), left: false })
    }
    fn send(&self, kind: u8) {
        let mut d = head(self.game, self.peer.id, kind);
        let (k, sum) = self.sums.last().map_or((0, 0), |s| (self.sums.len() as u32, *s));
        for v in [self.acked as u32, self.theirs.len() as u32, k, sum] { d.extend(v.to_le_bytes()); }
        d.extend(&self.mine[self.acked..]);
        // Lost packets do not matter: the next one repeats what the other lacks.
        let _ = self.socket.send_to(&d, self.peer.addr);
    }
    /// News from the other, and ours: also needed while a menu is open.
    pub fn idle(&mut self) {
        let mut buf = [0; 512];
        for _ in 0..64 {
            let Some((n, from)) = receive(&self.socket, &mut buf) else { break };
            let Some((id, kind, rest)) = read(&buf[..n], self.game) else { continue };
            if id != self.peer.other { continue; }
            // Several networks, or a router that changes its mind: the last address is the good one.
            self.peer.addr = from;
            self.heard = Some(Instant::now());
            if kind == BYE { self.left = true; }
            if kind != PLAY || rest.len() < 16 { continue; }
            let v = |k: usize| u32::from_le_bytes([rest[k * 4], rest[k * 4 + 1], rest[k * 4 + 2], rest[k * 4 + 3]]) as usize;
            let (first, have, buttons) = (v(0), v(1), &rest[16..]);
            if have > self.mine.len() || first > self.theirs.len() { continue; }
            self.acked = self.acked.max(have);
            let new = buttons.get(self.theirs.len() - first..).unwrap_or(&[]);
            // An honest player is never further than this.
            if self.theirs.len() + new.len() > self.mine.len() + 2 * GUESSED { continue; }
            if !new.is_empty() { self.theirs.extend(new); self.lead = self.theirs.len().saturating_sub(have); }
            if v(2) > 0 { self.their_sum = Some((v(2) - 1, v(3) as u32)); }
        }
        self.send(PLAY);
    }
    /// One picture more with these buttons, unless the other is too far behind.
    pub fn turn(&mut self, buttons: u8) -> Turn {
        self.idle();
        // Loading the game takes a while: more patience before the first news.
        let silent = self.heard.map_or(self.begun.elapsed() / 3, |t| t.elapsed());
        if self.left || silent > Duration::from_secs(10) { return Turn::Gone; }
        if self.their_sum.is_some_and(|(k, s)| self.sums.get(k).is_some_and(|&m| m != s)) { return Turn::Apart; }
        let lead = self.mine.len().saturating_sub(self.theirs.len());
        if lead >= GUESSED { return Turn::Wait; }
        // The one who started first waits a little now and then, until both guess as much. A late packet is no reason to:
        // only half a second of them tells.
        self.drift += lead + GUESSED - self.lead.min(GUESSED);
        self.turns += 1;
        if self.turns == 30 {
            let ahead = self.drift > 30 * GUESSED + 45;
            (self.drift, self.turns) = (0, 0);
            if ahead { return Turn::Wait; }
        }
        self.mine.push(buttons);
        Turn::Go
    }
    fn pads(&self, k: usize) -> [u8; 4] {
        // Whoever holds a button most likely still does.
        let other = self.theirs.get(k).or(self.theirs.last()).copied().unwrap_or(0);
        if self.peer.me == 0 { [self.mine[k], other, 0, 0] } else { [other, self.mine[k], 0, 0] }
    }
    /// Plays on `n` the pictures now known for good.
    pub fn settle(&mut self, n: &mut Nes, mut play: impl FnMut(&mut Nes)) {
        while self.sure < self.theirs.len().min(self.mine.len() - DELAY) {
            n.pad = self.pads(self.sure);
            play(n);
            self.sure += 1;
            if self.sure % CHECK == 0 { self.sums.push(n.digest()); }
        }
    }
    /// Buttons of the pictures played for good, and what memory was now and then.
    pub fn story(&self) -> (Vec<[u8; 4]>, &[u32]) { ((0..self.sure).map(|k| self.pads(k)).collect(), &self.sums) }
    /// Buttons, guessed for the other, from there to the picture to show.
    pub fn guesses(&self) -> Vec<[u8; 4]> { (self.sure..self.mine.len() - DELAY).map(|k| self.pads(k)).collect() }
}
impl Drop for Link { fn drop(&mut self) { for _ in 0..3 { self.send(BYE); } } }

/// Letters and digits that cannot be mistaken for one another.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
pub const CODE: usize = 10;
/// An address in ten characters; two bits are left to catch most typing mistakes.
fn code(a: SocketAddrV4) -> String {
    let v = (a.ip().to_bits() as u64) << 16 | a.port() as u64;
    let v = v << 2 | (v % 251) & 3;
    (0..CODE).rev().map(|k| LETTERS[(v >> (k * 5)) as usize & 31] as char).collect()
}
pub fn decode(t: &str) -> Option<SocketAddrV4> {
    let mut v = 0u64;
    if t.len() != CODE { return None; }
    for c in t.bytes() { v = v << 5 | LETTERS.iter().position(|&l| l == match c.to_ascii_uppercase() { b'O' => b'0', b'I' | b'L' => b'1', c => c })? as u64; }
    let a = v >> 2;
    ((a % 251) & 3 == v & 3 && a & 0xFFFF != 0).then(|| SocketAddrV4::new(Ipv4Addr::from_bits((a >> 16) as u32), a as u16))
}

/// Asks a public server (STUN) how the Internet sees this PC.
fn question(id: u64) -> Vec<u8> { [&[0, 1, 0, 0, 0x21, 0x12, 0xA4, 0x42][..], b"NREC", &id.to_le_bytes()].concat() }
fn answer(d: &[u8], id: u64) -> Option<SocketAddrV4> {
    if d.get(..2)? != [1, 1] || d.get(4..20)? != &question(id)[4..] { return None; }
    let mut rest = &d[20..];
    loop {
        let (kind, n) = (u16::from_be_bytes([*rest.first()?, *rest.get(1)?]), u16::from_be_bytes([*rest.get(2)?, *rest.get(3)?]) as usize);
        let v = rest.get(4..4 + n)?;
        // Hidden behind a constant, for the routers that rewrite addresses wherever they see them.
        if let (0x20, [_, 1, p, q, ip @ ..]) = (kind, v) {
            let ip = u32::from_be_bytes(ip.try_into().ok()?) ^ 0x2112_A442;
            return Some(SocketAddrV4::new(Ipv4Addr::from_bits(ip), u16::from_be_bytes([*p, *q]) ^ 0x2112));
        }
        rest = rest.get(4 + n.next_multiple_of(4)..)?;
    }
}

/// Looks for the other player.
pub struct Lobby { socket: UdpSocket, game: u32, id: u64, tick: u32, local: bool, friend: Option<SocketAddrV4>,
    names: Option<mpsc::Receiver<Vec<SocketAddr>>>, servers: Vec<SocketAddr>,
    /// Our own code, once known.
    pub code: Option<String> }
impl Lobby {
    /// On the local network, or through the Internet.
    pub fn open(game: u32, local: bool) -> std::io::Result<Lobby> {
        let socket = if local {
            let mut free = Err(ErrorKind::AddrInUse.into());
            for p in PORTS { free = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, p)); if free.is_ok() { break; } }
            free?
        } else { UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))? };
        socket.set_nonblocking(true)?;
        socket.set_broadcast(true)?;
        let id = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        // Names take time to be found: not in the window's thread.
        let names = (!local).then(|| {
            let (send, names) = mpsc::channel();
            std::thread::spawn(move || for s in ["stun.l.google.com:19302", "stun.cloudflare.com:3478"] {
                let _ = send.send(s.to_socket_addrs().map_or(vec![], |a| a.filter(SocketAddr::is_ipv4).take(1).collect()));
            });
            names
        });
        Ok(Lobby { socket, game, id, tick: 0, local, friend: None, names, servers: vec![], code: None })
    }
    pub fn call(&mut self, friend: SocketAddrV4) { (self.friend, self.tick) = (Some(friend), 0); }
    /// No answer for long: the message to show.
    pub fn trouble(&self) -> Option<&'static str> {
        match (self.local, &self.code, self.friend) {
            (false, None, _) if self.tick > 600 => Some("PAS D'ACCES A INTERNET"),
            (false, _, Some(_)) if self.tick > 1800 => Some("PAS DE LIAISON: VERIFIEZ LES DEUX CODES"),
            _ => None,
        }
    }
    /// To call at each picture; the other player once there.
    pub fn poll(&mut self) -> Option<Peer> {
        if let Some(n) = &self.names { while let Ok(mut l) = n.try_recv() { self.servers.append(&mut l); } }
        let hello = head(self.game, self.id, HELLO);
        if self.tick % 20 == 0 {
            if self.local { for p in PORTS { for ip in [Ipv4Addr::BROADCAST, Ipv4Addr::LOCALHOST] { let _ = self.socket.send_to(&hello, (ip, p)); } } }
            // Both sides call at once: each router then takes the other for an answer.
            if let Some(f) = self.friend { let _ = self.socket.send_to(&hello, f); }
        }
        // Again now and then, so that the router keeps the way open.
        if self.tick % if self.code.is_some() { 600 } else { 60 } == 1 { for s in &self.servers { let _ = self.socket.send_to(&question(self.id), s); } }
        self.tick += 1;
        let mut buf = [0; 512];
        for _ in 0..64 {
            let Some((n, from)) = receive(&self.socket, &mut buf) else { break };
            if self.servers.contains(&from) { if let Some(a) = answer(&buf[..n], self.id) { self.code = Some(code(a)); } continue; }
            let Some((id, kind, _)) = read(&buf[..n], self.game) else { continue };
            // The port may differ from the one in the code, the PC may not.
            if id == self.id || kind == BYE || !self.local && self.friend.is_none_or(|f| from.ip() != *f.ip()) { continue; }
            for _ in 0..3 { let _ = self.socket.send_to(&hello, from); }
            return Some(Peer { port: self.socket.local_addr().ok()?.port(), addr: from, me: (id < self.id) as usize, id: self.id, other: id });
        }
        None
    }
}

#[test]
fn codes_and_answers() {
    let a = SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 77), 51234);
    let c = code(a);
    assert_eq!((decode(&c), decode(&c.to_lowercase())), (Some(a), Some(a)));
    assert!(decode("").is_none() && decode("UUUUUUUUUU").is_none() && decode("ééééé").is_none());
    let mut d = question(7);
    d[0] = 1;
    d.extend([0x80, 0x22, 0, 3, b'a', b'b', b'c', 0, 0, 0x20, 0, 8, 0, 1]);
    d.extend((51234u16 ^ 0x2112).to_be_bytes());
    d.extend((a.ip().to_bits() ^ 0x2112_A442).to_be_bytes());
    assert_eq!((answer(&d, 7), answer(&d, 8)), (Some(a), None));
    for k in 0..d.len() { assert!(answer(&d[..k], 7).is_none()); }
    let p = Peer { port: 5, addr: a.into(), me: 1, id: 9, other: 4 };
    assert_eq!(Peer::from_args(&p.args()), Some(p));
}

/// Two games through a network that loses one packet in four, delays the others and mixes them up.
#[cfg(not(target_arch = "wasm32"))] // see `tests/online.mjs`
#[test]
fn both_games_stay_the_same() {
    // Adds up the buttons A of both pads, differently, as fast as it can.
    let mut prg = vec![0xEA; 0x8000];
    let program = [0xA9, 1, 0x8D, 0x16, 0x40, 0xA9, 0, 0x8D, 0x16, 0x40, 0xAD, 0x16, 0x40, 0x29, 1, 0x65, 0x10, 0x85, 0x10, 0xAD, 0x17, 0x40, 0x29, 1, 0x65, 0x11, 0x2A, 0x85, 0x11, 0x4C, 0, 0x80];
    prg[..program.len()].copy_from_slice(&program);
    prg[0x7FFC..0x7FFE].copy_from_slice(&[0, 0x80]);
    let mut n = Box::new(Nes::new(Box::leak(prg.into_boxed_slice()), &[], 0, 1));
    let table = crate::Table::new(0x8000, &[]);
    let mut miss = table.misses();
    let middle: [UdpSocket; 2] = std::array::from_fn(|_| { let s = UdpSocket::bind("127.0.0.1:0").unwrap(); s.set_nonblocking(true).unwrap(); s });
    // Free ports for both players.
    let ports: Vec<u16> = { let s: Vec<_> = (0..2).map(|_| UdpSocket::bind("0.0.0.0:0").unwrap()).collect(); s.iter().map(|s| s.local_addr().unwrap().port()).collect() };
    let mut links: Vec<Link> = (0..2).map(|k| Link::open(Peer { port: ports[k], addr: middle[k].local_addr().unwrap(), me: k, id: k as u64, other: 1 - k as u64 }, 42).unwrap()).collect();
    let mut games = [n.clone(), n.clone()];
    let (mut late, mut seed, mut guessed) = (vec![], 1u32, 0);
    for t in 0..900u32 {
        for k in 0..2 {
            // The second one starts later.
            if k == 1 && t < 15 { continue; }
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            match links[k].turn((seed >> 20) as u8 & 1) {
                Turn::Go => {
                    links[k].settle(&mut games[k], |n| n.run_frame(&table, &mut miss));
                    n.clone_from(&games[k]);
                    for p in links[k].guesses() { n.pad = p; n.run_frame(&table, &mut miss); guessed += 1; }
                }
                Turn::Wait => {}
                other => panic!("{other:?} a l'image {t}"),
            }
            let mut buf = [0; 512];
            while let Some((n, _)) = receive(&middle[k], &mut buf) {
                seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                if seed >> 16 & 3 != 0 { late.push((t + 1 + (seed >> 20 & 3), k, buf[..n].to_vec())); }
            }
        }
        late.retain(|(at, k, d)| { if *at <= t { middle[1 - k].send_to(d, ("127.0.0.1", ports[1 - k])).unwrap(); } *at > t });
        // Gives the system time to deliver.
        std::thread::sleep(Duration::from_millis(1));
    }
    let (a, b) = (&links[0], &links[1]);
    let same = a.sums.len().min(b.sums.len());
    assert!(same >= 10 && a.sums[..same] == b.sums[..same] && guessed > 100, "{same} comparaisons, {guessed} images devinees");
    assert!(a.sums.windows(2).any(|w| w[0] != w[1]));
    assert!(a.mine.len().abs_diff(b.mine.len()) <= GUESSED);
    // One leaves: the other is told.
    drop(links.pop());
    std::thread::sleep(Duration::from_millis(20));
    let mut buf = [0; 512];
    while let Some((n, _)) = receive(&middle[1], &mut buf) { middle[0].send_to(&buf[..n], ("127.0.0.1", ports[0])).unwrap(); }
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(links[0].turn(0), Turn::Gone);
}
