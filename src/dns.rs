use std::collections::HashMap;
use std::io;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::net::lookup_host;
use tokio::time::{sleep, timeout};

use crate::link::Link;

pub const SERVERS: [Ipv4Addr; 2] = [Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)];
pub const PORT: u16 = 53;
const SYSTEM_HEAD_START: Duration = Duration::from_millis(50);
const DIRECT_TIMEOUT: Duration = Duration::from_secs(1);
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);
const REUSE: Duration = Duration::from_secs(600);
const MAX_KNOWN: usize = 4096;
const TYPE_A: [u8; 2] = [0, 1];

#[derive(Default)]
pub struct Resolver {
    known: Mutex<HashMap<String, (Vec<Ipv4Addr>, Instant)>>,
}

impl Resolver {
    pub async fn resolve(&self, host: &str, links: &[Arc<Link>; 2]) -> io::Result<Vec<Ipv4Addr>> {
        if links.iter().any(|link| !link.usable()) {
            let known = self.known().get(host).cloned();
            if let Some((addresses, _)) = known.filter(|(_, at)| at.elapsed() < REUSE) {
                return Ok(addresses);
            }
        }
        let addresses = resolve(host, links).await?;
        let mut known = self.known();
        if known.len() >= MAX_KNOWN {
            known.retain(|_, (_, at)| at.elapsed() < REUSE);
            if known.len() >= MAX_KNOWN {
                known.clear();
            }
        }
        known.insert(host.to_owned(), (addresses.clone(), Instant::now()));
        Ok(addresses)
    }

    fn known(&self) -> MutexGuard<'_, HashMap<String, (Vec<Ipv4Addr>, Instant)>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

async fn resolve(host: &str, links: &[Arc<Link>; 2]) -> io::Result<Vec<Ipv4Addr>> {
    let system = async {
        let addresses = lookup_host((host, 0)).await?;
        Ok(addresses
            .filter_map(|address| match address.ip() {
                std::net::IpAddr::V4(ip) => Some(ip),
                std::net::IpAddr::V6(_) => None,
            })
            .collect())
    };
    let direct = async {
        loop {
            sleep(SYSTEM_HEAD_START).await;
            let [first, second] = links;
            let healthy = match (first.usable(), second.usable()) {
                (true, false) => first,
                (false, true) => second,
                _ => continue,
            };
            match ask(host, healthy).await {
                Ok(addresses) if !addresses.is_empty() => return Ok(addresses),
                _ => {}
            }
        }
    };
    timeout(LOOKUP_TIMEOUT, async {
        tokio::select! {
            biased;
            result = system => result,
            result = direct => result,
        }
    })
    .await?
}

async fn ask(host: &str, link: &Link) -> io::Result<Vec<Ipv4Addr>> {
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| (now.subsec_nanos() / 100) as u16);
    let socket = link.datagram().await?;
    socket.connect((SERVERS[0], PORT)).await?;
    socket.send(&query(id, host)).await?;
    let mut buffer = [0; 1500];
    let length = timeout(DIRECT_TIMEOUT, socket.recv(&mut buffer)).await??;
    Ok(addresses(&buffer[..length], id).unwrap_or_default())
}

pub fn query(id: u16, host: &str) -> Vec<u8> {
    let mut packet = id.to_be_bytes().to_vec();
    packet.extend([1, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    for label in host.split('.').filter(|label| !label.is_empty()) {
        let label = &label.as_bytes()[..label.len().min(63)];
        packet.push(label.len() as u8);
        packet.extend(label);
    }
    packet.push(0);
    packet.extend(TYPE_A);
    packet.extend([0, 1]);
    packet
}

fn addresses(packet: &[u8], id: u16) -> Option<Vec<Ipv4Addr>> {
    if packet.get(..2)? != id.to_be_bytes() {
        return None;
    }
    let answers = u16::from_be_bytes([*packet.get(6)?, *packet.get(7)?]);
    let mut at = skip_name(packet, 12)? + 4;
    let mut found = Vec::new();
    for _ in 0..answers {
        at = skip_name(packet, at)?;
        let header = packet.get(at..at + 10)?;
        let length = usize::from(u16::from_be_bytes([header[8], header[9]]));
        let data = packet.get(at + 10..at + 10 + length)?;
        if let (true, Ok(octets)) = (header[..2] == TYPE_A, <[u8; 4]>::try_from(data)) {
            found.push(octets.into());
        }
        at += 10 + length;
    }
    Some(found)
}

fn skip_name(packet: &[u8], mut at: usize) -> Option<usize> {
    loop {
        match *packet.get(at)? {
            0 => return Some(at + 1),
            length if length >= 0xC0 => return Some(at + 2),
            length => at += 1 + usize::from(length),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_addresses_after_cname_and_rejects_bad_packets() {
        let mut packet = query(7, "a.com");
        packet[7] = 2;
        packet.extend([0xC0, 12, 0, 5, 0, 1, 0, 0, 0, 9, 0, 2, 0xC0, 12]);
        packet.extend([0xC0, 12, 0, 1, 0, 1, 0, 0, 0, 9, 0, 4, 9, 8, 7, 6]);
        assert_eq!(addresses(&packet, 7), Some(vec![Ipv4Addr::new(9, 8, 7, 6)]));
        assert_eq!(addresses(&packet, 8), None);
        for length in 0..packet.len() {
            assert_eq!(addresses(&packet[..length], 7), None);
        }
    }
}
