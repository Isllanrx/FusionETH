#![windows_subsystem = "windows"]

mod dns;
mod game;
mod health;
mod link;
mod load;
mod monitor;
mod proxy;
mod request;
mod router;
mod setup;
mod site;
mod win;

use std::sync::Arc;
use std::{env, process};

use anyhow::{Context, Result, bail};
use tokio::net::TcpListener;
use tracing_appender::rolling::{RollingFileAppender, Rotation};

use link::Link;
use router::Router;

const LISTEN: &str = "127.0.0.1:17890";
const USAGE: &str = "uso: fusioneth <run|install> <placa 1> <placa 2> | fusioneth uninstall";

fn main() {
    win::attach_parent_console();
    if let Err(error) = execute() {
        eprintln!("erro: {error:#}");
        process::exit(1);
    }
}

fn execute() -> Result<()> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    match arguments.as_slice() {
        [command, first, second] if command == "run" => run([first, second]),
        [command, first, second] if command == "install" => {
            setup::install(&[first.clone(), second.clone()])
        }
        [command] if command == "uninstall" => setup::uninstall(),
        _ => bail!(USAGE),
    }
}

fn run(names: [&String; 2]) -> Result<()> {
    let logs = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("fusioneth")
        .filename_suffix("log")
        .max_log_files(7)
        .build(setup::data_dir()?.join("logs"))?;
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(logs)
        .init();
    let result = start(names);
    if let Err(error) = &result {
        tracing::error!("{error:#}");
    }
    result
}

#[tokio::main(worker_threads = 2)]
async fn start(names: [&String; 2]) -> Result<()> {
    let listener = TcpListener::bind(LISTEN)
        .await
        .with_context(|| format!("abrindo {LISTEN}"))?;
    let links = names.map(|name| Arc::new(Link::interface(name)));
    let router = Arc::new(Router::new(links.clone()));
    tracing::info!(
        primeira = names[0],
        segunda = names[1],
        "fusioneth iniciado"
    );
    tokio::select! {
        () = proxy::serve(listener, router.clone()) => bail!("servidor encerrado"),
        () = game::watch(router) => bail!("detecção de jogo encerrada"),
        result = monitor::run(links) => {
            result.context("monitorando as placas de rede")?;
            bail!("monitor encerrado")
        }
    }
}
