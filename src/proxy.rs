use std::io;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};

use crate::link::ActiveGuard;
use crate::request::{self, Request};
use crate::router::{Route, Router};

const HEAD_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_HEAD: usize = 64 * 1024;
const BUFFER: usize = 64 * 1024;
const PAC: &str = include_str!("proxy.pac");

pub async fn serve(listener: TcpListener, router: Arc<Router>) {
    loop {
        match listener.accept().await {
            Ok((client, _)) => {
                let router = router.clone();
                tokio::spawn(async move {
                    if let Err(error) = handle(client, &router).await {
                        tracing::debug!(%error, "conexão encerrada");
                    }
                });
            }
            Err(error) => {
                tracing::error!(%error, "falha ao aceitar conexão");
                sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

async fn handle(mut client: TcpStream, router: &Router) -> io::Result<()> {
    client.set_nodelay(true)?;
    let (head, body) = timeout(HEAD_TIMEOUT, read_head(&mut client)).await??;
    let (host, port, head) = match request::parse(&head) {
        None => return respond(&mut client, "400 Bad Request", "text/plain", "").await,
        Some(Request::Local { path }) => return local(&mut client, &path, router).await,
        Some(Request::Tunnel { host, port }) => (host, port, None),
        Some(Request::Forward { host, port, head }) => (host, port, Some(head)),
    };
    let mut route = match router.dial(&host, port).await {
        Ok(route) => route,
        Err(error) => {
            respond(&mut client, "502 Bad Gateway", "text/plain", "").await?;
            return Err(error);
        }
    };
    match head {
        Some(head) => route.stream.write_all(head.as_bytes()).await?,
        None => {
            client
                .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
                .await?
        }
    }
    route.stream.write_all(&body).await?;
    relay(client, route).await
}

async fn read_head(client: &mut TcpStream) -> io::Result<(String, Vec<u8>)> {
    let mut data = Vec::with_capacity(2048);
    loop {
        let scanned = data.len().saturating_sub(3);
        if client.read_buf(&mut data).await? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let end = data[scanned..]
            .windows(4)
            .position(|part| part == b"\r\n\r\n");
        if let Some(end) = end {
            let body = data.split_off(scanned + end + 4);
            let head = String::from_utf8(data)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
            return Ok((head, body));
        }
        if data.len() > MAX_HEAD {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
}

async fn local(client: &mut TcpStream, path: &str, router: &Router) -> io::Result<()> {
    match path {
        "/proxy.pac" => respond(client, "200 OK", "application/x-ns-proxy-autoconfig", PAC).await,
        "/status" => {
            let status = router.describe();
            respond(client, "200 OK", "text/plain; charset=utf-8", &status).await
        }
        _ => respond(client, "404 Not Found", "text/plain", "").await,
    }
}

async fn respond(client: &mut TcpStream, status: &str, kind: &str, body: &str) -> io::Result<()> {
    let length = body.len();
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
    );
    client.write_all(response.as_bytes()).await?;
    client.shutdown().await
}

async fn relay(mut client: TcpStream, route: Route) -> io::Result<()> {
    let Route {
        mut stream,
        link,
        site,
    } = route;
    let _link_active = link.track();
    let _site_active = ActiveGuard::new(&site.active);
    let mut drops = link.drops();
    let (client_read, client_write) = client.split();
    let (upstream_read, upstream_write) = stream.split();
    let count_sent = |bytes| {
        site.bytes.fetch_add(bytes, Relaxed);
    };
    let count_received = |bytes| {
        site.bytes.fetch_add(bytes, Relaxed);
        link.count_received(bytes);
    };
    let transfer = async {
        tokio::try_join!(
            pump(client_read, upstream_write, count_sent),
            pump(upstream_read, client_write, count_received),
        )
    };
    tokio::select! {
        result = transfer => result.map(|_| ()),
        _ = drops.changed() => Err(io::ErrorKind::ConnectionAborted.into()),
    }
}

async fn pump(
    mut from: impl AsyncRead + Unpin,
    mut to: impl AsyncWrite + Unpin,
    count: impl Fn(u64),
) -> io::Result<()> {
    let mut buffer = vec![0; BUFFER];
    loop {
        let read = from.read(&mut buffer).await?;
        if read == 0 {
            return to.shutdown().await;
        }
        count(read as u64);
        to.write_all(&buffer[..read]).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::Link;

    async fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (near, far) = tokio::join!(TcpStream::connect(address), listener.accept());
        (near.unwrap(), far.unwrap().0)
    }

    #[tokio::test]
    async fn dropped_link_closes_open_connection_immediately() {
        let link = Arc::new(Link::system());
        let (mut browser, client) = pair().await;
        let (upstream, mut server) = pair().await;
        let route = Route {
            stream: upstream,
            link: link.clone(),
            site: Arc::default(),
        };
        let task = tokio::spawn(relay(client, route));

        server.write_all(b"oi").await.unwrap();
        let mut received = [0; 2];
        browser.read_exact(&mut received).await.unwrap();
        assert_eq!((&received, link.active()), (b"oi", 1));

        link.drop_connections();
        let closed = timeout(Duration::from_millis(200), browser.read(&mut received)).await;
        assert!(matches!(closed.unwrap(), Ok(0) | Err(_)));
        assert!(task.await.unwrap().is_err());
        assert_eq!(link.active(), 0);
    }
}
