use std::collections::HashMap;
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::dns::Resolver;
use crate::link::Link;
use crate::site::{Site, is_bulk, site_name};
use crate::win;

const AFFINITY: Duration = Duration::from_secs(600);
const MAX_AFFINITIES: usize = 4096;
const HEDGE_DELAY: Duration = Duration::from_millis(120);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_ADDRESSES: usize = 3;
const SLOW_LOOKUP: Duration = Duration::from_secs(1);
const INTERNET: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);
const NO_LINK: usize = usize::MAX;
const COST_STEP: u32 = 10;

pub struct Router {
    links: [Arc<Link>; 2],
    system: Arc<Link>,
    affinities: Mutex<HashMap<String, Affinity>>,
    resolver: Resolver,
    bulk_turn: AtomicUsize,
    game_link: AtomicUsize,
}

struct Affinity {
    link: usize,
    used: Instant,
    site: Arc<Site>,
}

pub struct Route {
    pub stream: TcpStream,
    pub link: Arc<Link>,
    pub site: Arc<Site>,
}

impl Router {
    pub fn new(links: [Arc<Link>; 2]) -> Self {
        Self {
            links,
            system: Arc::new(Link::system()),
            affinities: Mutex::default(),
            resolver: Resolver::default(),
            bulk_turn: AtomicUsize::new(0),
            game_link: AtomicUsize::new(NO_LINK),
        }
    }

    pub fn describe(&self) -> String {
        let links: String = self
            .links
            .iter()
            .map(|link| link.describe() + "\n")
            .collect();
        match self.links.get(self.game_link.load(Relaxed)) {
            Some(link) => format!("{links}modo jogo: {} livre para o jogo\n", link.name()),
            None => links,
        }
    }

    pub fn reserve_for_game(&self, running: bool) {
        let index = win::best_interface(INTERNET).filter(|_| running);
        let link = index
            .and_then(|index| self.links.iter().position(|link| link.index() == index))
            .unwrap_or(NO_LINK);
        if self.game_link.swap(link, Relaxed) != link {
            tracing::info!(ativo = link != NO_LINK, "modo jogo");
        }
    }

    pub async fn dial(&self, host: &str, port: u16) -> io::Result<Route> {
        let started = Instant::now();
        let addresses = match host.parse() {
            Ok(ip) => vec![ip],
            Err(_) => self.resolver.resolve(host, &self.links).await?,
        };
        let resolved = started.elapsed();
        if resolved > SLOW_LOOKUP {
            tracing::info!(ms = resolved.as_millis() as u64, "DNS lento");
        }
        let mut last_error = io::Error::from(io::ErrorKind::AddrNotAvailable);
        for ip in addresses.into_iter().take(MAX_ADDRESSES) {
            let address = SocketAddrV4::new(ip, port);
            let attempt = async {
                if self.belongs_to_system(ip) {
                    Ok(Route {
                        stream: self.system.connect(address).await?,
                        link: self.system.clone(),
                        site: Arc::default(),
                    })
                } else {
                    self.dial_balanced(site_name(host), address).await
                }
            };
            match timeout(CONNECT_TIMEOUT, attempt).await {
                Ok(Ok(route)) => return Ok(route),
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

    async fn dial_balanced(&self, name: &str, address: SocketAddrV4) -> io::Result<Route> {
        let (chosen, site) = if is_bulk(name, address.port()) {
            (self.next_bulk_link(), Arc::new(Site::new(name)))
        } else {
            self.choose(name, Instant::now())
        };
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
            self.move_site(name, winner);
        }
        Ok(Route {
            stream,
            link: self.links[winner].clone(),
            site,
        })
    }

    fn choose(&self, name: &str, now: Instant) -> (usize, Arc<Site>) {
        let mut affinities = self
            .affinities
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if affinities.len() >= MAX_AFFINITIES {
            affinities.retain(|_, affinity| now.duration_since(affinity.used) < AFFINITY);
            if affinities.len() >= MAX_AFFINITIES {
                affinities.clear();
            }
        }
        let best = self.least_loaded();
        let known = affinities
            .get_mut(name)
            .filter(|affinity| now.duration_since(affinity.used) < AFFINITY);
        if let Some(affinity) = known {
            affinity.used = now;
            if !self.links[affinity.link].alive() {
                affinity.link = best;
            }
            let avoid = affinity.site.may_spread(now) || !self.links[affinity.link].usable();
            let link = if avoid { best } else { affinity.link };
            return (link, affinity.site.clone());
        }
        let site = Arc::new(Site::new(name));
        let affinity = Affinity {
            link: best,
            used: now,
            site: site.clone(),
        };
        affinities.insert(name.to_owned(), affinity);
        (best, site)
    }

    fn next_bulk_link(&self) -> usize {
        let turn = self.bulk_turn.fetch_add(1, Relaxed) % 2;
        let avoid = turn == self.game_link.load(Relaxed) && self.links[1 - turn].usable();
        if avoid || !self.links[turn].usable() {
            1 - turn
        } else {
            turn
        }
    }

    fn least_loaded(&self) -> usize {
        let game_link = self.game_link.load(Relaxed);
        let rank = |at: usize| {
            let link = &self.links[at];
            let cost = link.cost() / COST_STEP;
            (!link.usable(), at == game_link, cost, link.active())
        };
        usize::from(rank(1) < rank(0))
    }

    fn move_site(&self, name: &str, link: usize) {
        let mut affinities = self
            .affinities
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(affinity) = affinities.get_mut(name) {
            affinity.link = link;
        }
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
    use crate::win::Adapter;

    fn router() -> Router {
        let links = ["a", "b"].map(|name| Arc::new(Link::interface(name)));
        for link in &links {
            (0..3).for_each(|_| link.reply(0, Duration::from_millis(10), Instant::now()));
        }
        Router::new(links)
    }

    fn pick(router: &Router, name: &str) -> usize {
        router.choose(name, Instant::now()).0
    }

    fn congest(link: &Link) {
        (0..20).for_each(|_| link.reply(0, Duration::from_millis(120), Instant::now()));
    }

    #[test]
    fn new_site_avoids_congested_link() {
        let router = router();
        congest(&router.links[0]);
        let _busy = router.links[1].track();
        assert_eq!(pick(&router, "um.com"), 1);
    }

    #[test]
    fn spreads_sites_by_active_connections() {
        let router = router();
        assert_eq!(pick(&router, "um.com"), 0);
        let _busy = router.links[0].track();
        assert_eq!(pick(&router, "dois.com"), 1);
    }

    #[test]
    fn light_site_keeps_link_until_affinity_expires() {
        let router = router();
        assert_eq!(pick(&router, "banco.com"), 0);
        congest(&router.links[0]);
        assert_eq!(pick(&router, "banco.com"), 0);
        assert_eq!(router.choose("banco.com", Instant::now() + AFFINITY).0, 1);
    }

    #[test]
    fn heavy_site_uses_both_links_when_its_link_is_busy() {
        let router = router();
        for (name, expected) in [("downloads.com", 1), ("youtube.com", 0)] {
            let (_, site) = router.choose(name, Instant::now());
            router.move_site(name, 0);
            site.count(1, Instant::now() - Duration::from_secs(1));
            site.count(100_000_000, Instant::now());
            congest(&router.links[0]);
            assert_eq!(pick(&router, name), expected);
        }
    }

    #[test]
    fn bulk_connections_alternate_and_skip_failed_link() {
        let router = router();
        let turns: Vec<_> = (0..4).map(|_| router.next_bulk_link()).collect();
        assert_eq!(turns, [0, 1, 0, 1]);
        router.links[0].check(None, Instant::now());
        assert_eq!([router.next_bulk_link(), router.next_bulk_link()], [1, 1]);
    }

    #[test]
    fn game_mode_keeps_new_traffic_off_the_game_link() {
        let router = router();
        router.game_link.store(0, Relaxed);
        congest(&router.links[1]);
        assert_eq!(pick(&router, "site.com"), 1);
        assert_eq!([router.next_bulk_link(), router.next_bulk_link()], [1, 1]);
        router.links[1].check(None, Instant::now());
        assert_eq!(pick(&router, "outro.com"), 0);
        assert_eq!([router.next_bulk_link(), router.next_bulk_link()], [0, 0]);
    }

    #[test]
    fn leaves_disconnected_adapter_at_once() {
        let router = router();
        assert_eq!(pick(&router, "site.com"), 0);
        let adapter = Adapter {
            connected: false,
            bytes: 0,
        };
        router.links[0].check(Some(adapter), Instant::now());
        assert_eq!(pick(&router, "site.com"), 1);
    }

    #[test]
    fn local_and_vpn_ranges_use_system_route() {
        for ip in ["10.0.0.1", "192.168.0.1", "127.0.0.1", "100.64.0.1"] {
            assert!(is_local(ip.parse().unwrap()));
        }
        assert!(!is_local("8.8.8.8".parse().unwrap()));
    }
}
