use std::sync::Arc;

use arke_ui::components::{
    Button, ButtonVariant, Dropdown, DropdownOption, Switch, dropdown_button,
};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::*, px, relative,
};

const fn rgba_const(hex: u32) -> gpui::Rgba {
    let [r, g, b, a] = hex.to_be_bytes();
    gpui::Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: a as f32 / 255.0,
    }
}

const fn rgb_const(hex: u32) -> gpui::Rgba {
    let [_, r, g, b] = hex.to_be_bytes();
    gpui::Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

const CARD: gpui::Rgba = rgba_const(0xffffff0d);
const BORDER: gpui::Rgba = rgba_const(0x0000002e);
const CONTROL_BORDER: gpui::Rgba = rgba_const(0xffffff12);
const TEXT: gpui::Rgba = rgb_const(0xffffff);
const MUTED: gpui::Rgba = rgba_const(0xffffffc9);
const TERTIARY: gpui::Rgba = rgba_const(0xffffff8b);
const ACCENT: gpui::Rgba = rgb_const(0x4cc2ff);
const TRACK: gpui::Rgba = rgba_const(0xffffff16);
const TRANSPARENT: gpui::Rgba = rgba_const(0x00000000);

pub type OpenHandler = Arc<dyn Fn(bool, &mut Window, &mut App) + 'static>;
pub type SelectHandler = Arc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

/// A QML CardGroup: a small heading above connected cards with hairline dividers.
pub fn card_group(title: Option<&str>, rows: Vec<AnyElement>) -> gpui::Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.))
        .when_some(title, |view, title| {
            view.child(
                div()
                    .px(px(4.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(TEXT)
                    .child(title.to_owned()),
            )
        })
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .rounded(px(6.))
                .bg(CARD)
                .border_1()
                .border_color(BORDER)
                .children(rows.into_iter().enumerate().map(|(index, row)| {
                    div()
                        .w_full()
                        .when(index > 0, |row| row.border_t_1().border_color(BORDER))
                        .child(row)
                })),
        )
}

/// One settings card row. `content` is rendered below the main row, as QML contentItem does.
pub fn settings_row(
    icon: Option<AnyElement>,
    title: &str,
    description: &str,
    trailing: Option<AnyElement>,
    content: Option<AnyElement>,
) -> gpui::Div {
    settings_row_height(icon, title, description, trailing, content, 69.)
}

/// Variant for the old app's compact 48 px property rows.
pub fn settings_row_height(
    icon: Option<AnyElement>,
    title: &str,
    description: &str,
    trailing: Option<AnyElement>,
    content: Option<AnyElement>,
    min_height: f32,
) -> gpui::Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .min_h(px(min_height))
                .px(px(16.))
                .py(px(12.))
                .flex()
                .items_center()
                .gap(px(12.))
                .when_some(icon, |row, icon| row.child(icon))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(TEXT)
                                .whitespace_normal()
                                .child(title.to_owned()),
                        )
                        .when(!description.is_empty(), |row| {
                            row.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(MUTED)
                                    .whitespace_normal()
                                    .child(description.to_owned()),
                            )
                        }),
                )
                .when_some(trailing, |row, trailing| {
                    row.child(div().flex_none().child(trailing))
                }),
        )
        .when_some(content, |row, content| {
            row.child(div().w_full().px(px(16.)).pb(px(12.)).child(content))
        })
}

pub fn switch(
    id: impl Into<ElementId>,
    label: &str,
    on: bool,
    disabled: bool,
    handler: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    Switch::new(id, on)
        .transparent_off(true)
        .label(label.to_owned())
        .key_stop()
        .disabled(disabled)
        .on_toggle(handler)
        .into_any_element()
}

pub fn labeled_switch(
    id: impl Into<ElementId>,
    label: &str,
    on: bool,
    disabled: bool,
    handler: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .w(px(36.))
                .text_size(px(14.))
                .text_color(TEXT)
                .text_align(gpui::TextAlign::Right)
                .child(if on { "Ein" } else { "Aus" }),
        )
        .child(switch(id, label, on, disabled, handler))
        .into_any_element()
}

pub fn chevron() -> AnyElement {
    div()
        .w(px(16.))
        .flex()
        .justify_center()
        .text_size(px(24.))
        .text_color(TERTIARY)
        .child("›")
        .into_any_element()
}

pub fn button(
    id: impl Into<ElementId>,
    label: &str,
    primary: bool,
    disabled: bool,
    handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    Button::new(id, label.to_owned())
        .variant(if primary { ButtonVariant::Primary } else { ButtonVariant::Standard })
        .in_row()
        .key_stop()
        .disabled(disabled)
        .on_click(handler)
        .into_any_element()
}

/// A trailing QML Choice. The caller owns the open state and the selected value.
pub fn choice(
    id: &'static str,
    label: &str,
    value: &str,
    options: &[String],
    current: usize,
    open: bool,
    disabled: bool,
    on_open: OpenHandler,
    on_select: SelectHandler,
) -> gpui::Div {
    let button = dropdown_button(id, value.to_owned(), None, open)
        .rounded(px(0.))
        .border_color(TRANSPARENT)
        .bg(TRANSPARENT)
        .when(!disabled, |button| {
            button.on_click(move |_, window, cx| on_open(!open, window, cx))
        });
    div()
        .relative()
        .flex_none()
        .border_b_1()
        .border_color(if open { ACCENT } else { CONTROL_BORDER })
        .child(button)
        .when(open, |view| {
            let list = Dropdown::new((id, options.len()), options.len())
                .label(label.to_owned())
                .scrolls(true)
                .max_h(px(340.))
                .children(options.iter().enumerate().map(|(index, option)| {
                    let select = Arc::clone(&on_select);
                    DropdownOption::new((id, index), option.clone())
                        .selected(index == current)
                        .position(index, options.len())
                        .disabled(disabled)
                        .on_click(move |_, window, cx| select(index, window, cx))
                        .into_any_element()
                }));
            view.child(
                div()
                    .absolute()
                    .top(px(38.))
                    .right(px(0.))
                    .w(px(280.))
                    .child(list),
            )
        })
}

/// Dynamic-ID variant of `choice` for live device and app names. The stock
/// dropdown button only accepts static IDs, so this uses the same visual
/// language with owned GPUI element IDs instead of leaking strings.
pub fn owned_choice(
    id: &str,
    label: &str,
    value: &str,
    options: &[String],
    current: usize,
    open: bool,
    disabled: bool,
    on_open: OpenHandler,
    on_select: SelectHandler,
) -> gpui::Div {
    let button = div()
        .id(id.to_owned())
        .min_w(px(148.))
        .h(px(32.))
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(14.))
        .text_color(TEXT)
        .bg(TRANSPARENT)
        .hover(|style| style.bg(CARD))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(value.to_owned()),
        )
        .child(div().flex_none().text_color(TERTIARY).child("⌄"))
        .when(!disabled, |button| {
            button.on_click(move |_, window, cx| on_open(!open, window, cx))
        });
    div()
        .relative()
        .flex_none()
        .border_b_1()
        .border_color(if open { ACCENT } else { CONTROL_BORDER })
        .child(button)
        .when(open, |view| {
            let list = Dropdown::new(ElementId::named_usize(id, options.len()), options.len())
                .label(label.to_owned())
                .scrolls(true)
                .max_h(px(340.))
                .children(options.iter().enumerate().map(|(index, option)| {
                    let select = Arc::clone(&on_select);
                    DropdownOption::new(
                        ElementId::named_usize(format!("{id}-option"), index),
                        option.clone(),
                    )
                    .selected(index == current)
                    .position(index, options.len())
                    .disabled(disabled)
                    .on_click(move |_, window, cx| select(index, window, cx))
                    .into_any_element()
                }));
            view.child(
                div()
                    .absolute()
                    .top(px(38.))
                    .right(px(0.))
                    .w(px(280.))
                    .child(list),
            )
        })
}

fn unit_interval(fraction: f32) -> f32 {
    if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 }
}

pub fn progress(fraction: f32) -> gpui::Div {
    let fraction = unit_interval(fraction);
    div()
        .relative()
        .w_full()
        .h(px(6.))
        .rounded(px(3.))
        .bg(TRACK)
        .child(
            div()
                .absolute()
                .left(px(0.))
                .top(px(0.))
                .bottom(px(0.))
                .w(relative(fraction))
                .rounded(px(3.))
                .bg(ACCENT),
        )
}

pub fn muted(text: &str) -> AnyElement {
    div()
        .text_size(px(12.))
        .text_color(TERTIARY)
        .whitespace_normal()
        .child(text.to_owned())
        .into_any_element()
}

/// The circle of a QML RadioButton: empty ring, filled dot when selected.
pub fn radio_circle(selected: bool, disabled: bool) -> AnyElement {
    div()
        .size(px(20.))
        .flex_none()
        .rounded_full()
        .border_1()
        .border_color(if disabled {
            CONTROL_BORDER
        } else if selected {
            ACCENT
        } else {
            TERTIARY
        })
        .flex()
        .items_center()
        .justify_center()
        .when(selected, |circle| {
            circle.child(
                div()
                    .size(px(10.))
                    .rounded_full()
                    .bg(if disabled { TERTIARY } else { ACCENT }),
            )
        })
        .into_any_element()
}

/// A QML RadioButton row: circle plus label, clickable unless disabled.
pub fn radio_row(
    id: impl Into<ElementId>,
    label: &str,
    selected: bool,
    disabled: bool,
    handler: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .w_full()
        .flex()
        .items_center()
        .gap(px(10.))
        .py(px(6.))
        .when(!disabled, |row| {
            row.on_click(move |_, window, cx| handler(window, cx))
        })
        .child(radio_circle(selected, disabled))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(14.))
                .text_color(if disabled { TERTIARY } else { TEXT })
                .whitespace_normal()
                .child(label.to_owned()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::unit_interval;

    #[test]
    fn progress_is_finite_and_clamped() {
        assert_eq!(unit_interval(f32::NAN), 0.0);
        assert_eq!(unit_interval(-1.0), 0.0);
        assert_eq!(unit_interval(0.5), 0.5);
        assert_eq!(unit_interval(2.0), 1.0);
    }
}
