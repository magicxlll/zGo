//! Pure-Rust geometry and state model for the floating translation overlay (`WS_EX_NOACTIVATE`).

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn width(self) -> i32 {
        self.right - self.left
    }

    pub const fn height(self) -> i32 {
        self.bottom - self.top
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OverlayState {
    pub visible: bool,
    pub original_text: String,
    pub translated_text: String,
    pub provider_id: String,
    pub from_cache: bool,
    pub error_message: Option<String>,
    pub window_rect: Rect,
}

/// Computes a clamped overlay rectangle near `anchor` inside `work_area`:
/// places directly below `anchor` when space permits, flips above `anchor` near the
/// bottom screen edge, and clamps horizontally/vertically inside `work_area`.
pub fn compute_overlay_rect(
    anchor: Option<Rect>,
    work_area: Rect,
    desired_width: i32,
    desired_height: i32,
) -> Rect {
    let margin = 8i32;
    let max_w = (work_area.width() - margin * 2).max(120);
    let max_h = (work_area.height() - margin * 2).max(64);
    let w = desired_width.clamp(120, max_w);
    let h = desired_height.clamp(64, max_h);

    let (mut x, mut y) = match anchor {
        Some(a) => {
            let below_y = a.bottom + 6;
            let fits_below = below_y + h <= work_area.bottom - margin;
            let chosen_y = if fits_below {
                below_y
            } else {
                (a.top - h - 6).max(work_area.top + margin)
            };
            (a.left, chosen_y)
        }
        None => (
            work_area.left + (work_area.width() - w) / 2,
            work_area.top + (work_area.height() - h) / 3,
        ),
    };

    x = x.clamp(work_area.left + margin, work_area.right - margin - w);
    y = y.clamp(work_area.top + margin, work_area.bottom - margin - h);

    Rect {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
