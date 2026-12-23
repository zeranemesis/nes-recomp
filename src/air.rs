//! A network and a clock for WebAssembly, which has neither: packets are lost, late and mixed up as asked.
use std::{io::{Error, ErrorKind, Result}, net::{Ipv4Addr, SocketAddr, ToSocketAddrs}, time::Duration};

/// Pictures since the beginning, packets lost out of 100, and pictures the others take: at least, and at most in addition.
pub static mut NOW: u32 = 0;
pub static mut WEATHER: [u32; 3] = [0; 3];
static mut FLYING: Vec<(u32, SocketAddr, SocketAddr, Vec<u8>)> = vec![];
static mut SEED: u32 = 1;
pub fn chance(n: u32) -> u32 { unsafe { SEED = SEED.wrapping_mul(1103515245).wrapping_add(12345); (SEED >> 16) % n.max(1) } }
pub fn clear(weather: [u32; 3]) { unsafe { (NOW, WEATHER, SEED) = (0, weather, 1); FLYING = vec![]; } }

#[derive(Clone, Copy)]
pub struct Instant(u32);
impl Instant {
    pub fn now() -> Instant { unsafe { Instant(NOW) } }
    pub fn elapsed(&self) -> Duration { unsafe { Duration::from_millis((NOW - self.0) as u64 * 1000 / 60) } }
}
pub struct UdpSocket(SocketAddr);
impl UdpSocket {
    pub fn bind((_, port): (Ipv4Addr, u16)) -> Result<UdpSocket> { Ok(UdpSocket((Ipv4Addr::LOCALHOST, port).into())) }
    pub fn local_addr(&self) -> Result<SocketAddr> { Ok(self.0) }
    pub fn set_nonblocking(&self, _: bool) -> Result<()> { Ok(()) }
    pub fn set_broadcast(&self, _: bool) -> Result<()> { Ok(()) }
    pub fn send_to(&self, d: &[u8], to: impl ToSocketAddrs) -> Result<usize> {
        let to = to.to_socket_addrs()?.next().ok_or(ErrorKind::InvalidInput)?;
        unsafe { if chance(100) >= WEATHER[0] { FLYING.push((NOW + WEATHER[1] + chance(WEATHER[2] + 1), self.0, to, d.to_vec())); } }
        Ok(d.len())
    }
    pub fn recv_from(&self, buf: &mut [u8]) -> Result<(usize, SocketAddr)> {
        unsafe {
            let k = FLYING.iter().position(|p| p.0 <= NOW && p.2 == self.0).ok_or(Error::from(ErrorKind::WouldBlock))?;
            let (_, from, _, d) = FLYING.remove(k);
            buf[..d.len()].copy_from_slice(&d);
            Ok((d.len(), from))
        }
    }
}
