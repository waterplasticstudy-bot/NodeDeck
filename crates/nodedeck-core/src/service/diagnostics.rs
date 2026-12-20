//! On-demand diagnostics. Live-only IO is kept out of the domain and Demo paths.
use super::{load_config_async, NodeDeckCore};
use crate::telemetry_store::{self, HealthEvent};
use nodedeck_domain::constants::{
    DEFAULT_SERVICE_PORT, HOP_PROBE_SAMPLE_COUNT, MESH_RPC_TIMEOUT_MS, MONITOR_CONCURRENCY,
    TCP_PING_TIMEOUT_MS, TRACE_DEFAULT_EGRESS, TRACE_RPC_TIMEOUT_MS, WG_DF_PAYLOAD,
};
use nodedeck_domain::model::{Carrier, CoreError};
use nodedeck_domain::probe_policy::{
    is_globally_routable_ip, resolve_effective_targets, validate_probe_host,
};
use nodedeck_domain::route_classify::{
    classify_route, correlate_mesh, BidirectionalRouteTrace, MeshNode, RouteLeg,
};
use serde_json::json;
use std::net::{IpAddr, SocketAddr};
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

#[derive(Debug, PartialEq)]
enum LocalRoute {
    Physical {
        ip: IpAddr,
        if_index: Option<u32>,
        bypassed_tun: bool,
    },
    Tunnel,
    Unknown,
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
        let mut reply_buf = [0u8; 1024];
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
                    reply_buf.as_mut_ptr(),
                    reply_buf.len() as u32,
                    wait_ms,
                )
            };
            if count > 0 {
                let rep = unsafe { &*(reply_buf.as_ptr() as *const IcmpEchoReply) };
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

async fn local_route(ip: IpAddr) -> LocalRoute {
    parse_route_source(ip, route_output(ip).await.as_deref())
}

pub(super) async fn direct_latency(host: &str, port: u16) -> Result<f64, &'static str> {
    let dst = destination(host, port)
        .await
        .ok_or("业务端点未解析为可验证的公网地址")?;
    let (source, if_index, bypassed_tun) = match local_route(dst.ip()).await {
        LocalRoute::Physical {
            ip,
            if_index,
            bypassed_tun,
        } => (ip, if_index, bypassed_tun),
        LocalRoute::Tunnel => return Err("系统路由使用虚拟网卡，无法验证直连"),
        LocalRoute::Unknown => return Err("无法核实物理网卡与系统路由，直连待核"),
    };
    let mut samples = [0.0; HOP_PROBE_SAMPLE_COUNT as usize];
    for sample in &mut samples {
        let socket = if source.is_ipv4() {
            TcpSocket::new_v4()
        } else {
            TcpSocket::new_v6()
        }
        .map_err(|_| "无法创建 TCP 套接字")?;
        #[cfg(windows)]
        if let Some(idx) = if_index.filter(|_| source.is_ipv4()) {
            if !win_direct::bind_unicast_if(&socket, idx) && bypassed_tun {
                return Err("物理网卡接口绑定失败，无法绕过虚拟网卡");
            }
        }
        #[cfg(not(windows))]
        let _ = (if_index, bypassed_tun);
        socket
            .bind(SocketAddr::new(source, 0))
            .map_err(|_| "无法绑定物理网卡地址")?;
        let start = Instant::now();
        let stream = timeout(TCP_TIMEOUT, socket.connect(dst))
            .await
            .map_err(|_| "物理网卡直连业务端口超时")?
            .map_err(|_| "业务端口握手失败")?;
        *sample = start.elapsed().as_secs_f64() * 1000.0;
        if stream.local_addr().map(|a| a.ip()).ok() != Some(source) {
            return Err("握手源地址与物理网卡不一致");
        }
    }
    samples.sort_by(f64::total_cmp);
    Ok(samples[samples.len() / 2])
}

#[cfg(windows)]
async fn outbound_route(dst: SocketAddr) -> RouteLeg {
    use nodedeck_domain::constants::{TRACE_HOPS, TRACE_WAIT_MS};
    use nodedeck_domain::route_classify::parse_tracert;
    let target = dst.ip().to_string();
    let route = local_route(dst.ip()).await;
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
async fn outbound_route(dst: SocketAddr) -> RouteLeg {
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
    ) -> Result<BidirectionalRouteTrace, CoreError> {
        let cfg = load_config_async().await;
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        let node = Self::vps_as_nat_view(&cfg, node_id)?;
        let port = if node.service_port == 0 {
            DEFAULT_SERVICE_PORT
        } else {
            node.service_port
        };
        let policy = &cfg.probe_policy;
        let targets = resolve_effective_targets(policy, node_id);
        let remote = targets
            .get(carrier)
            .as_ref()
            .ok_or_else(|| CoreError::validation("该运营商尚未配置有效探针目标"))?;
        let (host, _) = validate_probe_host(&remote.host, false)?;
        let interface = policy
            .egress_interfaces
            .get(node_id)
            .map_or(TRACE_DEFAULT_EGRESS, String::as_str);
        let local = async {
            match destination(&node.public_ip, port).await {
                Some(dst) => (dst.to_string(), outbound_route(dst).await),
                None => (
                    String::new(),
                    classify_route(
                        node.public_ip.clone(),
                        vec![],
                        None,
                        Some("无法确认公网业务地址，已跳过去程".into()),
                    ),
                ),
            }
        };
        let params = json!({"host": host, "egressInterface": interface});
        let ((endpoint, outbound), response) = tokio::join!(
            local,
            self.ssh
                .call_target(&target, "route_trace", params, TRACE_RPC_TIMEOUT_MS)
        );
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
        let inbound = classify_route(format!("{interface} → {host}"), hops, None, note);
        Ok(BidirectionalRouteTrace {
            node_id: node_id.into(),
            carrier,
            endpoint,
            outbound,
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
