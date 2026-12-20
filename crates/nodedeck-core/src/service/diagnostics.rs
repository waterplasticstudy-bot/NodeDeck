//! On-demand diagnostics. Live-only IO is kept out of the domain and Demo paths.
use super::{load_config_async, NodeDeckCore, PersistentSshClient, SshTarget};
use crate::telemetry_store::{self, HealthEvent};
use nodedeck_domain::constants::{
    DEFAULT_SERVICE_PORT, LINK_SAMPLE_STAGGER_MS, LOCAL_ROUTE_TTL_SEC, MESH_RPC_TIMEOUT_MS,
    MONITOR_CONCURRENCY, OUTBOUND_TRACE_TTL_SEC, PACKET_LOSS_INTERVAL_MS, PACKET_LOSS_MAX_PUBLIC_SIZE,
    PACKET_LOSS_MAX_WG_SIZE, PACKET_LOSS_PUBLIC_SIZES, PACKET_LOSS_RPC_TIMEOUT_MS,
    PACKET_LOSS_TIMEOUT_MS, PACKET_LOSS_WG_SIZES, TCP_PING_TIMEOUT_MS, TRACE_RPC_TIMEOUT_MS,
    WG_DF_PAYLOAD,
};
use nodedeck_domain::model::{AppConfig, Carrier, CoreError, ManagedNode};
use nodedeck_domain::packet_loss::{
    finalize_fleet_packet_loss_report, packet_loss_nodes, summarize_packet_loss_samples,
    validate_packet_loss_count, FleetPacketLossReport, NodePacketLossRow, PacketLossLeg,
};
use nodedeck_domain::probe_policy::{
    is_globally_routable_ip, resolve_effective_targets, valid_probe_interface, validate_probe_host,
};
use nodedeck_domain::route_classify::{
    classify_route, correlate_mesh, BidirectionalRouteTrace, MeshNode, RouteLeg,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::net::{lookup_host, TcpSocket};
use tokio::time::timeout;

const TCP_TIMEOUT: Duration = Duration::from_millis(TCP_PING_TIMEOUT_MS);

async fn public_addresses(host: &str, port: u16) -> Option<Vec<SocketAddr>> {
    let (host, _) = validate_probe_host(host, false).ok()?;
    let addresses: Vec<_> = timeout(TCP_TIMEOUT, lookup_host((host.as_str(), port)))
        .await
        .ok()?
        .ok()?
        .collect();
    addresses
        .iter()
        .all(|a| is_globally_routable_ip(a.ip(), false))
        .then_some(addresses)
}

async fn destination(host: &str, port: u16) -> Option<SocketAddr> {
    public_addresses(host, port).await?.into_iter().next()
}

#[derive(Debug, Clone, PartialEq)]
enum LocalRoute {
    Physical {
        ip: IpAddr,
        if_index: Option<u32>,
        bypassed_tun: bool,
    },
    Tunnel,
    Unknown,
}

static ROUTE_GENERATION: AtomicU64 = AtomicU64::new(0);

struct CachedRoute {
    route: LocalRoute,
    at: Instant,
    generation: u64,
}

impl CachedRoute {
    fn is_current(&self, generation: u64) -> bool {
        self.at.elapsed() < Duration::from_secs(LOCAL_ROUTE_TTL_SEC)
            && self.generation == generation
    }
}

struct CachedTrace {
    binding: String,
    endpoint: String,
    leg: RouteLeg,
    at: Instant,
    generation: u64,
}

impl CachedTrace {
    fn matches(&self, binding: &str, endpoint: &str, generation: u64) -> bool {
        self.binding == binding && self.endpoint == endpoint && self.generation == generation
            && self.at.elapsed() < Duration::from_secs(OUTBOUND_TRACE_TTL_SEC)
    }
}

pub(super) fn binding_key(target: &crate::ssh_client::SshTarget, cfg: &nodedeck_domain::model::AppConfig, node_id: &str) -> String {
    format!("{}|{}|{}|{}", target.host, target.ssh_port, target.user,
        cfg.monitoring.binding_ids.get(node_id).map_or("", String::as_str))
}

#[derive(Default)]
pub(super) struct DiagnosticsState {
    routes: tokio::sync::Mutex<HashMap<IpAddr, CachedRoute>>,
    traces: tokio::sync::Mutex<HashMap<String, CachedTrace>>,
    bindings: tokio::sync::Mutex<HashMap<String, String>>,
    ports: tokio::sync::Mutex<HashMap<String, u16>>,
    packet_loss_run: tokio::sync::Mutex<()>,
}

impl DiagnosticsState {
    pub(super) async fn bind(&self, node: &str, binding: &str) {
        let previous = self.bindings.lock().await.insert(node.into(), binding.into());
        if let Some(previous) = previous.filter(|previous| previous != binding) {
            self.ports.lock().await.remove(&previous);
            self.invalidate().await;
        }
    }

    pub(super) async fn invalidate(&self) {
        ROUTE_GENERATION.fetch_add(1, Ordering::AcqRel);
        self.routes.lock().await.clear();
        self.traces.lock().await.clear();
    }

    pub(super) async fn remember_port(&self, binding: &str, value: &serde_json::Value) {
        let mut ports = self.ports.lock().await;
        if let Some(port) = first_tcp_port(value) {
            ports.insert(binding.into(), port);
        } else {
            ports.remove(binding);
        }
    }

    pub(super) async fn service_port(&self, binding: &str, configured: u16) -> u16 {
        if configured != 0 { return configured; }
        self.ports.lock().await.get(binding).copied().unwrap_or(DEFAULT_SERVICE_PORT)
    }
}

pub(super) fn first_tcp_port(value: &serde_json::Value) -> Option<u16> {
    value.get("inbounds")?.as_array()?.iter().find_map(|inbound| {
        let protocol = inbound.get("type")?.as_str()?;
        let supports_tcp = nodedeck_domain::constants::protocol_spec(protocol)
            .is_some_and(|spec| matches!(spec.transport, "tcp" | "tcp_udp"));
        if !supports_tcp || inbound.get("network").and_then(serde_json::Value::as_str) == Some("udp") {
            return None;
        }
        inbound.get("listenPort").or_else(|| inbound.get("listen_port"))
            .and_then(serde_json::Value::as_u64).and_then(|port| u16::try_from(port).ok())
            .filter(|port| *port != 0)
    })
}

pub(super) fn successful_median(samples: impl IntoIterator<Item = Option<f64>>) -> (Option<f64>, u8) {
    let mut samples: Vec<_> = samples.into_iter().flatten()
        .filter(|value| value.is_finite() && *value >= 0.0).collect();
    samples.sort_by(f64::total_cmp);
    let count = samples.len() as u8;
    let median = match samples.len() {
        0 => None,
        len if len % 2 == 0 => Some((samples[len / 2 - 1] + samples[len / 2]) / 2.0),
        len => Some(samples[len / 2]),
    };
    (median, count)
}

#[cfg(windows)]
fn watch_route_changes() {
    use std::ffi::c_void;
    type Callback = unsafe extern "system" fn(*mut c_void, *const c_void, u32);
    #[link(name = "iphlpapi")]
    unsafe extern "system" {
        fn NotifyRouteChange2(family: u16, callback: Callback, context: *mut c_void,
            initial: u8, handle: *mut *mut c_void) -> u32;
        fn NotifyUnicastIpAddressChange(family: u16, callback: Callback, context: *mut c_void,
            initial: u8, handle: *mut *mut c_void) -> u32;
    }
    unsafe extern "system" fn changed(_: *mut c_void, _: *const c_void, _: u32) {
        ROUTE_GENERATION.fetch_add(1, Ordering::AcqRel);
    }
    // Notifications remain registered for the process lifetime. The callback has no borrowed data.
    static HANDLES: OnceLock<Vec<usize>> = OnceLock::new();
    HANDLES.get_or_init(|| {
        let mut handles = Vec::new();
        for register in [NotifyRouteChange2, NotifyUnicastIpAddressChange] {
            let mut handle = std::ptr::null_mut();
            if unsafe { register(0, changed, std::ptr::null_mut(), 0, &mut handle) } == 0 {
                handles.push(handle as usize);
            }
        }
        handles
    });
}

#[cfg(windows)]
mod win_direct {
    use super::Echo;
    use nodedeck_domain::constants::{
        PACKET_LOSS_MAX_PUBLIC_SIZE, PACKET_LOSS_TIMEOUT_MS, PACKET_LOSS_TTL, TRACE_HOPS, TRACE_WAIT_MS,
    };
    use nodedeck_domain::route_classify::RouteHop;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::net::{IpAddr, Ipv4Addr};
    use std::os::windows::io::AsRawSocket;

    const IPPROTO_IP: i32 = 0;
    const IP_UNICAST_IF: i32 = 31;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct IpOptionInformation {
        ttl: u8,
        tos: u8,
        flags: u8,
        options_size: u8,
        options_data: *mut c_void,
    }

    #[repr(C)]
    struct IcmpEchoReply {
        address: u32,
        status: u32,
        round_trip_time: u32,
        data_size: u16,
        reserved: u16,
        data: *mut c_void,
        options: IpOptionInformation,
    }

    #[link(name = "ws2_32")]
    unsafe extern "system" {
        fn setsockopt(
            s: usize,
            level: i32,
            optname: i32,
            optval: *const u8,
            optlen: i32,
        ) -> i32;
    }

    #[link(name = "iphlpapi")]
    unsafe extern "system" {
        fn IcmpCreateFile() -> *mut c_void;
        fn IcmpCloseHandle(icmp_handle: *mut c_void) -> i32;
        fn IcmpSendEcho2Ex(
            icmp_handle: *mut c_void,
            event: *mut c_void,
            apc_routine: *mut c_void,
            apc_context: *mut c_void,
            source_address: u32,
            destination_address: u32,
            request_data: *const u8,
            request_size: u16,
            request_options: *const IpOptionInformation,
            reply_buffer: *mut u8,
            reply_size: u32,
            timeout: u32,
        ) -> u32;
    }

    /// Pin an IPv4 Windows socket to a physical adapter index so it bypasses TUN routes.
    pub fn bind_unicast_if(socket: &tokio::net::TcpSocket, if_index: u32) -> bool {
        let idx_be = if_index.to_be_bytes();
        let rc = unsafe {
            setsockopt(
                socket.as_raw_socket() as usize,
                IPPROTO_IP,
                IP_UNICAST_IF,
                idx_be.as_ptr(),
                idx_be.len() as i32,
            )
        };
        rc == 0
    }

    fn echo_status(status: u32, rtt: Option<u32>) -> Result<Echo, &'static str> {
        const IP_PACKET_TOO_BIG: u32 = 11009;
        const IP_REQ_TIMED_OUT: u32 = 11010;
        match (status, rtt) {
            (0, Some(ms)) => Ok(Echo::Reply(f64::from(ms))),
            (IP_PACKET_TOO_BIG, _) => Ok(Echo::TooBig),
            (IP_REQ_TIMED_OUT | 11002..=11005 | 11013 | 11014, _) => Ok(Echo::Lost),
            _ => Err("本机 ICMP 发送失败，请检查物理网卡绑定与权限"),
        }
    }

    /// Synchronous Win32 echo. LastError must be read before closing the ICMP handle.
    pub(super) fn send_df_echo(src: Ipv4Addr, dst: Ipv4Addr, size: u16) -> Result<Echo, &'static str> {
        const IP_FLAG_DF: u8 = 0x02;
        static PAYLOAD: [u8; PACKET_LOSS_MAX_PUBLIC_SIZE as usize] =
            [0x61; PACKET_LOSS_MAX_PUBLIC_SIZE as usize];
        let payload = &PAYLOAD[..usize::from(size)];
        let options = IpOptionInformation {
            ttl: PACKET_LOSS_TTL,
            tos: 0,
            flags: IP_FLAG_DF,
            options_size: 0,
            options_data: std::ptr::null_mut(),
        };
        let reply_len = size_of::<IcmpEchoReply>() + payload.len() + 64;
        let mut reply = vec![0_u64; reply_len.div_ceil(size_of::<u64>())];
        let handle = unsafe { IcmpCreateFile() };
        if handle.is_null() || handle as isize == -1 {
            return Err("无法打开本机 ICMP 句柄");
        }
        // No event or APC is supplied. All aligned storage outlives this synchronous call.
        let replies = unsafe {
            IcmpSendEcho2Ex(
                handle,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                u32::from_ne_bytes(src.octets()),
                u32::from_ne_bytes(dst.octets()),
                payload.as_ptr(),
                size,
                &options,
                reply.as_mut_ptr().cast(),
                reply_len as u32,
                PACKET_LOSS_TIMEOUT_MS,
            )
        };
        let (status, rtt) = if replies == 0 {
            let code = std::io::Error::last_os_error().raw_os_error().unwrap_or_default();
            (code as u32, None)
        } else {
            let response = unsafe { &*reply.as_ptr().cast::<IcmpEchoReply>() };
            (response.status, Some(response.round_trip_time))
        };
        unsafe { IcmpCloseHandle(handle) };
        echo_status(status, rtt)
    }

    #[test]
    fn packet_too_big_in_reply_or_last_error_is_mtu_evidence() {
        assert_eq!(echo_status(11009, None), Ok(Echo::TooBig));
        assert_eq!(echo_status(11009, Some(0)), Ok(Echo::TooBig));
        assert_eq!(echo_status(11010, None), Ok(Echo::Lost));
        assert_eq!(echo_status(0, Some(25)), Ok(Echo::Reply(25.0)));
        assert!(echo_status(0, None).is_err());
        assert!(echo_status(5, None).is_err());
    }

    /// Trace real IPv4 outbound hops via physical source address without requiring admin privileges.
    pub fn trace_ipv4_physical(src: Ipv4Addr, dst: Ipv4Addr) -> Vec<RouteHop> {
        let handle = unsafe { IcmpCreateFile() };
        if handle.is_null() || handle as isize == -1 {
            return Vec::new();
        }
        let src_u32 = u32::from_ne_bytes(src.octets());
        let dst_u32 = u32::from_ne_bytes(dst.octets());
        let payload = b"nodedeck-trace12";
        #[repr(C, align(8))]
        struct AlignedReplyBuf([u8; 1024]);
        let mut reply_buf = AlignedReplyBuf([0u8; 1024]);
        let mut hops = Vec::with_capacity(TRACE_HOPS);
        let mut trailing_silent = 0usize;
        let wait_ms = (TRACE_WAIT_MS.min(1200)) as u32;

        for ttl in 1..=TRACE_HOPS {
            let opt = IpOptionInformation {
                ttl: ttl as u8,
                tos: 0,
                flags: 0,
                options_size: 0,
                options_data: std::ptr::null_mut(),
            };
            let count = unsafe {
                IcmpSendEcho2Ex(
                    handle,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    src_u32,
                    dst_u32,
                    payload.as_ptr(),
                    payload.len() as u16,
                    &opt,
                    reply_buf.0.as_mut_ptr(),
                    reply_buf.0.len() as u32,
                    wait_ms,
                )
            };
            if count > 0 {
                let rep = unsafe { &*(reply_buf.0.as_ptr() as *const IcmpEchoReply) };
                let hop_v4 = Ipv4Addr::from(rep.address.to_ne_bytes());
                let rtt = f64::from(rep.round_trip_time);
                hops.push(RouteHop {
                    hop: ttl,
                    ip: Some(IpAddr::V4(hop_v4)),
                    rtt_ms: Some(rtt),
                    label: None,
                });
                trailing_silent = 0;
                if hop_v4 == dst && rep.status == 0 {
                    break;
                }
            } else {
                hops.push(RouteHop {
                    hop: ttl,
                    ip: None,
                    rtt_ms: None,
                    label: None,
                });
                trailing_silent += 1;
                if ttl >= 12 && trailing_silent >= 5 {
                    break;
                }
            }
        }
        unsafe {
            let _ = IcmpCloseHandle(handle);
        }
        hops
    }
}

#[cfg(windows)]
async fn windows_output(mut command: tokio::process::Command, limit: Duration) -> Option<String> {
    command
        .creation_flags(nodedeck_domain::constants::CREATE_NO_WINDOW)
        .kill_on_drop(true);
    let output = timeout(limit, command.output()).await.ok()?.ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(windows)]
async fn route_output(ip: IpAddr) -> Option<String> {
    // Check OS route first; when a virtual TUN holds the default route for IPv4,
    // locate the highest-priority Up physical default-route adapter so we can
    // bypass TUN cleanly via IP_UNICAST_IF / IcmpSendEcho2Ex without faking RTT.
    let mut command = tokio::process::Command::new("powershell.exe");
    command.env("NODEDECK_ROUTE_IP", ip.to_string()).args(["-NoLogo","-NonInteractive","-NoProfile","-Command", r#"
$ErrorActionPreference = 'Stop'
$vPat = 'Bettbox|Clash|Meta|Wintun|WireGuard|Tailscale|Hyper-V|Loopback|Virtual|Tunnel|TAP-Windows'
$selection = Find-NetRoute -RemoteIPAddress $env:NODEDECK_ROUTE_IP
$source = $selection | Where-Object { $_.IPAddress } | Select-Object -First 1
$adapter = Get-NetAdapter -IncludeHidden | Where-Object { $_.ifIndex -eq $source.InterfaceIndex } | Select-Object -First 1
if ($adapter -and $adapter.HardwareInterface -and !$adapter.Virtual -and $adapter.Status -eq 'Up' -and (($adapter.Name + ' ' + $adapter.InterfaceDescription) -notmatch $vPat)) {
  "direct|$($adapter.ifIndex)|$($source.IPAddress)"
} elseif ($adapter -and (($adapter.Name + ' ' + $adapter.InterfaceDescription) -match $vPat)) {
  if ($env:NODEDECK_ROUTE_IP -notmatch ':') {
    $routes = Get-NetRoute -DestinationPrefix '0.0.0.0/0' -AddressFamily IPv4 -ErrorAction SilentlyContinue | Sort-Object RouteMetric, InterfaceMetric
    foreach ($r in $routes) {
      $phys = Get-NetAdapter -IncludeHidden | Where-Object { $_.ifIndex -eq $r.ifIndex } | Select-Object -First 1
      if ($phys -and $phys.HardwareInterface -and !$phys.Virtual -and $phys.Status -eq 'Up' -and (($phys.Name + ' ' + $phys.InterfaceDescription) -notmatch $vPat)) {
        $pip = (Get-NetIPAddress -InterfaceIndex $phys.ifIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue | Where-Object { $_.IPAddress -notlike '169.254.*' } | Select-Object -First 1).IPAddress
        if ($pip) { "bypass|$($phys.ifIndex)|$pip"; exit 0 }
      }
    }
  }
  'tunnel'
}
"#]);
    windows_output(command, TCP_TIMEOUT).await
}

#[cfg(not(windows))]
async fn route_output(_ip: IpAddr) -> Option<String> {
    None
}

fn valid_source_ip(ip: IpAddr, raw: &str) -> Option<IpAddr> {
    raw.parse::<IpAddr>().ok().filter(|src| {
        src.is_ipv4() == ip.is_ipv4()
            && !src.is_loopback()
            && !src.is_unspecified()
            && !src.is_multicast()
    })
}

fn parse_route_source(ip: IpAddr, output: Option<&str>) -> LocalRoute {
    let Some(trimmed) = output.map(str::trim) else {
        return LocalRoute::Unknown;
    };
    if trimmed == "tunnel" {
        return LocalRoute::Tunnel;
    }
    if let Some(rest) = trimmed.strip_prefix("direct|") {
        let mut parts = rest.split('|');
        let idx = parts.next().and_then(|s| s.parse::<u32>().ok());
        let src = parts.next().and_then(|s| valid_source_ip(ip, s));
        if parts.next().is_none() {
            if let (Some(if_index), Some(addr)) = (idx, src) {
                return LocalRoute::Physical {
                    ip: addr,
                    if_index: Some(if_index),
                    bypassed_tun: false,
                };
            }
        }
        return LocalRoute::Unknown;
    }
    if let Some(rest) = trimmed.strip_prefix("bypass|") {
        let mut parts = rest.split('|');
        let idx = parts.next().and_then(|s| s.parse::<u32>().ok());
        let src = parts.next().and_then(|s| valid_source_ip(ip, s));
        if parts.next().is_none() {
            if let (Some(if_index), Some(addr)) = (idx, src) {
                return LocalRoute::Physical {
                    ip: addr,
                    if_index: Some(if_index),
                    bypassed_tun: true,
                };
            }
        }
        return LocalRoute::Unknown;
    }
    valid_source_ip(ip, trimmed).map_or(LocalRoute::Unknown, |addr| LocalRoute::Physical {
        ip: addr,
        if_index: None,
        bypassed_tun: false,
    })
}

async fn local_route(state: &DiagnosticsState, ip: IpAddr) -> LocalRoute {
    #[cfg(windows)]
    watch_route_changes();
    let generation = {
        let mut routes = state.routes.lock().await;
        let generation = ROUTE_GENERATION.load(Ordering::Acquire);
        routes.retain(|_, cached| cached.is_current(generation));
        if let Some(cached) = routes.get(&ip) {
            return cached.route.clone();
        }
        generation
    };
    // A cold route lookup can take seconds. Other nodes must be able to resolve concurrently.
    let route = parse_route_source(ip, route_output(ip).await.as_deref());
    let mut routes = state.routes.lock().await;
    if ROUTE_GENERATION.load(Ordering::Acquire) != generation {
        return LocalRoute::Unknown;
    }
    if !matches!(route, LocalRoute::Unknown) {
        routes.insert(ip, CachedRoute { route: route.clone(), at: Instant::now(), generation });
    }
    route
}

pub(super) async fn direct_latency(state: &DiagnosticsState, host: &str, port: u16) -> Result<(f64, u8), &'static str> {
    let dst = destination(host, port).await.ok_or("业务端点未解析为可验证的公网地址")?;
    let (source, if_index, bypassed_tun) = match local_route(state, dst.ip()).await {
        LocalRoute::Physical { ip, if_index, bypassed_tun } => (ip, if_index, bypassed_tun),
        LocalRoute::Tunnel => return Err("系统路由使用虚拟网卡，无法验证直连"),
        LocalRoute::Unknown => return Err("无法核实物理网卡与系统路由，直连待核"),
    };
    let sample = |index| async move {
        tokio::time::sleep(Duration::from_millis(LINK_SAMPLE_STAGGER_MS * index)).await;
        let socket = if source.is_ipv4() { TcpSocket::new_v4() } else { TcpSocket::new_v6() }
            .map_err(|_| "无法创建 TCP 套接字")?;
        #[cfg(windows)]
        if let Some(idx) = if_index.filter(|_| source.is_ipv4()) {
            if !win_direct::bind_unicast_if(&socket, idx) && bypassed_tun {
                return Err("物理网卡接口绑定失败，无法绕过虚拟网卡");
            }
        }
        #[cfg(not(windows))]
        let _ = (if_index, bypassed_tun);
        socket.bind(SocketAddr::new(source, 0)).map_err(|_| "无法绑定物理网卡地址")?;
        let start = Instant::now();
        let stream = timeout(TCP_TIMEOUT, socket.connect(dst)).await
            .map_err(|_| "物理网卡直连业务端口超时")?
            .map_err(|_| "业务端口握手失败")?;
        if stream.local_addr().map(|address| address.ip()).ok() != Some(source) {
            return Err("握手源地址与物理网卡不一致");
        }
        Ok(start.elapsed().as_secs_f64() * 1000.0)
    };
    let (first, second, third) = tokio::join!(sample(0), sample(1), sample(2));
    let failure = [first, second, third].into_iter().find_map(Result::err);
    if failure.is_some() { state.invalidate().await; }
    let (median, count) = successful_median([first.ok(), second.ok(), third.ok()]);
    median.map(|median| (median, count)).ok_or(failure.unwrap_or("业务端口握手失败"))
}

#[cfg(windows)]
async fn outbound_route(state: &DiagnosticsState, dst: SocketAddr) -> RouteLeg {
    use nodedeck_domain::constants::{TRACE_HOPS, TRACE_WAIT_MS};
    use nodedeck_domain::route_classify::parse_tracert;
    let target = dst.ip().to_string();
    let route = local_route(state, dst.ip()).await;
    if let (
        LocalRoute::Physical {
            ip: IpAddr::V4(src_v4),
            bypassed_tun,
            ..
        },
        IpAddr::V4(dst_v4),
    ) = (&route, dst.ip())
    {
        let src_copy = *src_v4;
        let bypassed = *bypassed_tun;
        let hops = tokio::task::spawn_blocking(move || {
            win_direct::trace_ipv4_physical(src_copy, dst_v4)
        })
        .await
        .unwrap_or_default();
        if !hops.is_empty() {
            let note = bypassed.then(|| "检测到虚拟网卡，已通过物理网卡源地址绕过 TUN 追踪真实去程".into());
            return classify_route(target, hops, Some(bypassed), note);
        }
    }
    let mut trace = tokio::process::Command::new("tracert.exe");
    trace.args([
        "-d",
        "-h",
        &TRACE_HOPS.to_string(),
        "-w",
        &TRACE_WAIT_MS.to_string(),
        &target,
    ]);
    let limit = Duration::from_millis((TRACE_HOPS as u64 * 3 + 3) * TRACE_WAIT_MS);
    let output = windows_output(trace, limit).await;
    let detected = match route {
        LocalRoute::Physical { bypassed_tun, .. } => Some(bypassed_tun),
        LocalRoute::Tunnel => Some(true),
        LocalRoute::Unknown => None,
    };
    let hops = output.as_deref().map(parse_tracert).unwrap_or_default();
    let note = hops
        .is_empty()
        .then(|| "本机 tracert 不可用、超时或无有效跳点".into());
    classify_route(target, hops, detected, note)
}

#[cfg(not(windows))]
async fn outbound_route(_state: &DiagnosticsState, dst: SocketAddr) -> RouteLeg {
    classify_route(
        dst.ip().to_string(),
        vec![],
        None,
        Some("本机去程追踪当前支持 Windows tracert".into()),
    )
}

#[derive(Debug, PartialEq)]
enum Echo {
    Reply(f64),
    Lost,
    TooBig,
}

fn parse_system_echo(output: &str, code: Option<i32>) -> Result<Echo, &'static str> {
    static RTT: OnceLock<regex::Regex> = OnceLock::new();
    let lower = output.to_ascii_lowercase();
    if [
        "message too long",
        "frag needed",
        "needs to be fragmented",
        "packet too big",
        "mtu=",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
    {
        return Ok(Echo::TooBig);
    }
    if code.is_none_or(|status| status > 1) {
        return Err("系统 ping 执行失败，请检查工具、权限及 DF 支持");
    }
    // Windows 的回复可能使用本地语言，保留 ASCII 运算符及单位即可读取 RTT。
    let pattern = RTT
        .get_or_init(|| regex::Regex::new(r"([=<])\s*(\d+(?:[.,]\d+)?)\s*ms\b").expect("ping reply RTT"));
    if let Some(capture) = pattern.captures(&lower) {
        if &capture[1] == "<" {
            return Ok(Echo::Reply(0.5));
        }
        if let Ok(ms) = capture[2].replace(',', ".").parse::<f64>() {
            return Ok(Echo::Reply(ms));
        }
    }
    if code == Some(0) {
        return Err("系统 ping 未返回可识别的逐包时延");
    }
    Ok(Echo::Lost)
}

async fn packet_echo(target: IpAddr, source: Option<Ipv4Addr>, size: u16) -> Result<Echo, &'static str> {
    if size > PACKET_LOSS_MAX_PUBLIC_SIZE {
        return Err("超出公网 ICMP 负载上限");
    }
    #[cfg(windows)]
    if let IpAddr::V4(ip) = target {
        return tokio::task::spawn_blocking(move || {
            win_direct::send_df_echo(source.unwrap_or(Ipv4Addr::UNSPECIFIED), ip, size)
        })
        .await
        .map_err(|_| "本机 ICMP 测量已中断")?;
    }
    #[cfg(not(windows))]
    let _ = source;
    let mut ping = tokio::process::Command::new(if cfg!(target_os = "macos") && target.is_ipv6() {
        "ping6"
    } else {
        "ping"
    });
    #[cfg(windows)]
    ping.creation_flags(nodedeck_domain::constants::CREATE_NO_WINDOW)
        .args(["-6", "-n", "1", "-w", &PACKET_LOSS_TIMEOUT_MS.to_string(), "-l"]);
    #[cfg(target_os = "macos")]
    ping.args(["-n", "-c", "1", "-D", "-s"]);
    #[cfg(not(any(windows, target_os = "macos")))]
    ping.args(["-n", "-c", "1", "-M", "do", "-s"]);
    ping.arg(size.to_string())
        .arg(target.to_string())
        .env("LC_ALL", "C")
        .kill_on_drop(true);
    let limit = Duration::from_millis(u64::from(PACKET_LOSS_TIMEOUT_MS));
    match timeout(limit, ping.output()).await {
        Ok(Ok(output)) => {
            let text = format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            parse_system_echo(&text, output.status.code())
        }
        Ok(Err(_)) => Err("无法启动系统 ping 工具"),
        Err(_) => Ok(Echo::Lost),
    }
}

impl DiagnosticsState {
    async fn measure_local_packet_loss(
        &self,
        target_ip: IpAddr,
        sizes: &[u16],
        count: u8,
    ) -> PacketLossLeg {
        let generation = ROUTE_GENERATION.load(Ordering::Acquire);
        let route = if target_ip.is_ipv4() {
            local_route(self, target_ip).await
        } else {
            LocalRoute::Unknown
        };
        let (source, interface) = match route {
            LocalRoute::Physical {
                ip: IpAddr::V4(ip),
                if_index: Some(index),
                ..
            } => (Some(ip), Some(format!("ifIndex {index}"))),
            _ => (None, None),
        };
        let mut buckets = Vec::with_capacity(sizes.len());
        let mut next_send = tokio::time::Instant::now();
        for &size in sizes {
            let mut sent = 0;
            let mut samples = Vec::with_capacity(usize::from(count));
            let mut mtu_blocked = false;
            let mut error = None;
            for _ in 0..count {
                tokio::time::sleep_until(next_send).await;
                next_send = tokio::time::Instant::now() + Duration::from_millis(PACKET_LOSS_INTERVAL_MS);
                match packet_echo(target_ip, source, size).await {
                    Ok(Echo::Reply(ms)) => samples.push(ms),
                    Ok(Echo::TooBig) => mtu_blocked = true,
                    Ok(Echo::Lost) => {}
                    Err(message) => {
                        error = Some(message.into());
                        break;
                    }
                }
                sent += 1;
            }
            buckets.push(summarize_packet_loss_samples(
                size,
                sent,
                &samples,
                mtu_blocked,
                error,
            ));
        }
        let verified = source.is_some()
            && generation == ROUTE_GENERATION.load(Ordering::Acquire)
            && buckets.iter().all(|bucket| bucket.error.is_none());
        let note = (!verified).then(|| {
            if source.is_none() {
                "按系统路由测量，未验证物理网卡绕过 TUN。"
            } else {
                "测量期间路由变更或绑定失败，未验证物理网卡绕过 TUN。"
            }
            .into()
        });
        PacketLossLeg {
            target: target_ip.to_string(),
            interface,
            bypass_verified: Some(verified),
            buckets,
            note,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemotePacketBucket {
    size_bytes: u16,
    sent: u8,
    received: u8,
    samples_ms: Vec<f64>,
    mtu_blocked: bool,
    error: Option<String>,
}

#[derive(Deserialize)]
struct RemotePacketLeg {
    target: String,
    interface: Option<String>,
    buckets: Vec<RemotePacketBucket>,
}

#[derive(Deserialize)]
struct RemotePacketReport {
    inbound: Option<RemotePacketLeg>,
    wireguard: Option<RemotePacketLeg>,
}

impl RemotePacketLeg {
    fn summarize(self, sizes: &[u16], max_size: u16, count: u8) -> Result<PacketLossLeg, &'static str> {
        if self.target.parse::<IpAddr>().is_err()
            || self
                .interface
                .as_deref()
                .is_some_and(|name| !valid_probe_interface(name))
            || self.buckets.len() != sizes.len()
        {
            return Err("远端大小包链路格式无效");
        }
        let mut buckets = Vec::with_capacity(sizes.len());
        for (raw, &size) in self.buckets.into_iter().zip(sizes) {
            if raw.size_bytes != size
                || size > max_size
                || raw.sent > count
                || (raw.sent != count && raw.error.is_none() && !raw.mtu_blocked)
                || raw.received > raw.sent
                || raw.samples_ms.len() > usize::from(raw.received)
                || raw.samples_ms.iter().any(|ms| !ms.is_finite() || *ms < 0.0)
            {
                return Err("远端大小包收发统计无效");
            }
            let bucket =
                summarize_packet_loss_samples(size, raw.sent, &raw.samples_ms, raw.mtu_blocked, raw.error)
                    .with_received_count(raw.received);
            buckets.push(bucket);
        }
        Ok(PacketLossLeg {
            target: self.target,
            interface: self.interface,
            buckets,
            ..Default::default()
        })
    }
}

async fn remote_packet_loss(
    ssh: &PersistentSshClient,
    target: Option<&SshTarget>,
    cfg: &AppConfig,
    carrier: Carrier,
    count: u8,
) -> Result<(Option<PacketLossLeg>, Option<PacketLossLeg>), &'static str> {
    const UNSUPPORTED: &str = "Alpine 或无 Python 3 的节点不支持远端回程与 WG 压测。";
    let target = target.ok_or(UNSUPPORTED)?;
    let policy = &cfg.probe_policy;
    let targets = resolve_effective_targets(policy, &target.node_id);
    let host = targets
        .get(carrier)
        .as_ref()
        .and_then(|entry| validate_probe_host(&entry.host, false).ok())
        .map(|(host, _)| host);
    let interface = policy.egress_interfaces.get(&target.node_id);
    if interface.is_some_and(|name| !valid_probe_interface(name)) {
        return Err("指定的回程出口网卡名称无效，已跳过远端压测。");
    }
    let params = json!({
        "count": count,
        "publicTarget": host,
        "publicSizes": PACKET_LOSS_PUBLIC_SIZES,
        "egressInterface": interface,
        "includeWireguard": true,
    });
    let (value, _) = ssh
        .call_target(target, "packet_loss_test", params, PACKET_LOSS_RPC_TIMEOUT_MS)
        .await
        .map_err(|err| match err.code.as_str() {
            "NO_PYTHON3" => UNSUPPORTED,
            "REMOTE_ERROR" => "远端拒绝压测，请检查公网目标解析、出口网卡与权限。",
            _ => "远端大小包压测失败，请检查 SSH 会话与远端工具。",
        })?;
    let report: RemotePacketReport = serde_json::from_value(value).map_err(|_| "远端大小包响应格式无效")?;
    if report.inbound.is_some() != host.is_some()
        || report
            .inbound
            .as_ref()
            .is_some_and(|leg| leg.interface.as_ref() != interface)
        || report
            .wireguard
            .as_ref()
            .is_some_and(|leg| leg.interface.is_none())
    {
        return Err("远端回程目标或出口绑定与请求不符");
    }
    let inbound = report
        .inbound
        .map(|leg| leg.summarize(PACKET_LOSS_PUBLIC_SIZES, PACKET_LOSS_MAX_PUBLIC_SIZE, count))
        .transpose()?;
    let wireguard = report
        .wireguard
        .map(|leg| leg.summarize(PACKET_LOSS_WG_SIZES, PACKET_LOSS_MAX_WG_SIZE, count))
        .transpose()?;
    Ok((inbound, wireguard))
}

fn is_pure_gateway(node: &ManagedNode, overview: &Value) -> bool {
    if overview["singbox"]["installed"] != false || overview["singbox"]["active"] == true {
        return false;
    }
    let tunnel = overview
        .get("wgTunnel")
        .filter(|value| !value.is_null())
        .unwrap_or(&overview["network"]["wireguard"]);
    tunnel["interface"].as_str().is_some_and(|name| !name.is_empty())
        || tunnel["interfaces"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["name"].is_string()))
        || node
            .asset_details
            .as_ref()
            .and_then(|details| details["serviceName"].as_str())
            .is_some_and(|name| name.to_ascii_lowercase().contains("wireguard"))
}

async fn packet_loss_row(
    state: &DiagnosticsState,
    ssh: &PersistentSshClient,
    cfg: &AppConfig,
    node: ManagedNode,
    carrier: Carrier,
    count: u8,
) -> NodePacketLossRow {
    let target = NodeDeckCore::resolve_vps_target(cfg, &node.id)
        .ok()
        .map(|(target, ..)| target);
    let port = if let Some(target) = &target {
        let binding = binding_key(target, cfg, &node.id);
        state.bind(&node.id, &binding).await;
        let configured = if node.is_primary {
            cfg.service_port
        } else {
            node.service_port
        };
        state.service_port(&binding, configured).await
    } else if node.service_port > 0 {
        node.service_port
    } else {
        DEFAULT_SERVICE_PORT
    };
    let local = async {
        let dst = public_addresses(&node.host, port)
            .await?
            .into_iter()
            .min_by_key(SocketAddr::is_ipv6)?;
        let leg = state
            .measure_local_packet_loss(dst.ip(), PACKET_LOSS_PUBLIC_SIZES, count)
            .await;
        Some((dst.to_string(), leg))
    };
    let (outbound, remote) = tokio::join!(
        local,
        remote_packet_loss(ssh, target.as_ref(), cfg, carrier, count)
    );
    let mut row = NodePacketLossRow {
        node_id: node.id,
        node_name: node.name,
        ..Default::default()
    };
    let mut issues = Vec::new();
    if let Some((endpoint, leg)) = outbound {
        row.endpoint = endpoint;
        row.outbound = Some(leg);
    } else {
        issues.push("无法确认节点的公网业务地址，已跳过去程。");
    }
    match remote {
        Ok((inbound, wireguard)) => {
            if inbound.is_none() {
                issues.push("该运营商未配置有效回程目标。");
            }
            row.inbound = inbound;
            row.wireguard = wireguard;
        }
        Err(message) => issues.push(message),
    }
    row.error = (!issues.is_empty()).then(|| issues.join(" "));
    row
}

pub(super) async fn run_fleet_packet_loss_test(
    core: &NodeDeckCore,
    carrier: Carrier,
    count: u8,
) -> Result<FleetPacketLossReport, CoreError> {
    validate_packet_loss_count(count)?;
    let _run = core
        .diagnostics
        .packet_loss_run
        .try_lock()
        .map_err(|_| CoreError::validation("大小包压测正在进行，请等待本轮完成"))?;
    let cfg = Arc::new(load_config_async().await);
    let cache = telemetry_store::load_telemetry_cache_async().await;
    let mut tasks = tokio::task::JoinSet::new();
    let limit = Arc::new(tokio::sync::Semaphore::new(MONITOR_CONCURRENCY));
    for (index, node) in packet_loss_nodes(&cfg).into_iter().enumerate() {
        let overview = cache
            .nodes
            .get(&node.id)
            .and_then(|cached| cached.overview.as_ref());
        if overview.is_some_and(|value| is_pure_gateway(&node, value)) {
            continue;
        }
        let cfg = Arc::clone(&cfg);
        let state = Arc::clone(&core.diagnostics);
        let ssh = Arc::clone(&core.ssh);
        let limit = Arc::clone(&limit);
        tasks.spawn(async move {
            let _permit = limit.acquire().await.expect("packet loss semaphore stays open");
            (
                index,
                packet_loss_row(&state, &ssh, &cfg, node, carrier, count).await,
            )
        });
    }
    let mut rows = std::collections::BTreeMap::new();
    while let Some(result) = tasks.join_next().await {
        let (index, row) = result.map_err(|_| CoreError::validation("大小包压测任务已中断"))?;
        rows.insert(index, row);
    }
    Ok(finalize_fleet_packet_loss_report(
        carrier,
        count,
        telemetry_store::now_ms(),
        rows.into_values().collect(),
    ))
}

impl NodeDeckCore {
    pub async fn run_bidirectional_route_trace(
        &self,
        node_id: &str,
        carrier: Carrier,
        skip_local_outbound: bool,
    ) -> Result<BidirectionalRouteTrace, CoreError> {
        let cfg = load_config_async().await;
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        let node = Self::vps_as_nat_view(&cfg, node_id)?;
        let binding = binding_key(&target, &cfg, node_id);
        self.diagnostics.bind(node_id, &binding).await;
        let port = self.diagnostics.service_port(&binding, node.service_port).await;
        let policy = &cfg.probe_policy;
        let targets = resolve_effective_targets(policy, node_id);
        let remote = targets
            .get(carrier)
            .as_ref()
            .ok_or_else(|| CoreError::validation("该运营商尚未配置有效探针目标"))?;
        let (host, _) = validate_probe_host(&remote.host, false)?;
        let interface = policy
            .egress_interfaces
            .get(node_id).map(String::as_str);
        let local = async {
            match destination(&node.public_ip, port).await {
                Some(dst) => {
                    let endpoint = dst.to_string();
                    let generation = ROUTE_GENERATION.load(Ordering::Acquire);
                    if skip_local_outbound {
                        let traces = self.diagnostics.traces.lock().await;
                        if let Some(cached) = traces.get(node_id).filter(|cached| {
                            cached.matches(&binding, &endpoint, generation)
                        }) {
                            return (endpoint, cached.leg.clone(), true);
                        }
                    }
                    let leg = outbound_route(&self.diagnostics, dst).await;
                    if leg.hops.iter().any(|hop| hop.ip.is_some()) {
                        let mut traces = self.diagnostics.traces.lock().await;
                        traces.retain(|_, cached| cached.at.elapsed() < Duration::from_secs(OUTBOUND_TRACE_TTL_SEC)
                            && cached.generation == generation);
                        traces.insert(node_id.into(), CachedTrace {
                            binding: binding.clone(), endpoint: endpoint.clone(), leg: leg.clone(),
                            at: Instant::now(), generation,
                        });
                    }
                    (endpoint, leg, false)
                },
                None => (
                    String::new(),
                    classify_route(
                        node.public_ip.clone(),
                        vec![],
                        None,
                        Some("无法确认公网业务地址，已跳过去程".into()),
                    ),
                    false,
                ),
            }
        };
        let params = json!({"host": host, "proto": remote.proto, "port": remote.port, "egressInterface": interface});
        let ((endpoint, outbound, outbound_reused), response) = tokio::join!(
            local,
            self.ssh
                .call_target(&target, "route_trace", params, TRACE_RPC_TIMEOUT_MS)
        );
        let actual_interface = response.as_ref().ok()
            .and_then(|(value, _)| value["egressInterface"].as_str())
            .filter(|name| crate::v3_mirror::valid_iface(name)).or(interface).unwrap_or("系统路由").to_owned();
        let (hops, note) = match response {
            Ok((mut value, _)) => match serde_json::from_value(value["hops"].take()) {
                Ok(rows) => (rows, value["note"].as_str().map(str::to_owned)),
                Err(_) => (vec![], Some("回程跳点格式无效".into())),
            },
            Err(_) => (
                vec![],
                Some("回程检测不可用，请检查 SSH 会话与远端工具".into()),
            ),
        };
        let inbound = classify_route(format!("{actual_interface} → {host}"), hops, None, note);
        Ok(BidirectionalRouteTrace {
            node_id: node_id.into(),
            carrier,
            endpoint,
            outbound,
            outbound_reused,
            inbound,
        })
    }

    pub async fn inspect_wireguard_mesh(
        &self,
        test_node_id: Option<String>,
    ) -> Result<Vec<MeshNode>, CoreError> {
        let cfg = load_config_async().await;
        let nodes = super::scan_nodes(&cfg)
            .into_iter()
            .filter(|n| !n.host.trim().is_empty())
            .collect::<Vec<_>>();
        if test_node_id
            .as_ref()
            .is_some_and(|id| !nodes.iter().any(|n| &n.node_id == id))
        {
            return Err(CoreError::validation("未找到要检测的隧道节点"));
        }
        let mut output = Vec::with_capacity(nodes.len());
        let mut tasks = tokio::task::JoinSet::new();
        let limit = std::sync::Arc::new(tokio::sync::Semaphore::new(MONITOR_CONCURRENCY));
        for node in &nodes {
            let target = Self::resolve_vps_target(&cfg, &node.node_id);
            let test = test_node_id.as_deref() == Some(&node.node_id);
            let id = node.node_id.clone();
            let ssh = self.ssh.clone();
            let limit = limit.clone();
            tasks.spawn(async move {
                let _permit = limit.acquire().await.expect("mesh semaphore stays open");
                let params = json!({"testDf":test, "dfPayload":WG_DF_PAYLOAD});
                let mut result = match target {
                    Ok((target, ..)) => match ssh
                        .call_target(&target, "wg_inspect", params, MESH_RPC_TIMEOUT_MS)
                        .await
                    {
                        Ok((value, _)) => {
                            serde_json::from_value::<MeshNode>(value).unwrap_or_else(|_| MeshNode {
                                note: Some("隧道摘要格式无效".into()),
                                ..Default::default()
                            })
                        }
                        Err(_) => MeshNode {
                            note: Some("SSH 或只读检查工具不可用".into()),
                            ..Default::default()
                        },
                    },
                    Err(_) => MeshNode {
                        note: Some("该节点适配器不支持 Python 体检".into()),
                        ..Default::default()
                    },
                };
                result.node_id = id;
                result
            });
        }
        while let Some(result) = tasks.join_next().await {
            output.push(result.map_err(|_| CoreError::validation("隧道检查任务已中断"))?);
        }
        output.sort_by_key(|n| nodes.iter().position(|entry| entry.node_id == n.node_id));
        correlate_mesh(&mut output);
        Ok(output)
    }

    pub async fn get_health_events(&self) -> Result<Vec<HealthEvent>, CoreError> {
        tokio::task::spawn_blocking(telemetry_store::get_health_events)
            .await
            .map_err(|_| CoreError::validation("读取健康事件失败"))
    }

    pub async fn clear_health_events(&self) -> Result<(), CoreError> {
        tokio::task::spawn_blocking(telemetry_store::clear_health_events)
            .await
            .map_err(|_| CoreError::validation("清空健康事件失败"))?
            .map_err(CoreError::validation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_loss_system_ping_distinguishes_timeout_mtu_and_tool_errors() {
        assert_eq!(
            parse_system_echo("64 bytes: time=3.25 ms", Some(0)),
            Ok(Echo::Reply(3.25))
        );
        assert_eq!(
            parse_system_echo("来自 192.0.2.1 的回复: 时间<1ms", Some(0)),
            Ok(Echo::Reply(0.5))
        );
        assert_eq!(
            parse_system_echo("Message too long, mtu=1320", Some(2)),
            Ok(Echo::TooBig)
        );
        assert_eq!(parse_system_echo("Request timed out.", Some(1)), Ok(Echo::Lost));
        assert!(parse_system_echo("ping: invalid option", Some(2)).is_err());
        assert!(parse_system_echo("", Some(0)).is_err());
    }

    #[test]
    fn packet_loss_rpc_checks_payload_order_and_keeps_received_without_rtt() {
        let leg = json!({
            "target": "192.0.2.2", "interface": "wg.test",
            "buckets": [
                {"sizeBytes":56, "sent":10, "received":3, "samplesMs":[0.5, 1.5], "mtuBlocked":false},
                {"sizeBytes":512, "sent":10, "received":0, "samplesMs":[], "mtuBlocked":false},
                {"sizeBytes":1292, "sent":0, "received":0, "samplesMs":[], "mtuBlocked":true}
            ]
        });
        let summarize = |value| {
            serde_json::from_value::<RemotePacketLeg>(value)
                .unwrap()
                .summarize(PACKET_LOSS_WG_SIZES, PACKET_LOSS_MAX_WG_SIZE, 10)
        };
        let parsed = summarize(leg.clone()).unwrap();
        let small = &parsed.buckets[0];
        assert_eq!(
            (small.received, small.loss_pct, small.avg_ms),
            (3, 70.0, Some(1.0))
        );
        assert_eq!(parsed.buckets[1].loss_pct, 100.0);
        assert!(parsed.buckets[2].mtu_blocked);
        for (key, value) in [("sizeBytes", 1400), ("received", 11), ("sent", 20)] {
            let mut invalid = leg.clone();
            invalid["buckets"][2][key] = json!(value);
            assert!(summarize(invalid).is_err());
        }
    }

    #[tokio::test]
    async fn packet_loss_skips_pure_gateway_and_isolates_unsupported_remote_adapter() {
        let cfg = nodedeck_domain::demo_data::demo_config();
        let nat = packet_loss_nodes(&cfg)
            .into_iter()
            .find(|n| n.node_role == "nat")
            .unwrap();
        let mut snapshot = json!({"singbox": {"installed": false}, "wgTunnel": {"interface":"wg0"}});
        assert!(is_pure_gateway(&nat, &snapshot));
        snapshot["singbox"]["installed"] = json!(true);
        assert!(!is_pure_gateway(&nat, &snapshot));
        // Live validation rejects documentation IPs before DNS or ICMP. NAT has no Python RPC.
        let row = packet_loss_row(
            &DiagnosticsState::default(),
            &PersistentSshClient::new(),
            &cfg,
            nat,
            Carrier::Ct,
            10,
        )
        .await;
        assert!(row.inbound.is_none() && row.wireguard.is_none() && row.outbound.is_none());
        let error = row.error.unwrap();
        assert!(error.contains("Alpine") && error.contains("跳过去程"));
    }

    #[test]
    fn successful_samples_survive_loss_and_use_even_median() {
        assert_eq!(successful_median([None, Some(18.0), Some(10.0)]), (Some(14.0), 2));
        assert_eq!(successful_median([None, Some(18.0), None]), (Some(18.0), 1));
        assert_eq!(successful_median([Some(f64::NAN), None, Some(-1.0)]), (None, 0));
        assert_eq!(successful_median([Some(30.0), Some(10.0), Some(20.0)]), (Some(20.0), 3));
    }

    #[test]
    fn physical_route_and_trace_expire_and_reject_different_bindings() {
        let mut route = CachedRoute { route: LocalRoute::Tunnel, at: Instant::now(), generation: 7 };
        assert!(route.is_current(7));
        assert!(!route.is_current(8));
        route.at = Instant::now() - Duration::from_secs(LOCAL_ROUTE_TTL_SEC);
        assert!(!route.is_current(7));
        let mut trace = CachedTrace { binding: "node-a".into(), endpoint: "192.0.2.1:443".into(),
            leg: classify_route("192.0.2.1".into(), Vec::new(), None, None),
            at: Instant::now(), generation: 7 };
        assert!(trace.matches("node-a", "192.0.2.1:443", 7));
        assert!(!trace.matches("node-b", "192.0.2.1:443", 7));
        assert!(!trace.matches("node-a", "192.0.2.2:443", 7));
        assert!(!trace.matches("node-a", "192.0.2.1:443", 8));
        trace.at = Instant::now() - Duration::from_secs(OUTBOUND_TRACE_TTL_SEC);
        assert!(!trace.matches("node-a", "192.0.2.1:443", 7));
    }

    #[tokio::test]
    async fn service_port_uses_tcp_config_and_respects_explicit_port() {
        let state = DiagnosticsState::default();
        let value = json!({"inbounds":[
            {"type":"hysteria2","listenPort":443},
            {"type":"tuic","listenPort":444},
            {"type":"vless","listenPort":8444},
            {"type":"trojan","listenPort":8445}]});
        state.remember_port("binding-a", &value).await;
        assert_eq!(state.service_port("binding-a", 0).await, 8444);
        assert_eq!(state.service_port("binding-a", 443).await, 443);
        assert_eq!(state.service_port("binding-b", 0).await, DEFAULT_SERVICE_PORT);
        state.remember_port("binding-a", &json!({"inbounds":[]})).await;
        assert_eq!(state.service_port("binding-a", 0).await, DEFAULT_SERVICE_PORT);
        assert_eq!(first_tcp_port(&json!({"inbounds":[{"type":"vless","listenPort":65536}]})), None);
    }

    #[tokio::test]
    async fn changed_binding_clears_routes_ports_and_outbound_trace() {
        let state = DiagnosticsState::default();
        state.bind("node", "first").await;
        state.ports.lock().await.insert("first".into(), 443);
        state.routes.lock().await.insert(IpAddr::from([192, 0, 2, 1]), CachedRoute {
            route: LocalRoute::Tunnel, at: Instant::now(),
            generation: ROUTE_GENERATION.load(Ordering::Acquire),
        });
        state.bind("node", "first").await;
        assert_eq!(state.routes.lock().await.len(), 1);
        state.bind("node", "second").await;
        assert!(state.routes.lock().await.is_empty());
        assert!(state.ports.lock().await.is_empty());
        assert!(state.traces.lock().await.is_empty());
    }

    #[test]
    fn unverified_adapter_output_cannot_become_a_direct_measurement() {
        let dst = IpAddr::from([203, 0, 113, 1]);
        assert_eq!(
            parse_route_source(dst, Some("tunnel\r\n")),
            LocalRoute::Tunnel
        );
        assert_eq!(
            parse_route_source(dst, Some("192.0.2.3\n")),
            LocalRoute::Physical {
                ip: IpAddr::from([192, 0, 2, 3]),
                if_index: None,
                bypassed_tun: false,
            }
        );
        assert_eq!(
            parse_route_source(dst, Some("bypass|9|192.0.2.3\r\n")),
            LocalRoute::Physical {
                ip: IpAddr::from([192, 0, 2, 3]),
                if_index: Some(9),
                bypassed_tun: true,
            }
        );
        for raw in [
            None,
            Some(""),
            Some("127.0.0.1"),
            Some("::1"),
            Some("0.0.0.0"),
            Some("2001:db8::1"),
            Some("192.0.2.3\n192.0.2.4"),
        ] {
            assert_eq!(parse_route_source(dst, raw), LocalRoute::Unknown);
        }
    }
}
