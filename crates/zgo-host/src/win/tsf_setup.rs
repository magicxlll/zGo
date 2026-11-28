//! Windows user-session TSF profile inspection, `InstallLayoutOrTip`, and `ActivateProfile`.

use std::path::PathBuf;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::FreeLibrary;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CLASSES_ROOT, KEY_READ, REG_SZ,
    REG_VALUE_TYPE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::HKL;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::TextServices::{
    CLSID_TF_InputProcessorProfiles, ITfInputProcessorProfileMgr, GUID_TFCAT_TIP_KEYBOARD,
    TF_INPUTPROCESSORPROFILE, TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE, TF_IPPMF_ENABLEPROFILE,
    TF_IPPMF_FORSESSION, TF_PROFILETYPE_INPUTPROCESSOR,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use zgo_tsf::guids::{
    CLSID_ZGO_TEXT_SERVICE, GUID_ZGO_PROFILE_EN, GUID_ZGO_PROFILE_VI, LANGID_ENGLISH_US,
    LANGID_VIETNAMESE,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TsfHealth {
    pub com_registered: bool,
    pub dll_exists_on_disk: bool,
    pub dll_path: Option<String>,
    pub active_profile_is_zgo: bool,
}

impl TsfHealth {
    pub fn is_ready_to_type(&self) -> bool {
        self.com_registered && self.dll_exists_on_disk && self.active_profile_is_zgo
    }

    pub fn status_line(&self) -> String {
        if !self.com_registered || !self.dll_exists_on_disk {
            "TSF DLL chưa đăng ký COM trên Windows — Bấm 'Kích hoạt TSF IME' bên dưới để đăng ký."
                .to_string()
        } else if !self.active_profile_is_zgo {
            "TSF đã cài đặt nhưng bàn phím đang chọn là ENG/khác — Bấm 'Bật bàn phím zGo' (hoặc Win + Space)."
                .to_string()
        } else {
            "TSF Native IME đang BẬT & Sẵn sàng — Mọi app sẽ gõ Tiếng Việt có gạch chân gốc."
                .to_string()
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn read_registered_dll_path() -> Option<String> {
    let clsid = CLSID_ZGO_TEXT_SERVICE.format_braced();
    let subkey = to_wide_null(&format!("CLSID\\{clsid}\\InprocServer32"));
    let mut hkey = HKEY::default();
    let st = unsafe {
        RegOpenKeyExW(
            HKEY_CLASSES_ROOT,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
    };
    if st.is_err() {
        return None;
    }

    let mut val_type = REG_VALUE_TYPE::default();
    let mut byte_len = 0u32;
    let st_sz = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR::null(),
            None,
            Some(&mut val_type),
            None,
            Some(&mut byte_len),
        )
    };
    if st_sz.is_err() || byte_len < 2 || val_type != REG_SZ {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return None;
    }

    let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
    let st_read = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR::null(),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut byte_len),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if st_read.is_err() {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let path = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    (!path.is_empty()).then_some(path)
}

/// Inspects COM registration, DLL path presence, and active TSF keyboard profile.
pub fn inspect_tsf_health() -> TsfHealth {
    let dll_path = read_registered_dll_path();
    let dll_exists_on_disk = dll_path
        .as_deref()
        .is_some_and(|p| std::path::Path::new(p).exists());
    let com_registered = dll_path.is_some();

    let hr_com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut profile = TF_INPUTPROCESSORPROFILE::default();
    let got_active = unsafe {
        CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
            &CLSID_TF_InputProcessorProfiles,
            None,
            CLSCTX_INPROC_SERVER,
        )
    }
    .and_then(|mgr| unsafe { mgr.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut profile) })
    .is_ok();
    let active_profile_is_zgo = got_active && profile.clsid == CLSID_ZGO_TEXT_SERVICE.to_win();
    if hr_com.is_ok() {
        unsafe {
            CoUninitialize();
        }
    }

    TsfHealth {
        com_registered,
        dll_exists_on_disk,
        dll_path,
        active_profile_is_zgo,
    }
}

/// Registers both `en-US` and `vi-VN` zGo TIP profiles into the current interactive user's
/// Windows keyboard switcher via `input.dll!InstallLayoutOrTip`.
pub fn install_user_tips() -> bool {
    let clsid = CLSID_ZGO_TEXT_SERVICE.format_braced();
    let prof_en = GUID_ZGO_PROFILE_EN.format_braced();
    let prof_vi = GUID_ZGO_PROFILE_VI.format_braced();
    let list = format!("0x0409:{clsid}{prof_en};0x042A:{clsid}{prof_vi}");

    let dll_w = to_wide_null("input.dll");
    let Ok(hmod) = (unsafe { LoadLibraryW(PCWSTR(dll_w.as_ptr())) }) else {
        return false;
    };
    let proc_opt = unsafe { GetProcAddress(hmod, windows::core::s!("InstallLayoutOrTip")) };
    let ok = if let Some(proc_fn) = proc_opt {
        type InstallLayoutOrTipFn = unsafe extern "system" fn(PCWSTR, u32) -> i32;
        let func: InstallLayoutOrTipFn = unsafe { std::mem::transmute(proc_fn) };
        let list_w = to_wide_null(&list);
        unsafe { func(PCWSTR(list_w.as_ptr()), 0) != 0 }
    } else {
        false
    };
    unsafe {
        let _ = FreeLibrary(hmod);
    }
    ok
}

/// Activates the zGo Vietnamese IME profile in the current desktop session.
pub fn activate_zgo_profile_now() -> Result<(), String> {
    let _ = install_user_tips();
    let hr_com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let res = (|| -> Result<(), String> {
        let mgr: ITfInputProcessorProfileMgr = unsafe {
            CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)
        }
        .map_err(|e| format!("CoCreateInstance(ITfInputProcessorProfileMgr): {e}"))?;

        let flags =
            TF_IPPMF_FORSESSION | TF_IPPMF_ENABLEPROFILE | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE;

        // Try activating EN-US zGo entry first (universal on EN-US Windows 11), then VI-VN fallback.
        let r_en = unsafe {
            mgr.ActivateProfile(
                TF_PROFILETYPE_INPUTPROCESSOR,
                LANGID_ENGLISH_US,
                &CLSID_ZGO_TEXT_SERVICE.to_win(),
                &GUID_ZGO_PROFILE_EN.to_win(),
                HKL::default(),
                flags,
            )
        };
        if r_en.is_err() {
            unsafe {
                mgr.ActivateProfile(
                    TF_PROFILETYPE_INPUTPROCESSOR,
                    LANGID_VIETNAMESE,
                    &CLSID_ZGO_TEXT_SERVICE.to_win(),
                    &GUID_ZGO_PROFILE_VI.to_win(),
                    HKL::default(),
                    flags,
                )
            }
            .map_err(|e| format!("ActivateProfile failed: {e}"))?;
        }
        Ok(())
    })();
    if hr_com.is_ok() {
        unsafe {
            CoUninitialize();
        }
    }
    res
}

fn find_local_tsf_dll() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    #[cfg(target_arch = "aarch64")]
    let candidates = [
        dir.join("arm64").join("zgo_tsf.dll"),
        dir.join("zgo_tsf_arm64.dll"),
        dir.join("zgo_tsf.dll"),
    ];
    #[cfg(target_arch = "x86_64")]
    let candidates = [
        dir.join("x64").join("zgo_tsf.dll"),
        dir.join("zgo_tsf_x64.dll"),
        dir.join("zgo_tsf.dll"),
    ];
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    let candidates = [dir.join("x86").join("zgo_tsf.dll"), dir.join("zgo_tsf.dll")];

    candidates.into_iter().find(|p| p.exists())
}

/// If `zgo_tsf.dll` is alongside `zgo-host.exe` but not yet COM-registered, requests elevated `regsvr32`.
pub fn ensure_com_registered_via_uac() -> Result<(), String> {
    let Some(dll) = find_local_tsf_dll() else {
        return Err(
            "Không tìm thấy zgo_tsf.dll cạnh zgo-host.exe. Hãy cài bằng zgo-setup-windows.exe."
                .to_string(),
        );
    };
    let verb = to_wide_null("runas");
    let exe = to_wide_null("regsvr32.exe");
    let params = to_wide_null(&format!("/s \"{}\"", dll.display()));
    let hinst = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(exe.as_ptr()),
            PCWSTR(params.as_ptr()),
            PCWSTR(PWSTR::null().0),
            SW_SHOWNORMAL,
        )
    };
    if (hinst.0 as isize) <= 32 {
        Err("Không thể chạy regsvr32 quyền Admin để đăng ký TSF DLL.".to_string())
    } else {
        Ok(())
    }
}
