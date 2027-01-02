//! Host-independent decisions about how corrected text reaches the focused field.

/// One step of replacing text before the caret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplaceStep {
    Type(String),
    Backspace(usize),
}

/// Typed over an inline autocomplete selection, then deleted again.
const AUTOCOMPLETE_BREAKER: &str = "\u{202F}";

/// Plans a replacement in a browser address bar.
///
/// The address bar keeps its inline completion selected after the caret, so a plain first
/// Backspace would only delete that selection and leave one letter too many (`hhoà`). Typing a
/// throwaway character replaces the selection, if there is one, and makes every Backspace count.
pub fn address_bar_steps(backspaces: usize, text: &str) -> Vec<ReplaceStep> {
    let mut steps = Vec::with_capacity(3);
    if backspaces > 0 {
        steps.push(ReplaceStep::Type(AUTOCOMPLETE_BREAKER.to_string()));
        steps.push(ReplaceStep::Backspace(backspaces + 1));
    }
    if !text.is_empty() {
        steps.push(ReplaceStep::Type(text.to_string()));
    }
    steps
}

/// How corrected text reaches the focused control of a CAD window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CadInsert {
    /// Win32 edit box: replace the text directly. Its dialog loop turns typed Vietnamese into `?`.
    EditControl,
    /// WPF panel or drawing canvas: plain typed characters.
    Keys,
    /// ANSI controls and anything unknown: paste.
    Clipboard,
}

/// `unicode` tells whether the control's window procedure takes UTF-16. The drawing canvas does, so
/// typed characters arrive whole there; in an ANSI control they would turn into `?`.
pub fn cad_insert_for(control_class: &str, unicode: bool) -> CadInsert {
    let class = control_class.to_ascii_lowercase();
    if matches!(class.as_str(), "edit" | "richedit20w" | "richedit50w") {
        CadInsert::EditControl
    } else if class.starts_with("hwndwrapper[") || (unicode && class.starts_with("afx:")) {
        CadInsert::Keys
    } else {
        CadInsert::Clipboard
    }
}

/// UTF-16 range of an edit box to replace, or `None` while `removed` is not yet on screen.
///
/// Keys typed just before may still be on their way to the control. The range also covers the
/// selection, which is where the control keeps an inline completion. Case is ignored because the
/// CAD command box capitalizes what is typed.
pub fn edit_replace_range(
    text: &[u16],
    selection: (usize, usize),
    removed: &str,
) -> Option<(usize, usize)> {
    let (start, end) = selection;
    let from = start.checked_sub(removed.encode_utf16().count())?;
    if end < start || end > text.len() {
        return None;
    }
    let on_screen = String::from_utf16(&text[from..start]).ok()?;
    (on_screen.to_lowercase() == removed.to_lowercase()).then_some((from, end))
}

/// What a CAD window currently reports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CadContext {
    pub in_text_field: bool,
    /// Language requested by the companion script, if a command is running.
    pub script: Option<bool>,
}

/// Whether to switch Vietnamese on or off after the CAD context changed.
///
/// Returns `None` while nothing changes, so a manual toggle survives. A text field wins over the
/// script, which reports English for commands such as `INSERT` even while their attribute dialog
/// is open.
pub fn cad_language_change(last: CadContext, now: CadContext) -> Option<bool> {
    (last != now).then(|| now.in_text_field || now.script.unwrap_or(false))
}

/// Command box next to the crosshair. It is an `Edit` control, but it takes commands.
const CAD_COMMAND_BOX: &str = "cacdyninputwndcontrol";

/// Title of the toolbar AutoCAD shows while text is edited on the drawing. The canvas keeps the
/// focus meanwhile, so the toolbar is the only sign of it.
pub const CAD_TEXT_TOOLBAR: &str = "Text Formatting";

/// Whether the focused control of a CAD window is a text field rather than the command line.
pub fn is_cad_text_field(window_title: &str, control_class: &str, control_title: &str) -> bool {
    const EDITOR_TITLES: &[&str] = &[
        "enhanced attribute editor",
        "edit attributes",
        "text formatting",
        "in-place text editor",
        "multiline text",
        "edit text",
        "mleader",
    ];
    let window_title = window_title.to_lowercase();
    if window_title == CAD_COMMAND_BOX {
        return false;
    }
    if EDITOR_TITLES.iter().any(|t| window_title.contains(t)) {
        return true;
    }
    let class = control_class.to_lowercase();
    if control_title.to_lowercase().contains("command") || class.contains("commandline") {
        return false;
    }
    // Covers `Edit`, `RichEdit50W`, and `WindowsForms10.EDIT.app.*`.
    ["edit", "mtext", "attribute"]
        .iter()
        .any(|part| class.contains(part))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Address bar whose inline completion is selected after the caret.
    struct AddressBar {
        typed: String,
        completion: &'static str,
    }

    impl AddressBar {
        fn run(mut self, steps: &[ReplaceStep]) -> String {
            for step in steps {
                match step {
                    ReplaceStep::Type(text) => {
                        self.completion = "";
                        self.typed.push_str(text);
                    }
                    ReplaceStep::Backspace(count) => {
                        for _ in 0..*count {
                            if self.completion.is_empty() {
                                self.typed.pop();
                            } else {
                                self.completion = "";
                            }
                        }
                    }
                }
            }
            self.typed + self.completion
        }
    }

    #[test]
    fn address_bar_completion_does_not_swallow_a_backspace() {
        for completion in ["", "ng.vn"] {
            let bar = || AddressBar {
                typed: "hoa".into(),
                completion,
            };
            assert_eq!(bar().run(&address_bar_steps(3, "hoà")), "hoà");
            assert_eq!(bar().run(&address_bar_steps(1, "à")), "hoà");
        }
        // The plain sequence is what produced the doubled letter.
        let plain = [
            ReplaceStep::Backspace(3),
            ReplaceStep::Type("hoà".to_string()),
        ];
        let bar = AddressBar {
            typed: "hoa".into(),
            completion: "ng.vn",
        };
        assert_eq!(bar.run(&plain), "hhoà");
    }

    #[test]
    fn edit_box_is_replaced_only_once_the_typed_keys_arrived() {
        let text = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        // `phai` + `r` showed `phaả` when the insertion overtook the Backspaces.
        assert_eq!(
            edit_replace_range(&text("phai"), (4, 4), "ai"),
            Some((2, 4))
        );
        assert_eq!(edit_replace_range(&text("pha"), (3, 3), "ai"), None);
        assert_eq!(edit_replace_range(&text(""), (0, 0), "ai"), None);
        // Text after the caret stays; a selected completion goes.
        assert_eq!(
            edit_replace_range(&text("bie nam"), (3, 3), "e"),
            Some((2, 3))
        );
        assert_eq!(
            edit_replace_range(&text("CURVE"), (3, 5), "cur"),
            Some((0, 5))
        );
        assert_eq!(edit_replace_range(&text("Ê"), (1, 1), "ê"), Some((0, 1)));
        // Out-of-range selections are refused.
        assert_eq!(edit_replace_range(&text("ab"), (2, 9), "b"), None);
    }

    #[test]
    fn cad_controls_get_a_fitting_insertion() {
        assert_eq!(cad_insert_for("Edit", true), CadInsert::EditControl);
        assert_eq!(
            cad_insert_for("HwndWrapper[DefaultDomain;;21cf79bd]", true),
            CadInsert::Keys
        );
        let canvas = "Afx:00007FF6058F0000:28:0";
        assert_eq!(cad_insert_for(canvas, true), CadInsert::Keys);
        assert_eq!(cad_insert_for(canvas, false), CadInsert::Clipboard);
        assert_eq!(cad_insert_for("RichEdit20A", false), CadInsert::Clipboard);
    }

    #[test]
    fn cad_text_fields_win_over_the_script() {
        let ctx = |in_text_field, script| CadContext {
            in_text_field,
            script,
        };
        let idle = CadContext::default();
        let command = ctx(false, Some(false));
        let attribute = ctx(true, Some(false));
        // Starting a command returns to English even if Vietnamese was switched on by hand.
        assert_eq!(cad_language_change(idle, command), Some(false));
        assert_eq!(cad_language_change(command, attribute), Some(true));
        assert_eq!(cad_language_change(attribute, command), Some(false));
        assert_eq!(
            cad_language_change(idle, ctx(false, Some(true))),
            Some(true)
        );
        // No change: a manual toggle is left alone.
        for same in [idle, command, attribute] {
            assert_eq!(cad_language_change(same, same), None);
        }
    }

    #[test]
    fn cad_fields_are_told_apart_from_the_command_line() {
        assert!(is_cad_text_field("Enhanced Attribute Editor", "Button", ""));
        assert!(is_cad_text_field("Insert", "Edit", ""));
        assert!(is_cad_text_field(
            "Properties",
            "WindowsForms10.EDIT.app.0.1",
            ""
        ));
        assert!(is_cad_text_field("Edit Attribute Definition", "Edit", ""));
        assert!(!is_cad_text_field("CAcDynInputWndControl", "Edit", ""));
        assert!(!is_cad_text_field("AutoCAD", "Edit", "Command line"));
        assert!(!is_cad_text_field("Drawing1.dwg", "AfxFrameOrView140u", ""));
    }
}
