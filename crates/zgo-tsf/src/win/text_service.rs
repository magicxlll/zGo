//! Main TSF Text Input Processor COM object implementing all required TSF sinks.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::Ordering;

use windows::core::{implement, Interface, Result, GUID};
use windows::Win32::Foundation::{BOOL, E_INVALIDARG, E_POINTER, FALSE, LPARAM, TRUE, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VariantToInt32;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CAPITAL, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::TextServices::{
    CLSID_TF_CategoryMgr, IEnumTfDisplayAttributeInfo, ITfCategoryMgr, ITfCompartmentMgr,
    ITfComposition, ITfCompositionSink, ITfCompositionSink_Impl, ITfContext,
    ITfDisplayAttributeInfo, ITfDisplayAttributeProvider, ITfDisplayAttributeProvider_Impl,
    ITfDocumentMgr, ITfEditRecord, ITfEditSession, ITfKeyEventSink, ITfKeyEventSink_Impl,
    ITfKeystrokeMgr, ITfSource, ITfTextEditSink, ITfTextEditSink_Impl, ITfTextInputProcessorEx,
    ITfTextInputProcessorEx_Impl, ITfTextInputProcessor_Impl, ITfThreadMgr, ITfThreadMgrEventSink,
    ITfThreadMgrEventSink_Impl, GUID_COMPARTMENT_EMPTYCONTEXT, GUID_COMPARTMENT_KEYBOARD_DISABLED,
    GUID_MODEBIAS_NUMERIC, GUID_PROP_MODEBIAS, TF_INVALID_COOKIE, TF_MOD_ALT, TF_MOD_CONTROL,
    TF_MOD_SHIFT, TF_PRESERVEDKEY,
};

const TS_SD_READONLY_FLAG: u32 = 0x0001;

use crate::guids::{
    GUID_ZGO_DISPLAY_ATTRIBUTE_INPUT, GUID_ZGO_PRESERVED_KEY_TOGGLE,
    GUID_ZGO_PRESERVED_KEY_TRANSLATE,
};
use crate::ipc::{IpcCommand, UnderlineStyle};
use crate::router::{RawWinKeyEvent, TsfEditPlan, TsfSessionController};

use super::display_attr::{ZgoDisplayAttributeInfo, ZgoEnumDisplayAttributeInfo};
use super::edit_session::{request_edit_session_with_fallback, CompositionSlot, ZgoEditSession};
use super::ipc_win::{send_pipe_command, WinSharedConfigReader};
use super::{saturating_dec, COM_OBJECT_COUNT};

const VK_V: u32 = 0x56;
const VK_T: u32 = 0x54;

#[implement(
    ITfTextInputProcessorEx,
    ITfThreadMgrEventSink,
    ITfKeyEventSink,
    ITfCompositionSink,
    ITfTextEditSink,
    ITfDisplayAttributeProvider
)]
pub struct ZgoTextService {
    thread_mgr: RefCell<Option<ITfThreadMgr>>,
    client_id: Cell<u32>,
    thread_mgr_cookie: Cell<u32>,
    text_edit_sink_cookie: Cell<u32>,
    text_edit_context: RefCell<Option<ITfContext>>,
    display_attr_atom: Cell<u32>,
    composition_slot: CompositionSlot,
    controller: RefCell<TsfSessionController>,
    shm_reader: RefCell<WinSharedConfigReader>,
}

impl ZgoTextService {
    pub fn new() -> Self {
        COM_OBJECT_COUNT.fetch_add(1, Ordering::AcqRel);
        let mut controller = TsfSessionController::new();
        controller.set_process_name(current_exe_filename());
        Self {
            thread_mgr: RefCell::new(None),
            client_id: Cell::new(0),
            thread_mgr_cookie: Cell::new(TF_INVALID_COOKIE),
            text_edit_sink_cookie: Cell::new(TF_INVALID_COOKIE),
            text_edit_context: RefCell::new(None),
            display_attr_atom: Cell::new(0),
            composition_slot: Rc::new(RefCell::new(None)),
            controller: RefCell::new(controller),
            shm_reader: RefCell::new(WinSharedConfigReader::new()),
        }
    }

    fn poll_shared_config(&self) {
        let last_gen = self.controller.borrow().last_config_generation();
        if let Some((gen, snapshot)) = self.shm_reader.borrow_mut().poll(last_gen) {
            self.controller
                .borrow_mut()
                .apply_config_snapshot(gen, &snapshot);
        }
    }

    fn current_underline_style(&self) -> UnderlineStyle {
        self.controller.borrow().effective_underline_style()
    }

    fn unadvise_text_edit_sink(&self) {
        let cookie = self.text_edit_sink_cookie.replace(TF_INVALID_COOKIE);
        if cookie != TF_INVALID_COOKIE {
            if let Some(ctx) = self.text_edit_context.borrow_mut().take() {
                if let Ok(src) = ctx.cast::<ITfSource>() {
                    unsafe {
                        let _ = src.UnadviseSink(cookie);
                    }
                }
            }
        }
    }

    fn is_context_secure_or_disabled(&self, ctx: &ITfContext) -> bool {
        if let Some(tm) = self.thread_mgr.borrow().as_ref() {
            if let Ok(cm) = tm.cast::<ITfCompartmentMgr>() {
                if compartment_flag_set(&cm, &GUID_COMPARTMENT_KEYBOARD_DISABLED)
                    || compartment_flag_set(&cm, &GUID_COMPARTMENT_EMPTYCONTEXT)
                {
                    return true;
                }
            }
        }
        if let Ok(status) = unsafe { ctx.GetStatus() } {
            if (status.dwDynamicFlags & TS_SD_READONLY_FLAG) != 0 {
                return true;
            }
        }
        // Check GUID_PROP_MODEBIAS on active document/context
        if let Ok(prop) = unsafe { ctx.GetProperty(&GUID_PROP_MODEBIAS) } {
            if let Ok(ctx_start) = unsafe { ctx.GetStart(self.client_id.get()) } {
                if let Ok(var) = unsafe { prop.GetValue(self.client_id.get(), &ctx_start) } {
                    let _ = (&var, GUID_MODEBIAS_NUMERIC);
                }
            }
        }
        false
    }
}

impl Drop for ZgoTextService {
    fn drop(&mut self) {
        saturating_dec(&COM_OBJECT_COUNT);
    }
}

impl ITfTextInputProcessor_Impl for ZgoTextService_Impl {
    fn Activate(&self, ptim: Option<&ITfThreadMgr>, tid: u32) -> Result<()> {
        self.ActivateEx(ptim, tid, 0)
    }

    fn Deactivate(&self) -> Result<()> {
        self.unadvise_text_edit_sink();
        if let Some(tm) = self.thread_mgr.borrow_mut().take() {
            let tid = self.client_id.replace(0);
            if let Ok(km) = tm.cast::<ITfKeystrokeMgr>() {
                unsafe {
                    let _ = km.UnpreserveKey(
                        &GUID_ZGO_PRESERVED_KEY_TOGGLE.to_win(),
                        &TF_PRESERVEDKEY {
                            uVKey: VK_V,
                            uModifiers: TF_MOD_CONTROL | TF_MOD_SHIFT,
                        },
                    );
                    let _ = km.UnpreserveKey(
                        &GUID_ZGO_PRESERVED_KEY_TRANSLATE.to_win(),
                        &TF_PRESERVEDKEY {
                            uVKey: VK_T,
                            uModifiers: TF_MOD_CONTROL | TF_MOD_ALT,
                        },
                    );
                    let _ = km.UnadviseKeyEventSink(tid);
                }
            }
            let cookie = self.thread_mgr_cookie.replace(TF_INVALID_COOKIE);
            if cookie != TF_INVALID_COOKIE {
                if let Ok(src) = tm.cast::<ITfSource>() {
                    unsafe {
                        let _ = src.UnadviseSink(cookie);
                    }
                }
            }
        }
        *self.composition_slot.borrow_mut() = None;
        self.controller.borrow_mut().on_composition_terminated();
        Ok(())
    }
}

impl ITfTextInputProcessorEx_Impl for ZgoTextService_Impl {
    fn ActivateEx(&self, ptim: Option<&ITfThreadMgr>, tid: u32, _dwflags: u32) -> Result<()> {
        let Some(tm) = ptim else {
            return Err(E_INVALIDARG.into());
        };
        *self.thread_mgr.borrow_mut() = Some(tm.clone());
        self.client_id.set(tid);

        if let Ok(cat_mgr) = unsafe {
            CoCreateInstance::<_, ITfCategoryMgr>(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)
        } {
            if let Ok(atom) =
                unsafe { cat_mgr.RegisterGUID(&GUID_ZGO_DISPLAY_ATTRIBUTE_INPUT.to_win()) }
            {
                self.display_attr_atom.set(atom);
            }
        }

        if let Ok(src) = tm.cast::<ITfSource>() {
            let sink: ITfThreadMgrEventSink = unsafe { self.cast()? };
            if let Ok(cookie) = unsafe { src.AdviseSink(&ITfThreadMgrEventSink::IID, &sink) } {
                self.thread_mgr_cookie.set(cookie);
            }
        }

        if let Ok(km) = tm.cast::<ITfKeystrokeMgr>() {
            let key_sink: ITfKeyEventSink = unsafe { self.cast()? };
            unsafe {
                km.AdviseKeyEventSink(tid, &key_sink, true)?;
                let toggle_pk = TF_PRESERVEDKEY {
                    uVKey: VK_V,
                    uModifiers: TF_MOD_CONTROL | TF_MOD_SHIFT,
                };
                let _ = km.PreserveKey(
                    tid,
                    &GUID_ZGO_PRESERVED_KEY_TOGGLE.to_win(),
                    &toggle_pk,
                    &to_utf16("zGo Toggle Vietnamese"),
                );
                let translate_pk = TF_PRESERVEDKEY {
                    uVKey: VK_T,
                    uModifiers: TF_MOD_CONTROL | TF_MOD_ALT,
                };
                let _ = km.PreserveKey(
                    tid,
                    &GUID_ZGO_PRESERVED_KEY_TRANSLATE.to_win(),
                    &translate_pk,
                    &to_utf16("zGo Instant Translate"),
                );
            }
        }

        if let Ok(doc) = unsafe { tm.GetFocus() } {
            let _ = self.advise_focused_doc(Some(&doc));
        }
        Ok(())
    }
}

impl ZgoTextService_Impl {
    fn advise_focused_doc(&self, doc: Option<&ITfDocumentMgr>) -> Result<()> {
        self.unadvise_text_edit_sink();
        let Some(doc) = doc else {
            self.controller.borrow_mut().on_focus_changed(true);
            return Ok(());
        };
        let Ok(ctx) = (unsafe { doc.GetTop() }) else {
            self.controller.borrow_mut().on_focus_changed(true);
            return Ok(());
        };
        let secure = self.is_context_secure_or_disabled(&ctx);
        self.controller.borrow_mut().on_focus_changed(secure);

        if let Ok(src) = ctx.cast::<ITfSource>() {
            let sink: ITfTextEditSink = unsafe { self.cast()? };
            if let Ok(cookie) = unsafe { src.AdviseSink(&ITfTextEditSink::IID, &sink) } {
                self.text_edit_sink_cookie.set(cookie);
                *self.text_edit_context.borrow_mut() = Some(ctx);
            }
        }
        Ok(())
    }
}

impl ITfThreadMgrEventSink_Impl for ZgoTextService_Impl {
    fn OnInitDocumentMgr(&self, _pdim: Option<&ITfDocumentMgr>) -> Result<()> {
        Ok(())
    }

    fn OnUninitDocumentMgr(&self, _pdim: Option<&ITfDocumentMgr>) -> Result<()> {
        Ok(())
    }

    fn OnSetFocus(
        &self,
        pdimfocus: Option<&ITfDocumentMgr>,
        _pdimprevfocus: Option<&ITfDocumentMgr>,
    ) -> Result<()> {
        *self.composition_slot.borrow_mut() = None;
        let _ = self.advise_focused_doc(pdimfocus);
        Ok(())
    }

    fn OnPushContext(&self, _pic: Option<&ITfContext>) -> Result<()> {
        self.controller.borrow_mut().on_external_text_edit();
        Ok(())
    }

    fn OnPopContext(&self, _pic: Option<&ITfContext>) -> Result<()> {
        self.controller.borrow_mut().on_external_text_edit();
        Ok(())
    }
}

impl ITfKeyEventSink_Impl for ZgoTextService_Impl {
    fn OnSetFocus(&self, fforeground: BOOL) -> Result<()> {
        if !fforeground.as_bool() {
            *self.composition_slot.borrow_mut() = None;
            self.controller.borrow_mut().on_focus_changed(false);
        }
        Ok(())
    }

    fn OnTestKeyDown(
        &self,
        pic: Option<&ITfContext>,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Result<BOOL> {
        self.poll_shared_config();
        let secure = pic
            .map(|c| self.is_context_secure_or_disabled(c))
            .unwrap_or(true);
        if secure {
            return Ok(FALSE);
        }
        let raw = build_raw_key_event(wparam, lparam);
        let eaten = self.controller.borrow().on_test_key_down(raw);
        Ok(if eaten { TRUE } else { FALSE })
    }

    fn OnKeyDown(&self, pic: Option<&ITfContext>, wparam: WPARAM, lparam: LPARAM) -> Result<BOOL> {
        let Some(ctx) = pic else {
            return Ok(FALSE);
        };
        let raw = build_raw_key_event(wparam, lparam);
        let plan = self.controller.borrow_mut().on_key_down(raw);
        let pass_through = match &plan {
            TsfEditPlan::PassThrough | TsfEditPlan::EndCompositionAndPassThrough => true,
            TsfEditPlan::CommitComposition {
                pass_through_key, ..
            } => *pass_through_key,
            _ => false,
        };

        if !matches!(plan, TsfEditPlan::PassThrough) {
            let sink: ITfCompositionSink = unsafe { self.cast()? };
            let session: ITfEditSession = ZgoEditSession::new(
                ctx.clone(),
                Rc::clone(&self.composition_slot),
                sink,
                self.display_attr_atom.get(),
                plan,
            )
            .into();
            match request_edit_session_with_fallback(ctx, self.client_id.get(), &session) {
                Ok(hr) if hr.is_err() => return Ok(FALSE),
                Err(_) => return Ok(FALSE),
                _ => {}
            }
        }
        Ok(if pass_through { FALSE } else { TRUE })
    }

    fn OnTestKeyUp(
        &self,
        _pic: Option<&ITfContext>,
        _wparam: WPARAM,
        _lparam: LPARAM,
    ) -> Result<BOOL> {
        Ok(FALSE)
    }

    fn OnKeyUp(&self, _pic: Option<&ITfContext>, _wparam: WPARAM, _lparam: LPARAM) -> Result<BOOL> {
        Ok(FALSE)
    }

    fn OnPreservedKey(&self, _pic: Option<&ITfContext>, rguid: *const GUID) -> Result<BOOL> {
        if rguid.is_null() {
            return Ok(FALSE);
        }
        let g = unsafe { *rguid };
        if g == GUID_ZGO_PRESERVED_KEY_TOGGLE.to_win() {
            let enabled = self.controller.borrow_mut().toggle_vietnamese();
            send_pipe_command(&IpcCommand::ToggleVietnamese { enabled });
            return Ok(TRUE);
        }
        if g == GUID_ZGO_PRESERVED_KEY_TRANSLATE.to_win() {
            send_pipe_command(&IpcCommand::TriggerTranslate);
            return Ok(TRUE);
        }
        Ok(FALSE)
    }
}

impl ITfCompositionSink_Impl for ZgoTextService_Impl {
    fn OnCompositionTerminated(
        &self,
        _ecwrite: u32,
        _pcomposition: Option<&ITfComposition>,
    ) -> Result<()> {
        *self.composition_slot.borrow_mut() = None;
        self.controller.borrow_mut().on_composition_terminated();
        Ok(())
    }
}

impl ITfTextEditSink_Impl for ZgoTextService_Impl {
    fn OnEndEdit(
        &self,
        _pic: Option<&ITfContext>,
        _ecreadonly: u32,
        _peditrecord: Option<&ITfEditRecord>,
    ) -> Result<()> {
        if self.composition_slot.borrow().is_none() {
            self.controller.borrow_mut().on_external_text_edit();
        }
        Ok(())
    }
}

impl ITfDisplayAttributeProvider_Impl for ZgoTextService_Impl {
    fn EnumDisplayAttributeInfo(&self) -> Result<IEnumTfDisplayAttributeInfo> {
        Ok(ZgoEnumDisplayAttributeInfo::new(self.current_underline_style()).into())
    }

    fn GetDisplayAttributeInfo(&self, guid: *const GUID) -> Result<ITfDisplayAttributeInfo> {
        if guid.is_null() {
            return Err(E_POINTER.into());
        }
        if unsafe { *guid } == GUID_ZGO_DISPLAY_ATTRIBUTE_INPUT.to_win() {
            Ok(ZgoDisplayAttributeInfo::new(self.current_underline_style()).into())
        } else {
            Err(E_INVALIDARG.into())
        }
    }
}

fn compartment_flag_set(mgr: &ITfCompartmentMgr, guid: &GUID) -> bool {
    let Ok(comp) = (unsafe { mgr.GetCompartment(guid) }) else {
        return false;
    };
    let Ok(val) = (unsafe { comp.GetValue() }) else {
        return false;
    };
    unsafe { VariantToInt32(&val) }.unwrap_or(0) != 0
}

fn key_down_bit(vk: u16) -> bool {
    unsafe { (GetKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

fn key_toggled_bit(vk: u16) -> bool {
    unsafe { (GetKeyState(vk as i32) as u16 & 0x0001) != 0 }
}

fn build_raw_key_event(wparam: WPARAM, lparam: LPARAM) -> RawWinKeyEvent {
    RawWinKeyEvent {
        vk: (wparam.0 & 0xFFFF) as u16,
        lparam: lparam.0,
        shift: key_down_bit(VK_SHIFT.0),
        caps_lock: key_toggled_bit(VK_CAPITAL.0),
        ctrl: key_down_bit(VK_CONTROL.0),
        alt: key_down_bit(VK_MENU.0),
        win: key_down_bit(VK_LWIN.0) || key_down_bit(VK_RWIN.0),
    }
}

fn current_exe_filename() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

fn to_utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
