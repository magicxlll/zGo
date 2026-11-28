//! 3-tier UIA / ClipboardSequenceNumber text capture & clipboard-safe replacement pipeline.

use crate::overlay_model::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextSource {
    UiaSelection,
    ClipboardSync,
    UiaValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedText {
    pub text: String,
    pub source: TextSource,
    pub anchor_rect: Option<Rect>,
}

/// Platform UI Automation + Clipboard backend (implemented natively via Win32 in `win/uia_capture.rs`).
pub trait CaptureBackend: Send + Sync {
    fn try_uia_selected_text(&self) -> Option<(String, Option<Rect>)>;
    fn try_uia_value_text(&self) -> Option<(String, Option<Rect>)>;
    fn clipboard_sequence_number(&self) -> u32;
    fn read_clipboard_text(&self) -> Option<String>;
    fn write_clipboard_text(&self, text: &str) -> bool;
    fn clear_clipboard(&self) -> bool;
    fn send_copy_shortcut(&self) -> bool;
    fn send_paste_shortcut(&self, select_all_first: bool) -> bool;
    fn focused_caret_rect(&self) -> Option<Rect>;
    fn sleep_ms(&self, ms: u64);
}

const CLIPBOARD_POLL_INTERVAL_MS: u64 = 5;
const CLIPBOARD_MAX_POLLS: usize = 30; // 30 * 5ms = 150ms max wait

/// Captures focused text using 3 tiers and always restores prior clipboard content on fallback.
pub struct TextCapturePipeline;

impl TextCapturePipeline {
    pub fn capture(backend: &dyn CaptureBackend) -> Option<CapturedText> {
        // Tier 1: Direct UIA TextPattern::GetSelection (does not touch clipboard)
        if let Some((text, rect)) = backend.try_uia_selected_text() {
            if !text.is_empty() {
                return Some(CapturedText {
                    text,
                    source: TextSource::UiaSelection,
                    anchor_rect: rect.or_else(|| backend.focused_caret_rect()),
                });
            }
        }

        // Tier 2: Save clipboard, send Ctrl+C, poll GetClipboardSequenceNumber every 5ms (up to 150ms), restore
        if let Some(text) = Self::capture_via_clipboard(backend) {
            return Some(CapturedText {
                text,
                source: TextSource::ClipboardSync,
                anchor_rect: backend.focused_caret_rect(),
            });
        }

        // Tier 3: UIA ValuePattern fallback (entire focused input field)
        if let Some((text, rect)) = backend.try_uia_value_text() {
            if !text.is_empty() {
                return Some(CapturedText {
                    text,
                    source: TextSource::UiaValue,
                    anchor_rect: rect.or_else(|| backend.focused_caret_rect()),
                });
            }
        }

        None
    }

    fn capture_via_clipboard(backend: &dyn CaptureBackend) -> Option<String> {
        let saved_clipboard = backend.read_clipboard_text();
        let _ = backend.clear_clipboard();
        let seq_before = backend.clipboard_sequence_number();

        let copied = if backend.send_copy_shortcut() {
            let mut got = None;
            for _ in 0..CLIPBOARD_MAX_POLLS {
                backend.sleep_ms(CLIPBOARD_POLL_INTERVAL_MS);
                if backend.clipboard_sequence_number() != seq_before {
                    if let Some(txt) = backend.read_clipboard_text() {
                        if !txt.is_empty() {
                            got = Some(txt);
                            break;
                        }
                    }
                }
            }
            got
        } else {
            None
        };

        // Always restore previous clipboard content (or clear if none existed before).
        match saved_clipboard {
            Some(prev) => {
                let _ = backend.write_clipboard_text(&prev);
            }
            None => {
                let _ = backend.clear_clipboard();
            }
        }

        copied
    }

    /// Replaces focused selection (or whole input field when `select_all_first`) via clipboard + `Ctrl+V`,
    /// restoring the original clipboard content afterward.
    pub fn replace_text(
        backend: &dyn CaptureBackend,
        replacement: &str,
        select_all_first: bool,
    ) -> bool {
        let saved = backend.read_clipboard_text();
        if !backend.write_clipboard_text(replacement) {
            return false;
        }
        let sent = backend.send_paste_shortcut(select_all_first);
        if sent {
            backend.sleep_ms(30);
        }
        match saved {
            Some(prev) => {
                let _ = backend.write_clipboard_text(&prev);
            }
            None => {
                let _ = backend.clear_clipboard();
            }
        }
        sent
    }
}
