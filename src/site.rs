use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

const DOWNLOAD_RATE: f64 = 3_000_000.0;
const RATE_WINDOW: Duration = Duration::from_secs(1);
const RATE_VALIDITY: Duration = Duration::from_secs(3);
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
    traffic: Mutex<Traffic>,
    address_bound: bool,
}

#[derive(Default)]
struct Traffic {
    window: Option<(Instant, u64)>,
    downloaded_at: Option<Instant>,
}

impl Site {
    pub fn new(name: &str) -> Self {
        Self {
            address_bound: name == YOUTUBE,
            ..Self::default()
        }
    }

    pub fn count(&self, bytes: u64, now: Instant) {
        let mut traffic = self.traffic.lock().unwrap_or_else(PoisonError::into_inner);
        let (start, total) = traffic.window.get_or_insert((now, 0));
        *total += bytes;
        let elapsed = now.duration_since(*start);
        if elapsed >= RATE_WINDOW {
            let rate = *total as f64 / elapsed.as_secs_f64();
            traffic.window = Some((now, 0));
            if rate >= DOWNLOAD_RATE {
                traffic.downloaded_at = Some(now);
            }
        }
    }

    pub fn may_spread(&self, now: Instant) -> bool {
        let traffic = self.traffic.lock().unwrap_or_else(PoisonError::into_inner);
        !self.address_bound
            && traffic
                .downloaded_at
                .is_some_and(|at| now.duration_since(at) < RATE_VALIDITY)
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

    #[test]
    fn spreads_only_while_downloading_fast() {
        let start = Instant::now();
        let (fast, slow) = (Site::new("a.com"), Site::new("b.com"));
        let youtube = Site::new(YOUTUBE);
        for tick in 0..=10 {
            let now = start + Duration::from_millis(100 * tick);
            fast.count(1_000_000, now);
            youtube.count(1_000_000, now);
            slow.count(10_000, now);
        }
        let end = start + RATE_WINDOW;
        assert!(fast.may_spread(end));
        assert!(!fast.may_spread(end + RATE_VALIDITY));
        assert!(!slow.may_spread(end) && !youtube.may_spread(end));
    }
}
