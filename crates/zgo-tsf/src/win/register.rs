//! COM & TSF Category/Profile registration (`DllRegisterServer` / `DllUnregisterServer`).

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;

use windows::core::{Result, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW, HKEY, HKEY_CLASSES_ROOT,
    KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::TextServices::{
    CLSID_TF_CategoryMgr, CLSID_TF_InputProcessorProfiles, ITfCategoryMgr,
    ITfInputProcessorProfileMgr, GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER, GUID_TFCAT_TIPCAP_COMLESS,
    GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT, GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT,
    GUID_TFCAT_TIPCAP_UIELEMENTENABLED, GUID_TFCAT_TIP_KEYBOARD,
};

use crate::guids::{
    CLSID_ZGO_TEXT_SERVICE, GUID_ZGO_PROFILE_EN, GUID_ZGO_PROFILE_VI, LANGID_ENGLISH_US,
    LANGID_VIETNAMESE,
};

const DISPLAY_NAME_VI: &str = "zGo Vietnamese";
const DISPLAY_NAME_EN: &str = "zGo Vietnamese IME";

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn to_wide_slice(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn current_dll_path() -> Result<String> {
    let mut buf = [0u16; 1024];
    let len = unsafe { GetModuleFileNameW(super::module_handle(), &mut buf) };
    if len == 0 {
        return Err(windows::core::Error::from_win32());
    }
    let os = OsString::from_wide(&buf[..len as usize]);
    Ok(os.to_string_lossy().into_owned())
}

fn set_reg_sz(key: HKEY, name: Option<&str>, value: &str) -> Result<()> {
    let name_w = name.map(to_wide_null);
    let val_w = to_wide_null(value);
    let bytes = unsafe { std::slice::from_raw_parts(val_w.as_ptr() as *const u8, val_w.len() * 2) };
    let status = unsafe {
        RegSetValueExW(
            key,
            name_w
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            0,
            REG_SZ,
            Some(bytes),
        )
    };
    if status.is_err() {
        return Err(windows::core::Error::from(status));
    }
    Ok(())
}

pub fn register_server() -> Result<()> {
    let clsid_str = CLSID_ZGO_TEXT_SERVICE.format_braced();
    let clsid_key_path = to_wide_null(&format!("CLSID\\{clsid_str}"));
    let inproc_key_path = to_wide_null(&format!("CLSID\\{clsid_str}\\InprocServer32"));
    let dll_path = current_dll_path()?;

    let mut clsid_key = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CLASSES_ROOT,
            PCWSTR(clsid_key_path.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut clsid_key,
            None,
        )
    };
    if status.is_err() {
        return Err(windows::core::Error::from(status));
    }
    let _ = set_reg_sz(clsid_key, None, DISPLAY_NAME_EN);
    unsafe {
        let _ = RegCloseKey(clsid_key);
    }

    let mut inproc_key = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CLASSES_ROOT,
            PCWSTR(inproc_key_path.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut inproc_key,
            None,
        )
    };
    if status.is_err() {
        return Err(windows::core::Error::from(status));
    }
    let res1 = set_reg_sz(inproc_key, None, &dll_path);
    let res2 = set_reg_sz(inproc_key, Some("ThreadingModel"), "Apartment");
    unsafe {
        let _ = RegCloseKey(inproc_key);
    }
    res1?;
    res2?;

    register_tsf_profile(
        LANGID_VIETNAMESE,
        &GUID_ZGO_PROFILE_VI.to_win(),
        DISPLAY_NAME_VI,
        &dll_path,
    )?;
    register_tsf_profile(
        LANGID_ENGLISH_US,
        &GUID_ZGO_PROFILE_EN.to_win(),
        DISPLAY_NAME_EN,
        &dll_path,
    )?;
    register_tsf_categories()
}

pub fn unregister_server() -> Result<()> {
    let _ = unregister_tsf_categories();
    let _ = unregister_tsf_profile(LANGID_VIETNAMESE, &GUID_ZGO_PROFILE_VI.to_win());
    let _ = unregister_tsf_profile(LANGID_ENGLISH_US, &GUID_ZGO_PROFILE_EN.to_win());

    let clsid_str = CLSID_ZGO_TEXT_SERVICE.format_braced();
    let clsid_key_path = to_wide_null(&format!("CLSID\\{clsid_str}"));
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CLASSES_ROOT, PCWSTR(clsid_key_path.as_ptr()));
    }
    Ok(())
}

fn register_tsf_profile(
    lang_id: u16,
    profile_guid: &windows::core::GUID,
    display_name: &str,
    icon_path: &str,
) -> Result<()> {
    let mgr: ITfInputProcessorProfileMgr =
        unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)? };
    let desc_w = to_wide_slice(display_name);
    let icon_w = to_wide_slice(icon_path);
    unsafe {
        mgr.RegisterProfile(
            &CLSID_ZGO_TEXT_SERVICE.to_win(),
            lang_id,
            profile_guid,
            &desc_w,
            &icon_w,
            0,
            windows::Win32::UI::Input::KeyboardAndMouse::HKL::default(),
            0,
            true,
            0,
        )
    }
}

fn unregister_tsf_profile(lang_id: u16, profile_guid: &windows::core::GUID) -> Result<()> {
    let mgr: ITfInputProcessorProfileMgr =
        unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)? };
    unsafe { mgr.UnregisterProfile(&CLSID_ZGO_TEXT_SERVICE.to_win(), lang_id, profile_guid, 0) }
}

fn required_categories() -> [windows::core::GUID; 6] {
    [
        GUID_TFCAT_TIP_KEYBOARD,
        GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT,
        GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT,
        GUID_TFCAT_TIPCAP_UIELEMENTENABLED,
        GUID_TFCAT_TIPCAP_COMLESS,
        GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER,
    ]
}

fn register_tsf_categories() -> Result<()> {
    let cat: ITfCategoryMgr =
        unsafe { CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)? };
    let clsid = CLSID_ZGO_TEXT_SERVICE.to_win();
    for rcat in required_categories() {
        unsafe {
            cat.RegisterCategory(&clsid, &rcat, &clsid)?;
        }
    }
    Ok(())
}

fn unregister_tsf_categories() -> Result<()> {
    let cat: ITfCategoryMgr =
        unsafe { CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)? };
    let clsid = CLSID_ZGO_TEXT_SERVICE.to_win();
    for rcat in required_categories() {
        unsafe {
            let _ = cat.UnregisterCategory(&clsid, &rcat, &clsid);
        }
    }
    Ok(())
}
