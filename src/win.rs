use std::ffi::c_void;
use std::io;
use std::net::Ipv4Addr;
use std::os::windows::io::{AsRawSocket, AsSocket};
use std::ptr;
use std::sync::LazyLock;

use tokio::sync::watch;

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    ConvertInterfaceAliasToLuid, ConvertInterfaceLuidToIndex, GetBestInterface, GetIfEntry2,
    MIB_IF_ROW2, MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE, NotifyIpInterfaceChange,
};
use windows_sys::Win32::NetworkManagement::Ndis::{IfOperStatusUp, NET_LUID_LH};
use windows_sys::Win32::Networking::WinInet::{
    INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED, InternetSetOptionW,
};
use windows_sys::Win32::Networking::WinSock::{
    AF_UNSPEC, IP_UNICAST_IF, IPPROTO_IP, SOCKET, setsockopt,
};
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

static CHANGES: LazyLock<watch::Sender<u64>> = LazyLock::new(|| watch::Sender::new(0));

pub struct Adapter {
    pub connected: bool,
    pub bytes: u64,
}

pub fn adapter(index: u32) -> Option<Adapter> {
    let mut row = MIB_IF_ROW2 {
        InterfaceIndex: index,
        ..Default::default()
    };
    let found = index != 0 && unsafe { GetIfEntry2(&mut row) } == 0;
    found.then(|| Adapter {
        connected: row.OperStatus == IfOperStatusUp,
        bytes: row.InOctets + row.OutOctets,
    })
}

unsafe extern "system" fn on_change(
    _: *const c_void,
    _: *const MIB_IPINTERFACE_ROW,
    _: MIB_NOTIFICATION_TYPE,
) {
    CHANGES.send_modify(|count| *count += 1);
}

pub fn watch_network_changes() -> io::Result<watch::Receiver<u64>> {
    let mut handle = ptr::null_mut();
    let status =
        unsafe { NotifyIpInterfaceChange(AF_UNSPEC, Some(on_change), ptr::null(), 0, &mut handle) };
    if status == 0 {
        Ok(CHANGES.subscribe())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

pub fn interface_index(alias: &str) -> Option<u32> {
    let wide: Vec<u16> = alias.encode_utf16().chain([0]).collect();
    let mut luid = NET_LUID_LH::default();
    let mut index = 0u32;
    let found = unsafe {
        ConvertInterfaceAliasToLuid(wide.as_ptr(), &mut luid) == 0
            && ConvertInterfaceLuidToIndex(&luid, &mut index) == 0
    };
    found.then_some(index)
}

pub fn best_interface(destination: Ipv4Addr) -> Option<u32> {
    let mut index = 0u32;
    let status = unsafe { GetBestInterface(u32::from_ne_bytes(destination.octets()), &mut index) };
    (status == 0).then_some(index)
}

pub fn bind_to_interface(socket: &impl AsSocket, index: u32) -> io::Result<()> {
    let value = index.to_be_bytes();
    let status = unsafe {
        setsockopt(
            socket.as_socket().as_raw_socket() as SOCKET,
            IPPROTO_IP,
            IP_UNICAST_IF,
            value.as_ptr(),
            value.len() as i32,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub fn any_running(names: &[&str]) -> bool {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return false;
    }
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = false;
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more && !found {
        let end = entry.szExeFile.iter().position(|unit| *unit == 0);
        let name = String::from_utf16_lossy(&entry.szExeFile[..end.unwrap_or(0)]);
        found = names
            .iter()
            .any(|wanted| wanted.eq_ignore_ascii_case(&name));
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    unsafe { CloseHandle(snapshot) };
    found
}

pub fn notify_proxy_change() {
    unsafe {
        InternetSetOptionW(
            ptr::null(),
            INTERNET_OPTION_SETTINGS_CHANGED,
            ptr::null(),
            0,
        );
        InternetSetOptionW(ptr::null(), INTERNET_OPTION_REFRESH, ptr::null(), 0);
    }
}

pub fn attach_parent_console() {
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
