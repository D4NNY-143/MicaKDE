//! Apps-Backend: Port der alten App (QML/C++) für die Seiten **Apps**,
//! **Installierte Apps**, **Standard-Apps** und **App-Details**.
//!
//! Vorlagen:
//! - `shell/src/appmodel.cpp`/`appmodel.h` — App-Katalog aus .desktop-Dateien,
//!   Suche, System-App-Filter (pacman), Helper-App-Filter
//! - `shell/src/mimeapps.h` — mimeapps.list lesen/schreiben (freedesktop-Spec)
//! - `settings/src/defaultapps.cpp`/`defaultapps.h` — 15 Kategorien, Kandidaten,
//!   Typ-/Link-Suche, Typen pro App
//! - `shell/src/systemactions.cpp` — `canUninstall`/`uninstall` (hier nur als
//!   geprüfter Command-Builder, niemals ausgeführt)
//! - `qml/pages/AppsPage.qml`, `InstalledAppsPage.qml`, `DefaultAppsPage.qml`,
//!   `DefaultAppPage.qml` — die Daten, die die Seiten brauchen
//!
//! ## Lesen (implementiert, mit Größen- und Parser-Limits)
//!
//! - `.desktop`-Dateien aus `/usr/share/applications`,
//!   `~/.local/share/applications` und den weiteren XDG-Datenverzeichnissen
//!   ([`AppCatalog::load`])
//! - `mimeinfo.cache` aus denselben Verzeichnissen ([`MimeInfoCache::load`])
//! - `mimeapps.list` aus den XDG-Konfigurationsverzeichnissen
//!   ([`MimeApps::load`])
//! - `/usr/share/mime/globs2`, `aliases`, `subclasses` für die MIME-Auflösung
//!   ([`MimeDb::load`])
//!
//! ## Schreiben (nur Code, niemals gegen echte Konfiguration ausgeführt)
//!
//! - [`build_set_default_ops`], [`build_set_default_for_type_ops`],
//!   [`build_set_default_for_all_ops`] erzeugen die atomaren
//!   mimeapps.list-Änderungen als Datenstruktur ([`ConfigEdit`]).
//!   [`apply_config_edit`] führt sie aus — **nur in Tests mit
//!   Temporärverzeichnissen aufrufen**, niemals gegen die echte
//!   `~/.config/mimeapps.list`.
//! - [`build_uninstall_argv`] baut das geprüfte `sudo -n <absoluter-pacman>`-
//!   argv. Es wird **niemals ausgeführt**; kein pkexec, kein run0, keine
//!   Shell.
//!
//! ## Bewusst nicht portiert
//!
//! - Starten von Apps (`launch*`): Die GPUI-App startet keine Apps.
//! - `QFileSystemWatcher`/`QTimer`-Reload-Logik: Katalog-Aktualisierung ist
//!   ein späterer Integrations-Schritt.
//! - Flatpak-/Discover-/apt/dnf/zypper-Zweige beim Deinstallieren: Dieses
//!   System ist pacman; nur der pacman-Pfad wird als argv gebaut.
//! - `QMimeDatabase`: Ersetzt durch das direkte Lesen der shared-mime-info-
//!   Dateien (`globs2`, `aliases`, `subclasses`) und eine eingebaute
//!   Label/Icon-Tabelle für die Kategorien-Typen.

#![allow(dead_code)] // Vollständige Backend-API; die UI-Integration folgt in page waves.

use std::{
    collections::{HashMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

// ---------------------------------------------------------------------------
// Limits (Größen- und Parser-Caps)
// ---------------------------------------------------------------------------

/// Maximale Größe einer einzelnen .desktop-Datei (256 KiB).
const MAX_DESKTOP_FILE_BYTES: u64 = 256 * 1024;
/// Maximale Länge einer einzelnen Zeile in einer .desktop-Datei.
const MAX_DESKTOP_LINE_LEN: usize = 8 * 1024;
/// Maximale Anzahl Einträge im App-Katalog.
const MAX_CATALOG_ENTRIES: usize = 20_000;
/// Maximale Größe einer mimeinfo.cache (16 MiB).
const MAX_MIMEINFO_CACHE_BYTES: u64 = 16 * 1024 * 1024;
/// Maximale Anzahl Zeilen in einer mimeinfo.cache.
const MAX_MIMEINFO_CACHE_LINES: usize = 200_000;
/// Maximale Größe einer mimeapps.list (1 MiB).
const MAX_MIMEAPPS_LIST_BYTES: u64 = 1024 * 1024;
/// Maximale Anzahl Zeilen in einer mimeapps.list.
const MAX_MIMEAPPS_LIST_LINES: usize = 50_000;
/// Maximale Größe der MIME-Datenbank-Dateien (globs2, aliases, subclasses).
const MAX_MIME_DB_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// Maximale Anzahl Einträge in der MIME-Datenbank pro Datei.
const MAX_MIME_DB_ENTRIES: usize = 200_000;

// ---------------------------------------------------------------------------
// Datenstrukturen
// ---------------------------------------------------------------------------

/// Ein installierter Desktop-Eintrag (Port von `AppModel::Entry`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopApp {
    /// Die Menü-ID, z.B. `org.kde.dolphin.desktop` (Unterordner mit `-`).
    pub id: String,
    /// Der absolute Pfad der .desktop-Datei.
    pub path: PathBuf,
    pub name: String,
    pub generic_name: String,
    pub comment: String,
    pub keywords: String,
    pub icon: String,
    /// Exec ohne Feldcodes (%f, %u …) — zum Suchen.
    pub exec: String,
    /// Exec mit Feldcodes — Original.
    pub raw_exec: String,
    /// Die deklarierten MIME-Typen (MimeType=).
    pub mime_types: Vec<String>,
    /// Die freedesktop-Kategorien (Categories=).
    pub categories: Vec<String>,
    pub terminal: bool,
    /// Ob pacman die Datei als abhängig von `base`/`mica` einstuft.
    pub is_system: bool,
}

/// Der geladene App-Katalog (Port von `AppModel`).
#[derive(Clone, Debug, Default)]
pub struct AppCatalog {
    /// Alle Einträge, nach Name sortiert (case-insensitiv, numerisch).
    pub entries: Vec<DesktopApp>,
    /// Fehler beim Laden einzelner Dateien (honest errors).
    pub errors: Vec<String>,
}

/// Kompakte App-Info für Kandidatenlisten (Port von `DefaultApps::appInfo`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppInfo {
    pub id: String,
    pub name: String,
    pub icon: String,
}

/// Eine der 15 Standard-App-Kategorien mit aktueller Auswahl und Kandidaten.
#[derive(Clone, Debug)]
pub struct CategoryInfo {
    pub key: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub current: Option<AppInfo>,
    pub candidates: Vec<AppInfo>,
}

/// Beschreibung eines MIME-Typs (Port von `describe()` in defaultapps.cpp).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypeDescription {
    pub mime: String,
    pub label: String,
    pub patterns: String,
    pub icon: String,
}

/// Ein Typ aus der Sicht einer App (Port von `DefaultApps::typesOf`).
#[derive(Clone, Debug)]
pub struct TypeInfo {
    pub mime: String,
    pub label: String,
    pub patterns: String,
    pub icon: String,
    pub is_default: bool,
    pub current: Option<AppInfo>,
}

/// Ergebnis der Typ-/Link-Suche (Port von `DefaultApps::lookup`).
#[derive(Clone, Debug, Default)]
pub struct LookupResult {
    pub found: bool,
    pub mime: String,
    pub label: String,
    pub patterns: String,
    pub icon: String,
    pub current: Option<AppInfo>,
    pub candidates: Vec<AppInfo>,
}

/// Eine App mit der Anzahl ihrer deklarierten Typen (Port von `DefaultApps::apps`).
#[derive(Clone, Debug)]
pub struct AppTypeCount {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub count: usize,
}

/// Ergebnis der Deinstallations-Prüfung (Port von `SystemActions::canUninstall`).
#[derive(Clone, Debug)]
pub struct UninstallInspection {
    pub desktop_file: String,
    pub can_uninstall: bool,
    /// Deutscher Grund, warum (nicht) deinstalliert werden kann.
    pub reason: String,
    /// Das zugehörige pacman-Paket, falls bekannt.
    pub package: Option<String>,
    /// Das gebaute argv für `sudo -n <pacman> -Rs <paket>` (nie ausgeführt).
    pub argv: Option<Vec<String>>,
}

/// Eine atomare Änderung an einer mimeapps.list (Write-API, nur Code).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigEdit {
    /// Zieldatei (im echten Betrieb `~/.config/mimeapps.list` o.ä.).
    pub path: PathBuf,
    /// Gruppe, z.B. `Default Applications`.
    pub group: String,
    /// Zu setzende Schlüssel (key, value).
    pub keys: Vec<(String, String)>,
    /// Nur vorhandene Schlüssel ändern (für `<desktop>-mimeapps.list`).
    pub only_existing: bool,
}

// ---------------------------------------------------------------------------
// Desktop-Entry-Parsing (Port von parseDesktopFile in appmodel.cpp)
// ---------------------------------------------------------------------------

/// Entfernt die Escapes der Desktop-Entry-Spezifikation (\s, \n, \t, \r, \\).
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Entfernt die Feldcodes (%f, %U, …) aus einem Exec-String.
fn clean_exec(exec: &str) -> String {
    let mut result = String::with_capacity(exec.len());
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            match chars.peek() {
                Some(&next)
                    if matches!(
                        next,
                        'f' | 'F' | 'u' | 'U' | 'd' | 'D' | 'n' | 'N' | 'i' | 'c' | 'k' | 'v' | 'm'
                    ) =>
                {
                    chars.next();
                    continue;
                }
                Some(&'%') => {
                    chars.next();
                    result.push('%');
                    continue;
                }
                _ => {}
            }
        }
        result.push(c);
    }
    result.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Prüft, ob eine ;-getrennte Liste einen Eintrag enthält (case-insensitiv).
fn list_contains(list: &str, item: &str) -> bool {
    list.split(';')
        .filter(|s| !s.is_empty())
        .any(|part| part.eq_ignore_ascii_case(item))
}

/// Die Helper-Apps, die keine echten Apps sind (Port von isHelperApp).
fn is_helper_app(id: &str) -> bool {
    const HELPERS: &[&str] = &[
        "assistant", "designer", "linguist", "qdbusviewer", "qv4l2", "qvidcap", "lstopo",
        "mica-report",
    ];
    let base = id
        .rsplit('/')
        .next()
        .unwrap_or(id)
        .trim_end_matches(".desktop")
        .to_lowercase();
    HELPERS
        .iter()
        .any(|h| base == *h || base.ends_with(&format!("-{h}")))
}

/// Ein geparster .desktop-Inhalt (ohne Dateizugriff, rein und testbar).
#[derive(Debug, Default)]
struct ParsedDesktop {
    name: String,
    generic_name: String,
    comment: String,
    keywords: String,
    icon: String,
    raw_exec: String,
    exec: String,
    mime_types: Vec<String>,
    categories: Vec<String>,
    terminal: bool,
    /// false, wenn die Datei nicht ins Menü soll (NoDisplay, Hidden, …).
    visible: bool,
}

/// Parst den Inhalt einer .desktop-Datei. `locale_keys` sind die Locale-
/// Schlüssel in Prioritätsreihenfolge (z.B. `["de_DE", "de"]`).
fn parse_desktop_content(content: &str, locale_keys: &[&str]) -> ParsedDesktop {
    let mut groups: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut current_group = String::new();

    for line in content.lines() {
        if line.len() > MAX_DESKTOP_LINE_LEN {
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') {
            current_group = trimmed
                .trim_start_matches('[')
                .trim_end_matches(']')
                .to_owned();
            continue;
        }
        let Some(eq) = line.find('=') else { continue };
        if eq == 0 || current_group.is_empty() {
            continue;
        }
        let key = line[..eq].trim().to_owned();
        let value = line[eq + 1..].trim().to_owned();
        groups
            .entry(current_group.clone())
            .or_default()
            .insert(key, value);
    }

    let Some(values) = groups.get("Desktop Entry") else {
        return ParsedDesktop::default();
    };

    let get = |key: &str| values.get(key).map(String::as_str).unwrap_or("");
    let is_true = |key: &str| get(key).eq_ignore_ascii_case("true");

    let localized = |key: &str| -> String {
        for locale in locale_keys {
            let localized_key = format!("{key}[{locale}]");
            if let Some(v) = values.get(&localized_key) {
                return unescape(v);
            }
        }
        unescape(get(key))
    };

    let visible = get("Type") == "Application"
        && !is_true("NoDisplay")
        && !is_true("Hidden")
        && {
            let only_show_in = get("OnlyShowIn");
            only_show_in.is_empty()
                || list_contains(only_show_in, "Mica")
                || list_contains(only_show_in, "KDE")
        }
        && !list_contains(get("NotShowIn"), "Mica");

    let raw_exec = unescape(get("Exec"));
    let name = localized("Name");
    let mime_types = get("MimeType")
        .split(';')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let categories = get("Categories")
        .split(';')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();

    ParsedDesktop {
        generic_name: localized("GenericName"),
        comment: localized("Comment"),
        keywords: localized("Keywords"),
        icon: get("Icon").to_owned(),
        exec: clean_exec(&raw_exec),
        raw_exec,
        mime_types,
        categories,
        terminal: is_true("Terminal"),
        visible: visible && !name.is_empty() && !get("Exec").is_empty(),
        name,
    }
}

// ---------------------------------------------------------------------------
// App-Katalog (Port von AppModel::reload, filteredIndices, readSystemPackages)
// ---------------------------------------------------------------------------

impl AppCatalog {
    /// Lädt den Katalog aus den Standard-XDG-Verzeichnissen.
    pub fn load() -> Result<Self, String> {
        let dirs = application_dirs();
        Self::load_from(&dirs)
    }

    /// Lädt den Katalog aus den gegebenen Verzeichnissen (Prioritätsreihenfolge:
    /// der erste Treffer einer ID gewinnt).
    pub fn load_from(dirs: &[PathBuf]) -> Result<Self, String> {
        let locale_keys = locale_keys();
        let locale_refs: Vec<&str> = locale_keys.iter().map(String::as_str).collect();
        let mut entries: Vec<DesktopApp> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut errors: Vec<String> = Vec::new();

        for dir in dirs {
            if !dir.is_dir() {
                continue;
            }
            let mut stack: Vec<PathBuf> = vec![dir.clone()];
            while let Some(current) = stack.pop() {
                let Ok(entries_it) = fs::read_dir(&current) else {
                    continue;
                };
                for entry in entries_it.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        stack.push(path);
                        continue;
                    }
                    if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                        continue;
                    }
                    if entries.len() >= MAX_CATALOG_ENTRIES {
                        errors.push(format!(
                            "Katalog-Limit ({MAX_CATALOG_ENTRIES}) erreicht; weitere Apps in {} ignoriert",
                            dir.display()
                        ));
                        break;
                    }
                    let Ok(rel) = path.strip_prefix(dir) else { continue };
                    let id = rel.to_string_lossy().replace('/', "-").replace('\\', "-");
                    if seen.contains(&id) {
                        continue;
                    }
                    seen.insert(id.clone());

                    match load_desktop_file(&path, &locale_refs) {
                        Ok(Some(app)) => {
                            if !is_helper_app(&id) {
                                entries.push(DesktopApp { id, ..app });
                            }
                        }
                        Ok(None) => {}
                        Err(e) => errors.push(e),
                    }
                }
            }
        }

        entries.sort_by(|a, b| {
            numeric_aware_cmp(&a.name.to_lowercase(), &b.name.to_lowercase())
        });

        Ok(Self { entries, errors })
    }

    /// Findet einen Eintrag anhand seiner ID.
    pub fn find(&self, id: &str) -> Option<&DesktopApp> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// Alle Einträge.
    pub fn all(&self) -> &[DesktopApp] {
        &self.entries
    }

    /// Suche mit Scoring (Port von `AppModel::filteredIndices`).
    ///
    /// Score: 100 = Name beginnt mit Query, 80 = Wort im Name beginnt damit,
    /// 60 = Name enthält Query, 40 = GenericName/Keywords, 20 = Comment/Exec.
    pub fn search(&self, query: &str, hide_system: bool) -> Vec<&DesktopApp> {
        let q = query.trim().to_lowercase();
        let mut result: Vec<(i32, &DesktopApp)> = Vec::new();

        for entry in &self.entries {
            if hide_system && entry.is_system {
                continue;
            }
            if q.is_empty() {
                result.push((0, entry));
                continue;
            }
            let name = entry.name.to_lowercase();
            let score = if name.starts_with(&q) {
                100
            } else if name.contains(&format!(" {q}")) {
                80
            } else if name.contains(&q) {
                60
            } else if entry.generic_name.to_lowercase().contains(&q)
                || entry.keywords.to_lowercase().contains(&q)
            {
                40
            } else if entry.comment.to_lowercase().contains(&q)
                || entry.exec.to_lowercase().contains(&q)
            {
                20
            } else {
                0
            };
            if score > 0 {
                result.push((score, entry));
            }
        }

        if !q.is_empty() {
            result.sort_by(|a, b| b.0.cmp(&a.0));
        }
        result.into_iter().map(|(_, e)| e).collect()
    }

    /// Markiert System-Apps anhand von pacman (Port von `readSystemPackages`).
    pub fn mark_system_apps(&mut self) {
        let essential = read_essential_packages();
        let paths: Vec<String> = self
            .entries
            .iter()
            .map(|e| e.path.to_string_lossy().into_owned())
            .collect();
        if paths.is_empty() {
            return;
        }
        let owners = read_package_owners(&paths);
        for entry in &mut self.entries {
            let path = entry.path.to_string_lossy().into_owned();
            if let Some(package) = owners.get(&path) {
                entry.is_system = essential.contains(package);
            }
        }
    }
}

/// Liest eine einzelne .desktop-Datei mit Größenlimit.
fn load_desktop_file(path: &Path, locale_keys: &[&str]) -> Result<Option<DesktopApp>, String> {
    let meta = fs::metadata(path)
        .map_err(|e| format!("{} konnte nicht gelesen werden: {e}", path.display()))?;
    if meta.len() > MAX_DESKTOP_FILE_BYTES {
        return Err(format!(
            "{} ist zu groß ({} Bytes, Limit {}); übersprungen",
            path.display(),
            meta.len(),
            MAX_DESKTOP_FILE_BYTES
        ));
    }
    let content = fs::read_to_string(path)
        .map_err(|e| format!("{} konnte nicht gelesen werden: {e}", path.display()))?;
    let parsed = parse_desktop_content(&content, locale_keys);
    if !parsed.visible {
        return Ok(None);
    }
    Ok(Some(DesktopApp {
        path: path.to_owned(),
        name: parsed.name,
        generic_name: parsed.generic_name,
        comment: parsed.comment,
        keywords: parsed.keywords,
        icon: parsed.icon,
        exec: parsed.exec,
        raw_exec: parsed.raw_exec,
        mime_types: parsed.mime_types,
        categories: parsed.categories,
        terminal: parsed.terminal,
        ..Default::default()
    }))
}

/// Die XDG-Anwendungsverzeichnisse in Prioritätsreihenfolge.
fn application_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(home) = env::var("HOME") {
        if let Ok(data_home) = env::var("XDG_DATA_HOME") {
            if !data_home.is_empty() {
                dirs.push(PathBuf::from(data_home).join("applications"));
            } else {
                dirs.push(PathBuf::from(&home).join(".local/share/applications"));
            }
        } else {
            dirs.push(PathBuf::from(&home).join(".local/share/applications"));
        }
    }
    let data_dirs =
        env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    for dir in data_dirs.split(':').filter(|s| !s.is_empty()) {
        dirs.push(PathBuf::from(dir).join("applications"));
    }
    dirs
}

/// Die Locale-Schlüssel in Prioritätsreihenfolge (z.B. `["de_DE", "de"]`).
fn locale_keys() -> Vec<String> {
    let locale = env::var("LC_ALL")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| env::var("LC_MESSAGES").ok().filter(|s| !s.is_empty()))
        .or_else(|| env::var("LANG").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "C".into());
    let locale = locale.split('.').next().unwrap_or("C");
    let mut keys = vec![locale.to_owned()];
    if let Some((lang, _)) = locale.split_once('_') {
        keys.push(lang.to_owned());
    }
    keys
}

/// Numerisch bewusster Vergleich (wie QCollator mit numericMode).
fn numeric_aware_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut a_chars = a.chars().peekable();
    let mut b_chars = b.chars().peekable();
    loop {
        match (a_chars.peek(), b_chars.peek()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(&ca), Some(&cb)) => {
                if ca.is_ascii_digit() && cb.is_ascii_digit() {
                    let mut a_num = String::new();
                    let mut b_num = String::new();
                    while let Some(&c) = a_chars.peek() {
                        if c.is_ascii_digit() {
                            a_num.push(c);
                            a_chars.next();
                        } else {
                            break;
                        }
                    }
                    while let Some(&c) = b_chars.peek() {
                        if c.is_ascii_digit() {
                            b_num.push(c);
                            b_chars.next();
                        } else {
                            break;
                        }
                    }
                    let an = a_num.parse::<u64>().unwrap_or(0);
                    let bn = b_num.parse::<u64>().unwrap_or(0);
                    match an.cmp(&bn) {
                        std::cmp::Ordering::Equal => continue,
                        other => return other,
                    }
                } else {
                    match ca.cmp(&cb) {
                        std::cmp::Ordering::Equal => {
                            a_chars.next();
                            b_chars.next();
                        }
                        other => return other,
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// System-Paket-Erkennung (Port von readSystemPackages in appmodel.cpp)
// ---------------------------------------------------------------------------

/// Liest die essenziellen Pakete via `pacman -Qi` (Install Reason = dependency
/// oder Required By enthält `base`/`mica`).
#[allow(unused_assignments)] // Die letzte flush!-Reset wird nicht mehr gelesen.
fn read_essential_packages() -> HashSet<String> {
    let mut essential = HashSet::new();
    let Ok(output) = Command::new("pacman").arg("-Qi").env("LC_ALL", "C").output() else {
        return essential;
    };
    if !output.status.success() {
        return essential;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut name = String::new();
    let mut is_dependency = false;
    let mut is_needed = false;

    macro_rules! flush {
        () => {
            if !name.is_empty() && (is_dependency || is_needed) {
                essential.insert(name.clone());
            }
            name.clear();
            is_dependency = false;
            is_needed = false;
        };
    }

    for line in text.lines() {
        if line.trim().is_empty() {
            flush!();
            continue;
        }
        if line.starts_with("Name") {
            name = line
                .split_once(':')
                .map(|(_, v)| v.trim().to_owned())
                .unwrap_or_default();
        } else if line.starts_with("Install Reason") {
            is_dependency = line
                .split_once(':')
                .map(|(_, v)| v.trim().contains("dependency"))
                .unwrap_or(false);
        } else if line.starts_with("Required By") {
            is_needed = line
                .split_once(':')
                .map(|(_, v)| {
                    let by: Vec<&str> = v.split_whitespace().collect();
                    by.contains(&"base") || by.contains(&"mica")
                })
                .unwrap_or(false);
        }
    }
    flush!();
    essential
}

/// Liest die Paket-Zuordnung für die gegebenen Dateipfade via `pacman -Qo`.
fn read_package_owners(paths: &[String]) -> HashMap<String, String> {
    let mut owners = HashMap::new();
    if paths.is_empty() {
        return owners;
    }
    let Ok(output) = Command::new("pacman")
        .arg("-Qo")
        .args(paths)
        .env("LC_ALL", "C")
        .output()
    else {
        return owners;
    };
    if !output.status.success() {
        return owners;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let Some(marker) = line.find(" is owned by ") else {
            continue;
        };
        let path = line[..marker].trim().to_owned();
        let package = line[marker + 13..]
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim()
            .to_owned();
        if !path.is_empty() && !package.is_empty() {
            owners.insert(path, package);
        }
    }
    owners
}

// ---------------------------------------------------------------------------
// MIME-Datenbank (ersetzt QMimeDatabase: globs2, aliases, subclasses)
// ---------------------------------------------------------------------------

/// Die MIME-Datenbank aus den shared-mime-info-Dateien.
#[derive(Clone, Debug, Default)]
pub struct MimeDb {
    /// Extension (ohne Punkt, lowercase) -> MIME-Typ.
    pub extension_to_mime: HashMap<String, String>,
    /// Alias -> kanonischer MIME-Typ.
    pub aliases: HashMap<String, String>,
    /// Child -> Liste der Parent-Typen (für withAncestors).
    pub parents: HashMap<String, Vec<String>>,
    /// Fehler beim Laden.
    pub errors: Vec<String>,
}

impl MimeDb {
    /// Lädt die MIME-Datenbank aus den Standardpfaden.
    pub fn load() -> Self {
        let mut db = Self::default();
        let mut mime_dirs: Vec<PathBuf> = Vec::new();
        if let Ok(data_home) = env::var("XDG_DATA_HOME") {
            if !data_home.is_empty() {
                mime_dirs.push(PathBuf::from(data_home).join("mime"));
            }
        }
        if let Ok(home) = env::var("HOME") {
            mime_dirs.push(PathBuf::from(home).join(".local/share/mime"));
        }
        let data_dirs =
            env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
        for dir in data_dirs.split(':').filter(|s| !s.is_empty()) {
            mime_dirs.push(PathBuf::from(dir).join("mime"));
        }

        for dir in &mime_dirs {
            db.load_globs2(&dir.join("globs2"));
            db.load_aliases(&dir.join("aliases"));
            db.load_subclasses(&dir.join("subclasses"));
        }
        db
    }

    /// Lädt eine globs2-Datei (Format: `weight:mime:pattern`).
    fn load_globs2(&mut self, path: &Path) {
        let content = match read_capped(path, MAX_MIME_DB_FILE_BYTES) {
            Ok(c) => c,
            Err(e) => {
                if path.exists() {
                    self.errors.push(e);
                }
                return;
            }
        };
        let mut count = 0;
        for line in content.lines() {
            if count >= MAX_MIME_DB_ENTRIES {
                self.errors.push(format!(
                    "{}: Entry-Limit ({MAX_MIME_DB_ENTRIES}) erreicht",
                    path.display()
                ));
                break;
            }
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            let parts: Vec<&str> = line.splitn(4, ':').collect();
            if parts.len() < 3 {
                continue;
            }
            let mime = parts[1];
            let pattern = parts[2];
            if let Some(ext) = pattern.strip_prefix("*.") {
                if !ext.contains('*') && !ext.contains('?') && !ext.contains('[') {
                    count += 1;
                    self.extension_to_mime
                        .entry(ext.to_lowercase())
                        .or_insert_with(|| mime.to_owned());
                }
            }
        }
    }

    /// Lädt eine aliases-Datei (Format: `alias canonical`).
    fn load_aliases(&mut self, path: &Path) {
        let content = match read_capped(path, MAX_MIME_DB_FILE_BYTES) {
            Ok(c) => c,
            Err(e) => {
                if path.exists() {
                    self.errors.push(e);
                }
                return;
            }
        };
        let mut count = 0;
        for line in content.lines() {
            if count >= MAX_MIME_DB_ENTRIES {
                break;
            }
            let mut parts = line.split_whitespace();
            let (Some(alias), Some(canonical)) = (parts.next(), parts.next()) else {
                continue;
            };
            count += 1;
            self.aliases.insert(alias.to_owned(), canonical.to_owned());
        }
    }

    /// Lädt eine subclasses-Datei (Format: `child parent`).
    fn load_subclasses(&mut self, path: &Path) {
        let content = match read_capped(path, MAX_MIME_DB_FILE_BYTES) {
            Ok(c) => c,
            Err(e) => {
                if path.exists() {
                    self.errors.push(e);
                }
                return;
            }
        };
        let mut count = 0;
        for line in content.lines() {
            if count >= MAX_MIME_DB_ENTRIES {
                break;
            }
            let mut parts = line.split_whitespace();
            let (Some(child), Some(parent)) = (parts.next(), parts.next()) else {
                continue;
            };
            count += 1;
            self.parents
                .entry(child.to_owned())
                .or_default()
                .push(parent.to_owned());
        }
    }

    /// Alle Namen eines Typs: der gegebene, der kanonische und die Aliase
    /// (Port von `MimeApps::names`).
    pub fn names(&self, mime: &str) -> Vec<String> {
        let mut out = vec![mime.to_owned()];
        let mut canonical = mime.to_owned();
        let mut visited = HashSet::new();
        while let Some(next) = self.aliases.get(&canonical) {
            if !visited.insert(canonical.clone()) {
                break;
            }
            canonical = next.clone();
        }
        if canonical != mime {
            out.push(canonical.clone());
        }
        for (alias, target) in &self.aliases {
            if target == &canonical && alias != &canonical && !out.contains(alias) {
                out.push(alias.clone());
            }
        }
        out
    }

    /// Der Typ und seine Vorfahren (Port von `withAncestors` in defaultapps.cpp).
    pub fn with_ancestors(&self, mime: &str) -> Vec<String> {
        let mut out = self.names(mime);
        let mut queue: Vec<String> = out.clone();
        let mut visited: HashSet<String> = out.iter().cloned().collect();
        while let Some(current) = queue.pop() {
            if let Some(parents) = self.parents.get(&current) {
                for parent in parents {
                    if visited.insert(parent.clone()) {
                        out.push(parent.clone());
                        queue.push(parent.clone());
                    }
                }
            }
        }
        out
    }

    /// Löst eine Dateiendung (ohne Punkt) zu einem MIME-Typ auf.
    pub fn mime_for_extension(&self, ext: &str) -> Option<String> {
        let ext = ext.trim_start_matches('.').to_lowercase();
        self.extension_to_mime.get(&ext).cloned()
    }
}

/// Liest eine Datei mit Größenlimit.
fn read_capped(path: &Path, max_bytes: u64) -> Result<String, String> {
    let meta = fs::metadata(path)
        .map_err(|e| format!("{} konnte nicht gelesen werden: {e}", path.display()))?;
    if meta.len() > max_bytes {
        return Err(format!(
            "{} ist zu groß ({} Bytes, Limit {}); übersprungen",
            path.display(),
            meta.len(),
            max_bytes
        ));
    }
    fs::read_to_string(path)
        .map_err(|e| format!("{} konnte nicht gelesen werden: {e}", path.display()))
}

// ---------------------------------------------------------------------------
// mimeinfo.cache (MIME-Typ -> Apps)
// ---------------------------------------------------------------------------

/// Der Inhalt einer mimeinfo.cache: MIME-Typ -> Liste der Desktop-IDs.
#[derive(Clone, Debug, Default)]
pub struct MimeInfoCache {
    /// MIME-Typ -> Desktop-IDs (in der Reihenfolge der Datei).
    pub associations: HashMap<String, Vec<String>>,
    pub errors: Vec<String>,
}

impl MimeInfoCache {
    /// Lädt alle mimeinfo.cache-Dateien aus den Anwendungsverzeichnissen.
    pub fn load() -> Self {
        let mut cache = Self::default();
        for dir in application_dirs() {
            let path = dir.join("mimeinfo.cache");
            if !path.exists() {
                continue;
            }
            match Self::parse_file(&path) {
                Ok(parsed) => {
                    for (mime, ids) in parsed.associations {
                        let entry = cache.associations.entry(mime).or_default();
                        for id in ids {
                            if !entry.contains(&id) {
                                entry.push(id);
                            }
                        }
                    }
                    cache.errors.extend(parsed.errors);
                }
                Err(e) => cache.errors.push(e),
            }
        }
        cache
    }

    /// Parst eine einzelne mimeinfo.cache-Datei.
    pub fn parse_file(path: &Path) -> Result<Self, String> {
        let content = read_capped(path, MAX_MIMEINFO_CACHE_BYTES)?;
        Ok(Self::parse_content(&content))
    }

    /// Parst den Inhalt einer mimeinfo.cache (rein, testbar).
    pub fn parse_content(content: &str) -> Self {
        let mut cache = Self::default();
        let mut in_cache_group = false;
        let mut line_count = 0;

        for line in content.lines() {
            line_count += 1;
            if line_count > MAX_MIMEINFO_CACHE_LINES {
                cache.errors.push(format!(
                    "mimeinfo.cache: Zeilen-Limit ({MAX_MIMEINFO_CACHE_LINES}) erreicht"
                ));
                break;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if trimmed.starts_with('[') {
                in_cache_group = trimmed == "[MIME Cache]";
                continue;
            }
            if !in_cache_group {
                continue;
            }
            let Some(eq) = trimmed.find('=') else {
                continue;
            };
            let mime = trimmed[..eq].trim().to_owned();
            if mime.is_empty() {
                continue;
            }
            let ids: Vec<String> = trimmed[eq + 1..]
                .split(';')
                .filter(|s| !s.is_empty())
                .map(|s| s.trim().to_owned())
                .collect();
            if ids.is_empty() {
                continue;
            }
            cache.associations.insert(mime, ids);
        }
        cache
    }

    /// Die Apps, die einen MIME-Typ öffnen können (aus dem Cache).
    pub fn apps_for(&self, mime: &str) -> Vec<String> {
        self.associations.get(mime).cloned().unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------
// mimeapps.list (Port von mimeapps.h)
// ---------------------------------------------------------------------------

/// Der geparste Inhalt einer mimeapps.list.
#[derive(Clone, Debug, Default)]
pub struct MimeAppsList {
    /// Gruppe -> (Schlüssel -> Liste der Desktop-IDs).
    pub groups: HashMap<String, HashMap<String, Vec<String>>>,
}

impl MimeAppsList {
    /// Parst den Inhalt einer mimeapps.list (rein, testbar).
    pub fn parse_content(content: &str) -> Self {
        let mut list = Self::default();
        let mut current_group = String::new();
        let mut line_count = 0;

        for line in content.lines() {
            line_count += 1;
            if line_count > MAX_MIMEAPPS_LIST_LINES {
                break;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if trimmed.starts_with('[') {
                current_group = trimmed
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .to_owned();
                continue;
            }
            if current_group.is_empty() {
                continue;
            }
            let Some(eq) = trimmed.find('=') else {
                continue;
            };
            let key = trimmed[..eq].trim().to_owned();
            let ids: Vec<String> = trimmed[eq + 1..]
                .split(';')
                .filter(|s| !s.is_empty())
                .map(|s| s.trim().to_owned())
                .collect();
            list.groups
                .entry(current_group.clone())
                .or_default()
                .insert(key, ids);
        }
        list
    }

    /// Die Werte eines Schlüssels in einer Gruppe.
    pub fn values(&self, group: &str, key: &str) -> Vec<String> {
        self.groups
            .get(group)
            .and_then(|g| g.get(key))
            .cloned()
            .unwrap_or_default()
    }
}

/// Die mimeapps.list-Dateien in Lesereihenfolge (Port von `MimeApps::files`).
pub fn mimeapps_files() -> Vec<PathBuf> {
    let mut files = Vec::new();
    let desktops = current_desktops();

    let mut config_dirs = Vec::new();
    if let Ok(config_home) = env::var("XDG_CONFIG_HOME") {
        if !config_home.is_empty() {
            config_dirs.push(PathBuf::from(config_home));
        }
    }
    if config_dirs.is_empty() {
        if let Ok(home) = env::var("HOME") {
            config_dirs.push(PathBuf::from(&home).join(".config"));
        }
    }
    let config_dirs_env = env::var("XDG_CONFIG_DIRS").unwrap_or_else(|_| "/etc/xdg".into());
    for dir in config_dirs_env.split(':').filter(|s| !s.is_empty()) {
        config_dirs.push(PathBuf::from(dir));
    }

    for dir in &config_dirs {
        for desktop in &desktops {
            files.push(dir.join(format!("{desktop}-mimeapps.list")));
        }
        files.push(dir.join("mimeapps.list"));
    }

    for dir in application_dirs() {
        for desktop in &desktops {
            files.push(dir.join(format!("{desktop}-mimeapps.list")));
        }
        files.push(dir.join("mimeapps.list"));
    }

    files
}

/// Die aktuellen Desktops aus XDG_CURRENT_DESKTOP (lowercase).
fn current_desktops() -> Vec<String> {
    env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase())
        .collect()
}

/// Der Pfad der Benutzer-mimeapps.list.
pub fn user_mimeapps_file() -> PathBuf {
    if let Ok(config_home) = env::var("XDG_CONFIG_HOME") {
        if !config_home.is_empty() {
            return PathBuf::from(config_home).join("mimeapps.list");
        }
    }
    let home = env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join(".config/mimeapps.list")
}

/// Die MimeApps-Fassade: liest Standard-Apps und Added Associations aus allen
/// mimeapps.list-Dateien (Port von `MimeApps::defaultFor`/`addedFor`).
#[derive(Clone, Debug, Default)]
pub struct MimeApps {
    /// Die geladenen Dateien in Lesereihenfolge.
    pub files: Vec<(PathBuf, MimeAppsList)>,
    pub errors: Vec<String>,
}

impl MimeApps {
    /// Lädt alle mimeapps.list-Dateien.
    pub fn load() -> Self {
        Self::load_from(&mimeapps_files())
    }

    /// Lädt aus gegebenen Dateien (für Tests).
    pub fn load_from(paths: &[PathBuf]) -> Self {
        let mut apps = Self::default();
        for path in paths {
            if !path.exists() {
                continue;
            }
            match read_capped(path, MAX_MIMEAPPS_LIST_BYTES) {
                Ok(content) => {
                    apps.files
                        .push((path.clone(), MimeAppsList::parse_content(&content)));
                }
                Err(e) => apps.errors.push(e),
            }
        }
        apps
    }

    /// Die Standard-App für einen MIME-Typ (Port von `MimeApps::defaultFor`).
    ///
    /// `installed` prüft, ob eine Desktop-ID installiert ist; nicht
    /// installierte Apps werden übersprungen.
    pub fn default_for(
        &self,
        mime: &str,
        mime_db: &MimeDb,
        installed: &dyn Fn(&str) -> bool,
    ) -> Option<String> {
        let keys = mime_db.names(mime);
        for (_, list) in &self.files {
            for key in &keys {
                for id in list.values("Default Applications", key) {
                    if installed(&id) {
                        return Some(id);
                    }
                }
            }
        }
        None
    }

    /// Die manuell assoziierten Apps (Port von `MimeApps::addedFor`).
    pub fn added_for(
        &self,
        mime: &str,
        mime_db: &MimeDb,
        installed: &dyn Fn(&str) -> bool,
    ) -> Vec<String> {
        let mut out = Vec::new();
        let keys = mime_db.names(mime);
        for (_, list) in &self.files {
            for key in &keys {
                for id in list.values("Added Associations", key) {
                    if !out.contains(&id) && installed(&id) {
                        out.push(id);
                    }
                }
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Die 15 Kategorien (Port von categoryList() in defaultapps.cpp)
// ---------------------------------------------------------------------------

/// Eine Standard-App-Kategorie (Port von `struct Category`).
pub struct Category {
    pub key: &'static str,
    /// Deutscher Label-Text (die alte App nutzte QT_TRANSLATE_NOOP).
    pub label: &'static str,
    pub icon: &'static str,
    /// Die MIME-Typen; der erste entscheidet über die aktuelle App.
    pub mimes: &'static [&'static str],
}

/// Die 15 Kategorien in der Reihenfolge der alten App.
pub const CATEGORIES: &[Category] = &[
    Category {
        key: "web",
        label: "Webbrowser",
        icon: "internet-web-browser",
        mimes: &[
            "x-scheme-handler/http",
            "x-scheme-handler/https",
            "text/html",
            "application/xhtml+xml",
        ],
    },
    Category {
        key: "mail",
        label: "E-Mail",
        icon: "internet-mail",
        mimes: &["x-scheme-handler/mailto"],
    },
    Category {
        key: "music",
        label: "Musik",
        icon: "multimedia-audio-player",
        mimes: &[
            "audio/mpeg", "audio/flac", "audio/ogg", "audio/x-vorbis+ogg",
            "audio/x-opus+ogg", "audio/x-wav", "audio/mp4", "audio/aac", "audio/x-ms-wma",
        ],
    },
    Category {
        key: "video",
        label: "Video",
        icon: "multimedia-video-player",
        mimes: &[
            "video/mp4", "video/x-matroska", "video/webm", "video/x-msvideo",
            "video/quicktime", "video/mpeg", "video/ogg", "video/x-flv",
        ],
    },
    Category {
        key: "image",
        label: "Fotos",
        icon: "image-x-generic",
        mimes: &[
            "image/jpeg", "image/png", "image/webp", "image/gif", "image/avif",
            "image/heif", "image/bmp", "image/tiff",
        ],
    },
    Category {
        key: "pdf",
        label: "PDF",
        icon: "application-pdf",
        mimes: &["application/pdf"],
    },
    Category {
        key: "text",
        label: "Textdateien",
        icon: "accessories-text-editor",
        mimes: &["text/plain"],
    },
    Category {
        key: "files",
        label: "Ordner",
        icon: "system-file-manager",
        mimes: &["inode/directory"],
    },
    Category {
        key: "archive",
        label: "Komprimierte Archive",
        icon: "package-x-generic",
        mimes: &[
            "application/zip", "application/x-7z-compressed", "application/x-tar",
            "application/x-compressed-tar", "application/x-xz-compressed-tar",
            "application/x-bzip2-compressed-tar", "application/vnd.rar",
        ],
    },
    Category {
        key: "document",
        label: "Dokumente",
        icon: "x-office-document",
        mimes: &[
            "application/vnd.oasis.opendocument.text",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "application/msword",
            "application/rtf",
        ],
    },
    Category {
        key: "spreadsheet",
        label: "Tabellenkalkulationen",
        icon: "x-office-spreadsheet",
        mimes: &[
            "application/vnd.oasis.opendocument.spreadsheet",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "application/vnd.ms-excel",
            "text/csv",
        ],
    },
    Category {
        key: "presentation",
        label: "Präsentationen",
        icon: "x-office-presentation",
        mimes: &[
            "application/vnd.oasis.opendocument.presentation",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            "application/vnd.ms-powerpoint",
        ],
    },
    Category {
        key: "ebook",
        label: "E-Books",
        icon: "application-epub+zip",
        mimes: &["application/epub+zip", "application/x-mobipocket-ebook"],
    },
    Category {
        key: "calendar",
        label: "Kalender",
        icon: "office-calendar",
        mimes: &["text/calendar"],
    },
    Category {
        key: "torrent",
        label: "Torrent",
        icon: "application-x-bittorrent",
        mimes: &["application/x-bittorrent", "x-scheme-handler/magnet"],
    },
];

/// Findet eine Kategorie anhand ihres Schlüssels.
pub fn find_category(key: &str) -> Option<&'static Category> {
    CATEGORIES.iter().find(|c| c.key == key)
}

// ---------------------------------------------------------------------------
// MIME-Typ-Beschreibung (Port von describe() in defaultapps.cpp)
// ---------------------------------------------------------------------------

/// Eingebaute Labels und Icons für häufige MIME-Typen. Die alte App nutzte
/// QMimeDatabase (comment/iconName); diese Tabelle deckt die Kategorien-Typen
/// und die häufigsten weiteren ab. Unbekannte Typen bekommen einen aus dem
/// MIME-String abgeleiteten Label und das Icon "unknown".
fn builtin_type_info(mime: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match mime {
        "text/html" => ("HTML-Seite", ".html, .htm", "text-html"),
        "application/xhtml+xml" => ("XHTML-Seite", ".xhtml, .xht", "text-html"),
        "application/pdf" => ("PDF-Dokument", ".pdf", "application-pdf"),
        "text/plain" => ("Textdatei", ".txt, .text", "text-x-generic"),
        "text/csv" => ("CSV-Tabelle", ".csv", "x-office-spreadsheet"),
        "text/calendar" => ("Kalenderdatei", ".ics", "office-calendar"),
        "inode/directory" => ("Ordner", "", "system-file-manager"),
        "audio/mpeg" => ("MP3-Audiodatei", ".mp3", "audio-x-generic"),
        "audio/flac" => ("FLAC-Audiodatei", ".flac", "audio-x-generic"),
        "audio/ogg" => ("OGG-Audiodatei", ".ogg", "audio-x-generic"),
        "audio/x-vorbis+ogg" => ("Vorbis-Audiodatei", ".ogg", "audio-x-generic"),
        "audio/x-opus+ogg" => ("Opus-Audiodatei", ".opus", "audio-x-generic"),
        "audio/x-wav" => ("WAV-Audiodatei", ".wav", "audio-x-generic"),
        "audio/mp4" => ("MP4-Audiodatei", ".m4a", "audio-x-generic"),
        "audio/aac" => ("AAC-Audiodatei", ".aac", "audio-x-generic"),
        "audio/x-ms-wma" => ("WMA-Audiodatei", ".wma", "audio-x-generic"),
        "video/mp4" => ("MP4-Videodatei", ".mp4", "video-x-generic"),
        "video/x-matroska" => ("Matroska-Videodatei", ".mkv", "video-x-generic"),
        "video/webm" => ("WebM-Videodatei", ".webm", "video-x-generic"),
        "video/x-msvideo" => ("AVI-Videodatei", ".avi", "video-x-generic"),
        "video/quicktime" => ("QuickTime-Videodatei", ".mov", "video-x-generic"),
        "video/mpeg" => ("MPEG-Videodatei", ".mpeg, .mpg", "video-x-generic"),
        "video/ogg" => ("OGG-Videodatei", ".ogv", "video-x-generic"),
        "video/x-flv" => ("FLV-Videodatei", ".flv", "video-x-generic"),
        "image/jpeg" => ("JPEG-Bild", ".jpg, .jpeg", "image-x-generic"),
        "image/png" => ("PNG-Bild", ".png", "image-x-generic"),
        "image/webp" => ("WebP-Bild", ".webp", "image-x-generic"),
        "image/gif" => ("GIF-Bild", ".gif", "image-x-generic"),
        "image/avif" => ("AVIF-Bild", ".avif", "image-x-generic"),
        "image/heif" => ("HEIF-Bild", ".heif, .heic", "image-x-generic"),
        "image/bmp" => ("Bitmap-Bild", ".bmp", "image-x-generic"),
        "image/tiff" => ("TIFF-Bild", ".tiff, .tif", "image-x-generic"),
        "application/zip" => ("ZIP-Archiv", ".zip", "package-x-generic"),
        "application/x-7z-compressed" => ("7z-Archiv", ".7z", "package-x-generic"),
        "application/x-tar" => ("TAR-Archiv", ".tar", "package-x-generic"),
        "application/x-compressed-tar" => ("Komprimiertes TAR-Archiv", ".tar.gz", "package-x-generic"),
        "application/x-xz-compressed-tar" => ("XZ-komprimiertes TAR-Archiv", ".tar.xz", "package-x-generic"),
        "application/x-bzip2-compressed-tar" => ("BZip2-komprimiertes TAR-Archiv", ".tar.bz2", "package-x-generic"),
        "application/vnd.rar" => ("RAR-Archiv", ".rar", "package-x-generic"),
        "application/vnd.oasis.opendocument.text" => ("ODF-Textdokument", ".odt", "x-office-document"),
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => {
            ("Word-Dokument", ".docx", "x-office-document")
        }
        "application/msword" => ("Word-Dokument (alt)", ".doc", "x-office-document"),
        "application/rtf" => ("RTF-Dokument", ".rtf", "x-office-document"),
        "application/vnd.oasis.opendocument.spreadsheet" => {
            ("ODF-Tabellendokument", ".ods", "x-office-spreadsheet")
        }
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => {
            ("Excel-Tabelle", ".xlsx", "x-office-spreadsheet")
        }
        "application/vnd.ms-excel" => ("Excel-Tabelle (alt)", ".xls", "x-office-spreadsheet"),
        "application/vnd.oasis.opendocument.presentation" => {
            ("ODF-Präsentation", ".odp", "x-office-presentation")
        }
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => {
            ("PowerPoint-Präsentation", ".pptx", "x-office-presentation")
        }
        "application/vnd.ms-powerpoint" => {
            ("PowerPoint-Präsentation (alt)", ".ppt", "x-office-presentation")
        }
        "application/epub+zip" => ("EPUB-E-Book", ".epub", "application-epub+zip"),
        "application/x-mobipocket-ebook" => ("Mobipocket-E-Book", ".mobi", "application-epub+zip"),
        "application/x-bittorrent" => ("BitTorrent-Torrent", ".torrent", "application-x-bittorrent"),
        _ => return None,
    })
}

/// Beschreibt einen MIME-Typ (Port von `describe()` in defaultapps.cpp).
pub fn describe_type(mime: &str, mime_db: &MimeDb) -> TypeDescription {
    if let Some(scheme) = mime.strip_prefix("x-scheme-handler/") {
        return TypeDescription {
            mime: mime.to_owned(),
            label: format!("{} links:", scheme.to_uppercase()),
            patterns: format!("{scheme}:"),
            icon: "text-html".into(),
        };
    }
    if let Some((label, patterns, icon)) = builtin_type_info(mime) {
        return TypeDescription {
            mime: mime.to_owned(),
            label: label.into(),
            patterns: patterns.into(),
            icon: icon.into(),
        };
    }
    let label = {
        let part = mime.split('/').next_back().unwrap_or(mime);
        let mut chars = part.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => mime.to_owned(),
        }
    };
    let patterns = mime_db
        .extension_to_mime
        .iter()
        .filter(|(_, m)| m.as_str() == mime)
        .take(4)
        .map(|(ext, _)| format!(".{ext}"))
        .collect::<Vec<_>>()
        .join(", ");
    TypeDescription {
        mime: mime.to_owned(),
        label,
        patterns,
        icon: "unknown".into(),
    }
}

// ---------------------------------------------------------------------------
// DefaultApps-Logik (Port von defaultapps.cpp)
// ---------------------------------------------------------------------------

/// Die Apps, die einen der MIME-Typen öffnen (oder einen Vorfahren), plus die
/// manuell assoziierten; die aktuelle zuerst, der Rest nach Name sortiert.
/// (Port von `DefaultApps::candidatesFor`.)
pub fn candidates_for(
    catalog: &AppCatalog,
    mime_apps: &MimeApps,
    mime_db: &MimeDb,
    mimes: &[&str],
    current: &str,
) -> Vec<AppInfo> {
    let mut accepted: HashSet<String> = HashSet::new();
    for mime in mimes {
        for m in mime_db.with_ancestors(mime) {
            accepted.insert(m);
        }
    }

    let app_info = |id: &str| -> Option<AppInfo> {
        catalog.find(id).map(|e| AppInfo {
            id: e.id.clone(),
            name: e.name.clone(),
            icon: e.icon.clone(),
        })
    };

    let installed = |id: &str| catalog.find(id).is_some();
    let mut out: Vec<AppInfo> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut names: HashSet<String> = HashSet::new();

    for entry in catalog.all() {
        let opens = entry.mime_types.iter().any(|m| accepted.contains(m));
        if !opens || entry.id == current || names.contains(&entry.name) {
            continue;
        }
        seen.insert(entry.id.clone());
        names.insert(entry.name.clone());
        if let Some(info) = app_info(&entry.id) {
            out.push(info);
        }
    }

    for mime in mimes {
        for id in mime_apps.added_for(mime, mime_db, &installed) {
            if id == current || seen.contains(&id) {
                continue;
            }
            if let Some(info) = app_info(&id) {
                if names.contains(&info.name) {
                    continue;
                }
                seen.insert(id.clone());
                names.insert(info.name.clone());
                out.push(info);
            }
        }
    }

    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    if !current.is_empty() {
        if let Some(info) = app_info(current) {
            out.retain(|a| a.id != current);
            out.insert(0, info);
        }
    }
    out
}

/// Alle 15 Kategorien mit aktueller Auswahl und Kandidaten
/// (Port von `DefaultApps::categories`).
pub fn categories(
    catalog: &AppCatalog,
    mime_apps: &MimeApps,
    mime_db: &MimeDb,
) -> Vec<CategoryInfo> {
    let installed = |id: &str| catalog.find(id).is_some();
    CATEGORIES
        .iter()
        .map(|cat| {
            let current = mime_apps
                .default_for(cat.mimes[0], mime_db, &installed)
                .unwrap_or_default();
            let current_info = if current.is_empty() {
                None
            } else {
                catalog.find(&current).map(|e| AppInfo {
                    id: e.id.clone(),
                    name: e.name.clone(),
                    icon: e.icon.clone(),
                })
            };
            CategoryInfo {
                key: cat.key,
                label: cat.label,
                icon: cat.icon,
                current: current_info,
                candidates: candidates_for(catalog, mime_apps, mime_db, cat.mimes, &current),
            }
        })
        .collect()
}

/// Die bekannten URL-Schemata für die Typ-Suche (Port von `lookup`).
const KNOWN_SCHEMES: &[&str] = &[
    "http", "https", "mailto", "tel", "magnet", "ftp", "sftp", "irc", "ssh", "webcal", "sms",
    "geo", "steam", "discord", "tg", "zoommtg", "spotify",
];

/// Typ-/Link-Suche (Port von `DefaultApps::lookup`).
///
/// Erkennt: Extension (".pdf", "pdf"), MIME-Typ ("audio/mpeg"), Protokoll
/// ("mailto", "https") oder "x-scheme-handler/…".
pub fn lookup(
    catalog: &AppCatalog,
    mime_apps: &MimeApps,
    mime_db: &MimeDb,
    text: &str,
) -> LookupResult {
    let mut query = text.trim().to_lowercase();
    if query.is_empty() {
        return LookupResult::default();
    }

    let mime: String;
    if query.ends_with(':') {
        query.pop();
    }
    if query.starts_with("x-scheme-handler/") {
        mime = query.clone();
    } else if query.contains('/') {
        let names = mime_db.names(&query);
        mime = names.first().cloned().unwrap_or_default();
        if mime.is_empty() {
            return LookupResult::default();
        }
    } else if KNOWN_SCHEMES.contains(&query.as_str()) {
        mime = format!("x-scheme-handler/{query}");
    } else {
        let ext = query.trim_start_matches('.');
        match mime_db.mime_for_extension(ext) {
            Some(m) => mime = m,
            None => return LookupResult::default(),
        }
    }

    if mime.is_empty() {
        return LookupResult::default();
    }

    let desc = describe_type(&mime, mime_db);
    let installed = |id: &str| catalog.find(id).is_some();
    let current = mime_apps
        .default_for(&mime, mime_db, &installed)
        .unwrap_or_default();
    let current_info = if current.is_empty() {
        None
    } else {
        catalog.find(&current).map(|e| AppInfo {
            id: e.id.clone(),
            name: e.name.clone(),
            icon: e.icon.clone(),
        })
    };

    LookupResult {
        found: true,
        mime: mime.clone(),
        label: desc.label,
        patterns: desc.patterns,
        icon: desc.icon,
        current: current_info,
        candidates: candidates_for(catalog, mime_apps, mime_db, &[&mime], &current),
    }
}

/// Die Apps, die mindestens einen Typ öffnen, mit Anzahl (Port von
/// `DefaultApps::apps`).
pub fn apps_with_types(catalog: &AppCatalog, filter: &str) -> Vec<AppTypeCount> {
    let filter_lower = filter.to_lowercase();
    let mut out = Vec::new();
    let mut names: HashSet<String> = HashSet::new();

    for entry in catalog.all() {
        if entry.mime_types.is_empty() || names.contains(&entry.name) {
            continue;
        }
        if !filter_lower.is_empty() && !entry.name.to_lowercase().contains(&filter_lower) {
            continue;
        }
        names.insert(entry.name.clone());
        out.push(AppTypeCount {
            id: entry.id.clone(),
            name: entry.name.clone(),
            icon: entry.icon.clone(),
            count: entry.mime_types.len(),
        });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Die Typen, die eine App öffnen kann (Port von `DefaultApps::typesOf`).
pub fn types_of(
    catalog: &AppCatalog,
    mime_apps: &MimeApps,
    mime_db: &MimeDb,
    app_id: &str,
) -> Vec<TypeInfo> {
    let Some(entry) = catalog.find(app_id) else {
        return Vec::new();
    };
    let installed = |id: &str| catalog.find(id).is_some();
    let mut out = Vec::new();

    for mime in &entry.mime_types {
        let desc = describe_type(mime, mime_db);
        let current = mime_apps
            .default_for(mime, mime_db, &installed)
            .unwrap_or_default();
        let current_info = if current.is_empty() {
            None
        } else {
            catalog.find(&current).map(|e| AppInfo {
                id: e.id.clone(),
                name: e.name.clone(),
                icon: e.icon.clone(),
            })
        };
        out.push(TypeInfo {
            mime: mime.clone(),
            label: desc.label,
            patterns: desc.patterns,
            icon: desc.icon,
            is_default: current == app_id,
            current: current_info,
        });
    }
    out.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    out
}

// ---------------------------------------------------------------------------
// Validierung (Desktop-IDs und MIME-Typen)
// ---------------------------------------------------------------------------

/// Validiert eine Desktop-ID: kein Pfad-Traversal, keine Shell-Metazeichen,
/// muss auf ".desktop" enden.
pub fn validate_desktop_id(id: &str) -> Result<(), String> {
    if id.is_empty() {
        return Err("Desktop-ID ist leer".into());
    }
    if id.len() > 256 {
        return Err(format!("Desktop-ID ist zu lang ({} Zeichen, Limit 256)", id.len()));
    }
    if id.contains('/') || id.contains('\\') || id.contains("..") {
        return Err(format!("Desktop-ID {id:?} enthält unzulässige Pfadzeichen"));
    }
    if !id.ends_with(".desktop") {
        return Err(format!("Desktop-ID {id:?} endet nicht auf .desktop"));
    }
    for c in id.chars() {
        if !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+' | '@')) {
            return Err(format!("Desktop-ID {id:?} enthält unzulässiges Zeichen {c:?}"));
        }
    }
    Ok(())
}

/// Validiert einen MIME-Typ: Format `typ/subtyp` mit erlaubten Zeichen.
pub fn validate_mime_type(mime: &str) -> Result<(), String> {
    if mime.is_empty() {
        return Err("MIME-Typ ist leer".into());
    }
    if mime.len() > 256 {
        return Err(format!("MIME-Typ ist zu lang ({} Zeichen, Limit 256)", mime.len()));
    }
    let Some((major, minor)) = mime.split_once('/') else {
        return Err(format!("MIME-Typ {mime:?} hat kein '/'"));
    };
    if major.is_empty() || minor.is_empty() {
        return Err(format!("MIME-Typ {mime:?} hat leere Haupt- oder Subtyp-Komponente"));
    }
    for c in mime.chars() {
        if !(c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '.' | '+' | '_')) {
            return Err(format!("MIME-Typ {mime:?} enthält unzulässiges Zeichen {c:?}"));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Write-API (nur Code; niemals gegen echte Konfiguration ausführen)
// ---------------------------------------------------------------------------

/// Baut die ConfigEdit-Operationen für `setDefault(mimes, appId)`
/// (Port von `MimeApps::setDefault`).
pub fn build_set_default_ops(
    mimes: &[&str],
    app_id: &str,
    mime_db: &MimeDb,
    user_file: &Path,
    desktop_files: &[PathBuf],
    existing_added: &dyn Fn(&str) -> Vec<String>,
) -> Result<Vec<ConfigEdit>, String> {
    if mimes.is_empty() {
        return Err("Keine MIME-Typen übergeben".into());
    }
    validate_desktop_id(app_id)?;
    for mime in mimes {
        validate_mime_type(mime)?;
    }

    let mut all_names: Vec<String> = Vec::new();
    for mime in mimes {
        for name in mime_db.names(mime) {
            if !all_names.contains(&name) {
                all_names.push(name);
            }
        }
    }

    let mut defaults: Vec<(String, String)> = Vec::new();
    let mut added: Vec<(String, String)> = Vec::new();
    for name in &all_names {
        defaults.push((name.clone(), format!("{app_id};")));
        let mut ids = vec![app_id.to_owned()];
        for id in existing_added(name) {
            if id != app_id && !ids.contains(&id) {
                ids.push(id);
            }
        }
        added.push((name.clone(), format!("{};", ids.join(";"))));
    }

    let mut ops = vec![
        ConfigEdit {
            path: user_file.to_owned(),
            group: "Default Applications".into(),
            keys: defaults.clone(),
            only_existing: false,
        },
        ConfigEdit {
            path: user_file.to_owned(),
            group: "Added Associations".into(),
            keys: added,
            only_existing: false,
        },
    ];
    for desktop_file in desktop_files {
        ops.push(ConfigEdit {
            path: desktop_file.clone(),
            group: "Default Applications".into(),
            keys: defaults.clone(),
            only_existing: true,
        });
    }
    Ok(ops)
}

/// Baut die Ops für `setDefaultForType(mime, appId)`.
pub fn build_set_default_for_type_ops(
    mime: &str,
    app_id: &str,
    mime_db: &MimeDb,
    user_file: &Path,
    desktop_files: &[PathBuf],
    existing_added: &dyn Fn(&str) -> Vec<String>,
) -> Result<Vec<ConfigEdit>, String> {
    build_set_default_ops(&[mime], app_id, mime_db, user_file, desktop_files, existing_added)
}

/// Baut die Ops für `setDefaultForAll(appId)`: die App wird Standard für alle
/// ihre deklarierten Typen.
pub fn build_set_default_for_all_ops(
    catalog: &AppCatalog,
    app_id: &str,
    mime_db: &MimeDb,
    user_file: &Path,
    desktop_files: &[PathBuf],
    existing_added: &dyn Fn(&str) -> Vec<String>,
) -> Result<Vec<ConfigEdit>, String> {
    let entry = catalog
        .find(app_id)
        .ok_or_else(|| format!("App {app_id:?} nicht gefunden"))?;
    if entry.mime_types.is_empty() {
        return Err(format!("App {app_id:?} deklariert keine MIME-Typen"));
    }
    let mimes: Vec<&str> = entry.mime_types.iter().map(String::as_str).collect();
    build_set_default_ops(&mimes, app_id, mime_db, user_file, desktop_files, existing_added)
}

/// Wendet die Schlüssel-Änderungen auf den Inhalt einer mimeapps.list an und
/// liefert den neuen Inhalt. Erhält Kommentare, andere Gruppen und
/// unverwandte Schlüssel (Port von `MimeApps::writeKeys`).
///
/// Rein und testbar; schreibt nicht auf die Platte.
pub fn apply_edit_to_content(
    existing: &str,
    group: &str,
    keys: &[(String, String)],
    only_existing: bool,
) -> String {
    let mut lines: Vec<String> = existing.lines().map(str::to_owned).collect();
    let mut pending: Vec<(String, String)> = keys.to_vec();
    let mut group_start: Option<usize> = None;
    let mut group_end: usize = lines.len();
    let mut changed = false;

    let group_header = format!("[{group}]");

    for i in 0..lines.len() {
        let trimmed = lines[i].trim().to_owned();
        if trimmed.starts_with('[') {
            if group_start.is_some() && group_end == lines.len() {
                group_end = i;
            }
            if trimmed == group_header {
                group_start = Some(i);
                group_end = lines.len();
            }
            continue;
        }
        if group_start.is_none() || group_end != lines.len() {
            continue;
        }
        let mut k = 0;
        while k < pending.len() {
            let prefix = format!("{}=", pending[k].0);
            if trimmed.starts_with(&prefix) {
                lines[i] = format!("{}={}", pending[k].0, pending[k].1);
                pending.remove(k);
                changed = true;
                break;
            }
            k += 1;
        }
    }

    if !only_existing && !pending.is_empty() {
        let added: Vec<String> =
            pending.iter().map(|(k, v)| format!("{k}={v}")).collect();
        match group_start {
            None => {
                if let Some(last) = lines.last() {
                    if !last.trim().is_empty() {
                        lines.push(String::new());
                    }
                }
                lines.push(group_header);
                lines.extend(added);
            }
            Some(start) => {
                let mut at = group_end;
                while at > start + 1 && lines[at - 1].trim().is_empty() {
                    at -= 1;
                }
                for (offset, line) in added.iter().enumerate() {
                    lines.insert(at + offset, line.clone());
                }
            }
        }
        changed = true;
    }

    if !changed {
        return existing.to_owned();
    }
    let mut result = lines.join("\n");
    result.push('\n');
    result
}

/// Schreibt eine ConfigEdit atomar auf die Platte (Temporärdatei + rename).
///
/// **Nur in Tests mit Temporärverzeichnissen aufrufen.** Niemals gegen die
/// echte `~/.config/mimeapps.list`.
pub fn apply_config_edit(edit: &ConfigEdit) -> Result<(), String> {
    let existing = match fs::read_to_string(&edit.path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            if edit.only_existing {
                return Ok(());
            }
            return Err(format!("{} konnte nicht gelesen werden: {e}", edit.path.display()));
        }
    };
    if existing.len() as u64 > MAX_MIMEAPPS_LIST_BYTES {
        return Err(format!(
            "{} ist zu groß ({} Bytes, Limit {}); nicht geschrieben",
            edit.path.display(),
            existing.len(),
            MAX_MIMEAPPS_LIST_BYTES
        ));
    }
    let new_content = apply_edit_to_content(&existing, &edit.group, &edit.keys, edit.only_existing);
    if new_content == existing {
        return Ok(());
    }
    if let Some(parent) = edit.path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("{} konnte nicht angelegt werden: {e}", parent.display()))?;
    }
    let tmp_path = edit.path.with_extension("list.tmp");
    fs::write(&tmp_path, &new_content)
        .map_err(|e| format!("{} konnte nicht geschrieben werden: {e}", tmp_path.display()))?;
    fs::rename(&tmp_path, &edit.path).map_err(|e| {
        format!(
            "{} konnte nicht nach {} verschoben werden: {e}",
            tmp_path.display(),
            edit.path.display()
        )
    })?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Deinstallation (Port von SystemActions::canUninstall/uninstall)
// ---------------------------------------------------------------------------

/// Löst ein Programm für Root-Läufe auf: nur feste Systemverzeichnisse, nur
/// wenn die kanonische Datei und jedes Elternverzeichnis root-eigen und nicht
/// gruppen-/anderen-schreibbar ist (Port von `trusted_executable` in
/// updates.rs).
fn trusted_executable(program: &str) -> Option<PathBuf> {
    if program.is_empty() || program.contains('/') || program.contains('\0') {
        return None;
    }
    for dir in ["/usr/bin", "/usr/sbin", "/bin", "/sbin"] {
        let candidate = Path::new(dir).join(program);
        if let Some(resolved) = trusted_file(&candidate) {
            return Some(resolved);
        }
    }
    None
}

fn trusted_file(candidate: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let canonical = fs::canonicalize(candidate).ok()?;
    let meta = fs::metadata(&canonical).ok()?;
    if !meta.is_file() || meta.mode() & 0o111 == 0 || meta.mode() & 0o022 != 0 || meta.uid() != 0 {
        return None;
    }
    let mut dir = canonical.parent();
    while let Some(current) = dir {
        let meta = fs::metadata(current).ok()?;
        if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return None;
        }
        dir = current.parent();
    }
    Some(canonical)
}

/// Findet das pacman-Paket, dem eine .desktop-Datei gehört (`pacman -Qo`).
fn package_for_desktop_file(desktop_file: &str) -> Option<String> {
    let output = Command::new("pacman")
        .arg("-Qo")
        .arg(desktop_file)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().next()?;
    let marker = line.find(" is owned by ")?;
    let package = line[marker + 13..].split_whitespace().next()?;
    if package.is_empty() {
        None
    } else {
        Some(package.to_owned())
    }
}

/// Prüft, ob eine App deinstalliert werden kann, ohne etwas auszuführen
/// (Port von `SystemActions::canUninstall`).
pub fn inspect_uninstall(desktop_file: &str, is_system_app: bool) -> UninstallInspection {
    let mut result = UninstallInspection {
        desktop_file: desktop_file.to_owned(),
        can_uninstall: false,
        reason: String::new(),
        package: None,
        argv: None,
    };

    if desktop_file.is_empty() {
        result.reason = "Kein Desktop-Dateipfad übergeben".into();
        return result;
    }

    let user_apps_dir = {
        let home = env::var("HOME").unwrap_or_default();
        if let Ok(data_home) = env::var("XDG_DATA_HOME") {
            if !data_home.is_empty() {
                PathBuf::from(data_home).join("applications")
            } else {
                PathBuf::from(&home).join(".local/share/applications")
            }
        } else {
            PathBuf::from(&home).join(".local/share/applications")
        }
    };
    if desktop_file.starts_with(&user_apps_dir.to_string_lossy().into_owned()) {
        result.reason = "Benutzer-Apps aus ~/.local/share/applications sind keine Pakete und können hier nicht deinstalliert werden".into();
        return result;
    }

    if is_system_app {
        result.reason = "System-Apps (Abhängigkeiten von base/mica) werden nicht deinstalliert".into();
        return result;
    }

    let Some(package) = package_for_desktop_file(desktop_file) else {
        result.reason = "Kein pacman-Paket für diese Desktop-Datei gefunden (vielleicht manuell installiert?)".into();
        return result;
    };
    result.package = Some(package.clone());

    let Some(sudo) = trusted_executable("sudo") else {
        result.reason = "Kein vertrauenswürdiges root-eigenes sudo gefunden".into();
        return result;
    };
    let Some(pacman) = trusted_executable("pacman") else {
        result.reason = "Kein vertrauenswürdiges root-eigenes pacman gefunden".into();
        return result;
    };

    let argv = vec![
        sudo.to_string_lossy().into_owned(),
        "-n".into(),
        pacman.to_string_lossy().into_owned(),
        "-Rs".into(),
        package,
    ];
    result.argv = Some(argv);
    result.can_uninstall = true;
    result.reason = "Deinstallation als vertrauenswürdiger sudo -n pacman -Rs-Befehl vorbereitet (wird nicht automatisch ausgeführt)".into();
    result
}

/// Baut das argv für die Deinstallation (nur Code; wird niemals ausgeführt).
///
/// Validiert den Paketnamen, löst sudo und pacman über `trusted_executable`
/// absolut auf und liefert `["<sudo>", "-n", "<pacman>", "-Rs", "<paket>"]`.
/// Kein pkexec, kein run0, keine Shell.
pub fn build_uninstall_argv(desktop_file: &str, package: &str) -> Result<Vec<String>, String> {
    if package.is_empty() {
        return Err("Paketname ist leer".into());
    }
    if package.len() > 256 {
        return Err(format!("Paketname ist zu lang ({} Zeichen)", package.len()));
    }
    for c in package.chars() {
        if !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+' | '@')) {
            return Err(format!("Paketname {package:?} enthält unzulässiges Zeichen {c:?}"));
        }
    }
    if !desktop_file.starts_with('/') {
        return Err(format!("Desktop-Dateipfad {desktop_file:?} ist nicht absolut"));
    }

    let sudo = trusted_executable("sudo")
        .ok_or_else(|| "Kein vertrauenswürdiges root-eigenes sudo gefunden".to_owned())?;
    let pacman = trusted_executable("pacman")
        .ok_or_else(|| "Kein vertrauenswürdiges root-eigenes pacman gefunden".to_owned())?;

    Ok(vec![
        sudo.to_string_lossy().into_owned(),
        "-n".into(),
        pacman.to_string_lossy().into_owned(),
        "-Rs".into(),
        package.to_owned(),
    ])
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn temp_dir() -> PathBuf {
        let dir = env::temp_dir().join(format!(
            "mica-apps-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut f = fs::File::create(path).unwrap();
        f.write_all(content.as_bytes()).unwrap();
    }

    fn make_catalog(apps: &[(&str, &str, &[&str])]) -> AppCatalog {
        let entries: Vec<DesktopApp> = apps
            .iter()
            .map(|(id, name, mimes)| DesktopApp {
                id: id.to_string(),
                path: PathBuf::from(format!("/usr/share/applications/{id}")),
                name: name.to_string(),
                icon: format!("{}-icon", id.trim_end_matches(".desktop")),
                mime_types: mimes.iter().map(|s| s.to_string()).collect(),
                ..Default::default()
            })
            .collect();
        AppCatalog { entries, errors: Vec::new() }
    }

    fn empty_mime_db() -> MimeDb {
        MimeDb::default()
    }

    fn empty_mime_apps() -> MimeApps {
        MimeApps::default()
    }

    // ----- Desktop-Parsing -----

    #[test]
    fn parses_simple_desktop_file() {
        let content = "[Desktop Entry]\n\
                       Type=Application\n\
                       Name=Firefox\n\
                       Comment=Web browser\n\
                       Exec=firefox %u\n\
                       Icon=firefox\n\
                       MimeType=x-scheme-handler/http;x-scheme-handler/https;text/html;\n\
                       Categories=Network;WebBrowser;\n";
        let parsed = parse_desktop_content(content, &["de"]);
        assert!(parsed.visible);
        assert_eq!(parsed.name, "Firefox");
        assert_eq!(parsed.comment, "Web browser");
        assert_eq!(parsed.icon, "firefox");
        assert_eq!(parsed.raw_exec, "firefox %u");
        assert_eq!(parsed.exec, "firefox");
        assert_eq!(
            parsed.mime_types,
            vec!["x-scheme-handler/http", "x-scheme-handler/https", "text/html"]
        );
        assert_eq!(parsed.categories, vec!["Network", "WebBrowser"]);
    }

    #[test]
    fn parses_localized_names() {
        let content = "[Desktop Entry]\n\
                       Type=Application\n\
                       Name=Editor\n\
                       Name[de]=Editor DE\n\
                       Name[de_DE]=Editor DE DE\n\
                       Exec=editor\n";
        let parsed = parse_desktop_content(content, &["de_DE", "de"]);
        assert_eq!(parsed.name, "Editor DE DE");
        let parsed = parse_desktop_content(content, &["de"]);
        assert_eq!(parsed.name, "Editor DE");
        let parsed = parse_desktop_content(content, &["fr"]);
        assert_eq!(parsed.name, "Editor");
    }

    #[test]
    fn filters_hidden_and_nodisplay() {
        let hidden = "[Desktop Entry]\nType=Application\nName=X\nExec=x\nHidden=true\n";
        assert!(!parse_desktop_content(hidden, &["de"]).visible);
        let nodisplay = "[Desktop Entry]\nType=Application\nName=X\nExec=x\nNoDisplay=true\n";
        assert!(!parse_desktop_content(nodisplay, &["de"]).visible);
        let not_mica = "[Desktop Entry]\nType=Application\nName=X\nExec=x\nNotShowIn=Mica;\n";
        assert!(!parse_desktop_content(not_mica, &["de"]).visible);
        let only_kde = "[Desktop Entry]\nType=Application\nName=X\nExec=x\nOnlyShowIn=KDE;\n";
        assert!(parse_desktop_content(only_kde, &["de"]).visible);
        let only_gnome = "[Desktop Entry]\nType=Application\nName=X\nExec=x\nOnlyShowIn=GNOME;\n";
        assert!(!parse_desktop_content(only_gnome, &["de"]).visible);
        let link_type = "[Desktop Entry]\nType=Link\nName=X\nExec=x\n";
        assert!(!parse_desktop_content(link_type, &["de"]).visible);
    }

    #[test]
    fn unescapes_string_values() {
        assert_eq!(unescape(r"a\sb"), "a b");
        assert_eq!(unescape(r"a\nb"), "a\nb");
        assert_eq!(unescape(r"a\tb"), "a\tb");
        assert_eq!(unescape(r"a\\b"), r"a\b");
        assert_eq!(unescape(r"a\xb"), r"a\xb");
        assert_eq!(unescape("plain"), "plain");
    }

    #[test]
    fn cleans_exec_field_codes() {
        assert_eq!(clean_exec("firefox %u"), "firefox");
        assert_eq!(clean_exec("firefox %f %u"), "firefox");
        assert_eq!(clean_exec("app --flag %F"), "app --flag");
        assert_eq!(clean_exec("app %%"), "app %");
        assert_eq!(clean_exec("app %i %c %k"), "app");
        assert_eq!(clean_exec("  app   --foo  "), "app --foo");
    }

    #[test]
    fn detects_helper_apps() {
        assert!(is_helper_app("assistant.desktop"));
        assert!(is_helper_app("qt6-designer.desktop"));
        assert!(is_helper_app("linguist.desktop"));
        assert!(is_helper_app("mica-report.desktop"));
        assert!(!is_helper_app("firefox.desktop"));
        assert!(!is_helper_app("org.kde.dolphin.desktop"));
        assert!(!is_helper_app("my-assistant-pro.desktop"));
    }

    #[test]
    fn rejects_missing_name_or_exec() {
        let no_name = "[Desktop Entry]\nType=Application\nExec=x\n";
        assert!(!parse_desktop_content(no_name, &["de"]).visible);
        let no_exec = "[Desktop Entry]\nType=Application\nName=X\n";
        assert!(!parse_desktop_content(no_exec, &["de"]).visible);
    }

    #[test]
    fn parse_desktop_handles_actions_groups() {
        let content = "[Desktop Entry]\n\
                       Type=Application\n\
                       Name=Browser\n\
                       Exec=browser\n\
                       Actions=new-window;\n\
                       \n\
                       [Desktop Action new-window]\n\
                       Name=New Window\n\
                       Exec=browser --new-window\n";
        let parsed = parse_desktop_content(content, &["de"]);
        assert!(parsed.visible);
        assert_eq!(parsed.name, "Browser");
    }

    #[test]
    fn parse_desktop_handles_comments_and_empty_lines() {
        let content = "# Kommentar\n\n[Desktop Entry]\n# Noch ein Kommentar\nType=Application\n\nName=App\nExec=app\n";
        let parsed = parse_desktop_content(content, &["de"]);
        assert!(parsed.visible);
        assert_eq!(parsed.name, "App");
    }

    #[test]
    fn parse_desktop_skips_lines_without_group() {
        let content = "Name=NoGroup\n[Desktop Entry]\nType=Application\nName=App\nExec=app\n";
        let parsed = parse_desktop_content(content, &["de"]);
        assert!(parsed.visible);
        assert_eq!(parsed.name, "App");
    }

    // ----- Katalog und Suche -----

    #[test]
    fn catalog_search_scoring() {
        let catalog = make_catalog(&[
            ("firefox.desktop", "Firefox", &["x-scheme-handler/http"]),
            ("firefox-dev.desktop", "Firefox Developer", &[]),
            ("kate.desktop", "Kate", &["text/plain"]),
            ("writer.desktop", "LibreOffice Writer", &["application/msword"]),
        ]);
        assert_eq!(catalog.search("", false).len(), 4);
        let results = catalog.search("firefox", false);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].id, "firefox.desktop");
        let results = catalog.search("office", false);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, "writer.desktop");
        assert!(catalog.search("nonexistent", false).is_empty());
    }

    #[test]
    fn catalog_search_hide_system() {
        let mut catalog = make_catalog(&[
            ("firefox.desktop", "Firefox", &[]),
            ("system-tool.desktop", "System Tool", &[]),
        ]);
        catalog.entries[1].is_system = true;
        assert_eq!(catalog.search("", false).len(), 2);
        let visible = catalog.search("", true);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, "firefox.desktop");
    }

    #[test]
    fn catalog_load_from_temp_dirs() {
        let dir = temp_dir();
        let apps_dir = dir.join("applications");
        write_file(
            &apps_dir.join("firefox.desktop"),
            "[Desktop Entry]\nType=Application\nName=Firefox\nExec=firefox %u\nIcon=firefox\nMimeType=x-scheme-handler/http;\n",
        );
        write_file(
            &apps_dir.join("kate.desktop"),
            "[Desktop Entry]\nType=Application\nName=Kate\nExec=kate\nMimeType=text/plain;\n",
        );
        write_file(
            &apps_dir.join("hidden.desktop"),
            "[Desktop Entry]\nType=Application\nName=Hidden\nExec=hidden\nHidden=true\n",
        );
        write_file(
            &apps_dir.join("designer.desktop"),
            "[Desktop Entry]\nType=Application\nName=Designer\nExec=designer\n",
        );

        let catalog = AppCatalog::load_from(&[apps_dir.clone()]).unwrap();
        assert_eq!(catalog.entries.len(), 2);
        assert!(catalog.find("firefox.desktop").is_some());
        assert!(catalog.find("kate.desktop").is_some());
        assert!(catalog.find("hidden.desktop").is_none());
        assert!(catalog.find("designer.desktop").is_none());

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn catalog_first_occurrence_wins() {
        let dir = temp_dir();
        let user_dir = dir.join("user/applications");
        let system_dir = dir.join("system/applications");
        write_file(
            &user_dir.join("app.desktop"),
            "[Desktop Entry]\nType=Application\nName=User App\nExec=user-app\n",
        );
        write_file(
            &system_dir.join("app.desktop"),
            "[Desktop Entry]\nType=Application\nName=System App\nExec=system-app\n",
        );
        let catalog = AppCatalog::load_from(&[user_dir, system_dir]).unwrap();
        assert_eq!(catalog.entries.len(), 1);
        assert_eq!(catalog.entries[0].name, "User App");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn catalog_subdirectory_id_uses_dash() {
        let dir = temp_dir();
        let apps_dir = dir.join("applications");
        write_file(
            &apps_dir.join("kde/org.kde.dolphin.desktop"),
            "[Desktop Entry]\nType=Application\nName=Dolphin\nExec=dolphin\n",
        );
        let catalog = AppCatalog::load_from(&[apps_dir]).unwrap();
        assert_eq!(catalog.entries.len(), 1);
        assert_eq!(catalog.entries[0].id, "kde-org.kde.dolphin.desktop");
        fs::remove_dir_all(&dir).ok();
    }

    // ----- Kategorie-Tabelle -----

    #[test]
    fn category_table_has_15_entries_in_old_order() {
        assert_eq!(CATEGORIES.len(), 15);
        let keys: Vec<&str> = CATEGORIES.iter().map(|c| c.key).collect();
        assert_eq!(
            keys,
            vec![
                "web", "mail", "music", "video", "image", "pdf", "text", "files",
                "archive", "document", "spreadsheet", "presentation", "ebook",
                "calendar", "torrent",
            ]
        );
    }

    #[test]
    fn category_web_has_browser_mimes_first() {
        let web = find_category("web").unwrap();
        assert_eq!(web.mimes[0], "x-scheme-handler/http");
        assert!(web.mimes.contains(&"x-scheme-handler/https"));
        assert!(web.mimes.contains(&"text/html"));
        assert!(web.mimes.contains(&"application/xhtml+xml"));
    }

    #[test]
    fn find_category_by_key() {
        assert!(find_category("web").is_some());
        assert!(find_category("torrent").is_some());
        assert!(find_category("nonexistent").is_none());
    }

    // ----- MIME-Datenbank -----

    #[test]
    fn mime_db_names_resolves_aliases() {
        let mut db = MimeDb::default();
        db.aliases
            .insert("application/x-mica-legacy".into(), "application/x-mica-canonical".into());
        let names = db.names("application/x-mica-legacy");
        assert!(names.contains(&"application/x-mica-legacy".to_owned()));
        assert!(names.contains(&"application/x-mica-canonical".to_owned()));
        let names = db.names("application/x-mica-canonical");
        assert!(names.contains(&"application/x-mica-legacy".to_owned()));
    }

    #[test]
    fn mime_db_with_ancestors_includes_parents() {
        let mut db = MimeDb::default();
        db.parents
            .insert("text/x-python".into(), vec!["text/plain".into()]);
        db.parents
            .insert("image/jpeg".into(), vec!["image".into()]);
        let ancestors = db.with_ancestors("text/x-python");
        assert!(ancestors.contains(&"text/x-python".to_owned()));
        assert!(ancestors.contains(&"text/plain".to_owned()));
        let ancestors = db.with_ancestors("image/jpeg");
        assert!(ancestors.contains(&"image".to_owned()));
    }

    #[test]
    fn mime_db_extension_lookup() {
        let mut db = MimeDb::default();
        db.extension_to_mime
            .insert("pdf".into(), "application/pdf".into());
        db.extension_to_mime
            .insert("mkv".into(), "video/x-matroska".into());
        assert_eq!(db.mime_for_extension("pdf"), Some("application/pdf".into()));
        assert_eq!(db.mime_for_extension(".PDF"), Some("application/pdf".into()));
        assert_eq!(db.mime_for_extension("nonexistent"), None);
    }

    // ----- mimeinfo.cache -----

    #[test]
    fn parses_mimeinfo_cache() {
        let content = "[MIME Cache]\n\
                       application/gzip=mica-files.desktop;\n\
                       application/pdf=okular.desktop;firefox.desktop;\n\
                       text/plain=kate.desktop;\n\
                       \n\
                       [Other Group]\n\
                       ignored=value;\n";
        let cache = MimeInfoCache::parse_content(content);
        assert_eq!(cache.apps_for("application/gzip"), vec!["mica-files.desktop".to_owned()]);
        assert_eq!(
            cache.apps_for("application/pdf"),
            vec!["okular.desktop".to_owned(), "firefox.desktop".to_owned()]
        );
        assert_eq!(cache.apps_for("text/plain"), vec!["kate.desktop".to_owned()]);
        assert!(cache.apps_for("ignored").is_empty());
        assert!(cache.apps_for("application/x-unknown").is_empty());
    }

    #[test]
    fn mimeinfo_cache_parser_handles_empty_values() {
        let content = "[MIME Cache]\napp/pdf=;\ntext/plain=kate.desktop;\n";
        let cache = MimeInfoCache::parse_content(content);
        assert!(cache.apps_for("app/pdf").is_empty());
        assert_eq!(cache.apps_for("text/plain"), vec!["kate.desktop".to_owned()]);
    }

    // ----- mimeapps.list Lesen -----

    #[test]
    fn parses_mimeapps_list() {
        let content = "[Default Applications]\n\
                       text/html=firefox.desktop;\n\
                       x-scheme-handler/http=firefox.desktop;brave.desktop;\n\
                       \n\
                       [Added Associations]\n\
                       text/plain=kate.desktop;okular.desktop;\n";
        let list = MimeAppsList::parse_content(content);
        assert_eq!(
            list.values("Default Applications", "text/html"),
            vec!["firefox.desktop".to_owned()]
        );
        assert_eq!(
            list.values("Default Applications", "x-scheme-handler/http"),
            vec!["firefox.desktop".to_owned(), "brave.desktop".to_owned()]
        );
        assert_eq!(
            list.values("Added Associations", "text/plain"),
            vec!["kate.desktop".to_owned(), "okular.desktop".to_owned()]
        );
        assert!(list.values("Default Applications", "fehlt").is_empty());
        assert!(list.values("Fehlende Gruppe", "text/html").is_empty());
    }

    #[test]
    fn mimeapps_list_parser_handles_crlf_and_whitespace() {
        let content = "[Default Applications]\r\n  text/plain = kate.desktop ; \r\n";
        let list = MimeAppsList::parse_content(content);
        assert_eq!(
            list.values("Default Applications", "text/plain"),
            vec!["kate.desktop".to_owned()]
        );
    }

    #[test]
    fn mimeapps_default_for_skips_uninstalled() {
        let dir = temp_dir();
        let path = dir.join("mimeapps.list");
        write_file(&path, "[Default Applications]\ntext/plain=nicht-da.desktop;kate.desktop;\n");
        let mime_apps = MimeApps::load_from(&[path]);
        let db = empty_mime_db();
        let catalog = make_catalog(&[("kate.desktop", "Kate", &["text/plain"])]);
        let installed = |id: &str| catalog.find(id).is_some();
        assert_eq!(
            mime_apps.default_for("text/plain", &db, &installed),
            Some("kate.desktop".into())
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn mimeapps_default_for_uses_aliases() {
        let dir = temp_dir();
        let path = dir.join("mimeapps.list");
        write_file(&path, "[Default Applications]\napplication/x-mica-legacy=kate.desktop;\n");
        let mime_apps = MimeApps::load_from(&[path]);
        let mut db = MimeDb::default();
        db.aliases
            .insert("application/x-mica-legacy".into(), "application/x-mica-canonical".into());
        let catalog = make_catalog(&[("kate.desktop", "Kate", &[])]);
        let installed = |id: &str| catalog.find(id).is_some();
        assert_eq!(
            mime_apps.default_for("application/x-mica-canonical", &db, &installed),
            Some("kate.desktop".into())
        );
        fs::remove_dir_all(&dir).ok();
    }

    // ----- Kandidaten und Kategorien -----

    #[test]
    fn candidates_for_finds_apps_by_mime_type() {
        let catalog = make_catalog(&[
            ("firefox.desktop", "Firefox", &["x-scheme-handler/http", "text/html"]),
            ("brave.desktop", "Brave", &["x-scheme-handler/http"]),
            ("kate.desktop", "Kate", &["text/plain"]),
        ]);
        let mime_apps = empty_mime_apps();
        let db = empty_mime_db();
        let candidates = candidates_for(&catalog, &mime_apps, &db, &["x-scheme-handler/http"], "");
        assert_eq!(candidates.len(), 2);
        assert!(candidates.iter().any(|c| c.id == "firefox.desktop"));
        assert!(candidates.iter().any(|c| c.id == "brave.desktop"));
        assert!(!candidates.iter().any(|c| c.id == "kate.desktop"));
    }

    #[test]
    fn candidates_for_puts_current_first() {
        let catalog = make_catalog(&[
            ("firefox.desktop", "Firefox", &["x-scheme-handler/http"]),
            ("brave.desktop", "Brave", &["x-scheme-handler/http"]),
        ]);
        let mime_apps = empty_mime_apps();
        let db = empty_mime_db();
        let candidates = candidates_for(
            &catalog, &mime_apps, &db, &["x-scheme-handler/http"], "brave.desktop",
        );
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].id, "brave.desktop");
    }

    #[test]
    fn candidates_for_deduplicates_by_name() {
        let catalog = make_catalog(&[
            ("app1.desktop", "Editor", &["text/plain"]),
            ("app2.desktop", "Editor", &["text/plain"]),
            ("app3.desktop", "Anderer", &["text/plain"]),
        ]);
        let mime_apps = empty_mime_apps();
        let db = empty_mime_db();
        let candidates = candidates_for(&catalog, &mime_apps, &db, &["text/plain"], "");
        assert_eq!(candidates.len(), 2);
    }

    #[test]
    fn candidates_for_includes_added_associations() {
        let dir = temp_dir();
        let path = dir.join("mimeapps.list");
        write_file(&path, "[Added Associations]\ntext/plain=okular.desktop;\n");
        let mime_apps = MimeApps::load_from(&[path]);
        let catalog = make_catalog(&[
            ("kate.desktop", "Kate", &["text/plain"]),
            ("okular.desktop", "Okular", &["application/pdf"]),
        ]);
        let db = empty_mime_db();
        let candidates = candidates_for(&catalog, &mime_apps, &db, &["text/plain"], "");
        assert!(candidates.iter().any(|c| c.id == "kate.desktop"));
        assert!(candidates.iter().any(|c| c.id == "okular.desktop"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn categories_reflect_current_default() {
        let dir = temp_dir();
        let path = dir.join("mimeapps.list");
        write_file(&path, "[Default Applications]\nx-scheme-handler/http=firefox.desktop;\n");
        let mime_apps = MimeApps::load_from(&[path]);
        let catalog = make_catalog(&[
            ("firefox.desktop", "Firefox", &["x-scheme-handler/http", "x-scheme-handler/https"]),
            ("brave.desktop", "Brave", &["x-scheme-handler/http"]),
        ]);
        let db = empty_mime_db();
        let cats = categories(&catalog, &mime_apps, &db);
        assert_eq!(cats.len(), 15);
        let web = cats.iter().find(|c| c.key == "web").unwrap();
        assert!(web.current.is_some());
        assert_eq!(web.current.as_ref().unwrap().id, "firefox.desktop");
        assert_eq!(web.candidates[0].id, "firefox.desktop");
        fs::remove_dir_all(&dir).ok();
    }

    // ----- lookup (Typ-/Link-Suche) -----

    #[test]
    fn lookup_by_extension() {
        let mut db = MimeDb::default();
        db.extension_to_mime
            .insert("pdf".into(), "application/pdf".into());
        let catalog = make_catalog(&[("okular.desktop", "Okular", &["application/pdf"])]);
        let mime_apps = empty_mime_apps();
        let result = lookup(&catalog, &mime_apps, &db, ".pdf");
        assert!(result.found);
        assert_eq!(result.mime, "application/pdf");
        assert_eq!(result.label, "PDF-Dokument");
        let result = lookup(&catalog, &mime_apps, &db, "pdf");
        assert!(result.found);
        assert_eq!(result.mime, "application/pdf");
    }

    #[test]
    fn lookup_by_mime_type() {
        let catalog = make_catalog(&[("okular.desktop", "Okular", &["application/pdf"])]);
        let mime_apps = empty_mime_apps();
        let db = empty_mime_db();
        let result = lookup(&catalog, &mime_apps, &db, "application/pdf");
        assert!(result.found);
        assert_eq!(result.mime, "application/pdf");
    }

    #[test]
    fn lookup_by_scheme() {
        let catalog =
            make_catalog(&[("firefox.desktop", "Firefox", &["x-scheme-handler/mailto"])]);
        let mime_apps = empty_mime_apps();
        let db = empty_mime_db();
        let result = lookup(&catalog, &mime_apps, &db, "mailto");
        assert!(result.found);
        assert_eq!(result.mime, "x-scheme-handler/mailto");
        assert_eq!(result.label, "MAILTO links:");
        assert_eq!(result.patterns, "mailto:");
        let result = lookup(&catalog, &mime_apps, &db, "mailto:");
        assert!(result.found);
        let result = lookup(&catalog, &mime_apps, &db, "x-scheme-handler/mailto");
        assert!(result.found);
    }

    #[test]
    fn lookup_not_found() {
        let catalog = make_catalog(&[]);
        let mime_apps = empty_mime_apps();
        let db = empty_mime_db();
        assert!(!lookup(&catalog, &mime_apps, &db, "").found);
        assert!(!lookup(&catalog, &mime_apps, &db, "  ").found);
        assert!(!lookup(&catalog, &mime_apps, &db, ".nonexistent").found);
        assert!(!lookup(&catalog, &mime_apps, &db, "unknownscheme").found);
    }

    // ----- types_of und apps_with_types -----

    #[test]
    fn types_of_lists_app_types_with_default_state() {
        let dir = temp_dir();
        let path = dir.join("mimeapps.list");
        write_file(
            &path,
            "[Default Applications]\ntext/plain=kate.desktop;\napplication/pdf=okular.desktop;\n",
        );
        let mime_apps = MimeApps::load_from(&[path]);
        let catalog = make_catalog(&[
            ("kate.desktop", "Kate", &["text/plain", "text/x-python"]),
            ("okular.desktop", "Okular", &["application/pdf"]),
        ]);
        let db = empty_mime_db();
        let types = types_of(&catalog, &mime_apps, &db, "kate.desktop");
        assert_eq!(types.len(), 2);
        let plain = types.iter().find(|t| t.mime == "text/plain").unwrap();
        assert!(plain.is_default);
        let python = types.iter().find(|t| t.mime == "text/x-python").unwrap();
        assert!(!python.is_default);
        assert!(types_of(&catalog, &mime_apps, &db, "fehlt.desktop").is_empty());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn apps_with_types_filters_and_counts() {
        let catalog = make_catalog(&[
            ("kate.desktop", "Kate", &["text/plain", "text/x-python", "text/x-c"]),
            ("okular.desktop", "Okular", &["application/pdf"]),
            ("firefox.desktop", "Firefox", &[]),
        ]);
        let all = apps_with_types(&catalog, "");
        assert_eq!(all.len(), 2);
        let kate = all.iter().find(|a| a.id == "kate.desktop").unwrap();
        assert_eq!(kate.count, 3);
        let filtered = apps_with_types(&catalog, "ok");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "okular.desktop");
    }

    // ----- describe_type -----

    #[test]
    fn describe_known_types() {
        let db = empty_mime_db();
        let desc = describe_type("application/pdf", &db);
        assert_eq!(desc.label, "PDF-Dokument");
        assert_eq!(desc.patterns, ".pdf");
        assert_eq!(desc.icon, "application-pdf");
        let desc = describe_type("text/plain", &db);
        assert_eq!(desc.label, "Textdatei");
        let desc = describe_type("image/jpeg", &db);
        assert_eq!(desc.label, "JPEG-Bild");
    }

    #[test]
    fn describe_scheme_handler() {
        let db = empty_mime_db();
        let desc = describe_type("x-scheme-handler/mailto", &db);
        assert_eq!(desc.label, "MAILTO links:");
        assert_eq!(desc.patterns, "mailto:");
        assert_eq!(desc.icon, "text-html");
        let desc = describe_type("x-scheme-handler/https", &db);
        assert_eq!(desc.label, "HTTPS links:");
    }

    #[test]
    fn describe_unknown_type_derives_label() {
        let db = empty_mime_db();
        let desc = describe_type("application/x-unknown-thing", &db);
        assert_eq!(desc.label, "X-unknown-thing");
        assert_eq!(desc.icon, "unknown");
    }

    // ----- Validierung -----

    #[test]
    fn validates_desktop_ids() {
        assert!(validate_desktop_id("firefox.desktop").is_ok());
        assert!(validate_desktop_id("org.kde.dolphin.desktop").is_ok());
        assert!(validate_desktop_id("my-app+extra.desktop").is_ok());
        assert!(validate_desktop_id("").is_err());
        assert!(validate_desktop_id("../etc/passwd").is_err());
        assert!(validate_desktop_id("foo/bar.desktop").is_err());
        assert!(validate_desktop_id("no-extension").is_err());
        assert!(validate_desktop_id("shell;rm -rf.desktop").is_err());
        assert!(validate_desktop_id("app$(whoami).desktop").is_err());
    }

    #[test]
    fn validates_mime_types() {
        assert!(validate_mime_type("text/plain").is_ok());
        assert!(validate_mime_type("application/vnd.oasis.opendocument.text").is_ok());
        assert!(validate_mime_type("x-scheme-handler/http").is_ok());
        assert!(validate_mime_type("image/svg+xml").is_ok());
        assert!(validate_mime_type("").is_err());
        assert!(validate_mime_type("no-slash").is_err());
        assert!(validate_mime_type("/missing-major").is_err());
        assert!(validate_mime_type("missing-minor/").is_err());
        assert!(validate_mime_type("text/pl ain").is_err());
        assert!(validate_mime_type("text/plain;rm -rf").is_err());
    }

    // ----- Write-API: atomare Config-Edits -----

    #[test]
    fn apply_edit_preserves_unrelated_content() {
        let existing = "# ein Kommentar\n\
                        [Added Associations]\n\
                        text/plain=okular.desktop;\n\
                        \n\
                        [Default Applications]\n\
                        image/png=gwenview.desktop;\n\
                        \n\
                        [Other]\n\
                        key=value\n";
        let keys = vec![(
            "text/plain".to_owned(),
            "kate.desktop;okular.desktop;".to_owned(),
        )];
        let result = apply_edit_to_content(existing, "Added Associations", &keys, false);
        assert!(result.contains("# ein Kommentar"));
        assert!(result.contains("image/png=gwenview.desktop;"));
        assert!(result.contains("[Other]\nkey=value"));
        assert!(result.contains("text/plain=kate.desktop;okular.desktop;"));
    }

    #[test]
    fn apply_edit_adds_missing_group() {
        let existing = "[Default Applications]\nimage/png=gwenview.desktop;\n";
        let keys = vec![("text/plain".to_owned(), "kate.desktop;".to_owned())];
        let result = apply_edit_to_content(existing, "Added Associations", &keys, false);
        assert!(result.contains("[Added Associations]"));
        assert!(result.contains("text/plain=kate.desktop;"));
        assert!(result.contains("image/png=gwenview.desktop;"));
    }

    #[test]
    fn apply_edit_adds_missing_key_to_existing_group() {
        let existing = "[Default Applications]\nimage/png=gwenview.desktop;\n";
        let keys = vec![("text/plain".to_owned(), "kate.desktop;".to_owned())];
        let result = apply_edit_to_content(existing, "Default Applications", &keys, false);
        assert!(result.contains("image/png=gwenview.desktop;"));
        assert!(result.contains("text/plain=kate.desktop;"));
    }

    #[test]
    fn apply_edit_only_existing_skips_missing_keys() {
        let existing = "[Default Applications]\nimage/png=gwenview.desktop;\n";
        let keys = vec![("text/plain".to_owned(), "kate.desktop;".to_owned())];
        let result = apply_edit_to_content(existing, "Default Applications", &keys, true);
        assert!(!result.contains("text/plain"));
        assert!(result.contains("image/png=gwenview.desktop;"));
    }

    #[test]
    fn apply_edit_only_existing_updates_present_keys() {
        let existing = "[Default Applications]\ntext/plain=alt.desktop;\n";
        let keys = vec![("text/plain".to_owned(), "neu.desktop;".to_owned())];
        let result = apply_edit_to_content(existing, "Default Applications", &keys, true);
        assert!(result.contains("text/plain=neu.desktop;"));
        assert!(!result.contains("alt.desktop"));
    }

    #[test]
    fn apply_edit_no_change_returns_original() {
        let existing = "[Default Applications]\ntext/plain=kate.desktop;\n";
        let keys = vec![("text/plain".to_owned(), "kate.desktop;".to_owned())];
        let result = apply_edit_to_content(existing, "Default Applications", &keys, false);
        assert_eq!(result, existing);
    }

    #[test]
    fn apply_config_edit_roundtrip_in_temp_dir() {
        let dir = temp_dir();
        let path = dir.join("mimeapps.list");
        write_file(
            &path,
            "# Kommentar\n[Added Associations]\ntext/plain=okular.desktop;\n\n[Default Applications]\nimage/png=gwenview.desktop;\n\n[Other]\nkey=value\n",
        );
        let edit = ConfigEdit {
            path: path.clone(),
            group: "Default Applications".into(),
            keys: vec![("text/plain".to_owned(), "kate.desktop;".to_owned())],
            only_existing: false,
        };
        apply_config_edit(&edit).unwrap();
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("# Kommentar"));
        assert!(content.contains("text/plain=kate.desktop;"));
        assert!(content.contains("image/png=gwenview.desktop;"));
        assert!(content.contains("[Other]\nkey=value"));
        assert!(content.contains("text/plain=okular.desktop;"));
        assert!(!path.with_extension("list.tmp").exists());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn apply_config_edit_creates_missing_file() {
        let dir = temp_dir();
        let path = dir.join("sub/mimeapps.list");
        let edit = ConfigEdit {
            path: path.clone(),
            group: "Default Applications".into(),
            keys: vec![("application/pdf".to_owned(), "okular.desktop;".to_owned())],
            only_existing: false,
        };
        apply_config_edit(&edit).unwrap();
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("[Default Applications]"));
        assert!(content.contains("application/pdf=okular.desktop;"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn build_set_default_ops_validates_input() {
        let db = empty_mime_db();
        let user_file = PathBuf::from("/tmp/test-mimeapps.list");
        let existing_added = |_: &str| Vec::new();
        assert!(build_set_default_ops(
            &["text/plain"], "../evil.desktop", &db, &user_file, &[], &existing_added,
        )
        .is_err());
        assert!(build_set_default_ops(
            &["kein slash"], "kate.desktop", &db, &user_file, &[], &existing_added,
        )
        .is_err());
        assert!(
            build_set_default_ops(&[], "kate.desktop", &db, &user_file, &[], &existing_added)
                .is_err()
        );
    }

    #[test]
    fn build_set_default_ops_produces_defaults_and_added() {
        let db = empty_mime_db();
        let user_file = PathBuf::from("/tmp/test-mimeapps.list");
        let existing_added = |mime: &str| {
            if mime == "text/plain" {
                vec!["okular.desktop".to_owned()]
            } else {
                Vec::new()
            }
        };
        let ops = build_set_default_ops(
            &["text/plain"], "kate.desktop", &db, &user_file, &[], &existing_added,
        )
        .unwrap();
        assert_eq!(ops.len(), 2);
        assert_eq!(ops[0].group, "Default Applications");
        assert!(ops[0]
            .keys
            .contains(&("text/plain".to_owned(), "kate.desktop;".to_owned())));
        assert_eq!(ops[1].group, "Added Associations");
        assert!(ops[1].keys.contains(&(
            "text/plain".to_owned(),
            "kate.desktop;okular.desktop;".to_owned()
        )));
    }

    #[test]
    fn build_set_default_ops_includes_alias_names() {
        let mut db = MimeDb::default();
        db.aliases
            .insert("application/x-mica-legacy".into(), "application/x-mica-canonical".into());
        let user_file = PathBuf::from("/tmp/test-mimeapps.list");
        let existing_added = |_: &str| Vec::new();
        let ops = build_set_default_ops(
            &["application/x-mica-canonical"],
            "kate.desktop",
            &db,
            &user_file,
            &[],
            &existing_added,
        )
        .unwrap();
        let default_keys: Vec<&str> = ops[0].keys.iter().map(|(k, _)| k.as_str()).collect();
        assert!(default_keys.contains(&"application/x-mica-canonical"));
        assert!(default_keys.contains(&"application/x-mica-legacy"));
    }

    #[test]
    fn build_set_default_for_all_uses_app_mime_types() {
        let catalog =
            make_catalog(&[("kate.desktop", "Kate", &["text/plain", "text/x-python"])]);
        let db = empty_mime_db();
        let user_file = PathBuf::from("/tmp/test-mimeapps.list");
        let existing_added = |_: &str| Vec::new();
        let ops = build_set_default_for_all_ops(
            &catalog, "kate.desktop", &db, &user_file, &[], &existing_added,
        )
        .unwrap();
        let default_keys: Vec<&str> = ops[0].keys.iter().map(|(k, _)| k.as_str()).collect();
        assert!(default_keys.contains(&"text/plain"));
        assert!(default_keys.contains(&"text/x-python"));
        assert!(build_set_default_for_all_ops(
            &catalog, "fehlt.desktop", &db, &user_file, &[], &existing_added,
        )
        .is_err());
    }

    // ----- Uninstall: argv-Validierung und Builder -----

    #[test]
    fn build_uninstall_argv_validates_package_name() {
        assert!(build_uninstall_argv("/usr/share/applications/x.desktop", "").is_err());
        assert!(
            build_uninstall_argv("/usr/share/applications/x.desktop", "paket; rm -rf /").is_err()
        );
        assert!(
            build_uninstall_argv("/usr/share/applications/x.desktop", "paket$(whoami)").is_err()
        );
        assert!(build_uninstall_argv("/usr/share/applications/x.desktop", "paket`id`").is_err());
        assert!(build_uninstall_argv("relative/path.desktop", "paket").is_err());
    }

    #[test]
    fn build_uninstall_argv_rejects_relative_desktop_path() {
        assert!(build_uninstall_argv("app.desktop", "paket").is_err());
        assert!(build_uninstall_argv("", "paket").is_err());
    }

    #[test]
    fn inspect_uninstall_rejects_user_apps() {
        let home = env::var("HOME").unwrap_or_default();
        let user_desktop = format!("{home}/.local/share/applications/my-app.desktop");
        let result = inspect_uninstall(&user_desktop, false);
        assert!(!result.can_uninstall);
        assert!(result.reason.contains("Benutzer-Apps"));
        assert!(result.argv.is_none());
    }

    #[test]
    fn inspect_uninstall_rejects_system_apps() {
        let result = inspect_uninstall("/usr/share/applications/tool.desktop", true);
        assert!(!result.can_uninstall);
        assert!(result.reason.contains("System-Apps"));
        assert!(result.argv.is_none());
    }

    #[test]
    fn inspect_uninstall_rejects_empty_path() {
        let result = inspect_uninstall("", false);
        assert!(!result.can_uninstall);
        assert!(result.argv.is_none());
    }

    #[test]
    fn inspect_uninstall_builds_argv_for_packaged_app() {
        let result = inspect_uninstall("/usr/share/applications/mimeinfo.cache", false);
        if result.can_uninstall {
            let argv = result.argv.as_ref().unwrap();
            assert_eq!(argv.len(), 5);
            assert!(argv[0].starts_with('/'));
            assert_eq!(argv[1], "-n");
            assert!(argv[2].starts_with('/'));
            assert!(argv[2].ends_with("pacman"));
            assert_eq!(argv[3], "-Rs");
            assert!(!argv[4].is_empty());
        }
    }

    // ----- Trusted Executable -----

    #[test]
    fn trusted_executable_rejects_relative_and_traversal() {
        assert!(trusted_executable("").is_none());
        assert!(trusted_executable("../bin/sh").is_none());
        assert!(trusted_executable("foo/bar").is_none());
        assert!(trusted_executable("sh\0").is_none());
    }

    #[test]
    fn trusted_executable_finds_system_programs() {
        if Path::new("/usr/bin/pacman").exists() {
            let resolved = trusted_executable("pacman");
            assert!(resolved.is_some());
            let path = resolved.unwrap();
            assert!(path.is_absolute());
            assert!(path.ends_with("pacman"));
        }
    }

    // ----- Numerisch bewusster Vergleich -----

    #[test]
    fn numeric_aware_cmp_orders_numbers() {
        use std::cmp::Ordering;
        assert_eq!(numeric_aware_cmp("app2", "app10"), Ordering::Less);
        assert_eq!(numeric_aware_cmp("app10", "app2"), Ordering::Greater);
        assert_eq!(numeric_aware_cmp("app1", "app1"), Ordering::Equal);
        assert_eq!(numeric_aware_cmp("a", "b"), Ordering::Less);
        assert_eq!(numeric_aware_cmp("", ""), Ordering::Equal);
        assert_eq!(numeric_aware_cmp("", "a"), Ordering::Less);
    }

    // ----- list_contains -----

    #[test]
    fn list_contains_case_insensitive() {
        assert!(list_contains("KDE;GNOME;", "kde"));
        assert!(list_contains("Mica", "mica"));
        assert!(!list_contains("KDE;", "GNOME"));
        assert!(!list_contains("", "KDE"));
    }
}
