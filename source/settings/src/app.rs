use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use arke_ui::{
    assets::Icon,
    slider::OnSlide,
    text_input::{InputEvent, TextInput},
};
use gpui::{
    AnyElement, App, Context, ElementId, Entity, Focusable as _, FontWeight, IntoElement,
    ObjectFit, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, img, prelude::*, px, svg,
};

const fn rgb_const(hex: u32) -> gpui::Rgba {
    let [_, r, g, b] = hex.to_be_bytes();
    gpui::Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

const fn rgba_const(hex: u32) -> gpui::Rgba {
    let [r, g, b, a] = hex.to_be_bytes();
    gpui::Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: a as f32 / 255.0,
    }
}

fn hex_color(value: &str) -> Option<gpui::Rgba> {
    let bytes = value.as_bytes();
    if bytes.len() != 7
        || bytes[0] != b'#'
        || !bytes[1..].iter().all(u8::is_ascii_hexdigit)
    {
        return None;
    }
    let channel = |range: std::ops::Range<usize>| {
        u8::from_str_radix(&value[range], 16).ok().map(|value| value as f32 / 255.0)
    };
    Some(gpui::Rgba {
        r: channel(1..3)?,
        g: channel(3..5)?,
        b: channel(5..7)?,
        a: 1.0,
    })
}

fn wallpaper_image(path: &str) -> gpui::Img {
    if path.starts_with(':') {
        img(assets::device_image())
    } else {
        img(std::path::PathBuf::from(path))
    }
    .size_full()
    .rounded(px(4.))
    .object_fit(ObjectFit::Cover)
}

use crate::{
    accounts, apps, assets, audio, bluetooth,
    content::info_items,
    controls, datetime, display, gaming, network, preferences, privacy, updates,
    hybrid_chrome,
    model::{Card, PageId, all_cards, cards, detail_description},
    preferences::{
        ColorFilterKind, DirectScanout, Language, MouseButton, NightSchedule, PrefsAction,
        Preferences, PreferencesStore, SecretBackend, TaskbarAlignment, TouchpadGesture, VrrMode,
    },
    system::SystemInfo,
};

const BG: gpui::Rgba = rgb_const(0x202020);
const SIDEBAR: gpui::Rgba = BG;
const CARD: gpui::Rgba = rgba_const(0xffffff0d);
const CARD_HOVER: gpui::Rgba = rgba_const(0xffffff15);
const CARD_ACTIVE: gpui::Rgba = rgba_const(0xffffff09);
const BORDER: gpui::Rgba = rgba_const(0x0000002e);
const TEXT: gpui::Rgba = rgb_const(0xffffff);
const MUTED: gpui::Rgba = rgba_const(0xffffffc9);
const TERTIARY: gpui::Rgba = rgba_const(0xffffff8b);
const ACCENT: gpui::Rgba = rgb_const(0x4cc2ff);
const ACCENT_HOVER: gpui::Rgba = rgb_const(0x70d1ff);
// Hinweistexte sind bewusst neutral: keine gelben Banner auf fertigen
// Seiten oder in Menüs. Tatsächliche Fehler verwenden ERROR_BG/ERROR_TEXT.
const ERROR_BG: gpui::Rgba = rgb_const(0x442a2a);
const ERROR_TEXT: gpui::Rgba = rgb_const(0xffb4a8);
const FLYOUT: gpui::Rgba = rgb_const(0x2c2c2c);
// GPUI quantizes alpha to eight bits: 0x0f renders the reference's #2d2d2d
// over #202020 (the continuous QML alpha 0.061 would round up to 0x10 here).
const CONTROL: gpui::Rgba = rgba_const(0xffffff0f);
const ACCENT_COLORS: &[&str] = &[
    "#5b8cff", "#ffb900", "#ff8c00", "#f7630c", "#ca5010", "#da3b01", "#ef6950", "#d13438",
    "#ff4343", "#e74856", "#e81123", "#ea005e", "#c30052", "#e3008c", "#bf0077", "#c239b3",
    "#9a0089", "#0078d4", "#0063b1", "#8e8cd8", "#6b69d6", "#8764b8", "#744da9", "#b146c2",
    "#881798", "#0099bc", "#2d7d9a", "#00b7c3", "#038387", "#00b294", "#018574", "#00cc6a",
    "#10893e", "#7a7574", "#5d5a58", "#68768a", "#515c6b", "#567c73", "#486860", "#498205",
    "#107c10", "#767676", "#4c4a48", "#69797e", "#4a5459", "#647c64", "#525e54", "#847545",
];
const CONTROL_HOVER: gpui::Rgba = rgba_const(0xffffff16);
const CONTROL_BORDER: gpui::Rgba = rgba_const(0xffffff12);
const TRANSPARENT: gpui::Rgba = rgba_const(0x00000000);
// Grüner Haken für den "ok"-Zustand der Sicherheitskacheln.
const OK_GREEN: gpui::Rgba = rgb_const(0x107c10);

#[derive(Clone, Debug)]
struct Hit {
    target: PageId,
    title: String,
    glyph: &'static str,
    navigation: bool,
}

#[derive(Clone)]
enum NetworkAction {
    Wifi(bool),
    Scan,
    Connect(String, String, bool),
    Disconnect(String),
    Forget(String),
    EthernetFeature(String, String, bool),
    EthernetRing(String, u32, u32),
    EthernetCoalesce(String, u32, u32),
    EthernetWol(String, bool),
    EthernetEee(String, bool),
    EthernetMtu(String, u32),
}

fn network_snapshot(
    page: PageId,
    requested_device: Option<String>,
) -> (
    network::NetworkState,
    Option<(String, network::EthernetDetails)>,
) {
    let state = network::NetworkState::load();
    let details = if page == PageId::Ethernet {
        let device = requested_device.or_else(|| {
            state
                .ethernet_devices()
                .next()
                .map(|device| device.device.clone())
        });
        device.map(|device| {
            let details = network::EthernetDetails::load(&device);
            (device, details)
        })
    } else {
        None
    };
    (state, details)
}

/// Alles, was die Apps-Seiten aus dem apps-Backend brauchen, wird in einem
/// Hintergrund-Task gelesen: Katalog (inkl. pacman-System-App-Markierung),
/// MIME-Datenbank, mimeapps.list, mimeinfo.cache und die 15 Kategorien.
/// Geschrieben wird hier nichts; die Write-API des Backends
/// (apply_config_edit/build_set_default_*) wird von der UI nicht aufgerufen.
struct AppsSnapshot {
    catalog: apps::AppCatalog,
    mime_db: apps::MimeDb,
    mime_apps: apps::MimeApps,
    mime_cache: apps::MimeInfoCache,
    categories: Vec<apps::CategoryInfo>,
}

/// Die Display-Abfragen sind unabhängig: Ein Helligkeits- oder Richtlinienfehler
/// darf den weiterhin lesbaren Ausgabezustand nicht verdecken und umgekehrt.
struct DisplaySnapshot {
    state: Result<display::DisplayState, String>,
    brightness: Result<display::BrightnessState, String>,
    scanout_policy: Result<preferences::ScanoutPolicy, String>,
}

fn display_snapshot(store: &Result<PreferencesStore, String>) -> DisplaySnapshot {
    let scanout_policy = match store {
        Ok(store) => store.query_scanout_policy(),
        Err(error) => Err(error.clone()),
    };
    DisplaySnapshot {
        state: display::query_state(),
        brightness: display::query_brightness(),
        scanout_policy,
    }
}

/// GamingState::load ist ausschließlich lesend. HOME wird hier zusätzlich
/// geprüft, weil das Backend fehlende lokale Dateien als leeren Bestand
/// behandelt; ein fehlendes Benutzerverzeichnis wird daher nicht als
/// erfolgreich geladener Gaming-Stand ausgegeben.
fn gaming_snapshot() -> Result<gaming::GamingState, String> {
    gaming::home_dir()
        .map_err(|error| format!("Gaming-Bestand konnte nicht gelesen werden: {error}"))?;
    let state = gaming::GamingState::load();
    if state.error.is_empty() {
        Ok(state)
    } else {
        Err(state.error.clone())
    }
}

fn readable_outputs(
    state: &display::DisplayState,
) -> impl Iterator<Item = &display::OutputState> {
    state.outputs.iter().filter_map(|item| item.result.as_ref().ok())
}

fn transform_label(transform: display::Transform) -> String {
    match transform {
        display::Transform::Normal => "Landschaft".to_owned(),
        display::Transform::Rotate90 => "Porträt".to_owned(),
        display::Transform::Rotate180 => "Querformat gespiegelt".to_owned(),
        display::Transform::Rotate270 => "Hochformat gespiegelt".to_owned(),
        display::Transform::Flipped => "Horizontal gespiegelt".to_owned(),
        display::Transform::Flipped90 => "Porträt, horizontal gespiegelt".to_owned(),
        display::Transform::Flipped180 => "Querformat, horizontal gespiegelt".to_owned(),
        display::Transform::Flipped270 => "Hochformat, horizontal gespiegelt".to_owned(),
        display::Transform::Unknown(raw) => format!("Unbekannte Ausrichtung ({raw})"),
    }
}

fn brightness_mechanism_label(mechanism: &display::BrightnessMechanism) -> String {
    match mechanism {
        display::BrightnessMechanism::Ddc => "DDC/CI".to_owned(),
        display::BrightnessMechanism::Backlight => "Hintergrundbeleuchtung".to_owned(),
        display::BrightnessMechanism::Unknown(name) => format!("Unbekannter Mechanismus: {name}"),
    }
}

fn brightness_status_label(status: &display::BrightnessStatus) -> String {
    match status {
        display::BrightnessStatus::Probing => "Wird geprüft".to_owned(),
        display::BrightnessStatus::Ready => "Bereit".to_owned(),
        display::BrightnessStatus::Unsupported => {
            "Bei diesem Display kann die Helligkeit nicht geändert werden".to_owned()
        }
        display::BrightnessStatus::NoAnswer => "Keine Antwort vom Display".to_owned(),
        display::BrightnessStatus::NoAccess => "Kein Zugriff auf das Display".to_owned(),
        display::BrightnessStatus::NoBus => "Kein Bus für die Helligkeitssteuerung verfügbar".to_owned(),
        display::BrightnessStatus::NotResponding => "Dieser Bildschirm antwortet nicht".to_owned(),
        display::BrightnessStatus::Off => "Aus".to_owned(),
        display::BrightnessStatus::Unknown(name) => format!("Unbekannter Status: {name}"),
    }
}

fn trimmed_decimal(value: f64) -> String {
    let mut text = format!("{value:.2}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

fn format_scale(scale: f64) -> String {
    format!("{}%", trimmed_decimal(scale * 100.0))
}

fn format_refresh_rate(refresh_mhz: u32) -> String {
    format!("{} Hz", trimmed_decimal(refresh_mhz as f64 / 1000.0).replace('.', ","))
}

fn apps_snapshot() -> AppsSnapshot {
    let mut catalog = match apps::AppCatalog::load() {
        Ok(catalog) => catalog,
        Err(error) => {
            return AppsSnapshot {
                catalog: apps::AppCatalog {
                    entries: Vec::new(),
                    errors: vec![error],
                },
                mime_db: apps::MimeDb::default(),
                mime_apps: apps::MimeApps::default(),
                mime_cache: apps::MimeInfoCache::default(),
                categories: Vec::new(),
            };
        }
    };
    catalog.mark_system_apps();
    let mime_db = apps::MimeDb::load();
    let mime_apps = apps::MimeApps::load();
    let mime_cache = apps::MimeInfoCache::load();
    let categories = apps::categories(&catalog, &mime_apps, &mime_db);
    // Icon-Cache außerhalb des UI-Threads vorwärmen, damit das Rendern der
    // Listen keine Dateizugriffe mehr macht.
    for entry in catalog.all() {
        let _ = assets::themed_icon(&entry.icon);
    }
    for category in &categories {
        let _ = assets::themed_icon(category.icon);
        if let Some(current) = &category.current {
            let _ = assets::themed_icon(&current.icon);
        }
    }
    AppsSnapshot {
        catalog,
        mime_db,
        mime_apps,
        mime_cache,
        categories,
    }
}

fn input_number(input: &Entity<TextInput>, cx: &App, label: &str) -> Result<u32, String> {
    let text = input.read(cx).text().trim();
    text.parse::<u32>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| format!("{label}: bitte eine positive ganze Zahl eingeben"))
}

fn format_short_local_datetime(unix: i64, offset_seconds: i64) -> String {
    let civil = updates::civil_from_unix(unix.max(0) as u64, offset_seconds);
    format!(
        "{:02}.{:02}.{:02} {:02}:{:02}",
        civil.day,
        civil.month,
        civil.year.rem_euclid(100),
        civil.hour,
        civil.minute
    )
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Uhrzeit und Datum der alten DateTimePage, in deutscher Sprache und lokaler
/// Zeitzone. 1970-01-01 war ein Donnerstag (Index 3 bei Montag = 0).
fn german_datetime_text(unix: i64, offset_seconds: i64) -> (String, String) {
    let civil = updates::civil_from_unix(unix.max(0) as u64, offset_seconds);
    let local_days = (unix + offset_seconds).div_euclid(86_400);
    let weekday = (local_days + 3).rem_euclid(7) as u32;
    let clock = datetime::format_clock_hhmm(civil.hour, civil.minute).unwrap_or_default();
    let date = datetime::format_date_de(
        weekday,
        civil.day,
        civil.month,
        civil.year as i32,
    )
    .unwrap_or_default();
    (clock, date)
}

#[derive(Clone)]
enum UpdatesAction {
    Check,
    Install,
}

#[derive(Clone)]
enum DateTimeAction {
    SetNtp(bool),
    SetTimezone(String),
}

#[derive(Clone)]
enum BluetoothAction {
    Power(bool),
    Adapter(String),
    Connect(String),
    Disconnect(String),
    Cancel(String),
    Remove(String),
    Rename(String, String),
    Search,
    StopVisible,
    PairingInfo,
    StopSearch(u64),
    Reload,
}

/// Aktionen der Sicherheitsseiten. Alle schreiben erst beim Aufruf; sie
/// werden ausschließlich aus Klick-Handlern in einem Hintergrund-Task
/// ausgeführt und danach wird der Zustand neu (lesend) geladen.
#[derive(Clone)]
enum PrivacyAction {
    FirewallSetEnabled(bool),
    FirewallAddRule(String, String, bool),
    FirewallRemoveRule(String, String, bool),
    AntivirusSetRealtime(bool),
    AntivirusUpdateDefinitions,
    AdGuardSetProtection(bool),
    AdGuardSetFilterEnabled(i64, bool),
    AdGuardUpdateFilters,
    AdGuardSetDns(String, String),
    AdGuardSignIn(String, String, String),
    AdGuardSignOut,
}

/// Eine schreibende preferences-Aktion, die serialisiert im Hintergrund
/// ausgeführt wird. Wie bei den Sicherheitsaktionen gilt: erst schreiben,
/// dann lesend neu laden, Fehler ehrlich anzeigen.
#[derive(Clone)]
enum PrefsJob {
    Apply(PrefsAction),
    ClearClipboard,
}

/// Ergebnis eines prefs-Auftrags: Fehler, der wahrheitliche neu geladene
/// Stand (wenn das Laden klappte) und eine optionale Erfolgsmeldung.
struct PrefsOutcome {
    error: Option<String>,
    state: Option<Preferences>,
    notice: Option<String>,
}

impl PrefsOutcome {
    fn failed(error: String) -> Self {
        Self { error: Some(error), state: None, notice: None }
    }
}

/// Auswahl der Eigenschaftenseite. `direction == None` bezeichnet ein
/// ausgeschaltetes Gerät ohne Endpunkt, genau wie in SoundDevicePage.qml.
#[derive(Clone, Debug, Default)]
struct SoundSelection {
    direction: Option<audio::Direction>,
    endpoint_name: String,
    device_name: String,
}

/// Schreibende Audio-Aktionen werden ausschliesslich aus echten
/// Benutzer-Handlern erzeugt und serialisiert im Hintergrund ausgefuehrt.
#[derive(Clone)]
enum AudioAction {
    SetDefault(audio::Direction, String),
    SetVolume(audio::Direction, String, f64),
    SetMuted(audio::Direction, String, bool),
    SetBalance(audio::Direction, String, f64),
    SetProfile(String, i64),
    SetSampleRate(u32),
    RestartAudio,
    SetAppVolume(String, f64),
    SetAppMuted(String, bool),
    SetAppTarget(String, audio::Direction, String),
    ResetApps,
}

impl AudioAction {
    /// Slider-Aktionen desselben Reglers werden waehrend eines laufende
    /// Schreibvorgangs auf den neuesten echten Zieh-Wert zusammengefuehrt.
    fn slider_key(&self) -> Option<String> {
        match self {
            Self::SetVolume(direction, name, _) => {
                Some(format!("endpoint-volume-{}-{name}", direction.kind()))
            }
            Self::SetBalance(direction, name, _) => {
                Some(format!("endpoint-balance-{}-{name}", direction.kind()))
            }
            Self::SetAppVolume(key, _) => Some(format!("app-volume-{key}")),
            _ => None,
        }
    }
}

fn run_audio_action(action: AudioAction) -> Result<(), String> {
    match action {
        AudioAction::SetDefault(direction, name) => audio::set_default(direction, &name),
        AudioAction::SetVolume(direction, name, value) => {
            audio::set_volume(direction, &name, value)
        }
        AudioAction::SetMuted(direction, name, muted) => {
            audio::set_muted(direction, &name, muted)
        }
        AudioAction::SetBalance(direction, name, balance) => {
            audio::set_balance(direction, &name, balance)
        }
        AudioAction::SetProfile(device, index) => audio::set_profile(&device, index),
        AudioAction::SetSampleRate(rate) => audio::set_sample_rate(rate),
        AudioAction::RestartAudio => audio::restart_audio(),
        AudioAction::SetAppVolume(key, value) => audio::set_app_volume(&key, value),
        AudioAction::SetAppMuted(key, muted) => audio::set_app_muted(&key, muted),
        AudioAction::SetAppTarget(key, direction, target) => {
            audio::set_app_target(&key, direction, &target)
        }
        AudioAction::ResetApps => audio::reset_apps(),
    }
}

/// Beschriftung der Bildschirm-aus-Minuten wie in der alten App.
fn minutes_label(minutes: i32) -> String {
    match minutes {
        0 => "Nie".to_owned(),
        1 => "1 Minute".to_owned(),
        60 => "1 Stunde".to_owned(),
        value if value < 60 => format!("{value} Minuten"),
        value => format!("{} Stunden", value / 60),
    }
}

fn power_profile_label(profile: &str) -> &str {
    match profile {
        "power-saver" => "Energiesparmodus",
        "balanced" => "Ausgeglichen",
        "performance" => "Beste Performance",
        other => other,
    }
}

/// Seiten, die ihre Werte aus dem preferences-Backend lesen.
fn uses_prefs(page: PageId) -> bool {
    matches!(
        page,
        PageId::Notifications
            | PageId::Focus
            | PageId::Power
            | PageId::Clipboard
            | PageId::CredentialSetup
            | PageId::Mouse
            | PageId::Touchpad
            | PageId::Accessibility
            | PageId::Taskbar
            | PageId::TimeLanguage
            | PageId::Keyboard
            | PageId::KeyboardLayouts
            | PageId::KeyboardTyping
            | PageId::NightLight
            | PageId::Display
    )
}

fn preferences_page(page: PageId) -> bool {
    uses_prefs(page)
        || matches!(page, PageId::Personalization | PageId::Background | PageId::Colors)
}

fn external_interval(page: PageId) -> Option<u64> {
    // Display uses the old five-second output poll for both outputs and prefs.
    if page == PageId::Display {
        return Some(5);
    }
    if preferences_page(page) {
        return Some(1);
    }
    match page {
        PageId::Accounts | PageId::DateTime | PageId::Network => Some(5),
        PageId::Bluetooth => Some(3),
        PageId::Gaming | PageId::Ethernet | PageId::Privacy | PageId::Virus
        | PageId::Firewall | PageId::AdGuard => Some(10),
        PageId::InstalledApps | PageId::DefaultApps | PageId::DefaultApp => Some(30),
        _ => None,
    }
}

fn external_page(page: PageId) -> bool {
    external_interval(page).is_some()
}

pub struct SettingsApp {
    search: Entity<TextInput>,
    current: PageId,
    history: Vec<PageId>,
    history_index: usize,
    info: SystemInfo,
    last_error: Option<String>,
    display_state: Option<display::DisplayState>,
    display_brightness: Option<display::BrightnessState>,
    display_loaded: bool,
    display_busy: bool,
    display_revision: u64,
    display_error: Option<String>,
    display_brightness_error: Option<String>,
    display_scanout_overridden: Option<bool>,
    display_scanout_error: Option<String>,
    gaming_state: Option<gaming::GamingState>,
    gaming_loaded: bool,
    gaming_busy: bool,
    gaming_revision: u64,
    gaming_error: Option<String>,
    audio_state: audio::AudioState,
    audio_loaded: bool,
    audio_busy: bool,
    audio_refreshing: bool,
    audio_revision: u64,
    audio_error: Option<String>,
    audio_read_error: Option<String>,
    audio_poll_running: bool,
    audio_poll_revision: u64,
    audio_hotplug: audio::AudioHotplugTracker,
    audio_hotplug_events: Vec<audio::AudioHotplugEvent>,
    audio_hotplug_warnings: Vec<String>,
    audio_policy: Option<audio::DevicePolicyRecommendation>,
    audio_queue: Vec<AudioAction>,
    audio_open_choice: Option<String>,
    audio_slider_live: HashMap<String, f64>,
    audio_slider_drags: RefCell<HashMap<String, Rc<Cell<bool>>>>,
    sound_selection: SoundSelection,
    image_scale: f32,
    bluetooth_state: bluetooth::BluetoothState,
    bluetooth_error: Option<String>,
    bluetooth_loaded: bool,
    bluetooth_busy: bool,
    bluetooth_search_lease: Option<u64>,
    network_state: network::NetworkState,
    network_loaded: bool,
    network_busy: bool,
    network_revision: u64,
    network_error: Option<String>,
    network_expanded: Option<String>,
    ethernet_device: Option<String>,
    ethernet_details: network::EthernetDetails,
    ethernet_loaded: bool,
    ethernet_ring_rx: Entity<TextInput>,
    ethernet_ring_tx: Entity<TextInput>,
    ethernet_coalesce_rx: Entity<TextInput>,
    ethernet_coalesce_tx: Entity<TextInput>,
    ethernet_mtu: Entity<TextInput>,
    updates_state: updates::UpdatesState,
    updates_loaded: bool,
    updates_busy: bool,
    updates_utc_offset: i64,
    accounts_state: accounts::AccountsState,
    accounts_loaded: bool,
    accounts_busy: bool,
    accounts_revision: u64,
    accounts_error: Option<String>,
    accounts_notice: Option<String>,
    accounts_name_input: Entity<TextInput>,
    accounts_name_editing: bool,
    datetime_state: datetime::DateTimeState,
    datetime_loaded: bool,
    datetime_busy: bool,
    datetime_revision: u64,
    datetime_error: Option<String>,
    datetime_now_unix: i64,
    datetime_utc_offset: i64,
    datetime_clock_running: bool,
    datetime_clock_revision: u64,
    open_choice: Option<&'static str>,
    privacy_state: privacy::PrivacyState,
    privacy_loaded: bool,
    privacy_busy: bool,
    privacy_revision: u64,
    privacy_error: Option<String>,
    privacy_notice: Option<String>,
    scan_report: Option<privacy::ScanReport>,
    scan_busy: bool,
    firewall_protocol: usize,
    virus_scan_path: Entity<TextInput>,
    firewall_port: Entity<TextInput>,
    adguard_user: Entity<TextInput>,
    adguard_password: Entity<TextInput>,
    adguard_primary_dns: Entity<TextInput>,
    adguard_secondary_dns: Entity<TextInput>,
    prefs_store: Result<PreferencesStore, String>,
    prefs: Preferences,
    prefs_loaded: bool,
    prefs_busy: bool,
    prefs_refreshing: bool,
    prefs_revision: u64,
    external_poll_running: bool,
    external_poll_revision: u64,
    external_poll_tick: u64,
    prefs_error: Option<String>,
    prefs_notice: Option<String>,
    system_wallpapers: Vec<String>,
    system_wallpapers_loaded: bool,
    system_wallpapers_busy: bool,
    system_wallpapers_revision: u64,
    system_wallpapers_error: Option<String>,
    colors_custom: bool,
    wallpaper_path_input: Entity<TextInput>,
    prefs_queue: Vec<(&'static str, PrefsJob)>,
    slider_drags: HashMap<&'static str, Rc<Cell<bool>>>,
    slider_live: HashMap<&'static str, i32>,
    layout_input: Entity<TextInput>,
    layout_variant_input: Entity<TextInput>,
    typing_test: Entity<TextInput>,
    apps_catalog: apps::AppCatalog,
    apps_mime_db: apps::MimeDb,
    apps_mime_apps: apps::MimeApps,
    apps_mime_cache: apps::MimeInfoCache,
    apps_categories: Vec<apps::CategoryInfo>,
    apps_uninstall: HashMap<String, apps::UninstallInspection>,
    apps_loaded: bool,
    apps_busy: bool,
    apps_revision: u64,
    apps_error: Option<String>,
    apps_inspect_busy: bool,
    apps_query: Entity<TextInput>,
    default_type_query: Entity<TextInput>,
    default_app_filter: Entity<TextInput>,
    selected_app: Option<String>,
    _search_subscription: Subscription,
    // Halten die Feld-Abonnements am Leben, damit sich Knopf-Zustände beim
    // Tippen aktualisieren (wie das "usable" der alten App).
    _field_subscriptions: Vec<Subscription>,
}

impl SettingsApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, initial_page: PageId) -> Self {
        let search = cx.new(|cx| TextInput::new("Einstellung suchen", cx).key_stop());
        let subscription = cx.subscribe_in(&search, window, Self::on_search);
        let ethernet_ring_rx = cx.new(|cx| TextInput::new("RX", cx).key_stop());
        let ethernet_ring_tx = cx.new(|cx| TextInput::new("TX", cx).key_stop());
        let ethernet_coalesce_rx = cx.new(|cx| TextInput::new("RX (µs)", cx).key_stop());
        let ethernet_coalesce_tx = cx.new(|cx| TextInput::new("TX (µs)", cx).key_stop());
        let ethernet_mtu = cx.new(|cx| TextInput::new("MTU", cx).key_stop());
        let virus_scan_path = cx.new(|cx| {
            TextInput::new("Der zu prüfende Ordner (leer: Ihr Benutzerordner)", cx).key_stop()
        });
        let firewall_port = cx.new(|cx| TextInput::new("Port", cx).key_stop());
        let adguard_user = cx.new(|cx| TextInput::new("Benutzer", cx).key_stop());
        let adguard_password = cx.new(|cx| {
            let mut input = TextInput::new("Kennwort", cx).key_stop();
            input.set_masked(true, cx);
            input
        });
        let adguard_primary_dns = cx.new(|cx| TextInput::new("Primärer DNS-Server", cx).key_stop());
        let adguard_secondary_dns = cx.new(|cx| TextInput::new("Sekundärer DNS-Server", cx).key_stop());
        let layout_input = cx.new(|cx| TextInput::new("Layout (z. B. de)", cx).key_stop());
        let layout_variant_input = cx.new(|cx| TextInput::new("Variante (optional)", cx).key_stop());
        let typing_test = cx.new(|cx| TextInput::new("Halte eine Taste hier gedrückt", cx).key_stop());
        let wallpaper_path_input = cx.new(|cx| {
            TextInput::new("Pfad zu einem Bild", cx).key_stop()
        });
        let accounts_name_input = cx.new(|cx| TextInput::new("Ihr Name", cx).key_stop());
        let apps_query = cx.new(|cx| TextInput::new("Apps suchen", cx).key_stop());
        let default_type_query =
            cx.new(|cx| TextInput::new("Geben Sie einen Dateityp ein", cx).key_stop());
        let default_app_filter = cx.new(|cx| TextInput::new("Apps suchen", cx).key_stop());
        let local_utc_offset = updates::local_utc_offset_seconds();
        // Bei jeder Änderung neu zeichnen, damit die von der Eingabe abhängigen
        // Knopf-Zustände (Port/Benutzer/DNS/Layout) live bleiben.
        let field_subscriptions = vec![
            cx.subscribe_in(&firewall_port, window, Self::on_field_changed),
            cx.subscribe_in(&adguard_user, window, Self::on_field_changed),
            cx.subscribe_in(&adguard_primary_dns, window, Self::on_field_changed),
            cx.subscribe_in(&layout_input, window, Self::on_field_changed),
            cx.subscribe_in(&layout_variant_input, window, Self::on_field_changed),
            cx.subscribe_in(&accounts_name_input, window, Self::on_field_changed),
            cx.subscribe_in(&default_type_query, window, Self::on_field_changed),
            cx.subscribe_in(&default_app_filter, window, Self::on_field_changed),
            // Die App-Suche zieht zusätzlich fehlende Deinstallations-Prüfungen nach.
            cx.subscribe_in(&apps_query, window, Self::on_apps_query_changed),
        ];
        let slider_drags: HashMap<&'static str, Rc<Cell<bool>>> = [
            "mouse-speed",
            "mouse-scroll",
            "touchpad-speed",
            "a11y-duration",
            "kbd-delay",
            "kbd-rate",
            "typing-delay",
            "typing-rate",
            "night-temp",
        ]
        .into_iter()
        .map(|id| (id, Rc::new(Cell::new(false))))
        .collect();
        let initial_page = if initial_page == PageId::BluetoothDevices {
            PageId::Bluetooth
        } else {
            initial_page
        };
        let mut app = Self {
            search,
            current: initial_page,
            history: vec![initial_page],
            history_index: 0,
            info: SystemInfo::load(),
            last_error: None,
            display_state: None,
            display_brightness: None,
            display_loaded: false,
            display_busy: false,
            display_revision: 0,
            display_error: None,
            display_brightness_error: None,
            display_scanout_overridden: None,
            display_scanout_error: None,
            gaming_state: None,
            gaming_loaded: false,
            gaming_busy: false,
            gaming_revision: 0,
            gaming_error: None,
            audio_state: audio::AudioState::default(),
            audio_loaded: false,
            audio_busy: false,
            audio_refreshing: false,
            audio_revision: 0,
            audio_error: None,
            audio_read_error: None,
            audio_poll_running: false,
            audio_poll_revision: 0,
            audio_hotplug: audio::AudioHotplugTracker::default(),
            audio_hotplug_events: Vec::new(),
            audio_hotplug_warnings: Vec::new(),
            audio_policy: None,
            audio_queue: Vec::new(),
            audio_open_choice: None,
            audio_slider_live: HashMap::new(),
            audio_slider_drags: RefCell::new(HashMap::new()),
            sound_selection: SoundSelection::default(),
            image_scale: window.scale_factor(),
            bluetooth_state: bluetooth::BluetoothState::default(),
            bluetooth_error: None,
            bluetooth_loaded: false,
            bluetooth_busy: false,
            bluetooth_search_lease: None,
            network_state: network::NetworkState::default(),
            network_loaded: false,
            network_busy: false,
            network_revision: 0,
            network_error: None,
            network_expanded: None,
            ethernet_device: None,
            ethernet_details: network::EthernetDetails::default(),
            ethernet_loaded: false,
            ethernet_ring_rx,
            ethernet_ring_tx,
            ethernet_coalesce_rx,
            ethernet_coalesce_tx,
            ethernet_mtu,
            updates_state: updates::UpdatesState::load(),
            updates_loaded: false,
            updates_busy: false,
            updates_utc_offset: local_utc_offset,
            accounts_state: accounts::AccountsState::default(),
            accounts_loaded: false,
            accounts_busy: false,
            accounts_revision: 0,
            accounts_error: None,
            accounts_notice: None,
            accounts_name_input,
            accounts_name_editing: false,
            datetime_state: datetime::DateTimeState::default(),
            datetime_loaded: false,
            datetime_busy: false,
            datetime_revision: 0,
            datetime_error: None,
            datetime_now_unix: unix_now(),
            datetime_utc_offset: local_utc_offset,
            datetime_clock_running: false,
            datetime_clock_revision: 0,
            open_choice: None,
            privacy_state: privacy::PrivacyState::default(),
            privacy_loaded: false,
            privacy_busy: false,
            privacy_revision: 0,
            privacy_error: None,
            privacy_notice: None,
            scan_report: None,
            scan_busy: false,
            firewall_protocol: 0,
            virus_scan_path,
            firewall_port,
            adguard_user,
            adguard_password,
            adguard_primary_dns,
            adguard_secondary_dns,
            prefs_store: PreferencesStore::from_env(),
            prefs: Preferences::default(),
            prefs_loaded: false,
            prefs_busy: false,
            prefs_refreshing: false,
            prefs_revision: 0,
            external_poll_running: false,
            external_poll_revision: 0,
            external_poll_tick: 0,
            prefs_error: None,
            prefs_notice: None,
            system_wallpapers: Vec::new(),
            system_wallpapers_loaded: false,
            system_wallpapers_busy: false,
            system_wallpapers_revision: 0,
            system_wallpapers_error: None,
            colors_custom: false,
            wallpaper_path_input,
            prefs_queue: Vec::new(),
            slider_drags,
            slider_live: HashMap::new(),
            layout_input,
            layout_variant_input,
            typing_test,
            apps_catalog: apps::AppCatalog::default(),
            apps_mime_db: apps::MimeDb::default(),
            apps_mime_apps: apps::MimeApps::default(),
            apps_mime_cache: apps::MimeInfoCache::default(),
            apps_categories: Vec::new(),
            apps_uninstall: HashMap::new(),
            apps_loaded: false,
            apps_busy: false,
            apps_revision: 0,
            apps_error: None,
            apps_inspect_busy: false,
            apps_query,
            default_type_query,
            default_app_filter,
            selected_app: None,
            _search_subscription: subscription,
            _field_subscriptions: field_subscriptions,
        };
        if initial_page != PageId::System {
            app.page_changed(PageId::System, initial_page, cx);
        }
        app
    }

    /// Übernimmt einen gelesenen Stand. Bei einem Ladefehler bleibt der letzte
    /// gültige Stand sichtbar; insbesondere wird daraus kein Massen-Remove.
    fn accept_audio_snapshot(&mut self, state: audio::AudioState, cx: &mut Context<Self>) {
        self.audio_loaded = true;
        if state.available {
            match self.audio_hotplug.observe(&state) {
                Ok(update) => {
                    self.audio_read_error = None;
                    self.audio_hotplug_warnings = update.warnings;
                    self.audio_hotplug_events.extend(update.events);
                    let excess = self.audio_hotplug_events.len().saturating_sub(8);
                    if excess > 0 {
                        self.audio_hotplug_events.drain(0..excess);
                    }
                    self.audio_state = state;
                }
                Err(error) => {
                    self.audio_read_error = Some(error.message().to_owned());
                }
            }
        } else {
            let detail = state.errors.join("; ");
            self.audio_read_error = Some(if self.audio_state.available {
                format!("Audio-Status konnte nicht gelesen werden; der letzte gültige Stand bleibt angezeigt. {detail}")
            } else {
                format!("Ton ist nicht verfügbar. {detail}")
            });
            if !self.audio_state.available {
                self.audio_state = state;
            }
        }
        cx.notify();
    }

    /// Audio ausschliesslich lesend und ausserhalb des UI-Threads laden.
    fn reload_audio(&mut self, cx: &mut Context<Self>) {
        if self.audio_busy || self.audio_refreshing {
            return;
        }
        self.audio_revision = self.audio_revision.wrapping_add(1);
        let revision = self.audio_revision;
        self.audio_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let state = cx
                .background_executor()
                .spawn(async { audio::load_state() })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.audio_revision != revision {
                    return;
                }
                this.audio_busy = false;
                this.accept_audio_snapshot(state, cx);
                if !this.audio_queue.is_empty() {
                    let next = this.audio_queue.remove(0);
                    this.start_audio_action(next, cx);
                }
            });
        })
        .detach();
    }

    /// Lesende Aktualisierung ohne die Bedienelemente als schreibend busy zu
    /// markieren. Eine gleichzeitige Nutzeraktion invalidiert diesen Read.
    fn refresh_audio(&mut self, cx: &mut Context<Self>) {
        if self.audio_busy || self.audio_refreshing {
            return;
        }
        self.audio_revision = self.audio_revision.wrapping_add(1);
        let revision = self.audio_revision;
        self.audio_refreshing = true;
        cx.spawn(async move |this, cx| {
            let state = cx
                .background_executor()
                .spawn(async { audio::load_state() })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.audio_refreshing = false;
                if this.audio_revision != revision {
                    return;
                }
                this.accept_audio_snapshot(state, cx);
                if !this.audio_queue.is_empty() && !this.audio_busy {
                    let next = this.audio_queue.remove(0);
                    this.start_audio_action(next, cx);
                }
            });
        })
        .detach();
    }

    /// Ein Sekunden-Takt nur auf Sound/SoundDevice/VolumeMixer. Die Revision
    /// beendet alte Tasks verlässlich, wenn die Seite verlassen wird.
    fn start_audio_polling(&mut self, cx: &mut Context<Self>) {
        if self.audio_poll_running {
            return;
        }
        self.audio_poll_running = true;
        self.audio_poll_revision = self.audio_poll_revision.wrapping_add(1);
        let revision = self.audio_poll_revision;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .spawn(async { std::thread::sleep(Duration::from_secs(1)) })
                    .await;
                let active = this
                    .update(cx, |this, cx| {
                        if this.audio_poll_revision != revision {
                            return false;
                        }
                        if !matches!(
                            this.current,
                            PageId::Sound | PageId::SoundDevice | PageId::VolumeMixer
                        ) {
                            this.audio_poll_running = false;
                            return false;
                        }
                        this.refresh_audio(cx);
                        true
                    })
                    .unwrap_or(false);
                if !active {
                    break;
                }
            }
        })
        .detach();
    }

    /// Vom Klick-, Auswahl- oder Slider-Handler aufgerufene Schreibaktion.
    /// Hintergründe lesen nach jedem Schreiben den kompletten Stand erneut.
    fn audio_action(&mut self, action: AudioAction, cx: &mut Context<Self>) {
        if self.audio_busy {
            if let Some(key) = action.slider_key() {
                self.audio_queue.retain(|pending| {
                    pending.slider_key().as_deref() != Some(key.as_str())
                });
            }
            self.audio_queue.push(action);
            return;
        }
        self.start_audio_action(action, cx);
    }

    fn start_audio_action(&mut self, action: AudioAction, cx: &mut Context<Self>) {
        self.audio_revision = self.audio_revision.wrapping_add(1);
        let revision = self.audio_revision;
        let restart = matches!(action, AudioAction::RestartAudio);
        self.audio_busy = true;
        self.audio_error = None;
        self.audio_policy = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (result, state) = cx
                .background_executor()
                .spawn(async move {
                    let result = run_audio_action(action);
                    // Zusaetzlich zur Read-back-Pruefung im Backend wird der
                    // tatsaechlich gelesene Stand fuer alle drei Seiten genutzt.
                    let state = audio::load_state();
                    (result, state)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.audio_revision != revision {
                    return;
                }
                this.audio_busy = false;
                if restart {
                    // Nach einem bewussten Neustart ist der vorherige Graph
                    // keine geeignete Hotplug-Referenz mehr.
                    this.audio_hotplug.reset();
                    this.audio_hotplug_events.clear();
                    this.audio_hotplug_warnings.clear();
                }
                this.accept_audio_snapshot(state, cx);
                this.audio_error = result.err();
                // Bei einem Fehler keine unbestätigte Live-Position stehen
                // lassen. Bei Erfolg bleibt nur ein aktiv gezogener Regler
                // auf seinem Live-Wert.
                if this.audio_error.is_some() {
                    this.audio_slider_live.clear();
                } else {
                    let drags = this.audio_slider_drags.borrow();
                    this.audio_slider_live.retain(|id, _| {
                        drags.get(id).map(|dragging| dragging.get()).unwrap_or(false)
                    });
                    drop(drags);
                }
                cx.notify();
                if !this.audio_queue.is_empty() {
                    let next = this.audio_queue.remove(0);
                    this.start_audio_action(next, cx);
                }
            });
        })
        .detach();
    }

    fn reload_bluetooth(&mut self, cx: &mut Context<Self>) {
        if self.bluetooth_busy {
            return;
        }
        self.bluetooth_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async { bluetooth::BluetoothState::load() })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.bluetooth_busy = false;
                match result {
                    Ok(state) => {
                        this.bluetooth_state = state;
                        this.bluetooth_loaded = true;
                        this.bluetooth_error = None;
                    }
                    Err(error) => this.bluetooth_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn bluetooth_action(&mut self, action: BluetoothAction, cx: &mut Context<Self>) {
        if self.bluetooth_busy {
            return;
        }
        self.bluetooth_busy = true;
        self.bluetooth_error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (lease, result) = cx
                .background_executor()
                .spawn(async move {
                    let action_result: Result<Option<u64>, String> = match action {
                        BluetoothAction::Power(on) => bluetooth::set_powered(on).map(|()| None),
                        BluetoothAction::Adapter(address) => {
                            bluetooth::use_adapter(&address).map(|()| None)
                        }
                        BluetoothAction::Connect(path) => bluetooth::connect(&path).map(|()| None),
                        BluetoothAction::Disconnect(path) => {
                            bluetooth::disconnect(&path).map(|()| None)
                        }
                        BluetoothAction::Cancel(path) => bluetooth::cancel(&path).map(|()| None),
                        BluetoothAction::Remove(path) => bluetooth::remove(&path).map(|()| None),
                        BluetoothAction::Rename(path, name) => {
                            bluetooth::rename(&path, &name).map(|()| None)
                        }
                        BluetoothAction::Search => bluetooth::start_search(true).map(Some),
                        BluetoothAction::StopVisible => {
                            bluetooth::stop_being_visible().map(|()| None)
                        }
                        BluetoothAction::PairingInfo => bluetooth::questions().map(|_| None),
                        BluetoothAction::StopSearch(lease) => {
                            bluetooth::stop_search(lease).map(|()| None)
                        }
                        BluetoothAction::Reload => Ok(None),
                    };
                    match action_result {
                        Ok(lease) => (lease, bluetooth::BluetoothState::load()),
                        Err(error) => (None, Err(error)),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.bluetooth_busy = false;
                if let Some(lease) = lease {
                    this.bluetooth_search_lease = Some(lease);
                }
                match result {
                    Ok(state) => {
                        if !state.search_active() {
                            this.bluetooth_search_lease = None;
                        }
                        this.bluetooth_state = state;
                        this.bluetooth_loaded = true;
                        this.bluetooth_error = None;
                    }
                    Err(error) => this.bluetooth_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_ethernet_details(
        &mut self,
        device: String,
        details: network::EthernetDetails,
        cx: &mut Context<Self>,
    ) {
        self.ethernet_ring_rx.update(cx, |input, cx| input.set_text(details.ring_rx.to_string(), cx));
        self.ethernet_ring_tx.update(cx, |input, cx| input.set_text(details.ring_tx.to_string(), cx));
        self.ethernet_coalesce_rx.update(cx, |input, cx| input.set_text(details.coalesce_rx.to_string(), cx));
        self.ethernet_coalesce_tx.update(cx, |input, cx| input.set_text(details.coalesce_tx.to_string(), cx));
        self.ethernet_mtu.update(cx, |input, cx| input.set_text(details.mtu.to_string(), cx));
        self.ethernet_device = Some(device);
        self.ethernet_details = details;
        self.ethernet_loaded = true;
    }

    fn reload_network(&mut self, cx: &mut Context<Self>) {
        self.reload_network_inner(cx, true);
    }

    /// Externe Änderungen am Netzwerk werden gelesen, ohne gerade bearbeitete
    /// Ethernet-Textfelder mit einem automatischen Reload zu überschreiben.
    fn refresh_network(&mut self, cx: &mut Context<Self>) {
        self.reload_network_inner(cx, false);
    }

    fn reload_network_inner(&mut self, cx: &mut Context<Self>, include_details: bool) {
        if self.network_busy {
            return;
        }
        self.network_revision = self.network_revision.wrapping_add(1);
        let revision = self.network_revision;
        self.network_busy = true;
        cx.notify();
        let page = if include_details { self.current } else { PageId::Network };
        let requested_device = self.ethernet_device.clone();
        cx.spawn(async move |this, cx| {
            let (state, details) = cx
                .background_executor()
                .spawn(async move { network_snapshot(page, requested_device) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.network_revision != revision {
                    return;
                }
                this.network_busy = false;
                this.network_state = state;
                this.network_loaded = true;
                this.network_error = None;
                if let Some((device, details)) = details {
                    this.apply_ethernet_details(device, details, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn network_action(&mut self, action: NetworkAction, cx: &mut Context<Self>) {
        if self.network_busy {
            return;
        }
        self.network_revision = self.network_revision.wrapping_add(1);
        let revision = self.network_revision;
        self.network_busy = true;
        self.network_error = None;
        cx.notify();
        let page = self.current;
        let requested_device = self.ethernet_device.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let scanned = match action {
                        NetworkAction::Wifi(on) => {
                            network::set_wireless_enabled(on)?;
                            None
                        }
                        NetworkAction::Scan => Some(network::scan_wifi()?),
                        NetworkAction::Connect(ssid, password, saved) => {
                            network::connect_wifi(&ssid, &password, saved)?;
                            None
                        }
                        NetworkAction::Disconnect(device) => {
                            network::disconnect_device(&device)?;
                            None
                        }
                        NetworkAction::Forget(name) => {
                            network::forget_connection(&name)?;
                            None
                        }
                        NetworkAction::EthernetFeature(device, feature, on) => {
                            network::ethernet_set_feature(&device, &feature, on)?;
                            None
                        }
                        NetworkAction::EthernetRing(device, rx, tx) => {
                            network::ethernet_set_ring(&device, rx, tx)?;
                            None
                        }
                        NetworkAction::EthernetCoalesce(device, rx, tx) => {
                            network::ethernet_set_coalesce(&device, rx, tx)?;
                            None
                        }
                        NetworkAction::EthernetWol(device, on) => {
                            network::ethernet_set_wol(&device, on)?;
                            None
                        }
                        NetworkAction::EthernetEee(device, on) => {
                            network::ethernet_set_eee(&device, on)?;
                            None
                        }
                        NetworkAction::EthernetMtu(device, mtu) => {
                            network::ethernet_set_mtu(&device, mtu)?;
                            None
                        }
                    };
                    let (mut state, details) = network_snapshot(page, requested_device);
                    if let Some(networks) = scanned {
                        state.wifi_networks = networks;
                    }
                    Ok::<_, String>((state, details))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.network_revision != revision {
                    return;
                }
                this.network_busy = false;
                match result {
                    Ok((state, details)) => {
                        this.network_state = state;
                        this.network_loaded = true;
                        this.network_error = None;
                        if let Some((device, details)) = details {
                            this.apply_ethernet_details(device, details, cx);
                        }
                    }
                    Err(error) => this.network_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn number_field(&self, input: &Entity<TextInput>, width: f32) -> AnyElement {
        div()
            .w(px(width))
            .h(px(32.))
            .flex()
            .items_center()
            .border_b_1()
            .border_color(CONTROL_BORDER)
            .child(input.clone())
            .into_any_element()
    }

    /// Freies Textfeld: feste Breite mit `Some(width)`, sonst flexibel (flex_1).
    fn text_field(&self, input: &Entity<TextInput>, width: Option<f32>) -> AnyElement {
        let base = div()
            .h(px(32.))
            .flex()
            .items_center()
            .border_b_1()
            .border_color(CONTROL_BORDER)
            .child(input.clone());
        match width {
            Some(width) => base.w(px(width)).into_any_element(),
            None => base.flex_1().min_w_0().into_any_element(),
        }
    }

    fn network_button(
        &self,
        id: impl Into<ElementId>,
        label: &str,
        primary: bool,
        disabled: bool,
        action: NetworkAction,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.weak_entity();
        controls::button(id, label, primary, disabled, move |_, _, cx| {
            let _ = view.update(cx, |this, cx| this.network_action(action.clone(), cx));
        })
    }

    fn network_switch(
        &self,
        id: impl Into<ElementId>,
        label: &str,
        on: bool,
        disabled: bool,
        action: impl Fn(bool) -> NetworkAction + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.weak_entity();
        controls::labeled_switch(id, label, on, disabled, move |on, _, cx| {
            let action = action(on);
            let _ = view.update(cx, |this, cx| this.network_action(action, cx));
        })
    }

    /// Display-Zustand, Helligkeit und Scanout-Richtlinie ausschließlich lesend
    /// und außerhalb des UI-Threads abfragen. Bei einem Fehler bleibt der letzte gültige Stand
    /// sichtbar; die Revision verwirft überholte Aufgaben.
    fn reload_display(&mut self, cx: &mut Context<Self>) {
        if self.display_busy {
            return;
        }
        self.display_revision = self.display_revision.wrapping_add(1);
        let revision = self.display_revision;
        self.display_busy = true;
        cx.notify();
        let store = self.prefs_store.clone();
        cx.spawn(async move |this, cx| {
            let snapshot = cx
                .background_executor()
                .spawn(async move { display_snapshot(&store) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.display_revision != revision {
                    return;
                }
                this.display_busy = false;
                this.display_loaded = true;
                let DisplaySnapshot { state, brightness, scanout_policy } = snapshot;
                match state {
                    Ok(state) => {
                        this.display_state = Some(state);
                        this.display_error = None;
                    }
                    Err(error) => {
                        this.display_error = Some(if this.display_state.is_some() {
                            format!("Anzeigezustand konnte nicht aktualisiert werden; der letzte gültige Stand bleibt sichtbar. {error}")
                        } else {
                            format!("Anzeigezustand konnte nicht geladen werden: {error}")
                        });
                    }
                }
                match brightness {
                    Ok(brightness) => {
                        this.display_brightness = Some(brightness);
                        this.display_brightness_error = None;
                    }
                    Err(error) => {
                        this.display_brightness_error = Some(if this.display_brightness.is_some() {
                            format!("Helligkeit konnte nicht aktualisiert werden; der letzte gültige Stand bleibt sichtbar. {error}")
                        } else {
                            format!("Helligkeit konnte nicht geladen werden: {error}")
                        });
                    }
                }
                match scanout_policy {
                    Ok(policy) => {
                        this.display_scanout_overridden = Some(policy.env_disabled);
                        this.display_scanout_error = None;
                    }
                    Err(error) => {
                        this.display_scanout_error = Some(format!(
                            "Die Scanout-Richtlinie konnte nicht aktualisiert werden: {error}"
                        ));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Gaming ausschließlich aus lokalen Dateien und PATH-Einträgen laden.
    /// Keine der schreibenden oder Netzwerk-Methoden des Backends wird hier
    /// oder von der Seite aufgerufen.
    fn reload_gaming(&mut self, cx: &mut Context<Self>) {
        if self.gaming_busy {
            return;
        }
        self.gaming_revision = self.gaming_revision.wrapping_add(1);
        let revision = self.gaming_revision;
        self.gaming_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async { gaming_snapshot() })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.gaming_revision != revision {
                    return;
                }
                this.gaming_busy = false;
                this.gaming_loaded = true;
                match result {
                    Ok(state) => {
                        this.gaming_state = Some(state);
                        this.gaming_error = None;
                    }
                    Err(error) => {
                        this.gaming_error = Some(if this.gaming_state.is_some() {
                            format!("Gaming-Status konnte nicht aktualisiert werden; der letzte gültige Stand bleibt sichtbar. {error}")
                        } else {
                            error
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Kontodaten ausschließlich lesend im Hintergrund laden.
    fn reload_accounts(&mut self, cx: &mut Context<Self>) {
        if self.accounts_busy {
            return;
        }
        self.accounts_revision = self.accounts_revision.wrapping_add(1);
        let revision = self.accounts_revision;
        self.accounts_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let state = cx
                .background_executor()
                .spawn(async { accounts::AccountsState::load() })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.accounts_revision != revision {
                    return;
                }
                this.accounts_busy = false;
                this.accounts_state = state;
                this.accounts_loaded = true;
                cx.notify();
            });
        })
        .detach();
    }

    fn begin_accounts_name_edit(&mut self, cx: &mut Context<Self>) {
        let name = self.accounts_state.real_name.clone();
        self.accounts_name_input
            .update(cx, |input, cx| input.set_text(&name, cx));
        self.accounts_name_editing = true;
        cx.notify();
    }

    /// Einziger schreibender Konten-Handler. Er wird nur vom Speichern-Knopf
    /// des geöffneten Namen-Editors aufgerufen; Backend und anschließendes
    /// Neuladen verifizieren den tatsächlich gespeicherten RealName.
    fn accounts_set_real_name(&mut self, cx: &mut Context<Self>) {
        if self.accounts_busy {
            return;
        }
        let raw = self.accounts_name_input.read(cx).text().to_owned();
        let name = match accounts::validate_real_name(&raw, false) {
            Ok(name) => name,
            Err(error) => {
                self.accounts_error = Some(error);
                self.accounts_notice = None;
                cx.notify();
                return;
            }
        };
        self.accounts_revision = self.accounts_revision.wrapping_add(1);
        let revision = self.accounts_revision;
        self.accounts_busy = true;
        self.accounts_error = None;
        self.accounts_notice = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (result, state) = cx
                .background_executor()
                .spawn(async move {
                    let result = accounts::set_real_name(&name);
                    let state = accounts::AccountsState::load();
                    (result, state)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.accounts_revision != revision {
                    return;
                }
                this.accounts_busy = false;
                this.accounts_state = state;
                this.accounts_loaded = true;
                match result {
                    Ok(()) => {
                        this.accounts_error = None;
                        this.accounts_notice = Some("Der Kontoname wurde geändert.".to_owned());
                        this.accounts_name_editing = false;
                    }
                    Err(error) => {
                        this.accounts_error = Some(error);
                        this.accounts_notice = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Lädt den App-Katalog, die MIME-Daten und die 15 Standard-Apps-Kategorien
/// ausschließlich lesend im Hintergrund. Die Write-API des apps-Backends
/// wird hier nicht aufgerufen; ein erneuter Versuch passiert beim nächsten
/// Seitenaufruf, solange das Laden nicht geklappt hat.
    fn reload_apps(&mut self, cx: &mut Context<Self>) {
        if self.apps_busy {
            return;
        }
        self.apps_revision = self.apps_revision.wrapping_add(1);
        let revision = self.apps_revision;
        self.apps_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let snapshot = cx
                .background_executor()
                .spawn(async { apps_snapshot() })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.apps_revision != revision {
                    return;
                }
                this.apps_busy = false;
                this.apps_catalog = snapshot.catalog;
                this.apps_mime_db = snapshot.mime_db;
                this.apps_mime_apps = snapshot.mime_apps;
                this.apps_mime_cache = snapshot.mime_cache;
                this.apps_categories = snapshot.categories;
                this.apps_loaded = true;
                this.apps_error = None;
                cx.notify();
                if this.current == PageId::InstalledApps {
                    this.fill_uninstall_inspections(cx);
                }
            });
        })
        .detach();
    }

    /// Die IDs der currently sichtbaren Apps auf der Installed-Apps-Seite
    /// (wie die alte App: System-Apps bleiben außen vor).
    fn apps_visible_ids(&self, cx: &App) -> Vec<String> {
        let query = self.apps_query.read(cx).text().trim().to_owned();
        self.apps_catalog
            .search(&query, true)
            .into_iter()
            .map(|entry| entry.id.clone())
            .collect()
    }

    /// Fehlende Deinstallations-Prüfungen (inspect_uninstall) für die
    /// sichtbaren Apps im Hintergrund nachziehen. Wie in der alten App wird
    /// pro Zeile erst bei Bedarf geprüft; Ergebnisse werden gecacht.
    /// Ausgeführt wird dadurch nichts — inspect_uninstall baut nur den
    /// geprüften Befehl und einen ehrlichen Grund.
    fn fill_uninstall_inspections(&mut self, cx: &mut Context<Self>) {
        if self.apps_inspect_busy || !self.apps_loaded {
            return;
        }
        let missing: Vec<(String, String, bool)> = self
            .apps_visible_ids(cx)
            .into_iter()
            .filter(|id| !self.apps_uninstall.contains_key(id))
            .filter_map(|id| {
                self.apps_catalog.find(&id).map(|entry| {
                    (
                        entry.id.clone(),
                        entry.path.to_string_lossy().into_owned(),
                        entry.is_system,
                    )
                })
            })
            .collect();
        if missing.is_empty() {
            return;
        }
        self.apps_inspect_busy = true;
        cx.spawn(async move |this, cx| {
            let results = cx
                .background_executor()
                .spawn(async move {
                    missing
                        .into_iter()
                        .map(|(id, path, is_system)| {
                            (id, apps::inspect_uninstall(&path, is_system))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                for (id, inspection) in results {
                    this.apps_uninstall.insert(id, inspection);
                }
                this.apps_inspect_busy = false;
                cx.notify();
                // Die Sicht kann sich während der Prüfung geändert haben.
                this.fill_uninstall_inspections(cx);
            });
        })
        .detach();
    }

    /// Eingabe in der App-Suche: neu zeichnen und fehlende Prüfungen nachziehen.
    fn on_apps_query_changed(
        &mut self,
        _: &Entity<TextInput>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, InputEvent::Changed) {
            cx.notify();
            self.fill_uninstall_inspections(cx);
        }
    }

    /// Lade-Zustand der Apps-Seiten (wie prefs_gate für die preferences-Seiten).
    fn apps_gate(&self) -> Option<AnyElement> {
        if self.apps_loaded {
            return None;
        }
        let text = if self.apps_error.is_some() {
            "Die App-Daten konnten nicht geladen werden."
        } else {
            "Wird geladen …"
        };
        Some(
            controls::settings_row(None, "Apps", text, None, None).into_any_element(),
        )
    }

    /// Ehrliche Ladefehler der apps-Backends (rot, wie andere echte Fehler).
    fn apps_error_lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        if let Some(error) = &self.apps_error {
            lines.push(error.clone());
        }
        lines.extend(self.apps_catalog.errors.iter().cloned());
        lines.extend(self.apps_mime_db.errors.iter().cloned());
        lines.extend(self.apps_mime_apps.errors.iter().cloned());
        lines.extend(self.apps_mime_cache.errors.iter().cloned());
        lines
    }

    fn apps_feedback(&self) -> Option<AnyElement> {
        let lines = self.apps_error_lines();
        if lines.is_empty() {
            return None;
        }
        let shown = lines.iter().take(6).cloned().collect::<Vec<_>>().join("\n");
        let more = lines.len().saturating_sub(6);
        let text = if more > 0 {
            format!("{shown}\n… und {more} weitere Meldungen")
        } else {
            shown
        };
        Some(
            div()
                .w_full()
                .px(px(16.))
                .py(px(12.))
                .rounded(px(6.))
                .bg(ERROR_BG)
                .text_color(ERROR_TEXT)
                .text_size(px(12.))
                .whitespace_normal()
                .child(text)
                .into_any_element(),
        )
    }

    /// Freedesktop-Icon einer App über den Theme-Provider, mit Fallback.
    fn app_icon(&self, name: &str) -> AnyElement {
        assets::themed_icon(name)
            .or_else(|| assets::themed_icon("application-x-executable"))
            .map(|icon| img(icon).size(px(20.)).into_any_element())
            .unwrap_or_else(|| self.card_icon("@nav", PageId::Apps))
    }

    /// Deaktivierte Choice-Anzeige (wie controls::owned_choice, aber ohne
    /// Interaktion): ehrlicher neutraler Zustand für noch nicht angebundene
    /// Schreibaktionen.
    fn disabled_choice_display(&self, id: String, value: &str) -> AnyElement {
        div()
            .id(id)
            .min_w(px(148.))
            .h(px(32.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(14.))
            .text_color(TERTIARY)
            .border_b_1()
            .border_color(CONTROL_BORDER)
            .opacity(0.6)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(value.to_owned()),
            )
            .child(div().flex_none().child("⌄"))
            .into_any_element()
    }

    /// Liest timedate1 und die Zeitzonenliste im Hintergrund. Die schreibenden
    /// Backend-Funktionen werden hier nicht aufgerufen.
    fn reload_datetime(&mut self, cx: &mut Context<Self>) {
        if self.datetime_busy {
            return;
        }
        self.datetime_revision = self.datetime_revision.wrapping_add(1);
        let revision = self.datetime_revision;
        self.datetime_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let state = cx
                .background_executor()
                .spawn(async { datetime::DateTimeState::load() })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.datetime_revision != revision {
                    return;
                }
                this.datetime_busy = false;
                this.datetime_state = state;
                this.datetime_loaded = true;
                cx.notify();
            });
        })
        .detach();
    }

    /// Einziger Pfad für DateTime-Schreibzugriffe: aufgerufen ausschließlich
    /// aus dem NTP-Schalter und der Zeitzonen-Auswahl. Danach wird immer der
    /// vollständige Zustand lesend neu geladen; das Backend liest seinen
    /// geänderten Wert zusätzlich selbst zurück.
    fn datetime_action(&mut self, action: DateTimeAction, cx: &mut Context<Self>) {
        if self.datetime_busy {
            return;
        }
        self.datetime_revision = self.datetime_revision.wrapping_add(1);
        let revision = self.datetime_revision;
        self.datetime_busy = true;
        self.datetime_error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (result, state) = cx
                .background_executor()
                .spawn(async move {
                    let result = match action {
                        DateTimeAction::SetNtp(on) => datetime::set_ntp(on),
                        DateTimeAction::SetTimezone(zone) => datetime::set_timezone(&zone),
                    };
                    let state = datetime::DateTimeState::load();
                    (result, state)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.datetime_revision != revision {
                    return;
                }
                this.datetime_busy = false;
                this.datetime_state = state;
                this.datetime_loaded = true;
                this.datetime_error = result.err();
                cx.notify();
            });
        })
        .detach();
    }

    /// Sekundentakt nur solange die DateTime-Seite sichtbar ist. Die Revision
    /// verhindert, dass ein alter Task nach einem erneuten Seitenaufruf weiter
    /// läuft oder den neuen Task als beendet markiert.
    fn start_datetime_clock(&mut self, cx: &mut Context<Self>) {
        if self.datetime_clock_running {
            return;
        }
        self.datetime_clock_running = true;
        self.datetime_clock_revision = self.datetime_clock_revision.wrapping_add(1);
        let revision = self.datetime_clock_revision;
        cx.spawn(async move |this, cx| {
            loop {
                let (now, offset) = cx
                    .background_executor()
                    .spawn(async { (unix_now(), updates::local_utc_offset_seconds()) })
                    .await;
                let active = this
                    .update(cx, |this, cx| {
                        if this.datetime_clock_revision != revision {
                            return false;
                        }
                        if this.current != PageId::DateTime {
                            this.datetime_clock_running = false;
                            return false;
                        }
                        this.datetime_now_unix = now;
                        this.datetime_utc_offset = offset;
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !active {
                    break;
                }
                cx.background_executor()
                    .spawn(async { std::thread::sleep(Duration::from_secs(1)) })
                    .await;
            }
        })
        .detach();
    }

    fn reload_updates(&mut self, cx: &mut Context<Self>) {
        if self.updates_busy {
            return;
        }
        self.updates_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (state, error) = cx
                .background_executor()
                .spawn(async {
                    let mut state = updates::UpdatesState::load();
                    let error = if state.manager.valid() {
                        state.refresh_pending().err()
                    } else {
                        None
                    };
                    (state, error)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.updates_busy = false;
                this.updates_loaded = true;
                this.updates_state = state;
                if let Some(error) = error {
                    this.updates_state.error = error;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn updates_action(&mut self, action: UpdatesAction, cx: &mut Context<Self>) {
        if self.updates_busy || self.updates_state.busy() {
            return;
        }
        self.updates_busy = true;
        self.updates_state.error.clear();
        match action {
            UpdatesAction::Check => {
                if let Err(error) = self.updates_state.begin_check() {
                    self.updates_busy = false;
                    self.updates_state.error = error;
                    cx.notify();
                    return;
                }
                let manager = self.updates_state.manager.clone();
                cx.notify();
                cx.spawn(async move |this, cx| {
                    let result = cx
                        .background_executor()
                        .spawn(async move { updates::check_now(&manager) })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.updates_busy = false;
                        this.updates_loaded = true;
                        match result {
                            Ok(result) => this.updates_state.apply_check(result),
                            Err(error) => {
                                this.updates_state.set_activity(updates::Activity::Idle);
                                this.updates_state.say(None, &error, 0);
                                this.updates_state.error = error;
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            UpdatesAction::Install => {
                if self.updates_state.count() == 0 {
                    self.updates_busy = false;
                    return;
                }
                let mut worker = self.updates_state.clone();
                self.updates_state.set_activity(updates::Activity::Install);
                self.updates_state.say(
                    Some(updates::Phase::Preparing),
                    updates::text::PREPARING_UPDATE,
                    0,
                );
                let shared = Arc::new(Mutex::new(self.updates_state.clone()));
                let done = Arc::new(AtomicBool::new(false));
                cx.notify();

                let poll_shared = Arc::clone(&shared);
                let poll_done = Arc::clone(&done);
                cx.spawn(async move |this, cx| {
                    while !poll_done.load(Ordering::Acquire) {
                        cx.background_executor()
                            .spawn(async { std::thread::sleep(Duration::from_millis(100)) })
                            .await;
                        if poll_done.load(Ordering::Acquire) {
                            break;
                        }
                        let snapshot = poll_shared
                            .lock()
                            .map(|state| state.clone())
                            .unwrap_or_else(|error| error.into_inner().clone());
                        let _ = this.update(cx, |this, cx| {
                            if this.updates_busy {
                                this.updates_state = snapshot;
                                cx.notify();
                            }
                        });
                    }
                })
                .detach();

                let worker_shared = Arc::clone(&shared);
                let worker_done = Arc::clone(&done);
                cx.spawn(async move |this, cx| {
                    let (worker, result) = cx
                        .background_executor()
                        .spawn(async move {
                            let result = worker.install_observed(move |snapshot| {
                                if let Ok(mut current) = worker_shared.lock() {
                                    *current = snapshot.clone();
                                }
                            });
                            (worker, result)
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.updates_busy = false;
                        this.updates_loaded = true;
                        this.updates_state = worker;
                        if let Err(error) = result {
                            if this.updates_state.error.is_empty() {
                                this.updates_state.error = error;
                            }
                            this.updates_state.set_activity(updates::Activity::Idle);
                        }
                        worker_done.store(true, Ordering::Release);
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    fn updates_button(
        &self,
        id: impl Into<ElementId>,
        label: &str,
        primary: bool,
        disabled: bool,
        action: UpdatesAction,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.weak_entity();
        controls::button(id, label, primary, disabled, move |_, _, cx| {
            let _ = view.update(cx, |this, cx| this.updates_action(action.clone(), cx));
        })
    }

    /// Rein lesendes Nachladen des Sicherheitsstatus (PrivacyState::load).
    /// Blockiert kurz und läuft daher im Hintergrund-Executor.
    fn reload_privacy(&mut self, cx: &mut Context<Self>) {
        self.reload_privacy_inner(cx, true);
    }

    fn refresh_privacy(&mut self, cx: &mut Context<Self>) {
        self.reload_privacy_inner(cx, false);
    }

    fn reload_privacy_inner(&mut self, cx: &mut Context<Self>, sync_fields: bool) {
        if self.privacy_busy {
            return;
        }
        self.privacy_revision = self.privacy_revision.wrapping_add(1);
        let revision = self.privacy_revision;
        self.privacy_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let state = cx
                .background_executor()
                .spawn(async { privacy::PrivacyState::load() })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.privacy_revision != revision {
                    return;
                }
                this.privacy_busy = false;
                this.privacy_state = state;
                this.privacy_loaded = true;
                if sync_fields {
                    this.sync_adguard_dns_fields(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Führt eine schreibende Sicherheitsaktion im Hintergrund aus und lädt
    /// danach den Zustand neu (lesend) zur Verifikation. Bei einem Fehler
    /// bleibt der letzte gute Stand sichtbar und der Fehler wird ehrlich
    /// angezeigt.
    fn privacy_action(&mut self, action: PrivacyAction, cx: &mut Context<Self>) {
        if self.privacy_busy {
            return;
        }
        self.privacy_revision = self.privacy_revision.wrapping_add(1);
        let revision = self.privacy_revision;
        self.privacy_busy = true;
        self.privacy_error = None;
        self.privacy_notice = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (action_result, state) = cx
                .background_executor()
                .spawn(async move {
                    let result: Result<String, String> = match action {
                        PrivacyAction::FirewallSetEnabled(on) => privacy::firewall_set_enabled(on),
                        PrivacyAction::FirewallAddRule(port, proto, allow) => {
                            privacy::firewall_add_rule(&port, &proto, allow)
                        }
                        PrivacyAction::FirewallRemoveRule(port, proto, allow) => {
                            privacy::firewall_remove_rule(&port, &proto, allow)
                        }
                        PrivacyAction::AntivirusSetRealtime(on) => privacy::antivirus_set_realtime(on),
                        PrivacyAction::AntivirusUpdateDefinitions => privacy::antivirus_update_definitions(),
                        PrivacyAction::AdGuardSetProtection(on) => privacy::adguard_set_protection(on),
                        PrivacyAction::AdGuardSetFilterEnabled(id, on) => {
                            privacy::adguard_set_filter_enabled(id, on)
                        }
                        PrivacyAction::AdGuardUpdateFilters => privacy::adguard_update_filters(),
                        PrivacyAction::AdGuardSetDns(primary, secondary) => {
                            privacy::adguard_set_dns(&primary, &secondary)
                        }
                        PrivacyAction::AdGuardSignIn(user, password, address) => {
                            privacy::adguard_sign_in(&user, &password, &address)
                        }
                        PrivacyAction::AdGuardSignOut => privacy::adguard_sign_out(),
                    };
                    // Immer lesend neu laden, damit die Anzeige der Wahrheit entspricht.
                    let state = privacy::PrivacyState::load();
                    (result, state)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.privacy_revision != revision {
                    return;
                }
                this.privacy_busy = false;
                this.privacy_state = state;
                this.privacy_loaded = true;
                match action_result {
                    Ok(notice) => {
                        this.privacy_notice = Some(notice);
                        this.privacy_error = None;
                    }
                    Err(error) => {
                        this.privacy_notice = None;
                        this.privacy_error = Some(error);
                    }
                }
                this.sync_adguard_dns_fields(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Manueller ClamAV-Scan (unprivilegiert, als aufrufender Benutzer).
    /// Blockierend und daher im Hintergrund-Executor; das Ergebnis ist
    /// Sitzungszustand der Seite und wird hier gespeichert.
    fn start_scan(&mut self, cx: &mut Context<Self>) {
        if self.scan_busy || self.privacy_busy {
            return;
        }
        let path = self.virus_scan_path.read(cx).text().trim().to_owned();
        self.scan_busy = true;
        self.privacy_error = None;
        self.privacy_notice = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { privacy::scan_user_path(&path) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.scan_busy = false;
                match result {
                    Ok(report) => {
                        this.privacy_notice = Some(report.summary.clone());
                        this.privacy_error = None;
                        this.scan_report = Some(report);
                    }
                    Err(error) => {
                        this.privacy_notice = None;
                        this.privacy_error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn privacy_button(
        &self,
        id: impl Into<ElementId>,
        label: &str,
        primary: bool,
        disabled: bool,
        action: PrivacyAction,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.weak_entity();
        controls::button(id, label, primary, disabled, move |_, _, cx| {
            let _ = view.update(cx, |this, cx| this.privacy_action(action.clone(), cx));
        })
    }

    /// Schalter mit dem "Ein"/"Aus"-Text der alten App.
    fn privacy_labeled_switch(
        &self,
        id: impl Into<ElementId>,
        label: &str,
        on: bool,
        disabled: bool,
        action: impl Fn(bool) -> PrivacyAction + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.weak_entity();
        controls::labeled_switch(id, label, on, disabled, move |on, _, cx| {
            let action = action(on);
            let _ = view.update(cx, |this, cx| this.privacy_action(action, cx));
        })
    }

    /// Rein lesendes Nachladen der Preferences (Dateien + Compositor-Socket).
    /// Blockiert kurz und läuft daher im Hintergrund-Executor.
    fn reload_prefs(&mut self, cx: &mut Context<Self>) {
        if self.prefs_busy || self.prefs_refreshing {
            return;
        }
        self.prefs_revision = self.prefs_revision.wrapping_add(1);
        let revision = self.prefs_revision;
        self.prefs_busy = true;
        cx.notify();
        let store = self.prefs_store.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match store {
                        Ok(store) => store.load(),
                        Err(error) => Err(error),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.prefs_revision != revision {
                    return;
                }
                this.prefs_busy = false;
                match result {
                    Ok(prefs) => {
                        this.prefs = prefs;
                        this.prefs_loaded = true;
                        this.prefs_error = None;
                    }
                    Err(error) => this.prefs_error = Some(error),
                }
                cx.notify();
                this.run_next_prefs_job(cx);
            });
        })
        .detach();
    }

    fn reload_system_wallpapers(&mut self, cx: &mut Context<Self>) {
        if self.system_wallpapers_busy {
            return;
        }
        self.system_wallpapers_revision = self.system_wallpapers_revision.wrapping_add(1);
        let revision = self.system_wallpapers_revision;
        self.system_wallpapers_busy = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async { preferences::system_wallpapers() })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.system_wallpapers_revision != revision {
                    return;
                }
                this.system_wallpapers_busy = false;
                this.system_wallpapers_loaded = true;
                match result {
                    Ok(wallpapers) => {
                        this.system_wallpapers = wallpapers;
                        this.system_wallpapers_error = None;
                    }
                    Err(error) => this.system_wallpapers_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Externe Änderungen werden gelesen, ohne Schalter und Regler während
    /// des Lesevorgangs zu deaktivieren. `slider_live` bleibt bewusst bestehen.
    fn refresh_prefs(&mut self, cx: &mut Context<Self>) {
        if self.prefs_busy || self.prefs_refreshing {
            return;
        }
        self.prefs_revision = self.prefs_revision.wrapping_add(1);
        let revision = self.prefs_revision;
        self.prefs_refreshing = true;
        let store = self.prefs_store.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match store {
                        Ok(store) => store.load(),
                        Err(error) => Err(error),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.prefs_refreshing = false;
                if this.prefs_revision != revision {
                    return;
                }
                match result {
                    Ok(prefs) => {
                        this.prefs = prefs;
                        this.prefs_loaded = true;
                        this.prefs_error = None;
                    }
                    Err(error) => this.prefs_error = Some(error),
                }
                cx.notify();
                this.run_next_prefs_job(cx);
            });
        })
        .detach();
    }

    /// Stellt eine schreibende Aktion ein. Pro Steuerelement (Schlüssel)
    /// gewinnt die neueste Aktion; die Ausführung ist serialisiert, damit
    /// sich gleichzeitige Schreibzugriffe nicht überschneiden.
    fn prefs_action(&mut self, key: &'static str, action: PrefsAction, cx: &mut Context<Self>) {
        self.prefs_queue.retain(|(candidate, _)| *candidate != key);
        self.prefs_queue.push((key, PrefsJob::Apply(action)));
        self.run_next_prefs_job(cx);
    }

    /// "Zwischenablage löschen" ist ein eigener Socket-Befehl an die Shell,
    /// kein Dateischreibzugriff; läuft durch dieselbe serialisierte Warteschlange.
    fn clear_clipboard_action(&mut self, cx: &mut Context<Self>) {
        self.prefs_queue.retain(|(candidate, _)| *candidate != "clipboard-clear");
        self.prefs_queue.push(("clipboard-clear", PrefsJob::ClearClipboard));
        self.run_next_prefs_job(cx);
    }

    fn run_next_prefs_job(&mut self, cx: &mut Context<Self>) {
        if self.prefs_busy || self.prefs_refreshing || self.prefs_queue.is_empty() {
            return;
        }
        let (_key, job) = self.prefs_queue.remove(0);
        self.prefs_busy = true;
        self.prefs_error = None;
        self.prefs_notice = None;
        self.prefs_revision = self.prefs_revision.wrapping_add(1);
        let revision = self.prefs_revision;
        cx.notify();
        let store = self.prefs_store.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let store = match store {
                        Ok(store) => store,
                        Err(error) => return PrefsOutcome::failed(error),
                    };
                    match job {
                        PrefsJob::Apply(action) => {
                            let mut working = match store.load() {
                                Ok(prefs) => prefs,
                                Err(error) => return PrefsOutcome::failed(error),
                            };
                            let applied = store.apply(&mut working, action);
                            // Immer lesend neu laden, damit die Anzeige der Wahrheit entspricht.
                            match store.load() {
                                Ok(reloaded) => PrefsOutcome {
                                    error: applied.err(),
                                    state: Some(reloaded),
                                    notice: None,
                                },
                                Err(reload_error) => match applied {
                                    // Laut apply-Vertrag ist die Änderung dann committed.
                                    Ok(()) => PrefsOutcome {
                                        error: Some(reload_error),
                                        state: Some(working),
                                        notice: None,
                                    },
                                    Err(apply_error) => PrefsOutcome::failed(format!(
                                        "{apply_error} (Der Stand konnte außerdem nicht neu geladen werden: {reload_error})"
                                    )),
                                },
                            }
                        }
                        PrefsJob::ClearClipboard => {
                            let result = store.clear_clipboard();
                            let state = store.load().ok();
                            PrefsOutcome {
                                error: result.as_ref().err().cloned(),
                                state,
                                notice: result
                                    .ok()
                                    .map(|_| "Die Zwischenablage wurde geleert.".to_string()),
                            }
                        }
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.prefs_revision != revision {
                    return;
                }
                this.prefs_busy = false;
                if let Some(state) = outcome.state {
                    this.prefs = state;
                    this.prefs_loaded = true;
                }
                // Live-Werte der Regler nur verwerfen, wenn nicht mehr gezogen wird.
                let drags = this.slider_drags.clone();
                this.slider_live.retain(|id, _| {
                    drags.get(id).map(|dragging| dragging.get()).unwrap_or(false)
                });
                match outcome.error {
                    Some(error) => {
                        this.prefs_error = Some(error);
                        this.prefs_notice = None;
                    }
                    None => {
                        this.prefs_error = None;
                        this.prefs_notice = outcome.notice;
                    }
                }
                cx.notify();
                this.run_next_prefs_job(cx);
            });
        })
        .detach();
    }

    /// Schalter, der eine prefs-Aktion auslöst (mit "Ein"/"Aus"-Text der alten App).
    fn pref_switch(
        &self,
        id: &'static str,
        label: &str,
        on: bool,
        action: impl Fn(bool) -> PrefsAction + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.pref_switch_with_disabled(id, label, on, action, false, cx)
    }

    fn pref_switch_with_disabled(
        &self,
        id: &'static str,
        label: &str,
        on: bool,
        action: impl Fn(bool) -> PrefsAction + 'static,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.weak_entity();
        controls::labeled_switch(
            id,
            label,
            on,
            disabled || self.prefs_busy || !self.prefs_loaded,
            move |on, _, cx| {
                let _ = view.update(cx, |this, cx| this.prefs_action(id, action(on), cx));
            },
        )
    }

    /// Auswahl-Dropdown (QML Choice), das eine prefs-Aktion auslöst.
    fn pref_choice(
        &self,
        id: &'static str,
        label: &str,
        value: &str,
        options: &[String],
        current: usize,
        action: impl Fn(usize) -> PrefsAction + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.pref_choice_with_disabled(id, label, value, options, current, action, false, cx)
    }

    fn pref_choice_with_disabled(
        &self,
        id: &'static str,
        label: &str,
        value: &str,
        options: &[String],
        current: usize,
        action: impl Fn(usize) -> PrefsAction + 'static,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open_view = cx.weak_entity();
        let on_open: controls::OpenHandler = Arc::new(move |open, _, cx| {
            let _ = open_view.update(cx, |this, cx| {
                this.open_choice = open.then_some(id);
                cx.notify();
            });
        });
        let select_view = cx.weak_entity();
        let on_select: controls::SelectHandler = Arc::new(move |index, _, cx| {
            let _ = select_view.update(cx, |this, cx| {
                this.open_choice = None;
                this.prefs_action(id, action(index), cx);
                cx.notify();
            });
        });
        controls::choice(
            id,
            label,
            value,
            options,
            current,
            self.open_choice == Some(id) && !disabled && !self.prefs_busy && self.prefs_loaded,
            disabled || self.prefs_busy || !self.prefs_loaded,
            on_open,
            on_select,
        )
        .into_any_element()
    }

    /// Regler (QML Slider mit live: false): Während des Ziehens wird der
    /// Wert nur angezeigt; geschrieben wird bei jeder rastenden Wertänderung,
    /// serialisiert über die prefs-Warteschlange. Nach dem Schreibvorgang
    /// gilt wieder der neu geladene Stand.
    fn pref_slider(
        &self,
        id: &'static str,
        min: i32,
        max: i32,
        step: i32,
        committed: i32,
        label: impl Fn(i32) -> String,
        field: impl Fn(&Preferences) -> i32 + 'static,
        action: impl Fn(i32) -> PrefsAction + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let display = self.slider_live.get(id).copied().unwrap_or(committed);
        let fraction = if max > min {
            (display - min) as f32 / (max - min) as f32
        } else {
            0.0
        };
        let dragging = self
            .slider_drags
            .get(id)
            .cloned()
            .unwrap_or_else(|| Rc::new(Cell::new(false)));
        let view = cx.weak_entity();
        let on_slide: OnSlide = Rc::new(move |fraction, _, cx| {
            let raw = min as f32 + fraction.clamp(0.0, 1.0) * (max - min) as f32;
            let steps = ((raw - min as f32) / step as f32).round();
            let snapped = (min as f32 + steps * step as f32) as i32;
            let snapped = snapped.clamp(min, max);
            let _ = view.update(cx, |this, cx| {
                if this.slider_live.get(id) == Some(&snapped) {
                    return;
                }
                this.slider_live.insert(id, snapped);
                if snapped != field(&this.prefs) {
                    this.prefs_action(id, action(snapped), cx);
                }
                cx.notify();
            });
        });
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .min_w(px(64.))
                    .text_size(px(14.))
                    .text_color(TEXT)
                    .child(label(display)),
            )
            .child(
                div()
                    .w(px(220.))
                    .child(arke_ui::slider::slider(fraction, dragging, on_slide)),
            )
            .into_any_element()
    }

    /// Knopf, der eine prefs-Aktion auslöst.
    fn pref_button(
        &self,
        id: impl Into<ElementId>,
        label: &str,
        primary: bool,
        disabled: bool,
        key: &'static str,
        action: PrefsAction,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.weak_entity();
        controls::button(id, label, primary, disabled || self.prefs_busy || !self.prefs_loaded, move |_, _, cx| {
            let _ = view.update(cx, |this, cx| this.prefs_action(key, action.clone(), cx));
        })
    }

    /// Radio-Kreis als abschließendes Element einer Zeile (QML RadioButton).
    fn pref_radio(
        &self,
        id: &'static str,
        selected: bool,
        action: PrefsAction,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let disabled = self.prefs_busy || !self.prefs_loaded;
        let view = cx.weak_entity();
        div()
            .id(id)
            .when(!disabled, |row| {
                row.on_click(move |_, _, cx| {
                    let _ = view.update(cx, |this, cx| this.prefs_action(id, action.clone(), cx));
                })
            })
            .child(controls::radio_circle(selected, disabled))
            .into_any_element()
    }

    /// Platzhalter, solange der erste lesende Ladevorgang läuft: keine
    /// Standardwerte als echte Werte anzeigen.
    fn prefs_gate(&self) -> Option<AnyElement> {
        if self.prefs_loaded {
            return None;
        }
        let text = if self.prefs_error.is_some() {
            "Die Einstellungen konnten nicht geladen werden."
        } else {
            "Wird geladen …"
        };
        Some(
            controls::settings_row(None, "Einstellungen", text, None, None).into_any_element(),
        )
    }

    fn on_search(
        &mut self,
        _: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Changed => cx.notify(),
            InputEvent::Confirm => {
                let first = self.hits(cx).first().map(|hit| hit.target);
                if let Some(target) = first {
                    self.navigate(target, window, cx);
                }
            }
            InputEvent::Cancel => self.clear_search(window, cx),
        }
    }

    /// Zeichnet bei jeder Texteingabe neu, damit Eingabe-abhängige
    /// Knopf-Zustände aktuell bleiben.
    fn on_field_changed(
        &mut self,
        _: &Entity<TextInput>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, InputEvent::Changed) {
            cx.notify();
        }
    }

    fn query(&self, cx: &App) -> String {
        self.search.read(cx).query_text().trim().to_lowercase()
    }

    fn search_width(&self, window: &Window) -> f32 {
        hybrid_chrome::search_width(f32::from(window.bounds().size.width))
    }

    fn hits(&self, cx: &App) -> Vec<Hit> {
        let query = self.query(cx);
        if query.is_empty() {
            return Vec::new();
        }
        let mut hits = Vec::new();
        for page in PageId::nav_pages() {
            let title = page.title();
            if title.to_lowercase().contains(&query) || format!("{page:?}").to_lowercase().contains(&query) {
                hits.push(Hit {
                    target: page,
                    title: title.to_owned(),
                    glyph: "",
                    navigation: true,
                });
            }
        }
        for card in all_cards() {
            let haystack = format!(
                "{} {} {}",
                card.title,
                card.description,
                card.keywords
            )
            .to_lowercase();
            if haystack.contains(&query) {
                hits.push(Hit {
                    target: card.target,
                    title: card.title.to_owned(),
                    glyph: card.glyph,
                    navigation: false,
                });
            }
        }
        hits.sort_by_key(|hit| {
            let title = hit.title.to_lowercase();
            let exact = title == query;
            let prefix = title.starts_with(&query);
            let position = title.find(&query).unwrap_or(usize::MAX);
            (!exact, !prefix, position, !hit.navigation)
        });
        hits
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |input, cx| input.set_text("", cx));
        window.refresh();
        cx.notify();
    }

    /// Liest ausschließlich die sichtbare Seite nach. Die unterschiedlichen
    /// Intervalle vermeiden dauerhafte pacman-, ethtool- oder D-Bus-Last.
    /// Update-Suchen, Scans und sämtliche Schreibaktionen bleiben ausgeschlossen.
    fn refresh_external_page(&mut self, page: PageId, tick: u64, cx: &mut Context<Self>) {
        let Some(interval) = external_interval(page) else { return; };
        if tick % interval != 0 {
            return;
        }
        if preferences_page(page) {
            if page == PageId::Display {
                self.reload_display(cx);
            }
            if page == PageId::Background && tick % 5 == 0 {
                self.reload_system_wallpapers(cx);
            }
            self.refresh_prefs(cx);
            return;
        }
        match page {
            PageId::Gaming => self.reload_gaming(cx),
            PageId::Accounts if !self.accounts_name_editing => self.reload_accounts(cx),
            PageId::DateTime => self.reload_datetime(cx),
            PageId::Bluetooth => self.reload_bluetooth(cx),
            PageId::Network | PageId::Ethernet => self.refresh_network(cx),
            PageId::Privacy | PageId::Virus | PageId::Firewall | PageId::AdGuard
                if !self.scan_busy =>
            {
                self.refresh_privacy(cx);
            }
            PageId::InstalledApps | PageId::DefaultApps | PageId::DefaultApp => {
                self.reload_apps(cx);
            }
            _ => {}
        }
    }

    fn start_external_polling(&mut self, cx: &mut Context<Self>) {
        if self.external_poll_running {
            return;
        }
        self.external_poll_running = true;
        self.external_poll_revision = self.external_poll_revision.wrapping_add(1);
        self.external_poll_tick = 0;
        let revision = self.external_poll_revision;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .spawn(async { std::thread::sleep(Duration::from_secs(1)) })
                    .await;
                let active = this
                    .update(cx, |this, cx| {
                        if this.external_poll_revision != revision {
                            return false;
                        }
                        let page = this.current;
                        if !external_page(page) {
                            this.external_poll_running = false;
                            return false;
                        }
                        this.external_poll_tick = this.external_poll_tick.wrapping_add(1);
                        let tick = this.external_poll_tick;
                        this.refresh_external_page(page, tick, cx);
                        true
                    })
                    .unwrap_or(false);
                if !active {
                    break;
                }
            }
        })
        .detach();
    }

    fn page_changed(&mut self, previous: PageId, next: PageId, cx: &mut Context<Self>) {
        if previous == PageId::Bluetooth && next != PageId::Bluetooth {
            if let Some(lease) = self.bluetooth_search_lease.take() {
                cx.background_executor()
                    .spawn(async move { let _ = bluetooth::stop_search(lease); })
                    .detach();
            }
        }
        self.open_choice = None;
        self.audio_open_choice = None;
        self.slider_live.clear();
        self.audio_slider_live.clear();
        self.audio_slider_drags.borrow_mut().clear();
        arke_ui::components::Switch::settle();
        let audio_page = matches!(
            next,
            PageId::Sound | PageId::SoundDevice | PageId::VolumeMixer
        );
        let previous_audio_page = matches!(
            previous,
            PageId::Sound | PageId::SoundDevice | PageId::VolumeMixer
        );
        if audio_page {
            if !previous_audio_page {
                self.audio_error = None;
                self.audio_read_error = None;
                self.audio_policy = None;
                self.audio_hotplug_events.clear();
                self.audio_hotplug_warnings.clear();
            }
            self.reload_audio(cx);
            self.start_audio_polling(cx);
        } else {
            if previous_audio_page {
                self.audio_poll_revision = self.audio_poll_revision.wrapping_add(1);
                self.audio_poll_running = false;
            }
            self.audio_error = None;
            self.audio_read_error = None;
            self.audio_policy = None;
            self.audio_hotplug_events.clear();
            self.audio_hotplug_warnings.clear();
        }
        if next == PageId::Display {
            self.reload_display(cx);
        }
        if next == PageId::Gaming {
            self.reload_gaming(cx);
        }
        if next == PageId::Accounts {
            if previous != next {
                self.accounts_error = None;
                self.accounts_notice = None;
                self.accounts_name_editing = false;
            }
            self.reload_accounts(cx);
        }
        if previous == PageId::DateTime && next != PageId::DateTime {
            self.datetime_clock_revision = self.datetime_clock_revision.wrapping_add(1);
            self.datetime_clock_running = false;
        }
        if next == PageId::DateTime {
            if previous != next {
                self.datetime_error = None;
            }
            self.reload_datetime(cx);
            self.start_datetime_clock(cx);
        }
        if preferences_page(next) {
            if next == PageId::Background {
                self.reload_system_wallpapers(cx);
            }
            if next == PageId::Colors && previous != next {
                self.colors_custom = false;
            }
            self.reload_prefs(cx);
        } else {
            self.prefs_error = None;
            self.prefs_notice = None;
        }
        if next == PageId::Bluetooth {
            self.reload_bluetooth(cx);
        }
        if matches!(next, PageId::Network | PageId::Ethernet) {
            self.reload_network(cx);
        }
        if next == PageId::Updates {
            self.reload_updates(cx);
        }
        if matches!(next, PageId::Privacy | PageId::Virus | PageId::Firewall | PageId::AdGuard) {
            // Wie die seitenbezogene notice-Zeile der alten App: beim Wechsel
            // zwischen den Sicherheitsseiten keine alte Meldung mitnehmen.
            if previous != next {
                self.privacy_notice = None;
                self.privacy_error = None;
            }
            self.reload_privacy(cx);
        }
        // Apps-Seiten: Katalog und MIME-Daten lesend im Hintergrund laden
        // (nur beim ersten Mal; nach einem Fehler beim nächsten Aufruf erneut).
        if matches!(
            next,
            PageId::InstalledApps | PageId::DefaultApps | PageId::DefaultApp
        ) {
            if previous != next {
                self.apps_error = None;
            }
            if !self.apps_loaded {
                self.reload_apps(cx);
            }
        }
        // Wie Component.onDestruction der alten QML-Seiten: Suchfelder beim
        // Verlassen des Apps-Bereichs leeren (innerhalb des Bereichs bleiben
        // sie erhalten, damit die Rückkehr von App-Details die Filter behält).
        let in_apps = |page: PageId| {
            matches!(
                page,
                PageId::InstalledApps | PageId::DefaultApps | PageId::DefaultApp
            )
        };
        if previous == PageId::InstalledApps && !in_apps(next) {
            self.apps_query.update(cx, |input, cx| input.set_text("", cx));
        }
        if previous == PageId::DefaultApps && !in_apps(next) {
            self.default_type_query
                .update(cx, |input, cx| input.set_text("", cx));
            self.default_app_filter
                .update(cx, |input, cx| input.set_text("", cx));
        }
        if next == PageId::InstalledApps && self.apps_loaded {
            self.fill_uninstall_inspections(cx);
        }
        if external_page(next) {
            self.start_external_polling(cx);
        } else if self.external_poll_running {
            self.external_poll_revision = self.external_poll_revision.wrapping_add(1);
            self.external_poll_running = false;
        }
    }

    fn show_sound_device(
        &mut self,
        direction: Option<audio::Direction>,
        endpoint_name: &str,
        device_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sound_selection = SoundSelection {
            direction,
            endpoint_name: endpoint_name.to_owned(),
            device_name: device_name.to_owned(),
        };
        self.navigate(PageId::SoundDevice, window, cx);
    }

    fn navigate(&mut self, page: PageId, window: &mut Window, cx: &mut Context<Self>) {
        let page = if page == PageId::BluetoothDevices { PageId::Bluetooth } else { page };
        let previous = self.current;
        if self.history.get(self.history_index) != Some(&page) {
            self.history.truncate(self.history_index + 1);
            self.history.push(page);
            self.history_index += 1;
        }
        self.current = page;
        self.page_changed(previous, page, cx);
        self.search.update(cx, |input, cx| input.set_text("", cx));
        window.refresh();
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history_index == 0 {
            return;
        }
        self.history_index -= 1;
        let previous = self.current;
        self.current = self.history[self.history_index];
        self.page_changed(previous, self.current, cx);
        self.search.update(cx, |input, cx| input.set_text("", cx));
        window.refresh();
        cx.notify();
    }

    fn finish_action(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        match result {
            Ok(()) => {
                self.info = SystemInfo::load();
                self.last_error = None;
            }
            Err(error) => self.last_error = Some(error),
        }
        cx.notify();
    }

    fn set_power_profile(&mut self, profile: &str, cx: &mut Context<Self>) {
        let result = SystemInfo::set_power_profile(profile);
        self.finish_action(result, cx);
    }

    fn history_buttons(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let enabled = self.history_index > 0;
        div()
            .id("history-back")
            .size(px(28.))
            .rounded(px(4.))
            .flex()
            .items_center()
            .justify_center()
            .text_color(TEXT)
            .opacity(if enabled { 1.0 } else { 0.35 })
            .hover(|style| style.bg(CARD_HOVER))
            .child(svg().path(Icon::ArrowLeft.path()).size(px(16.)).text_color(TEXT))
            .on_click(cx.listener(|this, _, window, cx| this.back(window, cx)))
    }

    fn search_box(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let input = self.search.read(cx);
        let focused = input.focus_handle(cx).is_focused(window);
        let typed = !input.text().is_empty();
        div()
            .flex_none()
            .h(px(hybrid_chrome::SEARCH_HEIGHT))
            .w(px(self.search_width(window)))
            .pl(px(12.))
            .pr(px(14.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(16.))
            .border_1()
            .bg(if focused { CONTROL_HOVER } else { CONTROL })
            .border_color(if focused { ACCENT } else { CONTROL_BORDER })
            .child(
                svg()
                    .path(Icon::Search.path())
                    .size(px(16.))
                    .text_color(TERTIARY)
                    .flex_none(),
            )
            .child(div().flex_1().min_w_0().overflow_hidden().child(self.search.clone()))
            .when(typed, |frame| {
                frame.child(
                    div()
                        .id("search-clear")
                        .size(px(24.))
                        .rounded(px(4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(MUTED)
                        .hover(|style| style.bg(CARD_HOVER).text_color(TEXT))
                        .child(svg().path(Icon::Close.path()).size(px(12.)).text_color(MUTED))
                        .on_click(cx.listener(|this, _, window, cx| this.clear_search(window, cx))),
                )
            })
    }

    fn top_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .relative()
            .h(px(hybrid_chrome::ROW_HEIGHT))
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .bg(BG)
            // Below the controls in hit-test order: only empty row space drags.
            .child(hybrid_chrome::drag_area("top-bar-drag"))
            .child(self.search_box(window, cx))
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w(px(180.))
                    .h_full()
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(self.history_buttons(cx))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(TEXT)
                            .child("Einstellungen"),
                    ),
            )
            .child(hybrid_chrome::ssd_spacer())
    }

    fn account_header(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let account_name = if self.info.account_name.is_empty() {
            "Benutzer".to_owned()
        } else {
            self.info.account_name.clone()
        };
        div()
            .id("account")
            .absolute()
            // Keep the account at the same root Y after the 48 px top row.
            .top(px(16.))
            .left(px(16.))
            .w(px(264.))
            .h(px(60.))
            .flex()
            .items_center()
            .child(img(assets::account_image()).size(px(60.)).rounded_full().flex_none())
            .child(
                div()
                    .ml(px(14.))
                    .w(px(190.))
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(div().truncate().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(account_name))
                    .child(div().text_size(px(12.)).text_color(MUTED).child("Lokales Konto")),
            )
            .on_click(cx.listener(|this, _, window, cx| this.navigate(PageId::Accounts, window, cx)))
    }

    fn nav_item(&self, page: PageId, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let selected = self.current.section() == page;
        div()
            .id(format!("nav-{}", page.title()))
            .relative()
            .flex_none()
            .w_full()
            .h(px(40.))
            .rounded(px(4.))
            .bg(if selected { CARD_HOVER } else { TRANSPARENT })
            .hover(|style| style.bg(CARD_HOVER))
            .active(|style| style.bg(CARD_ACTIVE))
            .child(
                div()
                    .absolute()
                    .left(px(1.))
                    .top(px(12.))
                    .w(px(3.))
                    .h(px(16.))
                    .rounded(px(1.5))
                    .bg(if selected { ACCENT } else { TRANSPARENT }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(16.))
                    .top(px(10.))
                    .child(img(assets::nav_image(page, 20.0, self.image_scale)).size(px(20.))),
            )
            .child(
                div()
                    .absolute()
                    .left(px(52.))
                    .right(px(8.))
                    .top(px(10.))
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .truncate()
                    .text_size(px(14.))
                    .text_color(TEXT)
                    .child(page.title()),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.navigate(page, window, cx)))
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        div()
            .id("sidebar-scroll")
            .relative()
            .w(px(296.))
            .h_full()
            .flex_none()
            .bg(SIDEBAR)
            .border_r_1()
            .border_color(BORDER)
            .child(self.account_header(cx))
            .child(
                div()
                    .id("sidebar-pages")
                    .absolute()
                    // Root Y stays 144 px: 48 px row + 96 px offset.
                    .top(px(96.))
                    .left(px(8.))
                    .right(px(8.))
                    .bottom(px(0.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(PageId::nav_pages().map(|page| self.nav_item(page, cx))),
            )
    }

    fn device_spec(&self, label: &str) -> String {
        self.info
            .device_specs
            .iter()
            .find(|(candidate, _)| candidate.as_str() == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_else(|| "nicht verfügbar".into())
    }

    fn device_cards(&self, cx: &mut Context<Self>) -> gpui::Div {
        let device_name = self.device_spec("Gerätename");
        let device_model = self.device_spec("Typ");
        // Wie SystemPage.qml: feste 186×116-Vorschau links, danach die
        // Textspalte mit 20 px Abstand. Keine zusätzliche Flex-Wrapper-Ebene,
        // die bei schmalen Fenstern die Nutzfläche verschiebt.
        div()
            .w_full()
            .h(px(140.))
            .flex()
            .items_center()
            .child(
                div()
                    .w(px(186.))
                    .h(px(116.))
                    .p(px(4.))
                    .rounded(px(6.))
                    .bg(rgb_const(0x000000))
                    .flex_none()
                    .child(
                        img(assets::device_image())
                            .size_full()
                            .rounded(px(2.))
                            .object_fit(ObjectFit::Cover),
                    ),
            )
            .child(
                div()
                    .ml(px(20.))
                    .h(px(116.))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .whitespace_nowrap()
                            .truncate()
                            .text_size(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(TEXT)
                            .child(device_name),
                    )
                    .when(!device_model.is_empty(), |column| {
                        column.child(
                            div()
                                .whitespace_nowrap()
                                .truncate()
                                .text_size(px(14.))
                                .text_color(MUTED)
                                .child(device_model),
                        )
                    })
                    .child(
                        div()
                            .id("rename-pc")
                            .pt(px(4.))
                            .text_size(px(14.))
                            .text_color(ACCENT)
                            .hover(|style| style.text_color(ACCENT_HOVER))
                            .child("Umbenennen")
                            .on_click(cx.listener(|this, _, window, cx| this.navigate(PageId::About, window, cx))),
                    ),
            )
    }

    fn card_icon(&self, glyph: &str, target: PageId) -> AnyElement {
        if let Some(name) = glyph.strip_prefix('@') {
            if name == "nav" {
                img(assets::nav_image(target, 20.0, self.image_scale)).size(px(20.)).into_any_element()
            } else {
                img(assets::card_image(name)).size(px(20.)).into_any_element()
            }
        } else {
            div()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .font_family("Segoe Fluent Icons")
                .text_size(px(20.))
                .text_color(TEXT)
                .child(SharedString::from(glyph.to_owned()))
                .into_any_element()
        }
    }

    fn card_view(&self, card: &Card, index: usize, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let target = card.target;
        div()
            .id(("settings-card", index))
            .w_full()
            .min_h(px(69.))
            .pl(px(16.))
            .pr(px(4.))
            .rounded(px(6.))
            .bg(CARD)
            .border_1()
            .border_color(BORDER)
            .flex()
            .items_center()
            .hover(|style| style.bg(CARD_HOVER))
            .active(|style| style.bg(CARD_ACTIVE))
            .child(div().w(px(20.)).h(px(22.)).flex_none().child(self.card_icon(card.glyph, target)))
            .child(
                div()
                    .ml(px(16.))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(div().text_size(px(14.)).text_color(TEXT).child(card.title))
                    .child(div().text_size(px(12.)).text_color(MUTED).whitespace_normal().child(card.description)),
            )
            .child(
                div()
                    .ml(px(16.))
                    .w(px(16.))
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg().path(Icon::ChevronRight.path()).size(px(16.)).text_color(MUTED)),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.navigate(target, window, cx)))
    }

    fn section_title(&self, title: &str) -> gpui::Div {
        div()
            .w_full()
            .pt(px(12.))
            .pb(px(4.))
            .text_size(px(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(TEXT)
            .child(title.to_owned())
    }

    fn info_card(&self, title: &str, description: &str, glyph: &str, target: PageId) -> gpui::Div {
        div()
            .w_full()
            .min_h(px(69.))
            .px(px(16.))
            .py(px(12.))
            .rounded(px(6.))
            .bg(CARD)
            .border_1()
            .border_color(BORDER)
            .flex()
            .items_center()
            .child(div().w(px(20.)).h(px(22.)).flex_none().child(self.card_icon(glyph, target)))
            .child(
                div()
                    .ml(px(16.))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(14.)).text_color(TEXT).child(title.to_owned()))
                    .child(div().text_size(px(12.)).text_color(MUTED).whitespace_normal().child(description.to_owned())),
            )
    }

    fn key_value(&self, label: &str, value: &str) -> gpui::Div {
        div()
            .w_full()
            .px(px(16.))
            .py(px(12.))
            .flex()
            .gap(px(16.))
            .child(div().w(px(180.)).flex_none().text_size(px(13.)).text_color(MUTED).child(label.to_owned()))
            .child(div().flex_1().min_w_0().text_size(px(13.)).text_color(TEXT).whitespace_normal().child(value.to_owned()))
    }

    /// A read-only value in the old QML Choice style. Display-mode writes need
    /// the native output-management preview/confirm/revert protocol; until that
    /// exists this control is deliberately disabled instead of offering modes
    /// the backend cannot enumerate or apply safely.
    fn display_disabled_choice(
        &self,
        id: &'static str,
        label: &str,
        value: &str,
    ) -> AnyElement {
        let options = vec![value.to_owned()];
        let on_open: controls::OpenHandler = Arc::new(|_, _, _| {});
        let on_select: controls::SelectHandler = Arc::new(|_, _, _| {});
        controls::choice(
            id,
            label,
            value,
            &options,
            0,
            false,
            true,
            on_open,
            on_select,
        )
        .into_any_element()
    }

    fn display_link_row(
        &self,
        id: &'static str,
        glyph: &str,
        title: &str,
        target: PageId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .w_full()
            .child(controls::settings_row(
                Some(self.card_icon(glyph, target)),
                title,
                "",
                Some(controls::chevron()),
                None,
            ))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.navigate(target, window, cx);
            }))
            .into_any_element()
    }

    fn display_controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().w_full().flex().flex_col().gap(px(12.));
        // Nur der erste Ladevorgang darf eine Statuszeile zeigen. Der
        // 5-Sekunden-Refresh im Hintergrund muss das vorhandene Layout
        // unverändert lassen; eine kurz eingeblendete Zeile würde sonst die
        // gesamte Seite sichtbar verschieben (reproduziertes Flackern).
        if self.display_busy && !self.display_loaded {
            view = view.child(controls::muted("Anzeige wird geladen …"));
        }
        for error in [
            self.display_error.as_ref(),
            self.display_brightness_error.as_ref(),
            self.display_scanout_error.as_ref(),
            self.prefs_error.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            view = view.child(
                div()
                    .w_full()
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(6.))
                    .bg(ERROR_BG)
                    .text_color(ERROR_TEXT)
                    .text_size(px(12.))
                    .whitespace_normal()
                    .child(error.clone()),
            );
        }

        let output_count = self
            .display_state
            .as_ref()
            .map(|state| state.outputs.len())
            .unwrap_or(0);
        let output = self
            .display_state
            .as_ref()
            .and_then(|state| readable_outputs(state).next());

        if display::arrangement_visible(output_count) {
            view = view.child(controls::muted(
                "Die Monitoranordnung und sichere Anzeigeänderungen sind noch nicht angebunden.",
            ));
        }

        // Helligkeit und Farbe: unavailable brightness UI is hidden, exactly
        // as the old BrightnessCard does. Night light is a real prefs switch
        // plus a separate chevron link, not a large action button.
        let mut color_rows: Vec<AnyElement> = Vec::new();
        if let Some(brightness) = &self.display_brightness {
            for item in &brightness.outputs {
                match &item.result {
                    Ok(brightness_output) if brightness_output.status.slider_visible() => {
                        let value = brightness_output
                            .value
                            .map(|value| format!("{}%", (value * 100.0).round() as i32))
                            .unwrap_or_else(|| "Wird gelesen …".to_owned());
                        let description = if brightness_output.status.slider_locked() {
                            brightness_status_label(&brightness_output.status)
                        } else {
                            brightness_mechanism_label(&brightness_output.mechanism)
                        };
                        color_rows.push(
                            controls::settings_row(
                                Some(self.card_icon("@color-management", PageId::Display)),
                                "Helligkeit",
                                &description,
                                Some(controls::muted(&value)),
                                None,
                            )
                            .into_any_element(),
                        );
                    }
                    Ok(_) => {
                        // No usable value/bus: the old page shows no brightness
                        // row rather than filling the group with DDC/CI text.
                    }
                    Err(error) => {
                        let name = if item.name.is_empty() {
                            "Unbekannte Ausgabe"
                        } else {
                            &item.name
                        };
                        color_rows.push(
                            controls::settings_row(
                                Some(self.card_icon("@color-management", PageId::Display)),
                                &format!("Helligkeit · {name}"),
                                error,
                                None,
                                None,
                            )
                            .into_any_element(),
                        );
                    }
                }
            }
        }
        let night_light_switch = self.pref_switch(
            "display-night-light",
            "Night light",
            self.prefs.night_light,
            PrefsAction::NightLight,
            cx,
        );
        let night_light_link = div()
            .id("display-night-light-open")
            .w(px(20.))
            .h(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .child(controls::chevron())
            .on_click(cx.listener(|this, _, window, cx| {
                this.navigate(PageId::NightLight, window, cx);
            }));
        let night_light_trailing = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(night_light_switch)
            .child(night_light_link)
            .into_any_element();
        color_rows.push(
            controls::settings_row(
                Some(self.card_icon("@redshift-status-on", PageId::NightLight)),
                "Night light",
                "Verwenden Sie wärmere Farben, um besser schlafen zu können",
                Some(night_light_trailing),
                None,
            )
            .into_any_element(),
        );
        view = view.child(controls::card_group(Some("Helligkeit und Farbe"), color_rows));

        // Skalierung und Layout exists only when an output was readable. The
        // current mode is real data; no unavailable mode list is invented.
        if let Some(output) = output {
            let recommended = display::recommended_scale(output.mode.height);
            let mut scale_value = format_scale(output.scale);
            if (output.scale - recommended).abs() < 0.001 {
                scale_value.push_str("(empfohlen)");
            } else if !display::DISPLAY_SCALES
                .iter()
                .any(|scale| (output.scale - scale).abs() < 0.001)
            {
                scale_value.push_str(" (angepasst)");
            }
            let mut resolution_value = format!("{} ×{}", output.mode.width, output.mode.height);
            if output.current_mode_is_preferred() {
                resolution_value.push_str("(empfohlen)");
            }
            let orientation_value = transform_label(output.transform);
            let scale_rows = vec![
                controls::settings_row(
                    Some(self.card_icon("@zoom-in", PageId::Display)),
                    "Skalen-",
                    "Ändern der Größe von Text, Apps und anderen Elementen",
                    Some(self.display_disabled_choice("display-scale", "Skalierung", &scale_value)),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@view-fullscreen", PageId::Display)),
                    "Auflösung der Anzeige",
                    "Passen Sie die Auflösung an Ihren angeschlossenen Bildschirm an",
                    Some(self.display_disabled_choice(
                        "display-resolution",
                        "Auflösung",
                        &resolution_value,
                    )),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@object-rotate-right", PageId::Display)),
                    "Displayausrichtung",
                    "",
                    Some(self.display_disabled_choice(
                        "display-orientation",
                        "Displayausrichtung",
                        &orientation_value,
                    )),
                    None,
                )
                .into_any_element(),
            ];
            view = view.child(controls::card_group(Some("Skalierung und Layout"), scale_rows));

            if display::advanced_visible(output_count, output.mode.refresh_mhz) {
                let mut advanced_rows = vec![controls::settings_row(
                    Some(self.card_icon("@chronometer", PageId::Display)),
                    "Aktualisierungsrate",
                    "Eine höhere Bildwiederholfrequenz sorgt für flüssigere Bewegungen, verbraucht aber mehr Strom",
                    Some(self.display_disabled_choice(
                        "display-refresh",
                        "Aktualisierungsrate",
                        &format_refresh_rate(output.mode.refresh_mhz),
                    )),
                    None,
                )
                .into_any_element()];
                if display::disconnect_visible(output_count) {
                    let title = if output.enabled {
                        "Dieses Display trennen"
                    } else {
                        "Dieses Display verwenden"
                    };
                    advanced_rows.push(
                        controls::settings_row(
                            Some(self.card_icon("@video-display", PageId::Display)),
                            title,
                            &output.name,
                            Some(controls::button(
                                "display-disconnect",
                                if output.enabled { "Trennen" } else { "Einschalten" },
                                false,
                                true,
                                |_, _, _| {},
                            )),
                            None,
                        )
                        .into_any_element(),
                    );
                }
                view = view.child(controls::card_group(Some("Erweitert"), advanced_rows));
            }

            view = view.child(controls::muted(
                "Skalierung, Auflösung, Ausrichtung und Aktualisierungsrate sind derzeit nur lesend; sichere Änderungen mit Bestätigung sind noch nicht angebunden.",
            ));
        }

        // Spielen uses the persisted Prefs values, never the momentary
        // adaptiveSync/scanout/tearing frame flags from the state reply.
        const VRR_MODES: [VrrMode; 3] = [VrrMode::No, VrrMode::Games, VrrMode::Always];
        const SCANOUT_MODES: [DirectScanout; 2] = [DirectScanout::Auto, DirectScanout::No];
        let vrr_options = vec!["Aus".to_owned(), "Vollbildspiele".to_owned(), "Immer".to_owned()];
        let scanout_options = vec!["Automatisch".to_owned(), "Aus".to_owned()];
        let vrr_index = match self.prefs.vrr {
            VrrMode::No => 0,
            VrrMode::Games => 1,
            VrrMode::Always => 2,
        };
        let scanout_index = match self.prefs.direct_scanout {
            DirectScanout::Auto => 0,
            DirectScanout::No => 1,
        };
        let vrr_value = if self.prefs_loaded {
            vrr_options[vrr_index].clone()
        } else {
            "Wird geladen …".to_owned()
        };
        let scanout_value = if self.prefs_loaded {
            scanout_options[scanout_index].clone()
        } else {
            "Wird geladen …".to_owned()
        };
        let policy_unavailable = self.display_scanout_overridden.is_none();
        let scanout_disabled = policy_unavailable || self.display_scanout_overridden == Some(true);
        let scanout_description = match self.display_scanout_overridden {
            Some(true) => "Direct Scanout wird durch MICA_SCANOUT=0 erzwungen deaktiviert. Entfernen Sie die Überschreibung und starten Sie Mica neu, um sie zu aktivieren.".to_owned(),
            Some(false) => "Ein Vollbildspiel wird ohne Neudarstellung auf dem Bildschirm angezeigt. Wenn bei einem Spiel ein schwarzer Bildschirm oder verzerrte Bilder angezeigt werden, schalten Sie es aus.".to_owned(),
            None if self.display_busy && !self.display_loaded => "Die Scanout-Richtlinie wird geladen …".to_owned(),
            None => "Die Scanout-Richtlinie ist vorübergehend nicht lesbar.".to_owned(),
        };
        let tearing_description = match self.display_scanout_overridden {
            Some(true) => "Nicht verfügbar: MICA_SCANOUT=0 erzwingt die Komposition und deaktiviert asynchrones Tearing".to_owned(),
            Some(false) if self.prefs.direct_scanout == DirectScanout::No => {
                "Nicht verfügbar, wenn Direct Scanout deaktiviert ist. Vollbildspiele werden zusammengesetzt und können kein asynchrones Tearing verwenden".to_owned()
            }
            Some(false) => "Spiele, die dies erfordern, werden auf dem Bildschirm angezeigt, ohne auf den Monitor zu warten: weniger Latenz, mit einigen Rissen im Bild".to_owned(),
            None => "Nicht verfügbar, solange die Scanout-Richtlinie nicht lesbar ist".to_owned(),
        };
        let tearing_disabled = scanout_disabled || self.prefs.direct_scanout == DirectScanout::No;
        let gaming_rows = vec![
            controls::settings_row(
                Some(self.card_icon("@chronometer", PageId::Display)),
                "Aktualisierungsrate",
                "Der Monitor folgt den Bildern des Spiels (VRR, FreeSync, G-Sync): kein Ruckeln oder Tearing. Bei einigen Monitoren kann der Desktop flackern, weshalb die Funktion in der Regel nur für den Vollbildmodus vorgesehen ist.",
                Some(self.pref_choice_with_disabled(
                    "display-vrr",
                    "Variable Bildwiederholrate",
                    &vrr_value,
                    &vrr_options,
                    vrr_index,
                    move |index| PrefsAction::Vrr(VRR_MODES[index]),
                    false,
                    cx,
                )),
                None,
            )
            .into_any_element(),
            controls::settings_row(
                Some(self.card_icon("@video-display", PageId::Display)),
                "Direkter Scanout",
                &scanout_description,
                Some(self.pref_choice_with_disabled(
                    "display-scanout",
                    "Direkter Scanout",
                    &scanout_value,
                    &scanout_options,
                    scanout_index,
                    move |index| PrefsAction::DirectScanout(SCANOUT_MODES[index]),
                    scanout_disabled,
                    cx,
                )),
                None,
            )
            .into_any_element(),
            controls::settings_row(
                Some(self.card_icon("@input-gaming", PageId::Display)),
                "Jedes Bild sofort in Vollbildspielen anzeigen",
                &tearing_description,
                Some(self.pref_switch_with_disabled(
                    "display-tearing",
                    "Asynchrones Tearing",
                    self.prefs.tearing,
                    PrefsAction::Tearing,
                    tearing_disabled,
                    cx,
                )),
                None,
            )
            .into_any_element(),
        ];
        view = view.child(controls::card_group(Some("Spielen"), gaming_rows));
        view = view.child(controls::card_group(
            Some("Zugehörige Styles"),
            vec![self.display_link_row(
                "display-background-link",
                "@preferences-desktop-wallpaper",
                "Hintergrund",
                PageId::Background,
                cx,
            )],
        ));
        view
    }

    fn gaming_view(&self) -> gpui::Div {
        let mut view = div().w_full().flex().flex_col().gap(px(12.));
        if self.gaming_busy && self.gaming_loaded {
            view = view.child(controls::muted("Gaming-Status wird aktualisiert …"));
        }
        if let Some(error) = &self.gaming_error {
            view = view.child(
                div()
                    .w_full()
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(6.))
                    .bg(ERROR_BG)
                    .text_color(ERROR_TEXT)
                    .text_size(px(12.))
                    .whitespace_normal()
                    .child(error.clone()),
            );
        }
        let Some(state) = self.gaming_state.clone() else {
            let description = if self.gaming_busy {
                "Wird geladen …"
            } else if self.gaming_error.is_some() {
                "Gaming-Status konnte nicht geladen werden."
            } else {
                "Gaming-Status ist noch nicht geladen."
            };
            return view.child(controls::card_group(
                None,
                vec![controls::settings_row(None, "Gaming", description, None, None)
                    .into_any_element()],
            ));
        };

        let mango_description = if state.mango_hud {
            "Installiert. In den Startoptionen eines Spiels „mangohud %command%“ eintragen.".to_owned()
        } else {
            "Zeigt Bildrate, Auslastung und Temperaturen im Spiel. MangoHud wurde nicht im PATH gefunden.".to_owned()
        };
        view = view.child(controls::card_group(
            Some("MangoHud"),
            vec![controls::settings_row(
                Some(self.card_icon("\u{e9d9}", PageId::Gaming)),
                "Bildrate und Hardware-Overlay",
                &mango_description,
                Some(controls::muted(if state.mango_hud {
                    "Installiert"
                } else {
                    "Nicht gefunden"
                })),
                None,
            )
            .into_any_element()],
        ));

        let steam_description = if state.steam {
            "Steam wurde im PATH gefunden.".to_owned()
        } else {
            "Ohne Steam nützen die Proton-Builds nichts. Es wird mit dem Paketmanager des Systems installiert. Steam wurde nicht im PATH gefunden.".to_owned()
        };
        view = view.child(controls::card_group(
            Some("Steam"),
            vec![controls::settings_row(
                Some(self.card_icon("\u{e710}", PageId::Gaming)),
                if state.steam { "Steam" } else { "Steam fehlt" },
                &steam_description,
                Some(controls::muted(if state.steam {
                    "Vorhanden"
                } else {
                    "Nicht gefunden"
                })),
                None,
            )
            .into_any_element()],
        ));

        let mut source_rows: Vec<AnyElement> = Vec::new();
        for source in &state.sources {
            let title = if source.recommended {
                format!("{} · Empfohlen", source.name)
            } else {
                source.name.to_owned()
            };
            let content = if source.id == "valve" && !state.steam_builds.is_empty() {
                let builds: Vec<AnyElement> = state
                    .steam_builds
                    .iter()
                    .map(|build| {
                        let version = if build.version.is_empty() {
                            "ohne Fassungsangabe"
                        } else {
                            &build.version
                        };
                        div()
                            .w_full()
                            .py(px(4.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(TEXT)
                                    .whitespace_normal()
                                    .child(format!("{} · {version}", build.name)),
                            )
                            .child(controls::muted(
                                "Steam-eigener Build · Übernehmen ist nicht verfügbar",
                            ))
                            .into_any_element()
                    })
                    .collect();
                Some(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .children(builds)
                        .into_any_element(),
                )
            } else {
                None
            };
            source_rows.push(
                controls::settings_row(
                    Some(self.card_icon(
                        if source.downloadable { "\u{e896}" } else { "\u{e7fc}" },
                        PageId::Gaming,
                    )),
                    &title,
                    source.description,
                    Some(controls::muted("Nur lesend")),
                    content,
                )
                .into_any_element(),
            );
        }
        view = view.child(controls::card_group(Some("Proton"), source_rows));

        let mut installed_rows: Vec<AnyElement> = Vec::new();
        if !state.tools.is_empty() {
            installed_rows.push(
                controls::settings_row(
                    Some(self.card_icon("\u{e895}", PageId::Gaming)),
                    "Nach Aktualisierungen suchen",
                    "Vergleicht die installierten Builds mit den neuesten Fassungen ihrer Quelle · Netzwerksuche ist nicht verfügbar.",
                    Some(controls::muted("Nicht verfügbar")),
                    None,
                )
                .into_any_element(),
            );
        }
        for tool in &state.tools {
            let title = if tool.is_default {
                format!("{} · Standard", tool.name)
            } else {
                tool.name.clone()
            };
            let mut description = if tool.version.is_empty() {
                "ohne Fassungsangabe".to_owned()
            } else {
                tool.version.clone()
            };
            if !tool.source.is_empty() {
                description.push_str(&format!(" · Quelle: {}", tool.source));
            }
            if tool.update {
                description.push_str(&format!(" · Aktualisierung verfügbar: {}", tool.latest));
            }
            installed_rows.push(
                controls::settings_row(
                    Some(self.card_icon(
                        if tool.is_default { "\u{e735}" } else { "\u{e7fc}" },
                        PageId::Gaming,
                    )),
                    &title,
                    &description,
                    Some(controls::muted(if tool.is_default {
                        "Standard"
                    } else {
                        "Nur lesend"
                    })),
                    None,
                )
                .into_any_element(),
            );
        }
        if installed_rows.is_empty() {
            installed_rows.push(
                controls::settings_row(
                    None,
                    "Keine installierten Builds",
                    "Es wurden keine lesbaren Builds im lokalen Kompatibilitätswerkzeug-Verzeichnis gefunden.",
                    None,
                    None,
                )
                .into_any_element(),
            );
        }
        view = view.child(controls::card_group(
            Some("Installierte Builds"),
            installed_rows,
        ));

        let option_rows: Vec<AnyElement> = state
            .options
            .iter()
            .enumerate()
            .map(|(index, option)| {
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .py(px(4.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(14.))
                            .text_color(TEXT)
                            .whitespace_normal()
                            .child(option.label.clone()),
                    )
                    .child(controls::switch(
                        ("gaming-launch-option", index),
                        option.label.as_str(),
                        option.on,
                        true,
                        |_, _, _| {},
                    ))
                    .into_any_element()
            })
            .collect();
        let launch_line = state.launch_options();
        let options_content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(option_rows)
            .child(
                div()
                    .w_full()
                    .pt(px(8.))
                    .text_size(px(12.))
                    .font_family("monospace")
                    .text_color(TERTIARY)
                    .whitespace_normal()
                    .child(launch_line),
            );
        view = view.child(controls::card_group(
            Some("Startoptionen für Steam"),
            vec![controls::settings_row(
                Some(self.card_icon("\u{e713}", PageId::Gaming)),
                "Schalter für Proton und DXVK",
                "Was eingeschaltet ist, wird zu einer Zeile zusammengesetzt, die in Steam unter „Startoptionen“ gehört.",
                Some(controls::muted("Nur lesend")),
                Some(options_content.into_any_element()),
            )
            .into_any_element()],
        ));
        view = view.child(controls::muted(
            "Die acht Schalter sind deaktiviert, weil das Speichern der Startoptionen nicht unterstützt wird. Die Startzeile ist nur eine Lesedarstellung; Kopieren ist nicht verfügbar. Installieren, Entfernen, Aktualisieren, Übernehmen und Als Standard festlegen sind ebenfalls nicht angebunden; diese Ansicht führt keine Netzwerk- oder Schreibzugriffe aus.",
        ));
        view
    }

    fn accounts_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let state = self.accounts_state.clone();
        let mut view = div().w_full().flex().flex_col().gap(px(12.));
        if let Some(notice) = &self.accounts_notice {
            view = view.child(
                div()
                    .w_full()
                    .text_size(px(12.))
                    .text_color(MUTED)
                    .whitespace_normal()
                    .child(notice.clone()),
            );
        }
        if let Some(error) = &self.accounts_error {
            view = view.child(
                div()
                    .w_full()
                    .text_size(px(12.))
                    .text_color(ERROR_TEXT)
                    .whitespace_normal()
                    .child(format!("Das hat nicht geklappt: {error}")),
            );
        }
        if !state.errors.is_empty() {
            view = view.child(
                div()
                    .w_full()
                    .text_size(px(12.))
                    .text_color(ERROR_TEXT)
                    .whitespace_normal()
                    .child(state.errors.join("\n")),
            );
        }
        if !self.accounts_loaded {
            return view.child(
                div()
                    .text_size(px(13.))
                    .text_color(MUTED)
                    .child("Wird geladen …"),
            );
        }

        let account_name = if !state.real_name.is_empty() {
            state.real_name.clone()
        } else if !state.login_name.is_empty() {
            state.login_name.clone()
        } else {
            "Konto".to_owned()
        };
        let account_description = if !state.ready {
            "Kontodaten sind nicht verfügbar.".to_owned()
        } else {
            let role = if state.administrator {
                "Administrator"
            } else {
                "Standardbenutzer"
            };
            if state.login_name.is_empty() {
                role.to_owned()
            } else {
                format!("{role} · {}", state.login_name)
            }
        };
        let mut own_rows = vec![controls::settings_row(
            Some(self.card_icon("\u{e77b}", PageId::Accounts)),
            &account_name,
            &account_description,
            None,
            None,
        )
        .into_any_element()];

        let (name_trailing, name_content) = if self.accounts_name_editing {
            let cancel_view = cx.weak_entity();
            let cancel = controls::button(
                "accounts-name-cancel",
                "Abbrechen",
                false,
                self.accounts_busy,
                move |_, _, cx| {
                    let _ = cancel_view.update(cx, |this, cx| {
                        this.accounts_name_editing = false;
                        cx.notify();
                    });
                },
            );
            let save_view = cx.weak_entity();
            let name_empty = self.accounts_name_input.read(cx).text().trim().is_empty();
            let save = controls::button(
                "accounts-name-save",
                "Ändern",
                true,
                self.accounts_busy || !state.ready || name_empty,
                move |_, _, cx| {
                    let _ = save_view.update(cx, |this, cx| this.accounts_set_real_name(cx));
                },
            );
            let editor = div()
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(self.text_field(&self.accounts_name_input, None))
                .child(cancel)
                .child(save)
                .into_any_element();
            (None, Some(editor))
        } else {
            let open_view = cx.weak_entity();
            let open = controls::button(
                "accounts-name-open",
                "Ändern",
                false,
                self.accounts_busy || !state.ready,
                move |_, _, cx| {
                    let _ = open_view.update(cx, |this, cx| this.begin_accounts_name_edit(cx));
                },
            );
            (Some(open), None)
        };
        own_rows.push(
            controls::settings_row(
                Some(self.card_icon("\u{e8ac}", PageId::Accounts)),
                "Kontonamen ändern",
                "Der Name, der auf dem Anmeldebildschirm und in den Einstellungen erscheint",
                name_trailing,
                name_content,
            )
            .into_any_element(),
        );
        let password_description = if state.login_name.is_empty() {
            "Ein neues Kennwort · Kennwortänderung wird in dieser App nicht unterstützt.".to_owned()
        } else {
            format!(
                "Ein neues Kennwort für {} · Kennwortänderung wird in dieser App nicht unterstützt.",
                state.login_name
            )
        };
        own_rows.push(
            controls::settings_row(
                Some(self.card_icon("\u{e72e}", PageId::Accounts)),
                "Kennwort ändern",
                &password_description,
                Some(controls::button(
                    "accounts-password-unsupported",
                    "Ändern",
                    false,
                    true,
                    |_, _, _| {},
                )),
                None,
            )
            .into_any_element(),
        );
        view = view.child(controls::card_group(Some("Ihr Konto"), own_rows));

        // ListCachedUsers-Reihenfolge beibehalten; das eigene Konto ist bereits
        // oben und wird vom Backend nicht noch einmal in others aufgenommen.
        let mut other_rows: Vec<AnyElement> = Vec::new();
        for other in &state.others {
            let title = if other.real_name.is_empty() {
                &other.login_name
            } else {
                &other.real_name
            };
            let role = if other.administrator {
                "Administrator"
            } else {
                "Standardbenutzer"
            };
            let description = if other.login_name.is_empty() {
                role.to_owned()
            } else {
                format!("{role} · {}", other.login_name)
            };
            other_rows.push(
                controls::settings_row(
                    Some(self.card_icon("\u{e77b}", PageId::Accounts)),
                    title,
                    &description,
                    None,
                    None,
                )
                .into_any_element(),
            );
        }
        other_rows.push(
            controls::settings_row(
                Some(self.card_icon("\u{e710}", PageId::Accounts)),
                "Weitere Person zu diesem PC hinzufügen",
                "Erstellen Sie ein lokales Konto für eine andere Person · Konten anlegen ist hier nicht angebunden; das Anlegen mit Kennwort wird nicht unterstützt.",
                None,
                None,
            )
            .into_any_element(),
        );
        view.child(controls::card_group(Some("Andere Benutzer"), other_rows))
    }

    fn audio_feedback(&self) -> Option<AnyElement> {
        let mut messages = Vec::new();
        if let Some(error) = &self.audio_error {
            messages.push(error.clone());
        }
        if let Some(error) = &self.audio_read_error {
            messages.push(error.clone());
        }
        messages.extend(self.audio_state.errors.iter().cloned());
        if messages.is_empty() {
            return None;
        }
        Some(
            div()
                .w_full()
                .px(px(16.))
                .py(px(8.))
                .text_size(px(12.))
                .text_color(ERROR_TEXT)
                .whitespace_normal()
                .child(messages.join("\n"))
                .into_any_element(),
        )
    }

    fn audio_gate(&self) -> Option<AnyElement> {
        if self.audio_loaded && self.audio_state.available {
            return None;
        }
        let (title, description, icon) = if !self.audio_loaded {
            ("Audio", "Wird geladen …", "audio-speakers")
        } else {
            (
                "Ton ist nicht verfügbar",
                "PipeWire ist nicht erreichbar. Solange eine Audio-Seite geöffnet ist, wird automatisch erneut versucht.",
                "dialog-warning",
            )
        };
        Some(
            controls::settings_row(
                Some(self.audio_icon(icon, "audio-speakers")),
                title,
                description,
                None,
                None,
            )
            .into_any_element(),
        )
    }

    fn audio_hotplug_view(&self) -> Option<AnyElement> {
        if self.audio_hotplug_events.is_empty() && self.audio_hotplug_warnings.is_empty() {
            return None;
        }
        let mut rows = vec![controls::muted(
            "Geräte werden auf dieser Seite automatisch aktualisiert. Entfernungen werden erst nach drei gültigen Lesevorgängen bestätigt.",
        )];
        for event in self.audio_hotplug_events.iter().rev() {
            rows.push(
                controls::settings_row(
                    Some(self.audio_icon(
                        if event.is_removal() { "device-remove" } else { "device-add" },
                        "audio-card",
                    )),
                    &event.description(),
                    "",
                    None,
                    None,
                )
                .into_any_element(),
            );
        }
        for warning in &self.audio_hotplug_warnings {
            rows.push(controls::muted(warning));
        }
        Some(controls::card_group(Some("Geräteerkennung"), rows).into_any_element())
    }

    fn audio_policy_view(
        &self,
        device: &audio::DeviceInfo,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let device_name = device.name.clone();
        let policy_view = cx.weak_entity();
        let check = controls::button(
            "audio-policy-check",
            "Empfehlung prüfen",
            false,
            self.audio_busy,
            move |_, _, cx| {
                let _ = policy_view.update(cx, |this, cx| {
                    let request = audio::PolicyRequest {
                        output_layout: audio::LayoutPreference::BestExposed,
                        input_layout: audio::LayoutPreference::BestExposed,
                        rate: audio::RatePreference::BestExposed,
                        format: audio::FormatPreference::BestExposed,
                    };
                    let result = audio::recommend_device_policy(
                        &this.audio_state,
                        &device_name,
                        &request,
                    );
                    match result {
                        Ok(recommendation) => {
                            this.audio_error = None;
                            this.audio_policy = Some(recommendation);
                        }
                        Err(error) => {
                            this.audio_policy = None;
                            this.audio_error = Some(error);
                        }
                    }
                    cx.notify();
                });
            },
        );
        let mut rows = vec![
            controls::settings_row(
                Some(self.audio_icon("preferences-system", "audio-card")),
                "Automatische Optimierung",
                "Prüft nur die aktuell exponierten Profile, Kanallayouts, Probenraten und Formate. Es wird nichts geändert oder angewendet.",
                Some(check),
                None,
            )
            .into_any_element(),
            controls::muted(
                "Exposiert bedeutet nicht garantiert stabil oder hochwertig. Eine Anwendung wäre nur nach gesonderter Bestätigung, frischem Auslesen und anschließender Kontrolle möglich.",
            ),
        ];
        if let Some(recommendation) = self
            .audio_policy
            .as_ref()
            .filter(|recommendation| recommendation.device_name == device.name)
        {
            let summary = if recommendation.has_changes() {
                "Es gibt exponierte Alternativen. Sie wurden nicht angewendet; der aktuelle Stand bleibt aktiv."
            } else {
                "Keine strikt verbesserte exponierte Alternative gefunden. Der aktuelle Stand bleibt unverändert."
            };
            rows.push(controls::muted(summary));
            for (label, profile) in [
                ("Ausgabe", &recommendation.output_profile),
                ("Eingabe", &recommendation.input_profile),
            ] {
                if profile.change_recommended {
                    rows.push(controls::muted(&format!(
                        "{label}: Profilvorschlag {} → {} (nicht angewendet)",
                        profile.current.as_deref().unwrap_or("unbekannt"),
                        profile.recommended.as_deref().unwrap_or("unbekannt")
                    )));
                }
            }
            let status = |value: audio::RequestStatus| match value {
                audio::RequestStatus::NotRequested => "unverändert",
                audio::RequestStatus::Exposed => "exponiert",
                audio::RequestStatus::NotExposed => "nicht exponiert",
                audio::RequestStatus::Unknown => "unbekannt",
            };
            let layout = |value: Option<audio::ChannelLayout>| match value {
                Some(audio::ChannelLayout::Mono) => "Mono".to_owned(),
                Some(audio::ChannelLayout::Stereo) => "Stereo".to_owned(),
                Some(audio::ChannelLayout::Surround51) => "5.1".to_owned(),
                Some(audio::ChannelLayout::Surround71) => "7.1".to_owned(),
                Some(audio::ChannelLayout::Other) | None => "anderes/unbekannt".to_owned(),
            };
            for (label, endpoint) in [
                ("Ausgabe", &recommendation.output),
                ("Eingabe", &recommendation.input),
            ] {
                rows.push(controls::muted(&format!(
                    "{label}: Layout {} ({}); Probenrate {} ({}); Format {} ({})",
                    layout(endpoint.layout),
                    status(endpoint.layout_status),
                    endpoint
                        .sample_rate
                        .map(|rate| format!("{rate} Hz"))
                        .unwrap_or_else(|| "unbekannt".to_owned()),
                    status(endpoint.rate_status),
                    endpoint.format.as_deref().unwrap_or("unbekannt"),
                    status(endpoint.format_status)
                )));
            }
            for text in recommendation
                .reasons
                .iter()
                .chain(recommendation.fallbacks.iter())
                .chain(recommendation.warnings.iter())
                .take(12)
            {
                rows.push(controls::muted(text));
            }
        }
        controls::card_group(Some("Geräteoptimierung"), rows)
    }

    fn audio_icon(&self, name: &str, fallback: &str) -> AnyElement {
        assets::themed_icon(name)
            .or_else(|| assets::themed_icon(fallback))
            .map(|icon| img(icon).size(px(20.)).into_any_element())
            .unwrap_or_else(|| self.card_icon("@audio-speakers", PageId::Sound))
    }

    fn audio_icon_button(
        &self,
        id: String,
        icon: &str,
        label: &str,
        disabled: bool,
        action: AudioAction,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.weak_entity();
        div()
            .id(id)
            .size(px(32.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .opacity(if disabled { 0.35 } else { 1.0 })
            .hover(|style| style.bg(CARD_HOVER))
            .aria_label(label.to_owned())
            .when(!disabled, |button| {
                button.on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    let _ = view.update(cx, |this, cx| this.audio_action(action.clone(), cx));
                })
            })
            .child(self.audio_icon(icon, icon))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn audio_slider(
        &self,
        id: String,
        min: f64,
        max: f64,
        step: f64,
        committed: f64,
        disabled: bool,
        center_snap: bool,
        action: impl Fn(f64) -> AudioAction + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let display = self.audio_slider_live.get(&id).copied().unwrap_or(committed);
        let fraction = if max > min {
            ((display - min) / (max - min)) as f32
        } else {
            0.0
        };
        // Dynamische Geräte-/App-IDs werden beim ersten Rendern registriert.
        // Dieselbe Zelle muss über alle Neuzeichnungen erhalten bleiben, sonst
        // bricht arke-ui den Drag nach dem ersten Slide-Ereignis ab.
        let dragging = self
            .audio_slider_drags
            .borrow_mut()
            .entry(id.clone())
            .or_insert_with(|| Rc::new(Cell::new(false)))
            .clone();
        let view = cx.weak_entity();
        let on_slide: OnSlide = Rc::new(move |fraction, _, cx| {
            let raw = min + f64::from(fraction.clamp(0.0, 1.0)) * (max - min);
            let mut snapped = min + ((raw - min) / step).round() * step;
            snapped = snapped.clamp(min, max);
            if center_snap && snapped.abs() < 0.05 {
                snapped = 0.0;
            }
            snapped = (snapped * 10_000.0).round() / 10_000.0;
            let _ = view.update(cx, |this, cx| {
                let had_live = this.audio_slider_live.contains_key(&id);
                let changed = this.audio_slider_live.get(&id).copied() != Some(snapped);
                this.audio_slider_live.insert(id.clone(), snapped);
                if changed && (had_live || (snapped - committed).abs() > 0.000_01) {
                    this.audio_action(action(snapped), cx);
                }
                cx.notify();
            });
        });
        div()
            .w(px(220.))
            .flex_none()
            .child(if disabled {
                controls::progress(fraction).into_any_element()
            } else {
                arke_ui::slider::slider(fraction, dragging, on_slide).into_any_element()
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn audio_volume_control(
        &self,
        id: String,
        direction: audio::Direction,
        name: String,
        volume: f64,
        muted: bool,
        intervals: i32,
        disabled: bool,
        app_key: Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let slider_id = format!("{id}-slider");
        let display = self
            .audio_slider_live
            .get(&slider_id)
            .copied()
            .unwrap_or(volume);
        let icon = match (direction, muted) {
            (audio::Direction::Output, true) => "audio-volume-muted",
            (audio::Direction::Output, false) => "audio-volume-high",
            (audio::Direction::Input, true) => "microphone-sensitivity-muted",
            (audio::Direction::Input, false) => "audio-input-microphone",
        };
        let mute_action = match &app_key {
            Some(key) => AudioAction::SetAppMuted(key.clone(), !muted),
            None => AudioAction::SetMuted(direction, name.clone(), !muted),
        };
        let mute = self.audio_icon_button(
            format!("{id}-mute"),
            icon,
            if muted { "Ton einschalten" } else { "Stummschalten" },
            disabled || self.audio_busy,
            mute_action,
            cx,
        );
        let action_name = name.clone();
        let action_app = app_key.clone();
        let slider = self.audio_slider(
            slider_id,
            0.0,
            1.0,
            1.0 / f64::from(audio::volume_grid(intervals).max(1)),
            volume,
            disabled,
            false,
            move |value| match &action_app {
                Some(key) => AudioAction::SetAppVolume(key.clone(), value),
                None => AudioAction::SetVolume(direction, action_name.clone(), value),
            },
            cx,
        );
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(mute)
            .child(slider)
            .child(
                div()
                    .w(px(32.))
                    .flex_none()
                    .text_size(px(14.))
                    .text_color(TEXT)
                    .text_align(gpui::TextAlign::Right)
                    .child(format!("{:.0}", display * 100.0)),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn audio_choice(
        &self,
        id: String,
        label: &str,
        value: String,
        options: Vec<String>,
        current: usize,
        disabled: bool,
        actions: Vec<Option<AudioAction>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open_view = cx.weak_entity();
        let open_id = id.clone();
        let on_open: controls::OpenHandler = Arc::new(move |open, _, cx| {
            let _ = open_view.update(cx, |this, cx| {
                this.audio_open_choice = open.then_some(open_id.clone());
                cx.notify();
            });
        });
        let select_view = cx.weak_entity();
        let on_select: controls::SelectHandler = Arc::new(move |index, _, cx| {
            let _ = select_view.update(cx, |this, cx| {
                this.audio_open_choice = None;
                if let Some(Some(action)) = actions.get(index) {
                    this.audio_action(action.clone(), cx);
                }
                cx.notify();
            });
        });
        controls::owned_choice(
            &id,
            label,
            &value,
            &options,
            current,
            self.audio_open_choice.as_deref() == Some(id.as_str()),
            disabled || self.audio_busy || !self.audio_loaded,
            on_open,
            on_select,
        )
        .into_any_element()
    }

    fn audio_caption(&self, text: &str) -> AnyElement {
        div()
            .w_full()
            .px(px(16.))
            .py(px(8.))
            .text_size(px(12.))
            .text_color(MUTED)
            .whitespace_normal()
            .child(text.to_owned())
            .into_any_element()
    }

    fn audio_endpoint_row(
        &self,
        endpoint: &audio::EndpointInfo,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let direction = endpoint.direction;
        let name = endpoint.name.clone();
        let device_name = endpoint.device_name.clone();
        let properties_name = name.clone();
        let properties_device = device_name.clone();
        let properties_view = cx.weak_entity();
        let properties = div()
            .id(("audio-properties", endpoint.id))
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .hover(|style| style.bg(CARD_HOVER))
            .aria_label("Eigenschaften".to_owned())
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                let _ = properties_view.update(cx, |this, cx| {
                    this.show_sound_device(
                        Some(direction),
                        &properties_name,
                        &properties_device,
                        window,
                        cx,
                    );
                });
            })
            .child(controls::chevron());
        let trailing = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(controls::radio_circle(
                endpoint.is_default,
                self.audio_busy && !endpoint.is_default,
            ))
            .child(properties);
        let mut row = controls::settings_row(
            Some(self.audio_icon(&endpoint.icon, "audio-speakers")),
            &endpoint.description,
            if endpoint.is_default { "Standardgerät" } else { "" },
            Some(trailing.into_any_element()),
            None,
        )
        .id(("audio-endpoint", endpoint.id));
        if !endpoint.is_default && !self.audio_busy {
            let view = cx.weak_entity();
            let action = AudioAction::SetDefault(direction, name);
            row = row.on_click(move |_, _, cx| {
                let _ = view.update(cx, |this, cx| this.audio_action(action.clone(), cx));
            });
        }
        row.into_any_element()
    }

    fn audio_volume_row(
        &self,
        endpoint: &audio::EndpointInfo,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let direction = endpoint.direction;
        let icon = match (direction, endpoint.muted) {
            (audio::Direction::Output, true) => "audio-volume-muted",
            (audio::Direction::Output, false) => "audio-volume-high",
            (audio::Direction::Input, true) => "microphone-sensitivity-muted",
            (audio::Direction::Input, false) => "audio-input-microphone",
        };
        let control = self.audio_volume_control(
            format!("audio-volume-{}-{name}", direction.kind(), name = endpoint.name),
            direction,
            endpoint.name.clone(),
            endpoint.volume,
            endpoint.muted,
            endpoint.intervals,
            false,
            None,
            cx,
        );
        controls::settings_row(
            Some(self.audio_icon(icon, icon)),
            "Lautstärke",
            "",
            Some(control),
            None,
        )
        .into_any_element()
    }

    fn sound_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let state = self.audio_state.clone();
        let mut view = div().w_full().flex().flex_col().gap(px(12.));
        if let Some(feedback) = self.audio_feedback() {
            view = view.child(feedback);
        }
        if let Some(gate) = self.audio_gate() {
            return view.child(gate);
        }
        if let Some(hotplug) = self.audio_hotplug_view() {
            view = view.child(hotplug);
        }

        let mut output_rows = Vec::new();
        if state.outputs.is_empty() {
            output_rows.push(self.audio_caption("Keine Ausgabegeräte gefunden."));
        }
        for endpoint in &state.outputs {
            output_rows.push(self.audio_endpoint_row(endpoint, cx));
        }
        if let Some(endpoint) = state.default_output() {
            output_rows.push(self.audio_volume_row(endpoint, cx));
        }
        view = view.child(controls::card_group(Some("Ausgabe"), output_rows));

        if !state.inputs.is_empty() {
            let mut input_rows = vec![self.audio_caption(
                "Wählen Sie ein Gerät zum Sprechen oder Aufnehmen aus",
            )];
            for endpoint in &state.inputs {
                input_rows.push(self.audio_endpoint_row(endpoint, cx));
            }
            if let Some(endpoint) = state.default_input() {
                input_rows.push(self.audio_volume_row(endpoint, cx));
                let description = if endpoint.muted {
                    "Das Mikrofon ist stumm geschaltet."
                } else {
                    "Sprechen Sie, um Ihr Mikrofon zu testen"
                };
                input_rows.push(
                    controls::settings_row(
                        Some(self.audio_icon("audio-input-microphone", "audio-input-microphone")),
                        "Eingangspegel",
                        &format!("{description} · Pegelmesser in dieser App noch nicht verfügbar"),
                        Some(
                            div()
                                .w(px(220.))
                                .flex_none()
                                .child(controls::progress(0.0))
                                .into_any_element(),
                        ),
                        None,
                    )
                    .into_any_element(),
                );
            }
            view = view.child(controls::card_group(Some("Eingabe"), input_rows));
        }

        let mut advanced_rows = Vec::new();
        for device in state.off_devices() {
            let device_name = device.name.clone();
            let view_entity = cx.weak_entity();
            let row = controls::settings_row(
                Some(self.audio_icon(&device.icon, "audio-card")),
                &device.description,
                "Ausgeschaltet",
                Some(controls::chevron()),
                None,
            )
            .id(("audio-off-device", device.id))
            .on_click(move |_, window, cx| {
                let _ = view_entity.update(cx, |this, cx| {
                    this.show_sound_device(None, "", &device_name, window, cx);
                });
            });
            advanced_rows.push(row.into_any_element());
        }
        let mixer_view = cx.weak_entity();
        advanced_rows.push(
            controls::settings_row(
                Some(self.audio_icon("view-media-equalizer", "audio-speakers")),
                "Lautstärkemixer",
                "Die Lautstärke jeder App und die von ihr verwendeten Geräte",
                Some(controls::chevron()),
                None,
            )
            .id("audio-volume-mixer-link")
            .on_click(move |_, window, cx| {
                let _ = mixer_view.update(cx, |this, cx| {
                    this.navigate(PageId::VolumeMixer, window, cx);
                });
            })
            .into_any_element(),
        );

        if !state.sample_rate.mode.is_empty() {
            let mut rates = vec![(0_i64, "Automatisch".to_owned())];
            rates.extend(
                state
                    .sample_rate
                    .choices
                    .iter()
                    .map(|rate| (i64::from(*rate), format!("{rate} Hz"))),
            );
            if state.sample_rate.mode == "custom" {
                rates.push((-1, "Angepasst".to_owned()));
            }
            let options: Vec<String> = rates.iter().map(|(_, label)| label.clone()).collect();
            let current = rates
                .iter()
                .position(|(rate, _)| *rate == state.sample_rate.rate)
                .unwrap_or(0);
            let actions = rates
                .iter()
                .map(|(rate, _)| {
                    (*rate >= 0).then_some(AudioAction::SetSampleRate(*rate as u32))
                })
                .collect();
            let choice = self.audio_choice(
                "audio-sample-rate".to_owned(),
                "Probenrate",
                options.get(current).cloned().unwrap_or_default(),
                options,
                current,
                false,
                actions,
                cx,
            );
            let description = match state.sample_rate.mode.as_str() {
                "automatic" => "Der Ton wird mit seiner eigenen Geschwindigkeit abgespielt, ohne Konvertierung".to_owned(),
                "fixed" => format!("Alle Töne werden in {} Hz umgewandelt", state.sample_rate.rate),
                _ => format!(
                    "An anderer Stelle eingestellt: {} Hz",
                    state
                        .sample_rate
                        .allowed_rates
                        .iter()
                        .map(u32::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            };
            advanced_rows.push(
                controls::settings_row(
                    Some(self.audio_icon("chronometer", "audio-speakers")),
                    "Probenrate",
                    &description,
                    Some(choice),
                    None,
                )
                .into_any_element(),
            );
        }

        let restart_view = cx.weak_entity();
        let restart = controls::button(
            "audio-restart",
            "Neu starten",
            false,
            self.audio_busy,
            move |_, _, cx| {
                let _ = restart_view.update(cx, |this, cx| {
                    this.audio_action(AudioAction::RestartAudio, cx);
                });
            },
        );
        advanced_rows.push(
            controls::settings_row(
                Some(self.audio_icon("view-refresh", "audio-speakers")),
                "Audio neu starten",
                "Wenn der Ton hängt. Der Ton wird für einige Sekunden unterbrochen und die Apps stellen die Verbindung wieder her.",
                Some(restart),
                None,
            )
            .into_any_element(),
        );
        view.child(controls::card_group(Some("Erweitert"), advanced_rows))
    }

    fn sound_device_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let state = self.audio_state.clone();
        let selection = self.sound_selection.clone();
        let mut view = div().w_full().flex().flex_col().gap(px(12.));
        if let Some(feedback) = self.audio_feedback() {
            view = view.child(feedback);
        }
        if let Some(gate) = self.audio_gate() {
            return view.child(gate);
        }
        if let Some(hotplug) = self.audio_hotplug_view() {
            view = view.child(hotplug);
        }

        let endpoint = if let Some(direction) = selection.direction {
            let endpoints = match direction {
                audio::Direction::Output => &state.outputs,
                audio::Direction::Input => &state.inputs,
            };
            endpoints
                .iter()
                .find(|endpoint| endpoint.name == selection.endpoint_name)
                .cloned()
        } else if !selection.endpoint_name.is_empty() {
            state
                .endpoints
                .iter()
                .find(|endpoint| endpoint.name == selection.endpoint_name)
                .cloned()
        } else if selection.device_name.is_empty() {
            state
                .default_output()
                .cloned()
                .or_else(|| state.outputs.first().cloned())
                .or_else(|| state.inputs.first().cloned())
        } else {
            None
        };
        let device_name = endpoint
            .as_ref()
            .map(|endpoint| endpoint.device_name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or(selection.device_name);
        let device = state.device(&device_name).cloned();

        if let Some(endpoint) = &endpoint {
            let output = endpoint.direction == audio::Direction::Output;
            let renamable = endpoint.can_format
                || device.as_ref().map(|device| device.bluetooth).unwrap_or(false);
            let default_view = cx.weak_entity();
            let default_action = AudioAction::SetDefault(
                endpoint.direction,
                endpoint.name.clone(),
            );
            let trailing = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .when(renamable, |row| {
                    row.child(controls::button(
                        "audio-rename-disabled",
                        "Umbenennen",
                        false,
                        true,
                        |_, _, _| {},
                    ))
                })
                .when(!endpoint.is_default, |row| {
                    row.child(controls::button(
                        ("audio-set-default", endpoint.id),
                        "Als Standard festlegen",
                        false,
                        self.audio_busy,
                        move |_, _, cx| {
                            let _ = default_view.update(cx, |this, cx| {
                                this.audio_action(default_action.clone(), cx);
                            });
                        },
                    ))
                });
            let description = if endpoint.is_default {
                if output { "Standard-Ausgabegerät" } else { "Standard-Eingabegerät" }
            } else {
                ""
            };
            view = view.child(controls::settings_row_height(
                Some(self.audio_icon(&endpoint.icon, "audio-speakers")),
                &endpoint.description,
                description,
                Some(trailing.into_any_element()),
                renamable.then(|| {
                    controls::muted("Umbenennen ist in dieser App noch nicht angebunden.")
                }),
                80.,
            ));
        } else {
            let (title, description, icon) = if let Some(device) = &device {
                (
                    device.description.clone(),
                    if device.off {
                        "Deaktiviert. Aktivieren Sie es, um es wieder zu verwenden."
                    } else {
                        "Möglicherweise wurde der Stecker gezogen oder das Gerät ausgeschaltet."
                    },
                    device.icon.as_str(),
                )
            } else {
                (
                    "Dieses Gerät ist nicht verfügbar".to_owned(),
                    "Möglicherweise wurde der Stecker gezogen oder das Gerät ausgeschaltet.",
                    "dialog-information",
                )
            };
            view = view.child(controls::settings_row_height(
                Some(self.audio_icon(icon, "dialog-information")),
                &title,
                description,
                None,
                None,
                80.,
            ));
        }

        if let Some(device) = &device {
            let off_profile = device
                .profiles
                .iter()
                .find(|profile| profile.name == "off")
                .cloned();
            let best_profile = device.best_profile().cloned();
            let mut rows = Vec::new();
            if let Some(off_profile) = off_profile.clone() {
                let switch_view = cx.weak_entity();
                let device_name = device.name.clone();
                let disabled = self.audio_busy || (device.off && best_profile.is_none());
                let toggle = controls::switch(
                    ("audio-device-enabled", device.id),
                    "Dieses Gerät verwenden",
                    !device.off,
                    disabled,
                    move |on, _, cx| {
                        let profile = if on { best_profile.clone() } else { Some(off_profile.clone()) };
                        if let Some(profile) = profile {
                            let _ = switch_view.update(cx, |this, cx| {
                                this.audio_action(
                                    AudioAction::SetProfile(device_name.clone(), profile.index),
                                    cx,
                                );
                            });
                        }
                    },
                );
                rows.push(
                    controls::settings_row(
                        Some(self.audio_icon("system-shutdown", "audio-card")),
                        "Dieses Gerät verwenden",
                        "",
                        Some(toggle),
                        None,
                    )
                    .into_any_element(),
                );
            }

            let profiles: Vec<audio::ProfileInfo> = device
                .profiles
                .iter()
                .filter(|profile| profile.name != "off")
                .cloned()
                .collect();
            if !device.off && profiles.len() > 1 {
                let options: Vec<String> = profiles
                    .iter()
                    .map(|profile| profile.description.clone())
                    .collect();
                let current = profiles
                    .iter()
                    .position(|profile| profile.index == device.profile)
                    .unwrap_or(0);
                let actions = profiles
                    .iter()
                    .map(|profile| {
                        Some(AudioAction::SetProfile(device.name.clone(), profile.index))
                    })
                    .collect();
                let choice = self.audio_choice(
                    format!("audio-profile-{}", device.id),
                    if device.bluetooth { "Profil und Codec" } else { "Profil" },
                    options.get(current).cloned().unwrap_or_default(),
                    options,
                    current,
                    false,
                    actions,
                    cx,
                );
                let description = if device.bluetooth {
                    "Hohe Qualität beim Hören oder bei Anrufen mit dem Mikrofon des Headsets"
                } else {
                    "Welche Ausgänge und Eingänge die Soundkarte bietet"
                };
                rows.push(
                    controls::settings_row(
                        Some(self.audio_icon(
                            if device.bluetooth { "audio-headset" } else { "audio-card" },
                            "audio-card",
                        )),
                        if device.bluetooth { "Profil und Codec" } else { "Profil" },
                        description,
                        Some(choice),
                        None,
                    )
                    .into_any_element(),
                );
            }
            view = view.child(controls::card_group(
                Some(if device.bluetooth { "Kopfbügel" } else { "Soundkarte" }),
                rows,
            ));
        }

        if let Some(endpoint) = &endpoint {
            let output = endpoint.direction == audio::Direction::Output;
            let mut rows = vec![self.audio_volume_row(endpoint, cx)];
            if endpoint.stereo {
                let slider_id = format!(
                    "audio-balance-{}-{name}",
                    endpoint.direction.kind(),
                    name = endpoint.name
                );
                let direction = endpoint.direction;
                let name = endpoint.name.clone();
                let balance = self.audio_slider(
                    slider_id,
                    -1.0,
                    1.0,
                    0.02,
                    endpoint.balance,
                    endpoint.volume <= 0.0,
                    true,
                    move |value| AudioAction::SetBalance(direction, name.clone(), value),
                    cx,
                );
                let trailing = div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().text_size(px(12.)).text_color(MUTED).child("Links"))
                    .child(balance)
                    .child(div().text_size(px(12.)).text_color(MUTED).child("Rechts"));
                rows.push(
                    controls::settings_row(
                        Some(self.audio_icon("audio-speakers", "audio-speakers")),
                        "Balance",
                        if endpoint.volume <= 0.0 {
                            "Erhöhen Sie die Lautstärke, um die Balance zu ändern."
                        } else {
                            ""
                        },
                        Some(trailing.into_any_element()),
                        None,
                    )
                    .into_any_element(),
                );
            }
            if output {
                rows.push(
                    controls::settings_row(
                        Some(self.audio_icon("media-playback-start", "audio-speakers")),
                        "Sound testen",
                        "Ein Signalton links, dann rechts",
                        Some(controls::button(
                            "audio-test-disabled",
                            "Test",
                            false,
                            true,
                            |_, _, _| {},
                        )),
                        Some(controls::muted(
                            "Der Testton ist in dieser App noch nicht verfügbar; es wird kein Ton abgespielt.",
                        )),
                    )
                    .into_any_element(),
                );
            } else {
                rows.push(
                    controls::settings_row(
                        Some(self.audio_icon("audio-input-microphone", "audio-input-microphone")),
                        "Eingangspegel",
                        if endpoint.muted {
                            "Das Mikrofon ist stumm geschaltet."
                        } else {
                            "Sprechen Sie, um Ihr Mikrofon zu testen"
                        },
                        None,
                        Some(controls::muted(
                            "Der Pegelmesser ist in dieser App noch nicht verfügbar; es wird kein Pegel vorgetäuscht.",
                        )),
                    )
                    .into_any_element(),
                );
            }
            view = view.child(controls::card_group(
                Some(if output { "Ausgabeeinstellungen" } else { "Eingabeeinstellungen" }),
                rows,
            ));

            if endpoint.can_format {
                let mut format_rows = vec![
                    self.audio_caption(
                        "Wenn Sie die Abtastrate oder das Format ändern, wird der Ton für etwa eine Sekunde unterbrochen.",
                    ),
                    self.audio_caption(
                        "Gerätespezifische Formatänderungen und direkte rohe Stream-Schreibzugriffe sind hier noch nicht angebunden; die Werte unten werden nur gelesen.",
                    ),
                ];
                let now = if endpoint.rate == 0 {
                    if output { "Spielt nicht".to_owned() } else { "Zeichnet nicht auf".to_owned() }
                } else {
                    let mut text = if endpoint.bits > 0 {
                        format!("{} Hz, {} Bit", endpoint.rate, endpoint.bits)
                    } else {
                        format!("{} Hz", endpoint.rate)
                    };
                    if endpoint.converted.is_empty() {
                        text.push_str(" · Keine Umwandlung");
                    } else {
                        text.push_str(" · Konvertiert: ");
                        text.push_str(
                            &endpoint
                                .converted
                                .iter()
                                .map(|app| format!("{} ({} Hz)", app.name, app.rate))
                                .collect::<Vec<_>>()
                                .join(", "),
                        );
                    }
                    text
                };
                format_rows.push(
                    controls::settings_row(
                        Some(self.audio_icon("audio-x-generic", "audio-card")),
                        "Jetzt",
                        &now,
                        None,
                        None,
                    )
                    .into_any_element(),
                );
                let rate_value = if endpoint.fixed_rate == 0 {
                    "Dem System folgen".to_owned()
                } else {
                    format!("Immer {} Hz", endpoint.fixed_rate)
                };
                let rate_description = if endpoint.fixed_rate == 0 {
                    "Entsprechend dem System ändert es sich mit dem, was abgespielt wird".to_owned()
                } else {
                    format!("Aktuell fest auf {} Hz eingestellt", endpoint.fixed_rate)
                };
                let rate_note = if endpoint.rates.is_empty() {
                    "Keine gerätespezifischen Raten gemeldet; eine Änderung ist hier nicht angebunden.".to_owned()
                } else {
                    format!(
                        "Gemeldete Raten: {} Hz. Eine gerätespezifische Änderung ist hier noch nicht angebunden.",
                        endpoint
                            .rates
                            .iter()
                            .map(u32::to_string)
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                format_rows.push(
                    controls::settings_row(
                        Some(self.audio_icon("chronometer", "audio-card")),
                        "Probenrate",
                        &rate_description,
                        Some(
                            div()
                                .text_size(px(14.))
                                .text_color(MUTED)
                                .child(rate_value)
                                .into_any_element(),
                        ),
                        Some(controls::muted(&rate_note)),
                    )
                    .into_any_element(),
                );
                if endpoint.formats.len() > 1 {
                    let format_value = if endpoint.fixed_format.is_empty() {
                        "Beste Option".to_owned()
                    } else {
                        endpoint
                            .formats
                            .iter()
                            .find(|format| format.name == endpoint.fixed_format)
                            .map(|format| format!("{} Bit", format.bits))
                            .unwrap_or_else(|| endpoint.fixed_format.clone())
                    };
                    format_rows.push(
                        controls::settings_row(
                            Some(self.audio_icon("audio-card", "audio-card")),
                            "Sample Format",
                            "Wählen Sie nur dann eine andere Option, wenn das Gerät Probleme mit der besten Option hat.",
                            Some(
                                div()
                                    .text_size(px(14.))
                                    .text_color(MUTED)
                                    .child(format_value)
                                    .into_any_element(),
                            ),
                            Some(controls::muted(
                                "Das Sample-Format wird angezeigt, aber in dieser App noch nicht geschrieben.",
                            )),
                        )
                        .into_any_element(),
                    );
                }
                view = view.child(controls::card_group(Some("Format"), format_rows));
            }
        }
        if let Some(device) = &device {
            view = view.child(self.audio_policy_view(device, cx));
        }
        view
    }

    fn mixer_system_row(
        &self,
        direction: audio::Direction,
        endpoints: &[audio::EndpointInfo],
        default: Option<&audio::EndpointInfo>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let options: Vec<String> = endpoints
            .iter()
            .map(|endpoint| endpoint.description.clone())
            .collect();
        let current = default
            .and_then(|default| {
                endpoints
                    .iter()
                    .position(|endpoint| endpoint.name == default.name)
            })
            .unwrap_or(usize::MAX);
        let value = default
            .map(|endpoint| endpoint.description.clone())
            .unwrap_or_else(|| "Kein Standardgerät".to_owned());
        let actions = endpoints
            .iter()
            .map(|endpoint| {
                Some(AudioAction::SetDefault(
                    direction,
                    endpoint.name.clone(),
                ))
            })
            .collect();
        let title = match direction {
            audio::Direction::Output => "Output device",
            audio::Direction::Input => "Input device",
        };
        let choice = self.audio_choice(
            format!("mixer-system-{}", direction.kind()),
            title,
            value,
            options,
            current,
            !self.audio_state.defaults_known,
            actions,
            cx,
        );
        let icon = match (direction, default.map(|endpoint| endpoint.muted).unwrap_or(false)) {
            (audio::Direction::Output, true) => "audio-volume-muted",
            (audio::Direction::Output, false) => "audio-volume-high",
            (audio::Direction::Input, true) => "microphone-sensitivity-muted",
            (audio::Direction::Input, false) => "audio-input-microphone",
        };
        let content = default.map(|endpoint| {
            self.audio_volume_control(
                format!("mixer-system-volume-{}", direction.kind()),
                direction,
                endpoint.name.clone(),
                endpoint.volume,
                endpoint.muted,
                endpoint.intervals,
                false,
                None,
                cx,
            )
        });
        controls::settings_row(
            Some(self.audio_icon(icon, icon)),
            title,
            "",
            Some(choice),
            content,
        )
        .into_any_element()
    }

    fn mixer_app_row(
        &self,
        app: &audio::AppInfo,
        state: &audio::AudioState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut output_names: Vec<String> = std::iter::once(String::new())
            .chain(state.outputs.iter().map(|endpoint| endpoint.name.clone()))
            .collect();
        let mut output_options: Vec<String> = std::iter::once("Default".to_owned())
            .chain(state.outputs.iter().map(|endpoint| endpoint.description.clone()))
            .collect();
        // Ein bereits zugewiesener, derzeit nicht in der gefilterten Liste
        // sichtbarer Endpunkt bleibt als ehrlicher eigener Eintrag erhalten.
        if !app.output.is_empty() && !output_names.contains(&app.output) {
            output_names.push(app.output.clone());
            output_options.push(if app.output_description.is_empty() {
                app.output.clone()
            } else {
                app.output_description.clone()
            });
        }
        let output_current = output_names
            .iter()
            .position(|name| name == &app.output)
            .unwrap_or(0);
        let output_actions = output_names
            .iter()
            .map(|name| {
                Some(AudioAction::SetAppTarget(
                    app.key.clone(),
                    audio::Direction::Output,
                    name.clone(),
                ))
            })
            .collect();
        let output_value = if app.output.is_empty() {
            "Default".to_owned()
        } else if !app.output_description.is_empty() {
            app.output_description.clone()
        } else {
            output_options
                .get(output_current)
                .cloned()
                .unwrap_or_else(|| app.output.clone())
        };
        let output_choice = self.audio_choice(
            format!("mixer-app-output-{}", app.key),
            "Output device",
            output_value,
            output_options,
            output_current,
            false,
            output_actions,
            cx,
        );

        let mut input_names: Vec<String> = std::iter::once(String::new())
            .chain(state.inputs.iter().map(|endpoint| endpoint.name.clone()))
            .collect();
        let mut input_options: Vec<String> = std::iter::once("Default".to_owned())
            .chain(state.inputs.iter().map(|endpoint| endpoint.description.clone()))
            .collect();
        if !app.input.is_empty() && !input_names.contains(&app.input) {
            input_names.push(app.input.clone());
            input_options.push(if app.input_description.is_empty() {
                app.input.clone()
            } else {
                app.input_description.clone()
            });
        }
        let input_current = input_names
            .iter()
            .position(|name| name == &app.input)
            .unwrap_or(0);
        let input_actions = input_names
            .iter()
            .map(|name| {
                Some(AudioAction::SetAppTarget(
                    app.key.clone(),
                    audio::Direction::Input,
                    name.clone(),
                ))
            })
            .collect();
        let input_value = if app.input.is_empty() {
            "Default".to_owned()
        } else if !app.input_description.is_empty() {
            app.input_description.clone()
        } else {
            input_options
                .get(input_current)
                .cloned()
                .unwrap_or_else(|| app.input.clone())
        };
        let input_choice = self.audio_choice(
            format!("mixer-app-input-{}", app.key),
            "Input device",
            input_value,
            input_options,
            input_current,
            false,
            input_actions,
            cx,
        );

        let trailing = app.playing.then(|| {
            self.audio_volume_control(
                format!("mixer-app-volume-{}", app.key),
                audio::Direction::Output,
                app.name.clone(),
                app.volume,
                app.muted,
                audio::EVEN_GRID,
                false,
                Some(app.key.clone()),
                cx,
            )
        });
        let content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .when(app.playing, |content| {
                content.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(MUTED)
                                .child("Output device"),
                        )
                        .child(output_choice),
                )
            })
            .when(app.recording, |content| {
                content.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(MUTED)
                                .child("Input device"),
                        )
                        .child(input_choice),
                )
            });
        let description = match (app.playing, app.recording) {
            (true, true) => "Playing and recording",
            (false, true) => "Recording",
            _ => "",
        };
        controls::settings_row(
            Some(self.audio_icon(&app.icon, "applications-multimedia")),
            &app.name,
            description,
            trailing,
            Some(content.into_any_element()),
        )
        .into_any_element()
    }

    fn volume_mixer_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let state = self.audio_state.clone();
        let mut view = div().w_full().flex().flex_col().gap(px(12.));
        if let Some(feedback) = self.audio_feedback() {
            view = view.child(feedback);
        }
        if let Some(gate) = self.audio_gate() {
            return view.child(gate);
        }
        if let Some(hotplug) = self.audio_hotplug_view() {
            view = view.child(hotplug);
        }

        let default_output = state.default_output().cloned();
        let default_input = state.default_input().cloned();
        let mut system_rows = vec![self.mixer_system_row(
            audio::Direction::Output,
            &state.outputs,
            default_output.as_ref(),
            cx,
        )];
        if !state.inputs.is_empty() {
            system_rows.push(self.mixer_system_row(
                audio::Direction::Input,
                &state.inputs,
                default_input.as_ref(),
                cx,
            ));
        }
        view = view.child(controls::card_group(Some("System"), system_rows));

        let mut app_rows = Vec::new();
        if state.apps.is_empty() {
            app_rows.push(
                controls::settings_row(
                    Some(self.audio_icon("applications-multimedia", "audio-speakers")),
                    "No apps are playing or recording sound",
                    "Apps appear here while they use sound.",
                    None,
                    None,
                )
                .into_any_element(),
            );
        }
        for app in &state.apps {
            app_rows.push(self.mixer_app_row(app, &state, cx));
        }
        app_rows.push(self.audio_caption(
            "App-Namen und Symbole stammen direkt aus PipeWire; Monitor-, Ausgabeaufnahmen- und interne Filter-Streams werden ausgeblendet. Pegelmesser und die Desktop-Datei-Auflösung der alten App sind noch nicht verfügbar.",
        ));
        let has_targets = state
            .apps
            .iter()
            .any(|app| !app.output.is_empty() || !app.input.is_empty());
        let reset_view = cx.weak_entity();
        let reset = controls::button(
            "mixer-reset",
            "Reset",
            false,
            self.audio_busy || !has_targets,
            move |_, _, cx| {
                let _ = reset_view.update(cx, |this, cx| {
                    this.audio_action(AudioAction::ResetApps, cx);
                });
            },
        );
        app_rows.push(
            controls::settings_row(
                Some(self.audio_icon("edit-undo", "audio-speakers")),
                "Reset",
                "Every app uses the default output and input again",
                Some(reset),
                None,
            )
            .into_any_element(),
        );
        view.child(controls::card_group(Some("Apps"), app_rows))
    }

    fn power_profile_choice(&self, profiles: &[String], cx: &mut Context<Self>) -> AnyElement {
        let options: Vec<String> = profiles
            .iter()
            .map(|profile| power_profile_label(profile).to_owned())
            .collect();
        let current = profiles
            .iter()
            .position(|profile| profile == &self.info.power_profile)
            .unwrap_or(0);
        let value = options
            .get(current)
            .cloned()
            .unwrap_or_else(|| self.info.power_profile.clone());
        let open_view = cx.weak_entity();
        let on_open: controls::OpenHandler = Arc::new(move |open, _, cx| {
            let _ = open_view.update(cx, |this, cx| {
                this.open_choice = open.then_some("power-profile");
                cx.notify();
            });
        });
        let select_view = cx.weak_entity();
        let selected_profiles = profiles.to_vec();
        let on_select: controls::SelectHandler = Arc::new(move |index, _, cx| {
            let _ = select_view.update(cx, |this, cx| {
                this.open_choice = None;
                if let Some(profile) = selected_profiles.get(index) {
                    this.set_power_profile(profile, cx);
                }
                cx.notify();
            });
        });
        controls::choice(
            "power-profile",
            "Power-Modus",
            &value,
            &options,
            current,
            self.open_choice == Some("power-profile"),
            false,
            on_open,
            on_select,
        )
        .into_any_element()
    }

    fn power_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(gate) = self.prefs_gate() {
            rows.push(gate);
        } else {
            const MINUTES: [i32; 16] = [1, 2, 3, 5, 10, 15, 20, 25, 30, 45, 60, 120, 180, 240, 300, 0];
            let options: Vec<String> = MINUTES.iter().map(|minutes| minutes_label(*minutes)).collect();
            let (screen_off_value, screen_off_current) = match MINUTES
                .iter()
                .position(|minutes| *minutes == self.prefs.screen_off_minutes)
            {
                Some(index) => (options[index].clone(), index),
                None => (minutes_label(self.prefs.screen_off_minutes), 0),
            };
            let screen_off = self.pref_choice(
                "power-screen-off",
                "Bildschirm und Standby-Modus",
                &screen_off_value,
                &options,
                screen_off_current,
                |index| PrefsAction::ScreenOffMinutes(MINUTES[index]),
                cx,
            );
            let lock = self.pref_switch(
                "power-lock-on-idle",
                "Bildschirm sperren, wenn er sich ausschaltet",
                self.prefs.lock_on_idle,
                PrefsAction::LockOnIdle,
                cx,
            );
            rows.push(
                controls::settings_row(
                    Some(self.card_icon("@video-display", PageId::Power)),
                    "Bildschirm und Standby-Modus",
                    "Nach dieser langen Zeit ohne Verwendung der Maus oder der Tastatur schaltet sich der Bildschirm aus",
                    Some(screen_off),
                    None,
                )
                .into_any_element(),
            );
            rows.push(
                controls::settings_row(
                    Some(self.card_icon("@system-lock-screen", PageId::Power)),
                    "Bildschirm sperren, wenn er sich ausschaltet",
                    "Du benötigst dein Passwort, um wieder Zugang zu erhalten",
                    Some(lock),
                    None,
                )
                .into_any_element(),
            );
        }
        let profiles = self.info.power_profiles.clone();
        if profiles.len() > 1 {
            let choice = self.power_profile_choice(&profiles, cx);
            rows.push(
                controls::settings_row(
                    Some(self.card_icon("\u{e7e8}", PageId::Power)),
                    "Power-Modus",
                    "Optimieren Sie Ihr Gerät basierend auf Stromverbrauch und Leistung",
                    Some(choice),
                    None,
                )
                .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(controls::card_group(Some("Leistung"), rows))
    }

    fn notifications_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let view = div().flex().flex_col().gap(px(12.));
        if let Some(gate) = self.prefs_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        let dnd = self.pref_switch(
            "notifications-dnd",
            "Bitte nicht stören",
            self.prefs.do_not_disturb,
            PrefsAction::DoNotDisturb,
            cx,
        );
        view.child(controls::card_group(
            None,
            vec![
                controls::settings_row(
                    Some(self.card_icon("@preferences-desktop-notification", PageId::Notifications)),
                    "Benachrichtigungen",
                    "Hinweise von Apps und dem System, in der unteren rechten Ecke und im Benachrichtigungscenter (Super+N)",
                    None,
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@notifications-disabled", PageId::Notifications)),
                    "Bitte nicht stören",
                    "Benachrichtigungen erscheinen ohne eingeblendete Fenster direkt im Benachrichtigungscenter",
                    Some(dnd),
                    None,
                )
                .into_any_element(),
            ],
        ))
    }

    fn focus_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let view = div().flex().flex_col().gap(px(12.));
        if let Some(gate) = self.prefs_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        // Wie auf der Benachrichtigungen-Seite: derselbe gemeinsame DND-Schalter.
        let dnd = self.pref_switch(
            "focus-dnd",
            "Bitte nicht stören",
            self.prefs.do_not_disturb,
            PrefsAction::DoNotDisturb,
            cx,
        );
        view.child(controls::card_group(
            None,
            vec![
                controls::settings_row(
                    Some(self.card_icon("\u{e708}", PageId::Focus)),
                    "Bitte nicht stören",
                    "Benachrichtigungen während einer Fokus-Sitzung stummschalten",
                    Some(dnd),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("\u{ea8f}", PageId::Focus)),
                    "Benachrichtigungen",
                    "Hinweise von Apps und dem System",
                    Some(controls::chevron()),
                    None,
                )
                .id("focus-link-notifications")
                .on_click(cx.listener(|this, _, window, cx| this.navigate(PageId::Notifications, window, cx)))
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("\u{e7b5}", PageId::Focus)),
                    "Benachrichtigungen auf dem Sperrbildschirm",
                    "Auswählen, was im gesperrten Zustand angezeigt wird",
                    Some(controls::chevron()),
                    None,
                )
                .id("focus-link-lock-screen")
                .on_click(cx.listener(|this, _, window, cx| this.navigate(PageId::Notifications, window, cx)))
                .into_any_element(),
            ],
        ))
    }

    fn clipboard_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let view = div().flex().flex_col().gap(px(12.));
        if let Some(gate) = self.prefs_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        let history = self.pref_switch(
            "clipboard-history",
            "Zwischenablage-Verlauf",
            self.prefs.clipboard_history,
            PrefsAction::ClipboardHistory,
            cx,
        );
        let clear_view = cx.weak_entity();
        let clear = controls::button(
            "clipboard-clear",
            "Löschen",
            false,
            self.prefs_busy,
            move |_, _, cx| {
                let _ = clear_view.update(cx, |this, cx| this.clear_clipboard_action(cx));
            },
        );
        view.child(controls::card_group(
            None,
            vec![
                controls::settings_row(
                    Some(self.card_icon("@edit-paste", PageId::Clipboard)),
                    "Zwischenablage-Verlauf",
                    "Mehrere Elemente speichern und später einfügen. Mit Super+V anzeigen und einfügen",
                    Some(history),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@edit-clear-history", PageId::Clipboard)),
                    "Zwischenablage löschen",
                    "Alle Einträge außer angehefteten Elementen entfernen",
                    Some(clear),
                    None,
                )
                .into_any_element(),
            ],
        ))
        .child(controls::card_group(
            Some("Zugehörige Styles"),
            vec![controls::settings_row(
                Some(self.card_icon("@accessories-screenshot", PageId::Clipboard)),
                "Bildschirmaufnahme",
                "Super+Umschalt+S oder Druck: Rechteck, Fenster oder gesamten Bildschirm aufnehmen · Funktion noch nicht angebunden.",
                None,
                None,
            )
            .into_any_element()],
        ))
    }

    fn credential_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let view = div().flex().flex_col().gap(px(12.));
        if let Some(gate) = self.prefs_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        let gnome = self.pref_radio(
            "credential-gnome",
            self.prefs.secret_backend == SecretBackend::Gnome,
            PrefsAction::SecretBackend(SecretBackend::Gnome),
            cx,
        );
        let kwallet = self.pref_radio(
            "credential-kwallet",
            self.prefs.secret_backend == SecretBackend::Kwallet,
            PrefsAction::SecretBackend(SecretBackend::Kwallet),
            cx,
        );
        let status = if self.prefs.secret_backend_configured {
            format!(
                "Als Passwortspeicher ist {} in mica.conf eingetragen. Die Auswahl wird erst bei der nächsten Anmeldung wirksam.",
                match self.prefs.secret_backend {
                    SecretBackend::Gnome => "GNOME Keyring",
                    SecretBackend::Kwallet => "KWallet",
                }
            )
        } else {
            "In mica.conf ist noch kein Passwortspeicher eingetragen; verwendet wird der Standard (KWallet). Die Auswahl wird erst bei der nächsten Anmeldung wirksam.".to_owned()
        };
        view.child(controls::card_group(
            None,
            vec![
                controls::settings_row(
                    Some(self.card_icon("\u{e8d7}", PageId::CredentialSetup)),
                    "GNOME Keyring",
                    "Funktioniert mit Apps, die den Secret Service verwenden (z. B. Discord, Chrome, VS Code); Entsperrung mit dem Anmeldekennwort.",
                    Some(gnome),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("\u{e8d7}", PageId::CredentialSetup)),
                    "KWallet",
                    "KDE-Passwortspeicher; für Secret-Service-Apps wird gegebenenfalls ksecretd benötigt.",
                    Some(kwallet),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("\u{e946}", PageId::CredentialSetup)),
                    "Status",
                    &status,
                    None,
                    None,
                )
                .into_any_element(),
            ],
        ))
        .child(controls::muted(
            "Vorhandene Passwörter werden nicht zwischen den Speichern verschoben. Ob der gewählte Speicher installiert ist und läuft, kann die zweite App noch nicht prüfen.",
        ))
    }

    fn mouse_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().flex().flex_col().gap(px(12.));
        if let Some(gate) = self.prefs_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        let button_options = vec!["Links".to_owned(), "Rechts".to_owned()];
        let button_current = match self.prefs.mouse_primary_button {
            MouseButton::Left => 0,
            MouseButton::Right => 1,
        };
        let primary = self.pref_choice(
            "mouse-primary",
            "Primäre Maustaste",
            &button_options[button_current],
            &button_options,
            button_current,
            |index| {
                PrefsAction::MousePrimaryButton(if index == 1 { MouseButton::Right } else { MouseButton::Left })
            },
            cx,
        );
        let speed = self.pref_slider(
            "mouse-speed",
            1,
            20,
            1,
            self.prefs.mouse_speed,
            |value| value.to_string(),
            |prefs| prefs.mouse_speed,
            PrefsAction::MouseSpeed,
            cx,
        );
        let precision = self.pref_switch(
            "mouse-precision",
            "Zeigerbeschleunigung verbessern",
            self.prefs.mouse_precision,
            PrefsAction::MousePrecision,
            cx,
        );
        let scroll = self.pref_slider(
            "mouse-scroll",
            1,
            20,
            1,
            self.prefs.mouse_scroll_lines,
            |value| value.to_string(),
            |prefs| prefs.mouse_scroll_lines,
            PrefsAction::MouseScrollLines,
            cx,
        );
        view = view
            .child(controls::card_group(
                None,
                vec![
                    controls::settings_row(
                        Some(self.card_icon("@input-mouse", PageId::Mouse)),
                        "Primäre Maustaste",
                        "",
                        Some(primary),
                        None,
                    )
                    .into_any_element(),
                    controls::settings_row(
                        Some(self.card_icon("@transform-move", PageId::Mouse)),
                        "Zeigergeschwindigkeit",
                        "",
                        Some(speed),
                        None,
                    )
                    .into_any_element(),
                    controls::settings_row(
                        Some(self.card_icon("@edit-select", PageId::Mouse)),
                        "Zeigerbeschleunigung verbessern",
                        "Der Zeiger bewegt sich bei schnelleren Mausbewegungen weiter",
                        Some(precision),
                        None,
                    )
                    .into_any_element(),
                ],
            ))
            .child(controls::card_group(
                Some("Scrollen"),
                vec![controls::settings_row(
                    Some(self.card_icon("@input-mouse", PageId::Mouse)),
                    "Zeilen pro Mausrad-Rastung",
                    "Für jede Rastung des Mausrads",
                    Some(scroll),
                    None,
                )
                .into_any_element()],
            ));
        let mut related = Vec::new();
        // Wie in der alten App nur sichtbar, wenn ein Touchpad vorhanden ist.
        if self.info.has_touchpad {
            related.push(
                controls::settings_row(
                    Some(self.card_icon("@input-touchpad", PageId::Touchpad)),
                    "Touchpad",
                    "Tippen, Gesten, Scrollen",
                    Some(controls::chevron()),
                    None,
                )
                .id("mouse-related-touchpad")
                .on_click(cx.listener(|this, _, window, cx| this.navigate(PageId::Touchpad, window, cx)))
                .into_any_element(),
            );
        }
        related.push(
            controls::settings_row(
                Some(self.card_icon("@preferences-desktop-accessibility", PageId::Accessibility)),
                "Barrierefreiheit",
                "Lupe, Farbfilter und einrastende Tasten",
                Some(controls::chevron()),
                None,
            )
            .id("mouse-related-accessibility")
            .on_click(cx.listener(|this, _, window, cx| this.navigate(PageId::Accessibility, window, cx)))
            .into_any_element(),
        );
        view.child(controls::card_group(Some("Zugehörige Styles"), related))
    }

    fn touchpad_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().flex().flex_col().gap(px(12.));
        if let Some(gate) = self.prefs_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        if !self.info.has_touchpad {
            view = view.child(controls::card_group(
                None,
                vec![controls::settings_row(
                    Some(self.card_icon("@input-touchpad", PageId::Touchpad)),
                    "Kein Touchpad",
                    "Diese Einstellungen gelten, sobald ein Touchpad vorhanden ist, zum Beispiel an einem Laptop.",
                    None,
                    None,
                )
                .into_any_element()],
            ));
        }
        let enabled = self.pref_switch(
            "touchpad-enabled",
            "Touchpad",
            self.prefs.touchpad,
            PrefsAction::Touchpad,
            cx,
        );
        let with_mouse = self.pref_switch(
            "touchpad-with-mouse",
            "Touchpad bei verbundener Maus aktiviert lassen",
            self.prefs.touchpad_with_mouse,
            PrefsAction::TouchpadWithMouse,
            cx,
        );
        let speed = self.pref_slider(
            "touchpad-speed",
            1,
            20,
            1,
            self.prefs.touchpad_speed,
            |value| value.to_string(),
            |prefs| prefs.touchpad_speed,
            PrefsAction::TouchpadSpeed,
            cx,
        );
        view = view.child(controls::card_group(
            None,
            vec![
                controls::settings_row(
                    Some(self.card_icon("@input-touchpad", PageId::Touchpad)),
                    "Touchpad",
                    "",
                    Some(enabled),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@input-mouse", PageId::Touchpad)),
                    "Touchpad bei verbundener Maus aktiviert lassen",
                    "",
                    Some(with_mouse),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@transform-move", PageId::Touchpad)),
                    "Zeigergeschwindigkeit",
                    "",
                    Some(speed),
                    None,
                )
                .into_any_element(),
            ],
        ));
        let tap = self.pref_switch(
            "touchpad-tap",
            "Mit einem Finger tippen für Linksklick",
            self.prefs.touchpad_tap,
            PrefsAction::TouchpadTap,
            cx,
        );
        let scroll_options = vec!["Inhalt geht nach oben".to_owned(), "Inhalt geht nach unten".to_owned()];
        let scroll_current = if self.prefs.touchpad_natural_scroll { 0 } else { 1 };
        let scroll = self.pref_choice(
            "touchpad-scroll",
            "Scrollrichtung",
            &scroll_options[scroll_current],
            &scroll_options,
            scroll_current,
            |index| PrefsAction::TouchpadNaturalScroll(index == 0),
            cx,
        );
        view = view.child(controls::card_group(
            Some("Tippen und Scrollen"),
            vec![
                controls::settings_row(
                    Some(self.card_icon("@input-touchpad", PageId::Touchpad)),
                    "Mit einem Finger tippen für Linksklick",
                    "Zwei Finger für Rechtsklick, Tippen und Ziehen zum Verschieben",
                    Some(tap),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@transform-move-vertical", PageId::Touchpad)),
                    "Scrollrichtung",
                    "Mit zwei Fingern: nach unten bewegen",
                    Some(scroll),
                    None,
                )
                .into_any_element(),
            ],
        ));
        const GESTURES: [TouchpadGesture; 3] =
            [TouchpadGesture::App, TouchpadGesture::Desktop, TouchpadGesture::No];
        let gesture_options = vec![
            "Apps wechseln und Desktop zeigen".to_owned(),
            "Desktops wechseln und Desktop zeigen".to_owned(),
            "Nichts".to_owned(),
        ];
        let three_current = GESTURES
            .iter()
            .position(|gesture| *gesture == self.prefs.touchpad_three_fingers)
            .unwrap_or(0);
        let three = self.pref_choice(
            "touchpad-three",
            "Drei-Finger-Gesten",
            &gesture_options[three_current],
            &gesture_options,
            three_current,
            |index| PrefsAction::TouchpadThreeFingers(GESTURES[index]),
            cx,
        );
        let four_current = GESTURES
            .iter()
            .position(|gesture| *gesture == self.prefs.touchpad_four_fingers)
            .unwrap_or(0);
        let four = self.pref_choice(
            "touchpad-four",
            "Vier-Finger-Gesten",
            &gesture_options[four_current],
            &gesture_options,
            four_current,
            |index| PrefsAction::TouchpadFourFingers(GESTURES[index]),
            cx,
        );
        view.child(controls::card_group(
            Some("Gesten"),
            vec![
                controls::settings_row(
                    Some(self.card_icon("@gesture", PageId::Touchpad)),
                    "Drei-Finger-Gesten",
                    "Nach oben: Taskansicht; nach unten: Desktop; zur Seite:",
                    Some(three),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@gesture", PageId::Touchpad)),
                    "Vier-Finger-Gesten",
                    "Nach oben: Taskansicht; nach unten: Desktop; zur Seite:",
                    Some(four),
                    None,
                )
                .into_any_element(),
            ],
        ))
    }

    fn accessibility_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().flex().flex_col().gap(px(12.));
        if let Some(gate) = self.prefs_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        let effects = self.pref_switch(
            "a11y-effects",
            "Animationseffekte",
            self.prefs.animation_effects,
            PrefsAction::AnimationEffects,
            cx,
        );
        let duration = self.pref_slider(
            "a11y-duration",
            50,
            300,
            25,
            self.prefs.animation_duration,
            |value| {
                if value == 100 {
                    format!("{value} % (empfohlen)")
                } else {
                    format!("{value} %")
                }
            },
            |prefs| prefs.animation_duration,
            PrefsAction::AnimationDuration,
            cx,
        );
        view = view.child(controls::card_group(
            Some("Visuelle Effekte"),
            vec![
                controls::settings_row(
                    Some(self.card_icon("@preferences-desktop-effects", PageId::Accessibility)),
                    "Animationseffekte",
                    "Fenster und Panels bewegen sich beim Öffnen, Schließen und Wechseln. Aus blendet sie nur kurz ein",
                    Some(effects),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@chronometer", PageId::Accessibility)),
                    "Animationsdauer",
                    "Dauer im Verhältnis zu den Mica-Vorgaben (empfohlen: 100 %)",
                    Some(duration),
                    None,
                )
                .into_any_element(),
            ],
        ));
        let magnifier = self.pref_switch(
            "a11y-magnifier",
            "Lupe",
            self.prefs.magnifier,
            PrefsAction::Magnifier,
            cx,
        );
        const STEPS: [i32; 6] = [25, 50, 100, 150, 200, 400];
        let step_options: Vec<String> = STEPS.iter().map(|step| format!("{step} %")).collect();
        let (step_value, step_current) = match STEPS
            .iter()
            .position(|step| *step == self.prefs.magnifier_step)
        {
            Some(index) => (step_options[index].clone(), index),
            None => (format!("{} %", self.prefs.magnifier_step), 0),
        };
        let step = self.pref_choice(
            "a11y-magnifier-step",
            "Zoomschritt",
            &step_value,
            &step_options,
            step_current,
            |index| PrefsAction::MagnifierStep(STEPS[index]),
            cx,
        );
        let filters = self.pref_switch(
            "a11y-color-filters",
            "Farbfilter",
            self.prefs.color_filter_enabled,
            PrefsAction::ColorFilter,
            cx,
        );
        const KINDS: [ColorFilterKind; 4] = [
            ColorFilterKind::Grayscale,
            ColorFilterKind::Deuteranopia,
            ColorFilterKind::Protanopia,
            ColorFilterKind::Tritanopia,
        ];
        let kind_options = vec![
            "Graustufen".to_owned(),
            "Rot-Grün (Grünschwach, Deuteranopie)".to_owned(),
            "Rot-Grün (Rotschwach, Protanopie)".to_owned(),
            "Blau-Gelb (Tritanopie)".to_owned(),
        ];
        let kind_current = KINDS
            .iter()
            .position(|kind| *kind == self.prefs.color_filter_kind)
            .unwrap_or(0);
        let kind = self.pref_choice(
            "a11y-color-filter-kind",
            "Filter",
            &kind_options[kind_current],
            &kind_options,
            kind_current,
            |index| PrefsAction::ColorFilterKind(KINDS[index]),
            cx,
        );
        let shortcut = self.pref_switch(
            "a11y-color-filter-shortcut",
            "Tastenkombination für Farbfilter",
            self.prefs.color_filter_shortcut,
            PrefsAction::ColorFilterShortcut,
            cx,
        );
        view = view.child(controls::card_group(
            Some("Sehen"),
            vec![
                controls::settings_row(
                    Some(self.card_icon("@zoom-in", PageId::Accessibility)),
                    "Lupe",
                    "Super+Plus öffnet die Lupe und vergrößert, Super+Minus verkleinert, Super+Esc schließt sie",
                    Some(magnifier),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@zoom-in", PageId::Accessibility)),
                    "Zoomschritt",
                    "Um wie viel Super+Plus bei jedem Druck vergrößert",
                    Some(step),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@preferences-desktop-color", PageId::Accessibility)),
                    "Farbfilter",
                    "Um Fotos und Farben besser zu sehen oder Farben bei Farbenblindheit zu unterscheiden",
                    Some(filters),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@color-management", PageId::Accessibility)),
                    "Filter",
                    "",
                    Some(kind),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@input-keyboard", PageId::Accessibility)),
                    "Tastenkombination für Farbfilter",
                    "Super+Strg+C schaltet sie ein und aus",
                    Some(shortcut),
                    None,
                )
                .into_any_element(),
            ],
        ));
        let sticky = self.pref_switch(
            "a11y-sticky-keys",
            "Einrastende Tasten",
            self.prefs.sticky_keys,
            PrefsAction::StickyKeys,
            cx,
        );
        view.child(controls::card_group(
            Some("Interaktion"),
            vec![controls::settings_row(
                Some(self.card_icon("@input-keyboard", PageId::Accessibility)),
                "Einrastende Tasten",
                "Umschalt, Strg, Alt und Super nacheinander drücken: Tastenkombinationen werden eine Taste nach der anderen eingegeben. Zweimal gedrückt bleiben sie einrasten",
                Some(sticky),
                None,
            )
            .into_any_element()],
        ))
    }

    fn taskbar_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().flex().flex_col().gap(px(12.));
        if let Some(gate) = self.prefs_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        view = view.child(self.personalization_preview());
        let task_view = self.pref_switch(
            "taskbar-task-view",
            "Taskansicht",
            self.prefs.task_view,
            PrefsAction::TaskView,
            cx,
        );
        view = view.child(controls::card_group(
            Some("Taskleistenelemente"),
            vec![controls::settings_row(
                Some(self.card_icon("@view-grid", PageId::Taskbar)),
                "Taskansicht",
                "Geöffnete Fenster und virtuelle Desktops anzeigen (auch mit Super+Tab)",
                Some(task_view),
                None,
            )
            .into_any_element()],
        ));
        let alignment_options = vec!["Zentriert".to_owned(), "Links".to_owned()];
        let alignment_current = match self.prefs.taskbar_alignment {
            TaskbarAlignment::Center => 0,
            TaskbarAlignment::Left => 1,
        };
        let alignment = self.pref_choice(
            "taskbar-alignment",
            "Ausrichtung der Taskleiste",
            &alignment_options[alignment_current],
            &alignment_options,
            alignment_current,
            |index| {
                PrefsAction::TaskbarAlignment(if index == 1 {
                    TaskbarAlignment::Left
                } else {
                    TaskbarAlignment::Center
                })
            },
            cx,
        );
        let all_screens = self.pref_switch(
            "taskbar-all-screens",
            "Taskleiste auf allen Bildschirmen anzeigen",
            self.prefs.taskbar_all_screens,
            PrefsAction::TaskbarAllScreens,
            cx,
        );
        let corner = self.pref_switch(
            "taskbar-desktop-corner",
            "Desktop über Taskleistenecke anzeigen",
            self.prefs.show_desktop_corner,
            PrefsAction::ShowDesktopCorner,
            cx,
        );
        let end_task = self.pref_switch(
            "taskbar-end-task",
            "Task beenden",
            self.prefs.end_task,
            PrefsAction::EndTask,
            cx,
        );
        view.child(controls::card_group(
            Some("Taskleistenverhalten"),
            vec![
                controls::settings_row(
                    Some(self.card_icon("@format-justify-center", PageId::Taskbar)),
                    "Ausrichtung der Taskleiste",
                    "",
                    Some(alignment),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@video-display", PageId::Taskbar)),
                    "Taskleiste auf allen Bildschirmen anzeigen",
                    "Bei mehreren Monitoren: Start, Apps und Uhr auf jedem; Benachrichtigungsbereich auf dem Hauptmonitor",
                    Some(all_screens),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@user-desktop", PageId::Taskbar)),
                    "Desktop über Taskleistenecke anzeigen",
                    "Auf die äußere Kante einer Taskleiste klicken, um Fenster zu minimieren oder wiederherzustellen (auch mit Super+D)",
                    Some(corner),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@process-stop", PageId::Taskbar)),
                    "Task beenden",
                    "Im Menü der Taskleistenschaltflächen eine nicht reagierende App sofort schließen",
                    Some(end_task),
                    None,
                )
                .into_any_element(),
            ],
        ))
    }

    fn datetime_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let state = self.datetime_state.clone();
        let (clock, date) = german_datetime_text(
            self.datetime_now_unix,
            self.datetime_utc_offset,
        );
        let mut view = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .w_full()
                    .h(px(88.))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(40.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(TEXT)
                                    .child(clock),
                            )
                            .child(div().text_size(px(14.)).text_color(MUTED).child(date)),
                    ),
            );
        if !self.datetime_loaded {
            return view.child(
                div()
                    .text_size(px(13.))
                    .text_color(MUTED)
                    .child("Wird geladen …"),
            );
        }
        if let Some(error) = &self.datetime_error {
            view = view.child(
                div()
                    .w_full()
                    .text_size(px(12.))
                    .text_color(ERROR_TEXT)
                    .whitespace_normal()
                    .child(format!("Das hat nicht geklappt: {error}")),
            );
        }
        if !state.errors.is_empty() {
            view = view.child(
                div()
                    .w_full()
                    .text_size(px(12.))
                    .text_color(ERROR_TEXT)
                    .whitespace_normal()
                    .child(state.errors.join("\n")),
            );
        }

        let ntp_description = if state.can_ntp {
            datetime::labels::SYNC_CLOCK_WITH_TIME_SERVER.to_owned()
        } else if state.errors.is_empty() {
            datetime::labels::NO_TIME_SYNC_SERVICE.to_owned()
        } else {
            "Der NTP-Status konnte nicht vollständig gelesen werden.".to_owned()
        };
        let ntp_view = cx.weak_entity();
        let ntp_switch = controls::labeled_switch(
            "datetime-ntp",
            datetime::labels::SET_TIME_AUTOMATICALLY,
            state.ntp,
            self.datetime_busy || !state.can_ntp,
            move |on, _, cx| {
                let _ = ntp_view.update(cx, |this, cx| {
                    this.datetime_action(DateTimeAction::SetNtp(on), cx);
                });
            },
        );

        let options: Vec<String> = state
            .timezones
            .iter()
            .map(|zone| zone.label.clone())
            .collect();
        let zones: Vec<String> = state
            .timezones
            .iter()
            .map(|zone| zone.name.clone())
            .collect();
        let current = state
            .timezones
            .iter()
            .position(|zone| zone.name == state.timezone)
            .unwrap_or(usize::MAX);
        let timezone_value = if state.timezone.is_empty() {
            "Unbekannt".to_owned()
        } else {
            state.timezone_label()
        };
        let open_view = cx.weak_entity();
        let on_open: controls::OpenHandler = Arc::new(move |open, _, cx| {
            let _ = open_view.update(cx, |this, cx| {
                this.open_choice = open.then_some("datetime-timezone");
                cx.notify();
            });
        });
        let select_view = cx.weak_entity();
        let on_select: controls::SelectHandler = Arc::new(move |index, _, cx| {
            let _ = select_view.update(cx, |this, cx| {
                this.open_choice = None;
                if let Some(zone) = zones.get(index) {
                    this.datetime_action(DateTimeAction::SetTimezone(zone.clone()), cx);
                }
                cx.notify();
            });
        });
        let timezone_choice = controls::choice(
            "datetime-timezone",
            datetime::labels::TIME_ZONE,
            &timezone_value,
            &options,
            current,
            self.open_choice == Some("datetime-timezone"),
            self.datetime_busy || options.is_empty(),
            on_open,
            on_select,
        )
        .w(px(320.))
        .into_any_element();

        view = view.child(controls::card_group(
            None,
            vec![
                controls::settings_row(
                    Some(self.card_icon("@chronometer", PageId::DateTime)),
                    datetime::labels::SET_TIME_AUTOMATICALLY,
                    &ntp_description,
                    Some(ntp_switch),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@preferences-system-time", PageId::DateTime)),
                    datetime::labels::TIME_ZONE,
                    "",
                    Some(timezone_choice),
                    None,
                )
                .into_any_element(),
            ],
        ));
        // Wie in der alten QML vorhanden, aber ohne nicht implementierten
        // System.trigger: die Einschränkung steht neutral in der Beschreibung.
        view.child(controls::card_group(
            Some(datetime::labels::RELATED_SETTINGS),
            vec![controls::settings_row(
                Some(self.card_icon("@preferences-system-time", PageId::DateTime)),
                datetime::labels::ADDITIONAL_CLOCK_SETTINGS,
                "Datum und Uhrzeit manuell einstellen, Hardware-Uhr · In dieser App nicht verfügbar.",
                None,
                None,
            )
            .into_any_element()],
        ))
    }

    fn time_language_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let view = div().flex().flex_col().gap(px(12.));
        if let Some(gate) = self.prefs_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        const LANGUAGES: [Language; 6] = [
            Language::System,
            Language::German,
            Language::English,
            Language::Spanish,
            Language::French,
            Language::Italian,
        ];
        // Sprachnamen bleiben in ihrer eigenen Sprache, wie in der alten App.
        let options = vec![
            "Wie das System".to_owned(),
            "Deutsch".to_owned(),
            "English".to_owned(),
            "Español".to_owned(),
            "Français".to_owned(),
            "Italiano".to_owned(),
        ];
        let current = LANGUAGES
            .iter()
            .position(|language| *language == self.prefs.language)
            .unwrap_or(0);
        let language = self.pref_choice(
            "time-language",
            "Mica-Sprache",
            &options[current],
            &options,
            current,
            |index| PrefsAction::Language(LANGUAGES[index]),
            cx,
        );
        view.child(controls::card_group(
            None,
            vec![controls::settings_row(
                Some(self.card_icon("@preferences-desktop-locale", PageId::TimeLanguage)),
                "Mica-Sprache",
                "Die Sprache der Mica-Menüs, Fenster und Einstellungen",
                Some(language),
                None,
            )
            .into_any_element()],
        ))
    }

    fn keyboard_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().flex().flex_col().gap(px(12.));
        if let Some(gate) = self.prefs_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        let layouts_title = if self.prefs.keyboard_layouts.is_empty() {
            "Die des Systems".to_owned()
        } else {
            "Installierte Layouts".to_owned()
        };
        let layouts_description = if self.prefs.keyboard_layouts.is_empty() {
            "Vom System gewählt (localectl oder KDE)".to_owned()
        } else if self.prefs.keyboard_layouts.len() > 1 {
            format!(
                "{} · Super+Leertaste zum Wechseln",
                self.prefs
                    .keyboard_layouts
                    .iter()
                    .map(|layout| layout.layout.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        } else {
            self.prefs
                .keyboard_layouts
                .first()
                .map(|layout| layout.layout.clone())
                .unwrap_or_default()
        };
        view = view.child(controls::card_group(
            Some("Tastaturbelegung"),
            vec![controls::settings_row(
                Some(self.card_icon("@input-keyboard", PageId::Keyboard)),
                &layouts_title,
                &layouts_description,
                Some(controls::chevron()),
                None,
            )
            .id("keyboard-link-layouts")
            .on_click(cx.listener(|this, _, window, cx| this.navigate(PageId::KeyboardLayouts, window, cx)))
            .into_any_element()],
        ));
        view.child(self.key_repeat_group("kbd", cx))
    }

    /// Wiederholungsverzögerung, Wiederholrate und Testfeld (alte App:
    /// "Key repeat"-Gruppe auf den Tastatur-Seiten).
    fn key_repeat_group(&self, id_prefix: &'static str, cx: &mut Context<Self>) -> gpui::Div {
        let delay_id: &'static str = match id_prefix {
            "typing" => "typing-delay",
            _ => "kbd-delay",
        };
        let rate_id: &'static str = match id_prefix {
            "typing" => "typing-rate",
            _ => "kbd-rate",
        };
        let delay = self.pref_slider(
            delay_id,
            150,
            1000,
            50,
            self.prefs.repeat_delay,
            |value| format!("{value} ms"),
            |prefs| prefs.repeat_delay,
            PrefsAction::RepeatDelay,
            cx,
        );
        let rate = self.pref_slider(
            rate_id,
            5,
            60,
            1,
            self.prefs.repeat_rate,
            |value| format!("{value} Zeichen/s"),
            |prefs| prefs.repeat_rate,
            PrefsAction::RepeatRate,
            cx,
        );
        controls::card_group(
            Some("Tastenwiederholung"),
            vec![
                controls::settings_row(
                    Some(self.card_icon("@chronometer", PageId::Keyboard)),
                    "Wiederholungsverzögerung",
                    "Dauer, bis eine gehaltene Taste wiederholt wird",
                    Some(delay),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@chronometer", PageId::Keyboard)),
                    "Wiederholrate",
                    "Zeichen pro Sekunde bei gehaltener Taste",
                    Some(rate),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@edit-entry", PageId::Keyboard)),
                    "Test",
                    "Tastenwiederholung in diesem Feld prüfen",
                    Some(self.text_field(&self.typing_test, Some(260.))),
                    None,
                )
                .into_any_element(),
            ],
        )
    }

    fn keyboard_layouts_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().flex().flex_col().gap(px(12.));
        if let Some(gate) = self.prefs_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        let mut rows: Vec<AnyElement> = Vec::new();
        if self.prefs.keyboard_layouts.is_empty() {
            rows.push(
                controls::settings_row(
                    Some(self.card_icon("@input-keyboard", PageId::KeyboardLayouts)),
                    "Die des Systems",
                    "Vom System gewählt (localectl oder KDE)",
                    None,
                    None,
                )
                .into_any_element(),
            );
        }
        for (index, layout) in self.prefs.keyboard_layouts.iter().enumerate() {
            let description = match (index == 0, layout.variant.is_empty()) {
                (true, true) => "Standard".to_owned(),
                (true, false) => format!("Standard · Variante {}", layout.variant),
                (false, true) => String::new(),
                (false, false) => format!("Variante {}", layout.variant),
            };
            let mut trailing = div().flex().gap(px(4.));
            if index > 0 {
                let mut moved = self.prefs.keyboard_layouts.clone();
                moved.swap(index - 1, index);
                trailing = trailing.child(self.pref_button(
                    ("layout-up", index),
                    "Nach oben",
                    false,
                    false,
                    "keyboard-layouts",
                    PrefsAction::KeyboardLayouts(moved),
                    cx,
                ));
            }
            let mut removed = self.prefs.keyboard_layouts.clone();
            removed.remove(index);
            trailing = trailing.child(self.pref_button(
                ("layout-remove", index),
                "Entfernen",
                false,
                false,
                "keyboard-layouts",
                PrefsAction::KeyboardLayouts(removed),
                cx,
            ));
            rows.push(
                controls::settings_row(
                    Some(self.card_icon("@input-keyboard", PageId::KeyboardLayouts)),
                    &layout.layout,
                    &description,
                    Some(trailing.into_any_element()),
                    None,
                )
                .into_any_element(),
            );
        }
        view = view.child(controls::card_group(Some("Installierte Layouts"), rows));
        let layout_text = self.layout_input.read(cx).text().trim().to_owned();
        let add_disabled = layout_text.is_empty() || self.prefs.keyboard_layouts.len() >= 4;
        let add_view = cx.weak_entity();
        let add = controls::button(
            "layout-add",
            "Hinzufügen",
            true,
            add_disabled || self.prefs_busy || !self.prefs_loaded,
            move |_, _, cx| {
                let _ = add_view.update(cx, |this, cx| {
                    let layout_text = this.layout_input.read(cx).text().trim().to_owned();
                    if layout_text.is_empty() {
                        return;
                    }
                    let variant_text = this.layout_variant_input.read(cx).text().trim().to_owned();
                    let mut added = this.prefs.keyboard_layouts.clone();
                    added.push(preferences::KeyboardLayout::new(layout_text, variant_text));
                    // Wie das Schließen des Dialogs in der alten App.
                    this.layout_input.update(cx, |input, cx| input.set_text("", cx));
                    this.layout_variant_input.update(cx, |input, cx| input.set_text("", cx));
                    this.prefs_action("keyboard-layouts", PrefsAction::KeyboardLayouts(added), cx);
                });
            },
        );
        view = view
            .child(controls::card_group(
                Some("Tastatur hinzufügen"),
                vec![controls::settings_row(
                    Some(self.card_icon("@list-add", PageId::KeyboardLayouts)),
                    "Layout und Variante",
                    "XKB-Name des Layouts, zum Beispiel de, us oder it",
                    Some(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(self.text_field(&self.layout_input, Some(160.)))
                            .child(self.text_field(&self.layout_variant_input, Some(160.)))
                            .child(add)
                            .into_any_element(),
                    ),
                    None,
                )
                .into_any_element()],
            ))
            .child(controls::muted(
                "Die Vorschau und die Suche im Layout-Katalog der alten App sind noch nicht angebunden; Layouts werden hier als XKB-Name eingegeben. Maximal vier Layouts.",
            ));
        view
    }

    fn keyboard_typing_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let view = div().flex().flex_col().gap(px(12.));
        if let Some(gate) = self.prefs_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        view.child(self.key_repeat_group("typing", cx))
    }

    fn night_light_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let view = div().flex().flex_col().gap(px(12.));
        if let Some(gate) = self.prefs_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        let toggle = self.pref_button(
            "night-light-toggle",
            if self.prefs.night_light {
                "Jetzt ausschalten"
            } else {
                "Jetzt einschalten"
            },
            false,
            false,
            "night-light",
            PrefsAction::NightLight(!self.prefs.night_light),
            cx,
        );
        let temperature = self.pref_slider(
            "night-temp",
            preferences::NIGHT_TEMPERATURE_MIN,
            preferences::NIGHT_TEMPERATURE_MAX,
            100,
            self.prefs.night_temperature,
            |value| format!("{value} K"),
            |prefs| prefs.night_temperature,
            PrefsAction::NightTemperature,
            cx,
        );
        let nvidia_fix = self.pref_switch(
            "night-light-nvidia-fix",
            "Experimenteller NVIDIA-Fix",
            self.prefs.night_nvidia_fix,
            PrefsAction::NightNvidiaFix,
            cx,
        );
        let schedule_on = self.prefs.night_schedule != NightSchedule::No;
        let sunset_known = !self.prefs.sunset.is_empty();
        let schedule = self.pref_switch(
            "night-light-schedule",
            "Nachtlicht planen",
            schedule_on,
            move |on| {
                PrefsAction::NightSchedule(if on {
                    // Wie in der alten App: Sonnenuntergang, wenn die
                    // Sonnenzeiten bekannt sind, sonst feste Stunden.
                    if sunset_known { NightSchedule::Sunset } else { NightSchedule::Hours }
                } else {
                    NightSchedule::No
                })
            },
            cx,
        );
        let mut schedule_content = div().flex().flex_col().gap(px(4.)).pl(px(36.));
        if schedule_on {
            let sunset_label = if self.prefs.sunset.is_empty() {
                "Sonnenuntergang bis Sonnenaufgang".to_owned()
            } else {
                format!(
                    "Sonnenuntergang bis Sonnenaufgang ({} – {})",
                    self.prefs.sunset, self.prefs.sunrise
                )
            };
            let sunset_view = cx.weak_entity();
            let sunset_disabled = self.prefs.sunset.is_empty() || self.prefs_busy;
            schedule_content = schedule_content.child(controls::radio_row(
                "night-schedule-sunset",
                &sunset_label,
                self.prefs.night_schedule == NightSchedule::Sunset,
                sunset_disabled,
                move |_, cx| {
                    let _ = sunset_view.update(cx, |this, cx| {
                        this.prefs_action(
                            "night-light-schedule",
                            PrefsAction::NightSchedule(NightSchedule::Sunset),
                            cx,
                        );
                    });
                },
            ));
            let hours_view = cx.weak_entity();
            schedule_content = schedule_content.child(controls::radio_row(
                "night-schedule-hours",
                "Feste Stunden",
                self.prefs.night_schedule == NightSchedule::Hours,
                self.prefs_busy,
                move |_, cx| {
                    let _ = hours_view.update(cx, |this, cx| {
                        this.prefs_action(
                            "night-light-schedule",
                            PrefsAction::NightSchedule(NightSchedule::Hours),
                            cx,
                        );
                    });
                },
            ));
            if self.prefs.night_schedule == NightSchedule::Hours {
                // Zeiten im Viertelstunden-Raster wie in der alten App.
                let times: Vec<String> = (0..96)
                    .map(|index| {
                        format!("{:02}:{:02}", index / 4, (index % 4) * 15)
                    })
                    .collect();
                let from_action_times = times.clone();
                let to_action_times = times.clone();
                // Steht die geladene Zeit nicht im Raster, wird sie ehrlich angezeigt.
                let (from_value, from_current) = match times
                    .iter()
                    .position(|time| *time == self.prefs.night_from)
                {
                    Some(index) => (times[index].clone(), index),
                    None => (self.prefs.night_from.clone(), 0),
                };
                let (to_value, to_current) = match times
                    .iter()
                    .position(|time| *time == self.prefs.night_to)
                {
                    Some(index) => (times[index].clone(), index),
                    None => (self.prefs.night_to.clone(), 0),
                };
                let from = self.pref_choice(
                    "night-from",
                    "Einschalten",
                    &from_value,
                    &times,
                    from_current,
                    move |index| PrefsAction::NightFrom(from_action_times[index].clone()),
                    cx,
                );
                let to = self.pref_choice(
                    "night-to",
                    "Ausschalten",
                    &to_value,
                    &times,
                    to_current,
                    move |index| PrefsAction::NightTo(to_action_times[index].clone()),
                    cx,
                );
                schedule_content = schedule_content.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .pl(px(30.))
                        .child(div().text_size(px(14.)).text_color(TEXT).child("Einschalten"))
                        .child(from)
                        .child(div().text_size(px(14.)).text_color(TEXT).child("Ausschalten"))
                        .child(to),
                );
            }
        }
        view.child(controls::card_group(
            None,
            vec![
                controls::settings_row(
                    Some(self.card_icon("@redshift-status-on", PageId::NightLight)),
                    "Nachtlicht",
                    "Wärmere Farben am Abend, um die Augen zu schonen und das Einschlafen zu erleichtern",
                    Some(toggle),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@color-management", PageId::NightLight)),
                    "Farbtemperatur",
                    "Niedriger ist wärmer; 6500 K ist das normale Weiß des Bildschirms",
                    Some(temperature),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@applications-graphics", PageId::NightLight)),
                    "Experimenteller NVIDIA-Fix",
                    "Vulkan statt der Gamma-LUT des Monitors verwenden, wenn das Nachtlicht fehlerhafte Farben verursacht. Kann Direct Scanout deaktivieren.",
                    Some(nvidia_fix),
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("@chronometer", PageId::NightLight)),
                    "Nachtlicht planen",
                    "",
                    Some(schedule),
                    Some(schedule_content.into_any_element()),
                )
                .into_any_element(),
            ],
        ))
    }

    fn bluetooth_button(
        &self,
        id: impl Into<ElementId>,
        label: &str,
        primary: bool,
        disabled: bool,
        action: BluetoothAction,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.weak_entity();
        controls::button(id, label, primary, disabled, move |_, _, cx| {
            let _ = view.update(cx, |this, cx| this.bluetooth_action(action.clone(), cx));
        })
    }

    fn bluetooth_device_row(
        &self,
        device: &bluetooth::DeviceInfo,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (label, action) = if device.cancellable() {
            ("Abbrechen", BluetoothAction::Cancel(device.path.clone()))
        } else if device.paired && device.connected {
            ("Trennen", BluetoothAction::Disconnect(device.path.clone()))
        } else if device.paired {
            ("Verbinden", BluetoothAction::Connect(device.path.clone()))
        } else {
            ("Koppeln", BluetoothAction::PairingInfo)
        };
        let trailing = self.bluetooth_button(
            ("bluetooth-device", index),
            label,
            false,
            self.bluetooth_busy || !self.bluetooth_state.active,
            action,
            cx,
        );
        let icon = self.card_icon(&format!("@{}", device.icon_name()), PageId::Bluetooth);
        controls::settings_row(
            Some(icon),
            &device.name,
            &device.description_text(),
            Some(trailing),
            None,
        )
        .into_any_element()
    }

    fn bluetooth_controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().w_full().flex().flex_col().gap(px(4.));
        if !self.bluetooth_loaded && self.bluetooth_busy {
            return view.child(controls::card_group(
                None,
                vec![controls::settings_row(
                    None,
                    "Bluetooth",
                    "Status wird geladen …",
                    None,
                    None,
                )
                .into_any_element()],
            ));
        }
        if let Some(error) = self.bluetooth_error.clone() {
            if !self.bluetooth_loaded {
                let retry = self.bluetooth_button(
                    "bluetooth-retry",
                    "Erneut versuchen",
                    false,
                    self.bluetooth_busy,
                    BluetoothAction::Reload,
                    cx,
                );
                return view.child(controls::card_group(
                    None,
                    vec![controls::settings_row(
                        Some(self.card_icon("@preferences-system-bluetooth-inactive", PageId::Bluetooth)),
                        "Bluetooth ist auf diesem PC nicht verfügbar",
                        &error,
                        Some(retry),
                        None,
                    )
                    .into_any_element()],
                ));
            }
            view = view.child(
                div()
                    .w_full()
                    .px(px(16.))
                    .py(px(8.))
                    .text_size(px(12.))
                    .text_color(ERROR_TEXT)
                    .whitespace_normal()
                    .child(error),
            );
        }
        if !self.bluetooth_state.available || self.bluetooth_state.platform_blocked {
            return view.child(controls::card_group(
                None,
                vec![controls::settings_row(
                    Some(self.card_icon("@preferences-system-bluetooth-inactive", PageId::Bluetooth)),
                    "Bluetooth ist auf diesem PC nicht verfügbar",
                    "Es ist kein Bluetooth-Adapter vorhanden oder der Bluetooth-Dienst wird nicht ausgeführt.",
                    None,
                    None,
                )
                .into_any_element()],
            ));
        }

        let powered = self.bluetooth_state.powered();
        let switch_view = cx.weak_entity();
        let power_switch = controls::labeled_switch(
            "bluetooth-power",
            "Bluetooth",
            powered,
            self.bluetooth_busy || !self.bluetooth_state.active,
            move |on, _, cx| {
                let _ = switch_view.update(cx, |this, cx| {
                    this.bluetooth_action(BluetoothAction::Power(on), cx)
                });
            },
        );
        view = view.child(controls::card_group(
            None,
            vec![controls::settings_row(
                Some(self.card_icon("@preferences-system-bluetooth", PageId::Bluetooth)),
                "Bluetooth",
                &self.bluetooth_state.power_description(),
                Some(power_switch),
                None,
            )
            .min_h(px(80.))
            .into_any_element()],
        ));

        if self.bluetooth_state.still_visible {
            let stop = self.bluetooth_button(
                "bluetooth-stop-visible",
                "Nicht mehr sichtbar sein",
                false,
                self.bluetooth_busy || !self.bluetooth_state.active,
                BluetoothAction::StopVisible,
                cx,
            );
            view = view.child(controls::card_group(
                None,
                vec![controls::settings_row(
                    Some(self.card_icon("@view-visible", PageId::Bluetooth)),
                    "Ihr PC ist weiterhin für Geräte in der Nähe sichtbar",
                    "Eine andere App sucht nach Geräten.",
                    Some(stop),
                    None,
                )
                .into_any_element()],
            ));
        }

        let add = self.bluetooth_button(
            "bluetooth-add",
            "Gerät hinzufügen",
            false,
            self.bluetooth_busy || !powered || !self.bluetooth_state.active,
            BluetoothAction::Search,
            cx,
        );
        view = view.child(controls::card_group(
            None,
            vec![controls::settings_row(
                Some(self.card_icon("@list-add", PageId::Bluetooth)),
                "Geräte",
                "Maus, Tastatur, Stift, Audio, Bildschirme und Dockingstationen, andere Geräte",
                Some(add),
                None,
            )
            .into_any_element()],
        ));

        if self.bluetooth_state.search_active() {
            let mut found_rows = Vec::new();
            if let Some(lease) = self.bluetooth_search_lease {
                let stop = self.bluetooth_button(
                    "bluetooth-stop-search",
                    "Suche beenden",
                    false,
                    self.bluetooth_busy,
                    BluetoothAction::StopSearch(lease),
                    cx,
                );
                found_rows.push(
                    controls::settings_row(
                        Some(self.card_icon("@edit-find", PageId::Bluetooth)),
                        "Suche läuft",
                        "Geräte in der Nähe werden gesucht …",
                        Some(stop),
                        None,
                    )
                    .into_any_element(),
                );
            }
            for (index, device) in self.bluetooth_state.found().iter().enumerate() {
                found_rows.push(self.bluetooth_device_row(device, index, cx));
            }
            if found_rows.is_empty() {
                found_rows.push(
                    controls::settings_row(
                        None,
                        "Suche läuft",
                        "Es wurden noch keine Geräte gefunden.",
                        None,
                        None,
                    )
                    .into_any_element(),
                );
            }
            view = view.child(controls::card_group(Some("Geräte in der Nähe"), found_rows));
        }

        for (index, device) in self.bluetooth_state.paired().iter().enumerate() {
            view = view.child(controls::card_group(
                None,
                vec![self.bluetooth_device_row(device, index, cx)],
            ));
        }

        if self.bluetooth_state.adapters.len() >= 2 {
            let options: Vec<String> = self
                .bluetooth_state
                .adapters
                .iter()
                .map(|adapter| {
                    if adapter.name.is_empty() {
                        adapter.address.clone()
                    } else {
                        format!("{} ({})", adapter.name, adapter.address)
                    }
                })
                .collect();
            let current = self
                .bluetooth_state
                .adapters
                .iter()
                .position(|adapter| adapter.in_use)
                .unwrap_or(0);
            let open_view = cx.weak_entity();
            let on_open: controls::OpenHandler = Arc::new(move |open, _, cx| {
                let _ = open_view.update(cx, |this, cx| {
                    this.open_choice = open.then_some("bluetooth-adapter");
                    cx.notify();
                });
            });
            let select_view = cx.weak_entity();
            let on_select: controls::SelectHandler = Arc::new(move |index, _, cx| {
                let _ = select_view.update(cx, |this, cx| {
                    this.open_choice = None;
                    if let Some(adapter) = this.bluetooth_state.adapters.get(index).cloned() {
                        this.bluetooth_action(BluetoothAction::Adapter(adapter.address), cx);
                    }
                    cx.notify();
                });
            });
            let choice = controls::choice(
                "bluetooth-adapter",
                "Bluetooth-Adapter",
                options.get(current).map(String::as_str).unwrap_or(""),
                &options,
                current,
                self.open_choice == Some("bluetooth-adapter"),
                self.bluetooth_busy,
                on_open,
                on_select,
            );
            view = view.child(controls::card_group(
                Some("Erweitert"),
                vec![controls::settings_row(
                    Some(self.card_icon("@preferences-system-bluetooth", PageId::Bluetooth)),
                    "Bluetooth-Adapter",
                    "Der Adapter, den dieser PC verwendet",
                    Some(choice.into_any_element()),
                    None,
                )
                .into_any_element()],
            ));
        }

        let mut related = Vec::new();
        related.push(
            controls::settings_row(
                Some(self.card_icon("@input-mouse", PageId::Mouse)),
                "Maus",
                "Tasten, Zeigergeschwindigkeit, Scrollen",
                Some(controls::chevron()),
                None,
            )
            .id("bluetooth-related-mouse")
            .on_click(cx.listener(|this, _, window, cx| this.navigate(PageId::Mouse, window, cx)))
            .into_any_element(),
        );
        if self.info.has_touchpad {
            related.push(
                controls::settings_row(
                    Some(self.card_icon("@input-touchpad", PageId::Touchpad)),
                    "Touchpad",
                    "Tippen, Gesten, Scrollen",
                    Some(controls::chevron()),
                    None,
                )
                .id("bluetooth-related-touchpad")
                .on_click(cx.listener(|this, _, window, cx| this.navigate(PageId::Touchpad, window, cx)))
                .into_any_element(),
            );
        }
        related.push(
            controls::settings_row(
                Some(self.card_icon("@audio-speakers", PageId::Sound)),
                "Sound",
                "Wohin der Ton von angeschlossenen Geräten geht",
                Some(controls::chevron()),
                None,
            )
            .id("bluetooth-related-sound")
            .on_click(cx.listener(|this, _, window, cx| this.navigate(PageId::Sound, window, cx)))
            .into_any_element(),
        );
        view.child(controls::card_group(Some("Zugehörige Styles"), related))
    }

    fn updates_controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let state = &self.updates_state;
        let busy = state.busy();
        let count = state.count();
        let icon = if busy {
            "@system-software-update"
        } else if !state.error.is_empty() {
            "@dialog-warning"
        } else if count > 0 {
            "@update-high"
        } else if state.checked {
            "@update-none"
        } else {
            "@system-software-update"
        };
        let action = if count > 0 && !busy {
            UpdatesAction::Install
        } else {
            UpdatesAction::Check
        };
        let button = self.updates_button(
            "updates-action",
            state.action_label(),
            count > 0 && !busy,
            self.updates_busy || busy,
            action,
            cx,
        );
        let icon_element = if icon == "@system-software-update" {
            img(assets::nav_image(PageId::Updates, 20.0, self.image_scale))
                .size(px(20.))
                .into_any_element()
        } else {
            self.card_icon(icon, PageId::Updates)
        };
        let now = updates::now_unix().unwrap_or(0);
        let mut content = div().w_full().flex().flex_col().gap(px(10.));
        if !busy {
            content = content.child(
                div()
                    .w_full()
                    .text_size(px(12.))
                    .text_color(TERTIARY)
                    .child(state.manager_line()),
            );
        } else {
            content = content
                .child(controls::progress(state.progress as f32 / 100.0))
                .child(
                    div()
                        .w_full()
                        .text_size(px(13.))
                        .text_color(MUTED)
                        .whitespace_normal()
                        .child(state.progress_line()),
                );
        }
        if !busy && !state.error.is_empty() {
            content = content.child(
                div()
                    .w_full()
                    .text_size(px(13.))
                    .text_color(ERROR_TEXT)
                    .whitespace_normal()
                    .child(state.error.clone()),
            );
        }
        if state.needs_relogin {
            content = content.child(
                div()
                    .w_full()
                    .text_size(px(13.))
                    .text_color(MUTED)
                    .whitespace_normal()
                    .child(updates::text::RELOGIN_HINT),
            );
        }
        if !busy && count > 0 {
            content = content.child(
                div()
                    .w_full()
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .text_size(px(13.))
                    .text_color(MUTED)
                    .child(updates::text::packages_header(count)),
            );
            for update in &state.updates {
                content = content.child(
                    div()
                        .w_full()
                        .min_h(px(32.))
                        .py(px(4.))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .border_b_1()
                        .border_color(BORDER)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .text_color(TEXT)
                                .child(update.name.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(12.))
                                .text_color(TERTIARY)
                                .child(updates::version_transition(update)),
                        ),
                );
            }
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(controls::card_group(
                None,
                vec![controls::settings_row(
                    Some(icon_element),
                    &state.status_title(),
                    &state.status_description(now, self.updates_utc_offset),
                    Some(button),
                    Some(content.into_any_element()),
                )
                .min_h(px(80.))
                .into_any_element()],
            ))
    }

    fn network_controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().w_full().flex().flex_col().gap(px(4.));
        if !self.network_loaded && self.network_busy {
            return view.child(controls::card_group(
                None,
                vec![controls::settings_row(None, "Netzwerk", "Status wird geladen …", None, None)
                    .into_any_element()],
            ));
        }

        let state = &self.network_state;
        let status_icon = if state.network_wireless { "network-wireless" } else { "network-wired" };
        view = view.child(
            div()
                .w_full()
                .h(px(96.))
                .flex()
                .items_center()
                .gap(px(16.))
                .child(img(assets::card_image(status_icon)).size(px(64.)).flex_none())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(20.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(TEXT)
                                .whitespace_normal()
                                .child(state.status_text()),
                        )
                        .child(div().text_size(px(14.)).text_color(MUTED).child(state.status_detail())),
                ),
        );

        if let Some(error) = &self.network_error {
            view = view.child(
                div()
                    .w_full()
                    .px(px(16.))
                    .py(px(8.))
                    .text_size(px(12.))
                    .text_color(ERROR_TEXT)
                    .whitespace_normal()
                    .child(error.clone()),
            );
        }
        if !state.errors.is_empty() {
            view = view.child(
                div()
                    .w_full()
                    .px(px(16.))
                    .py(px(8.))
                    .text_size(px(12.))
                    .text_color(ERROR_TEXT)
                    .whitespace_normal()
                    .child(state.errors.join("\n")),
            );
        }
        if !state.available {
            view = view.child(controls::card_group(
                None,
                vec![controls::settings_row(
                    Some(self.card_icon("@dialog-warning", PageId::Network)),
                    "NetworkManager ist nicht verfügbar",
                    "nmcli wird benötigt, um Verbindungen anzuzeigen und zu ändern.",
                    None,
                    None,
                )
                .into_any_element()],
            ));
        }

        if state.wifi_available {
            let wifi_view = cx.weak_entity();
            let wifi_switch = controls::labeled_switch(
                "network-wifi-power",
                "Wi-Fi",
                state.wifi_enabled,
                self.network_busy,
                move |on, _, cx| {
                    let _ = wifi_view.update(cx, |this, cx| {
                        this.network_action(NetworkAction::Wifi(on), cx)
                    });
                },
            );
            view = view.child(controls::card_group(
                None,
                vec![controls::settings_row(
                    Some(self.card_icon("@network-wireless", PageId::Network)),
                    "Wi-Fi",
                    &state.wifi_status_text(),
                    Some(wifi_switch),
                    None,
                )
                .into_any_element()],
            ));

            if state.wifi_enabled {
                let refresh = self.network_button(
                    "network-wifi-scan",
                    "Neu laden",
                    false,
                    self.network_busy,
                    NetworkAction::Scan,
                    cx,
                );
                let mut rows = vec![controls::settings_row(
                    Some(self.card_icon("@view-refresh", PageId::Network)),
                    "Verfügbare Netzwerke",
                    &format!("{} Netzwerke", state.wifi_networks.len()),
                    Some(refresh),
                    None,
                )
                .into_any_element()];
                let wifi_device = state.wifi_device().map(|device| device.device.clone());
                for (index, network) in state.wifi_networks.iter().enumerate() {
                    let mut actions = div().flex().items_center().gap(px(8.));
                    if network.known && !network.active {
                        actions = actions.child(self.network_button(
                            ("network-wifi-forget", index),
                            "Vergessen",
                            false,
                            self.network_busy,
                            NetworkAction::Forget(network.ssid.clone()),
                            cx,
                        ));
                    }
                    let needs_password = network.secure && !network.known && !network.active;
                    let action = if network.active {
                        NetworkAction::Disconnect(wifi_device.clone().unwrap_or_default())
                    } else {
                        NetworkAction::Connect(network.ssid.clone(), String::new(), network.known)
                    };
                    actions = actions.child(self.network_button(
                        ("network-wifi-connect", index),
                        if network.active { "Trennen" } else { "Verbinden" },
                        false,
                        self.network_busy || needs_password || (network.active && wifi_device.is_none()),
                        action,
                        cx,
                    ));
                    let description = if needs_password {
                        format!("{} · Kennwortdialog noch nicht angebunden", network.status_text())
                    } else {
                        network.status_text()
                    };
                    rows.push(
                        controls::settings_row(
                            Some(self.card_icon(&format!("@{}", network.signal_icon()), PageId::Network)),
                            &network.ssid,
                            &description,
                            Some(actions.into_any_element()),
                            None,
                        )
                        .into_any_element(),
                    );
                }
                view = view.child(controls::card_group(None, rows));
            }
        }

        let devices = state.devices.clone();
        for (index, device) in devices.iter().enumerate() {
            if device.kind == network::DeviceKind::Wifi
                && device.ipv4.is_empty()
                && device.ipv6.is_empty()
            {
                continue;
            }
            let same_kind = devices.iter().filter(|candidate| candidate.kind == device.kind).count();
            let expanded = self.network_expanded.as_deref() == Some(device.device.as_str());
            let mut description = device.state_text();
            if device.kind == network::DeviceKind::Ethernet && !device.connection.is_empty() {
                description.push_str(&format!(" · {}", device.connection));
            }
            let trailing = div()
                .text_size(px(14.))
                .text_color(MUTED)
                .child(if expanded { "⌃" } else { "⌄" })
                .into_any_element();
            let content = if expanded {
                let mut details = div().w_full().flex().flex_col().gap(px(6.));
                for (label, value) in [
                    ("IPv4-Adresse", device.ipv4_display()),
                    ("Gateway", device.gateway_display()),
                    ("DNS-Server", device.dns_display()),
                    ("IPv6-Adresse", device.ipv6_display()),
                    ("Physische Adresse (MAC)", device.mac_display()),
                    ("Schnittstelle", device.device.clone()),
                ] {
                    details = details.child(
                        div()
                            .w_full()
                            .flex()
                            .gap(px(16.))
                            .child(
                                div()
                                    .w(px(220.))
                                    .flex_none()
                                    .pl(px(36.))
                                    .text_size(px(13.))
                                    .text_color(MUTED)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(13.))
                                    .text_color(TEXT)
                                    .whitespace_normal()
                                    .child(value),
                            ),
                    );
                }
                if device.kind == network::DeviceKind::Ethernet {
                    let more_view = cx.weak_entity();
                    let selected = device.device.clone();
                    let more = controls::button(
                        ("network-more-settings", index),
                        "Weitere Einstellungen",
                        false,
                        self.network_busy,
                        move |_, window, cx| {
                            let _ = more_view.update(cx, |this, cx| {
                                this.ethernet_device = Some(selected.clone());
                                this.navigate(PageId::Ethernet, window, cx);
                            });
                        },
                    );
                    details = details.child(
                        div()
                            .w_full()
                            .pt(px(8.))
                            .flex()
                            .child(div().flex_none().child(more)),
                    );
                }
                Some(details.into_any_element())
            } else {
                None
            };
            let toggle = device.device.clone();
            let row = controls::settings_row(
                Some(self.card_icon(
                    if device.kind == network::DeviceKind::Wifi { "@network-wireless" } else { "@network-wired" },
                    PageId::Network,
                )),
                &device.title(same_kind),
                &description,
                Some(trailing),
                content,
            )
            .id(("network-device", index))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.network_expanded = if this.network_expanded.as_deref() == Some(toggle.as_str()) {
                    None
                } else {
                    Some(toggle.clone())
                };
                cx.notify();
            }));
            view = view.child(controls::card_group(None, vec![row.into_any_element()]));
        }

        // The old app keeps this heading even when no external connections
        // application is available; no fake link is added here.
        view.child(self.section_title("Erweiterte Netzwerkeinstellungen"))
    }

    fn ethernet_controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().w_full().flex().flex_col().gap(px(4.));
        if !self.ethernet_loaded && self.network_busy {
            return view.child(controls::card_group(
                None,
                vec![controls::settings_row(None, "Ethernet", "Gerätedetails werden geladen …", None, None)
                    .into_any_element()],
            ));
        }
        let details = self.ethernet_details.clone();
        let device = self
            .ethernet_device
            .clone()
            .or_else(|| details.device.clone().into())
            .unwrap_or_default();
        if device.is_empty() {
            return view.child(controls::card_group(
                None,
                vec![controls::settings_row(
                    Some(self.card_icon("@network-wired", PageId::Ethernet)),
                    "Kein Ethernet-Gerät verfügbar",
                    "Es wurde keine physische kabelgebundene Schnittstelle gefunden.",
                    None,
                    None,
                )
                .into_any_element()],
            ));
        }
        if let Some(error) = &self.network_error {
            view = view.child(
                div()
                    .w_full()
                    .px(px(16.))
                    .py(px(8.))
                    .text_size(px(12.))
                    .text_color(ERROR_TEXT)
                    .whitespace_normal()
                    .child(format!("Das hat nicht geklappt: {error}")),
            );
        }
        if !details.errors.is_empty() {
            view = view.child(
                div()
                    .w_full()
                    .px(px(16.))
                    .py(px(8.))
                    .text_size(px(12.))
                    .text_color(ERROR_TEXT)
                    .whitespace_normal()
                    .child(details.errors.join("\n")),
            );
        }

        let link_rows: Vec<AnyElement> = details
            .link
            .iter()
            .map(|info| {
                controls::settings_row_height(
                    None,
                    &info.label,
                    "",
                    Some(div().text_size(px(13.)).text_color(MUTED).child(info.value.clone()).into_any_element()),
                    None,
                    48.,
                )
                .into_any_element()
            })
            .collect();
        view = view.child(if link_rows.is_empty() {
            self.section_title("Verbindung")
        } else {
            controls::card_group(Some("Verbindung"), link_rows)
        });

        let mut feature_rows = Vec::new();
        for (index, feature) in details.features.iter().enumerate() {
            let feature_device = device.clone();
            let feature_name = feature.name.clone();
            let switch = self.network_switch(
                ("ethernet-feature", index),
                &feature.label,
                feature.enabled,
                self.network_busy || feature.fixed,
                move |on| NetworkAction::EthernetFeature(feature_device.clone(), feature_name.clone(), on),
                cx,
            );
            feature_rows.push(
                controls::settings_row_height(
                    None,
                    &feature.label,
                    if feature.fixed { "Vom Treiber festgelegt" } else { "" },
                    Some(switch),
                    None,
                    48.,
                )
                .into_any_element(),
            );
        }
        view = view.child(if feature_rows.is_empty() {
            self.section_title("Hardware-Beschleunigung")
        } else {
            controls::card_group(Some("Hardware-Beschleunigung"), feature_rows)
        });

        let mut buffer_rows = Vec::new();
        if details.ring_supported {
            let apply_view = cx.weak_entity();
            let rx_input = self.ethernet_ring_rx.clone();
            let tx_input = self.ethernet_ring_tx.clone();
            let apply_device = device.clone();
            let apply = controls::button(
                "ethernet-ring-apply",
                "Übernehmen",
                false,
                self.network_busy,
                move |_, _, cx| {
                    let _ = apply_view.update(cx, |this, cx| {
                        let values = input_number(&rx_input, cx, "RX").and_then(|rx| {
                            input_number(&tx_input, cx, "TX").map(|tx| (rx, tx))
                        });
                        match values {
                            Ok((rx, tx)) => this.network_action(
                                NetworkAction::EthernetRing(apply_device.clone(), rx, tx),
                                cx,
                            ),
                            Err(error) => {
                                this.network_error = Some(error);
                                cx.notify();
                            }
                        }
                    });
                },
            );
            let content = div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(self.number_field(&self.ethernet_ring_rx, 120.))
                .child(self.number_field(&self.ethernet_ring_tx, 120.))
                .child(apply)
                .into_any_element();
            buffer_rows.push(
                controls::settings_row(
                    Some(self.card_icon("\u{e950}", PageId::Ethernet)),
                    "Ringpuffer",
                    &format!(
                        "Wie viele Pakete die Karte auf einmal halten darf (max. {} / {})",
                        details.ring_rx_max, details.ring_tx_max
                    ),
                    None,
                    Some(content),
                )
                .into_any_element(),
            );
        }
        if details.coalesce_supported {
            let apply_view = cx.weak_entity();
            let rx_input = self.ethernet_coalesce_rx.clone();
            let tx_input = self.ethernet_coalesce_tx.clone();
            let apply_device = device.clone();
            let apply = controls::button(
                "ethernet-coalesce-apply",
                "Übernehmen",
                false,
                self.network_busy,
                move |_, _, cx| {
                    let _ = apply_view.update(cx, |this, cx| {
                        let values = input_number(&rx_input, cx, "RX (µs)").and_then(|rx| {
                            input_number(&tx_input, cx, "TX (µs)").map(|tx| (rx, tx))
                        });
                        match values {
                            Ok((rx, tx)) => this.network_action(
                                NetworkAction::EthernetCoalesce(apply_device.clone(), rx, tx),
                                cx,
                            ),
                            Err(error) => {
                                this.network_error = Some(error);
                                cx.notify();
                            }
                        }
                    });
                },
            );
            let content = div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(self.number_field(&self.ethernet_coalesce_rx, 120.))
                .child(self.number_field(&self.ethernet_coalesce_tx, 120.))
                .child(apply)
                .into_any_element();
            buffer_rows.push(
                controls::settings_row(
                    Some(self.card_icon("\u{e916}", PageId::Ethernet)),
                    "Interrupt-Zusammenfassung",
                    "Wie lange die Karte wartet, bevor sie den Prozessor fragt, in Mikrosekunden",
                    None,
                    Some(content),
                )
                .into_any_element(),
            );
        }
        if !buffer_rows.is_empty() {
            view = view.child(controls::card_group(Some("Puffer und Timing"), buffer_rows));
        }

        let mut power_rows = Vec::new();
        if details.wol_supported {
            let wol_device = device.clone();
            let switch = self.network_switch(
                "ethernet-wol",
                "Wake-on-LAN",
                details.wol,
                self.network_busy,
                move |on| NetworkAction::EthernetWol(wol_device.clone(), on),
                cx,
            );
            power_rows.push(
                controls::settings_row(
                    Some(self.card_icon("\u{e7e8}", PageId::Ethernet)),
                    "Wake-on-LAN",
                    "Das Netzwerk darf den Computer starten",
                    Some(switch),
                    None,
                )
                .into_any_element(),
            );
        }
        if details.eee_supported {
            let eee_device = device.clone();
            let switch = self.network_switch(
                "ethernet-eee",
                "Energieeffizientes Ethernet",
                details.eee,
                self.network_busy,
                move |on| NetworkAction::EthernetEee(eee_device.clone(), on),
                cx,
            );
            power_rows.push(
                controls::settings_row(
                    Some(self.card_icon("\u{e945}", PageId::Ethernet)),
                    "Energieeffizientes Ethernet",
                    "Weniger Strom im Leerlauf, bei etwas mehr Latenz",
                    Some(switch),
                    None,
                )
                .into_any_element(),
            );
        }
        let mtu_view = cx.weak_entity();
        let mtu_input = self.ethernet_mtu.clone();
        let mtu_device = device.clone();
        let mtu_apply = controls::button(
            "ethernet-mtu-apply",
            "Übernehmen",
            false,
            self.network_busy,
            move |_, _, cx| {
                let _ = mtu_view.update(cx, |this, cx| {
                    match input_number(&mtu_input, cx, "MTU") {
                        Ok(mtu) => this.network_action(NetworkAction::EthernetMtu(mtu_device.clone(), mtu), cx),
                        Err(error) => {
                            this.network_error = Some(error);
                            cx.notify();
                        }
                    }
                });
            },
        );
        let mtu_content = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(self.number_field(&self.ethernet_mtu, 120.))
            .child(mtu_apply)
            .into_any_element();
        power_rows.push(
            controls::settings_row(
                Some(self.card_icon("\u{e9d9}", PageId::Ethernet)),
                "MTU",
                "Das größte Paket, das die Karte sendet (üblich sind 1500, 9000 ist Jumbo)",
                None,
                Some(mtu_content),
            )
            .into_any_element(),
        );
        view.child(controls::card_group(Some("Energie und Frames"), power_rows))
    }

    fn personalization_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        if let Some(gate) = self.prefs_gate() {
            return div().w_full().child(gate);
        }
        let entries = [
            (Some(PageId::Background), "Hintergrund", "Hintergrundbild, Farbe und Diashow für den Desktop", "\u{e8b9}"),
            (Some(PageId::Colors), "Farben", "Akzentfarbe, Transparenzeffekte und Farbmodus", "\u{e790}"),
            (None, "Designs", "Installieren, erstellen und verwalten", "\u{e771}"),
            (None, "Dynamische Beleuchtung", "Verbundene Geräte, Effekte und App-Einstellungen", "\u{e706}"),
            (None, "Sperrbildschirm", "Sperrbildschirmbilder, Apps und Animationen", "\u{e7b5}"),
            (Some(PageId::Keyboard), "Texteingabe", "Bildschirmtastatur, Spracheingabe, Emojis und Eingabemethoden", "\u{e765}"),
            (None, "Start", "Zuletzt verwendete Apps und Elemente, Ordner", "\u{e80f}"),
            (Some(PageId::Taskbar), "Taskleiste", "Verhalten der Taskleiste und angeheftete Systemelemente", "\u{e7c4}"),
        ];
        let mut rows = Vec::new();
        for (index, (target, title, description, glyph)) in entries.into_iter().enumerate() {
            let row = controls::settings_row(
                Some(self.card_icon(glyph, PageId::Personalization)),
                title,
                description,
                target.map(|_| controls::chevron()),
                None,
            );
            if let Some(target) = target {
                let view = cx.weak_entity();
                rows.push(
                    row.id(("personalization-link", index))
                        .on_click(move |_, window, cx| {
                            let _ = view.update(cx, |this, cx| {
                                this.navigate(target, window, cx);
                            });
                        })
                        .into_any_element(),
                );
            } else {
                // Wie in der alten App: diese vier Karten sind bewusst statisch.
                rows.push(row.into_any_element());
            }
        }
        div().w_full().child(controls::card_group(None, rows))
    }

    fn storage_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let apps_view = cx.weak_entity();
        let installed = controls::settings_row(
            Some(self.card_icon("\u{f2c7}", PageId::Storage)),
            "Installierte Apps",
            "Apps deinstallieren, um Speicherplatz freizugeben",
            Some(controls::chevron()),
            None,
        )
        .id("storage-installed-apps")
        .on_click(move |_, window, cx| {
            let _ = apps_view.update(cx, |this, cx| {
                this.navigate(PageId::InstalledApps, window, cx);
            });
        });
        let files = controls::settings_row(
            Some(self.card_icon("\u{e8da}", PageId::Storage)),
            "Ihre Dateien",
            "Dokumente, Bilder, Musik und Videos",
            None,
            Some(controls::muted(
                "Eine belegungsgenaue Speicheranalyse ist in dieser App noch nicht angebunden.",
            )),
        );
        let temporary = controls::settings_row(
            Some(self.card_icon("\u{e74d}", PageId::Storage)),
            "Temporäre Dateien",
            "Eine automatische Analyse oder Bereinigung ist nicht angebunden; es wird nichts gelöscht.",
            None,
            None,
        );
        div().w_full().flex().flex_col().child(controls::card_group(
            None,
            vec![
                installed.into_any_element(),
                files.into_any_element(),
                temporary.into_any_element(),
            ],
        ))
    }

    fn nearby_view(&self) -> gpui::Div {
        let switch = controls::labeled_switch(
            "nearby-sharing-unavailable",
            "In der Nähe freigeben",
            false,
            true,
            |_, _, _| {},
        );
        let sharing = controls::settings_row(
            Some(self.card_icon("\u{e72d}", PageId::Nearby)),
            "In der Nähe freigeben",
            "Mit Geräten in Ihrer Umgebung über das lokale Netzwerk teilen",
            Some(switch),
            Some(controls::muted(
                "Dafür existiert in dieser App keine Systembrücke; der Schalter ist deshalb deaktiviert.",
            )),
        );
        let destination = controls::settings_row(
            Some(self.card_icon("\u{e8b7}", PageId::Nearby)),
            "Empfangene Dateien speichern unter",
            "Downloads",
            None,
            Some(controls::muted(
                "Der Zielordner kann hier nicht geändert werden, solange keine Systembrücke vorhanden ist.",
            )),
        );
        div().w_full().flex().flex_col().child(controls::card_group(
            None,
            vec![sharing.into_any_element(), destination.into_any_element()],
        ))
    }

    fn wallpaper_thumb(&self, path: &str, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.prefs.wallpaper == path;
        let accent = hex_color(&self.prefs.accent).unwrap_or(ACCENT);
        let action_path = path.to_owned();
        let view = cx.weak_entity();
        div()
            .id(format!("wallpaper-thumb-{path}"))
            .w(px(120.))
            .h(px(80.))
            .flex_none()
            .p(px(if selected { 3. } else { 0. }))
            .rounded(px(6.))
            .bg(rgb_const(0x101010))
            .border_1()
            .border_color(if selected { accent } else { BORDER })
            .aria_label(format!("Hintergrund auswählen: {path}"))
            .on_click(move |_, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.prefs_action(
                        "wallpaper",
                        PrefsAction::Wallpaper(action_path.clone()),
                        cx,
                    );
                });
            })
            .child(wallpaper_image(path))
            .into_any_element()
    }

    fn wallpaper_strip(&self, id: &'static str, paths: &[String], cx: &mut Context<Self>) -> AnyElement {
        let mut thumbnails = Vec::new();
        for path in paths {
            thumbnails.push(self.wallpaper_thumb(path, cx));
        }
        div()
            .w_full()
            .h(px(104.))
            .px(px(16.))
            .py(px(12.))
            .flex()
            .gap(px(8.))
            .id(id)
            .overflow_x_scroll()
            .children(thumbnails)
            .into_any_element()
    }

    fn background_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().w_full().flex().flex_col().gap(px(12.));
        if let Some(gate) = self.prefs_gate() {
            return view.child(gate);
        }
        view = view.child(self.personalization_preview());
        if let Some(error) = &self.system_wallpapers_error {
            view = view.child(
                div()
                    .w_full()
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(6.))
                    .bg(ERROR_BG)
                    .text_color(ERROR_TEXT)
                    .text_size(px(12.))
                    .whitespace_normal()
                    .child(error.clone()),
            );
        }

        let mut recent = vec![preferences::DEFAULT_WALLPAPER.to_owned()];
        for path in &self.prefs.recent_wallpapers {
            if !recent.contains(path) {
                recent.push(path.clone());
            }
        }
        let recent_content = div()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(16.))
                    .pt(px(8.))
                    .text_size(px(12.))
                    .text_color(MUTED)
                    .child("Letzte Bilder"),
            )
            .child(self.wallpaper_strip("wallpaper-recent", &recent, cx));
        let current = if self.prefs.wallpaper.starts_with(':') {
            "Aktuell: Mica-Standardbild".to_owned()
        } else {
            format!("Aktuell: {}", self.prefs.wallpaper)
        };
        let personalize = controls::settings_row(
            Some(self.card_icon("@preferences-desktop-wallpaper", PageId::Background)),
            "Personalisieren Sie Ihren Hintergrund",
            "Ein Bild füllt jeden Bildschirm",
            Some(controls::muted("Bild")),
            Some(
                div()
                    .flex()
                    .flex_col()
                    .child(recent_content)
                    .child(controls::muted(&current))
                    .into_any_element(),
            ),
        );

        let path_view = cx.weak_entity();
        let apply_path = controls::button(
            "wallpaper-path-apply",
            "Übernehmen",
            false,
            false,
            move |_, _, cx| {
                let _ = path_view.update(cx, |this, cx| {
                    let path = this.wallpaper_path_input.read(cx).text().trim().to_owned();
                    if !path.is_empty() {
                        this.prefs_action(
                            "wallpaper-path",
                            PrefsAction::Wallpaper(path),
                            cx,
                        );
                    }
                });
            },
        );
        let path_content = div()
            .w_full()
            .px(px(16.))
            .pb(px(12.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(self.text_field(&self.wallpaper_path_input, None))
            .child(controls::muted(
                "Pfad zu einer vorhandenen Bilddatei. Der Dateidialog der alten App ist in dieser GPUI-Version nicht verfügbar.",
            ))
            .into_any_element();
        let choose = controls::settings_row(
            Some(self.card_icon("@folder-pictures", PageId::Background)),
            "Foto auswählen",
            "Eigenes Bild über seinen Dateipfad hinzufügen",
            Some(apply_path),
            Some(path_content),
        );
        view = view.child(controls::card_group(
            None,
            vec![personalize.into_any_element(), choose.into_any_element()],
        ));

        if !self.system_wallpapers.is_empty() {
            let system = self
                .system_wallpapers
                .iter()
                .filter(|path| !recent.contains(path))
                .cloned()
                .collect::<Vec<_>>();
            if !system.is_empty() {
                view = view.child(controls::card_group(
                    Some("Systemhintergründe"),
                    vec![self.wallpaper_strip("wallpaper-system", &system, cx)],
                ));
            }
        } else if self.system_wallpapers_busy && !self.system_wallpapers_loaded {
            view = view.child(controls::muted("Systemhintergründe werden geladen …"));
        }
        view
    }

    fn accent_swatch(&self, color: &str, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.prefs.accent.eq_ignore_ascii_case(color);
        let action_color = color.to_owned();
        let view = cx.weak_entity();
        div()
            .id(format!("accent-swatch-{color}"))
            .relative()
            .w(px(44.))
            .h(px(44.))
            .flex_none()
            .p(px(4.))
            .rounded(px(6.))
            .border_1()
            .border_color(if selected { TEXT } else { CONTROL_BORDER })
            .aria_label(format!("Akzentfarbe {color} auswählen"))
            .on_click(move |_, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.prefs_action(
                        "accent",
                        PrefsAction::Accent(action_color.clone()),
                        cx,
                    );
                });
            })
            .child(
                div()
                    .size_full()
                    .rounded(px(2.))
                    .bg(hex_color(color).unwrap_or(ACCENT))
                    .when(selected, |swatch| {
                        swatch.child(
                            div()
                                .absolute()
                                .right(px(2.))
                                .top(px(0.))
                                .text_size(px(12.))
                                .text_color(rgb_const(0xffffff))
                                .child("✓"),
                        )
                    }),
            )
            .into_any_element()
    }

    fn colors_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().w_full().flex().flex_col().gap(px(12.));
        if let Some(gate) = self.prefs_gate() {
            return view.child(gate);
        }
        view = view.child(self.personalization_preview());
        let custom = self.colors_custom || self.prefs.shell_theme != self.prefs.app_theme;
        let options = vec!["Hell".to_owned(), "Dunkel".to_owned(), "Angepasst".to_owned()];
        let current = if custom {
            2
        } else if self.prefs.app_theme == preferences::Theme::Light {
            0
        } else {
            1
        };
        let open_view = cx.weak_entity();
        let on_open: controls::OpenHandler = Arc::new(move |open, _, cx| {
            let _ = open_view.update(cx, |this, cx| {
                this.open_choice = open.then_some("colors-mode");
                cx.notify();
            });
        });
        let select_view = cx.weak_entity();
        let on_select: controls::SelectHandler = Arc::new(move |index, _, cx| {
            let _ = select_view.update(cx, |this, cx| {
                this.open_choice = None;
                match index {
                    0 | 1 => {
                        this.colors_custom = false;
                        let theme = if index == 0 {
                            preferences::Theme::Light
                        } else {
                            preferences::Theme::Dark
                        };
                        this.prefs_action("colors-mode", PrefsAction::ThemeMode(theme), cx);
                    }
                    2 => this.colors_custom = true,
                    _ => {}
                }
                cx.notify();
            });
        });
        let mode = controls::choice(
            "colors-mode",
            "Modus",
            &options[current],
            &options,
            current,
            self.open_choice == Some("colors-mode"),
            self.prefs_busy,
            on_open,
            on_select,
        );
        let mut rows = vec![
            controls::settings_row(
                Some(self.card_icon("@preferences-desktop-theme", PageId::Colors)),
                "Wählen Sie Ihren Modus",
                "Farben von Mica und Ihren Apps (hell oder dunkel)",
                Some(mode.into_any_element()),
                None,
            )
            .into_any_element(),
        ];
        if custom {
            let theme_options = vec!["Hell".to_owned(), "Dunkel".to_owned()];
            let shell_current = usize::from(self.prefs.shell_theme == preferences::Theme::Dark);
            rows.push(
                self.pref_choice(
                    "colors-shell-theme",
                    "Standard-Mica-Modus",
                    if shell_current == 0 { "Hell" } else { "Dunkel" },
                    &theme_options,
                    shell_current,
                    |index| PrefsAction::ShellTheme(if index == 0 {
                        preferences::Theme::Light
                    } else {
                        preferences::Theme::Dark
                    }),
                    cx,
                ),
            );
            let app_current = usize::from(self.prefs.app_theme == preferences::Theme::Dark);
            rows.push(
                self.pref_choice(
                    "colors-app-theme",
                    "Standard-App-Modus",
                    if app_current == 0 { "Hell" } else { "Dunkel" },
                    &theme_options,
                    app_current,
                    |index| PrefsAction::AppTheme(if index == 0 {
                        preferences::Theme::Light
                    } else {
                        preferences::Theme::Dark
                    }),
                    cx,
                ),
            );
        }

        let accent = hex_color(&self.prefs.accent).unwrap_or(ACCENT);
        let mut swatches = Vec::new();
        for &color in ACCENT_COLORS {
            swatches.push(self.accent_swatch(color, cx));
        }
        let palette = div()
            .w_full()
            .h(px(76.))
            .px(px(16.))
            .py(px(12.))
            .flex()
            .gap(px(4.))
            .id("accent-palette")
            .overflow_x_scroll()
            .children(swatches)
            .into_any_element();
        rows.push(
            controls::settings_row(
                Some(self.card_icon("@preferences-desktop-color", PageId::Colors)),
                "Akzentfarbe",
                "Schaltflächen, Auswahlen und aktive Elemente in Taskleiste und Menüs",
                Some(
                    div()
                        .w(px(32.))
                        .h(px(32.))
                        .rounded(px(4.))
                        .bg(accent)
                        .border_1()
                        .border_color(CONTROL_BORDER)
                        .into_any_element(),
                ),
                Some(palette),
            )
            .into_any_element(),
        );
        view.child(controls::card_group(None, rows))
    }

    fn personalization_preview(&self) -> gpui::Div {
        let accent = hex_color(&self.prefs.accent).unwrap_or(ACCENT);
        let wallpaper = self.prefs.wallpaper.clone();
        let window_tint = if self.prefs.app_theme == preferences::Theme::Light {
            rgba_const(0xf4f4f4e8)
        } else {
            rgba_const(0x202020e8)
        };
        let taskbar_tint = if self.prefs.shell_theme == preferences::Theme::Light {
            rgba_const(0xf4f4f4cc)
        } else {
            rgba_const(0x101010cc)
        };
        div()
            .w_full()
            .h(px(210.))
            .flex()
            .items_center()
            .justify_start()
            .child(
                div()
                    .relative()
                    .w(px(320.))
                    .h(px(196.))
                    .p(px(6.))
                    .rounded(px(8.))
                    .bg(rgb_const(0x101010))
                    .border_1()
                    .border_color(BORDER)
                    .child(
                        wallpaper_image(&wallpaper),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(74.))
                            .top(px(40.))
                            .w(px(172.))
                            .h(px(96.))
                            .rounded(px(3.))
                            .bg(window_tint)
                            .child(
                                div()
                                    .absolute()
                                    .left(px(8.))
                                    .top(px(8.))
                                    .w(px(68.))
                                    .h(px(5.))
                                    .rounded(px(2.))
                                    .bg(accent),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(8.))
                                    .top(px(24.))
                                    .w(px(120.))
                                    .h(px(4.))
                                    .rounded(px(2.))
                                    .bg(CONTROL_HOVER),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(6.))
                            .right(px(6.))
                            .bottom(px(6.))
                            .h(px(14.))
                            .rounded(px(2.))
                            .bg(taskbar_tint)
                            .child(
                                div()
                                    .absolute()
                                    .left(px(130.))
                                    .top(px(3.))
                                    .w(px(8.))
                                    .h(px(8.))
                                    .rounded(px(2.))
                                    .bg(accent),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(142.))
                                    .top(px(3.))
                                    .w(px(8.))
                                    .h(px(8.))
                                    .rounded(px(2.))
                                    .bg(CONTROL_HOVER),
                            ),
                    ),
            )
    }

    /// Meldung/Ergebnis einer Sicherheitsaktion (alte App: notice-Zeile).
    fn privacy_feedback(&self) -> gpui::Div {
        let mut view = div().w_full().flex().flex_col().gap(px(4.));
        if let Some(notice) = &self.privacy_notice {
            view = view.child(
                div()
                    .w_full()
                    .text_size(px(12.))
                    .text_color(MUTED)
                    .whitespace_normal()
                    .child(notice.clone()),
            );
        }
        if let Some(error) = &self.privacy_error {
            view = view.child(
                div()
                    .w_full()
                    .text_size(px(12.))
                    .text_color(ERROR_TEXT)
                    .whitespace_normal()
                    .child(format!("Das hat nicht geklappt: {error}")),
            );
        }
        view
    }

    /// Übernimmt die geladenen DNS-Server in die Eingabefelder, solange der
    /// Benutzer dort noch nichts eingegeben hat.
    fn sync_adguard_dns_fields(&mut self, cx: &mut Context<Self>) {
        let (primary, secondary) = {
            let adguard = &self.privacy_state.adguard;
            (adguard.primary_dns.clone(), adguard.secondary_dns.clone())
        };
        if self.adguard_primary_dns.read(cx).text().is_empty() && !primary.is_empty() {
            self.adguard_primary_dns.update(cx, |input, cx| input.set_text(primary, cx));
        }
        if self.adguard_secondary_dns.read(cx).text().is_empty() && !secondary.is_empty() {
            self.adguard_secondary_dns.update(cx, |input, cx| input.set_text(secondary, cx));
        }
    }

    /// Eine Kachel der Sicherheitsübersicht. `ok` zeigt den grünen Haken;
    /// `target` macht sie klickbar (Navigation), statische Kacheln haben None.
    fn security_tile(
        &self,
        title: &str,
        description: &str,
        glyph: &str,
        ok: bool,
        target: Option<PageId>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tile = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(140.))
            .rounded(px(6.))
            .bg(CARD)
            .border_1()
            .border_color(BORDER)
            .child(
                div()
                    .absolute()
                    .left(px(20.))
                    .top(px(16.))
                    .w(px(34.))
                    .h(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .font_family("Segoe Fluent Icons")
                            .text_size(px(24.))
                            .text_color(ACCENT)
                            .child(SharedString::from(glyph.to_owned())),
                    ),
            )
            .when(ok, |view| {
                view.child(
                    div()
                        .absolute()
                        .left(px(38.))
                        .top(px(36.))
                        .w(px(16.))
                        .h(px(16.))
                        .rounded(px(8.))
                        .bg(OK_GREEN)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .font_family("Segoe Fluent Icons")
                                .text_size(px(12.))
                                .text_color(TEXT)
                                .child("\u{e73e}"),
                        ),
                )
            })
            .child(
                div()
                    .absolute()
                    .left(px(20.))
                    .right(px(16.))
                    .top(px(68.))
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
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(MUTED)
                            .whitespace_normal()
                            .line_clamp(3)
                            .text_ellipsis()
                            .child(description.to_owned()),
                    ),
            );
        match target {
            Some(page) => tile
                .id(("security-tile", page as usize))
                .hover(|style| style.bg(CARD_HOVER))
                .active(|style| style.bg(CARD_ACTIVE))
                .on_click(cx.listener(move |this, _, window, cx| this.navigate(page, window, cx)))
                .into_any_element(),
            None => tile.into_any_element(),
        }
    }

    /// Übersichtsseite "Sicherheit auf einen Blick": Intro, das 3x3-Kachelraster
    /// (Virus/Firewall/AdGuard live aus PrivacyState, die übrigen sechs statisch
    /// wie in der alten QML) und die Hilfe-Karte.
    fn privacy_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        // Solange der erste lesende Ladevorgang läuft, keine falschen
        // "nicht installiert"-Texte anzeigen.
        let loading = !self.privacy_loaded;
        let (virus_ok, virus_desc) = if loading {
            (false, "Wird geladen …".to_owned())
        } else {
            self.privacy_state.virus_tile()
        };
        let (firewall_ok, firewall_desc) = if loading {
            (false, "Wird geladen …".to_owned())
        } else {
            self.privacy_state.firewall_tile()
        };
        let (adguard_ok, adguard_desc) = if loading {
            (false, "Wird geladen …".to_owned())
        } else {
            self.privacy_state.adguard_tile()
        };
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(MUTED)
                    .whitespace_normal()
                    .child(
                        "Hier können Sie den Sicherheits- und Integritätsstatus Ihres Geräts überprüfen und notwendige Maßnahmen ergreifen.",
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(self.security_tile(
                        "Viren- und Bedrohungsschutz",
                        &virus_desc,
                        "\u{ea18}",
                        virus_ok,
                        Some(PageId::Virus),
                        cx,
                    ))
                    .child(self.security_tile(
                        "Kontoschutz",
                        "Keine Aktion erforderlich.",
                        "\u{e77b}",
                        true,
                        None,
                        cx,
                    ))
                    .child(self.security_tile(
                        "Firewall und Netzwerkschutz",
                        &firewall_desc,
                        "\u{e701}",
                        firewall_ok,
                        Some(PageId::Firewall),
                        cx,
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(self.security_tile(
                        "App- und Browsersteuerung",
                        "Keine Aktion erforderlich.",
                        "\u{e8a7}",
                        true,
                        None,
                        cx,
                    ))
                    .child(self.security_tile(
                        "Gerätesicherheit",
                        "Hardwaresicherheitsfunktionen verwalten",
                        "\u{e977}",
                        true,
                        None,
                        cx,
                    ))
                    .child(self.security_tile(
                        "Geräteleistung und -integrität",
                        "Keine Aktion erforderlich.",
                        "\u{e95e}",
                        true,
                        None,
                        cx,
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(self.security_tile(
                        "Familienoptionen",
                        "Verwalten Sie, wie Ihre Familie die Geräte verwendet.",
                        "\u{e716}",
                        true,
                        None,
                        cx,
                    ))
                    .child(self.security_tile(
                        "Schutzverlauf",
                        "Neueste Schutzmaßnahmen ansehen",
                        "\u{e81c}",
                        true,
                        None,
                        cx,
                    ))
                    .child(self.security_tile(
                        "AdGuard Home",
                        &adguard_desc,
                        "\u{ea18}",
                        adguard_ok,
                        Some(PageId::AdGuard),
                        cx,
                    )),
            )
            .child(controls::card_group(
                Some("Zugehöriger Support"),
                vec![controls::settings_row(
                    Some(self.card_icon("\u{e897}", PageId::Privacy)),
                    "Hilfe zur Mica-Sicherheit",
                    "ClamAV-Handbuch, Echtzeitschutz und Vorgehen bei einer Bedrohung",
                    Some(controls::chevron()),
                    None,
                )
                .into_any_element()],
            ))
    }

    /// Detailseite "Viren- und Bedrohungsschutz" (ClamAV).
    fn virus_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let antivirus = self.privacy_state.antivirus.clone();
        let mut view = div().flex().flex_col().gap(px(12.));
        if self.privacy_notice.is_some() || self.privacy_error.is_some() {
            view = view.child(self.privacy_feedback());
        }
        // Echtzeitschutz (On-Access).
        let realtime_desc = if !antivirus.available {
            "ClamAV ist nicht installiert".to_owned()
        } else if antivirus.realtime {
            "Ein. Dateien werden beim Öffnen geprüft.".to_owned()
        } else {
            "Aus. Einschalten, um Dateien beim Öffnen zu prüfen.".to_owned()
        };
        let realtime_switch = self.privacy_labeled_switch(
            "virus-realtime",
            "Echtzeitschutz",
            antivirus.realtime,
            self.privacy_busy || !antivirus.available,
            PrivacyAction::AntivirusSetRealtime,
            cx,
        );
        view = view.child(controls::card_group(
            None,
            vec![controls::settings_row(
                Some(self.card_icon("\u{ea18}", PageId::Virus)),
                "Echtzeitschutz",
                &realtime_desc,
                Some(realtime_switch),
                None,
            )
            .into_any_element()],
        ));
        // Virendefinitionen.
        let definitions_title = if antivirus.definitions_version.is_empty() {
            "Noch keine Virendefinitionen".to_owned()
        } else {
            format!("Version {}", antivirus.definitions_version)
        };
        let definitions_desc = if antivirus.definitions_date.is_empty() {
            "ClamAV braucht seine Virendefinitionen, um einen Virus zu erkennen".to_owned()
        } else {
            let shown = antivirus
                .definitions_modified_unix
                .map(|unix| format_short_local_datetime(unix, self.updates_utc_offset))
                .unwrap_or_else(|| antivirus.definitions_date.clone());
            format!("Zuletzt aktualisiert: {shown}")
        };
        let update_button = self.privacy_button(
            "virus-update-definitions",
            "Nach Updates suchen",
            false,
            self.privacy_busy || !antivirus.available,
            PrivacyAction::AntivirusUpdateDefinitions,
            cx,
        );
        view = view.child(controls::card_group(
            Some("Virendefinitionen"),
            vec![controls::settings_row(
                Some(self.card_icon("\u{e895}", PageId::Virus)),
                &definitions_title,
                &definitions_desc,
                Some(update_button),
                None,
            )
            .into_any_element()],
        ));
        // Manueller Scan (unprivilegiert).
        let scan_view = cx.weak_entity();
        let scan_button = controls::button(
            "virus-scan",
            "Prüfen",
            false,
            self.privacy_busy || self.scan_busy || !antivirus.available,
            move |_, _, cx| {
                let _ = scan_view.update(cx, |this, cx| this.start_scan(cx));
            },
        );
        let scan_content = div()
            .flex()
            .gap(px(8.))
            .child(self.text_field(&self.virus_scan_path, None))
            .child(scan_button)
            .into_any_element();
        view = view.child(controls::card_group(
            Some("Manueller Scan"),
            vec![controls::settings_row(
                Some(self.card_icon("\u{e721}", PageId::Virus)),
                "Einen Ordner scannen",
                "ClamAV prüft den Ordner und alles darunter",
                None,
                Some(scan_content),
            )
            .into_any_element()],
        ));
        // Aktuelle Bedrohungen aus dem letzten Scan (Sitzungszustand).
        if let Some(report) = &self.scan_report {
            let mut rows: Vec<AnyElement> = Vec::new();
            for threat in &report.threats {
                rows.push(
                    controls::settings_row(
                        Some(self.card_icon("\u{e7ba}", PageId::Virus)),
                        &threat.name,
                        &threat.path,
                        None,
                        None,
                    )
                    .into_any_element(),
                );
            }
            rows.push(
                controls::settings_row(
                    Some(self.card_icon("\u{e74d}", PageId::Virus)),
                    "Liste leeren",
                    "Die Dateien werden nicht angetastet; nur diese Liste wird geleert",
                    None,
                    None,
                )
                .id("virus-forget")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.scan_report = None;
                    this.privacy_notice = None;
                    cx.notify();
                }))
                .into_any_element(),
            );
            view = view.child(controls::card_group(Some("Aktuelle Bedrohungen"), rows));
        }
        view
    }

    /// Detailseite "Firewall und Netzwerkschutz" (UFW).
    fn firewall_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let firewall = self.privacy_state.firewall.clone();
        let mut view = div().flex().flex_col().gap(px(12.));
        if self.privacy_notice.is_some() || self.privacy_error.is_some() {
            view = view.child(self.privacy_feedback());
        }
        // Firewall ein/aus.
        let firewall_desc = if !firewall.available {
            "UFW ist nicht installiert".to_owned()
        } else if firewall.enabled {
            "Ein. Eingehende Verbindungen werden geprüft.".to_owned()
        } else {
            "Aus. Einschalten, um eingehende Verbindungen zu prüfen.".to_owned()
        };
        let firewall_switch = self.privacy_labeled_switch(
            "firewall-enabled",
            "Firewall",
            firewall.enabled,
            self.privacy_busy || !firewall.available,
            PrivacyAction::FirewallSetEnabled,
            cx,
        );
        view = view.child(controls::card_group(
            None,
            vec![controls::settings_row(
                Some(self.card_icon("\u{e701}", PageId::Firewall)),
                "Firewall",
                &firewall_desc,
                Some(firewall_switch),
                None,
            )
            .into_any_element()],
        ));
        // Standardrichtlinien.
        let incoming_desc = match firewall.incoming.as_str() {
            "drop" => "Blockiert, sofern keine Regel sie erlaubt",
            "reject" => "Abgelehnt, sofern keine Regel sie erlaubt",
            _ => "Erlaubt, sofern keine Regel sie blockiert",
        };
        let outgoing_desc = match firewall.outgoing.as_str() {
            "accept" => "Erlaubt",
            "drop" => "Blockiert, sofern keine Regel sie erlaubt",
            _ => "Abgelehnt, sofern keine Regel sie erlaubt",
        };
        view = view.child(controls::card_group(
            Some("Standardrichtlinien"),
            vec![
                controls::settings_row(
                    Some(self.card_icon("\u{e896}", PageId::Firewall)),
                    "Eingehende Verbindungen",
                    incoming_desc,
                    None,
                    None,
                )
                .into_any_element(),
                controls::settings_row(
                    Some(self.card_icon("\u{e898}", PageId::Firewall)),
                    "Ausgehende Verbindungen",
                    outgoing_desc,
                    None,
                    None,
                )
                .into_any_element(),
            ],
        ));
        // Firewall-Regeln mit Entfernen-Knopf.
        let mut rows: Vec<AnyElement> = Vec::new();
        for (index, rule) in firewall.rules.iter().enumerate() {
            let allow = rule.action == "allow";
            let title = format!(
                "{} {}/{}",
                if allow { "Erlauben" } else { "Verweigern" },
                rule.port,
                rule.proto
            );
            let direction = if rule.direction == "in" { "eingehend" } else { "ausgehend" };
            let description = format!("Von {} · {}", rule.from, direction);
            let remove = self.privacy_button(
                ("firewall-remove", index),
                "Entfernen",
                false,
                self.privacy_busy,
                PrivacyAction::FirewallRemoveRule(rule.port.clone(), rule.proto.clone(), allow),
                cx,
            );
            rows.push(
                controls::settings_row(
                    Some(self.card_icon(if allow { "\u{e8fe}" } else { "\u{e72e}" }, PageId::Firewall)),
                    &title,
                    &description,
                    Some(remove),
                    None,
                )
                .into_any_element(),
            );
        }
        // Neue Regel: Port, Protokoll und Urteil.
        let port_empty = self.firewall_port.read(cx).text().trim().is_empty();
        let proto = if self.firewall_protocol == 0 { "tcp" } else { "udp" }.to_owned();
        let protocol_options = vec!["TCP".to_owned(), "UDP".to_owned()];
        let open_view = cx.weak_entity();
        let on_open: controls::OpenHandler = Arc::new(move |open, _, cx| {
            let _ = open_view.update(cx, |this, cx| {
                this.open_choice = open.then_some("firewall-protocol");
                cx.notify();
            });
        });
        let select_view = cx.weak_entity();
        let on_select: controls::SelectHandler = Arc::new(move |index, _, cx| {
            let _ = select_view.update(cx, |this, cx| {
                this.firewall_protocol = index;
                this.open_choice = None;
                cx.notify();
            });
        });
        let protocol_choice = controls::choice(
            "firewall-protocol",
            "Protokoll",
            if self.firewall_protocol == 0 { "TCP" } else { "UDP" },
            &protocol_options,
            self.firewall_protocol,
            self.open_choice == Some("firewall-protocol"),
            self.privacy_busy,
            on_open,
            on_select,
        );
        let allow_button = self.firewall_rule_button(
            "firewall-allow",
            "Erlauben",
            true,
            port_empty,
            proto.clone(),
            cx,
        );
        let deny_button = self.firewall_rule_button(
            "firewall-deny",
            "Verweigern",
            false,
            port_empty,
            proto.clone(),
            cx,
        );
        let add_content = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(self.text_field(&self.firewall_port, Some(120.)))
            .child(protocol_choice)
            .child(allow_button)
            .child(deny_button)
            .into_any_element();
        rows.push(
            controls::settings_row(
                Some(self.card_icon("\u{e710}", PageId::Firewall)),
                "Regel hinzufügen",
                "Welche Verbindungen die Firewall durchlassen soll",
                None,
                Some(add_content),
            )
            .into_any_element(),
        );
        view = view.child(controls::card_group(Some("Firewall-Regeln"), rows));
        view
    }

    /// "Erlauben"/"Verweigern" für eine neue Firewall-Regel; liest den Port
    /// erst beim Klick aus dem Feld und leert es danach wie die alte App.
    fn firewall_rule_button(
        &self,
        id: &'static str,
        label: &str,
        allow: bool,
        port_empty: bool,
        proto: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.weak_entity();
        let port_input = self.firewall_port.clone();
        controls::button(id, label, false, self.privacy_busy || port_empty, move |_, _, cx| {
            let _ = view.update(cx, |this, cx| {
                let port = port_input.read(cx).text().trim().to_owned();
                if port.is_empty() {
                    return;
                }
                this.privacy_action(PrivacyAction::FirewallAddRule(port, proto.clone(), allow), cx);
                port_input.update(cx, |input, cx| input.set_text("", cx));
            });
        })
    }

    /// Detailseite "AdGuard Home" mit den Sichtbarkeitsregeln der alten App
    /// (available/signed_in). Der Dienst wird hier nicht automatisch gestartet.
    fn adguard_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let adguard = self.privacy_state.adguard.clone();
        let mut view = div().flex().flex_col().gap(px(12.));
        if self.privacy_notice.is_some() || self.privacy_error.is_some() {
            view = view.child(self.privacy_feedback());
        }
        // Anmeldung am Panel, solange verfügbar aber nicht angemeldet.
        if adguard.available && !adguard.signed_in {
            let sign_in_view = cx.weak_entity();
            let user_input = self.adguard_user.clone();
            let password_input = self.adguard_password.clone();
            let user_empty = self.adguard_user.read(cx).text().trim().is_empty();
            let sign_in_button = controls::button(
                "adguard-sign-in",
                "Anmelden",
                false,
                self.privacy_busy || user_empty,
                move |_, _, cx| {
                    let _ = sign_in_view.update(cx, |this, cx| {
                        let user = user_input.read(cx).text().trim().to_owned();
                        let password = password_input.read(cx).text().to_owned();
                        if user.is_empty() {
                            return;
                        }
                        // Die konfigurierte Panel-Adresse verwenden, sonst die Standardadresse.
                        let address = {
                            let configured = &this.privacy_state.adguard.address;
                            if configured.is_empty() {
                                privacy::ADGUARD_DEFAULT_ADDRESS.to_owned()
                            } else {
                                configured.clone()
                            }
                        };
                        this.privacy_action(PrivacyAction::AdGuardSignIn(user, password, address), cx);
                    });
                },
            );
            let sign_in_content = div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(self.text_field(&self.adguard_user, None))
                .child(self.text_field(&self.adguard_password, None))
                .child(div().flex().child(sign_in_button))
                .into_any_element();
            view = view.child(controls::card_group(
                Some("AdGuard-Home-Konto"),
                vec![controls::settings_row(
                    Some(self.card_icon("\u{e77b}", PageId::AdGuard)),
                    "An der Oberfläche anmelden",
                    "Benutzer und Kennwort, die AdGuard Home verlangt. Sie werden in mica.conf gemerkt.",
                    None,
                    Some(sign_in_content),
                )
                .into_any_element()],
            ));
        }
        // Dienststatus, solange verfügbar (kein automatischer Start).
        if adguard.available {
            let (status_text, status_color) = if adguard.running {
                ("Läuft", MUTED)
            } else {
                ("Angehalten", ACCENT)
            };
            view = view.child(controls::card_group(
                None,
                vec![controls::settings_row(
                    Some(self.card_icon("\u{ea18}", PageId::AdGuard)),
                    "AdGuard Home",
                    "Der DNS-Auflöser dieses Rechners. Er läuft und startet von selbst mit dem System.",
                    Some(
                        div()
                            .text_size(px(14.))
                            .text_color(status_color)
                            .child(status_text)
                            .into_any_element(),
                    ),
                    None,
                )
                .into_any_element()],
            ));
        }
        if adguard.signed_in {
            // DNS-Server mit voreingestellten Anbietern.
            let save_view = cx.weak_entity();
            let save_primary = self.adguard_primary_dns.clone();
            let save_secondary = self.adguard_secondary_dns.clone();
            let primary_empty = self.adguard_primary_dns.read(cx).text().trim().is_empty();
            let save_button = controls::button(
                "adguard-dns-save",
                "Speichern",
                false,
                self.privacy_busy || primary_empty,
                move |_, _, cx| {
                    let _ = save_view.update(cx, |this, cx| {
                        let primary = save_primary.read(cx).text().trim().to_owned();
                        let secondary = save_secondary.read(cx).text().trim().to_owned();
                        if primary.is_empty() {
                            return;
                        }
                        this.privacy_action(PrivacyAction::AdGuardSetDns(primary, secondary), cx);
                    });
                },
            );
            let dns_content = div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(self.text_field(&self.adguard_primary_dns, None))
                .child(self.text_field(&self.adguard_secondary_dns, None))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .child(save_button)
                        .child(self.adguard_dns_preset_button(
                            "adguard-dns-preset-adguard",
                            "AdGuard DNS",
                            "quic://dns.adguard-dns.com",
                            "quic://dns.adguard-dns.com",
                            cx,
                        ))
                        .child(self.adguard_dns_preset_button(
                            "adguard-dns-preset-cloudflare",
                            "Cloudflare",
                            "tls://1.1.1.1",
                            "tls://1.0.0.1",
                            cx,
                        ))
                        .child(self.adguard_dns_preset_button(
                            "adguard-dns-preset-quad9",
                            "Quad9",
                            "tls://dns.quad9.net",
                            "",
                            cx,
                        )),
                )
                .into_any_element();
            view = view.child(controls::card_group(
                Some("DNS-Server"),
                vec![controls::settings_row(
                    Some(self.card_icon("\u{e774}", PageId::AdGuard)),
                    "Primärer und sekundärer DNS",
                    "Wohin jede Anfrage zuerst geht. Zwei sind empfehlenswert; der zweite wird genutzt, wenn der erste nicht antwortet.",
                    None,
                    Some(dns_content),
                )
                .into_any_element()],
            ));
            // Schutzschalter und Statistik.
            let protection_switch = self.privacy_labeled_switch(
                "adguard-protection",
                "Werbung und Tracker blockieren",
                adguard.protection,
                self.privacy_busy,
                PrivacyAction::AdGuardSetProtection,
                cx,
            );
            let protection_desc = if adguard.protection { "Ein" } else { "Aus" };
            let blocked_percent = if adguard.queries > 0 {
                (1000.0 * adguard.blocked as f64 / adguard.queries as f64).round() / 10.0
            } else {
                0.0
            };
            view = view.child(controls::card_group(
                Some("Schutz"),
                vec![
                    controls::settings_row(
                        Some(self.card_icon("\u{e72e}", PageId::AdGuard)),
                        "Werbung und Tracker blockieren",
                        protection_desc,
                        Some(protection_switch),
                        None,
                    )
                    .into_any_element(),
                    controls::settings_row_height(
                        Some(self.card_icon("\u{e9d9}", PageId::AdGuard)),
                        &format!("{} DNS-Anfragen", adguard.queries),
                        &format!("{} davon wurden blockiert ({} %)", adguard.blocked, blocked_percent),
                        None,
                        None,
                        48.,
                    )
                    .into_any_element(),
                ],
            ));
            // Filterlisten mit Schaltern und Aktualisierung.
            let mut filter_rows: Vec<AnyElement> = Vec::new();
            for filter in &adguard.filters {
                let filter_id = filter.id;
                let switch = self.privacy_labeled_switch(
                    ("adguard-filter", filter_id as usize),
                    &filter.name,
                    filter.enabled,
                    self.privacy_busy,
                    move |on| PrivacyAction::AdGuardSetFilterEnabled(filter_id, on),
                    cx,
                );
                filter_rows.push(
                    controls::settings_row(
                        Some(self.card_icon("\u{e8a5}", PageId::AdGuard)),
                        &filter.name,
                        &format!("{} Regeln", filter.rules),
                        Some(switch),
                        None,
                    )
                    .into_any_element(),
                );
            }
            filter_rows.push(
                controls::settings_row_height(
                    Some(self.card_icon("\u{e895}", PageId::AdGuard)),
                    "Filterlisten aktualisieren",
                    "Die Listenadressen nach den neuesten Regeln fragen",
                    None,
                    None,
                    48.,
                )
                .id("adguard-update-filters")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.privacy_action(PrivacyAction::AdGuardUpdateFilters, cx);
                }))
                .into_any_element(),
            );
            view = view.child(controls::card_group(Some("Filterlisten"), filter_rows));
            // Abmelden.
            view = view.child(controls::card_group(
                Some("Zugehörig"),
                vec![controls::settings_row_height(
                    Some(self.card_icon("\u{e77b}", PageId::AdGuard)),
                    "Abmelden",
                    "Benutzer und Kennwort in mica.conf vergessen",
                    None,
                    None,
                    48.,
                )
                .id("adguard-sign-out")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.privacy_action(PrivacyAction::AdGuardSignOut, cx);
                }))
                .into_any_element()],
            ));
        }
        view
    }

    /// Voreingestellter DNS-Anbieter: setzt die Felder und speichert sofort.
    fn adguard_dns_preset_button(
        &self,
        id: &'static str,
        label: &str,
        primary: &'static str,
        secondary: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.weak_entity();
        let primary_input = self.adguard_primary_dns.clone();
        let secondary_input = self.adguard_secondary_dns.clone();
        controls::button(id, label, false, self.privacy_busy, move |_, _, cx| {
            let _ = view.update(cx, |this, cx| {
                primary_input.update(cx, |input, cx| input.set_text(primary, cx));
                secondary_input.update(cx, |input, cx| input.set_text(secondary, cx));
                this.privacy_action(
                    PrivacyAction::AdGuardSetDns(primary.to_owned(), secondary.to_owned()),
                    cx,
                );
            });
        })
    }

    fn about_view(&self) -> gpui::Div {
        let hostname = self.device_spec("Gerätename");
        let model = self.device_spec("Typ");
        let model = (model != "nicht verfügbar").then_some(model);
        let chassis = assets::themed_icon("computer-laptop")
            .or_else(|| assets::themed_icon("computer"))
            .unwrap_or_else(|| assets::settings_icon(true));
        let rename = controls::button(
            "about-rename-disabled",
            "Diesen PC umbenennen",
            false,
            true,
            |_, _, _| {},
        );
        let header = div()
            .w_full()
            .h(px(84.))
            .flex()
            .items_center()
            .gap(px(16.))
            .child(img(chassis).size(px(64.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(TEXT)
                            .truncate()
                            .child(hostname),
                    )
                    .when_some(model, |column, model| {
                        column.child(
                            div()
                                .text_size(px(14.))
                                .text_color(MUTED)
                                .truncate()
                                .child(model),
                        )
                    }),
            )
            .child(rename);
        let mut view = div().flex().flex_col().gap(px(12.)).child(header);
        view = view.child(controls::muted(
            "Der Hostname kann in dieser App noch nicht geändert werden; es ist kein privilegierter Umbenennen-Dialog angebunden.",
        ));
        view = view.child(self.section_title("Gerätespezifikationen"));
        view = view.child(controls::card_group(
            None,
            self.info
                .device_specs
                .iter()
                .map(|(label, value)| self.key_value(label, value).into_any_element())
                .collect(),
        ));
        view = view.child(self.section_title("Systemspezifikationen"));
        view = view.child(controls::card_group(
            None,
            self.info
                .system_specs
                .iter()
                .map(|(label, value)| self.key_value(label, value).into_any_element())
                .collect(),
        ));
        view.child(controls::muted("Ein Fork von Vela-Desktop"))
    }

    fn installed_apps_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().w_full().flex().flex_col().gap(px(12.));
        if let Some(feedback) = self.apps_feedback() {
            view = view.child(feedback);
        }
        if let Some(gate) = self.apps_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        let query = self.apps_query.read(cx).text().trim().to_owned();
        // Wie die alte InstalledAppsPage: System-Apps (base/mica) bleiben
        // außerhalb der Liste.
        let results = self.apps_catalog.search(&query, true);
        let count = results.len();
        let count_text = if count == 1 {
            "1 App gefunden".to_owned()
        } else {
            format!("{count} Apps gefunden")
        };
        // Suchzeile wie in der alten App: TextBox links, Zähler rechts.
        view = view.child(
            div()
                .w_full()
                .h(px(44.))
                .flex()
                .items_center()
                .gap(px(12.))
                .child(self.text_field(&self.apps_query, Some(360.)))
                .child(div().flex_1())
                .child(
                    div()
                        .flex_none()
                        .text_size(px(13.))
                        .text_color(MUTED)
                        .child(count_text),
                ),
        );
        // Ehrlicher neutraler Hinweis: Es gibt keinen Executor für die
        // Deinstallation; es wird niemals ein Erfolg vorgetäuscht.
        view = view.child(
            div()
                .w_full()
                .text_size(px(12.))
                .text_color(TERTIARY)
                .whitespace_normal()
                .child(
                    "Deinstallieren ist in dieser App noch nicht angebunden; die Schaltflächen bleiben deaktiviert. Der geprüfte Grund steht unter jedem Eintrag.",
                ),
        );
        for (index, entry) in results.iter().enumerate() {
            let reason = match self.apps_uninstall.get(&entry.id) {
                Some(inspection) if inspection.can_uninstall => format!(
                    "{} Das Ausführen ist in dieser App nicht angebunden.",
                    inspection.reason
                ),
                Some(inspection) => inspection.reason.clone(),
                None => "Wird geprüft …".to_owned(),
            };
            let button =
                controls::button(("app-uninstall", index), "Deinstallieren", false, true, |_, _, _| {});
            view = view.child(
                div()
                    .w_full()
                    .rounded(px(6.))
                    .bg(CARD)
                    .border_1()
                    .border_color(BORDER)
                    .child(controls::settings_row(
                        Some(self.app_icon(&entry.icon)),
                        &entry.name,
                        &entry.comment,
                        Some(button),
                        Some(controls::muted(&reason)),
                    )),
            );
        }
        view
    }

    fn default_apps_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().w_full().flex().flex_col().gap(px(12.));
        if let Some(feedback) = self.apps_feedback() {
            view = view.child(feedback);
        }
        if let Some(gate) = self.apps_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        // Intro wie in der alten DefaultAppsPage.
        view = view.child(
            div()
                .w_full()
                .text_size(px(13.))
                .text_color(MUTED)
                .whitespace_normal()
                .child(
                    "Wählen Sie die Apps aus, mit denen Webseiten, E-Mails, Musik, Videos, Fotos, PDFs und andere Dateien geöffnet werden. Ihre Auswahl gilt für jede App.",
                ),
        );
        // Ehrlicher neutraler Hinweis zu den deaktivierten Auswahlfeldern.
        view = view.child(
            div()
                .w_full()
                .text_size(px(12.))
                .text_color(TERTIARY)
                .whitespace_normal()
                .child(
                    "Das Ändern der Standard-Apps ist in dieser App noch nicht angebunden; angezeigt wird der gelesene Stand aus den mimeapps.list-Dateien.",
                ),
        );
        // --- ein bestimmter Datei- oder Linktyp ---
        let typed = self.default_type_query.read(cx).text().trim().to_owned();
        let mut type_rows: Vec<AnyElement> = vec![
            controls::settings_row(
                Some(self.app_icon("search")),
                "Dateityp oder Linktyp",
                "Zum Beispiel .pdf, .mp3, .mkv oder mailto",
                Some(self.text_field(&self.default_type_query, Some(220.))),
                None,
            )
            .into_any_element(),
        ];
        if !typed.is_empty() {
            let result =
                apps::lookup(&self.apps_catalog, &self.apps_mime_apps, &self.apps_mime_db, &typed);
            if result.found {
                let value = match &result.current {
                    Some(current) => current.name.clone(),
                    None if result.candidates.is_empty() => "Keine App öffnet es".to_owned(),
                    None => "Bitte wählen Sie …".to_owned(),
                };
                let description = if result.patterns.is_empty() {
                    result.mime.clone()
                } else {
                    format!("{} · {}", result.patterns, result.mime)
                };
                type_rows.push(
                    controls::settings_row(
                        Some(self.app_icon(&result.icon)),
                        &result.label,
                        &description,
                        Some(self.disabled_choice_display("default-type-choice".to_owned(), &value)),
                        None,
                    )
                    .into_any_element(),
                );
            } else {
                type_rows.push(
                    controls::settings_row(
                        Some(self.app_icon("dialog-information")),
                        &format!("Kein Typ für «{typed}» gefunden"),
                        "Versuchen Sie die Dateiendung (.pdf) oder den Namen eines Linktyps (mailto, https).",
                        None,
                        None,
                    )
                    .into_any_element(),
                );
            }
        }
        view = view.child(controls::card_group(
            Some("Standard für einen Dateityp oder Linktyp festlegen"),
            type_rows,
        ));
        // --- die 15 häufigen Verwendungen ---
        let mut category_rows: Vec<AnyElement> = Vec::new();
        for (index, category) in self.apps_categories.iter().enumerate() {
            let (icon, description, value) = match &category.current {
                Some(current) => (
                    if current.icon.is_empty() {
                        category.icon.to_owned()
                    } else {
                        current.icon.clone()
                    },
                    current.name.clone(),
                    current.name.clone(),
                ),
                None => (
                    category.icon.to_owned(),
                    if category.candidates.is_empty() {
                        "Keine installierte App öffnet es".to_owned()
                    } else {
                        "Keine App ausgewählt".to_owned()
                    },
                    if category.candidates.is_empty() {
                        "Keine App öffnet es".to_owned()
                    } else {
                        "Bitte wählen Sie …".to_owned()
                    },
                ),
            };
            category_rows.push(
                controls::settings_row(
                    Some(self.app_icon(&icon)),
                    category.label,
                    &description,
                    Some(self.disabled_choice_display(format!("default-category-{index}"), &value)),
                    None,
                )
                .into_any_element(),
            );
        }
        view = view.child(controls::card_group(Some("Übliche Anwendungen"), category_rows));
        // --- die Apps einzeln (Navigation zu App-Details) ---
        let filter = self.default_app_filter.read(cx).text().trim().to_owned();
        let app_list = apps::apps_with_types(&self.apps_catalog, &filter);
        let mut app_rows: Vec<AnyElement> = vec![
            div()
                .w_full()
                .h(px(44.))
                .px(px(16.))
                .flex()
                .items_center()
                .child(self.text_field(&self.default_app_filter, Some(360.)))
                .into_any_element(),
        ];
        for (index, app) in app_list.iter().enumerate() {
            let description = if app.count == 1 {
                "Öffnet 1 Datei- oder Linktyp".to_owned()
            } else {
                format!("Öffnet {} Datei- und Linktypen", app.count)
            };
            let app_id = app.id.clone();
            app_rows.push(
                controls::settings_row(
                    Some(self.app_icon(&app.icon)),
                    &app.name,
                    &description,
                    Some(controls::chevron()),
                    None,
                )
                .id(("default-app-entry", index))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.selected_app = Some(app_id.clone());
                    this.navigate(PageId::DefaultApp, window, cx);
                }))
                .into_any_element(),
            );
        }
        view = view.child(controls::card_group(Some("Apps"), app_rows));
        view
    }

    fn default_app_view(&self, _cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().w_full().flex().flex_col().gap(px(12.));
        if let Some(feedback) = self.apps_feedback() {
            view = view.child(feedback);
        }
        if let Some(gate) = self.apps_gate() {
            return view.child(controls::card_group(None, vec![gate]));
        }
        let Some(app_id) = self.selected_app.clone() else {
            return view.child(controls::card_group(
                None,
                vec![controls::settings_row(
                    None,
                    "Keine App ausgewählt",
                    "Wählen Sie auf der Seite Standard-Apps eine App aus der Liste aus.",
                    None,
                    None,
                )
                .into_any_element()],
            ));
        };
        let Some(entry) = self.apps_catalog.find(&app_id).cloned() else {
            return view.child(controls::card_group(
                None,
                vec![controls::settings_row(
                    None,
                    "App nicht gefunden",
                    "Die ausgewählte App ist nicht mehr installiert. Gehen Sie zurück zu Standard-Apps und wählen Sie eine andere App.",
                    None,
                    None,
                )
                .into_any_element()],
            ));
        };
        let types =
            apps::types_of(&self.apps_catalog, &self.apps_mime_apps, &self.apps_mime_db, &app_id);
        let all_default = !types.is_empty() && types.iter().all(|info| info.is_default);
        let description = if all_default {
            "Standard-App für alle Datei- und Linktypen, die sie öffnen kann".to_owned()
        } else {
            "Als Standard-App für alle Datei- und Linktypen festlegen, die sie öffnen kann"
                .to_owned()
        };
        // Deaktiviert, ehrlich: build_set_default_*/apply_config_edit werden
        // von der UI nicht aufgerufen (keine Schreibzugriffe auf die echte
        // mimeapps.list).
        let set_all = controls::button(
            "default-app-set-all",
            "Als Standard festlegen",
            true,
            true,
            |_, _, _| {},
        );
        view = view.child(
            div()
                .w_full()
                .rounded(px(6.))
                .bg(CARD)
                .border_1()
                .border_color(BORDER)
                .child(controls::settings_row(
                    Some(self.app_icon(&entry.icon)),
                    &entry.name,
                    &description,
                    Some(set_all),
                    Some(controls::muted(
                        "Das Festlegen der Standard-App ist in dieser App noch nicht angebunden; angezeigt wird der gelesene Stand.",
                    )),
                )),
        );
        let mut rows: Vec<AnyElement> = Vec::new();
        for (index, info) in types.iter().enumerate() {
            let mut description = String::new();
            if !info.patterns.is_empty() {
                description.push_str(&info.patterns);
                description.push_str(" · ");
            }
            if info.is_default {
                description.push_str("Öffnet mit dieser App");
            } else if let Some(current) = &info.current {
                description.push_str(&format!("Öffnet derzeit mit {}", current.name));
            } else {
                description.push_str("Keine Standard-App");
            }
            let trailing = if info.is_default {
                None
            } else {
                Some(controls::button(
                    ("default-app-use", index),
                    "Diese App verwenden",
                    false,
                    true,
                    |_, _, _| {},
                ))
            };
            rows.push(
                controls::settings_row(
                    Some(self.app_icon(&info.icon)),
                    &info.label,
                    &description,
                    trailing,
                    None,
                )
                .into_any_element(),
            );
        }
        if rows.is_empty() {
            rows.push(
                controls::settings_row(
                    None,
                    "Keine Datei- oder Linktypen",
                    "Diese App deklariert keine MIME-Typen in ihrer Desktop-Datei.",
                    None,
                    None,
                )
                .into_any_element(),
            );
        }
        view = view.child(controls::card_group(Some("Datei- und Linktypen"), rows));
        view
    }

    fn detail_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = div().flex().flex_col().gap(px(12.));
        let description = detail_description(self.current);
        if !description.is_empty() && !preferences_page(self.current) {
            view = view.child(
                div()
                    .text_size(px(13.))
                    .text_color(MUTED)
                    .whitespace_normal()
                    .child(description),
            );
        }
        match self.current {
            PageId::Display => view = view.child(self.display_controls(cx)),
            PageId::Personalization => view = view.child(self.personalization_view(cx)),
            PageId::Background => view = view.child(self.background_view(cx)),
            PageId::Colors => view = view.child(self.colors_view(cx)),
            PageId::Gaming => view = view.child(self.gaming_view()),
            PageId::NightLight => view = view.child(self.night_light_view(cx)),
            PageId::Sound => view = view.child(self.sound_view(cx)),
            PageId::SoundDevice => view = view.child(self.sound_device_view(cx)),
            PageId::VolumeMixer => view = view.child(self.volume_mixer_view(cx)),
            PageId::Notifications => view = view.child(self.notifications_view(cx)),
            PageId::Focus => view = view.child(self.focus_view(cx)),
            PageId::Power => view = view.child(self.power_view(cx)),
            PageId::Storage => view = view.child(self.storage_view(cx)),
            PageId::Nearby => view = view.child(self.nearby_view()),
            PageId::Clipboard => view = view.child(self.clipboard_view(cx)),
            PageId::CredentialSetup => view = view.child(self.credential_view(cx)),
            PageId::Mouse => view = view.child(self.mouse_view(cx)),
            PageId::Touchpad => view = view.child(self.touchpad_view(cx)),
            PageId::Accessibility => view = view.child(self.accessibility_view(cx)),
            PageId::Taskbar => view = view.child(self.taskbar_view(cx)),
            PageId::DateTime => view = view.child(self.datetime_view(cx)),
            PageId::TimeLanguage => view = view.child(self.time_language_view(cx)),
            PageId::Keyboard => view = view.child(self.keyboard_view(cx)),
            PageId::KeyboardLayouts => view = view.child(self.keyboard_layouts_view(cx)),
            PageId::KeyboardTyping => view = view.child(self.keyboard_typing_view(cx)),
            PageId::Bluetooth | PageId::BluetoothDevices => view = view.child(self.bluetooth_controls(cx)),
            PageId::Network => view = view.child(self.network_controls(cx)),
            PageId::Ethernet => view = view.child(self.ethernet_controls(cx)),
            PageId::Privacy => view = view.child(self.privacy_view(cx)),
            PageId::Virus => view = view.child(self.virus_view(cx)),
            PageId::Firewall => view = view.child(self.firewall_view(cx)),
            PageId::AdGuard => view = view.child(self.adguard_view(cx)),
            PageId::Updates => view = view.child(self.updates_controls(cx)),
            PageId::Accounts => view = view.child(self.accounts_view(cx)),
            PageId::InstalledApps => view = view.child(self.installed_apps_view(cx)),
            PageId::DefaultApps => view = view.child(self.default_apps_view(cx)),
            PageId::DefaultApp => view = view.child(self.default_app_view(cx)),
            PageId::About => view = view.child(self.about_view()),
            _ => {}
        }
        for (index, item) in info_items(self.current)
            .into_iter()
            .filter(|item| self.info.has_touchpad || item.target != Some(PageId::Touchpad))
            .enumerate()
        {
            if item.glyph.is_empty() {
                view = view.child(
                    div()
                        .w_full()
                        .px(px(16.))
                        .py(px(12.))
                        .text_size(px(13.))
                        .text_color(MUTED)
                        .whitespace_normal()
                        .child(item.description),
                );
                continue;
            }
            let element = if let Some(target) = item.target {
                let card = Card {
                    target,
                    title: item.title,
                    description: item.description,
                    glyph: item.glyph,
                    keywords: "",
                };
                self.card_view(&card, index, cx).into_any_element()
            } else {
                self.info_card(item.title, item.description, item.glyph, self.current).into_any_element()
            };
            view = view.child(element);
        }
        view
    }

    fn page_header(&self, cx: &mut Context<Self>) -> gpui::Div {
        // QML zeigt den vollständigen Brotkrumenpfad, nicht nur den direkten
        // Elternknoten (wichtig z. B. System › Anzeige › Nachtlicht).
        let mut ancestors = Vec::new();
        let mut cursor = self.current.parent();
        while let Some(page) = cursor {
            ancestors.push(page);
            cursor = page.parent();
        }
        ancestors.reverse();
        let mut row = div()
            .mb(px(20.))
            .w_full()
            .flex()
            .items_center()
            .gap(px(12.));
        for (index, parent) in ancestors.iter().copied().enumerate() {
            let id = if index + 1 == ancestors.len() {
                "crumb-parent".to_owned()
            } else {
                format!("crumb-ancestor-{parent:?}")
            };
            row = row
                .child(
                    div()
                        .id(id)
                        .flex_none()
                        .text_size(px(28.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(TERTIARY)
                        .hover(|style| style.text_color(MUTED))
                        .child(parent.heading())
                        .on_click(cx.listener(move |this, _, window, cx| this.navigate(parent, window, cx))),
                )
                .child(div().flex_none().text_size(px(24.)).text_color(TERTIARY).child("›"));
        }
        row.child(
            div()
                .flex_1()
                .min_w_0()
                .whitespace_nowrap()
                .truncate()
                .text_size(px(28.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(TEXT)
                // App-Details trägt wie in der alten App den Namen der
                // ausgewählten App als Seitenkopf.
                .child(self.page_heading()),
        )
    }

    /// Der Kopf der aktuellen Seite; bei App-Details der Name der App.
    fn page_heading(&self) -> String {
        if self.current == PageId::DefaultApp {
            if let Some(name) = self
                .selected_app
                .as_deref()
                .and_then(|id| self.apps_catalog.find(id))
                .map(|entry| entry.name.clone())
            {
                return name;
            }
        }
        self.current.heading().to_owned()
    }

    fn page_content(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let mut content = div()
            .id("page-scroll")
            .size_full()
            .overflow_y_scroll()
            .pl(px(20.))
            .pr(px(24.))
            // Keep page headings at their previous root Y below the 48 px row.
            .pt(px(4.))
            .flex()
            .flex_col()
            .gap(px(4.));
        content = content.child(self.page_header(cx));
        if self.current == PageId::System {
            content = content.child(self.device_cards(cx));
        }
        if self.current == PageId::Personalization && self.prefs_loaded {
            content = content.child(self.personalization_preview());
        }
        if let Some(note) = self.current.module_note() {
            // Keine gelben Hinweisbanner: Auch eine noch fehlende Teilfunktion
            // wird als neutraler Text angezeigt, nicht als Warnfläche.
            content = content.child(
                div()
                    .w_full()
                    .px(px(16.))
                    .py(px(8.))
                    .text_color(TERTIARY)
                    .text_size(px(12.))
                    .whitespace_normal()
                    .child(note),
            );
        }
        if let Some(error) = &self.last_error {
            content = content.child(
                div()
                    .w_full()
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(6.))
                    .bg(ERROR_BG)
                    .text_color(ERROR_TEXT)
                    .text_size(px(12.))
                    .whitespace_normal()
                    .child(error.clone()),
            );
        }
        if let Some(error) = &self.prefs_error {
            content = content.child(
                div()
                    .w_full()
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(6.))
                    .bg(ERROR_BG)
                    .text_color(ERROR_TEXT)
                    .text_size(px(12.))
                    .whitespace_normal()
                    .child(error.clone()),
            );
        }
        if let Some(notice) = &self.prefs_notice {
            content = content.child(
                div()
                    .w_full()
                    .px(px(16.))
                    .py(px(8.))
                    .text_color(MUTED)
                    .text_size(px(12.))
                    .whitespace_normal()
                    .child(notice.clone()),
            );
        }
        if !self.info.errors.is_empty() {
            content = content.child(
                div()
                    .w_full()
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(6.))
                    .bg(ERROR_BG)
                    .text_color(ERROR_TEXT)
                    .text_size(px(12.))
                    .whitespace_normal()
                    .child(self.info.errors.join("\n")),
            );
        }
        // Die alte Tastaturseite enthält ihre Layouts und Wiederholung direkt,
        // keine zusätzlichen Linkkarten. Die Karten bleiben über all_cards()
        // für die Suche erhalten.
        let mut page_cards = if matches!(
            self.current,
            PageId::Keyboard | PageId::Sound | PageId::Display | PageId::Personalization
        ) {
            // Display rendert seine bisherigen Karten selbst am Ende der
            // Live-Gruppen, damit "Zugehörige Einstellungen" zuletzt kommt.
            Vec::new()
        } else {
            cards(self.current).to_vec()
        };
        let children: Vec<PageId> = if matches!(
            self.current,
            PageId::System
                | PageId::Bluetooth
                | PageId::Network
                | PageId::Privacy
                | PageId::Keyboard
                | PageId::Sound
                // Standard-Apps rendert seine App-Liste live; die Detailseite
                // wird über die Listeneinträge erreicht, nicht über eine Karte.
                | PageId::DefaultApps
                | PageId::Display
                | PageId::Personalization
        ) {
            // Die Sicherheitsübersicht zeigt ihre Unterseiten als live Kacheln,
            // nicht als automatische Karten.
            Vec::new()
        } else {
            PageId::children(self.current).collect()
        };
        for child in children {
            if !page_cards.iter().any(|card| card.target == child) {
                page_cards.push(Card {
                    target: child,
                    title: child.title(),
                    description: detail_description(child),
                    glyph: "@nav",
                    keywords: "",
                });
            }
        }
        if !self.info.has_touchpad {
            page_cards.retain(|card| card.target != PageId::Touchpad);
        }
        let has_live_detail = matches!(
            self.current,
            PageId::Display
                | PageId::Personalization
                | PageId::Background
                | PageId::Colors
                | PageId::Gaming
                | PageId::NightLight
                | PageId::Sound
                | PageId::SoundDevice
                | PageId::VolumeMixer
                | PageId::Notifications
                | PageId::Focus
                | PageId::Power
                | PageId::Storage
                | PageId::Nearby
                | PageId::Clipboard
                | PageId::CredentialSetup
                | PageId::Mouse
                | PageId::Touchpad
                | PageId::Accessibility
                | PageId::Taskbar
                | PageId::DateTime
                | PageId::TimeLanguage
                | PageId::Keyboard
                | PageId::KeyboardLayouts
                | PageId::KeyboardTyping
                | PageId::Bluetooth
                | PageId::BluetoothDevices
                | PageId::Network
                | PageId::Ethernet
                | PageId::Privacy
                | PageId::Virus
                | PageId::Firewall
                | PageId::AdGuard
                | PageId::Updates
                | PageId::Accounts
                | PageId::InstalledApps
                | PageId::DefaultApps
                | PageId::DefaultApp
                | PageId::About
        );
        let has_detail = page_cards.is_empty() || has_live_detail || !info_items(self.current).is_empty();
        if self.current == PageId::TimeLanguage && has_detail && !page_cards.is_empty() {
            content = content.child(self.card_view(&page_cards[0], 0, cx));
            content = content.child(self.detail_view(cx));
            content = content.children(
                page_cards
                    .iter()
                    .enumerate()
                    .skip(1)
                    .map(|(index, card)| self.card_view(card, index, cx)),
            );
        } else {
            let detail_first = matches!(self.current, PageId::Keyboard | PageId::DefaultApps);
            if detail_first && has_detail {
                content = content.child(self.detail_view(cx));
            }
            if !page_cards.is_empty() {
                content = content.children(
                    page_cards
                        .iter()
                        .enumerate()
                        .map(|(index, card)| self.card_view(card, index, cx)),
                );
            }
            if !detail_first && has_detail {
                content = content.child(self.detail_view(cx));
            }
        }
        content
    }

    fn search_content(&self, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let hits = self.hits(cx);
        div()
            .absolute()
            // Six pixels below the centered 32 px search pill (row Y 8..40).
            .top(px(46.))
            .left(px(0.))
            .right(px(0.))
            .flex()
            .justify_center()
            .child(
                div()
                    .id("search-flyout")
                    .flex_none()
                    .w(px(self.search_width(window)))
                    .max_h(px(328.))
                    .overflow_y_scroll()
                    .p(px(4.))
                    .rounded(px(8.))
                    .bg(FLYOUT)
                    .border_1()
                    .border_color(rgba_const(0x00000066))
                    .flex()
                    .flex_col()
                    .children(
                        hits.iter()
                            .take(8)
                            .enumerate()
                            .map(|(index, hit)| {
                                let target = hit.target;
                                div()
                                    .id(("search-hit", index))
                                    .w_full()
                                    .h(px(40.))
                                    .pl(px(10.))
                                    .pr(px(8.))
                                    .rounded(px(4.))
                                    .flex()
                                    .items_center()
                                    .gap(px(12.))
                                    .hover(|style| style.bg(CARD_HOVER))
                                    .child(
                                        if hit.navigation {
                                            img(assets::nav_image(target, 18.0, self.image_scale)).size(px(18.)).into_any_element()
                                        } else {
                                            self.card_icon(hit.glyph, target)
                                        },
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(14.))
                                            .text_color(TEXT)
                                            .child(hit.title.clone()),
                                    )
                                    .on_click(cx.listener(move |this, _, window, cx| this.navigate(target, window, cx)))
                            }),
                    ),
            )
    }
}

impl Render for SettingsApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.image_scale = window.scale_factor();
        let searching = !self.query(cx).is_empty();
        let search_focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let has_hits = searching && !self.hits(cx).is_empty();
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(BG)
            .text_color(TEXT)
            .child(self.top_bar(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .child(self.sidebar(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(self.page_content(cx)),
                    ),
            )
            .when(searching && search_focused && has_hits, |root| {
                root.child(self.search_content(window, cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ACCENT_COLORS, external_interval, format_refresh_rate, format_scale, german_datetime_text,
        hex_color, preferences_page,
    };
    use crate::{PageId, updates};

    #[test]
    fn datetime_clock_uses_german_date_and_local_offset() {
        let unix = updates::days_from_civil(2026, 12, 30) * 86_400 + 12 * 3_600 + 18 * 60;
        assert_eq!(
            german_datetime_text(unix, 3_600),
            (
                "13:18".to_owned(),
                "Mittwoch 30 Dezember 2026".to_owned()
            )
        );
        assert_eq!(
            german_datetime_text(0, 0),
            ("00:00".to_owned(), "Donnerstag 1 Januar 1970".to_owned())
        );
    }

    #[test]
    fn accent_colors_are_complete_unique_and_safely_parsed() {
        assert_eq!(ACCENT_COLORS.len(), 48);
        let unique = ACCENT_COLORS.iter().collect::<std::collections::HashSet<_>>();
        assert_eq!(unique.len(), ACCENT_COLORS.len());
        let color = hex_color("#5b8cff").unwrap();
        assert!((color.r - 0x5b as f32 / 255.0).abs() < 0.0001);
        assert!((color.g - 0x8c as f32 / 255.0).abs() < 0.0001);
        assert!((color.b - 1.0).abs() < 0.0001);
        assert!(hex_color("red").is_none());
        assert!(hex_color("#12xz90").is_none());
        assert!(hex_color("#ä0000").is_none());
    }

    #[test]
    fn external_refresh_excludes_update_checks_and_audio_pages() {
        assert_eq!(external_interval(PageId::Notifications), Some(1));
        assert_eq!(external_interval(PageId::Personalization), Some(1));
        assert_eq!(external_interval(PageId::Background), Some(1));
        assert_eq!(external_interval(PageId::Colors), Some(1));
        assert!(preferences_page(PageId::NightLight));
        assert!(preferences_page(PageId::Display));
        assert_eq!(format_scale(1.0), "100%");
        assert_eq!(format_refresh_rate(74_968), "74,97 Hz");
        assert_eq!(external_interval(PageId::Bluetooth), Some(3));
        assert_eq!(external_interval(PageId::Display), Some(5));
        assert_eq!(external_interval(PageId::Gaming), Some(10));
        assert_eq!(external_interval(PageId::InstalledApps), Some(30));
        assert_eq!(external_interval(PageId::Updates), None);
        assert_eq!(external_interval(PageId::Virus), Some(10));
        assert_eq!(external_interval(PageId::Sound), None);
        assert_eq!(external_interval(PageId::System), None);
    }

    /// Lesender Smoke-Test der Apps-Verdrahtung: Katalog, MIME-Daten und die
    /// 15 Kategorien werden wirklich geladen. Schreibt nichts und deinstalliert
    /// nichts; auf Systemen ohne Desktop-Anwendungen wird übersprungen.
    #[test]
    fn apps_snapshot_loads_catalog_and_categories() {
        if !std::path::Path::new("/usr/share/applications").is_dir() {
            return;
        }
        let snapshot = super::apps_snapshot();
        assert!(!snapshot.catalog.entries.is_empty());
        assert_eq!(snapshot.categories.len(), 15);
        assert!(snapshot.categories.iter().all(|category| !category.key.is_empty()));
        // Die Suche der Installed-Apps-Seite findet die geladenen Einträge.
        assert!(!snapshot.catalog.search("", true).is_empty());
    }
}
