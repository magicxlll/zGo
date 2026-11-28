//! User-session daemon library for zGo (config, DPAPI vault, UIA capture, overlay model, IPC).

pub mod capture;
pub mod config;
pub mod daemon;
pub mod overlay_model;
pub mod rules;
pub mod vault;

#[cfg(target_os = "windows")]
pub mod win;

pub use capture::{CaptureBackend, CapturedText, TextCapturePipeline, TextSource};
pub use config::{ConfigError, HostConfig, TranslationHostConfig};
pub use daemon::{DaemonEvent, HostDaemon, InMemoryShmPublisher, ShmPublisher};
pub use overlay_model::{compute_overlay_rect, OverlayState, Rect};
pub use rules::{
    builtin_default_rules, merged_rules_for_tsf, resolve_context, ActiveWindowContext,
    RuleResolution, SmartSwitchEntry, SmartSwitchMap,
};
pub use vault::{
    base64_decode, base64_encode, InMemoryTestCrypto, KeyVault, SecretCrypto, VaultError,
};
