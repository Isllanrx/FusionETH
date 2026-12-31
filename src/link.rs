use std::io;
use std::net::{SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::net::{TcpSocket, TcpStream};
use tokio::sync::watch;

use crate::health::Health;
use crate::win;

pub struct Link {
    name: String,
    system_route: bool,
    index: AtomicU32,
    health: Mutex<Health>,
    latency_ms: AtomicU32,
    pub received: AtomicU64,
    pub sent: AtomicU64,
    rate: AtomicU64,
    active: AtomicUsize,
    drops: watch::Sender<u64>,
}

pub struct ActiveGuard<'a>(&'a Link);

impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Relaxed);
    }
}

impl Link {
    pub fn interface(name: &str) -> Self {
        let link = Self::new(name, false);
        link.refresh_index();
        link
    }

    pub fn system() -> Self {
        Self::new("sistema", true)
    }

    fn new(name: &str, system_route: bool) -> Self {
        Self {
            name: name.to_owned(),
            system_route,
            index: AtomicU32::new(0),
            health: Mutex::default(),
            latency_ms: AtomicU32::new(0),
            received: AtomicU64::new(0),
            sent: AtomicU64::new(0),
            rate: AtomicU64::new(0),
            active: AtomicUsize::new(0),
            drops: watch::Sender::new(0),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn index(&self) -> u32 {
        self.index.load(Relaxed)
    }

    pub fn refresh_index(&self) {
        self.index
            .store(win::interface_index(&self.name).unwrap_or(0), Relaxed);
    }

    pub async fn connect(&self, address: SocketAddrV4) -> io::Result<TcpStream> {
        let socket = TcpSocket::new_v4()?;
        if !self.system_route {
            match self.index() {
                0 => return Err(io::ErrorKind::NetworkUnreachable.into()),
                index => win::bind_to_interface(&socket, index)?,
            }
        }
        let stream = socket.connect(SocketAddr::V4(address)).await?;
        stream.set_nodelay(true)?;
        Ok(stream)
    }

    pub fn health(&self) -> Health {
        *self.health.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn observe(&self, latency: Option<Duration>, receiving: bool) {
        if let Some(latency) = latency {
            self.latency_ms.store(latency.as_millis() as u32, Relaxed);
        }
        self.health
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .observe(latency.is_some() || receiving);
    }

    pub fn set_rate(&self, bytes_per_second: u64) {
        self.rate.store(bytes_per_second, Relaxed);
    }

    pub fn load(&self) -> (u64, usize) {
        (self.rate.load(Relaxed) / 1_000_000, self.active())
    }

    pub fn active(&self) -> usize {
        self.active.load(Relaxed)
    }

    pub fn track(&self) -> ActiveGuard<'_> {
        self.active.fetch_add(1, Relaxed);
        ActiveGuard(self)
    }

    pub fn drops(&self) -> watch::Receiver<u64> {
        self.drops.subscribe()
    }

    pub fn drop_connections(&self) {
        self.drops.send_modify(|epoch| *epoch += 1);
    }

    pub fn describe(&self) -> String {
        format!(
            "{}: {} | {} ms | {} conexões | {:.1} MB/s | baixado {} MB | enviado {} MB",
            self.name,
            if self.health().alive() {
                "no ar"
            } else {
                "fora"
            },
            self.latency_ms.load(Relaxed),
            self.active(),
            self.rate.load(Relaxed) as f64 / 1e6,
            self.received.load(Relaxed) / 1_000_000,
            self.sent.load(Relaxed) / 1_000_000,
        )
    }
}
