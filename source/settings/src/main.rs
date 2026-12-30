mod accounts;
mod app;
mod apps;
mod assets;
mod audio;
mod bluetooth;
mod content;
mod controls;
mod datetime;
mod display;
mod gaming;
mod hybrid_chrome;
mod model;
mod network;
mod nav_scaled;
mod preferences;
mod privacy;
mod system;
mod updates;

pub use model::PageId;

use std::{borrow::Cow, sync::Arc};

use app::SettingsApp;
use gpui::{
    App, AppContext as _, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions,
    point, px, size,
};

fn parsed_restart_bounds(value: &str) -> Option<[f32; 4]> {
    let parts: Vec<f32> = value
        .split(',')
        .map(|part| part.trim().parse::<f32>())
        .collect::<Result<_, _>>()
        .ok()?;
    let [x, y, width, height]: [f32; 4] = parts.try_into().ok()?;
    if ![x, y, width, height].into_iter().all(f32::is_finite)
        || !(-16_000.0..=16_000.0).contains(&x)
        || !(-16_000.0..=16_000.0).contains(&y)
        || !(100.0..=16_000.0).contains(&width)
        || !(100.0..=16_000.0).contains(&height)
    {
        return None;
    }
    Some([x, y, width, height])
}

fn initial_window_bounds(cx: &App) -> WindowBounds {
    if let Some([x, y, width, height]) = std::env::var("MICA_SETTINGS_GPUI_RESTART_BOUNDS")
        .ok()
        .as_deref()
        .and_then(parsed_restart_bounds)
    {
        return WindowBounds::Windowed(Bounds::new(
            point(px(x), px(y)),
            size(px(width), px(height)),
        ));
    }
    WindowBounds::centered(None, size(px(1100.0), px(760.0)), cx)
}
use gpui_platform::application;

/// Page requested with `--page <id>` (or `--page=<id>`), the interface the
/// shell, session helper and desktop files used with the old Settings app.
fn requested_page_from(args: impl IntoIterator<Item = String>) -> PageId {
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let value = if arg == "--page" {
            args.next()
        } else {
            arg.strip_prefix("--page=").map(str::to_owned)
        };
        if let Some(value) = value {
            if let Some(page) = PageId::from_cli(&value) {
                return page;
            }
        }
    }
    PageId::System
}

fn main() {
    env_logger::init();
    let initial_page = requested_page_from(std::env::args().skip(1));
    arke_ui::theme::set_dark(true);
    arke_ui::theme::set_accent(Some(0x4cc2ff));
    application()
        .with_assets(assets::Assets)
        .run(move |cx: &mut App| {
            if let Err(error) = cx.text_system().add_fonts(vec![Cow::Borrowed(
                include_bytes!("../assets/fonts/SegoeFluentIcons.ttf"),
            )]) {
                log::warn!("Segoe Fluent Icons konnte nicht geladen werden: {error}");
            }
            arke_ui::text_input::bind_keys(cx);
            let options = WindowOptions {
                window_bounds: Some(initial_window_bounds(cx)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Einstellungen".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                focus: true,
                app_id: Some("mica-settings-gpui".into()),
                window_min_size: Some(size(px(760.0), px(500.0))),
                window_decorations: Some(WindowDecorations::Server),
                icon: assets::window_icon_rgba().map(Arc::new),
                window_background: gpui::WindowBackgroundAppearance::Opaque,
                ..Default::default()
            };
            if let Err(error) = cx.open_window(options, |window, cx| {
                cx.new(|cx| SettingsApp::new(window, cx, initial_page))
            }) {
                log::error!("Fenster konnte nicht geöffnet werden: {error:#}");
                cx.quit();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::{parsed_restart_bounds, requested_page_from};
    use crate::model::PageId;

    #[test]
    fn page_argument_maps_to_the_requested_page() {
        let page = |args: &[&str]| requested_page_from(args.iter().map(|arg| (*arg).to_owned()));
        assert_eq!(page(&[]), PageId::System);
        assert_eq!(page(&["--page", "display"]), PageId::Display);
        assert_eq!(page(&["--page=credential-setup"]), PageId::CredentialSetup);
        assert_eq!(page(&["--page", "colors"]), PageId::Colors);
        assert_eq!(page(&["--page", "unknown"]), PageId::System);
        assert_eq!(page(&["--page"]), PageId::System);
    }

    #[test]
    fn restart_bounds_are_validated() {
        assert_eq!(parsed_restart_bounds("1423, 5, 1114, 1247"), Some([1423.0, 5.0, 1114.0, 1247.0]));
        assert_eq!(parsed_restart_bounds("1,2,3"), None);
        assert_eq!(parsed_restart_bounds("1,2,0,500"), None);
        assert_eq!(parsed_restart_bounds("NaN,2,300,500"), None);
        assert_eq!(parsed_restart_bounds("99999,2,300,500"), None);
    }
}
