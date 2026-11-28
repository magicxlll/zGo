//! Core host daemon orchestrating configuration, SHM publication, IPC commands, and translation.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use zgo_core::InputMethod;
use zgo_translate::{ApiKeyLookup, HybridTranslationEngine, TranslationRequest};
use zgo_tsf::ipc::{IpcCommand, SharedConfigSnapshot, ShmConfigBuffer, UiaControlKind};

use crate::capture::{CaptureBackend, TextCapturePipeline, TextSource};
use crate::config::HostConfig;
use crate::overlay_model::{compute_overlay_rect, OverlayState, Rect};
use crate::rules::{resolve_context, ActiveWindowContext, RuleResolution, SmartSwitchMap};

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
    ConfigPublished {
        generation: u64,
    },
    TranslateRequested,
    ActiveProcessUpdated(String),
    ActiveContextUpdated {
        process_name: String,
        window_title: String,
        uia_control: UiaControlKind,
        generation: u64,
    },
    Pong,
}

/// Platform-neutral host coordinator wired to Win32 SHM/Pipe/Tray/Overlay on Windows.
pub struct HostDaemon {
    config: Mutex<HostConfig>,
    config_path: Option<PathBuf>,
    keys: Arc<dyn ApiKeyLookup>,
    translator: HybridTranslationEngine,
    shm: Arc<dyn ShmPublisher>,
    active_context: Mutex<ActiveWindowContext>,
}

impl HostDaemon {
    pub fn new(
        config: HostConfig,
        keys: Arc<dyn ApiKeyLookup>,
        shm: Arc<dyn ShmPublisher>,
    ) -> Self {
        Self::with_config_path(config, keys, shm, None)
    }

    pub fn with_config_path(
        mut config: HostConfig,
        keys: Arc<dyn ApiKeyLookup>,
        shm: Arc<dyn ShmPublisher>,
        config_path: Option<PathBuf>,
    ) -> Self {
        config.sync_ime_rules();
        let translator = HybridTranslationEngine::new(config.translation.providers.clone());
        Self {
            config: Mutex::new(config),
            config_path,
            keys,
            translator,
            shm,
            active_context: Mutex::new(ActiveWindowContext::default()),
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
        let (ime_snap, providers, full_cfg) = {
            let mut guard = self
                .config
                .lock()
                .map_err(|_| "config lock poisoned".to_string())?;
            f(&mut guard);
            guard.sync_ime_rules();
            (
                guard.ime.clone(),
                guard.translation.providers.clone(),
                self.config_path.as_ref().map(|_| guard.clone()),
            )
        };
        self.translator.update_configs(providers);
        let gen = self.shm.publish(&ime_snap)?;
        if let (Some(path), Some(cfg)) = (&self.config_path, full_cfg) {
            cfg.save_atomic(path).map_err(|e| e.to_string())?;
        }
        Ok(gen)
    }

    pub fn config_snapshot(&self) -> HostConfig {
        self.config.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn active_process(&self) -> String {
        self.active_context
            .lock()
            .map(|g| g.process_name.clone())
            .unwrap_or_default()
    }

    pub fn active_window_context(&self) -> ActiveWindowContext {
        self.active_context
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Evaluates active rules against the current window focus without mutating state.
    pub fn current_rule_resolution(&self) -> RuleResolution {
        let ctx = self.active_window_context();
        let cfg = self.config_snapshot();
        resolve_context(
            &ctx,
            cfg.ime.presentation_mode,
            &cfg.user_rules,
            &cfg.ime.direct_commit_apps,
        )
    }

    /// Records the user's explicit Vietnamese/method preference for the active foreground `.exe`.
    pub fn record_smart_switch_for_active(&self) -> Result<u64, String> {
        let active_proc = self.active_process();
        self.update_config(|cfg| {
            if cfg.smart_switch.enabled && !active_proc.is_empty() {
                cfg.smart_switch.record(
                    &active_proc,
                    cfg.ime.settings.vietnamese_enabled,
                    cfg.ime.settings.input_method,
                );
            }
        })
    }

    /// Applies foreground context changes: updates active metadata, restores SmartSwitch per-app state, and republishes SHM.
    pub fn on_active_context_changed(
        &self,
        ctx: ActiveWindowContext,
    ) -> Result<DaemonEvent, String> {
        let normalized_proc = SmartSwitchMap::normalize_app_key(&ctx.process_name);
        if let Ok(mut guard) = self.active_context.lock() {
            *guard = ctx.clone();
        }
        let generation = self.update_config(|cfg| {
            cfg.ime.active_process_name = normalized_proc.clone();
            cfg.ime.active_window_title = ctx.window_title.clone();
            cfg.ime.active_uia_control = ctx.uia_control;

            if cfg.smart_switch.enabled && !normalized_proc.is_empty() {
                if let Some(entry) = cfg.smart_switch.get(&normalized_proc) {
                    cfg.ime.settings.vietnamese_enabled = entry.vietnamese_enabled;
                    cfg.ime.settings.input_method = entry.input_method;
                }
            }
        })?;
        Ok(DaemonEvent::ActiveContextUpdated {
            process_name: ctx.process_name,
            window_title: ctx.window_title,
            uia_control: ctx.uia_control,
            generation,
        })
    }

    pub fn set_vietnamese_and_remember(&self, enabled: bool) -> Result<u64, String> {
        let active_proc = self.active_process();
        self.update_config(|cfg| {
            cfg.ime.settings.vietnamese_enabled = enabled;
            if cfg.smart_switch.enabled && !active_proc.is_empty() {
                cfg.smart_switch
                    .record(&active_proc, enabled, cfg.ime.settings.input_method);
            }
        })
    }

    pub fn set_input_method_and_remember(&self, method: InputMethod) -> Result<u64, String> {
        let active_proc = self.active_process();
        self.update_config(|cfg| {
            cfg.ime.settings.input_method = method;
            if cfg.smart_switch.enabled && !active_proc.is_empty() {
                cfg.smart_switch
                    .record(&active_proc, cfg.ime.settings.vietnamese_enabled, method);
            }
        })
    }

    pub fn handle_ipc_command(&self, cmd: IpcCommand) -> Result<DaemonEvent, String> {
        match cmd {
            IpcCommand::ToggleVietnamese { enabled } => {
                let generation = self.set_vietnamese_and_remember(enabled)?;
                Ok(DaemonEvent::ConfigPublished { generation })
            }
            IpcCommand::TriggerTranslate => Ok(DaemonEvent::TranslateRequested),
            IpcCommand::ActiveProcessChanged { process_name } => {
                let _ = self.on_active_context_changed(ActiveWindowContext {
                    process_name: process_name.clone(),
                    window_title: String::new(),
                    uia_control: UiaControlKind::Unknown,
                })?;
                Ok(DaemonEvent::ActiveProcessUpdated(process_name))
            }
            IpcCommand::ActiveContextChanged {
                process_name,
                window_title,
                uia_control,
            } => self.on_active_context_changed(ActiveWindowContext {
                process_name,
                window_title,
                uia_control,
            }),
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
