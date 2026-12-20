//! 高性能缓存配置存储与事务引擎（RwLock 内存缓存 + NODEDECK_DATA_DIR 隔离 + Windows 重试原子替换）

use nodedeck_domain::constants::{ASSET_DETAILS_KEY, CONFIG_FILE_NAME, ENV_DATA_DIR, EXPORTS_SUBDIR, PROFILES_SUBDIR};
#[cfg(target_os = "macos")]
use nodedeck_domain::constants::MAC_APP_DATA_DIR_NAME;
#[cfg(target_os = "windows")]
use nodedeck_domain::constants::{WIN_OPENSSH_BIN, WIN_OPENSSH_KEYGEN_BIN};
use nodedeck_domain::model::{AppConfig, EngineProfileConfig, ExitAdapterConfig, NatNodeConfig};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct CachedConfig {
    path: PathBuf,
    mtime: Option<SystemTime>,
    cfg: AppConfig,
}

static WRITE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static CACHE: OnceLock<RwLock<Option<CachedConfig>>> = OnceLock::new();
static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn write_lock() -> &'static Mutex<()> {
    WRITE_LOCK.get_or_init(|| Mutex::new(()))
}

fn cache() -> &'static RwLock<Option<CachedConfig>> {
    CACHE.get_or_init(|| RwLock::new(None))
}

/// 定位配置与数据根目录：优先 NODEDECK_DATA_DIR（测试/演示隔离），其次可执行文件同目录
pub fn resolve_panel_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var(ENV_DATA_DIR) {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join(CONFIG_FILE_NAME).exists() {
                return dir.to_path_buf();
            }
            for ancestor in dir.ancestors().skip(1).take(4) {
                if ancestor.join(CONFIG_FILE_NAME).exists() {
                    return ancestor.to_path_buf();
                }
            }
            #[cfg(target_os = "macos")]
            if dir.to_string_lossy().contains(".app/Contents/MacOS") {
                if let Ok(home) = std::env::var("HOME") {
                    if !home.trim().is_empty() {
                        return PathBuf::from(home)
                            .join("Library")
                            .join("Application Support")
                            .join(MAC_APP_DATA_DIR_NAME);
                    }
                }
            }
            return dir.to_path_buf();
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn config_file_path() -> PathBuf {
    resolve_panel_dir().join(CONFIG_FILE_NAME)
}

pub fn profiles_root_dir() -> PathBuf {
    resolve_panel_dir().join(PROFILES_SUBDIR)
}

pub fn exports_root_dir() -> PathBuf {
    resolve_panel_dir().join(EXPORTS_SUBDIR)
}

fn file_mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok().and_then(|m| m.modified().ok())
}

fn strip_null_object_fields(val: &mut serde_json::Value) {
    match val {
        serde_json::Value::Object(map) => {
            map.retain(|_, v| !v.is_null());
            for v in map.values_mut() {
                strip_null_object_fields(v);
            }
        }
        serde_json::Value::Array(arr) => {
            for item in arr.iter_mut() {
                strip_null_object_fields(item);
            }
        }
        _ => {}
    }
}

fn read_config_from_disk(path: &Path) -> Result<AppConfig, String> {
    match fs::read_to_string(path) {
        Ok(raw) => {
            let clean = raw.trim_start_matches('\u{feff}');
            match serde_json::from_str::<AppConfig>(clean) {
                Ok(cfg) => Ok(cfg),
                Err(first_err) => {
                    let mut v: serde_json::Value = serde_json::from_str(clean)
                        .map_err(|_| format!("配置文件无法解析：{first_err}"))?;
                    strip_null_object_fields(&mut v);
                    serde_json::from_value::<AppConfig>(v)
                        .map_err(|e| format!("配置文件无法解析：{e}"))
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AppConfig::default()),
        Err(e) => Err(format!("读取配置文件失败：{e}")),
    }
}

fn save_config_atomic(path: &Path, next: &AppConfig) -> Result<AppConfig, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
    }
    let body = serde_json::to_string_pretty(next).map_err(|e| format!("序列化配置失败: {e}"))? + "\n";
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = path.with_extension(format!("json.tmp.{}.{seq}", std::process::id()));
    fs::write(&tmp_path, body.as_bytes()).map_err(|e| format!("写入临时配置文件失败: {e}"))?;

    let mut last_err = None;
    for attempt in 0..4u32 {
        match fs::rename(&tmp_path, path) {
            Ok(()) => {
                last_err = None;
                break;
            }
            Err(e) => {
                last_err = Some(e);
                std::thread::sleep(Duration::from_millis(12 * u64::from(attempt + 1)));
            }
        }
    }
    if let Some(err) = last_err {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("无法原子替换配置文件：{err}"));
    }

    if let Ok(mut guard) = cache().write() {
        *guard = Some(CachedConfig {
            path: path.to_path_buf(),
            mtime: file_mtime(path),
            cfg: next.clone(),
        });
    }
    Ok(next.clone())
}

/// 高频零争用配置读取（命中 RwLock 内存缓存时无需加写锁或重复解析 JSON）
pub fn load_config() -> AppConfig {
    let path = config_file_path();
    let curr_mtime = file_mtime(&path);
    if let Ok(guard) = cache().read() {
        if let Some(cached) = guard.as_ref() {
            if cached.path == path && cached.mtime == curr_mtime {
                return cached.cfg.clone();
            }
        }
    }
    let cfg = read_config_from_disk(&path).unwrap_or_default();
    if let Ok(mut guard) = cache().write() {
        *guard = Some(CachedConfig {
            path,
            mtime: curr_mtime,
            cfg: cfg.clone(),
        });
    }
    cfg
}

/// 异步无阻塞配置读取（避免阻塞 Tokio 工作线程）
pub async fn load_config_async() -> AppConfig {
    let path = config_file_path();
    if let Ok(guard) = cache().read() {
        if let Some(cached) = guard.as_ref() {
            if cached.path == path && cached.mtime == file_mtime(&path) {
                return cached.cfg.clone();
            }
        }
    }
    tokio::task::spawn_blocking(load_config)
        .await
        .unwrap_or_default()
}

pub fn update_config<F>(mutator: F) -> Result<AppConfig, String>
where
    F: FnOnce(&mut AppConfig),
{
    try_update_config(|cfg| {
        mutator(cfg);
        Ok(())
    })
}

pub fn try_update_config<F>(mutator: F) -> Result<AppConfig, String>
where
    F: FnOnce(&mut AppConfig) -> Result<(), String>,
{
    let _guard = write_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = config_file_path();
    let mut cfg = read_config_from_disk(&path)?;
    mutator(&mut cfg)?;
    save_config_atomic(&path, &cfg)
}

pub async fn update_config_async<F>(mutator: F) -> Result<AppConfig, String>
where
    F: FnOnce(&mut AppConfig) + Send + 'static,
{
    tokio::task::spawn_blocking(move || update_config(mutator))
        .await
        .map_err(|e| format!("配置写任务异常：{e}"))?
}

pub async fn try_update_config_async<F>(mutator: F) -> Result<AppConfig, String>
where
    F: FnOnce(&mut AppConfig) -> Result<(), String> + Send + 'static,
{
    tokio::task::spawn_blocking(move || try_update_config(mutator))
        .await
        .map_err(|e| format!("配置事务异常：{e}"))?
}

pub fn clear_primary_binding(cfg: &mut AppConfig) {
    cfg.host.clear();
    cfg.reality_public_key.clear();
    cfg.name.clear();
    cfg.provider_name.clear();
    cfg.group_name.clear();
    cfg.portal_url.clear();
    cfg.plan.clear();
    cfg.notes.clear();
    cfg.expires_at.clear();
    cfg.price_cny = 0.0;
    cfg.topology_role.clear();
    cfg.provider_profile_id.clear();
    cfg.billing_included_in_account = false;
    cfg.auto_renew = false;
    cfg.service_port = 0;
    cfg.traffic_billing_mode.clear();
    cfg.traffic_reset_day = None;
    cfg.port_bandwidth_mbps = 0;
    cfg.billing_cycle = "monthly".to_string();
    cfg.primary_node_metadata = None;
    cfg.extra.remove(ASSET_DETAILS_KEY);
}

pub fn preserve_inherited_ssh_keys(
    cfg: &mut AppConfig,
    old_key: &str,
    new_key: &str,
    skip_node_id: Option<&str>,
) -> usize {
    let prev = old_key.trim();
    let next = new_key.trim();
    if prev.is_empty() || next.is_empty() || prev == next {
        return 0;
    }
    let mut updated = 0;
    for node in &mut cfg.nat_nodes {
        if skip_node_id.is_some_and(|id| node.id == id) {
            continue;
        }
        if node.ssh_key_path.trim().is_empty() {
            node.ssh_key_path = prev.to_string();
            updated += 1;
        }
    }
    updated
}

pub fn apply_primary_engine_profile(cfg: &mut AppConfig, profile: EngineProfileConfig) {
    cfg.engine_profile = profile.clone();
    if let Some(meta) = cfg.primary_node_metadata.as_mut() {
        meta.engine_profile = profile.clone();
        if !profile.config_path.trim().is_empty() {
            meta.singbox_config_path = profile.config_path;
        }
    }
}

pub fn promote_primary_binding(
    cfg: &mut AppConfig,
    node_id: &str,
) -> Result<Option<String>, String> {
    let index = cfg
        .nat_nodes
        .iter()
        .position(|node| node.id == node_id)
        .ok_or_else(|| "未找到要提升的机器".to_string())?;
    let node = cfg.nat_nodes[index].clone();
    if node.node_role != "vps" || node.public_ip.trim().is_empty() {
        return Err("仅可将已绑定的独立 VPS 设为主 VPS".to_string());
    }
    let demoted = if !cfg.host.trim().is_empty() {
        let mut ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let id = loop {
            let id = format!("vps_{ts}");
            if !cfg.nat_nodes.iter().any(|n| n.id == id) {
                break id;
            }
            ts += 1;
        };
        let mut prev_meta = cfg.primary_node_metadata.as_deref().cloned().unwrap_or_default();
        if let Some(details) = cfg.extra.get(ASSET_DETAILS_KEY) {
            prev_meta.extra.insert(ASSET_DETAILS_KEY.into(), details.clone());
        }
        cfg.nat_nodes[index] = NatNodeConfig {
            id: id.clone(),
            name: cfg.name.clone(),
            node_role: "vps".to_string(),
            provider_name: cfg.provider_name.clone(),
            group_name: cfg.group_name.clone(),
            region: cfg.region.clone(),
            plan: cfg.plan.clone(),
            provider_profile_id: cfg.provider_profile_id.clone(),
            billing_included_in_account: cfg.billing_included_in_account,
            topology_role: cfg.topology_role.clone(),
            portal_url: cfg.portal_url.clone(),
            public_ip: cfg.host.clone(),
            service_port: cfg.service_port,
            monthly_quota_gb: cfg.monthly_quota_gb,
            traffic_billing_mode: cfg.traffic_billing_mode.clone(),
            traffic_reset_day: cfg.traffic_reset_day,
            port_bandwidth_mbps: cfg.port_bandwidth_mbps,
            price_cny: cfg.price_cny,
            expires_at: cfg.expires_at.clone(),
            auto_renew: cfg.auto_renew,
            ssh_port: cfg.ssh_port,
            ssh_user: cfg.user.clone(),
            ssh_key_path: cfg.key_path.clone(),
            singbox_config_path: if !prev_meta.singbox_config_path.is_empty() {
                prev_meta.singbox_config_path.clone()
            } else {
                cfg.engine_profile.config_path.clone()
            },
            reality_public_key: cfg.reality_public_key.clone(),
            engine_profile: cfg.engine_profile.clone(),
            notes: cfg.notes.clone(),
            billing_cycle: cfg.billing_cycle.clone(),
            exit_adapter: ExitAdapterConfig {
                adapter_type: "none".into(),
                ..Default::default()
            },
            ..prev_meta
        };
        Some(id)
    } else {
        cfg.nat_nodes.remove(index);
        None
    };

    let remap = |key: &str| -> Option<String> {
        if let Some(suffix) = key.strip_prefix(&format!("{node_id}::")) {
            Some(format!("vps_main::{suffix}"))
        } else if let Some(suffix) = key.strip_prefix("vps_main::") {
            demoted.as_ref().map(|id| format!("{id}::{suffix}"))
        } else {
            Some(key.to_string())
        }
    };
    for preset in &mut cfg.export_presets {
        preset.node_keys = preset.node_keys.iter().filter_map(|k| remap(k)).collect();
        preset.front_node_keys = preset.front_node_keys.iter().filter_map(|k| remap(k)).collect();
        for r in &mut preset.app_routes {
            r.landing_keys = r.landing_keys.iter().filter_map(|k| remap(k)).collect();
        }
    }
    let remap_node_id = |id: &str| -> Option<String> {
        if id == node_id {
            Some("vps_main".to_string())
        } else if id == "vps_main" {
            demoted.clone()
        } else {
            Some(id.to_string())
        }
    };
    cfg.ui_fleet_order = cfg
        .ui_fleet_order
        .iter()
        .filter_map(|id| remap_node_id(id))
        .collect();
    cfg.ui_fleet_card_spans = cfg
        .ui_fleet_card_spans
        .iter()
        .filter_map(|(id, span)| remap_node_id(id).map(|mapped| (mapped, span.clone())))
        .collect();
    let old_key = cfg.key_path.clone();
    let new_key = if node.ssh_key_path.trim().is_empty() {
        cfg.key_path.clone()
    } else {
        node.ssh_key_path.clone()
    };
    preserve_inherited_ssh_keys(cfg, &old_key, &new_key, demoted.as_deref());

    cfg.name = node.name.clone();
    cfg.provider_name = node.provider_name.clone();
    cfg.group_name = node.group_name.clone();
    cfg.topology_role = node.topology_role.clone();
    cfg.provider_profile_id = node.provider_profile_id.clone();
    cfg.billing_included_in_account = node.billing_included_in_account;
    cfg.price_cny = node.price_cny;
    cfg.expires_at = node.expires_at.clone();
    cfg.auto_renew = node.auto_renew;
    cfg.portal_url = node.portal_url.clone();
    cfg.plan = node.plan.clone();
    cfg.notes = node.notes.clone();
    cfg.service_port = node.service_port;
    cfg.billing_cycle = node.billing_cycle.clone();
    cfg.region = node.region.clone();
    cfg.host = node.public_ip.clone();
    cfg.ssh_port = node.ssh_port;
    cfg.user = node.ssh_user.clone();
    cfg.key_path = new_key;
    cfg.reality_public_key = node.reality_public_key.clone();
    cfg.engine_profile = node.engine_profile.clone();
    cfg.monthly_quota_gb = node.monthly_quota_gb;
    cfg.traffic_billing_mode = node.traffic_billing_mode.clone();
    cfg.traffic_reset_day = node.traffic_reset_day;
    cfg.port_bandwidth_mbps = node.port_bandwidth_mbps;
    match node.extra.get(ASSET_DETAILS_KEY) {
        Some(details) => {
            cfg.extra.insert(ASSET_DETAILS_KEY.into(), details.clone());
        }
        None => {
            cfg.extra.remove(ASSET_DETAILS_KEY);
        }
    }
    cfg.primary_node_metadata = Some(Box::new(node));
    Ok(demoted)
}

pub fn resolve_key_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return PathBuf::new();
    }
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
        format!("{home}/{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("~\\") {
        format!("{home}\\{rest}")
    } else {
        trimmed
            .replace("%USERPROFILE%", &home)
            .replace("$HOME", &home)
    };
    PathBuf::from(expanded)
}

pub fn get_ssh_bin() -> String {
    #[cfg(target_os = "windows")]
    {
        if Path::new(WIN_OPENSSH_BIN).exists() {
            return WIN_OPENSSH_BIN.to_string();
        }
    }
    "ssh".to_string()
}

pub fn get_ssh_keygen_bin() -> String {
    #[cfg(target_os = "windows")]
    {
        if Path::new(WIN_OPENSSH_KEYGEN_BIN).exists() {
            return WIN_OPENSSH_KEYGEN_BIN.to_string();
        }
    }
    "ssh-keygen".to_string()
}
