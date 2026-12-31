use std::io;
use std::net::{SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tokio::net::{TcpSocket, TcpStream, UdpSocket};
use tokio::sync::watch;

use crate::health::Health;
use crate::load::Load;
use crate::win::{self, Adapter};

pub struct Link {
    name: String,
    system_route: bool,
    index: AtomicU32,
    health: Mutex<Health>,
    load: Mutex<Load>,
    received: AtomicU64,
    checked: AtomicU64,
    active: AtomicUsize,
    drops: watch::Sender<u64>,
}

pub struct ActiveGuard<'a>(&'a AtomicUsize);

impl<'a> ActiveGuard<'a> {
    pub fn new(counter: &'a AtomicUsize) -> Self {
        counter.fetch_add(1, Relaxed);
        Self(counter)
    }
}

impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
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
            load: Mutex::default(),
            received: AtomicU64::new(0),
            checked: AtomicU64::new(0),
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

    pub fn refresh_index(&self) -> u32 {
        let index = win::interface_index(&self.name).unwrap_or(0);
        self.index.store(index, Relaxed);
        index
    }

    pub async fn connect(&self, address: SocketAddrV4) -> io::Result<TcpStream> {
        let socket = TcpSocket::new_v4()?;
        if !self.system_route {
            win::bind_to_interface(&socket, self.required_index()?)?;
        }
        let stream = socket.connect(SocketAddr::V4(address)).await?;
        stream.set_nodelay(true)?;
        Ok(stream)
    }

    pub async fn datagram(&self) -> io::Result<UdpSocket> {
        let socket = UdpSocket::bind("0.0.0.0:0").await?;
        win::bind_to_interface(&socket, self.required_index()?)?;
        Ok(socket)
    }

    fn required_index(&self) -> io::Result<u32> {
        match self.index() {
            0 => Err(io::ErrorKind::NetworkUnreachable.into()),
            index => Ok(index),
        }
    }

    pub fn reply(&self, server: usize, rtt: Duration, now: Instant) {
        locked(&self.health).reply(now);
        locked(&self.load).latency(server, rtt);
    }

    pub fn answered(&self, now: Instant) {
        locked(&self.health).reply(now);
    }

    pub fn doubtful(&self) -> bool {
        locked(&self.health).doubtful(Instant::now())
    }

    pub fn check(&self, adapter: Option<Adapter>, now: Instant) {
        let received = self.received.load(Relaxed);
        let receiving = self.checked.swap(received, Relaxed) != received;
        let connected = adapter.as_ref().is_some_and(|adapter| adapter.connected);
        locked(&self.health).check(now, connected, receiving);
        if let Some(adapter) = adapter {
            locked(&self.load).traffic(adapter.bytes, now);
        }
    }

    pub fn alive(&self) -> bool {
        locked(&self.health).alive()
    }

    pub fn usable(&self) -> bool {
        locked(&self.health).usable(Instant::now())
    }

    pub fn cost(&self) -> u32 {
        locked(&self.load).cost()
    }

    pub fn active(&self) -> usize {
        self.active.load(Relaxed)
    }

    pub fn track(&self) -> ActiveGuard<'_> {
        ActiveGuard::new(&self.active)
    }

    pub fn count_received(&self, bytes: u64) {
        self.received.fetch_add(bytes, Relaxed);
    }

    pub fn drops(&self) -> watch::Receiver<u64> {
        self.drops.subscribe()
    }

    pub fn drop_connections(&self) {
        self.drops.send_modify(|epoch| *epoch += 1);
    }

    pub fn describe(&self) -> String {
        let load = locked(&self.load);
        format!(
            "{}: {} | {:.0} ms | carga {}% | {:.1} MB/s na placa | {} conexões | {} MB recebidos",
            self.name,
            if self.alive() { "no ar" } else { "fora" },
            load.rtt(),
            load.cost().min(100),
            load.rate() / 1e6,
            self.active(),
            self.received.load(Relaxed) / 1_000_000,
        )
    }
}
