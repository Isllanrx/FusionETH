use std::collections::HashMap;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::net::{TcpStream, lookup_host};
use tokio::time::timeout;

use crate::link::Link;
use crate::win;

const AFFINITY: Duration = Duration::from_secs(600);
const MAX_AFFINITIES: usize = 4096;
const HEDGE_DELAY: Duration = Duration::from_millis(250);
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_ADDRESSES: usize = 3;

pub struct Router {
    links: [Arc<Link>; 2],
    system: Arc<Link>,
    affinities: Mutex<HashMap<String, (usize, Instant)>>,
}

impl Router {
    pub fn new(links: [Arc<Link>; 2]) -> Self {
        Self {
            links,
            system: Arc::new(Link::system()),
            affinities: Mutex::default(),
        }
    }

    pub fn describe(&self) -> String {
        self.links
            .iter()
            .map(|link| link.describe() + "\n")
            .collect()
    }

    pub async fn dial(&self, host: &str, port: u16) -> io::Result<(TcpStream, Arc<Link>)> {
        let addresses: Vec<SocketAddrV4> = timeout(LOOKUP_TIMEOUT, lookup_host((host, port)))
            .await??
            .filter_map(|address| match address {
                SocketAddr::V4(v4) => Some(v4),
                SocketAddr::V6(_) => None,
            })
            .take(MAX_ADDRESSES)
            .collect();
        let mut last_error = io::Error::from(io::ErrorKind::AddrNotAvailable);
        for address in addresses {
            let attempt = async {
                if self.belongs_to_system(*address.ip()) {
                    let stream = self.system.connect(address).await?;
                    Ok((stream, self.system.clone()))
                } else {
                    self.dial_balanced(host, address).await
                }
            };
            match timeout(CONNECT_TIMEOUT, attempt).await {
                Ok(Ok(connected)) => return Ok(connected),
                Ok(Err(error)) => last_error = error,
                Err(elapsed) => last_error = elapsed.into(),
            }
        }
        Err(last_error)
    }

    fn belongs_to_system(&self, ip: Ipv4Addr) -> bool {
        is_local(ip)
            || win::best_interface(ip)
                .is_some_and(|best| self.links.iter().all(|link| link.index() != best))
    }

    async fn dial_balanced(
        &self,
        host: &str,
        address: SocketAddrV4,
    ) -> io::Result<(TcpStream, Arc<Link>)> {
        let chosen = self.choose(host, Instant::now());
        let other = 1 - chosen;
        let main = self.links[chosen].connect(address);
        tokio::pin!(main);
        let (stream, winner) = match timeout(HEDGE_DELAY, &mut main).await {
            Ok(Ok(stream)) => (stream, chosen),
            Ok(Err(_)) => (self.links[other].connect(address).await?, other),
            Err(_) => {
                let backup = self.links[other].connect(address);
                tokio::pin!(backup);
                tokio::select! {
                    result = &mut main => match result {
                        Ok(stream) => (stream, chosen),
                        Err(_) => (backup.await?, other),
                    },
                    result = &mut backup => match result {
                        Ok(stream) => (stream, other),
                        Err(_) => (main.await?, chosen),
                    },
                }
            }
        };
        if winner != chosen {
            self.remember(host, winner, Instant::now());
        }
        Ok((stream, self.links[winner].clone()))
    }

    fn choose(&self, host: &str, now: Instant) -> usize {
        let remembered = self
            .affinities
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(host)
            .filter(|(_, used)| now.duration_since(*used) < AFFINITY)
            .map(|(link, _)| *link);
        let chosen = remembered
            .filter(|link| self.links[*link].health().usable())
            .unwrap_or_else(|| self.least_loaded());
        self.remember(host, chosen, now);
        chosen
    }

    fn least_loaded(&self) -> usize {
        let cost = |link: &Link| (!link.health().usable(), link.load());
        usize::from(cost(&self.links[1]) < cost(&self.links[0]))
    }

    fn remember(&self, host: &str, link: usize, now: Instant) {
        let mut affinities = self
            .affinities
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if affinities.len() >= MAX_AFFINITIES {
            affinities.retain(|_, (_, used)| now.duration_since(*used) < AFFINITY);
            if affinities.len() >= MAX_AFFINITIES {
                affinities.clear();
            }
        }
        affinities.insert(host.to_owned(), (link, now));
    }
}

fn is_local(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || (a == 100 && (64..128).contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn router() -> Router {
        let links = ["a", "b"].map(|name| Arc::new(Link::interface(name)));
        for link in &links {
            (0..3).for_each(|_| link.observe(Some(Duration::ZERO), false));
        }
        Router::new(links)
    }

    #[test]
    fn spreads_hosts_by_active_connections() {
        let router = router();
        let first = router.choose("um.com", Instant::now());
        let _busy = router.links[first].track();
        assert_ne!(first, router.choose("dois.com", Instant::now()));
    }

    #[test]
    fn keeps_host_on_same_link_until_affinity_expires() {
        let router = router();
        let now = Instant::now();
        assert_eq!(router.choose("banco.com", now), 0);
        let _busy = router.links[0].track();
        assert_eq!(router.choose("banco.com", now), 0);
        assert_eq!(router.choose("banco.com", now + AFFINITY), 1);
    }

    #[test]
    fn leaves_failing_link_at_first_failure() {
        let router = router();
        assert_eq!(router.choose("site.com", Instant::now()), 0);
        router.links[0].observe(None, false);
        assert_eq!(router.choose("site.com", Instant::now()), 1);
    }

    #[test]
    fn local_and_vpn_ranges_use_system_route() {
        for ip in ["10.0.0.1", "192.168.0.1", "127.0.0.1", "100.64.0.1"] {
            assert!(is_local(ip.parse().unwrap()));
        }
        assert!(!is_local("8.8.8.8".parse().unwrap()));
    }
}
