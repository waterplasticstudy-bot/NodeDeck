//! A read lease spans each operation. Switching modes drains in-flight work before
//! discarding its tracker, SSH sessions, tunnels and terminals.
use crate::demo_state::DemoState;
use nodedeck_core::{config_store, NodeDeckCore};
use nodedeck_domain::audit_engine::AuditTracker;
use nodedeck_domain::constants::DEMO_DATA_DIR;
use nodedeck_domain::model::{AppConfig, CoreError};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::{Mutex, RwLock};

pub type IpcResult<T> = Result<T, CoreError>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppMeta {
    version: &'static str,
    pub demo_mode: bool,
    data_dir: String,
    platform: &'static str,
    demo_locked: bool,
}

pub enum Backend {
    Live(Box<NodeDeckCore>),
    Demo(Mutex<Box<DemoState>>),
}

pub struct Session {
    pub backend: Backend,
    pub audit: Mutex<AuditTracker>,
}

impl Session {
    fn new(demo: bool) -> Self {
        let backend = if demo {
            Backend::Demo(Mutex::new(Box::default()))
        } else {
            Backend::Live(Box::default())
        };
        Self {
            backend,
            audit: Mutex::default(),
        }
    }

    pub fn is_demo(&self) -> bool {
        matches!(self.backend, Backend::Demo(_))
    }

    pub async fn config(&self) -> AppConfig {
        match &self.backend {
            Backend::Demo(demo) => demo.lock().await.get_config(),
            Backend::Live(core) => core.get_config().await,
        }
    }

    pub async fn shutdown(&self) {
        if let Backend::Live(core) = &self.backend {
            core.shutdown().await;
        }
    }
}

pub struct DesktopState {
    pub session: RwLock<Session>,
    demo_locked: bool,
    minimize_to_tray: AtomicBool,
}

impl DesktopState {
    pub fn new(demo: bool) -> Self {
        let session = Session::new(demo);
        let minimize = match &session.backend {
            Backend::Demo(state) => {
                state
                    .try_lock()
                    .expect("new demo")
                    .get_config()
                    .close_to_tray
            }
            Backend::Live(_) => config_store::load_config().close_to_tray,
        };
        Self {
            session: RwLock::new(session),
            demo_locked: demo,
            minimize_to_tray: AtomicBool::new(minimize),
        }
    }

    pub fn should_hide(&self) -> bool {
        self.minimize_to_tray.load(Ordering::Acquire)
    }

    pub fn preferences(&self, config: &AppConfig) {
        self.minimize_to_tray
            .store(config.close_to_tray, Ordering::Release);
    }

    pub fn meta(&self, session: &Session) -> AppMeta {
        AppMeta {
            version: env!("CARGO_PKG_VERSION"),
            demo_mode: session.is_demo(),
            data_dir: if session.is_demo() {
                DEMO_DATA_DIR.to_owned()
            } else {
                config_store::resolve_panel_dir()
                    .to_string_lossy()
                    .into_owned()
            },
            platform: std::env::consts::OS,
            demo_locked: self.demo_locked,
        }
    }

    pub async fn set_demo(&self, enabled: bool) -> IpcResult<AppMeta> {
        if self.demo_locked && !enabled {
            return Err(CoreError::validation(
                "本进程由 --demo 启动，仅允许使用内存演示数据",
            ));
        }
        let mut session = self.session.write().await;
        if session.is_demo() != enabled {
            session.shutdown().await;
            *session = Session::new(enabled);
            self.preferences(&session.config().await);
        }
        Ok(self.meta(&session))
    }

    pub async fn set_mihomo_mode(&self, mode: &str) -> IpcResult<serde_json::Value> {
        match &self.session.read().await.backend {
            Backend::Demo(demo) => demo.lock().await.set_mihomo_mode(mode),
            Backend::Live(core) => core.set_mihomo_mode(mode).await,
        }
    }
}
