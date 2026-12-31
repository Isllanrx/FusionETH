use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

const HEAVY_BYTES: u64 = 20_000_000;
const HEAVY_CONNECTIONS: usize = 4;
const SPEED_TEST_PORT: u16 = 8080;
const BULK_SITES: [&str; 4] = [
    "ooklaserver.net",
    "nflxvideo.net",
    "steamcontent.com",
    "windowsupdate.com",
];
const YOUTUBE: &str = "youtube.com";

#[derive(Default)]
pub struct Site {
    pub active: AtomicUsize,
    pub bytes: AtomicU64,
    address_bound: bool,
}

impl Site {
    pub fn new(name: &str) -> Self {
        Self {
            address_bound: name == YOUTUBE,
            ..Self::default()
        }
    }

    pub fn may_spread(&self) -> bool {
        !self.address_bound
            && self.active.load(Relaxed) >= HEAVY_CONNECTIONS
            && self.bytes.load(Relaxed) >= HEAVY_BYTES
    }
}

pub fn is_bulk(site: &str, port: u16) -> bool {
    port == SPEED_TEST_PORT || BULK_SITES.contains(&site)
}

pub fn site_name(host: &str) -> &str {
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return host;
    }
    let mut dots = host.rmatch_indices('.').map(|(at, _)| at);
    let (Some(top), Some(second)) = (dots.next(), dots.next()) else {
        return host;
    };
    let (suffix, label) = (&host[top + 1..], &host[second + 1..top]);
    let shared = matches!(
        label,
        "com" | "net" | "org" | "gov" | "edu" | "co" | "jus" | "leg"
    );
    let start = if suffix.len() == 2 && shared {
        dots.next().map_or(0, |third| third + 1)
    } else {
        second + 1
    };
    match &host[start..] {
        "googlevideo.com" | "ytimg.com" | "youtu.be" => YOUTUBE,
        site => site,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_hosts_of_the_same_site() {
        for (host, site) in [
            ("auth.banco.com.br", "banco.com.br"),
            ("banco.com.br", "banco.com.br"),
            ("sso.acesso.gov.br", "acesso.gov.br"),
            ("cdn.a.exemplo.com", "exemplo.com"),
            ("rr3---sn-x.googlevideo.com", "youtube.com"),
            ("1.2.3.4", "1.2.3.4"),
            ("exemplo.com", "exemplo.com"),
        ] {
            assert_eq!(site_name(host), site);
        }
    }

    #[test]
    fn recognizes_bulk_transfers() {
        assert!(is_bulk("provedor.com.br", 8080));
        assert!(is_bulk(site_name("a.1.oca.nflxvideo.net"), 443));
        assert!(!is_bulk("banco.com.br", 443));
    }
}
