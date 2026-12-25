//! 无 UI 依赖的 POSIX 主机体检与官方 sing-box 安装。

use nodedeck_domain::constants::{
    PROVISION_INSTALL_TIMEOUT_MS, PROVISION_PREFLIGHT_TIMEOUT_MS, RELEASE_CONNECT_TIMEOUT_SECS,
    RELEASE_DOWNLOAD_TIMEOUT_SECS, SERVER_TUNING_DNS_CACHE_CAPACITY,
    SERVER_TUNING_DOH_FALLBACK_HOST, SERVER_TUNING_DOH_PATH, SERVER_TUNING_DOH_PRIMARY_HOST,
    SERVER_TUNING_GOGC, SERVER_TUNING_NICE, SERVER_TUNING_SMALL_MEM_MIB, SERVER_TUNING_SSRF_CIDRS,
    SINGBOX_APT_KEY_URL, SINGBOX_APT_URI, SINGBOX_BLOCK_REMOVED_VER, SINGBOX_MIN_VER_ANYTLS,
    SINGBOX_RELEASE_API, SINGBOX_RELEASE_DOWNLOAD,
};
use crate::ssh_client::{exec_ssh_script, validate_ssh_target, SshError, SshTarget};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::time::Duration;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightReport {
    pub os: String,
    pub distro: String,
    pub arch: String,
    pub init: String,
    pub singbox_path: String,
    pub singbox_version: String,
    pub supports_anytls: bool,
    pub wg_installed: bool,
    pub wireguard_kernel: bool,
    pub ssh_ports: Vec<u16>,
    pub listeners: Vec<String>,
    pub ufw_status: String,
    pub config_path: String,
    pub config_exists: bool,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct InstallSingboxRequest {
    #[serde(default)]
    pub upgrade: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallReport {
    pub skipped: bool,
    pub version: String,
    pub message: String,
    pub config_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerTuningItem {
    pub id: String,
    pub label: String,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerTuningInspection {
    pub supported: bool,
    pub unsupported_reason: String,
    pub role: String,
    pub iface: String,
    pub mem_total_mib: u64,
    pub mem_tier: String,
    pub singbox_version: String,
    pub has_global_ipv6: bool,
    pub ipv6_mac_leak: bool,
    pub networkd_version: u32,
    pub can_apply_ipv6_privacy_token: bool,
    pub can_disable_link_local_ipv6: bool,
    pub items: Vec<ServerTuningItem>,
    pub latest_backup_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServerTuningApplyRequest {
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub enable_ipv6_privacy_token: bool,
    #[serde(default)]
    pub disable_link_local_ipv6: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerTuningApplyResult {
    pub ok: bool,
    pub backup_dir: String,
    pub restore_script: String,
    pub applied: Vec<String>,
    pub notes: Vec<String>,
    pub inspection: ServerTuningInspection,
}

const PREFLIGHT_SCRIPT: &str = r#"set -eu
printf 'os\t%s\n' "$(uname -s)"
distro=unknown
if [ -r /etc/os-release ]; then . /etc/os-release; distro=${ID:-unknown}; fi
printf 'distro\t%s\n' "$distro"
arch=$(uname -m)
case "$arch" in x86_64|amd64) arch=amd64;; aarch64|arm64) arch=arm64;; esac
printf 'arch\t%s\n' "$arch"
init=unknown
if [ -d /run/systemd/system ] && command -v systemctl >/dev/null 2>&1; then init=systemd
elif command -v rc-service >/dev/null 2>&1; then init=openrc; fi
printf 'init\t%s\n' "$init"
sb=$(command -v sing-box || true)
if [ -z "$sb" ] && [ -x /usr/local/bin/sing-box ]; then sb=/usr/local/bin/sing-box; fi
printf 'singboxPath\t%s\n' "$sb"
if [ -n "$sb" ]; then printf 'singboxVersion\t%s\n' "$("$sb" version 2>/dev/null | head -n 1)"; fi
if command -v wg >/dev/null 2>&1; then printf 'wgInstalled\ttrue\n'; fi
if [ -d /sys/module/wireguard ] || { command -v modinfo >/dev/null 2>&1 && modinfo wireguard >/dev/null 2>&1; } || { [ -r /proc/config.gz ] && zcat /proc/config.gz 2>/dev/null | grep -q '^CONFIG_WIREGUARD=[ym]$'; } || { [ -r "/boot/config-$(uname -r)" ] && grep -q '^CONFIG_WIREGUARD=[ym]$' "/boot/config-$(uname -r)"; }; then printf 'wireguardKernel\ttrue\n'; fi
sshd_bin=$(command -v sshd || true)
if [ -z "$sshd_bin" ] && [ -x /usr/sbin/sshd ]; then sshd_bin=/usr/sbin/sshd; fi
if [ -n "$sshd_bin" ]; then "$sshd_bin" -T 2>/dev/null | awk '$1 == "port" {print "sshPort\t" $2}' || true; fi
if [ -n "${SSH_CONNECTION:-}" ]; then printf '%s\n' "$SSH_CONNECTION" | awk 'NF == 4 {print "sshPort\t" $4}'; fi
if command -v ss >/dev/null 2>&1; then
  ss -tlnpH 2>/dev/null | awk '/sshd/ {n=split($4,a,":"); print "sshPort\t" a[n]}' || true
  ss -tulnpH 2>/dev/null | awk '{n=split($5,a,":"); if (a[n] == 80 || a[n] == 443) print "listener\t" $0}' || true
fi
if command -v ufw >/dev/null 2>&1; then printf 'ufwStatus\t%s\n' "$(ufw status 2>&1 | head -n 1)"; else printf 'ufwStatus\tunavailable\n'; fi
cfg=/etc/sing-box/config.json
for path in /etc/sing-box/config.json /usr/local/etc/sing-box/config.json; do
  if [ -f "$path" ]; then cfg=$path; printf 'configExists\ttrue\n'; break; fi
done
printf 'configPath\t%s\n' "$cfg"
"#;

fn validation(message: impl Into<String>) -> SshError {
    SshError::new("VALIDATION_ERROR", message, None)
}

fn version_tuple(raw: &str) -> Option<(u64, u64, u64)> {
    let token = raw.split_whitespace().find(|s| {
        s.trim_start_matches('v')
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    })?;
    let clean = token.trim_start_matches('v');
    let mut parts = clean.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.split('-').next()?.parse().ok()?;
    if parts.next().is_some() || clean.contains('-') {
        return None;
    }
    Some((major, minor, patch))
}

fn meets_minimum(raw: &str) -> bool {
    version_tuple(raw)
        .is_some_and(|v| v >= version_tuple(SINGBOX_MIN_VER_ANYTLS).expect("minimum version"))
}

fn parse_preflight(raw: &str) -> Result<PreflightReport, SshError> {
    let mut report = PreflightReport {
        os: String::new(),
        distro: String::new(),
        arch: String::new(),
        init: String::new(),
        singbox_path: String::new(),
        singbox_version: String::new(),
        supports_anytls: false,
        wg_installed: false,
        wireguard_kernel: false,
        ssh_ports: Vec::new(),
        listeners: Vec::new(),
        ufw_status: String::new(),
        config_path: String::new(),
        config_exists: false,
    };
    let mut ports = BTreeSet::new();
    for (key, value) in raw.lines().filter_map(|line| line.split_once('\t')) {
        match key {
            "os" => report.os = value.into(),
            "distro" => report.distro = value.into(),
            "arch" => report.arch = value.into(),
            "init" => report.init = value.into(),
            "singboxPath" => report.singbox_path = value.into(),
            "singboxVersion" => report.singbox_version = value.into(),
            "wgInstalled" => report.wg_installed = value == "true",
            "wireguardKernel" => report.wireguard_kernel = value == "true",
            "sshPort" => {
                if let Ok(port @ 1..=65535) = value.parse::<u16>() {
                    ports.insert(port);
                }
            }
            "listener" => report.listeners.push(value.into()),
            "ufwStatus" => report.ufw_status = value.into(),
            "configPath" => report.config_path = value.into(),
            "configExists" => report.config_exists = value == "true",
            _ => {}
        }
    }
    if report.os.is_empty() || report.arch.is_empty() || report.init.is_empty() {
        return Err(validation("SSH 体检响应缺少系统字段"));
    }
    report.supports_anytls = meets_minimum(&report.singbox_version);
    report.ssh_ports = ports.into_iter().collect();
    Ok(report)
}

pub async fn preflight_machine(target: &SshTarget) -> Result<PreflightReport, SshError> {
    validate_ssh_target(target)?;
    parse_preflight(
        &exec_ssh_script(target, PREFLIGHT_SCRIPT, PROVISION_PREFLIGHT_TIMEOUT_MS).await?,
    )
}

struct ReleaseAsset {
    version: String,
    name: String,
    url: String,
    digest: Option<String>,
    checksum_url: Option<String>,
}

fn official_asset_url(value: &str, tag: &str, name: &str) -> bool {
    value == format!("{SINGBOX_RELEASE_DOWNLOAD}/{tag}/{name}")
}

fn parse_release(value: &Value, arch: &str) -> Result<ReleaseAsset, SshError> {
    let tag = value["tag_name"]
        .as_str()
        .ok_or_else(|| validation("官方版本信息缺少标签"))?;
    if !tag.starts_with('v')
        || !tag[1..].bytes().all(|b| b.is_ascii_digit() || b == b'.')
        || version_tuple(tag).is_none()
        || !meets_minimum(tag)
    {
        return Err(validation("官方版本号无效或低于最低版本"));
    }
    if !matches!(arch, "amd64" | "arm64") {
        return Err(validation("仅支持 amd64 / arm64"));
    }
    let version = &tag[1..];
    let name = format!("sing-box-{version}-linux-{arch}.tar.gz");
    let assets = value["assets"]
        .as_array()
        .ok_or_else(|| validation("官方发布缺少资产列表"))?;
    let asset = assets
        .iter()
        .find(|asset| asset["name"] == name)
        .ok_or_else(|| validation("官方发布缺少当前架构安装包"))?;
    let url = asset["browser_download_url"].as_str().unwrap_or("");
    if !official_asset_url(url, tag, &name) {
        return Err(validation("安装包 URL 不属于指定官方发布"));
    }
    let digest = asset["digest"]
        .as_str()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .filter(|digest| digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase);
    let checksum_url = assets.iter().find_map(|asset| {
        let name = asset["name"].as_str()?;
        if !matches!(name, "checksums.txt" | "sha256sums.txt" | "SHA256SUMS") {
            return None;
        }
        let url = asset["browser_download_url"].as_str()?;
        official_asset_url(url, tag, name).then(|| url.to_string())
    });
    if digest.is_none() && checksum_url.is_none() {
        return Err(validation("官方安装包缺少 SHA-256 校验信息"));
    }
    Ok(ReleaseAsset {
        version: version.into(),
        name,
        url: url.into(),
        digest,
        checksum_url,
    })
}

const INSTALL_SCRIPT: &str = r#"set -eu
export LC_ALL=C
[ "$(id -u)" -eq 0 ] || { echo '安装需要 root SSH 用户' >&2; exit 1; }
case "$init" in systemd|openrc) ;; *) echo '无法识别服务管理器' >&2; exit 1;; esac
umask 077
work=$(mktemp -d /tmp/nodedeck-install.XXXXXX)
changed=0
cfg_created=0
service_changed=0
binary_had_old=0
cfg_had_old=0
success=0
lock_held=0
config_locked=0
existing_service=0
was_enabled=0
staged_binary=''
staged_config=''
staged_service=''
rollback() {
  code=$?
  trap - EXIT HUP INT TERM
  set +e
  if [ "$success" -eq 0 ] && [ "$config_locked" -eq 1 ]; then
    if [ "$changed" -eq 1 ]; then
      if [ "$binary_had_old" -eq 1 ]; then cp "$work/old-binary" "$sb.rollback" && chmod 755 "$sb.rollback" && mv -f "$sb.rollback" "$sb"; else rm -f "$sb"; fi
    fi
    if [ "$cfg_created" -eq 1 ]; then rm -f "$cfg"; fi
    if [ "$service_started" -eq 1 ] && [ "$was_active" -eq 0 ]; then
      if [ "$init" = systemd ]; then systemctl stop sing-box; else rc-service sing-box stop; fi
    fi
    if [ "$service_started" -eq 1 ] && [ "$was_enabled" -eq 0 ]; then
      if [ "$init" = systemd ]; then systemctl disable sing-box; else rc-update del sing-box default; fi
    fi
    if [ "$service_changed" -eq 1 ]; then rm -f "$service_file"; fi
    if [ "$init" = systemd ]; then systemctl daemon-reload >/dev/null 2>&1 || true; else :; fi
    if [ "$was_active" -eq 1 ] && [ "$service_started" -eq 1 ]; then
      if [ "$init" = systemd ]; then systemctl restart sing-box >/dev/null 2>&1 || true; else rc-service sing-box restart >/dev/null 2>&1 || true; fi
    fi
  fi
  rm -rf "$work"
  if [ -n "$staged_binary" ]; then rm -f "$staged_binary"; fi
  if [ -n "$staged_config" ]; then rm -f "$staged_config"; fi
  if [ -n "$staged_service" ]; then rm -f "$staged_service"; fi
  if [ "$config_locked" -eq 1 ]; then rmdir "$cfg.nodedeck-lock" || true; fi
  if [ "$lock_held" -eq 1 ]; then rmdir /run/nodedeck-install.lock || true; fi
  exit "$code"
}
was_active=0
service_started=0
service_file=/etc/systemd/system/sing-box.service
trap rollback EXIT
trap 'exit 1' HUP INT TERM
if mkdir /run/nodedeck-install.lock 2>/dev/null; then lock_held=1
else echo '另一项安装尚未结束，请等待后重试' >&2; exit 1; fi
mkdir -p "$(dirname "$cfg")"
if mkdir "$cfg.nodedeck-lock" 2>/dev/null; then config_locked=1
else echo '配置正在变更，请稍后重试' >&2; exit 1; fi
if [ "$init" = systemd ]; then
  systemctl is-active --quiet sing-box && was_active=1 || true
  systemctl is-enabled --quiet sing-box && was_enabled=1 || true
  systemctl cat sing-box >/dev/null 2>&1 && existing_service=1 || true
else
  service_file=/etc/init.d/sing-box
  rc-service sing-box status >/dev/null 2>&1 && was_active=1 || true
  [ ! -L /etc/runlevels/default/sing-box ] || was_enabled=1
fi
if [ -e "$service_file" ] || [ -L "$service_file" ]; then existing_service=1; fi
if [ -f "$cfg" ]; then cfg_had_old=1; fi
download() {
  if command -v curl >/dev/null 2>&1; then curl --fail --show-error --silent --location --proto '=https' --tlsv1.2 --connect-timeout "$connect_timeout" --max-time "$download_timeout" "$1" -o "$2"
  elif command -v wget >/dev/null 2>&1; then wget -T "$download_timeout" -O "$2" "$1"
  else echo '需要 curl 或 wget 下载官方文件' >&2; return 1; fi
}
if [ "$install_binary" -eq 1 ]; then
  if [ -z "$sb" ]; then sb=/usr/local/bin/sing-box; fi
  if [ -f "$sb" ]; then binary_had_old=1; cp "$sb" "$work/old-binary"; fi
  if [ "$method" = apt ]; then
    download "$apt_key" "$work/sagernet.asc"
    grep -q -- 'BEGIN PGP PUBLIC KEY BLOCK' "$work/sagernet.asc"
    mkdir "$work/lists" "$work/lists/partial" "$work/sources.d" "$work/cache"
    : > "$work/empty.list"
    printf 'Types: deb\nURIs: %s\nSuites: *\nComponents: *\nEnabled: yes\nSigned-By: %s/sagernet.asc\n' "$apt_uri" "$work" > "$work/sources.d/sagernet.sources"
    official_apt() {
      apt-get -o APT::Sandbox::User=root -o APT::Get::AllowUnauthenticated=false -o Acquire::AllowInsecureRepositories=false -o "Dir::Etc::sourcelist=$work/empty.list" -o "Dir::Etc::sourceparts=$work/sources.d" -o "Dir::State::lists=$work/lists" -o "Dir::Cache=$work/cache" "$@"
    }
    official_apt update >&2
    (cd "$work" && official_apt download sing-box) >&2
    set -- "$work"/sing-box_*.deb
    [ "$#" -eq 1 ] && [ -f "$1" ] || { echo '官方源下载未返回唯一软件包' >&2; exit 1; }
    dpkg-deb --extract "$1" "$work/package"
    package_binary="$work/package/usr/bin/sing-box"
    [ -f "$package_binary" ] && [ ! -L "$package_binary" ] || { echo '官方软件包缺少二进制' >&2; exit 1; }
  else
    command -v sha256sum >/dev/null 2>&1 || { echo '缺少 sha256sum，安装已阻断' >&2; exit 1; }
    download "$asset_url" "$work/$asset_name"
    if [ -n "$checksum_url" ]; then
      download "$checksum_url" "$work/upstream-checksums.txt"
      awk -v name="$asset_name" '$2 == name || $2 == "*"name {print $1 "  " name}' "$work/upstream-checksums.txt" > "$work/checksums.txt"
      [ "$(wc -l < "$work/checksums.txt" | tr -d ' ')" = 1 ] || { echo '官方校验清单缺少唯一匹配项' >&2; exit 1; }
    else printf '%s  %s\n' "$asset_digest" "$asset_name" > "$work/checksums.txt"; fi
    (cd "$work" && sha256sum -c checksums.txt) >&2
    tar -tzf "$work/$asset_name" > "$work/archive-list"
    if grep -E '(^/|(^|/)\.\.(/|$))' "$work/archive-list" >/dev/null; then echo '安装包路径不安全' >&2; exit 1; fi
    tar -xzf "$work/$asset_name" -C "$work" "$asset_dir/sing-box"
    [ -f "$work/$asset_dir/sing-box" ] && [ ! -L "$work/$asset_dir/sing-box" ] || exit 1
    package_binary="$work/$asset_dir/sing-box"
  fi
  mkdir -p "$(dirname "$sb")"
  staged_binary=$(mktemp "$(dirname "$sb")/.sing-box.XXXXXX")
  cp "$package_binary" "$staged_binary"
  chmod 755 "$staged_binary"
  runner=$staged_binary
else
  runner=$sb
fi
[ -x "$runner" ] || { echo '安装未产生可执行文件' >&2; exit 1; }
version=$("$runner" version | head -n 1)
number=$(printf '%s\n' "$version" | awk '{for(i=1;i<=NF;i++) if ($i ~ /^[0-9]+\.[0-9]+\.[0-9]+$/) {print $i; exit}}')
printf '%s\n' "$number" | awk -F. -v minimum="$minimum" 'BEGIN {split(minimum,m,".")} {if (NF != 3 || $1 < m[1] || ($1 == m[1] && $2 < m[2]) || ($1 == m[1] && $2 == m[2] && $3 < m[3])) exit 1}' || { echo '官方源版本不满足最低要求' >&2; exit 1; }
mkdir -p /var/lib/sing-box
chmod 755 /var/lib/sing-box
relay="$(dirname "$cfg")/relay.json"
if [ "$cfg_had_old" -eq 0 ]; then
  modern=$(printf '%s\n' "$number" | awk -F. -v removed="$block_removed" 'BEGIN {split(removed,m,".")} {print ($1 > m[1] || ($1 == m[1] && $2 >= m[2])) ? 1 : 0}')
  has_optimistic=$(printf '%s\n' "$number" | awk -F. '{print ($1 > 1 || ($1 == 1 && $2 >= 14)) ? 1 : 0}')
  if [ "$modern" -eq 1 ]; then
    if [ "$has_optimistic" -eq 1 ]; then
      printf '{"log":{"level":"info"},"dns":{"servers":[{"tag":"doh-primary","type":"https","server":"%s","server_port":443,"path":"%s","tls":{"enabled":true,"server_name":"dns.google"}},{"tag":"doh-fallback","type":"https","server":"%s","server_port":443,"path":"%s","tls":{"enabled":true,"server_name":"cloudflare-dns.com"}}],"rules":[{"action":"evaluate","server":"doh-primary"},{"match_response":true,"response_rcode":"NOERROR","action":"respond"},{"match_response":true,"response_rcode":"NXDOMAIN","action":"respond"}],"final":"doh-fallback","strategy":"prefer_ipv4","independent_cache":true,"optimistic":true,"cache_capacity":%s},"inbounds":[],"outbounds":[{"type":"direct","tag":"direct"}],"route":{"default_domain_resolver":{"server":"doh-primary","strategy":"prefer_ipv4"},"rules":[{"ip_is_private":true,"action":"reject"},{"ip_cidr":%s,"action":"reject"}],"final":"direct"},"experimental":{"clash_api":{"external_controller":"127.0.0.1:19090"}}}\n' \
        "$doh_primary" "$doh_path" "$doh_fallback" "$doh_path" "$dns_cache_cap" "$ssrf_cidrs_json" > "$work/config.new"
    else
      printf '{"log":{"level":"info"},"dns":{"servers":[{"tag":"doh-primary","type":"https","server":"%s","server_port":443,"path":"%s","tls":{"enabled":true,"server_name":"dns.google"}},{"tag":"doh-fallback","type":"https","server":"%s","server_port":443,"path":"%s","tls":{"enabled":true,"server_name":"cloudflare-dns.com"}}],"final":"doh-primary","strategy":"prefer_ipv4","independent_cache":true,"cache_capacity":%s},"inbounds":[],"outbounds":[{"type":"direct","tag":"direct"}],"route":{"default_domain_resolver":{"server":"doh-primary","strategy":"prefer_ipv4"},"rules":[{"ip_is_private":true,"action":"reject"},{"ip_cidr":%s,"action":"reject"}],"final":"direct"},"experimental":{"clash_api":{"external_controller":"127.0.0.1:19090"}}}\n' \
        "$doh_primary" "$doh_path" "$doh_fallback" "$doh_path" "$dns_cache_cap" "$ssrf_cidrs_json" > "$work/config.new"
    fi
  else
    printf '%s\n' '{"log":{"level":"info"},"inbounds":[],"outbounds":[{"type":"direct","tag":"direct"},{"type":"block","tag":"block"}],"route":{"final":"direct"},"experimental":{"clash_api":{"external_controller":"127.0.0.1:19090"}}}' > "$work/config.new"
  fi
  "$runner" check -c "$work/config.new" >&2
  staged_config=$(mktemp "$(dirname "$cfg")/.nodedeck-config.XXXXXX")
  cp "$work/config.new" "$staged_config"
  chmod 600 "$staged_config"
elif [ -f "$relay" ]; then
  "$runner" check -c "$cfg" -c "$relay" >&2
else
  "$runner" check -c "$cfg" >&2
fi
if [ "$install_binary" -eq 1 ]; then changed=1; mv -f "$staged_binary" "$sb"; fi
if [ "$cfg_had_old" -eq 0 ]; then cfg_created=1; mv -f "$staged_config" "$cfg"; fi
if [ "$existing_service" -eq 0 ] && [ "$init" = systemd ]; then
  service_changed=1
  mem_mib=$(awk '/^MemTotal:/ {printf "%d", $2/1024; exit}' /proc/meminfo 2>/dev/null || echo 1024)
  if [ "$mem_mib" -le "$small_mem_mib" ]; then mem_high=192M; mem_max=288M
  elif [ "$mem_mib" -le 2048 ]; then mem_high=384M; mem_max=512M
  else mem_high=768M; mem_max=1024M; fi
  printf '[Unit]\nDescription=sing-box service\nAfter=network-online.target\nWants=network-online.target\n[Service]\nType=simple\nEnvironment="GOGC=%s"\nNice=%s\nMemoryHigh=%s\nMemoryMax=%s\nExecStart=%s run -c %s\nRestart=on-failure\nLimitNOFILE=1048576\n[Install]\nWantedBy=multi-user.target\n' "$sb_gogc" "$sb_nice" "$mem_high" "$mem_max" "$sb" "$cfg" > "$work/service.new"
  staged_service=$(mktemp /etc/systemd/system/.nodedeck-service.XXXXXX)
  cp "$work/service.new" "$staged_service"
  chmod 644 "$staged_service"
  mv -f "$staged_service" "$service_file"
elif [ "$existing_service" -eq 0 ]; then
  service_changed=1
  printf '#!/sbin/openrc-run\nname="sing-box"\ncommand="%s"\ncommand_args="run -c %s"\ncommand_background=true\npidfile="/run/sing-box.pid"\ndepend() { need net; }\n' "$sb" "$cfg" > "$work/service.new"
  staged_service=$(mktemp /etc/init.d/.nodedeck-service.XXXXXX)
  cp "$work/service.new" "$staged_service"
  chmod 755 "$staged_service"
  mv -f "$staged_service" "$service_file"
fi
service_started=1
if [ "$init" = systemd ]; then
  systemctl daemon-reload
  systemctl enable sing-box >&2
  systemctl restart sing-box >&2
  systemctl is-active --quiet sing-box
else
  rc-update add sing-box default >&2
  rc-service sing-box restart >&2
  rc-service sing-box status >&2
fi
success=1
printf 'version\t%s\nconfigPath\t%s\n' "$version" "$cfg"
"#;

fn build_install_script(
    report: &PreflightReport,
    install_binary: bool,
    release: Option<&ReleaseAsset>,
) -> Result<String, SshError> {
    if !matches!(report.init.as_str(), "systemd" | "openrc") {
        return Err(validation("仅支持 systemd / OpenRC 服务管理器"));
    }
    if !matches!(
        report.config_path.as_str(),
        "/etc/sing-box/config.json" | "/usr/local/etc/sing-box/config.json"
    ) {
        return Err(validation("不支持的 sing-box 配置路径"));
    }
    // 路径来自远端探测，也必须进入白名单后才能写入固定脚本。
    if !report.singbox_path.is_empty()
        && (!report.singbox_path.starts_with('/')
            || !report
                .singbox_path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b)))
    {
        return Err(validation("sing-box 可执行路径含非法字符"));
    }
    let apt = matches!(report.distro.as_str(), "debian" | "ubuntu");
    if install_binary && !apt && release.is_none() {
        return Err(validation("安装缺少已校验的官方发布信息"));
    }
    let method = if apt { "apt" } else { "release" };
    let ssrf_cidrs_json =
        serde_json::to_string(SERVER_TUNING_SSRF_CIDRS).expect("serialize ssrf cidrs");
    let mut script = format!(
        "init='{}'\ncfg='{}'\nsb='{}'\nmethod='{method}'\ninstall_binary={}\n\
         apt_key='{SINGBOX_APT_KEY_URL}'\napt_uri='{SINGBOX_APT_URI}'\n\
         minimum='{SINGBOX_MIN_VER_ANYTLS}'\nblock_removed='{SINGBOX_BLOCK_REMOVED_VER}'\n\
         doh_primary='{SERVER_TUNING_DOH_PRIMARY_HOST}'\ndoh_fallback='{SERVER_TUNING_DOH_FALLBACK_HOST}'\n\
         doh_path='{SERVER_TUNING_DOH_PATH}'\ndns_cache_cap={SERVER_TUNING_DNS_CACHE_CAPACITY}\n\
         ssrf_cidrs_json='{ssrf_cidrs_json}'\nsb_gogc={SERVER_TUNING_GOGC}\n\
         sb_nice={SERVER_TUNING_NICE}\nsmall_mem_mib={SERVER_TUNING_SMALL_MEM_MIB}\n\
         connect_timeout={RELEASE_CONNECT_TIMEOUT_SECS}\ndownload_timeout={RELEASE_DOWNLOAD_TIMEOUT_SECS}\n",
        report.init, report.config_path, report.singbox_path, u8::from(install_binary),
    );
    if let Some(release) = release {
        script.push_str(&format!(
            "asset_name='{}'\nasset_url='{}'\nasset_digest='{}'\n\
             checksum_url='{}'\nasset_dir='sing-box-{}-linux-{}'\n",
            release.name,
            release.url,
            release.digest.as_deref().unwrap_or(""),
            release.checksum_url.as_deref().unwrap_or(""),
            release.version,
            report.arch,
        ));
    }
    script.push_str(INSTALL_SCRIPT);
    Ok(script)
}

pub async fn install_singbox_official(
    target: &SshTarget,
    req: &InstallSingboxRequest,
) -> Result<InstallReport, SshError> {
    validate_ssh_target(target)?;
    let report = preflight_machine(target).await?;
    if report.os != "Linux" || !matches!(report.arch.as_str(), "amd64" | "arm64") {
        return Err(validation("安装仅支持 Linux amd64 / arm64"));
    }
    if report.supports_anytls && !req.upgrade && report.config_exists {
        return Ok(InstallReport {
            skipped: true,
            version: report.singbox_version,
            message: "版本满足要求，已跳过安装".into(),
            config_path: report.config_path,
        });
    }
    let install_binary = req.upgrade || !report.supports_anytls;
    let release = if install_binary && !matches!(report.distro.as_str(), "debian" | "ubuntu") {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(PROVISION_PREFLIGHT_TIMEOUT_MS))
            .user_agent("NodeDeck-official-installer")
            .build()
            .map_err(|e| validation(e.to_string()))?;
        let value: Value = client
            .get(SINGBOX_RELEASE_API)
            .send()
            .await
            .map_err(|e| SshError::new("DOWNLOAD_ERROR", format!("读取官方发布失败：{e}"), None))?
            .error_for_status()
            .map_err(|e| SshError::new("DOWNLOAD_ERROR", e.to_string(), None))?
            .json()
            .await
            .map_err(|e| validation(format!("官方发布 JSON 无效：{e}")))?;
        Some(parse_release(&value, &report.arch)?)
    } else {
        None
    };
    let script = build_install_script(&report, install_binary, release.as_ref())?;
    let output = exec_ssh_script(target, &script, PROVISION_INSTALL_TIMEOUT_MS).await?;
    let version = output
        .lines()
        .find_map(|line| line.strip_prefix("version\t"))
        .ok_or_else(|| validation("安装响应缺少版本号"))?;
    if !meets_minimum(version) {
        return Err(validation("安装后的版本未达到最低要求"));
    }
    Ok(InstallReport {
        skipped: false,
        version: version.into(),
        message: if install_binary {
            "官方安装完成，配置与服务已验证"
        } else {
            "已补齐配置并启动服务"
        }
        .into(),
        config_path: report.config_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn preflight_parses_ports_and_versions() {
        let report = parse_preflight("os\tLinux\ndistro\talpine\narch\tarm64\ninit\topenrc\nsshPort\t2222\nsshPort\t22\nsshPort\t2222\nsshPort\t0\nsingboxVersion\tsing-box version 1.12.0\nconfigPath\t/etc/sing-box/config.json\nlistener\ttcp LISTEN :443\n").unwrap();
        assert_eq!(report.ssh_ports, vec![22, 2222]);
        assert!(report.supports_anytls);
        assert_eq!(report.listeners, vec!["tcp LISTEN :443"]);
        assert!(!meets_minimum("1.11.9"));
        assert!(!meets_minimum("1.12.0-beta.1"));
        assert!(!meets_minimum("1.12.0';touch /tmp/a"));
    }

    #[test]
    fn release_requires_official_asset_and_sha256() {
        let name = "sing-box-1.14.9-linux-arm64.tar.gz";
        let mut value = json!({"tag_name":"v1.14.9", "assets":[{
            "name":name, "browser_download_url":format!("{SINGBOX_RELEASE_DOWNLOAD}/v1.14.9/{name}"),
            "digest":format!("sha256:{}", "a".repeat(64))
        }]});
        assert!(parse_release(&value, "arm64").is_ok());
        value["assets"][0]["digest"] = json!("sha256:invalid");
        assert!(parse_release(&value, "arm64").is_err());
        value["assets"][0]["browser_download_url"] = json!("https://example.com/package");
        assert!(parse_release(&value, "arm64").is_err());
        assert!(parse_release(&value, "$(id)").is_err());
    }

    #[test]
    fn installer_enforces_validation_and_atomic_replace() {
        let mut report = parse_preflight("os\tLinux\ndistro\tdebian\narch\tamd64\ninit\tsystemd\nconfigPath\t/etc/sing-box/config.json\n").unwrap();
        let script = build_install_script(&report, true, None).unwrap();
        assert!(script.contains("sha256sum -c checksums.txt"));
        assert!(script.contains("Signed-By:"));
        assert!(script.contains("Dir::Etc::sourceparts=$work/sources.d"));
        assert!(script.contains("sagernet.sources"));
        assert!(script.contains("\"$runner\" check -c \"$cfg\""));
        assert!(script.contains("trap rollback EXIT"));
        assert!(script.contains("if [ \"$existing_service\" -eq 0 ]"));
        assert!(script.contains("127.0.0.1:19090"));
        assert!(script.contains("doh-primary"));
        assert!(script.contains("doh-fallback"));
        assert!(script.contains("response_rcode"));
        assert!(script.contains("100.64.0.0/10"));
        assert!(script.contains("::ffff:0:0/96"));
        assert!(script.contains("Environment=\"GOGC=%s\""));
        assert!(script.contains("MemoryHigh=%s"));
        assert!(script.contains("MemoryMax=%s"));
        assert!(script.contains("official_apt download sing-box"));
        assert!(script.contains("dpkg-deb --extract"));
        assert!(!script.contains("policy-rc"));
        assert!(
            script.find("\"$runner\" check -c \"$cfg\"").unwrap()
                < script.find("changed=1; mv -f \"$staged_binary\"").unwrap()
        );
        assert!(!script.contains('\r'));
        report.singbox_path = "/usr/bin/sing-box';id".into();
        assert!(build_install_script(&report, true, None).is_err());
        report.singbox_path.clear();
        report.config_path = "/tmp/$(id)".into();
        assert!(build_install_script(&report, true, None).is_err());
    }
}
