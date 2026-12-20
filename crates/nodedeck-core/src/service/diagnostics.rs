//! On-demand diagnostics. Live-only IO is kept out of the domain and Demo paths.
use super::{load_config_async, NodeDeckCore};
use crate::telemetry_store::{self, HealthEvent};
use nodedeck_domain::constants::{
    DEFAULT_SERVICE_PORT, MESH_RPC_TIMEOUT_MS, MONITOR_CONCURRENCY,
    TCP_PING_TIMEOUT_MS, TRACE_RPC_TIMEOUT_MS, WG_DF_PAYLOAD,
    LOCAL_ROUTE_TTL_SEC, OUTBOUND_TRACE_TTL_SEC, LINK_SAMPLE_STAGGER_MS,
};
use nodedeck_domain::model::{Carrier, CoreError};
use nodedeck_domain::probe_policy::{
    is_globally_routable_ip, resolve_effective_targets, validate_probe_host,
};
use nodedeck_domain::route_classify::{
    classify_route, correlate_mesh, BidirectionalRouteTrace, MeshNode, RouteLeg,
};
use serde_json::json;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(windows)]
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::net::{lookup_host, TcpSocket};
use tokio::time::timeout;

const TCP_TIMEOUT: Duration = Duration::from_millis(TCP_PING_TIMEOUT_MS);

async fn destination(host: &str, port: u16) -> Option<SocketAddr> {
    let (host, _) = validate_probe_host(host, false).ok()?;
    let mut addresses = timeout(TCP_TIMEOUT, lookup_host((host.as_str(), port)))
        .await
        .ok()?
        .ok()?;
    let first = addresses.next()?;
    if !is_globally_routable_ip(first.ip(), false)
        || addresses.any(|a| !is_globally_routable_ip(a.ip(), false))
    {
        return None;
    }
    Some(first)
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
    use nodedeck_domain::constants::{TRACE_HOPS, TRACE_WAIT_MS};
    use nodedeck_domain::route_classify::RouteHop;
    use std::ffi::c_void;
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
    let mut routes = state.routes.lock().await;
    let generation = ROUTE_GENERATION.load(Ordering::Acquire);
    routes.retain(|_, cached| cached.is_current(generation));
    if let Some(cached) = routes.get(&ip) {
        return cached.route.clone();
    }
    let route = parse_route_source(ip, route_output(ip).await.as_deref());
    if !matches!(route, LocalRoute::Unknown) && ROUTE_GENERATION.load(Ordering::Acquire) == generation {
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
