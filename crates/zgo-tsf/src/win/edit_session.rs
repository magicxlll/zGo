//! Atomic `ITfEditSession` execution for `CompositionUnderline` and `DirectCommit` plans.

use std::cell::RefCell;
use std::rc::Rc;

use windows::core::{implement, Interface, Result, HRESULT, VARIANT};
use windows::Win32::Foundation::VARIANT_TRUE;
use windows::Win32::UI::TextServices::{
    ITfComposition, ITfCompositionSink, ITfContext, ITfContextComposition, ITfEditSession,
    ITfEditSession_Impl, ITfRange, GUID_PROP_ATTRIBUTE, TF_AE_NONE, TF_ANCHOR_END,
    TF_ES_ASYNCDONTCARE, TF_ES_READWRITE, TF_ES_SYNC, TF_E_SYNCHRONOUS, TF_SELECTION,
    TF_SELECTIONSTYLE,
};

use crate::router::TsfEditPlan;

/// Shared active composition slot held by `ZgoTextService`.
pub type CompositionSlot = Rc<RefCell<Option<ITfComposition>>>;

#[implement(ITfEditSession)]
pub struct ZgoEditSession {
    context: ITfContext,
    composition_slot: CompositionSlot,
    composition_sink: ITfCompositionSink,
    display_attr_atom: u32,
    plan: TsfEditPlan,
}

impl ZgoEditSession {
    pub fn new(
        context: ITfContext,
        composition_slot: CompositionSlot,
        composition_sink: ITfCompositionSink,
        display_attr_atom: u32,
        plan: TsfEditPlan,
    ) -> Self {
        Self {
            context,
            composition_slot,
            composition_sink,
            display_attr_atom,
            plan,
        }
    }
}

/// Executes `session` synchronously (`TF_ES_SYNC | TF_ES_READWRITE`), falling back to
/// `TF_ES_ASYNCDONTCARE | TF_ES_READWRITE` whenever the target app denies a synchronous lock
/// either via returned COM `Err(TF_E_SYNCHRONOUS)` or `Ok(phrSession == TF_E_SYNCHRONOUS)`.
pub fn request_edit_session_with_fallback(
    context: &ITfContext,
    client_id: u32,
    session: &ITfEditSession,
) -> Result<HRESULT> {
    let sync_hr =
        unsafe { context.RequestEditSession(client_id, session, TF_ES_SYNC | TF_ES_READWRITE) };
    match sync_hr {
        Ok(inner_hr) if inner_hr != TF_E_SYNCHRONOUS => Ok(inner_hr),
        Ok(_) => unsafe {
            context.RequestEditSession(client_id, session, TF_ES_ASYNCDONTCARE | TF_ES_READWRITE)
        },
        Err(err) if err.code() == TF_E_SYNCHRONOUS => unsafe {
            context.RequestEditSession(client_id, session, TF_ES_ASYNCDONTCARE | TF_ES_READWRITE)
        },
        Err(err) => Err(err),
    }
}

impl ITfEditSession_Impl for ZgoEditSession_Impl {
    fn DoEditSession(&self, ec: u32) -> Result<()> {
        match &self.plan {
            TsfEditPlan::PassThrough | TsfEditPlan::ConsumeOnly => Ok(()),
            TsfEditPlan::EndCompositionAndPassThrough => {
                end_existing_composition(ec, &self.composition_slot);
                Ok(())
            }
            TsfEditPlan::UpdateComposition {
                text_utf16,
                underline,
            } => apply_update_composition(
                ec,
                &self.context,
                &self.composition_slot,
                &self.composition_sink,
                self.display_attr_atom,
                text_utf16,
                *underline,
            ),
            TsfEditPlan::CommitComposition { text_utf16, .. } => {
                apply_commit_composition(ec, &self.context, &self.composition_slot, text_utf16)
            }
            TsfEditPlan::DirectReplace {
                delete_utf16_before_caret,
                insert_utf16,
            } => {
                end_existing_composition(ec, &self.composition_slot);
                apply_direct_replace(ec, &self.context, *delete_utf16_before_caret, insert_utf16)
            }
        }
    }
}

fn end_existing_composition(ec: u32, slot: &CompositionSlot) {
    if let Some(comp) = slot.borrow_mut().take() {
        unsafe {
            let _ = comp.EndComposition(ec);
        }
    }
}

fn get_selection_range(ec: u32, context: &ITfContext) -> Result<ITfRange> {
    let mut sel = [TF_SELECTION::default(); 1];
    let mut fetched = 0u32;
    unsafe {
        context.GetSelection(ec, 0, &mut sel, &mut fetched)?;
    }
    sel[0]
        .range
        .as_ref()
        .cloned()
        .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))
}

fn move_caret_to_end(ec: u32, context: &ITfContext, range: &ITfRange) -> Result<()> {
    let collapsed = unsafe { range.Clone()? };
    unsafe {
        collapsed.Collapse(ec, TF_ANCHOR_END)?;
    }
    let selection = [TF_SELECTION {
        range: std::mem::ManuallyDrop::new(Some(collapsed)),
        style: TF_SELECTIONSTYLE {
            ase: TF_AE_NONE,
            fInterimChar: false.into(),
        },
    }];
    unsafe {
        let res = context.SetSelection(ec, &selection);
        std::mem::ManuallyDrop::into_inner(std::ptr::read(&selection[0].range));
        res
    }
}

fn set_display_attribute(ec: u32, context: &ITfContext, range: &ITfRange, atom: u32) {
    if atom == 0 {
        return;
    }
    if let Ok(prop) = unsafe { context.GetProperty(&GUID_PROP_ATTRIBUTE) } {
        let var = VARIANT::from(atom as i32);
        unsafe {
            let _ = prop.SetValue(ec, range, &var);
        }
    }
}

fn clear_display_attribute(ec: u32, context: &ITfContext, range: &ITfRange) {
    if let Ok(prop) = unsafe { context.GetProperty(&GUID_PROP_ATTRIBUTE) } {
        unsafe {
            let _ = prop.Clear(ec, range);
        }
    }
}

fn apply_update_composition(
    ec: u32,
    context: &ITfContext,
    slot: &CompositionSlot,
    sink: &ITfCompositionSink,
    atom: u32,
    text_utf16: &[u16],
    underline: bool,
) -> Result<()> {
    let range = if let Some(comp) = slot.borrow().as_ref() {
        unsafe { comp.GetRange()? }
    } else {
        let sel_range = get_selection_range(ec, context)?;
        let ctx_comp: ITfContextComposition = context.cast()?;
        let comp = unsafe { ctx_comp.StartComposition(ec, &sel_range, sink)? };
        let comp_range = unsafe { comp.GetRange()? };
        *slot.borrow_mut() = Some(comp);
        comp_range
    };

    unsafe {
        range.SetText(ec, 0, text_utf16)?;
    }
    if underline {
        set_display_attribute(ec, context, &range, atom);
    } else {
        clear_display_attribute(ec, context, &range);
    }
    let _ = VARIANT_TRUE;
    move_caret_to_end(ec, context, &range)
}

fn apply_commit_composition(
    ec: u32,
    context: &ITfContext,
    slot: &CompositionSlot,
    text_utf16: &[u16],
) -> Result<()> {
    let comp = slot.borrow_mut().take();
    if let Some(comp) = comp {
        let range = unsafe { comp.GetRange()? };
        unsafe {
            range.SetText(ec, 0, text_utf16)?;
        }
        clear_display_attribute(ec, context, &range);
        let _ = move_caret_to_end(ec, context, &range);
        unsafe {
            comp.EndComposition(ec)?;
        }
    } else if !text_utf16.is_empty() {
        apply_direct_replace(ec, context, 0, text_utf16)?;
    }
    Ok(())
}

fn apply_direct_replace(
    ec: u32,
    context: &ITfContext,
    delete_utf16_before_caret: usize,
    insert_utf16: &[u16],
) -> Result<()> {
    let range = get_selection_range(ec, context)?;
    if delete_utf16_before_caret > 0 {
        let mut shifted = 0i32;
        let delta = -(delete_utf16_before_caret as i32);
        unsafe {
            range.ShiftStart(ec, delta, &mut shifted, std::ptr::null())?;
        }
    }
    unsafe {
        range.SetText(ec, 0, insert_utf16)?;
    }
    move_caret_to_end(ec, context, &range)
}
