use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use tokio::time::{sleep, timeout};

use crate::link::Link;

const TARGETS: [SocketAddrV4; 2] = [
    SocketAddrV4::new(Ipv4Addr::new(1, 1, 1, 1), 443),
    SocketAddrV4::new(Ipv4Addr::new(8, 8, 8, 8), 443),
];
const INTERVAL: Duration = Duration::from_millis(500);
const RETRY_INTERVAL: Duration = Duration::from_millis(100);
const PROBE_TIMEOUT: Duration = Duration::from_millis(600);
const SECOND_TARGET_DELAY: Duration = Duration::from_millis(200);

pub async fn run(links: [Arc<Link>; 2]) {
    let [first, second] = &links;
    let mut meters = [Meter::new(), Meter::new()];
    let [first_meter, second_meter] = &mut meters;
    loop {
        tokio::join!(check(first, first_meter), check(second, second_meter));
        drop_if_replaceable(first, second);
        drop_if_replaceable(second, first);
        let failing = links
            .iter()
            .any(|link| link.health().alive() && !link.health().usable());
        sleep(if failing { RETRY_INTERVAL } else { INTERVAL }).await;
    }
}

struct Meter {
    received: u64,
    sent: u64,
    at: Instant,
}

impl Meter {
    fn new() -> Self {
        Self {
            received: 0,
            sent: 0,
            at: Instant::now(),
        }
    }

    fn sample(&mut self, link: &Link) -> u64 {
        let current = Self {
            received: link.received.load(Relaxed),
            sent: link.sent.load(Relaxed),
            at: Instant::now(),
        };
        let moved = current.received - self.received + current.sent - self.sent;
        let elapsed = current.at.duration_since(self.at).as_secs_f64();
        *self = current;
        (moved as f64 / elapsed.max(0.001)) as u64
    }
}

async fn check(link: &Link, meter: &mut Meter) {
    link.refresh_index();
    let received = link.received.load(Relaxed);
    let latency = probe(link).await;
    let now_received = link.received.load(Relaxed);
    link.set_rate(meter.sample(link));

    let was_alive = link.health().alive();
    link.observe(latency, now_received > received);
    match (was_alive, link.health().alive()) {
        (true, false) => tracing::warn!(link = link.name(), "link caiu"),
        (false, true) => tracing::info!(link = link.name(), "link no ar"),
        _ => {}
    }
}

async fn probe(link: &Link) -> Option<Duration> {
    let started = Instant::now();
    let attempt = async {
        let backup = async {
            sleep(SECOND_TARGET_DELAY).await;
            link.connect(TARGETS[1]).await
        };
        let main = link.connect(TARGETS[0]);
        tokio::pin!(main, backup);
        tokio::select! {
            result = &mut main => match result {
                Ok(stream) => Ok(stream),
                Err(_) => backup.await,
            },
            result = &mut backup => match result {
                Ok(stream) => Ok(stream),
                Err(_) => main.await,
            },
        }
    };
    match timeout(PROBE_TIMEOUT, attempt).await {
        Ok(Ok(_)) => Some(started.elapsed()),
        _ => None,
    }
}

fn drop_if_replaceable(link: &Link, other: &Link) {
    if !link.health().alive() && other.health().usable() && link.active() > 0 {
        tracing::warn!(
            link = link.name(),
            conexoes = link.active(),
            "migrando conexões"
        );
        link.drop_connections();
    }
}
