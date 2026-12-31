# **FusionETH**

Use two internet connections simultaneously on Windows 11. FusionETH distributes traffic across both links, balances new connections, and automatically fails over when one connection drops.

## **Features**

- **Load balancing:** Routes new connections through the least loaded link.
- **Bandwidth aggregation:** Distributes multiple connections across both ISPs.
- **Session affinity:** Keeps websites on the same link to avoid unnecessary IP changes.
- **Gaming mode:** Prioritizes gaming traffic by routing new downloads through the other link.
- **Automatic failover:** Detects connection failures and switches traffic to the healthy link.
- **Connection racing:** Tries both links in parallel when a connection is slow.
- **VPN compatibility:** Preserves Windows routing for local networks and VPNs.
- **Privacy:** No external servers, drivers, or website logging.

## **Limitations**

- Single-stream downloads cannot combine bandwidth.
- Existing connections cannot survive an ISP failure; applications must reconnect.
- UDP traffic and applications that bypass the Windows proxy are not supported.
- IPv4 only.

## **Usage**

Download the [latest release](https://github.com/Isllanrx/FusionETH/releases/latest?utm_source=chatgpt.com) or build from source:

```powershell
cargo build --release
```

Install:

```powershell
.\target\release\fusioneth.exe install "Ethernet" "Wi-Fi"
```

Check status:

```powershell
Invoke-RestMethod http://127.0.0.1:17890/status
```

Uninstall:

```powershell
& "$env:LOCALAPPDATA\fusioneth\fusioneth.exe" uninstall
```

Logs: `%LOCALAPPDATA%\fusioneth\logs\` (7-day retention). No browsing history is recorded.
