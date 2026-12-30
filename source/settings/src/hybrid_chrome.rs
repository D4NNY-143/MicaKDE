//! Shared metrics and client input for Mica's hybrid server-decoration row.
//!
//! The compositor draws only the three SSD buttons in the top-right 32 px
//! strip. The app owns the remaining input, including window movement.

use gpui::{
    ElementId, InteractiveElement as _, MouseButton, MouseDownEvent, MouseUpEvent, Styled as _,
    Window, div, px,
};

pub const ROW_HEIGHT: f32 = 48.0;
pub const SEARCH_HEIGHT: f32 = 32.0;
pub const SSD_STRIP_HEIGHT: f32 = 32.0;
pub const SSD_BUTTON_WIDTH: f32 = 46.0;
pub const SSD_CLUSTER_WIDTH: f32 = 3.0 * SSD_BUTTON_WIDTH;

pub fn search_width(window_width: f32) -> f32 {
    (window_width - 360.0).clamp(240.0, 440.0)
}

fn is_double_click(count: usize) -> bool {
    count >= 2 && count.is_multiple_of(2)
}

/// Empty app-owned space beside the search and navigation controls.
///
/// Keep this as a sibling *below* those controls, never as their parent, so
/// presses in the search field or on buttons do not start a window move.
pub fn drag_area(id: impl Into<ElementId>) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .right(px(SSD_CLUSTER_WIDTH))
        .bottom(px(0.0))
        .on_mouse_down(
            MouseButton::Left,
            |event: &MouseDownEvent, window: &mut Window, cx| {
                cx.stop_propagation();
                if is_double_click(event.click_count) {
                    window.zoom_window();
                } else {
                    window.start_window_move();
                }
            },
        )
        .on_mouse_up(
            MouseButton::Right,
            |event: &MouseUpEvent, window: &mut Window, cx| {
                cx.stop_propagation();
                window.show_window_menu(event.position);
            },
        )
}

/// Input reserve for the compositor's minimize/maximize/close buttons.
pub fn ssd_spacer() -> gpui::Div {
    div()
        .absolute()
        .right(px(0.0))
        .top(px(0.0))
        .w(px(SSD_CLUSTER_WIDTH))
        .h(px(SSD_STRIP_HEIGHT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_width_matches_the_reference_clamps() {
        assert_eq!(search_width(500.0), 240.0);
        assert_eq!(search_width(700.0), 340.0);
        assert_eq!(search_width(1114.0), 440.0);
        assert_eq!(search_width(1600.0), 440.0);
    }

    #[test]
    fn ssd_cluster_is_three_46_pixel_buttons() {
        assert_eq!(SSD_BUTTON_WIDTH * 3.0, 138.0);
        assert_eq!(SSD_CLUSTER_WIDTH, 138.0);
        assert_eq!(SSD_STRIP_HEIGHT, 32.0);
        assert_eq!(ROW_HEIGHT - SEARCH_HEIGHT, 16.0);
    }

    #[test]
    fn double_click_uses_even_click_counts() {
        assert!(!is_double_click(0));
        assert!(!is_double_click(1));
        assert!(is_double_click(2));
        assert!(!is_double_click(3));
        assert!(is_double_click(4));
    }
}
