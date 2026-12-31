use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use std::{env, fs, io, process, thread};

use anyhow::{Context, Result, bail};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};

use crate::win;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const INTERNET_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
const PAC_VALUE: &str = "AutoConfigURL";
const PAC_URL: &str = "http://127.0.0.1:17890/proxy.pac";
const APP: &str = "fusioneth";
const COPY_ATTEMPTS: u32 = 20;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn data_dir() -> Result<PathBuf> {
    let base = env::var_os("LOCALAPPDATA").context("LOCALAPPDATA não definida")?;
    Ok(PathBuf::from(base).join(APP))
}

pub fn install(links: &[String; 2]) -> Result<()> {
    for link in links {
        if win::interface_index(link).is_none() {
            bail!("placa de rede não encontrada: {link}");
        }
    }
    let internet = open(INTERNET_KEY)?;
    let current: String = internet.get_value(PAC_VALUE).unwrap_or_default();
    if !current.is_empty() && current != PAC_URL {
        bail!("já existe um script de proxy configurado no Windows: {current}");
    }
    stop_running()?;
    let target = data_dir()?.join("fusioneth.exe");
    fs::create_dir_all(data_dir()?)?;
    copy_when_released(&env::current_exe()?, &target)
        .with_context(|| format!("copiando para {}", target.display()))?;
    let command = format!(
        r#""{}" run "{}" "{}""#,
        target.display(),
        links[0],
        links[1]
    );
    open(RUN_KEY)?.set_value(APP, &command)?;
    Command::new(&target).arg("run").args(links).spawn()?;
    internet.set_value(PAC_VALUE, &PAC_URL)?;
    win::notify_proxy_change();
    Ok(())
}

pub fn uninstall() -> Result<()> {
    let internet = open(INTERNET_KEY)?;
    let current: String = internet.get_value(PAC_VALUE).unwrap_or_default();
    if current == PAC_URL {
        internet.delete_value(PAC_VALUE)?;
        win::notify_proxy_change();
    }
    match open(RUN_KEY)?.delete_value(APP) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    stop_running()
}

fn open(path: &str) -> Result<RegKey> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(path, KEY_READ | KEY_WRITE)
        .with_context(|| format!("abrindo HKCU\\{path}"))
}

fn copy_when_released(source: &Path, target: &Path) -> io::Result<()> {
    let mut attempts = 0;
    while let Err(error) = fs::copy(source, target) {
        attempts += 1;
        if attempts == COPY_ATTEMPTS {
            return Err(error);
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

fn stop_running() -> Result<()> {
    let others = format!("PID ne {}", process::id());
    Command::new("taskkill")
        .args(["/F", "/IM", "fusioneth.exe", "/FI", &others])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("encerrando a instância anterior")?;
    Ok(())
}
