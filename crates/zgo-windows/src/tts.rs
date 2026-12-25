//! Zero-cost native Windows SAPI (`ISpVoice`) text-to-speech worker thread.

use std::sync::{
    OnceLock,
    mpsc::{self, Receiver, SyncSender},
};

use windows::{
    Win32::{
        Media::Speech::{ISpVoice, SPF_ASYNC, SPF_PURGEBEFORESPEAK, SpVoice},
        System::Com::{
            CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
        },
    },
    core::PCWSTR,
};

use crate::{diag, state::to_wide_null};

pub enum TtsCmd {
    Speak(String),
    Stop,
    Quit,
}

static TTS_TX: OnceLock<SyncSender<TtsCmd>> = OnceLock::new();

pub fn init_channel() -> Receiver<TtsCmd> {
    let (tx, rx) = mpsc::sync_channel::<TtsCmd>(32);
    let _ = TTS_TX.set(tx);
    rx
}

pub fn speak(text: String) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return;
    }
    if let Some(tx) = TTS_TX.get() {
        let _ = tx.try_send(TtsCmd::Speak(trimmed.to_string()));
    }
}

pub fn stop() {
    if let Some(tx) = TTS_TX.get() {
        let _ = tx.try_send(TtsCmd::Stop);
    }
}

pub fn quit() {
    if let Some(tx) = TTS_TX.get() {
        let _ = tx.try_send(TtsCmd::Quit);
    }
}

pub fn run_tts_loop(rx: Receiver<TtsCmd>) {
    let mut com_ok = false;
    let mut voice: Option<ISpVoice> = None;
    let mut attempted = false;

    let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
    while let Ok(cmd) = rx.recv() {
        match cmd {
            TtsCmd::Speak(text) => {
                if !attempted {
                    attempted = true;
                    com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
                    voice = unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL) }.ok();
                    if voice.is_none() {
                        diag::log("SAPI SpVoice unavailable on this system");
                    }
                }
                if let Some(v) = voice.as_ref() {
                    let wide = to_wide_null(&text);
                    unsafe {
                        let _ = v.Speak(PCWSTR(wide.as_ptr()), flags, None);
                    }
                }
            }
            TtsCmd::Stop => {
                if let Some(v) = voice.as_ref() {
                    let empty = to_wide_null("");
                    unsafe {
                        let _ = v.Speak(PCWSTR(empty.as_ptr()), flags, None);
                    }
                }
            }
            TtsCmd::Quit => break,
        }
    }

    drop(voice);
    if com_ok {
        unsafe {
            CoUninitialize();
        }
    }
}
