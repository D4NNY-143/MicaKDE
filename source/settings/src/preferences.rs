#![allow(dead_code)]

//! Preferences persistence for the Mica settings app.
//!
//! The shell file is QSettings-style INI at `Mica/mica-shell.conf`; the
//! compositor file is flat `key=value` data at `mica/mica.conf`. Both are
//! resolved beneath `XDG_CONFIG_HOME` (or `~/.config`). No raw configuration
//! document is exposed or logged: unrelated compositor keys never enter the
//! public state. Socket paths are derived only from a runtime directory and a
//! validated display name; callers cannot supply an arbitrary path or command.

use serde_json::Value;
use std::{
    collections::{BTreeSet, HashMap},
    env,
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{OpenOptionsExt, PermissionsExt},
        net::UnixStream,
    },
    path::{Path, PathBuf},
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

pub const DEFAULT_WALLPAPER: &str = ":/mica/images/mica_splash_169.svg";
pub const DEFAULT_ACCENT: &str = "#5b8cff";
pub const NIGHT_TEMPERATURE_DEFAULT: i32 = 5000;
pub const NIGHT_TEMPERATURE_MIN: i32 = 1700;
pub const NIGHT_TEMPERATURE_MAX: i32 = 6500;

const SOCKET_TIMEOUT: Duration = Duration::from_millis(200);
const MAX_SOCKET_REPLY: u64 = 64 * 1024;
const COMPOSITOR_HEADER: &str = "# Mica settings (written by the Settings app)";

macro_rules! string_enum {
    ($name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($variant),+ }

        impl $name {
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text),+ }
            }
        }

        impl FromStr for $name {
            type Err = String;
            fn from_str(value: &str) -> Result<Self, Self::Err> {
                match value {
                    $($text => Ok(Self::$variant),)+
                    _ => Err(format!(
                        "invalid {} {:?}; expected one of: {}",
                        stringify!($name), value, [$($text),+].join(", ")
                    )),
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(self.as_str())
            }
        }
    };
}

string_enum!(TaskbarAlignment { Center => "center", Left => "left" });
string_enum!(Theme { Dark => "dark", Light => "light" });
string_enum!(Language {
    System => "", German => "de", English => "en", Spanish => "es",
    French => "fr", Italian => "it"
});
string_enum!(SecretBackend { Gnome => "gnome", Kwallet => "kwallet" });
string_enum!(NightSchedule { No => "no", Sunset => "sunset", Hours => "hours" });
string_enum!(ColorFilterKind {
    Grayscale => "grayscale", Deuteranopia => "deuteranopia",
    Protanopia => "protanopia", Tritanopia => "tritanopia"
});
string_enum!(MouseButton { Left => "left", Right => "right" });
string_enum!(TouchpadGesture { App => "app", Desktop => "desktop", No => "no" });
string_enum!(VrrMode { No => "no", Games => "games", Always => "always" });
string_enum!(DirectScanout { Auto => "auto", No => "no" });

impl Default for TaskbarAlignment { fn default() -> Self { Self::Center } }
impl Default for Theme { fn default() -> Self { Self::Dark } }
impl Default for Language { fn default() -> Self { Self::System } }
impl Default for SecretBackend { fn default() -> Self { Self::Kwallet } }
impl Default for NightSchedule { fn default() -> Self { Self::No } }
impl Default for ColorFilterKind { fn default() -> Self { Self::Grayscale } }
impl Default for MouseButton { fn default() -> Self { Self::Left } }
impl Default for TouchpadGesture { fn default() -> Self { Self::App } }
impl Default for VrrMode { fn default() -> Self { Self::Games } }
impl Default for DirectScanout { fn default() -> Self { Self::Auto } }

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyboardLayout {
    pub layout: String,
    pub variant: String,
}

impl KeyboardLayout {
    pub fn new(layout: impl Into<String>, variant: impl Into<String>) -> Self {
        Self { layout: layout.into(), variant: variant.into() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccessibilityState {
    pub magnifier: bool,
    pub has_touchpad: bool,
    pub sunset: String,
    pub sunrise: String,
}

/// Live compositor policy, queried separately from the persisted preferences.
/// `env_disabled` is the old app's `Prefs.scanoutOverridden` (`MICA_SCANOUT=0`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScanoutPolicy {
    pub env_disabled: bool,
}

fn parse_scanout_policy(reply: &str) -> Result<ScanoutPolicy, String> {
    let value: Value = serde_json::from_str(reply.trim())
        .map_err(|error| format!("invalid scanout-policy JSON: {error}"))?;
    let object = value.as_object()
        .ok_or_else(|| "scanout-policy reply is not a JSON object".to_string())?;
    let env_disabled = object.get("envDisabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| "scanout-policy reply has no boolean envDisabled".to_string())?;
    Ok(ScanoutPolicy { env_disabled })
}

/// All public read state. `Default` is the no-file state and performs no I/O.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub wallpaper: String,
    pub recent_wallpapers: Vec<String>,
    pub accent: String,
    pub app_theme: Theme,
    pub shell_theme: Theme,
    pub do_not_disturb: bool,
    pub clipboard_history: bool,
    pub taskbar_alignment: TaskbarAlignment,
    pub task_view: bool,
    pub taskbar_all_screens: bool,
    pub show_desktop_corner: bool,
    pub end_task: bool,
    pub screen_off_minutes: i32,
    pub lock_on_idle: bool,
    pub language: Language,
    pub secret_backend: SecretBackend,
    pub secret_backend_configured: bool,
    pub keyboard_layouts: Vec<KeyboardLayout>,
    pub repeat_delay: i32,
    pub repeat_rate: i32,
    pub night_light: bool,
    pub night_temperature: i32,
    pub night_nvidia_fix: bool,
    pub night_schedule: NightSchedule,
    pub night_from: String,
    pub night_to: String,
    pub tearing: bool,
    pub vrr: VrrMode,
    pub direct_scanout: DirectScanout,
    pub magnifier: bool,
    pub magnifier_step: i32,
    pub has_touchpad: bool,
    pub sunset: String,
    pub sunrise: String,
    pub live_accessibility: bool,
    pub color_filter_enabled: bool,
    pub color_filter_kind: ColorFilterKind,
    pub color_filter_shortcut: bool,
    pub sticky_keys: bool,
    pub animation_effects: bool,
    pub animation_duration: i32,
    pub mouse_speed: i32,
    pub mouse_precision: bool,
    pub mouse_primary_button: MouseButton,
    pub mouse_scroll_lines: i32,
    pub touchpad: bool,
    pub touchpad_with_mouse: bool,
    pub touchpad_speed: i32,
    pub touchpad_tap: bool,
    pub touchpad_natural_scroll: bool,
    pub touchpad_three_fingers: TouchpadGesture,
    pub touchpad_four_fingers: TouchpadGesture,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            wallpaper: DEFAULT_WALLPAPER.into(),
            recent_wallpapers: Vec::new(),
            accent: DEFAULT_ACCENT.into(),
            app_theme: Theme::Dark,
            shell_theme: Theme::Dark,
            do_not_disturb: false,
            clipboard_history: false,
            taskbar_alignment: TaskbarAlignment::Center,
            task_view: true,
            taskbar_all_screens: true,
            show_desktop_corner: true,
            end_task: true,
            screen_off_minutes: 10,
            lock_on_idle: true,
            language: Language::System,
            secret_backend: SecretBackend::Kwallet,
            secret_backend_configured: false,
            keyboard_layouts: Vec::new(),
            repeat_delay: 400,
            repeat_rate: 30,
            night_light: false,
            night_temperature: NIGHT_TEMPERATURE_DEFAULT,
            night_nvidia_fix: false,
            night_schedule: NightSchedule::No,
            night_from: "21:00".into(),
            night_to: "07:00".into(),
            tearing: true,
            vrr: VrrMode::Games,
            direct_scanout: DirectScanout::Auto,
            magnifier: false,
            magnifier_step: 100,
            has_touchpad: false,
            sunset: String::new(),
            sunrise: String::new(),
            live_accessibility: false,
            color_filter_enabled: false,
            color_filter_kind: ColorFilterKind::Grayscale,
            color_filter_shortcut: false,
            sticky_keys: false,
            animation_effects: true,
            animation_duration: 100,
            mouse_speed: 10,
            mouse_precision: true,
            mouse_primary_button: MouseButton::Left,
            mouse_scroll_lines: 3,
            touchpad: true,
            touchpad_with_mouse: true,
            touchpad_speed: 10,
            touchpad_tap: true,
            touchpad_natural_scroll: true,
            touchpad_three_fingers: TouchpadGesture::App,
            touchpad_four_fingers: TouchpadGesture::Desktop,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigPaths {
    shell: PathBuf,
    compositor: PathBuf,
}

impl ConfigPaths {
    pub fn new(config_home: impl Into<PathBuf>) -> Self {
        let config_home = config_home.into();
        Self {
            shell: config_home.join("Mica/mica-shell.conf"),
            compositor: config_home.join("mica/mica.conf"),
        }
    }

    pub fn from_env() -> Result<Self, String> {
        let xdg = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| !path.as_os_str().is_empty() && path.is_absolute());
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|path| !path.as_os_str().is_empty() && path.is_absolute());
        let config_home = xdg
            .or_else(|| home.map(|home| home.join(".config")))
            .ok_or_else(|| "neither an absolute XDG_CONFIG_HOME nor an absolute HOME is set".to_string())?;
        Ok(Self::new(config_home))
    }

    pub fn shell_path(&self) -> &Path { &self.shell }
    pub fn compositor_path(&self) -> &Path { &self.compositor }
}

#[derive(Clone, Debug)]
struct SocketEndpoints {
    compositor: PathBuf,
    shell: PathBuf,
}

impl SocketEndpoints {
    fn new(runtime_dir: &Path, display: &str) -> Result<Self, String> {
        if !runtime_dir.is_absolute() {
            return Err("XDG_RUNTIME_DIR must be an absolute path".into());
        }
        validate_display(display)?;
        Ok(Self {
            compositor: runtime_dir.join(format!("mica-{display}.sock")),
            shell: runtime_dir.join(format!("mica-shell-{display}.sock")),
        })
    }

    fn from_env() -> Result<Self, String> {
        let runtime = env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .ok_or_else(|| "XDG_RUNTIME_DIR is not set".to_string())?;
        let display = env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".into());
        let display = if display.is_empty() { "wayland-0" } else { display.as_str() };
        Self::new(&runtime, display)
    }
}

fn validate_display(display: &str) -> Result<(), String> {
    let valid = !display.is_empty()
        && display != "."
        && display != ".."
        && display.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
        });
    if valid { Ok(()) } else { Err("WAYLAND_DISPLAY must be one non-empty safe path component".into()) }
}

/// File and socket context for loading and writing preferences.
/// `new` is file-only; compositor actions on it fail before writing.
#[derive(Clone, Debug)]
pub struct PreferencesStore {
    paths: ConfigPaths,
    sockets: Option<SocketEndpoints>,
    socket_error: Option<String>,
}

impl PreferencesStore {
    pub fn new(config_home: impl Into<PathBuf>) -> Self {
        Self {
            paths: ConfigPaths::new(config_home),
            sockets: None,
            socket_error: Some("no compositor runtime was configured; use with_runtime or from_env".into()),
        }
    }

    pub fn with_runtime(
        config_home: impl Into<PathBuf>,
        runtime_dir: impl Into<PathBuf>,
        display: &str,
    ) -> Result<Self, String> {
        let runtime_dir = runtime_dir.into();
        let sockets = SocketEndpoints::new(&runtime_dir, display)?;
        Ok(Self { paths: ConfigPaths::new(config_home), sockets: Some(sockets), socket_error: None })
    }

    pub fn from_env() -> Result<Self, String> {
        let paths = ConfigPaths::from_env()?;
        match SocketEndpoints::from_env() {
            Ok(sockets) => Ok(Self { paths, sockets: Some(sockets), socket_error: None }),
            Err(error) => Ok(Self { paths, sockets: None, socket_error: Some(error) }),
        }
    }

    pub fn paths(&self) -> &ConfigPaths { &self.paths }

    /// Accessibility is best-effort: socket and JSON errors do not fail load.
    pub fn load(&self) -> Result<Preferences, String> {
        let mut preferences = Preferences::load_from(&self.paths)?;
        if self.sockets.is_some() {
            if let Ok(state) = self.query_accessibility() {
                preferences.apply_accessibility(state);
            }
        }
        Ok(preferences)
    }

    pub fn reload(&self, preferences: &mut Preferences) -> Result<(), String> {
        *preferences = self.load()?;
        Ok(())
    }

    pub fn query_accessibility(&self) -> Result<AccessibilityState, String> {
        let sockets = self.endpoints()?;
        let reply = socket_query(&sockets.compositor, b"accessibility\n")?;
        let value: Value = serde_json::from_str(reply.trim())
            .map_err(|error| format!("invalid accessibility JSON: {error}"))?;
        let object = value.as_object()
            .ok_or_else(|| "accessibility reply is not a JSON object".to_string())?;
        Ok(AccessibilityState {
            magnifier: object.get("magnifier").and_then(Value::as_bool).unwrap_or(false),
            has_touchpad: object.get("touchpad").and_then(Value::as_bool).unwrap_or(false),
            sunset: object.get("sunset").and_then(Value::as_str).unwrap_or("").to_string(),
            sunrise: object.get("sunrise").and_then(Value::as_str).unwrap_or("").to_string(),
        })
    }

    /// Reads the process-level scanout override. This is deliberately not
    /// guessed from the config file: the old app queries the compositor because
    /// Settings may not inherit its environment.
    pub fn query_scanout_policy(&self) -> Result<ScanoutPolicy, String> {
        let sockets = self.endpoints()?;
        let reply = socket_query(&sockets.compositor, b"scanout-policy\n")?;
        parse_scanout_policy(&reply)
    }

    /// Validates and applies one action. Every valid file action is an explicit
    /// write, including writing a default value. If reload fails after the
    /// atomic rename, state is updated and the error says the change committed.
    pub fn apply(&self, preferences: &mut Preferences, action: PrefsAction) -> Result<(), String> {
        let action = normalize_action(action)?;
        match plan_for(&action, preferences) {
            WritePlan::Shell { section, key, value } => {
                write_shell_change(self.paths.shell_path(), section, key, &value)?;
                update_state(preferences, &action);
                Ok(())
            }
            WritePlan::ShellBatch { section, changes } => {
                write_shell_changes(self.paths.shell_path(), section, &changes)?;
                update_state(preferences, &action);
                Ok(())
            }
            WritePlan::Compositor(changes) => {
                // Do not connect until after rename: failed writes never reload.
                let sockets = self.endpoints()?.clone();
                write_compositor_changes(self.paths.compositor_path(), &changes)?;
                update_state(preferences, &action);
                send_command(&sockets.compositor, reload_config_message()).map_err(|error| {
                    format!(
                        "{error}; the compositor change was committed to {} but reload-config could not be sent",
                        self.paths.compositor_path().display()
                    )
                })
            }
            WritePlan::Magnifier(on) => {
                let sockets = self.endpoints()?;
                send_command(&sockets.compositor, magnifier_message(on))?;
                update_state(preferences, &action);
                Ok(())
            }
        }
    }

    /// Separate fixed shell-socket operation; never used for file writes.
    pub fn clear_clipboard(&self) -> Result<(), String> {
        let sockets = self.endpoints()?;
        send_command(&sockets.shell, b"clipboard-clear\n")
    }

    fn endpoints(&self) -> Result<&SocketEndpoints, String> {
        self.sockets.as_ref().ok_or_else(|| {
            self.socket_error.clone().unwrap_or_else(|| "compositor socket is unavailable".into())
        })
    }
}

/// Installierte Hintergrundbilder aus den XDG-Datenverzeichnissen. Wie die
/// alte App werden lose Bilder und KDE-Pakete gelesen; als kompatible
/// Erweiterung werden auch flache Themenordner berücksichtigt.
pub fn system_wallpapers() -> Result<Vec<String>, String> {
    let mut data_homes = Vec::new();
    if let Some(path) = env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|path| path.is_absolute()) {
        data_homes.push(path);
    } else if let Some(home) = env::var_os("HOME").map(PathBuf::from).filter(|path| path.is_absolute()) {
        data_homes.push(home.join(".local/share"));
    }
    let data_dirs = env::var_os("XDG_DATA_DIRS")
        .map(|value| env::split_paths(&value).filter(|path| path.is_absolute()).collect::<Vec<_>>())
        .filter(|paths| !paths.is_empty())
        .unwrap_or_else(|| vec![PathBuf::from("/usr/local/share"), PathBuf::from("/usr/share")]);
    let mut roots = Vec::new();
    for base in data_homes.into_iter().chain(data_dirs) {
        roots.push(base.join("wallpapers"));
        roots.push(base.join("backgrounds"));
    }
    discover_system_wallpapers(&roots)
}

fn wallpaper_image_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| {
                matches!(
                    extension.to_ascii_lowercase().as_str(),
                    "jpg" | "jpeg" | "png" | "webp" | "svg"
                )
            })
            .unwrap_or(false)
}

fn wallpaper_images_in(directory: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{} could not be read: {error}", directory.display())),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("{}: {error}", directory.display()))?;
        let path = entry.path();
        if wallpaper_image_file(&path) {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

fn wallpaper_area(path: &Path) -> u64 {
    let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else { return 0; };
    let Some((width, height)) = stem.split_once('x') else { return 0; };
    width
        .parse::<u64>()
        .ok()
        .zip(height.parse::<u64>().ok())
        .map(|(width, height)| width.saturating_mul(height))
        .unwrap_or(0)
}

fn discover_system_wallpapers(roots: &[PathBuf]) -> Result<Vec<String>, String> {
    let mut seen = BTreeSet::new();
    let mut output = Vec::new();
    let push = |path: PathBuf, output: &mut Vec<String>, seen: &mut BTreeSet<String>| -> Result<(), String> {
        let value = path
            .to_str()
            .ok_or_else(|| format!("wallpaper path is not valid UTF-8: {}", path.display()))?
            .to_owned();
        if seen.insert(value.clone()) {
            output.push(value);
        }
        Ok(())
    };
    for root in roots {
        let entries = match fs::read_dir(root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("{} could not be read: {error}", root.display())),
        };
        let mut entries = entries.collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("{}: {error}", root.display()))?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                let packaged = wallpaper_images_in(&path.join("contents/images"))?;
                if let Some(largest) = packaged.into_iter().max_by_key(|path| wallpaper_area(path)) {
                    push(largest, &mut output, &mut seen)?;
                } else {
                    for image in wallpaper_images_in(&path)? {
                        push(image, &mut output, &mut seen)?;
                    }
                }
            } else if wallpaper_image_file(&path) {
                push(path, &mut output, &mut seen)?;
            }
        }
    }
    Ok(output)
}

impl Preferences {
    /// File-only load with no environment or socket access.
    pub fn load_from(paths: &ConfigPaths) -> Result<Self, String> {
        let mut preferences = Self::default();
        if let Some(text) = read_optional(paths.shell_path())? {
            let ini = IniValues::parse(&text)?;
            preferences.read_shell(&ini)?;
        }
        if let Some(text) = read_optional(paths.compositor_path())? {
            let flat = FlatConfig::parse(&text);
            preferences.read_compositor(&flat);
        }
        Ok(preferences)
    }

    fn apply_accessibility(&mut self, state: AccessibilityState) {
        self.magnifier = state.magnifier;
        self.has_touchpad = state.has_touchpad;
        self.sunset = state.sunset;
        self.sunrise = state.sunrise;
        self.live_accessibility = true;
    }

    fn read_shell(&mut self, ini: &IniValues) -> Result<(), String> {
        let wallpaper = ini.string("appearance", "wallpaper")?.unwrap_or_default();
        if !wallpaper.is_empty() && (wallpaper.starts_with(':') || Path::new(&wallpaper).exists()) {
            self.wallpaper = wallpaper;
        }
        self.recent_wallpapers = ini.list("appearance", "recentWallpapers")?.unwrap_or_default();
        let accent = ini.string("appearance", "accent")?.unwrap_or_default();
        if !accent.is_empty() { self.accent = accent; }
        self.app_theme = ini.string("appearance", "appTheme")?
            .as_deref().and_then(|value| Theme::from_str(value).ok()).unwrap_or(Theme::Dark);
        self.shell_theme = ini.string("appearance", "shellTheme")?
            .as_deref().and_then(|value| Theme::from_str(value).ok()).unwrap_or(Theme::Dark);
        self.do_not_disturb = ini.boolean("notifications", "doNotDisturb")?.unwrap_or(false);
        self.clipboard_history = ini.boolean("clipboard", "history")?.unwrap_or(false);
        self.taskbar_alignment = ini.string("taskbar", "alignment")?
            .as_deref().and_then(|value| TaskbarAlignment::from_str(value).ok())
            .unwrap_or(TaskbarAlignment::Center);
        self.task_view = ini.boolean("taskbar", "taskView")?.unwrap_or(true);
        self.taskbar_all_screens = ini.boolean("taskbar", "allScreens")?.unwrap_or(true);
        self.show_desktop_corner = ini.boolean("taskbar", "showDesktopCorner")?.unwrap_or(true);
        self.end_task = ini.boolean("taskbar", "endTask")?.unwrap_or(true);
        Ok(())
    }

    fn read_compositor(&mut self, flat: &FlatConfig) {
        self.screen_off_minutes = flat_number(flat, "screen-off", 10);
        self.lock_on_idle = match flat.get("lock-on-idle") {
            None => true,
            Some(value) => value != "0" && value != "no",
        };
        self.language = flat_enum(flat, "language", Language::System);
        let backend = flat.get("secret-backend");
        self.secret_backend_configured = matches!(backend, Some("gnome" | "kwallet"));
        self.secret_backend = if backend == Some("gnome") { SecretBackend::Gnome } else { SecretBackend::Kwallet };
        self.keyboard_layouts = parse_keyboard_layouts(
            flat.get("keyboard-layout").unwrap_or(""),
            flat.get("keyboard-variant").unwrap_or(""),
        );
        self.repeat_delay = flat_number(flat, "keyboard-repeat-delay", 400);
        self.repeat_rate = flat_number(flat, "keyboard-repeat-rate", 30);
        self.night_light = flat_flag(flat, "night-light", false);
        self.night_temperature = parse_night_temperature(
            flat.get("night-light-temperature"),
            flat.get("night-light-strength"),
        );
        self.night_nvidia_fix = flat_flag(flat, "night-light-nvidia-fix", false);
        self.night_schedule = flat_enum(flat, "night-light-schedule", NightSchedule::No);
        self.night_from = flat.get("night-light-from").unwrap_or("21:00").to_string();
        self.night_to = flat.get("night-light-to").unwrap_or("07:00").to_string();
        self.tearing = flat_flag(flat, "tearing", true);
        self.vrr = flat_enum(flat, "variable-refresh", VrrMode::Games);
        // "yes" is a compatibility alias for "auto"; every value other than
        // "no" has the old setter's automatic behavior.
        self.direct_scanout = match flat.get("direct-scanout") {
            Some("no") => DirectScanout::No,
            _ => DirectScanout::Auto,
        };
        self.magnifier_step = flat_number(flat, "magnifier-step", 100);
        self.color_filter_enabled = flat_flag(flat, "color-filters", false);
        self.color_filter_kind = flat_enum(flat, "color-filter", ColorFilterKind::Grayscale);
        self.color_filter_shortcut = flat_flag(flat, "color-filters-shortcut", false);
        self.sticky_keys = flat_flag(flat, "sticky-keys", false);
        self.animation_effects = flat_flag(flat, "animation-effects", true);
        self.animation_duration = flat_number(flat, "animation-duration", 100).clamp(50, 300);
        self.mouse_speed = flat_number(flat, "mouse-speed", 10).clamp(1, 20);
        self.mouse_precision = flat_flag(flat, "mouse-precision", true);
        self.mouse_primary_button = flat_enum(flat, "mouse-primary-button", MouseButton::Left);
        self.mouse_scroll_lines = flat_number(flat, "mouse-scroll-lines", 3).clamp(1, 20);
        self.touchpad = flat_flag(flat, "touchpad", true);
        self.touchpad_with_mouse = flat_flag(flat, "touchpad-with-mouse", true);
        self.touchpad_speed = flat_number(flat, "touchpad-speed", 10).clamp(1, 20);
        self.touchpad_tap = flat_flag(flat, "touchpad-tap", true);
        self.touchpad_natural_scroll = flat_flag(flat, "touchpad-natural-scroll", true);
        self.touchpad_three_fingers = flat_enum(flat, "touchpad-three-fingers", TouchpadGesture::App);
        self.touchpad_four_fingers = flat_enum(flat, "touchpad-four-fingers", TouchpadGesture::Desktop);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrefsAction {
    Wallpaper(String),
    Accent(String),
    ThemeMode(Theme),
    AppTheme(Theme),
    ShellTheme(Theme),
    DoNotDisturb(bool),
    ClipboardHistory(bool),
    TaskbarAlignment(TaskbarAlignment),
    TaskView(bool),
    TaskbarAllScreens(bool),
    ShowDesktopCorner(bool),
    EndTask(bool),
    ScreenOffMinutes(i32),
    LockOnIdle(bool),
    Language(Language),
    SecretBackend(SecretBackend),
    KeyboardLayouts(Vec<KeyboardLayout>),
    RepeatDelay(i32),
    RepeatRate(i32),
    NightLight(bool),
    NightTemperature(i32),
    NightNvidiaFix(bool),
    NightSchedule(NightSchedule),
    NightFrom(String),
    NightTo(String),
    Tearing(bool),
    Vrr(VrrMode),
    DirectScanout(DirectScanout),
    Magnifier(bool),
    MagnifierStep(i32),
    ColorFilter(bool),
    ColorFilterKind(ColorFilterKind),
    ColorFilterShortcut(bool),
    StickyKeys(bool),
    AnimationEffects(bool),
    AnimationDuration(i32),
    MouseSpeed(i32),
    MousePrecision(bool),
    MousePrimaryButton(MouseButton),
    MouseScrollLines(i32),
    Touchpad(bool),
    TouchpadWithMouse(bool),
    TouchpadSpeed(i32),
    TouchpadTap(bool),
    TouchpadNaturalScroll(bool),
    TouchpadThreeFingers(TouchpadGesture),
    TouchpadFourFingers(TouchpadGesture),
}

enum WritePlan {
    Shell { section: &'static str, key: &'static str, value: String },
    ShellBatch { section: &'static str, changes: Vec<(&'static str, String)> },
    Compositor(Vec<(&'static str, String)>),
    Magnifier(bool),
}

fn yes_no(value: bool) -> &'static str { if value { "yes" } else { "no" } }
fn shell_bool(value: bool) -> &'static str { if value { "true" } else { "false" } }

fn plan_for(action: &PrefsAction, current: &Preferences) -> WritePlan {
    use PrefsAction as A;
    let shell = |section, key, value: String| WritePlan::Shell { section, key, value };
    let compositor = |key, value: String| WritePlan::Compositor(vec![(key, value)]);
    match action {
        A::Wallpaper(path) => {
            let stored = if path.starts_with(':') { String::new() } else { path.clone() };
            let recent = updated_recent_wallpapers(&current.recent_wallpapers, path);
            WritePlan::ShellBatch {
                section: "appearance",
                changes: vec![
                    ("wallpaper", encode_ini_value(&stored)),
                    ("recentWallpapers", encode_ini_list(&recent)),
                ],
            }
        }
        A::Accent(value) => shell("appearance", "accent", encode_ini_value(value)),
        A::ThemeMode(value) => WritePlan::ShellBatch {
            section: "appearance",
            changes: vec![
                ("shellTheme", value.as_str().into()),
                ("appTheme", value.as_str().into()),
            ],
        },
        A::AppTheme(value) => shell("appearance", "appTheme", value.as_str().into()),
        A::ShellTheme(value) => shell("appearance", "shellTheme", value.as_str().into()),
        A::DoNotDisturb(value) => shell("notifications", "doNotDisturb", shell_bool(*value).into()),
        A::ClipboardHistory(value) => shell("clipboard", "history", shell_bool(*value).into()),
        A::TaskbarAlignment(value) => shell("taskbar", "alignment", value.as_str().into()),
        A::TaskView(value) => shell("taskbar", "taskView", shell_bool(*value).into()),
        A::TaskbarAllScreens(value) => shell("taskbar", "allScreens", shell_bool(*value).into()),
        A::ShowDesktopCorner(value) => shell("taskbar", "showDesktopCorner", shell_bool(*value).into()),
        A::EndTask(value) => shell("taskbar", "endTask", shell_bool(*value).into()),
        A::ScreenOffMinutes(value) => compositor("screen-off", value.to_string()),
        A::LockOnIdle(value) => compositor("lock-on-idle", yes_no(*value).into()),
        A::Language(value) => compositor("language", value.as_str().into()),
        A::SecretBackend(value) => compositor("secret-backend", value.as_str().into()),
        A::KeyboardLayouts(value) => {
            let (layouts, variants) = format_keyboard_layouts(value);
            WritePlan::Compositor(vec![("keyboard-layout", layouts), ("keyboard-variant", variants)])
        }
        A::RepeatDelay(value) => compositor("keyboard-repeat-delay", value.to_string()),
        A::RepeatRate(value) => compositor("keyboard-repeat-rate", value.to_string()),
        A::NightLight(value) => compositor("night-light", yes_no(*value).into()),
        A::NightTemperature(value) => compositor("night-light-temperature", value.to_string()),
        A::NightNvidiaFix(value) => compositor("night-light-nvidia-fix", yes_no(*value).into()),
        A::NightSchedule(value) => compositor("night-light-schedule", value.as_str().into()),
        A::NightFrom(value) => compositor("night-light-from", value.clone()),
        A::NightTo(value) => compositor("night-light-to", value.clone()),
        A::Tearing(value) => compositor("tearing", yes_no(*value).into()),
        A::Vrr(value) => compositor("variable-refresh", value.as_str().into()),
        A::DirectScanout(value) => compositor("direct-scanout", value.as_str().into()),
        A::Magnifier(value) => WritePlan::Magnifier(*value),
        A::MagnifierStep(value) => compositor("magnifier-step", value.to_string()),
        A::ColorFilter(value) => compositor("color-filters", yes_no(*value).into()),
        A::ColorFilterKind(value) => compositor("color-filter", value.as_str().into()),
        A::ColorFilterShortcut(value) => compositor("color-filters-shortcut", yes_no(*value).into()),
        A::StickyKeys(value) => compositor("sticky-keys", yes_no(*value).into()),
        A::AnimationEffects(value) => compositor("animation-effects", yes_no(*value).into()),
        A::AnimationDuration(value) => compositor("animation-duration", value.to_string()),
        A::MouseSpeed(value) => compositor("mouse-speed", value.to_string()),
        A::MousePrecision(value) => compositor("mouse-precision", yes_no(*value).into()),
        A::MousePrimaryButton(value) => compositor("mouse-primary-button", value.as_str().into()),
        A::MouseScrollLines(value) => compositor("mouse-scroll-lines", value.to_string()),
        A::Touchpad(value) => compositor("touchpad", yes_no(*value).into()),
        A::TouchpadWithMouse(value) => compositor("touchpad-with-mouse", yes_no(*value).into()),
        A::TouchpadSpeed(value) => compositor("touchpad-speed", value.to_string()),
        A::TouchpadTap(value) => compositor("touchpad-tap", yes_no(*value).into()),
        A::TouchpadNaturalScroll(value) => compositor("touchpad-natural-scroll", yes_no(*value).into()),
        A::TouchpadThreeFingers(value) => compositor("touchpad-three-fingers", value.as_str().into()),
        A::TouchpadFourFingers(value) => compositor("touchpad-four-fingers", value.as_str().into()),
    }
}

fn normalize_action(action: PrefsAction) -> Result<PrefsAction, String> {
    use PrefsAction as A;
    Ok(match action {
        A::Wallpaper(value) => A::Wallpaper(validate_wallpaper(value)?),
        A::Accent(value) => A::Accent(validate_accent(value)?),
        A::ScreenOffMinutes(value) => A::ScreenOffMinutes(value.max(0)),
        A::RepeatDelay(value) => A::RepeatDelay(value.clamp(100, 2000)),
        A::RepeatRate(value) => A::RepeatRate(value.clamp(1, 100)),
        A::NightTemperature(value) => A::NightTemperature(normalize_temperature(value)),
        A::NightFrom(value) => { validate_hhmm(&value)?; A::NightFrom(value) }
        A::NightTo(value) => { validate_hhmm(&value)?; A::NightTo(value) }
        // preferences.cpp passed this through unchanged. The compositor, not
        // the old Settings setter, applies its own 25..400 boundary.
        A::MagnifierStep(value) => A::MagnifierStep(value),
        A::AnimationDuration(value) => A::AnimationDuration(value.clamp(50, 300)),
        A::MouseSpeed(value) => A::MouseSpeed(value.clamp(1, 20)),
        A::MouseScrollLines(value) => A::MouseScrollLines(value.clamp(1, 20)),
        A::TouchpadSpeed(value) => A::TouchpadSpeed(value.clamp(1, 20)),
        A::KeyboardLayouts(value) => A::KeyboardLayouts(normalize_layouts(value)?),
        other => other,
    })
}

fn validate_wallpaper(value: String) -> Result<String, String> {
    if value.is_empty() || value.chars().any(|character| character.is_control()) {
        return Err("invalid wallpaper path".into());
    }
    if value.starts_with(':') {
        return Ok(value);
    }
    let path = Path::new(&value);
    if !path.is_absolute() || !path.is_file() {
        return Err(format!("wallpaper is not an existing absolute file: {value}"));
    }
    Ok(value)
}

fn validate_accent(value: String) -> Result<String, String> {
    let bytes = value.as_bytes();
    if bytes.len() != 7
        || bytes[0] != b'#'
        || !bytes[1..].iter().all(u8::is_ascii_hexdigit)
    {
        return Err(format!("invalid accent color {value:?}; expected #RRGGBB"));
    }
    Ok(value.to_ascii_lowercase())
}

fn updated_recent_wallpapers(current: &[String], path: &str) -> Vec<String> {
    let mut recent: Vec<String> = current
        .iter()
        .filter(|candidate| candidate.as_str() != path)
        .cloned()
        .collect();
    if !path.starts_with(':') {
        recent.insert(0, path.to_owned());
    }
    recent.truncate(5);
    recent
}

fn normalize_temperature(value: i32) -> i32 {
    (((i64::from(value) + 50) / 100) * 100)
        .clamp(i64::from(NIGHT_TEMPERATURE_MIN), i64::from(NIGHT_TEMPERATURE_MAX)) as i32
}

fn validate_hhmm(value: &str) -> Result<(), String> {
    let bytes = value.as_bytes();
    let valid = bytes.len() == 5 && bytes[2] == b':'
        && bytes[0].is_ascii_digit() && bytes[1].is_ascii_digit()
        && bytes[3].is_ascii_digit() && bytes[4].is_ascii_digit();
    if !valid { return Err(format!("invalid time {value:?}; expected HH:mm")); }
    let hour = value[0..2].parse::<u8>().unwrap_or(24);
    let minute = value[3..5].parse::<u8>().unwrap_or(60);
    if hour > 23 || minute > 59 {
        return Err(format!("invalid time {value:?}; expected 00:00 through 23:59"));
    }
    Ok(())
}

fn normalize_layouts(value: Vec<KeyboardLayout>) -> Result<Vec<KeyboardLayout>, String> {
    if value.len() > 4 { return Err("at most four keyboard layouts are supported".into()); }
    value.into_iter().map(|entry| {
        let layout = entry.layout.trim().to_string();
        let variant = entry.variant.trim().to_string();
        if layout.is_empty() { return Err("a keyboard layout cannot be empty".into()); }
        for (name, item) in [("layout", &layout), ("variant", &variant)] {
            if item.chars().any(|character| matches!(character, ',' | '\n' | '\r' | '\0')) {
                return Err(format!("keyboard {name} contains a comma, newline, or NUL"));
            }
        }
        Ok(KeyboardLayout { layout, variant })
    }).collect()
}

fn update_state(preferences: &mut Preferences, action: &PrefsAction) {
    use PrefsAction as A;
    match action {
        A::Wallpaper(path) => {
            preferences.recent_wallpapers =
                updated_recent_wallpapers(&preferences.recent_wallpapers, path);
            preferences.wallpaper = path.clone();
        }
        A::Accent(value) => preferences.accent = value.clone(),
        A::ThemeMode(value) => {
            preferences.app_theme = *value;
            preferences.shell_theme = *value;
        }
        A::AppTheme(value) => preferences.app_theme = *value,
        A::ShellTheme(value) => preferences.shell_theme = *value,
        A::DoNotDisturb(value) => preferences.do_not_disturb = *value,
        A::ClipboardHistory(value) => preferences.clipboard_history = *value,
        A::TaskbarAlignment(value) => preferences.taskbar_alignment = *value,
        A::TaskView(value) => preferences.task_view = *value,
        A::TaskbarAllScreens(value) => preferences.taskbar_all_screens = *value,
        A::ShowDesktopCorner(value) => preferences.show_desktop_corner = *value,
        A::EndTask(value) => preferences.end_task = *value,
        A::ScreenOffMinutes(value) => preferences.screen_off_minutes = *value,
        A::LockOnIdle(value) => preferences.lock_on_idle = *value,
        A::Language(value) => preferences.language = *value,
        A::SecretBackend(value) => {
            preferences.secret_backend = *value;
            preferences.secret_backend_configured = true;
        }
        A::KeyboardLayouts(value) => preferences.keyboard_layouts = value.clone(),
        A::RepeatDelay(value) => preferences.repeat_delay = *value,
        A::RepeatRate(value) => preferences.repeat_rate = *value,
        A::NightLight(value) => preferences.night_light = *value,
        A::NightTemperature(value) => preferences.night_temperature = *value,
        A::NightNvidiaFix(value) => preferences.night_nvidia_fix = *value,
        A::NightSchedule(value) => preferences.night_schedule = *value,
        A::NightFrom(value) => preferences.night_from = value.clone(),
        A::NightTo(value) => preferences.night_to = value.clone(),
        A::Tearing(value) => preferences.tearing = *value,
        A::Vrr(value) => preferences.vrr = *value,
        A::DirectScanout(value) => preferences.direct_scanout = *value,
        A::Magnifier(value) => preferences.magnifier = *value,
        A::MagnifierStep(value) => preferences.magnifier_step = *value,
        A::ColorFilter(value) => preferences.color_filter_enabled = *value,
        A::ColorFilterKind(value) => preferences.color_filter_kind = *value,
        A::ColorFilterShortcut(value) => preferences.color_filter_shortcut = *value,
        A::StickyKeys(value) => preferences.sticky_keys = *value,
        A::AnimationEffects(value) => preferences.animation_effects = *value,
        A::AnimationDuration(value) => preferences.animation_duration = *value,
        A::MouseSpeed(value) => preferences.mouse_speed = *value,
        A::MousePrecision(value) => preferences.mouse_precision = *value,
        A::MousePrimaryButton(value) => preferences.mouse_primary_button = *value,
        A::MouseScrollLines(value) => preferences.mouse_scroll_lines = *value,
        A::Touchpad(value) => preferences.touchpad = *value,
        A::TouchpadWithMouse(value) => preferences.touchpad_with_mouse = *value,
        A::TouchpadSpeed(value) => preferences.touchpad_speed = *value,
        A::TouchpadTap(value) => preferences.touchpad_tap = *value,
        A::TouchpadNaturalScroll(value) => preferences.touchpad_natural_scroll = *value,
        A::TouchpadThreeFingers(value) => preferences.touchpad_three_fingers = *value,
        A::TouchpadFourFingers(value) => preferences.touchpad_four_fingers = *value,
    }
}

fn read_optional(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{} could not be read: {error}", path.display())),
    }
}

#[derive(Clone)]
struct TextLine {
    content: String,
    ending: String,
}

struct TextDocument {
    lines: Vec<TextLine>,
    newline: String,
}

impl TextDocument {
    fn parse(text: &str) -> Self {
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" }.to_string();
        let mut lines = Vec::new();
        if !text.is_empty() {
            for part in text.split_inclusive('\n') {
                if let Some(rest) = part.strip_suffix('\n') {
                    if let Some(content) = rest.strip_suffix('\r') {
                        lines.push(TextLine { content: content.to_string(), ending: "\r\n".into() });
                    } else {
                        lines.push(TextLine { content: rest.to_string(), ending: "\n".into() });
                    }
                } else {
                    lines.push(TextLine { content: part.to_string(), ending: String::new() });
                }
            }
        }
        Self { lines, newline }
    }

    fn render(&self) -> String {
        let capacity = self.lines.iter().map(|line| line.content.len() + line.ending.len()).sum();
        let mut output = String::with_capacity(capacity);
        for line in &self.lines {
            output.push_str(&line.content);
            output.push_str(&line.ending);
        }
        output
    }

    fn replace(&mut self, index: usize, content: String) { self.lines[index].content = content; }

    fn insert(&mut self, index: usize, content: String) {
        if index == self.lines.len() {
            if let Some(last) = self.lines.last_mut() {
                if last.ending.is_empty() { last.ending = self.newline.clone(); }
            }
        }
        self.lines.insert(index, TextLine { content, ending: self.newline.clone() });
    }

    fn push(&mut self, content: String) {
        let index = self.lines.len();
        self.insert(index, content);
    }

    fn remove(&mut self, index: usize) { self.lines.remove(index); }
}

fn ini_section(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    trimmed.strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .filter(|section| !section.is_empty())
}

fn ini_key(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') || trimmed.starts_with('[') {
        return None;
    }
    let (key, value) = trimmed.split_once('=')?;
    let key = key.trim();
    (!key.is_empty()).then_some((key, value.trim()))
}

fn validate_ini(document: &TextDocument) -> Result<(), String> {
    for (index, line) in document.lines.iter().enumerate() {
        let trimmed = line.content.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') { continue; }
        if trimmed.starts_with('[') {
            if ini_section(trimmed).is_none() {
                // Do not echo file contents: an unrelated line may be sensitive.
                return Err(format!("malformed INI section at line {}", index + 1));
            }
        } else if ini_key(trimmed).is_none() {
            return Err(format!("malformed INI key at line {}", index + 1));
        }
    }
    Ok(())
}

struct IniValues {
    values: HashMap<(String, String), String>,
}

fn is_shell_preference(section: &str, key: &str) -> bool {
    match section {
        "appearance" => matches!(key, "wallpaper" | "recentWallpapers" | "accent" | "appTheme" | "shellTheme"),
        "notifications" => key == "doNotDisturb",
        "clipboard" => key == "history",
        "taskbar" => matches!(key, "alignment" | "taskView" | "allScreens" | "showDesktopCorner" | "endTask"),
        _ => false,
    }
}

impl IniValues {
    fn parse(text: &str) -> Result<Self, String> {
        let document = TextDocument::parse(text);
        validate_ini(&document)?;
        let mut values = HashMap::new();
        let mut section = String::new();
        for line in &document.lines {
            if let Some(next) = ini_section(&line.content) {
                section = next.to_string();
                continue;
            }
            if let Some((key, value)) = ini_key(&line.content) {
                // QSettings also accepts a slash-qualified key in General.
                let (entry_section, entry_key) = if section.is_empty() {
                    key.split_once('/').map(|(section, key)| (section.to_string(), key.to_string()))
                        .unwrap_or_else(|| (section.clone(), key.to_string()))
                } else {
                    (section.clone(), key.to_string())
                };
                if is_shell_preference(&entry_section, &entry_key) {
                    values.insert((entry_section, entry_key), value.to_string());
                }
            }
        }
        Ok(Self { values })
    }

    fn raw(&self, section: &str, key: &str) -> Option<&str> {
        self.values.get(&(section.to_string(), key.to_string()))
            .or_else(|| self.values.get(&(String::new(), format!("{section}/{key}"))))
            .map(String::as_str)
    }

    fn string(&self, section: &str, key: &str) -> Result<Option<String>, String> {
        self.raw(section, key).map(decode_ini_value).transpose()
    }

    fn boolean(&self, section: &str, key: &str) -> Result<Option<bool>, String> {
        let Some(value) = self.string(section, key)? else { return Ok(None); };
        match value.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" => Ok(Some(true)),
            "false" | "no" | "0" => Ok(Some(false)),
            other => Ok(other.parse::<i64>().ok().map(|number| number != 0)),
        }
    }

    fn list(&self, section: &str, key: &str) -> Result<Option<Vec<String>>, String> {
        self.raw(section, key).map(decode_ini_list).transpose()
    }
}

fn decode_ini_value(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('"') { return Ok(trimmed.to_string()); }
    let mut chars = trimmed.chars();
    chars.next();
    let mut output = String::new();
    let mut escaped = false;
    let mut closed = false;
    while let Some(character) = chars.next() {
        if escaped {
            output.push(match character { 'n' => '\n', 'r' => '\r', 't' => '\t', other => other });
            escaped = false;
        } else {
            match character {
                '\\' => escaped = true,
                '"' => { closed = true; break; }
                other => output.push(other),
            }
        }
    }
    if escaped || !closed || !chars.as_str().trim().is_empty() {
        // Keep values out of diagnostics; only the caller knows which key failed.
        return Err("malformed quoted INI value".into());
    }
    Ok(output)
}

fn decode_ini_list(raw: &str) -> Result<Vec<String>, String> {
    if raw.trim().is_empty() { return Ok(Vec::new()); }
    let mut parts = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    let mut escaped = false;
    for (index, character) in raw.char_indices() {
        if escaped { escaped = false; continue; }
        match character {
            '\\' => escaped = true,
            '"' => quoted = !quoted,
            ',' if !quoted => {
                parts.push(&raw[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&raw[start..]);
    let mut output = Vec::new();
    for part in parts {
        let value = decode_ini_value(part)?;
        if !value.is_empty() { output.push(value); }
    }
    Ok(output)
}

fn encode_ini_value(value: &str) -> String {
    let safe = !value.is_empty() && value.trim() == value
        && !value.chars().any(|character| {
            character.is_control() || matches!(character, ',' | ';' | '#' | '"' | '\'' | '\\')
        });
    if safe { return value.to_string(); }
    let mut output = String::from("\"");
    for character in value.chars() {
        match character {
            '\\' => output.push_str("\\\\"),
            '"' => output.push_str("\\\""),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            other => output.push(other),
        }
    }
    output.push('"');
    output
}

fn encode_ini_list(values: &[String]) -> String {
    values.iter().map(|value| encode_ini_value(value)).collect::<Vec<_>>().join(", ")
}

fn write_shell_change(path: &Path, section: &str, key: &str, value: &str) -> Result<(), String> {
    write_shell_changes(path, section, &[(key, value)])
}

fn write_shell_changes<S: AsRef<str>>(
    path: &Path,
    section: &str,
    changes: &[(&str, S)],
) -> Result<(), String> {
    let old = read_optional(path)?.unwrap_or_default();
    let mut document = TextDocument::parse(&old);
    validate_ini(&document).map_err(|error| format!("{} was not changed: {error}", path.display()))?;
    for (key, value) in changes {
        set_ini_value(&mut document, section, key, value.as_ref());
    }
    atomic_write(path, document.render().as_bytes())
}

fn set_ini_value(document: &mut TextDocument, section: &str, key: &str, value: &str) {
    let mut start = None;
    let mut end = document.lines.len();
    let mut inside = false;
    for index in 0..document.lines.len() {
        if let Some(name) = ini_section(&document.lines[index].content) {
            if inside { end = index; break; }
            if name == section { start = Some(index); inside = true; }
        }
    }
    if let Some(start) = start {
        let mut found = false;
        let mut index = start + 1;
        while index < end {
            let matches = ini_key(&document.lines[index].content)
                .map(|(candidate, _)| candidate == key).unwrap_or(false);
            if matches {
                if found {
                    document.remove(index);
                    end -= 1;
                    continue;
                }
                document.replace(index, format!("{key}={value}"));
                found = true;
            }
            index += 1;
        }
        if found { return; }
        let mut insertion = end;
        while insertion > start + 1 && document.lines[insertion - 1].content.trim().is_empty() {
            insertion -= 1;
        }
        document.insert(insertion, format!("{key}={value}"));
        return;
    }
    if document.lines.last().map(|line| !line.content.trim().is_empty()).unwrap_or(false) {
        document.push(String::new());
    }
    document.push(format!("[{section}]"));
    document.push(format!("{key}={value}"));
}

fn parse_flat_line(line: &str) -> Option<(&str, &str)> {
    if line.is_empty() || line.starts_with('#') { return None; }
    let (key, value) = line.split_once('=')?;
    (!key.is_empty()).then_some((key, value))
}

fn canonical_key(key: &str) -> &str {
    match key {
        "spegni-schermo" => "screen-off",
        "blocca" => "lock-on-idle",
        "tastiera-layout" => "keyboard-layout",
        "tastiera-variante" => "keyboard-variant",
        "tastiera-ritardo" => "keyboard-repeat-delay",
        "tastiera-velocita" => "keyboard-repeat-rate",
        "luce-notturna" => "night-light",
        "luce-notturna-intensita" => "night-light-strength",
        "luce-notturna-pianifica" => "night-light-schedule",
        "luce-notturna-dalle" => "night-light-from",
        "luce-notturna-alle" => "night-light-to",
        "filtri-colore" => "color-filters",
        "filtro-colore" => "color-filter",
        "filtri-colore-scorciatoia" => "color-filters-shortcut",
        "lente-incremento" => "magnifier-step",
        "frequenza-variabile" => "variable-refresh",
        "tasti-permanenti" => "sticky-keys",
        "mouse-velocita" => "mouse-speed",
        "mouse-precisione" => "mouse-precision",
        "mouse-pulsante-principale" => "mouse-primary-button",
        "mouse-righe" => "mouse-scroll-lines",
        "touchpad-con-mouse" => "touchpad-with-mouse",
        "touchpad-velocita" => "touchpad-speed",
        "touchpad-tocco" => "touchpad-tap",
        "touchpad-scorrimento-naturale" => "touchpad-natural-scroll",
        "touchpad-tre-dita" => "touchpad-three-fingers",
        "touchpad-quattro-dita" => "touchpad-four-fingers",
        "lingua" => "language",
        other => other,
    }
}

fn canonical_value<'a>(key: &str, value: &'a str) -> &'a str {
    if matches!(value, "sì" | "si") { return "yes"; }
    match (key, value) {
        ("night-light-schedule", "tramonto") => "sunset",
        ("night-light-schedule", "ore") => "hours",
        ("variable-refresh", "giochi") => "games",
        ("variable-refresh", "sempre") => "always",
        ("color-filter", "grigi") => "grayscale",
        ("mouse-primary-button", "sinistro") => "left",
        ("mouse-primary-button", "destro") => "right",
        _ => value,
    }
}

fn is_preference_key(key: &str) -> bool {
    matches!(key,
        "screen-off" | "lock-on-idle" | "language" | "secret-backend"
        | "keyboard-layout" | "keyboard-variant" | "keyboard-repeat-delay" | "keyboard-repeat-rate"
        | "night-light" | "night-light-temperature" | "night-light-strength"
        | "night-light-nvidia-fix" | "night-light-schedule" | "night-light-from" | "night-light-to"
        | "tearing" | "variable-refresh" | "direct-scanout"
        | "magnifier-step" | "color-filters" | "color-filter" | "color-filters-shortcut"
        | "sticky-keys" | "animation-effects" | "animation-duration" | "mouse-speed"
        | "mouse-precision" | "mouse-primary-button" | "mouse-scroll-lines" | "touchpad"
        | "touchpad-with-mouse" | "touchpad-speed" | "touchpad-tap" | "touchpad-natural-scroll"
        | "touchpad-three-fingers" | "touchpad-four-fingers"
    )
}

struct FlatConfig {
    // Unknown lines (which may contain credentials) are not retained here.
    entries: Vec<(String, String)>,
}

impl FlatConfig {
    fn parse(text: &str) -> Self {
        let document = TextDocument::parse(text);
        let mut entries = Vec::new();
        for line in &document.lines {
            let Some((raw_key, raw_value)) = parse_flat_line(&line.content) else { continue; };
            let key = canonical_key(raw_key);
            if !is_preference_key(key) { continue; }
            entries.push((key.to_string(), canonical_value(key, raw_value).to_string()));
        }
        Self { entries }
    }

    fn get(&self, key: &str) -> Option<&str> {
        // The old Settings reader used the first occurrence.
        self.entries.iter().find(|(candidate, _)| candidate == key).map(|(_, value)| value.as_str())
    }
}

fn flat_number(flat: &FlatConfig, key: &str, default: i32) -> i32 {
    match flat.get(key) {
        None => default,
        Some(value) => value.trim().parse::<i32>().unwrap_or(0),
    }
}

fn flat_flag(flat: &FlatConfig, key: &str, default: bool) -> bool {
    match flat.get(key) {
        None => default,
        Some(value) => matches!(value, "yes" | "1" | "true"),
    }
}

fn flat_enum<T>(flat: &FlatConfig, key: &str, default: T) -> T where T: FromStr {
    flat.get(key).and_then(|value| T::from_str(value).ok()).unwrap_or(default)
}

fn atoi_prefix(value: &str) -> i32 {
    let value = value.trim_start();
    let bytes = value.as_bytes();
    let mut index = 0;
    let mut negative = false;
    if bytes.first() == Some(&b'-') || bytes.first() == Some(&b'+') {
        negative = bytes[0] == b'-';
        index = 1;
    }
    let start = index;
    let mut number = 0_i64;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        number = (number * 10 + i64::from(bytes[index] - b'0')).min(i64::from(i32::MAX) + 1);
        index += 1;
    }
    if index == start { return 0; }
    if negative { number = -number; }
    number.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

fn parse_night_temperature(temperature: Option<&str>, strength: Option<&str>) -> i32 {
    let kelvin = match temperature.filter(|value| !value.is_empty()) {
        Some(value) => f64::from(atoi_prefix(value)),
        None => match strength.filter(|value| !value.is_empty()) {
            Some(value) => {
                let strength = atoi_prefix(value).clamp(0, 100);
                6500.0 - f64::from(strength) / 100.0 * 4800.0
            }
            None => f64::from(NIGHT_TEMPERATURE_DEFAULT),
        },
    };
    let rounded = (kelvin / 100.0).round() * 100.0;
    if !rounded.is_finite() { return NIGHT_TEMPERATURE_DEFAULT; }
    rounded.clamp(f64::from(NIGHT_TEMPERATURE_MIN), f64::from(NIGHT_TEMPERATURE_MAX)) as i32
}

fn parse_keyboard_layouts(layouts: &str, variants: &str) -> Vec<KeyboardLayout> {
    let layouts: Vec<&str> = layouts.split(',').map(str::trim).filter(|layout| !layout.is_empty()).collect();
    let variants: Vec<&str> = variants.split(',').map(str::trim).collect();
    layouts.into_iter().enumerate().map(|(index, layout)| KeyboardLayout {
        layout: layout.to_string(),
        variant: variants.get(index).copied().unwrap_or("").to_string(),
    }).collect()
}

fn format_keyboard_layouts(layouts: &[KeyboardLayout]) -> (String, String) {
    (
        layouts.iter().map(|entry| entry.layout.as_str()).collect::<Vec<_>>().join(","),
        layouts.iter().map(|entry| entry.variant.as_str()).collect::<Vec<_>>().join(","),
    )
}

fn write_compositor_changes(path: &Path, changes: &[(&'static str, String)]) -> Result<(), String> {
    let old = read_optional(path)?.unwrap_or_default();
    let mut document = TextDocument::parse(&old);
    if document.lines.is_empty() { document.push(COMPOSITOR_HEADER.into()); }
    for (key, value) in changes {
        if value.chars().any(|character| matches!(character, '\n' | '\r' | '\0')) {
            return Err(format!("refusing to write a multiline value for {key}"));
        }
        set_flat_value(&mut document, key, value);
    }
    atomic_write(path, document.render().as_bytes())
}

fn set_flat_value(document: &mut TextDocument, key: &str, value: &str) {
    let mut found = false;
    let mut index = 0;
    while index < document.lines.len() {
        let matches = parse_flat_line(&document.lines[index].content)
            .map(|(candidate, _)| canonical_key(candidate) == key).unwrap_or(false);
        if matches {
            if found {
                // Only duplicates of the edited key are removed.
                document.remove(index);
                continue;
            }
            document.replace(index, format!("{key}={value}"));
            found = true;
        }
        index += 1;
    }
    if !found { document.push(format!("{key}={value}")); }
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn atomic_write(path: &Path, data: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or_else(|| format!("{} has no parent directory", path.display()))?;
    let name = path.file_name().and_then(|name| name.to_str())
        .ok_or_else(|| format!("{} has no valid UTF-8 file name", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("{} could not be created: {error}", parent.display()))?;
    let mut opened = None;
    for _ in 0..128 {
        let serial = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temporary = parent.join(format!(".{name}.{}.{serial}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temporary) {
            Ok(file) => { opened = Some((temporary, file)); break; }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("{} could not be created: {error}", temporary.display())),
        }
    }
    let Some((temporary, mut file)) = opened else {
        return Err(format!("could not allocate a temporary file beside {}", path.display()));
    };
    let write_result = (|| -> Result<(), String> {
        file.write_all(data).map_err(|error| format!("{} could not be written: {error}", temporary.display()))?;
        fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("{} could not be made private: {error}", temporary.display()))?;
        file.sync_all().map_err(|error| format!("{} could not be synced: {error}", temporary.display()))?;
        Ok(())
    })();
    drop(file);
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("{} could not be replaced: {error}", path.display()));
    }
    // The rename is the commit point. A directory-sync error must not be
    // returned as a pre-commit failure (which would suppress reload and leave
    // the in-memory state stale), so report that durability warning separately.
    if let Err(error) = File::open(parent).and_then(|directory| directory.sync_all()) {
        log::warn!(
            "{} was atomically replaced but its directory could not be synced: {error}",
            path.display()
        );
    }
    Ok(())
}

pub fn reload_config_message() -> &'static [u8] { b"reload-config\n" }

fn magnifier_message(on: bool) -> &'static [u8] {
    if on { b"magnifier on\n" } else { b"magnifier off\n" }
}

fn command_message(command: &str) -> Result<Vec<u8>, String> {
    if command.is_empty() || command.chars().any(|character| matches!(character, '\n' | '\r' | '\0')) {
        return Err("a socket command must be one non-empty line".into());
    }
    let mut message = command.as_bytes().to_vec();
    message.push(b'\n');
    Ok(message)
}

fn connect_socket(path: &Path) -> Result<UnixStream, String> {
    let stream = UnixStream::connect(path)
        .map_err(|error| format!("socket {} could not be opened: {error}", path.display()))?;
    stream.set_read_timeout(Some(SOCKET_TIMEOUT))
        .and_then(|_| stream.set_write_timeout(Some(SOCKET_TIMEOUT)))
        .map_err(|error| format!("socket {} timeouts could not be set: {error}", path.display()))?;
    Ok(stream)
}

fn send_command(path: &Path, message: &[u8]) -> Result<(), String> {
    let mut stream = connect_socket(path)?;
    stream.write_all(message).and_then(|_| stream.flush())
        .map_err(|error| format!("socket {} command could not be sent: {error}", path.display()))
}

fn socket_query(path: &Path, message: &[u8]) -> Result<String, String> {
    let mut stream = connect_socket(path)?;
    stream.write_all(message).and_then(|_| stream.flush())
        .map_err(|error| format!("socket {} query could not be sent: {error}", path.display()))?;
    let mut reader = BufReader::new(stream.take(MAX_SOCKET_REPLY + 1));
    let mut reply = String::new();
    let read = reader.read_line(&mut reply)
        .map_err(|error| format!("socket {} reply could not be read: {error}", path.display()))?;
    if read == 0 || !reply.ends_with('\n') || reply.len() as u64 > MAX_SOCKET_REPLY {
        return Err(format!("socket {} returned an empty, overlong, or unterminated reply", path.display()));
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::net::UnixListener, thread};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(label: &str) -> Self {
            for _ in 0..128 {
                let serial = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
                let path = env::temp_dir().join(format!(
                    "mica-preferences-{}-{serial}-{label}", std::process::id()
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Self { path },
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("could not create {}: {error}", path.display()),
                }
            }
            panic!("could not allocate a test directory");
        }

        fn path(&self) -> &Path { &self.path }

        fn write(&self, relative: &str, contents: &str) -> PathBuf {
            let path = self.path.join(relative);
            if let Some(parent) = path.parent() { fs::create_dir_all(parent).unwrap(); }
            fs::write(&path, contents).unwrap();
            path
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.path); }
    }

    #[test]
    fn ini_sections_comments_quotes_and_lists() {
        let ini = IniValues::parse(
            "; comment\n[appearance]\nwallpaper=\"/tmp/a,b.png\"\nrecentWallpapers=\"/tmp/a,b.png\", /tmp/c.png\naccent=#ff8c00\n[taskbar]\nalignment=left\n",
        ).unwrap();
        assert_eq!(ini.string("appearance", "wallpaper").unwrap().as_deref(), Some("/tmp/a,b.png"));
        assert_eq!(
            ini.list("appearance", "recentWallpapers").unwrap().unwrap(),
            vec!["/tmp/a,b.png", "/tmp/c.png"]
        );
        assert_eq!(ini.string("appearance", "accent").unwrap().as_deref(), Some("#ff8c00"));
        assert_eq!(ini.string("taskbar", "alignment").unwrap().as_deref(), Some("left"));
        assert!(IniValues::parse("[broken\nvalue=1\n").is_err());
        let malformed = IniValues::parse("[appearance]\nwallpaper=\"unterminated\n").unwrap();
        assert!(malformed.string("appearance", "wallpaper").is_err());
        let unrelated = IniValues::parse("[other]\nprivate=sensitive-marker\n").unwrap();
        assert!(unrelated.raw("other", "private").is_none());
        let error = match IniValues::parse("[other]\nsensitive-marker\n") {
            Err(error) => error,
            Ok(_) => panic!("malformed INI was accepted"),
        };
        assert!(!error.contains("sensitive-marker"));
    }

    #[test]
    fn defaults_match_the_required_state() {
        let prefs = Preferences::default();
        assert_eq!(prefs.wallpaper, DEFAULT_WALLPAPER);
        assert!(prefs.recent_wallpapers.is_empty());
        assert_eq!(prefs.accent, DEFAULT_ACCENT);
        assert_eq!(prefs.app_theme, Theme::Dark);
        assert_eq!(prefs.shell_theme, Theme::Dark);
        assert!(!prefs.do_not_disturb);
        assert!(!prefs.clipboard_history);
        assert_eq!(prefs.taskbar_alignment, TaskbarAlignment::Center);
        assert!(prefs.task_view && prefs.taskbar_all_screens && prefs.show_desktop_corner && prefs.end_task);
        assert_eq!(prefs.screen_off_minutes, 10);
        assert!(prefs.lock_on_idle);
        assert_eq!(prefs.language, Language::System);
        assert_eq!(prefs.secret_backend, SecretBackend::Kwallet);
        assert!(!prefs.secret_backend_configured);
        assert!(prefs.keyboard_layouts.is_empty());
        assert_eq!((prefs.repeat_delay, prefs.repeat_rate), (400, 30));
        assert!(!prefs.night_light);
        assert_eq!(prefs.night_temperature, 5000);
        assert!(!prefs.night_nvidia_fix);
        assert_eq!(prefs.night_schedule, NightSchedule::No);
        assert_eq!((prefs.night_from.as_str(), prefs.night_to.as_str()), ("21:00", "07:00"));
        assert!(prefs.tearing);
        assert_eq!(prefs.vrr, VrrMode::Games);
        assert_eq!(prefs.direct_scanout, DirectScanout::Auto);
        assert_eq!(prefs.magnifier_step, 100);
        assert!(!prefs.color_filter_enabled);
        assert_eq!(prefs.color_filter_kind, ColorFilterKind::Grayscale);
        assert!(!prefs.color_filter_shortcut && !prefs.sticky_keys);
        assert!(prefs.animation_effects);
        assert_eq!(prefs.animation_duration, 100);
        assert_eq!(prefs.mouse_speed, 10);
        assert!(prefs.mouse_precision);
        assert_eq!(prefs.mouse_primary_button, MouseButton::Left);
        assert_eq!(prefs.mouse_scroll_lines, 3);
        assert!(prefs.touchpad && prefs.touchpad_with_mouse && prefs.touchpad_tap && prefs.touchpad_natural_scroll);
        assert_eq!(prefs.touchpad_speed, 10);
        assert_eq!(prefs.touchpad_three_fingers, TouchpadGesture::App);
        assert_eq!(prefs.touchpad_four_fingers, TouchpadGesture::Desktop);
        assert!(!prefs.live_accessibility);
    }

    #[test]
    fn missing_files_load_defaults_without_a_socket() {
        let temp = TestDir::new("defaults");
        let runtime = temp.path().join("runtime");
        fs::create_dir(&runtime).unwrap();
        let store = PreferencesStore::with_runtime(temp.path().join("config"), &runtime, "missing").unwrap();
        let prefs = store.load().unwrap();
        assert_eq!(prefs, Preferences::default());
        assert!(!prefs.live_accessibility);
    }

    #[test]
    fn loads_shell_and_compositor_values() {
        let temp = TestDir::new("read");
        let wallpaper = temp.write("wallpaper.png", "image");
        let shell = format!(
            "[appearance]\nwallpaper={}\nrecentWallpapers=\"one,two\", /tmp/three\naccent=#ff8c00\nappTheme=light\nshellTheme=dark\n[notifications]\ndoNotDisturb=true\n[clipboard]\nhistory=true\n[taskbar]\ntaskView=false\nalignment=left\nallScreens=false\nshowDesktopCorner=false\nendTask=false\n",
            wallpaper.display()
        );
        temp.write("config/Mica/mica-shell.conf", &shell);
        temp.write(
            "config/mica/mica.conf",
            "screen-off=0\nlock-on-idle=no\nlanguage=it\nsecret-backend=gnome\nkeyboard-layout=us,it,de\nkeyboard-variant=,nodeadkeys,\nkeyboard-repeat-delay=500\nkeyboard-repeat-rate=40\nnight-light=yes\nnight-light-temperature=4500\nnight-light-nvidia-fix=true\nnight-light-schedule=hours\nnight-light-from=20:15\nnight-light-to=06:45\ntearing=no\nvariable-refresh=always\ndirect-scanout=no\ncolor-filters=1\ncolor-filter=protanopia\ncolor-filters-shortcut=true\nmagnifier-step=150\nsticky-keys=yes\nanimation-effects=no\nanimation-duration=80\nmouse-speed=12\nmouse-precision=no\nmouse-primary-button=right\nmouse-scroll-lines=5\ntouchpad=no\ntouchpad-with-mouse=0\ntouchpad-speed=12\ntouchpad-tap=false\ntouchpad-natural-scroll=no\ntouchpad-three-fingers=desktop\ntouchpad-four-fingers=no\nunrelated=not-retained\n",
        );
        let prefs = Preferences::load_from(&ConfigPaths::new(temp.path().join("config"))).unwrap();
        assert_eq!(prefs.wallpaper, wallpaper.to_string_lossy().to_string());
        assert_eq!(prefs.recent_wallpapers, vec!["one,two", "/tmp/three"]);
        assert_eq!(prefs.accent, "#ff8c00");
        assert_eq!(prefs.app_theme, Theme::Light);
        assert!(prefs.do_not_disturb && prefs.clipboard_history);
        assert_eq!(prefs.taskbar_alignment, TaskbarAlignment::Left);
        assert!(!prefs.task_view && !prefs.taskbar_all_screens && !prefs.show_desktop_corner && !prefs.end_task);
        assert_eq!(prefs.screen_off_minutes, 0);
        assert!(!prefs.lock_on_idle);
        assert_eq!(prefs.language, Language::Italian);
        assert_eq!(prefs.secret_backend, SecretBackend::Gnome);
        assert!(prefs.secret_backend_configured);
        assert_eq!(prefs.keyboard_layouts, vec![
            KeyboardLayout::new("us", ""),
            KeyboardLayout::new("it", "nodeadkeys"),
            KeyboardLayout::new("de", ""),
        ]);
        assert_eq!((prefs.repeat_delay, prefs.repeat_rate), (500, 40));
        assert!(prefs.night_light && prefs.night_nvidia_fix);
        assert_eq!(prefs.night_temperature, 4500);
        assert_eq!(prefs.night_schedule, NightSchedule::Hours);
        assert_eq!((prefs.night_from.as_str(), prefs.night_to.as_str()), ("20:15", "06:45"));
        assert!(!prefs.tearing);
        assert_eq!(prefs.vrr, VrrMode::Always);
        assert_eq!(prefs.direct_scanout, DirectScanout::No);
        assert!(prefs.color_filter_enabled && prefs.color_filter_shortcut);
        assert_eq!(prefs.color_filter_kind, ColorFilterKind::Protanopia);
        assert_eq!(prefs.magnifier_step, 150);
        assert!(prefs.sticky_keys);
        assert!(!prefs.animation_effects);
        assert_eq!(prefs.animation_duration, 80);
        assert_eq!(prefs.mouse_speed, 12);
        assert!(!prefs.mouse_precision, "an explicit no must override the true default");
        assert_eq!(prefs.mouse_primary_button, MouseButton::Right);
        assert_eq!(prefs.mouse_scroll_lines, 5);
        assert!(!prefs.touchpad && !prefs.touchpad_with_mouse && !prefs.touchpad_tap && !prefs.touchpad_natural_scroll);
        assert_eq!(prefs.touchpad_speed, 12);
        assert_eq!(prefs.touchpad_three_fingers, TouchpadGesture::Desktop);
        assert_eq!(prefs.touchpad_four_fingers, TouchpadGesture::No);
    }

    #[test]
    fn gaming_preferences_use_the_old_keys_and_live_policy_parser() {
        let prefs = Preferences::default();
        assert!(matches!(
            plan_for(&PrefsAction::Tearing(false), &prefs),
            WritePlan::Compositor(changes) if changes == vec![("tearing", "no".to_string())]
        ));
        assert!(matches!(
            plan_for(&PrefsAction::Vrr(VrrMode::Always), &prefs),
            WritePlan::Compositor(changes) if changes == vec![("variable-refresh", "always".to_string())]
        ));
        assert!(matches!(
            plan_for(&PrefsAction::DirectScanout(DirectScanout::No), &prefs),
            WritePlan::Compositor(changes) if changes == vec![("direct-scanout", "no".to_string())]
        ));
        let mut loaded = Preferences::default();
        loaded.read_compositor(&FlatConfig::parse(
            "tearing=0\nvariable-refresh=no\ndirect-scanout=yes\n",
        ));
        assert!(!loaded.tearing);
        assert_eq!(loaded.vrr, VrrMode::No);
        assert_eq!(loaded.direct_scanout, DirectScanout::Auto, "yes is the old auto alias");
        assert_eq!(
            parse_scanout_policy("{\"envDisabled\":true,\"enabled\":false}").unwrap(),
            ScanoutPolicy { env_disabled: true }
        );
        assert!(parse_scanout_policy("{}").is_err());
        assert!(parse_scanout_policy("not json").is_err());
    }

    #[test]
    fn legacy_aliases_and_night_strength_are_read() {
        let flat = FlatConfig::parse(
            "blocca=sì\nluce-notturna-intensita=50\nluce-notturna-pianifica=ore\nfiltro-colore=grigi\nmouse-pulsante-principale=destro\n",
        );
        let mut prefs = Preferences::default();
        prefs.read_compositor(&flat);
        assert!(prefs.lock_on_idle);
        assert_eq!(prefs.night_temperature, 4100);
        assert_eq!(prefs.night_schedule, NightSchedule::Hours);
        assert_eq!(prefs.color_filter_kind, ColorFilterKind::Grayscale);
        assert_eq!(prefs.mouse_primary_button, MouseButton::Right);
        let flat = FlatConfig::parse("night-light-strength=100\nnight-light-temperature=4250\n");
        prefs.read_compositor(&flat);
        assert_eq!(prefs.night_temperature, 4300, "modern temperature wins and rounds");
        assert_eq!(parse_night_temperature(None, None), 5000);
    }

    #[test]
    fn flat_write_preserves_crlf_unrelated_lines_and_collapses_only_edited_duplicates() {
        let temp = TestDir::new("flat-write");
        let path = temp.write(
            "config/mica/mica.conf",
            "# keep\r\nunrelated=a=b\r\nscreen-off=5\r\nscreen-off=6\r\ntail=keep",
        );
        write_compositor_changes(&path, &[("screen-off", "10".into())]).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "# keep\r\nunrelated=a=b\r\nscreen-off=10\r\ntail=keep"
        );
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let names: Vec<String> = fs::read_dir(path.parent().unwrap()).unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, vec!["mica.conf"]);
    }

    #[test]
    fn shell_write_preserves_ini_and_never_contacts_the_compositor() {
        let temp = TestDir::new("shell-write");
        let runtime = temp.path().join("runtime");
        fs::create_dir(&runtime).unwrap();
        let listener = UnixListener::bind(runtime.join("mica-test.sock")).unwrap();
        listener.set_nonblocking(true).unwrap();
        let store = PreferencesStore::with_runtime(temp.path().join("config"), &runtime, "test").unwrap();
        temp.write(
            "config/Mica/mica-shell.conf",
            "; keep\n[appearance]\nappTheme=dark\n\n[taskbar]\nalignment=center\n\n[notifications]\ndoNotDisturb=false\n",
        );
        let mut prefs = Preferences::default();
        store.apply(&mut prefs, PrefsAction::TaskView(false)).unwrap();
        store.apply(&mut prefs, PrefsAction::DoNotDisturb(true)).unwrap();
        assert!(!prefs.task_view && prefs.do_not_disturb);
        let text = fs::read_to_string(temp.path().join("config/Mica/mica-shell.conf")).unwrap();
        assert!(text.contains("; keep\n[appearance]\nappTheme=dark\n"));
        assert!(text.contains("[taskbar]\nalignment=center\ntaskView=false\n"));
        assert!(text.contains("[notifications]\ndoNotDisturb=true\n"));
        assert!(matches!(listener.accept(), Err(error) if error.kind() == io::ErrorKind::WouldBlock));
    }

    #[test]
    fn compositor_reload_is_exact_and_observes_the_committed_file() {
        let temp = TestDir::new("reload");
        let runtime = temp.path().join("runtime");
        fs::create_dir(&runtime).unwrap();
        let listener = UnixListener::bind(runtime.join("mica-test.sock")).unwrap();
        let config = temp.path().join("config/mica/mica.conf");
        let server_config = config.clone();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut command = String::new();
            reader.read_line(&mut command).unwrap();
            let committed = fs::read_to_string(server_config).unwrap();
            (command, committed)
        });
        let store = PreferencesStore::with_runtime(temp.path().join("config"), &runtime, "test").unwrap();
        let mut prefs = Preferences::default();
        store.apply(&mut prefs, PrefsAction::ScreenOffMinutes(4)).unwrap();
        let (command, committed) = server.join().unwrap();
        assert_eq!(command, "reload-config\n");
        assert!(committed.contains("screen-off=4\n"));
        assert_eq!(prefs.screen_off_minutes, 4);
    }

    #[test]
    fn failed_compositor_write_sends_no_reload() {
        let temp = TestDir::new("failed-write");
        let runtime = temp.path().join("runtime");
        fs::create_dir(&runtime).unwrap();
        let listener = UnixListener::bind(runtime.join("mica-test.sock")).unwrap();
        listener.set_nonblocking(true).unwrap();
        fs::create_dir_all(temp.path().join("config/mica/mica.conf")).unwrap();
        let store = PreferencesStore::with_runtime(temp.path().join("config"), &runtime, "test").unwrap();
        let mut prefs = Preferences::default();
        assert!(store.apply(&mut prefs, PrefsAction::ScreenOffMinutes(4)).is_err());
        assert!(matches!(listener.accept(), Err(error) if error.kind() == io::ErrorKind::WouldBlock));
        assert_eq!(prefs.screen_off_minutes, 10);
    }

    #[test]
    fn reload_failure_is_explicit_and_does_not_roll_back_the_commit() {
        let temp = TestDir::new("reload-failure");
        let runtime = temp.path().join("runtime");
        fs::create_dir(&runtime).unwrap();
        let store = PreferencesStore::with_runtime(temp.path().join("config"), &runtime, "test").unwrap();
        let mut prefs = Preferences::default();
        let error = store.apply(&mut prefs, PrefsAction::LockOnIdle(false)).unwrap_err();
        assert!(error.contains("committed"), "{error}");
        assert!(!prefs.lock_on_idle);
        assert!(fs::read_to_string(temp.path().join("config/mica/mica.conf")).unwrap()
            .contains("lock-on-idle=no\n"));
    }

    #[test]
    fn ranges_and_temperature_rounding_match_the_old_setters() {
        assert_eq!(normalize_action(PrefsAction::ScreenOffMinutes(-2)).unwrap(), PrefsAction::ScreenOffMinutes(0));
        assert_eq!(normalize_action(PrefsAction::RepeatDelay(1)).unwrap(), PrefsAction::RepeatDelay(100));
        assert_eq!(normalize_action(PrefsAction::RepeatDelay(9999)).unwrap(), PrefsAction::RepeatDelay(2000));
        assert_eq!(normalize_action(PrefsAction::RepeatRate(0)).unwrap(), PrefsAction::RepeatRate(1));
        assert_eq!(normalize_action(PrefsAction::RepeatRate(101)).unwrap(), PrefsAction::RepeatRate(100));
        assert_eq!(normalize_action(PrefsAction::NightTemperature(4249)).unwrap(), PrefsAction::NightTemperature(4200));
        assert_eq!(normalize_action(PrefsAction::NightTemperature(4250)).unwrap(), PrefsAction::NightTemperature(4300));
        assert_eq!(normalize_action(PrefsAction::NightTemperature(1)).unwrap(), PrefsAction::NightTemperature(1700));
        assert_eq!(normalize_action(PrefsAction::NightTemperature(9000)).unwrap(), PrefsAction::NightTemperature(6500));
        assert_eq!(normalize_action(PrefsAction::MagnifierStep(1)).unwrap(), PrefsAction::MagnifierStep(1));
        assert_eq!(normalize_action(PrefsAction::MagnifierStep(999)).unwrap(), PrefsAction::MagnifierStep(999));
        assert_eq!(normalize_action(PrefsAction::AnimationDuration(1)).unwrap(), PrefsAction::AnimationDuration(50));
        assert_eq!(normalize_action(PrefsAction::AnimationDuration(999)).unwrap(), PrefsAction::AnimationDuration(300));
        assert_eq!(normalize_action(PrefsAction::MouseSpeed(0)).unwrap(), PrefsAction::MouseSpeed(1));
        assert_eq!(normalize_action(PrefsAction::MouseSpeed(21)).unwrap(), PrefsAction::MouseSpeed(20));
        assert_eq!(normalize_action(PrefsAction::MouseScrollLines(0)).unwrap(), PrefsAction::MouseScrollLines(1));
        assert_eq!(normalize_action(PrefsAction::TouchpadSpeed(99)).unwrap(), PrefsAction::TouchpadSpeed(20));
    }

    #[test]
    fn enums_times_lists_and_socket_names_are_validated() {
        assert_eq!(Language::from_str("fr").unwrap(), Language::French);
        assert!(Language::from_str("xx").is_err());
        assert!(SecretBackend::from_str("other").is_err());
        assert!(NightSchedule::from_str("yes").is_err());
        assert!(ColorFilterKind::from_str("inverted").is_err());
        assert!(TouchpadGesture::from_str("none").is_err());
        assert!(normalize_action(PrefsAction::NightFrom("07:05".into())).is_ok());
        for invalid in ["7:05", "24:00", "23:60", "21:00\n"] {
            assert!(normalize_action(PrefsAction::NightFrom(invalid.into())).is_err());
        }
        assert!(normalize_action(PrefsAction::KeyboardLayouts(vec![
            KeyboardLayout::new("us", ""), KeyboardLayout::new("it", ""),
            KeyboardLayout::new("de", ""), KeyboardLayout::new("fr", ""),
            KeyboardLayout::new("es", ""),
        ])).is_err());
        assert!(normalize_action(PrefsAction::KeyboardLayouts(vec![
            KeyboardLayout::new("us,bad", "")
        ])).is_err());
        let temp = TestDir::new("socket-validation");
        assert!(SocketEndpoints::new(temp.path(), "../other").is_err());
        assert!(SocketEndpoints::new(Path::new("relative"), "wayland-0").is_err());
    }

    #[test]
    fn yes_no_boolean_and_list_formatting_round_trip() {
        assert_eq!(yes_no(true), "yes");
        assert_eq!(yes_no(false), "no");
        assert_eq!(shell_bool(true), "true");
        assert_eq!(shell_bool(false), "false");
        let layouts = vec![KeyboardLayout::new("us", ""), KeyboardLayout::new("it", "nodeadkeys")];
        let (layout_text, variant_text) = format_keyboard_layouts(&layouts);
        assert_eq!(layout_text, "us,it");
        assert_eq!(variant_text, ",nodeadkeys");
        assert_eq!(parse_keyboard_layouts(&layout_text, &variant_text), layouts);
        let values = vec!["plain".to_string(), "one,two".to_string(), " leading".to_string()];
        let encoded = encode_ini_list(&values);
        assert_eq!(decode_ini_list(&encoded).unwrap(), values);
    }

    #[test]
    fn reload_and_fixed_socket_messages_are_single_exact_lines() {
        assert_eq!(reload_config_message(), b"reload-config\n");
        assert_eq!(magnifier_message(true), b"magnifier on\n");
        assert_eq!(magnifier_message(false), b"magnifier off\n");
        assert_eq!(command_message("accessibility").unwrap(), b"accessibility\n");
        assert!(command_message("reload-config\nmagnifier on").is_err());
    }

    #[test]
    fn live_accessibility_is_read_and_bad_json_does_not_fail_load() {
        let temp = TestDir::new("live");
        let runtime = temp.path().join("runtime");
        fs::create_dir(&runtime).unwrap();
        let listener = UnixListener::bind(runtime.join("mica-good.sock")).unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut command = String::new();
            reader.read_line(&mut command).unwrap();
            assert_eq!(command, "accessibility\n");
            stream.write_all(b"{\"magnifier\":true,\"touchpad\":true,\"sunset\":\"20:10\",\"sunrise\":\"06:20\"}\n").unwrap();
        });
        let store = PreferencesStore::with_runtime(temp.path().join("config"), &runtime, "good").unwrap();
        let prefs = store.load().unwrap();
        server.join().unwrap();
        assert!(prefs.live_accessibility && prefs.magnifier && prefs.has_touchpad);
        assert_eq!(prefs.sunset, "20:10");
        assert_eq!(prefs.sunrise, "06:20");

        let listener = UnixListener::bind(runtime.join("mica-bad.sock")).unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut command = String::new();
            reader.read_line(&mut command).unwrap();
            stream.write_all(b"not-json\n").unwrap();
        });
        let store = PreferencesStore::with_runtime(temp.path().join("config"), &runtime, "bad").unwrap();
        let prefs = store.load().unwrap();
        server.join().unwrap();
        assert!(!prefs.live_accessibility);
        assert_eq!(prefs, Preferences::default());
    }

    #[test]
    fn action_plans_cover_every_required_file_key() {
        use PrefsAction as A;
        let compositor_cases = vec![
            (A::ScreenOffMinutes(1), "screen-off"),
            (A::LockOnIdle(true), "lock-on-idle"),
            (A::Language(Language::English), "language"),
            (A::SecretBackend(SecretBackend::Gnome), "secret-backend"),
            (A::RepeatDelay(400), "keyboard-repeat-delay"),
            (A::RepeatRate(30), "keyboard-repeat-rate"),
            (A::NightLight(true), "night-light"),
            (A::NightTemperature(5000), "night-light-temperature"),
            (A::NightNvidiaFix(true), "night-light-nvidia-fix"),
            (A::NightSchedule(NightSchedule::Hours), "night-light-schedule"),
            (A::NightFrom("21:00".into()), "night-light-from"),
            (A::NightTo("07:00".into()), "night-light-to"),
            (A::MagnifierStep(100), "magnifier-step"),
            (A::ColorFilter(true), "color-filters"),
            (A::ColorFilterKind(ColorFilterKind::Grayscale), "color-filter"),
            (A::ColorFilterShortcut(true), "color-filters-shortcut"),
            (A::StickyKeys(true), "sticky-keys"),
            (A::AnimationEffects(true), "animation-effects"),
            (A::AnimationDuration(100), "animation-duration"),
            (A::MouseSpeed(10), "mouse-speed"),
            (A::MousePrecision(true), "mouse-precision"),
            (A::MousePrimaryButton(MouseButton::Left), "mouse-primary-button"),
            (A::MouseScrollLines(3), "mouse-scroll-lines"),
            (A::Touchpad(true), "touchpad"),
            (A::TouchpadWithMouse(true), "touchpad-with-mouse"),
            (A::TouchpadSpeed(10), "touchpad-speed"),
            (A::TouchpadTap(true), "touchpad-tap"),
            (A::TouchpadNaturalScroll(true), "touchpad-natural-scroll"),
            (A::TouchpadThreeFingers(TouchpadGesture::App), "touchpad-three-fingers"),
            (A::TouchpadFourFingers(TouchpadGesture::Desktop), "touchpad-four-fingers"),
        ];
        for (action, expected) in compositor_cases {
            let WritePlan::Compositor(changes) = plan_for(&action, &Preferences::default()) else { panic!("wrong plan for {expected}"); };
            assert_eq!(changes[0].0, expected);
        }
        let WritePlan::Compositor(changes) = plan_for(
            &A::KeyboardLayouts(vec![KeyboardLayout::new("us", "")]),
            &Preferences::default(),
        ) else {
            panic!("wrong keyboard plan");
        };
        assert_eq!(
            changes.iter().map(|change| change.0).collect::<Vec<_>>(),
            vec!["keyboard-layout", "keyboard-variant"]
        );
        let WritePlan::ShellBatch { section, changes } = plan_for(
            &A::ThemeMode(Theme::Light),
            &Preferences::default(),
        ) else {
            panic!("wrong unified theme plan");
        };
        assert_eq!(section, "appearance");
        assert_eq!(
            changes.iter().map(|change| change.0).collect::<Vec<_>>(),
            vec!["shellTheme", "appTheme"]
        );
        let shell_cases = vec![
            (A::Accent("#ff8c00".into()), "appearance", "accent"),
            (A::AppTheme(Theme::Light), "appearance", "appTheme"),
            (A::ShellTheme(Theme::Dark), "appearance", "shellTheme"),
            (A::DoNotDisturb(true), "notifications", "doNotDisturb"),
            (A::ClipboardHistory(true), "clipboard", "history"),
            (A::TaskbarAlignment(TaskbarAlignment::Center), "taskbar", "alignment"),
            (A::TaskView(true), "taskbar", "taskView"),
            (A::TaskbarAllScreens(true), "taskbar", "allScreens"),
            (A::ShowDesktopCorner(true), "taskbar", "showDesktopCorner"),
            (A::EndTask(true), "taskbar", "endTask"),
        ];
        for (action, section, key) in shell_cases {
            let WritePlan::Shell { section: actual_section, key: actual_key, .. } = plan_for(&action, &Preferences::default()) else {
                panic!("wrong shell plan for {section}/{key}");
            };
            assert_eq!((actual_section, actual_key), (section, key));
        }
        assert!(matches!(plan_for(&A::Magnifier(true), &Preferences::default()), WritePlan::Magnifier(true)));
    }

    #[test]
    fn system_wallpapers_include_loose_packaged_and_flat_images() {
        let temp = TestDir::new("system-wallpapers");
        let root = temp.path().join("wallpapers");
        let loose = temp.write("wallpapers/loose.png", "loose");
        temp.write("wallpapers/ignore.txt", "not an image");
        let small = temp.write("wallpapers/theme/contents/images/1920x1080.png", "small");
        let large = temp.write("wallpapers/theme/contents/images/3840x2160.png", "large");
        let flat = temp.write("wallpapers/flat-theme/direct.jpg", "flat");
        let wallpapers = discover_system_wallpapers(&[root]).unwrap();
        assert!(wallpapers.contains(&loose.to_string_lossy().into_owned()));
        assert!(wallpapers.contains(&large.to_string_lossy().into_owned()));
        assert!(wallpapers.contains(&flat.to_string_lossy().into_owned()));
        assert!(!wallpapers.contains(&small.to_string_lossy().into_owned()));
        assert_eq!(discover_system_wallpapers(&[temp.path().join("missing")]).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn appearance_actions_preserve_unrelated_lines_and_read_back() {
        let temp = TestDir::new("appearance");
        let wallpaper = temp.write("wallpaper,one.png", "image");
        temp.write(
            "config/Mica/mica-shell.conf",
            "; keep\n[appearance]\nappTheme=dark\n\n[unrelated]\nvalue=untouched\n",
        );
        let store = PreferencesStore::new(temp.path().join("config"));
        let mut prefs = Preferences {
            recent_wallpapers: (0..5).map(|index| format!("/tmp/old-{index}.png")).collect(),
            ..Preferences::default()
        };
        store.apply(&mut prefs, PrefsAction::Accent("#FF8C00".into())).unwrap();
        store.apply(&mut prefs, PrefsAction::ThemeMode(Theme::Light)).unwrap();
        assert_eq!(prefs.app_theme, Theme::Light);
        assert_eq!(prefs.shell_theme, Theme::Light);
        store.apply(&mut prefs, PrefsAction::ShellTheme(Theme::Dark)).unwrap();
        store
            .apply(
                &mut prefs,
                PrefsAction::Wallpaper(wallpaper.to_string_lossy().into_owned()),
            )
            .unwrap();
        assert_eq!(prefs.accent, "#ff8c00");
        assert_eq!(prefs.app_theme, Theme::Light);
        assert_eq!(prefs.shell_theme, Theme::Dark);
        assert_eq!(prefs.recent_wallpapers.len(), 5);
        assert_eq!(prefs.recent_wallpapers[0], wallpaper.to_string_lossy());
        let text = fs::read_to_string(store.paths().shell_path()).unwrap();
        assert!(text.contains("; keep\n"));
        assert!(text.contains("[unrelated]\nvalue=untouched\n"));
        let loaded = Preferences::load_from(store.paths()).unwrap();
        assert_eq!(loaded.wallpaper, wallpaper.to_string_lossy());
        assert_eq!(loaded.recent_wallpapers, prefs.recent_wallpapers);
        assert_eq!(loaded.accent, "#ff8c00");
        assert_eq!(loaded.app_theme, Theme::Light);
    }

    #[test]
    fn default_wallpaper_is_not_added_to_recent_and_invalid_values_do_not_write() {
        let temp = TestDir::new("wallpaper-validation");
        let store = PreferencesStore::new(temp.path().join("config"));
        let mut prefs = Preferences {
            recent_wallpapers: vec!["/tmp/existing.png".into()],
            ..Preferences::default()
        };
        store
            .apply(&mut prefs, PrefsAction::Wallpaper(DEFAULT_WALLPAPER.into()))
            .unwrap();
        assert_eq!(prefs.wallpaper, DEFAULT_WALLPAPER);
        assert_eq!(prefs.recent_wallpapers, vec!["/tmp/existing.png"]);
        let before = fs::read_to_string(store.paths().shell_path()).unwrap();
        assert!(store.apply(&mut prefs, PrefsAction::Accent("red".into())).is_err());
        assert!(store
            .apply(&mut prefs, PrefsAction::Wallpaper("/missing/wallpaper.png".into()))
            .is_err());
        assert_eq!(fs::read_to_string(store.paths().shell_path()).unwrap(), before);
        let loaded = Preferences::load_from(store.paths()).unwrap();
        assert_eq!(loaded.wallpaper, DEFAULT_WALLPAPER);
        assert_eq!(loaded.recent_wallpapers, vec!["/tmp/existing.png"]);
    }

    #[test]
    fn file_only_store_rejects_compositor_writes_before_touching_disk() {
        let temp = TestDir::new("file-only");
        let store = PreferencesStore::new(temp.path().join("config"));
        let mut prefs = Preferences::default();
        assert!(store.apply(&mut prefs, PrefsAction::NightLight(true)).is_err());
        assert!(!temp.path().join("config").exists());
        assert!(!prefs.night_light);
    }
}
