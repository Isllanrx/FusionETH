use std::io;
use std::net::Ipv4Addr;
use std::os::windows::io::{AsRawSocket, AsSocket};
use std::ptr;

use windows_sys::Win32::NetworkManagement::IpHelper::{
    ConvertInterfaceAliasToLuid, ConvertInterfaceLuidToIndex, GetBestInterface,
};
use windows_sys::Win32::NetworkManagement::Ndis::NET_LUID_LH;
use windows_sys::Win32::Networking::WinInet::{
    INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED, InternetSetOptionW,
};
use windows_sys::Win32::Networking::WinSock::{IP_UNICAST_IF, IPPROTO_IP, SOCKET, setsockopt};
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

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
