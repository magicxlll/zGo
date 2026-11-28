//! TSF Display Attribute implementation (`ITfDisplayAttributeInfo` / `IEnumTfDisplayAttributeInfo`).

use std::sync::atomic::{AtomicUsize, Ordering};

use windows::core::{implement, Result, BSTR, GUID};
use windows::Win32::Foundation::{E_INVALIDARG, E_POINTER, S_FALSE, S_OK};
use windows::Win32::UI::TextServices::{
    IEnumTfDisplayAttributeInfo, IEnumTfDisplayAttributeInfo_Impl, ITfDisplayAttributeInfo,
    ITfDisplayAttributeInfo_Impl, TF_ATTR_INPUT, TF_CT_NONE, TF_DISPLAYATTRIBUTE, TF_LS_DOT,
    TF_LS_NONE, TF_LS_SOLID,
};

use crate::guids::GUID_ZGO_DISPLAY_ATTRIBUTE_INPUT;
use crate::ipc::UnderlineStyle;

fn build_attr(style: UnderlineStyle) -> TF_DISPLAYATTRIBUTE {
    let ls_style = match style {
        UnderlineStyle::Dot => TF_LS_DOT,
        UnderlineStyle::Solid => TF_LS_SOLID,
        UnderlineStyle::None => TF_LS_NONE,
    };
    let none_color = windows::Win32::UI::TextServices::TF_DA_COLOR {
        r#type: TF_CT_NONE,
        ..Default::default()
    };
    TF_DISPLAYATTRIBUTE {
        lsStyle: ls_style,
        crText: none_color,
        crBk: none_color,
        crLine: none_color,
        bAttr: TF_ATTR_INPUT,
        ..Default::default()
    }
}

#[implement(ITfDisplayAttributeInfo)]
pub struct ZgoDisplayAttributeInfo {
    style: UnderlineStyle,
}

impl ZgoDisplayAttributeInfo {
    pub fn new(style: UnderlineStyle) -> Self {
        Self { style }
    }
}

impl ITfDisplayAttributeInfo_Impl for ZgoDisplayAttributeInfo_Impl {
    fn GetGUID(&self) -> Result<GUID> {
        Ok(GUID_ZGO_DISPLAY_ATTRIBUTE_INPUT.to_win())
    }

    fn GetDescription(&self) -> Result<BSTR> {
        Ok(BSTR::from("zGo Vietnamese Composition Underline"))
    }

    fn GetAttributeInfo(&self, pda: *mut TF_DISPLAYATTRIBUTE) -> Result<()> {
        if pda.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            *pda = build_attr(self.style);
        }
        Ok(())
    }

    fn SetAttributeInfo(&self, _pda: *const TF_DISPLAYATTRIBUTE) -> Result<()> {
        Ok(())
    }

    fn Reset(&self) -> Result<()> {
        Ok(())
    }
}

#[implement(IEnumTfDisplayAttributeInfo)]
pub struct ZgoEnumDisplayAttributeInfo {
    index: AtomicUsize,
    style: UnderlineStyle,
}

impl ZgoEnumDisplayAttributeInfo {
    pub fn new(style: UnderlineStyle) -> Self {
        Self {
            index: AtomicUsize::new(0),
            style,
        }
    }
}

impl IEnumTfDisplayAttributeInfo_Impl for ZgoEnumDisplayAttributeInfo_Impl {
    fn Clone(&self) -> Result<IEnumTfDisplayAttributeInfo> {
        let cloned = ZgoEnumDisplayAttributeInfo {
            index: AtomicUsize::new(self.index.load(Ordering::Acquire)),
            style: self.style,
        };
        Ok(cloned.into())
    }

    fn Next(
        &self,
        ulcount: u32,
        rginfo: *mut Option<ITfDisplayAttributeInfo>,
        pcufetched: *mut u32,
    ) -> Result<()> {
        if rginfo.is_null() {
            return Err(E_POINTER.into());
        }
        let mut fetched = 0u32;
        if ulcount > 0 && self.index.swap(1, Ordering::AcqRel) == 0 {
            let info: ITfDisplayAttributeInfo = ZgoDisplayAttributeInfo::new(self.style).into();
            unsafe {
                rginfo.write(Some(info));
            }
            fetched = 1;
        }
        if !pcufetched.is_null() {
            unsafe {
                *pcufetched = fetched;
            }
        }
        if fetched == ulcount {
            Ok(())
        } else {
            Err(S_FALSE.into())
        }
    }

    fn Reset(&self) -> Result<()> {
        self.index.store(0, Ordering::Release);
        Ok(())
    }

    fn Skip(&self, ulcount: u32) -> Result<()> {
        if ulcount == 0 {
            return Ok(());
        }
        let prev = self.index.fetch_min(1, Ordering::AcqRel);
        if prev == 0 && ulcount == 1 {
            self.index.store(1, Ordering::Release);
            Ok(())
        } else if ulcount > 1 && prev == 0 {
            self.index.store(1, Ordering::Release);
            Err(S_FALSE.into())
        } else if prev >= 1 {
            Err(S_FALSE.into())
        } else {
            let _ = E_INVALIDARG;
            Err(S_OK.into())
        }
    }
}
