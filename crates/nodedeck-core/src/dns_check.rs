//! 通过 HTTPS 查询公网 DNS，TCP 验证始终直连用户填写的目标 IP。
use nodedeck_domain::constants::{
    CF_IPV4_PREFIXES, CF_IPV6_PREFIXES, CF_PROXY_WARNING, DOH_ENDPOINTS, DOH_TIMEOUT_MS,
    DOMAIN_NAME_PATTERN, SETUP_MAX_CHECK_PORTS, TCP_PING_TIMEOUT_MS,
};
use crate::ssh_client::SshError;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::task::JoinSet;
use tokio::time::timeout;

static DOMAIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(DOMAIN_NAME_PATTERN).expect("valid DNS name regex"));

pub(crate) fn validate_domain(domain: &str) -> Result<(), SshError> {
    if domain.len() > 253 || !DOMAIN.is_match(domain) {
        return Err(SshError::new(
            "VALIDATION_ERROR",
            "请输入完整域名，国际化域名请先转为 Punycode",
            None,
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
struct Answer {
    #[serde(rename = "type")]
    kind: u16,
    data: String,
}

#[derive(Deserialize)]
struct DnsResponse {
    #[serde(rename = "Status")]
    status: u16,
    #[serde(default, rename = "Answer")]
    answers: Vec<Answer>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PortResult {
    pub port: u16,
    pub reachable: bool,
    pub latency_ms: Option<u64>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DnsVerifyReport {
    pub ips: Vec<IpAddr>,
    pub matches: bool,
    pub cloudflare: bool,
    pub warning: String,
    pub ports: Vec<PortResult>,
}

fn fake_ip(ip: IpAddr) -> bool {
    matches!(ip.to_canonical(), IpAddr::V4(addr) if matches!(addr.octets(), [198, 18 | 19, _, _]))
}

fn cloudflare_proxy(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(addr) => CF_IPV4_PREFIXES.iter().any(|&(base, bits)| {
            (u32::from(addr) ^ u32::from_be_bytes(base)).leading_zeros() >= bits
        }),
        IpAddr::V6(addr) => CF_IPV6_PREFIXES
            .iter()
            .any(|&(base, bits)| ((u128::from(addr) >> 96) as u32 ^ base).leading_zeros() >= bits),
    }
}

fn parse_response(response: DnsResponse, kind: u16) -> Option<Vec<IpAddr>> {
    // NXDOMAIN 是有效的否定答复。SERVFAIL、拒答及伪地址交给备用端点。
    if response.status == 3 {
        return Some(Vec::new());
    }
    if response.status != 0 {
        return None;
    }
    let mut ips = Vec::new();
    for answer in response.answers.into_iter().filter(|rr| rr.kind == kind) {
        let ip = answer.data.parse::<IpAddr>().ok()?;
        if fake_ip(ip) || ip.is_ipv4() != (kind == 1) {
            return None;
        }
        if !ips.contains(&ip) {
            ips.push(ip);
        }
    }
    Some(ips)
}

async fn query(client: &reqwest::Client, domain: &str, kind: u16) -> Result<Vec<IpAddr>, SshError> {
    let record = if kind == 1 { "A" } else { "AAAA" };
    for endpoint in DOH_ENDPOINTS {
        let request = client
            .get(*endpoint)
            .header(reqwest::header::ACCEPT, "application/dns-json")
            .query(&[("name", domain), ("type", record)]);
        let Ok(response) = request
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
        else {
            continue;
        };
        if let Ok(data) = response.json::<DnsResponse>().await {
            if let Some(ips) = parse_response(data, kind) {
                return Ok(ips);
            }
        }
    }
    Err(SshError::new(
        "DNS_ERROR",
        format!("主备 DoH 均未返回有效的 {record} 答复，请重试"),
        None,
    ))
}

async fn check_tcp(ip: IpAddr, ports: &[u16]) -> Result<Vec<PortResult>, SshError> {
    let mut tasks = JoinSet::new();
    for &port in ports {
        tasks.spawn(async move {
            let start = Instant::now();
            let connect = TcpStream::connect(SocketAddr::new(ip, port));
            let reachable = matches!(
                timeout(Duration::from_millis(TCP_PING_TIMEOUT_MS), connect).await,
                Ok(Ok(_))
            );
            PortResult {
                port,
                reachable,
                latency_ms: reachable.then(|| start.elapsed().as_millis() as u64),
            }
        });
    }
    let mut results = Vec::new();
    while let Some(result) = tasks.join_next().await {
        results.push(result.map_err(|_| SshError::new("TCP_ERROR", "端口检测意外中断", None))?);
    }
    results.sort_by_key(|item| item.port);
    Ok(results)
}

fn report(
    ips: Vec<IpAddr>,
    expected: IpAddr,
    gray: bool,
    ports: Vec<PortResult>,
) -> DnsVerifyReport {
    let cloudflare = ips.iter().copied().any(cloudflare_proxy);
    let warning = if gray && cloudflare {
        CF_PROXY_WARNING.to_owned()
    } else {
        String::new()
    };
    DnsVerifyReport {
        matches: ips.contains(&expected),
        cloudflare,
        ips,
        warning,
        ports,
    }
}

pub async fn verify_domain_dns(
    domain: &str,
    expected_ip: &str,
    require_gray_cloud: bool,
    check_ports: &[u16],
) -> Result<DnsVerifyReport, SshError> {
    validate_domain(domain)?;
    let ip = expected_ip
        .parse::<IpAddr>()
        .map_err(|_| SshError::new("VALIDATION_ERROR", "请填写目标 IPv4 或 IPv6 地址", None))?;
    if fake_ip(ip) || ip.is_multicast() || ip.is_unspecified() || ip.to_canonical().is_loopback() {
        return Err(SshError::new(
            "VALIDATION_ERROR",
            "请填写真实服务器 IP，不能使用 Fake-IP 或本机地址",
            None,
        ));
    }
    if check_ports.len() > SETUP_MAX_CHECK_PORTS || check_ports.contains(&0) {
        return Err(SshError::new(
            "VALIDATION_ERROR",
            "端口数超限或包含无效端口",
            None,
        ));
    }
    let mut ports = check_ports.to_vec();
    ports.sort_unstable();
    ports.dedup();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(DOH_TIMEOUT_MS))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| SshError::new("DNS_ERROR", "无法初始化 HTTPS 解析器", None))?;
    let (mut ips, ipv6, results) = tokio::try_join!(
        query(&client, domain, 1),
        query(&client, domain, 28),
        check_tcp(ip, &ports)
    )?;
    ips.extend(ipv6);
    Ok(report(ips, ip, require_gray_cloud, results))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dns_name_whitelist_rejects_injection_and_invalid_labels() {
        for name in ["example.com", "a-b.example.com", "xn--fsq.example.com"] {
            assert!(validate_domain(name).is_ok());
        }
        for name in [
            "",
            "example",
            "-a.example.com",
            "a-.example.com",
            "a..example.com",
            "192.0.2.8",
            "example.com;id",
            "example.com\n",
            "$(id).example.com",
            "example.com:443",
        ] {
            assert!(validate_domain(name).is_err(), "{name:?}");
        }
        assert!(validate_domain(&format!("{}.example.com", "a".repeat(64))).is_err());
    }

    #[test]
    fn doh_filters_cnames_duplicates_and_failure_status() {
        let data = serde_json::from_value(json!({"Status":0,"Answer":[
            {"type":5,"data":"example.com."},
            {"type":1,"data":"192.0.2.1"},
            {"type":1,"data":"192.0.2.1"}
        ]}))
        .unwrap();
        let ips = parse_response(data, 1).unwrap();
        let expected = "192.0.2.1".parse().unwrap();
        assert_eq!(ips, vec![expected]);
        assert!(report(ips, expected, true, vec![]).matches);
        for status in [0, 2, 3] {
            let empty = serde_json::from_value(json!({"Status":status})).unwrap();
            assert_eq!(parse_response(empty, 28).is_some(), status != 2);
        }
    }

    #[test]
    fn proxy_warning_is_conditional_and_covers_both_families() {
        let expected = "203.0.113.17".parse().unwrap();
        // 从生产前缀表取边界值，测试数据不写入第三方主机地址。
        let v4 = IpAddr::from(CF_IPV4_PREFIXES[0].0);
        let v6 = IpAddr::from((u128::from(CF_IPV6_PREFIXES[0].0) << 96).to_be_bytes());
        let data =
            serde_json::from_value(json!({"Status":0,"Answer":[{"type":28,"data":v6}]})).unwrap();
        assert_eq!(parse_response(data, 28).unwrap(), vec![v6]);
        for addr in [v4, v6] {
            let result = report(vec![addr], expected, true, vec![]);
            assert!(!result.matches && result.cloudflare && result.warning.contains("灰云"));
            assert!(report(vec![addr], expected, false, vec![])
                .warning
                .is_empty());
        }
        assert!(!cloudflare_proxy(expected));
    }

    #[tokio::test]
    async fn validation_precedes_all_network_io() {
        for ports in [vec![0], vec![443; SETUP_MAX_CHECK_PORTS + 1]] {
            assert!(
                verify_domain_dns("example.com", "198.51.100.3", true, &ports)
                    .await
                    .is_err()
            );
        }
    }
}
