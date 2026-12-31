use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::net::UdpSocket;
use tokio::sync::watch;
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};

use crate::link::Link;
use crate::{dns, win};

const INTERVAL: Duration = Duration::from_millis(100);
const CONFIRM_INTERVAL: Duration = Duration::from_millis(25);
const CONFIRM_TIMEOUT: Duration = Duration::from_millis(500);
const CONFIRM_PORT: u16 = 443;
const PENDING: usize = 64;

pub async fn run(links: [Arc<Link>; 2]) -> io::Result<()> {
    let changes = win::watch_network_changes()?;
    let [first, second] = &links;
    tokio::join!(
        watch_link(first, second, changes.clone()),
        watch_link(second, first, changes),
    );
    Ok(())
}

async fn watch_link(link: &Arc<Link>, other: &Link, mut changes: watch::Receiver<u64>) {
    loop {
        link.refresh_index();
        if let Ok(socket) = link.datagram().await {
            probe(link, other, &socket, &mut changes).await;
        }
        evaluate(link, other);
        sleep(INTERVAL).await;
    }
}

async fn probe(
    link: &Arc<Link>,
    other: &Link,
    socket: &UdpSocket,
    changes: &mut watch::Receiver<u64>,
) {
    let index = link.index();
    let mut pending = [None::<(u16, Instant)>; PENDING];
    let mut sequence = 0u16;
    let mut buffer = [0; 1500];
    let mut ticker = interval(INTERVAL);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut confirmation = interval(CONFIRM_INTERVAL);
    confirmation.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut attempt = 0usize;
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                if link.refresh_index() != index {
                    return;
                }
                sequence = sequence.wrapping_add(1);
                pending[usize::from(sequence) % PENDING] = Some((sequence, Instant::now()));
                let server = dns::SERVERS[usize::from(sequence) % dns::SERVERS.len()];
                let query = dns::query(sequence, "");
                if let Err(error) = socket.send_to(&query, (server, dns::PORT)).await {
                    tracing::debug!(link = link.name(), %error, "sonda não enviada");
                }
                if !link.alive() {
                    tokio::spawn(confirm(link.clone(), server));
                }
                evaluate(link, other);
            }
            _ = confirmation.tick() => {
                if link.doubtful() {
                    attempt = attempt.wrapping_add(1);
                    let server = dns::SERVERS[attempt % dns::SERVERS.len()];
                    tokio::spawn(confirm(link.clone(), server));
                    evaluate(link, other);
                }
            }
            Ok(()) = changes.changed() => evaluate(link, other),
            result = socket.recv_from(&mut buffer) => match result {
                Ok((length, from)) if length >= 2 && is_server(from) => {
                    let id = u16::from_be_bytes([buffer[0], buffer[1]]);
                    let slot = &mut pending[usize::from(id) % PENDING];
                    if let Some((_, sent)) = slot.take_if(|(expected, _)| *expected == id) {
                        let now = Instant::now();
                        announce_return(link, || {
                        link.reply(usize::from(id) % dns::SERVERS.len(), now.duration_since(sent), now);
                        });
                    }
                }
                Ok(_) => {}
                Err(_) => sleep(Duration::from_millis(10)).await,
            },
        }
    }
}

async fn confirm(link: Arc<Link>, server: Ipv4Addr) {
    let address = SocketAddrV4::new(server, CONFIRM_PORT);
    if let Ok(Ok(_)) = timeout(CONFIRM_TIMEOUT, link.connect(address)).await {
        announce_return(&link, || link.answered(Instant::now()));
    }
}

fn announce_return(link: &Link, observe: impl FnOnce()) {
    let was_alive = link.alive();
    observe();
    if !was_alive && link.alive() {
        tracing::info!(link = link.name(), "link no ar");
    }
}

fn is_server(address: SocketAddr) -> bool {
    dns::SERVERS
        .iter()
        .any(|server: &Ipv4Addr| address.ip() == *server)
}

fn evaluate(link: &Link, other: &Link) {
    let was_alive = link.alive();
    link.check(win::adapter(link.index()), Instant::now());
    if was_alive && !link.alive() {
        tracing::warn!(link = link.name(), conexoes = link.active(), "link caiu");
    }
    if !link.alive() && link.active() > 0 && other.usable() {
        link.drop_connections();
    }
}
