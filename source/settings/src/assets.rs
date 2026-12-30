use std::{
    borrow::Cow,
    collections::HashMap,
    fs,
    path::Path,
    sync::{Arc, LazyLock, Mutex},
};

use gpui::{AssetSource, Image, ImageFormat, Result, SharedString};
use resvg::{tiny_skia, usvg};

use crate::PageId;

static SETTINGS_48: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Svg,
        include_bytes!("../assets/icons/settings-48.svg").to_vec(),
    ))
});
static SETTINGS_96: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Svg,
        include_bytes!("../assets/icons/settings-96.svg").to_vec(),
    ))
});
static DEVICE: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Jpeg,
        include_bytes!("../assets/device.jpg").to_vec(),
    ))
});
static ACCOUNT: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../assets/account.png").to_vec(),
    ))
});
macro_rules! card_asset {
    ($name:ident, $file:literal) => {
        static $name: LazyLock<Arc<Image>> = LazyLock::new(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!(concat!("../assets/cards/", $file)).to_vec(),
            ))
        });
    };
}

card_asset!(CARD_DISPLAY, "display.png");
card_asset!(CARD_SOUND, "sound.png");
card_asset!(CARD_NOTIFICATIONS, "notifications.png");
card_asset!(CARD_FOCUS, "focus.png");
card_asset!(CARD_POWER, "power.png");
card_asset!(CARD_STORAGE, "storage.png");
card_asset!(CARD_NEARBY, "nearby.png");
card_asset!(CARD_MULTITASKING, "multitasking.png");
card_asset!(CARD_ADVANCED, "advanced.png");

macro_rules! svg_card_asset {
    ($name:ident, $file:literal) => {
        static $name: LazyLock<Arc<Image>> = LazyLock::new(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                include_bytes!(concat!("../assets/cards/", $file)).to_vec(),
            ))
        });
    };
}

svg_card_asset!(CARD_HELP_ABOUT, "help-about.svg");
svg_card_asset!(CARD_EDIT_PASTE, "edit-paste.svg");
svg_card_asset!(CARD_EDIT_CLEAR_HISTORY, "edit-clear-history.svg");
svg_card_asset!(CARD_SCREENSHOT, "accessories-screenshot.svg");
svg_card_asset!(CARD_HWINFO, "hwinfo.svg");
svg_card_asset!(CARD_SYSTEM_MONITOR, "utilities-system-monitor.svg");
svg_card_asset!(CARD_LIST_ADD, "list-add.svg");
svg_card_asset!(CARD_INPUT_MOUSE, "input-mouse.svg");
svg_card_asset!(CARD_INPUT_TOUCHPAD, "input-touchpad.svg");
svg_card_asset!(CARD_AUDIO_SPEAKERS, "audio-speakers.svg");
svg_card_asset!(CARD_BLUETOOTH, "preferences-system-bluetooth.svg");

pub fn account_image() -> Arc<Image> {
    ACCOUNT.clone()
}

static THEME_ICONS: LazyLock<Mutex<HashMap<String, Option<Arc<Image>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Load an icon from the same active Breeze theme as the old QML icon provider.
/// Names are restricted to a single safe icon-name component; missing icons are
/// cached too, and symbolic variants are accepted like in the QML provider.
pub fn themed_icon(name: &str) -> Option<Arc<Image>> {
    themed_icon_sized(name, 22)
}

pub fn themed_icon_sized(name: &str, preferred: u32) -> Option<Arc<Image>> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return None;
    }
    let key = format!("{preferred}:{name}");
    let mut cache = THEME_ICONS.lock().unwrap_or_else(|error| error.into_inner());
    if let Some(image) = cache.get(&key) {
        return image.clone();
    }
    let sizes = [preferred, 22, 24, 32, 48, 64, 96, 128, 256];
    let categories = [
        "actions",
        "devices",
        "preferences",
        "status",
        "apps",
        "mimetypes",
        "categories",
        "emblems",
    ];
    let mut found = None;
    'outer: for size in sizes {
        for category in categories {
            for suffix in [".svg", "-symbolic.svg"] {
                let path = Path::new("/usr/share/icons/breeze-dark")
                    .join(category)
                    .join(size.to_string())
                    .join(format!("{name}{suffix}"));
                if let Ok(bytes) = fs::read(path) {
                    found = Some(Arc::new(Image::from_bytes(ImageFormat::Svg, bytes)));
                    break 'outer;
                }
            }
        }
    }
    cache.insert(key, found.clone());
    found
}

pub fn card_image(name: &str) -> Arc<Image> {
    match name {
        "display" => CARD_DISPLAY.clone(),
        "sound" => CARD_SOUND.clone(),
        "notifications" => CARD_NOTIFICATIONS.clone(),
        "focus" => CARD_FOCUS.clone(),
        "power" => CARD_POWER.clone(),
        "storage" => CARD_STORAGE.clone(),
        "nearby" => CARD_NEARBY.clone(),
        "multitasking" => CARD_MULTITASKING.clone(),
        "advanced" => CARD_ADVANCED.clone(),
        "help-about" => CARD_HELP_ABOUT.clone(),
        "edit-paste" => CARD_EDIT_PASTE.clone(),
        "edit-clear-history" => CARD_EDIT_CLEAR_HISTORY.clone(),
        "accessories-screenshot" => CARD_SCREENSHOT.clone(),
        "hwinfo" => CARD_HWINFO.clone(),
        "utilities-system-monitor" => CARD_SYSTEM_MONITOR.clone(),
        "list-add" => CARD_LIST_ADD.clone(),
        "input-mouse" => CARD_INPUT_MOUSE.clone(),
        "input-touchpad" => CARD_INPUT_TOUCHPAD.clone(),
        "audio-speakers" => CARD_AUDIO_SPEAKERS.clone(),
        "preferences-system-bluetooth" => CARD_BLUETOOTH.clone(),
        _ => themed_icon(name)
            .or_else(|| themed_icon("application-x-executable"))
            .unwrap_or_else(|| CARD_SCREENSHOT.clone()),
    }
}

pub fn settings_icon(large: bool) -> Arc<Image> {
    if large { SETTINGS_96.clone() } else { SETTINGS_48.clone() }
}

pub fn device_image() -> Arc<Image> {
    DEVICE.clone()
}

pub fn nav_source_size(logical: f32, scale: f32) -> u32 {
    (logical * scale.max(1.0)).round().clamp(16.0, 32.0) as u32
}

fn nav_file(page: PageId) -> Option<&'static str> {
    match page {
        PageId::System => Some("system.png"),
        PageId::Bluetooth => Some("bluetooth.png"),
        PageId::Network => Some("network.png"),
        PageId::Personalization => Some("personalization.png"),
        PageId::Apps => Some("apps.png"),
        PageId::Accounts => Some("accounts.png"),
        PageId::TimeLanguage => Some("time-language.png"),
        PageId::Gaming => Some("gaming.png"),
        PageId::Accessibility => Some("accessibility.png"),
        PageId::Privacy => Some("privacy.png"),
        PageId::Updates => Some("updates.png"),
        _ => None,
    }
}

pub fn nav_image(page: PageId, logical: f32, scale: f32) -> Arc<Image> {
    if page == PageId::About {
        return settings_icon(logical >= 48.0);
    }
    let section = page.section();
    let Some(file) = nav_file(section) else {
        return settings_icon(false);
    };
    let requested = nav_source_size(logical, scale);
    crate::nav_scaled::image(file, requested).unwrap_or_else(|| settings_icon(false))
}

#[cfg(test)]
mod tests {
    use super::nav_source_size;

    #[test]
    fn navigation_sources_match_logical_size_and_scale() {
        assert_eq!(nav_source_size(20.0, 1.0), 20);
        assert_eq!(nav_source_size(20.0, 1.25), 25);
        assert_eq!(nav_source_size(18.0, 1.25), 23);
        assert_eq!(nav_source_size(28.0, 1.25), 32);
    }
}

const NAV_FILES: &[(&str, &[u8])] = &[
    ("system.png", include_bytes!("../assets/nav/system.png")),
    ("bluetooth.png", include_bytes!("../assets/nav/bluetooth.png")),
    ("network.png", include_bytes!("../assets/nav/network.png")),
    ("personalization.png", include_bytes!("../assets/nav/personalization.png")),
    ("apps.png", include_bytes!("../assets/nav/apps.png")),
    ("accounts.png", include_bytes!("../assets/nav/accounts.png")),
    ("time-language.png", include_bytes!("../assets/nav/time-language.png")),
    ("gaming.png", include_bytes!("../assets/nav/gaming.png")),
    ("accessibility.png", include_bytes!("../assets/nav/accessibility.png")),
    ("privacy.png", include_bytes!("../assets/nav/privacy.png")),
    ("updates.png", include_bytes!("../assets/nav/updates.png")),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match path {
            "icons/settings-48.svg" => {
                return Ok(Some(Cow::Borrowed(include_bytes!("../assets/icons/settings-48.svg"))));
            }
            "icons/settings-96.svg" => {
                return Ok(Some(Cow::Borrowed(include_bytes!("../assets/icons/settings-96.svg"))));
            }
            _ => {}
        }
        if let Some(name) = path.strip_prefix("nav/") {
            return Ok(NAV_FILES
                .iter()
                .find(|(candidate, _)| *candidate == name)
                .map(|(_, bytes)| Cow::Borrowed(*bytes)));
        }
        arke_ui::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut files = vec![
            SharedString::from("icons/settings-48.svg"),
            SharedString::from("icons/settings-96.svg"),
        ];
        files.extend(NAV_FILES.iter().map(|(name, _)| SharedString::from(format!("nav/{name}"))));
        files.extend(arke_ui::assets::Assets.list(path)?);
        Ok(files.into_iter().filter(|candidate| candidate.starts_with(path)).collect())
    }
}

/// X11 expects a straight-alpha RGBA image. tiny-skia stores premultiplied alpha.
pub fn window_icon_rgba() -> Option<::image::RgbaImage> {
    let tree = usvg::Tree::from_data(
        include_bytes!("../assets/icons/settings-96.svg"),
        &usvg::Options::default(),
    )
    .ok()?;
    let extent = tree.size().width().max(tree.size().height());
    if extent <= 0.0 {
        return None;
    }
    let mut pixmap = tiny_skia::Pixmap::new(96, 96)?;
    let scale = 96.0 / extent;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let bytes: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect();
    ::image::RgbaImage::from_raw(96, 96, bytes)
}
