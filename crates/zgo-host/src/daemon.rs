//! Core host daemon orchestrating configuration, SHM publication, IPC commands, and translation.

use std::sync::{Arc, Mutex};

use zgo_translate::{ApiKeyLookup, HybridTranslationEngine, TranslationRequest};
use zgo_tsf::ipc::{IpcCommand, SharedConfigSnapshot, ShmConfigBuffer};

use crate::capture::{CaptureBackend, TextCapturePipeline, TextSource};
use crate::config::HostConfig;
use crate::overlay_model::{compute_overlay_rect, OverlayState, Rect};

/// Publishes `SharedConfigSnapshot` updates into shared memory readable by `zgo_tsf.dll`.
pub trait ShmPublisher: Send + Sync {
    fn publish(&self, snapshot: &SharedConfigSnapshot) -> Result<u64, String>;
}

/// Process-local `ShmConfigBuffer` publisher used in tests and headless verification.
pub struct InMemoryShmPublisher {
    buffer: Mutex<Box<ShmConfigBuffer>>,
}

impl Default for InMemoryShmPublisher {
    fn default() -> Self {
        Self {
            buffer: Mutex::new(ShmConfigBuffer::new_boxed()),
        }
    }
}

impl InMemoryShmPublisher {
    pub fn try_read(&self, last_gen: u64) -> Option<(u64, SharedConfigSnapshot)> {
        self.buffer
            .lock()
            .ok()
            .and_then(|g| g.try_read_snapshot(last_gen).ok().flatten())
    }
}

impl ShmPublisher for InMemoryShmPublisher {
    fn publish(&self, snapshot: &SharedConfigSnapshot) -> Result<u64, String> {
        let mut guard = self
            .buffer
            .lock()
            .map_err(|_| "shm lock poisoned".to_string())?;
        guard
            .write_snapshot(snapshot)
            .map_err(|e| format!("shm write error: {e:?}"))
    }
}

/// Actions returned by `HostDaemon::handle_ipc_command`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaemonEvent {
    ConfigPublished { generation: u64 },
    TranslateRequested,
    ActiveProcessUpdated(String),
    Pong,
}

/// Platform-neutral host coordinator wired to Win32 SHM/Pipe/Tray/Overlay on Windows.
pub struct HostDaemon {
    config: Mutex<HostConfig>,
    keys: Arc<dyn ApiKeyLookup>,
    translator: HybridTranslationEngine,
    shm: Arc<dyn ShmPublisher>,
    active_process: Mutex<String>,
}

impl HostDaemon {
    pub fn new(
        config: HostConfig,
        keys: Arc<dyn ApiKeyLookup>,
        shm: Arc<dyn ShmPublisher>,
    ) -> Self {
        let translator = HybridTranslationEngine::new(config.translation.providers.clone());
        Self {
            config: Mutex::new(config),
            keys,
            translator,
            shm,
            active_process: Mutex::new(String::new()),
        }
    }

    pub fn publish_current_config(&self) -> Result<u64, String> {
        let snap = self
            .config
            .lock()
            .map_err(|_| "config lock poisoned".to_string())?
            .ime
            .clone();
        self.shm.publish(&snap)
    }

    pub fn update_config<F>(&self, f: F) -> Result<u64, String>
    where
        F: FnOnce(&mut HostConfig),
    {
        let (ime_snap, providers) = {
            let mut guard = self
                .config
                .lock()
                .map_err(|_| "config lock poisoned".to_string())?;
            f(&mut guard);
            (guard.ime.clone(), guard.translation.providers.clone())
        };
        self.translator.update_configs(providers);
        self.shm.publish(&ime_snap)
    }

    pub fn config_snapshot(&self) -> HostConfig {
        self.config.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn active_process(&self) -> String {
        self.active_process
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn handle_ipc_command(&self, cmd: IpcCommand) -> Result<DaemonEvent, String> {
        match cmd {
            IpcCommand::ToggleVietnamese { enabled } => {
                let generation = self.update_config(|cfg| {
                    cfg.ime.settings.vietnamese_enabled = enabled;
                })?;
                Ok(DaemonEvent::ConfigPublished { generation })
            }
            IpcCommand::TriggerTranslate => Ok(DaemonEvent::TranslateRequested),
            IpcCommand::ActiveProcessChanged { process_name } => {
                if let Ok(mut guard) = self.active_process.lock() {
                    *guard = process_name.clone();
                }
                Ok(DaemonEvent::ActiveProcessUpdated(process_name))
            }
            IpcCommand::Ping => Ok(DaemonEvent::Pong),
        }
    }

    /// Captures selected/focused text, translates it via `HybridTranslationEngine`,
    /// optionally replaces in-place, and returns positioned `OverlayState`.
    pub async fn capture_and_translate(
        &self,
        backend: &dyn CaptureBackend,
        work_area: Rect,
    ) -> OverlayState {
        let Some(captured) = TextCapturePipeline::capture(backend) else {
            return OverlayState {
                visible: true,
                error_message: Some("Không tìm thấy văn bản đang chọn để dịch.".to_string()),
                window_rect: compute_overlay_rect(None, work_area, 380, 140),
                ..Default::default()
            };
        };

        let trans_cfg = {
            self.config
                .lock()
                .map(|g| g.translation.clone())
                .unwrap_or_default()
        };

        let req = TranslationRequest {
            text: captured.text.clone(),
            source_lang: trans_cfg.source_lang,
            target_lang: trans_cfg.target_lang,
            tone: trans_cfg.tone,
            glossary: trans_cfg.glossary,
            preserve_case: trans_cfg.preserve_case,
        };

        let rect = compute_overlay_rect(captured.anchor_rect, work_area, 420, 160);
        match self
            .translator
            .translate(&req, Some(self.keys.as_ref()))
            .await
        {
            Ok(res) => {
                if trans_cfg.replace_selection_in_place {
                    let select_all = captured.source == TextSource::UiaValue;
                    let _ = TextCapturePipeline::replace_text(
                        backend,
                        &res.translated_text,
                        select_all,
                    );
                }
                OverlayState {
                    visible: true,
                    original_text: res.original_text,
                    translated_text: res.translated_text,
                    provider_id: res.provider_id,
                    from_cache: res.from_cache,
                    error_message: None,
                    window_rect: rect,
                }
            }
            Err(err) => OverlayState {
                visible: true,
                original_text: captured.text,
                error_message: Some(err.to_string()),
                window_rect: rect,
                ..Default::default()
            },
        }
    }
}
