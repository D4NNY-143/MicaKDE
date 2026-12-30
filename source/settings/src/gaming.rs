//! Gaming-Backend für die Seite **Gaming** (MangoHud, Proton-Builds,
//! Startoptionen für Steam).
//!
//! Port der alten App (QML/C++):
//! - `settings/src/gaming.cpp`/`gaming.h` — Quellen, installierte Builds,
//!   Steam-Übernahme, Standard-Build, Startoptionen, Abläufe
//! - `settings/src/packagemanager.cpp`/`packagemanager.h` — Manager-Erkennung
//!   und Argumente (nur pacman, wie `updates.rs`; apt/dnf/zypper bleiben
//!   bewusst außen vor)
//! - `qml/pages/GamingPage.qml` + `i18n/mica-settings_de.ts` — deutsche Texte
//! - gehärtete Vorlage `fixes/worktree/source/settings/src/gaming.cpp` —
//!   VDF-Parser, Archiv-Listenprüfung, Prüfsummen-Behandlung und
//!   HTTPS-Prüfung (dieselbe Quelle, aus der `updates.rs` das gehärtete
//!   `privileged.h` übernommen hat)
//!
//! ## Gefahr-Stufen
//!
//! - **lesend:** [`GamingState::load`]/[`GamingState::refresh`] lesen
//!   ausschließlich lokale Dateien (Steam-`config.vdf`,
//!   `compatibilitytools.d`, Steam-Roots, `mica/gaming.conf`) und suchen
//!   `mangohud`/`steam` im `PATH`. Es werden keine Prozesse gestartet und
//!   keine Netzwerkverbindungen aufgebaut.
//! - **Builder (nie ausgeführt):** alle `*_argv`-Funktionen liefern nur
//!   Argumentvektoren als `Vec<String>`. Privilegierte Builder verwenden
//!   ausschließlich `sudo -n` mit über [`trusted_executable`] vertrauenswürdig
//!   absolut aufgelösten Pfaden; `pkexec` kommt nirgends vor. Dieses Modul
//!   bindet `std::process::Command` bewusst **nicht** ein — es kann von sich
//!   aus nichts starten.
//! - **nicht implementiert (explizite Fehler):** alle schreibenden und
//!   Netzwerk-Funktionen — [`GamingState::install_steam`],
//!   [`GamingState::install_mangohud`], [`GamingState::remove_mangohud`],
//!   [`GamingState::load_versions`], [`GamingState::install_newest`],
//!   [`GamingState::install_version`], [`GamingState::check_updates`],
//!   [`GamingState::adopt_steam_build`], [`GamingState::remove_tool`],
//!   [`GamingState::set_default`], [`GamingState::persist_options`] —
//!   liefern `Err(..)` mit Begründung und setzen [`GamingState::error`].
//!   Die zugehörige Logik liegt als reine, getestete Funktionen vor
//!   (siehe unten).
//!
//! ## Download-Validierungsschicht (rein, ohne Netzwerk)
//!
//! Weil Downloads in diesem Port nicht ausgeführt werden, liegt die komplette
//! Prüfkette als pure Funktionen vor (vollständig getestet):
//! - [`secure_https_url`] — nur `https`, Host Pflicht, keine Steuerzeichen
//! - [`MAX_ARCHIVE_BYTES`]/[`MAX_CHECKSUM_BYTES`] mit [`check_size_cap`] und
//!   [`check_checksum_cap`] — Größenlimits (neu; die alte App hatte keine)
//! - [`expected_checksum`] — parst sha256sum/sha512sum-Textdateien eindeutig
//! - [`sha256_hex`]/[`sha512_hex`] — eigene Implementationen (NIST-Vektoren
//!   in den Tests), [`verify_file_checksum`] hasht lokale Dateien
//! - [`decode_tar_path`] + [`validate_archive_listing`] — Tar-Listenprüfung:
//!   keine Links, keine absoluten Pfade, kein `..`, genau ein oberster Ordner
//!   mit `compatibilitytool.vdf`
//! - [`download_argv`]/[`checksum_fetch_argv`]/[`fetch_releases_argv`]/
//!   [`tar_list_argv`]/[`tar_verbose_list_argv`]/[`tar_extract_argv`] —
//!   curl/tar-Argumente mit `--proto =https` (Builder, werden nie gestartet)
//!
//! ## Persistenz der Startoptionen
//!
//! [`write_options_atomic`] schreibt atomar (Temporärdatei im selben
//! Verzeichnis + `fsync` + `rename`) und wird in den Tests **ausschließlich**
//! auf Temp-Verzeichnisse angewandt. Die echte Benutzerkonfiguration
//! (`~/.config/mica/gaming.conf`) wird von diesem Port nie geschrieben;
//! [`GamingState::persist_options`] schlägt immer mit
//! [`text::UNSUPPORTED_PERSIST`] fehl. Gelesen wird sie sehr wohl
//! ([`read_options_from`]).
//!
//! ## Bewusste Abweichungen von der alten App
//!
//! - **Parser statt Regex/indexOf** (VDF, Tar-Listen, Prüfsummen) aus der
//!   gehärteten Vorlage: bei wohlgeformten Dateien dasselbe Ergebnis, bei
//!   kaputten Dateien wird abgelehnt statt falsch gelesen.
//! - **Symlinks** in `compatibilitytools.d` und den Steam-Roots werden
//!   übersprungen (gehärtete Vorlage); die alte App folgte ihnen.
//! - **Update-Erkennung und "installiert"-Markierung** nutzen
//!   Versionsvergleich mit Wortgrenzen ([`compare_versions`],
//!   [`contains_version_tag`], [`update_available`]) statt des einfachen
//!   `contains` der alten App — so wird kein Downgrade als Update angeboten.
//! - **`archive_ext`** übernimmt die Liste der alten App inklusive `.zip` und
//!   `.tar.lz4` (die gehärtete Vorlage hatte `.zip` entfernt).
//! - **`version`-Dateien installierter Builds** werden wie in der alten App
//!   ausgewertet: zweiter durch Leerzeichen getrennter Abschnitt
//!   ([`section_space`]), weil die Dateien real "`<unix-zeit> <version>`"
//!   enthalten; Steam-eigene Builds nutzen den ganzen getrimmten Inhalt.
//! - Der **Anzeigename** eines installierten Builds ist wie in der alten App
//!   der erste verschlüsselte Name nach `compat_tools` (die Steam-interne
//!   Identität, die auch in `config.vdf` als Standard steht); Fallback ist
//!   der Ordnername.
#![allow(dead_code)] // Noch nicht in `main.rs` eingebunden (Integration folgt).

use std::{
    collections::{HashMap, HashSet},
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};

// ---------------------------------------------------------------------------
// Quellen (Port von buildSources in gaming.cpp, alte Reihenfolge)
// ---------------------------------------------------------------------------

/// Eine Proton-Quelle wie in der alten App.
#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// "besitzer/name", leer bei Valve (kommt mit Steam).
    pub repo: &'static str,
    pub recommended: bool,
}

/// Die sieben Quellen in der Reihenfolge der alten App.
pub const SOURCES: [Source; 7] = [
    Source {
        id: "cachyos",
        name: "Proton-CachyOS",
        description: "CachyOS' Proton, für diese Verteilung gebaut, mit den neuesten Korrekturen",
        repo: "CachyOS/proton-cachyos",
        recommended: true,
    },
    Source {
        id: "ge",
        name: "Proton-GE",
        description: "GloriousEggrolls Proton, mit den zusätzlichen Patches und Medien-Codecs",
        repo: "GloriousEggroll/proton-ge-custom",
        recommended: false,
    },
    Source {
        id: "em",
        name: "Proton-EM",
        description: "Experimentelles Proton mit FSR 4, Wine-Wayland und weiteren Patches",
        repo: "BananaWorks07/Proton",
        recommended: false,
    },
    Source {
        id: "wineland",
        name: "Proton-Wineland",
        description: "Proton mit nativer Wayland-Unterstützung und besserer Einbindung ins System",
        repo: "nanomatters/proton-cachyos",
        recommended: false,
    },
    Source {
        id: "dw",
        name: "DW-Proton",
        description: "Dawn Winerys Proton mit weiteren Spiele-Korrekturen",
        repo: "dawn-winery/dwproton-mirror",
        recommended: false,
    },
    Source {
        id: "rtsp",
        name: "Proton-RTSP",
        description: "Proton auf Basis von Experimental, mit Patches für VRChat und Medienwiedergabe",
        repo: "SpookySkeletons/proton-rtsp",
        recommended: false,
    },
    Source {
        id: "valve",
        name: "Proton (Valve)",
        description: "Valves eigenes Proton; es kommt mit Steam und wird von dort übernommen",
        repo: "",
        recommended: false,
    },
];

/// Quelle für die Anzeige: `{id, name, description, downloadable, recommended}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub downloadable: bool,
    pub recommended: bool,
}

/// Alle Quellen als Anzeigeliste (alte Reihenfolge).
pub fn source_infos() -> Vec<SourceInfo> {
    SOURCES
        .iter()
        .map(|source| SourceInfo {
            id: source.id,
            name: source.name,
            description: source.description,
            downloadable: !source.repo.is_empty(),
            recommended: source.recommended,
        })
        .collect()
}

/// Quelle zu einer id (Port von `sourceById`).
pub fn source_by_id(id: &str) -> Option<&'static Source> {
    SOURCES.iter().find(|source| source.id == id)
}

// ---------------------------------------------------------------------------
// CPU-Stufe und Archivnamen (Port von cpuLevel/assetPatterns/archiveExt/
// variantLabel/sourceOfFolder)
// ---------------------------------------------------------------------------

/// Prozessorstufe, nach der die Quellen ihre Archive benennen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuLevel {
    X86_64,
    X86_64V3,
    Aarch64,
}

/// Welche Prozessorstufe hier läuft (Port von `cpuLevel`: avx2+bmi+bmi2).
pub fn cpu_level() -> CpuLevel {
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2")
            && std::arch::is_x86_feature_detected!("bmi1")
            && std::arch::is_x86_feature_detected!("bmi2")
        {
            return CpuLevel::X86_64V3;
        }
        return CpuLevel::X86_64;
    }
    #[cfg(target_arch = "aarch64")]
    {
        return CpuLevel::Aarch64;
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        CpuLevel::X86_64
    }
}

/// Die Namensmuster der Archive einer Quelle; `$tag` wird ersetzt.
/// Die beste Fassung zuerst (Port von `assetPatterns`).
pub fn asset_patterns(id: &str, level: CpuLevel) -> Vec<&'static str> {
    let arm = level == CpuLevel::Aarch64;
    let v3 = level == CpuLevel::X86_64V3;
    match id {
        "cachyos" => {
            if arm {
                vec!["proton-$tag-arm64"]
            } else if v3 {
                vec!["proton-$tag-x86_64_v3", "proton-$tag-x86_64"]
            } else {
                vec!["proton-$tag-x86_64"]
            }
        }
        "ge" => {
            if arm {
                vec!["$tag-aarch64"]
            } else {
                vec!["$tag-x86_64", "$tag"]
            }
        }
        "em" => vec!["proton-$tag"],
        "wineland" => {
            if v3 {
                vec![
                    "proton-$tag-x86_64_v3",
                    "proton-$tag-x86_64_wow64",
                    "proton-$tag-x86_64",
                ]
            } else {
                vec!["proton-$tag-x86_64", "proton-$tag-x86_64_wow64"]
            }
        }
        "dw" => vec!["$tag-x86_64"],
        "rtsp" => vec!["$tag"],
        _ => Vec::new(),
    }
}

/// Archivendungen der alten App, in ihrer Reihenfolge (inkl. `.zip` und
/// `.tar.lz4`; die gehärtete Vorlage hatte `.zip` entfernt).
pub const ARCHIVE_EXTS: [&str; 8] = [
    ".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tar.lz4", ".tgz", ".zip", ".tar",
];

/// Die Archivendung eines Dateinamens, falls eine passt (Port von `archiveExt`).
pub fn archive_ext(name: &str) -> Option<&'static str> {
    ARCHIVE_EXTS.iter().copied().find(|end| name.ends_with(end))
}

/// Anzeige-Etikett der Prozessor-Fassung (Port von `variantLabel`).
pub fn variant_label(name: &str) -> &'static str {
    if name.contains("_v3") {
        "x86-64-v3"
    } else if name.contains("wow64") {
        "x86-64 (wow64)"
    } else if name.contains("aarch64") || name.contains("arm64") {
        "arm64"
    } else {
        "x86-64"
    }
}

/// Zu welcher Quelle ein Ordner in `compatibilitytools.d` gehört
/// (Port von `sourceOfFolder`); `""`, wenn keine passt.
pub fn source_of_folder(dir: &str) -> &'static str {
    let d = dir.to_lowercase();
    if d.contains("wineland") {
        "wineland"
    } else if d.contains("ge-proton") {
        "ge"
    } else if d.contains("dwproton") || d.contains("dw-proton") {
        "dw"
    } else if d.contains("rtsp") {
        "rtsp"
    } else if d.contains("proton-em") || d.starts_with("em-") || d.starts_with("proton-em") {
        "em"
    } else if d.contains("cachyos") {
        "cachyos"
    } else {
        ""
    }
}

// ---------------------------------------------------------------------------
// Startoptionen (Port der switches[], readOptions, launchOptions,
// copyLaunchOptions)
// ---------------------------------------------------------------------------

/// Ein Schalter für Proton/DXVK als Startoption.
#[derive(Clone, Copy, Debug)]
pub struct Switch {
    pub id: &'static str,
    pub value: &'static str,
    pub label: &'static str,
}

/// Die acht Schalter in der Reihenfolge der alten App (deutsche Labels aus
/// `i18n/mica-settings_de.ts`, Kontext "Gaming").
pub const SWITCHES: [Switch; 8] = [
    Switch { id: "MANGOHUD", value: "1", label: "MangoHuds Einblendung zeigen" },
    Switch { id: "DXVK_HUD", value: "fps,frametime", label: "Bildrate und Bildzeiten zeigen (DXVK)" },
    Switch { id: "PROTON_USE_WINED3D", value: "1", label: "WineD3D statt DXVK (ältere Karten)" },
    Switch { id: "PROTON_ENABLE_NVAPI", value: "1", label: "NVIDIAs DLSS (NVAPI)" },
    Switch { id: "WINE_FULLSCREEN_FSR", value: "1", label: "Das Bild mit FSR hochrechnen" },
    Switch { id: "DXVK_ASYNC", value: "1", label: "Shader im Hintergrund bauen (weniger Ruckler)" },
    Switch { id: "PROTON_NO_ESYNC", value: "1", label: "esync abschalten" },
    Switch { id: "PROTON_LOG", value: "1", label: "Ein Protokoll ins Benutzerverzeichnis schreiben" },
];

/// Ein Schalter mit seinem Stand (`{id, value, label, on}` der alten App).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchOption {
    pub id: String,
    pub value: String,
    pub label: String,
    pub on: bool,
}

/// Alle acht Schalter, zunächst aus.
pub fn default_options() -> Vec<LaunchOption> {
    SWITCHES
        .iter()
        .map(|sw| LaunchOption {
            id: sw.id.to_owned(),
            value: sw.value.to_owned(),
            label: sw.label.to_owned(),
            on: false,
        })
        .collect()
}

/// Setzt die eingeschalteten Schalter zu einer Zeile zusammen und hängt
/// `%command%` an (Port von `Gaming::launchOptions`).
pub fn compose_launch_line(options: &[LaunchOption]) -> String {
    let values: Vec<String> = options
        .iter()
        .filter(|option| option.on)
        .map(|option| format!("{}={}", option.id, option.value))
        .collect();
    let mut parts: Vec<String> = Vec::new();
    if !values.is_empty() {
        parts.push(values.join(" "));
    }
    parts.push("%command%".to_owned());
    parts.join(" ")
}

/// Der Text für die Zwischenablage (Port von `copyLaunchOptions`):
/// `" %command%"` wird entfernt; bleibt nichts übrig, steht dort `%command%`.
pub fn clipboard_text(launch_line: &str) -> String {
    let text = launch_line.replace(" %command%", "");
    if text.is_empty() {
        "%command%".to_owned()
    } else {
        text
    }
}

// ---------------------------------------------------------------------------
// Optionsdatei (QSettings "mica"/"gaming" -> ~/.config/mica/gaming.conf)
// ---------------------------------------------------------------------------

/// Pfad der Optionsdatei (XDG Config Home, Fallback `~/.config`); relative
/// `XDG_CONFIG_HOME`-Werte werden ignoriert. Nur lesend verwendet.
pub fn options_config_path() -> Result<PathBuf, String> {
    if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
        let path = PathBuf::from(&xdg);
        if !xdg.is_empty() && path.is_absolute() {
            return Ok(path.join("mica").join("gaming.conf"));
        }
    }
    Ok(home_dir()?.join(".config").join("mica").join("gaming.conf"))
}

/// Bool-Wert wie QSettings ihn schreibt/liest ("true"/"false", tolerant).
fn parse_ini_bool(value: &str) -> bool {
    value.eq_ignore_ascii_case("true")
        || value == "1"
        || value.eq_ignore_ascii_case("yes")
        || value.eq_ignore_ascii_case("on")
}

/// Parst die Optionsdatei nach bekannten Schaltern. Akzeptiert die von
/// QSettings geschriebene Form `[option]` + `ID=true` sowie `option/ID=true`
/// in `[General]`; andere Sektionen und Schlüssel werden ignoriert.
/// Liefert `(id, on)` in Dateireihenfolge.
pub fn parse_options_ini(text: &str) -> Vec<(String, bool)> {
    let mut result = Vec::new();
    let mut section = String::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
            section = line[1..line.len() - 1].trim().to_owned();
            continue;
        }
        let Some(eq) = line.find('=') else {
            continue;
        };
        let key = line[..eq].trim();
        let value = line[eq + 1..].trim();
        let on = parse_ini_bool(value);
        if section == "option" {
            if SWITCHES.iter().any(|sw| sw.id == key) {
                result.push((key.to_owned(), on));
            }
        } else if section == "General" || section.is_empty() {
            if let Some(id) = key.strip_prefix("option/") {
                if SWITCHES.iter().any(|sw| sw.id == id) {
                    result.push((id.to_owned(), on));
                }
            }
        }
    }
    result
}

/// Liest die acht Schalter aus einer Optionsdatei; fehlt die Datei oder ein
/// Schlüssel, gilt der Standard `false` (wie die alte App).
pub fn read_options_from(path: &Path) -> Vec<LaunchOption> {
    let states: HashMap<String, bool> = match fs::read_to_string(path) {
        Ok(text) => parse_options_ini(&text).into_iter().collect(),
        Err(_) => HashMap::new(),
    };
    SWITCHES
        .iter()
        .map(|sw| LaunchOption {
            id: sw.id.to_owned(),
            value: sw.value.to_owned(),
            label: sw.label.to_owned(),
            on: states.get(sw.id).copied().unwrap_or(false),
        })
        .collect()
}

/// Serialisiert die Schalter als INI (`[option]`-Sektion, alle acht in
/// Schalter-Reihenfolge). Rein — für Tests und eine spätere Anbindung.
pub fn options_ini_text(options: &[LaunchOption]) -> String {
    let mut out = String::from("[option]\n");
    for sw in SWITCHES.iter() {
        let on = options
            .iter()
            .find(|option| option.id == sw.id)
            .map(|option| option.on)
            .unwrap_or(false);
        out.push_str(sw.id);
        out.push('=');
        out.push_str(if on { "true" } else { "false" });
        out.push('\n');
    }
    out
}

/// Schreibt Text **atomar** an `path`: Temporärdatei im selben Verzeichnis
/// (mit `fsync`), dann `rename`. Wird in Tests nur auf Temp-Pfade angewandt;
/// die echte Benutzerkonfiguration wird damit nicht beschrieben.
pub fn write_options_atomic(path: &Path, text: &str) -> Result<(), String> {
    let Some(parent) = path.parent() else {
        return Err(format!("{} hat kein Elternverzeichnis", path.display()));
    };
    let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
        return Err(format!("{} hat keinen gültigen Dateinamen", path.display()));
    };
    fs::create_dir_all(parent).map_err(|error| {
        format!("Verzeichnis {} konnte nicht angelegt werden: {error}", parent.display())
    })?;
    let tmp = parent.join(format!(".{file_name}.{}.tmp", std::process::id()));
    let write_result = (|| -> Result<(), String> {
        let mut file = fs::File::create(&tmp).map_err(|error| {
            format!("Temporärdatei {} konnte nicht angelegt werden: {error}", tmp.display())
        })?;
        file.write_all(text.as_bytes()).map_err(|error| {
            format!("Temporärdatei {} konnte nicht geschrieben werden: {error}", tmp.display())
        })?;
        file.sync_all().map_err(|error| {
            format!("Temporärdatei {} konnte nicht synchronisiert werden: {error}", tmp.display())
        })?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "Datei {} konnte nicht ersetzt werden: {error}",
            path.display()
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// VDF-Parser (Port des gehärteten Parsers aus fixes/worktree/gaming.cpp)
//
// Arbeitet auf Bytes; alle Strukturzeichen sind ASCII, deshalb können
// UTF-8-Sequenzen nicht fälschlich getrennt werden. Ungültiges UTF-8 in
// Token wird abgelehnt (die alte App ersetzte es still).
// ---------------------------------------------------------------------------

/// Ein gelesener VDF-Eintrag; Positionen sind Byte-Offsets.
#[derive(Clone, Debug)]
struct VdfEntry {
    key: String,
    value: String,
    value_start: Option<usize>,
    value_end: Option<usize>,
    open: Option<usize>,
    close: Option<usize>,
    next: usize,
    block: bool,
}

impl VdfEntry {
    /// `{`- und `}`-Position, wenn es ein Block ist.
    fn block_range(&self) -> Option<(usize, usize)> {
        match (self.open, self.close) {
            (Some(open), Some(close)) => Some((open, close)),
            _ => None,
        }
    }
}

#[derive(Debug)]
enum VdfRead {
    Entry(VdfEntry),
    End,
    Invalid,
}

#[derive(Debug)]
enum VdfFind {
    NotFound,
    Found(VdfEntry),
    Invalid,
}

/// Überspringt Leerraum sowie `//`- und `/* */`-Kommentare; schlägt fehl,
/// wenn ein Blockkommentar nicht vor `end` geschlossen wird.
fn skip_vdf_space(b: &[u8], pos: &mut usize, end: usize) -> bool {
    while *pos < end {
        let c = b[*pos];
        if c.is_ascii_whitespace() {
            *pos += 1;
            continue;
        }
        if c == b'/' && *pos + 1 < end {
            match b[*pos + 1] {
                b'/' => {
                    *pos += 2;
                    while *pos < end && b[*pos] != b'\n' {
                        *pos += 1;
                    }
                    continue;
                }
                b'*' => {
                    let mut i = *pos + 2;
                    let mut closed = false;
                    while i + 1 < end {
                        if b[i] == b'*' && b[i + 1] == b'/' {
                            closed = true;
                            *pos = i + 2;
                            break;
                        }
                        i += 1;
                    }
                    if !closed {
                        return false;
                    }
                    continue;
                }
                _ => {}
            }
        }
        break;
    }
    true
}

/// Position der zu `open` gehörenden schließenden Klammer (berücksichtigt
/// Anführungszeichen, Escapes und Kommentare).
fn matching_vdf_brace(b: &[u8], open: usize) -> Option<usize> {
    if open >= b.len() || b[open] != b'{' {
        return None;
    }
    let mut depth = 1usize;
    let mut quoted = false;
    let mut line_comment = false;
    let mut block_comment = false;
    let mut i = open + 1;
    while i < b.len() {
        let c = b[i];
        let next = if i + 1 < b.len() { Some(b[i + 1]) } else { None };
        if line_comment {
            if c == b'\n' {
                line_comment = false;
            }
            i += 1;
            continue;
        }
        if block_comment {
            if c == b'*' && next == Some(b'/') {
                block_comment = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if quoted {
            if c == b'\\' && i + 1 < b.len() {
                i += 2;
                continue;
            }
            if c == b'"' {
                quoted = false;
            }
            i += 1;
            continue;
        }
        if c == b'/' && next == Some(b'/') {
            line_comment = true;
            i += 2;
            continue;
        }
        if c == b'/' && next == Some(b'*') {
            block_comment = true;
            i += 2;
            continue;
        }
        if c == b'"' {
            quoted = true;
            i += 1;
            continue;
        }
        if c == b'{' {
            depth += 1;
            i += 1;
            continue;
        }
        if c == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
            i += 1;
            continue;
        }
        i += 1;
    }
    None
}

/// Liest ein Token (verschlüsselt mit `\"`/`\\`-Escapes oder nackt) und
/// liefert (Wert, Startposition des Tokens inkl. Anführungszeichen).
fn read_vdf_token(b: &[u8], pos: &mut usize, end: usize) -> Option<(String, usize)> {
    if !skip_vdf_space(b, pos, end) || *pos >= end {
        return None;
    }
    let start = *pos;
    if b[*pos] == b'"' {
        *pos += 1;
        let mut out: Vec<u8> = Vec::new();
        let mut closed = false;
        while *pos < end {
            let c = b[*pos];
            *pos += 1;
            if c == b'"' {
                closed = true;
                break;
            }
            if c == b'\\' && *pos < end {
                let escaped = b[*pos];
                *pos += 1;
                if escaped == b'"' || escaped == b'\\' {
                    out.push(escaped);
                } else {
                    out.push(b'\\');
                    out.push(escaped);
                }
            } else {
                out.push(c);
            }
        }
        if !closed {
            return None;
        }
        let value = String::from_utf8(out).ok()?;
        return Some((value, start));
    }
    let begin = *pos;
    while *pos < end && !b[*pos].is_ascii_whitespace() && b[*pos] != b'{' && b[*pos] != b'}' {
        *pos += 1;
    }
    if begin == *pos {
        return None;
    }
    let value = std::str::from_utf8(&b[begin..*pos]).ok()?.to_owned();
    Some((value, begin))
}

/// Liest einen Eintrag (Schlüssel + Wert oder Block) an `pos`.
fn read_vdf_entry(b: &[u8], pos: &mut usize, end: usize) -> VdfRead {
    if !skip_vdf_space(b, pos, end) {
        return VdfRead::Invalid;
    }
    if *pos >= end || b[*pos] == b'}' {
        return VdfRead::End;
    }
    let Some((key, _key_start)) = read_vdf_token(b, pos, end) else {
        return VdfRead::Invalid;
    };
    if !skip_vdf_space(b, pos, end) || *pos >= end {
        return VdfRead::Invalid;
    }
    if b[*pos] == b'{' {
        let open = *pos;
        let Some(close) = matching_vdf_brace(b, open) else {
            return VdfRead::Invalid;
        };
        if close >= end {
            return VdfRead::Invalid;
        }
        *pos = close + 1;
        return VdfRead::Entry(VdfEntry {
            key,
            value: String::new(),
            value_start: None,
            value_end: None,
            open: Some(open),
            close: Some(close),
            next: close + 1,
            block: true,
        });
    }
    let Some((value, start)) = read_vdf_token(b, pos, end) else {
        return VdfRead::Invalid;
    };
    let value_end = *pos;
    VdfRead::Entry(VdfEntry {
        key,
        value,
        value_start: Some(start),
        value_end: Some(value_end),
        open: None,
        close: None,
        next: *pos,
        block: false,
    })
}

/// Sucht einen Schlüssel in genau einem Block-Bereich; mehrdeutige oder
/// kaputte Bereiche gelten als `Invalid` (die gehärtete Vorlage rät nicht).
fn find_unique_vdf_entry(b: &[u8], start: usize, end: usize, key: &str) -> VdfFind {
    let mut pos = start;
    let mut found: Option<VdfEntry> = None;
    loop {
        match read_vdf_entry(b, &mut pos, end) {
            VdfRead::Invalid => return VdfFind::Invalid,
            VdfRead::End => {
                if pos != end {
                    return VdfFind::Invalid;
                }
                return match found {
                    Some(entry) => VdfFind::Found(entry),
                    None => VdfFind::NotFound,
                };
            }
            VdfRead::Entry(entry) => {
                let next = entry.next;
                if entry.key == key {
                    if found.is_some() {
                        return VdfFind::Invalid;
                    }
                    found = Some(entry);
                }
                pos = next;
            }
        }
    }
}

/// Der Steam-Block: entweder obenauf "Steam" oder verschachtelt
/// InstallConfigStore/Software/Valve/Steam; beides zusammen ist mehrdeutig.
fn find_steam_vdf_block(b: &[u8]) -> VdfFind {
    let end = b.len();
    let direct = match find_unique_vdf_entry(b, 0, end, "Steam") {
        VdfFind::Invalid => return VdfFind::Invalid,
        other => other,
    };
    let mut nested: Option<VdfEntry> = None;
    match find_unique_vdf_entry(b, 0, end, "InstallConfigStore") {
        VdfFind::Invalid => return VdfFind::Invalid,
        VdfFind::Found(install) => {
            if let Some((open, close)) = install.block_range() {
                match find_unique_vdf_entry(b, open + 1, close, "Software") {
                    VdfFind::Invalid => return VdfFind::Invalid,
                    VdfFind::Found(software) => {
                        if let Some((open, close)) = software.block_range() {
                            match find_unique_vdf_entry(b, open + 1, close, "Valve") {
                                VdfFind::Invalid => return VdfFind::Invalid,
                                VdfFind::Found(valve) => {
                                    if let Some((open, close)) = valve.block_range() {
                                        match find_unique_vdf_entry(b, open + 1, close, "Steam") {
                                            VdfFind::Invalid => return VdfFind::Invalid,
                                            VdfFind::Found(steam) => nested = Some(steam),
                                            VdfFind::NotFound => {}
                                        }
                                    }
                                }
                                VdfFind::NotFound => {}
                            }
                        }
                    }
                    VdfFind::NotFound => {}
                }
            }
        }
        VdfFind::NotFound => {}
    }
    let direct_found = matches!(direct, VdfFind::Found(_));
    if direct_found && nested.is_some() {
        return VdfFind::Invalid; // zwei mögliche Steam-Blöcke
    }
    if let VdfFind::Found(entry) = direct {
        if entry.block {
            return VdfFind::Found(entry);
        }
    }
    if let Some(entry) = nested {
        if entry.block {
            return VdfFind::Found(entry);
        }
    }
    VdfFind::NotFound
}

/// Der Standard-Build aus Steams `config.vdf`: Steam-Block ->
/// CompatToolMapping -> "0" -> "name" (Port von `steamDefaultName`).
pub fn steam_default_name(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let VdfFind::Found(steam) = find_steam_vdf_block(b) else {
        return None;
    };
    let (s_open, s_close) = steam.block_range()?;
    let VdfFind::Found(mapping) =
        find_unique_vdf_entry(b, s_open + 1, s_close, "CompatToolMapping")
    else {
        return None;
    };
    let (m_open, m_close) = mapping.block_range()?;
    let VdfFind::Found(zero) = find_unique_vdf_entry(b, m_open + 1, m_close, "0") else {
        return None;
    };
    let (z_open, z_close) = zero.block_range()?;
    let VdfFind::Found(name_entry) = find_unique_vdf_entry(b, z_open + 1, z_close, "name") else {
        return None;
    };
    if name_entry.block {
        return None;
    }
    Some(name_entry.value)
}

/// Prüft einen Bereich als wohlgeformte VDF-Struktur (Tiefenlimit 64).
fn validate_vdf_range(b: &[u8], start: usize, end: usize, depth: usize) -> bool {
    if depth > 64 {
        return false;
    }
    let mut pos = start;
    loop {
        match read_vdf_entry(b, &mut pos, end) {
            VdfRead::Invalid => return false,
            VdfRead::End => return pos == end,
            VdfRead::Entry(entry) => {
                if entry.block {
                    let Some((open, close)) = entry.block_range() else {
                        return false;
                    };
                    if !validate_vdf_range(b, open + 1, close, depth + 1) {
                        return false;
                    }
                }
                pos = entry.next;
            }
        }
    }
}

/// Der erste Block in einem Bereich (Port von `firstVdfBlock`).
fn first_vdf_block(b: &[u8], start: usize, end: usize) -> VdfFind {
    let mut pos = start;
    loop {
        match read_vdf_entry(b, &mut pos, end) {
            VdfRead::Invalid => return VdfFind::Invalid,
            VdfRead::End => {
                return if pos == end {
                    VdfFind::NotFound
                } else {
                    VdfFind::Invalid
                };
            }
            VdfRead::Entry(entry) => {
                if entry.block {
                    return VdfFind::Found(entry);
                }
                pos = entry.next;
            }
        }
    }
}

/// Sucht einen Schlüssel anywhere im Dokument (Tiefensuche in Dokument-
/// reihenfolge, Tiefenlimit 64) — die sichere Entsprechung zu `indexOf` der
/// alten App, die `"compat_tools"` irgendwo im Text fand.
fn find_vdf_entry_recursive(
    b: &[u8],
    start: usize,
    end: usize,
    key: &str,
    depth: usize,
) -> Option<VdfEntry> {
    if depth > 64 {
        return None;
    }
    let mut pos = start;
    loop {
        match read_vdf_entry(b, &mut pos, end) {
            VdfRead::Invalid | VdfRead::End => return None,
            VdfRead::Entry(entry) => {
                if entry.key == key {
                    return Some(entry);
                }
                if let Some((open, close)) = entry.block_range() {
                    if let Some(found) =
                        find_vdf_entry_recursive(b, open + 1, close, key, depth + 1)
                    {
                        return Some(found);
                    }
                }
                pos = entry.next;
            }
        }
    }
}

/// Identität eines installierten Builds aus seiner `compatibilitytool.vdf`:
/// (interner Name, Anzeigename). Der interne Name ist der erste Eintrag im
/// `compat_tools`-Block — genau der verschlüsselte Name, den die alte App
/// per Regex las und der in `config.vdf` als Standard steht.
pub fn compat_tool_identity(text: &str) -> (String, String) {
    let b = text.as_bytes();
    let end = b.len();
    let mut id = String::new();
    let mut display_name = String::new();
    if let Some(compat_tools) = find_vdf_entry_recursive(b, 0, end, "compat_tools", 0) {
        if let Some((open, close)) = compat_tools.block_range() {
            // Erster Eintrag im Block: bei Blöcken der erste Block, sonst der
            // erste Eintrag überhaupt (entspricht dem alten Regex-Verhalten).
            let tool = match first_vdf_block(b, open + 1, close) {
                VdfFind::Found(entry) => Some(entry),
                _ => {
                    let mut pos = open + 1;
                    match read_vdf_entry(b, &mut pos, close) {
                        VdfRead::Entry(entry) => Some(entry),
                        _ => None,
                    }
                }
            };
            if let Some(tool) = tool {
                id = tool.key.clone();
                if let Some((t_open, t_close)) = tool.block_range() {
                    if let VdfFind::Found(display) =
                        find_unique_vdf_entry(b, t_open + 1, t_close, "display_name")
                    {
                        if !display.block {
                            display_name = display.value.clone();
                        }
                    }
                }
            }
        } else {
            // "compat_tools" als Skalar: die alte App las den nächsten
            // verschlüsselten String, also den Wert.
            id = compat_tools.value.clone();
        }
    }
    (id, display_name)
}

/// Maskiert `\` und `"` für die VDF-Ausgabe (Port von `escapedVdf`).
pub fn escaped_vdf(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

// ---------------------------------------------------------------------------
// Standard-Build setzen (reiner String-Port von writeDefaultFile aus der
// gehärteten Vorlage; schreibt selbst nichts)
// ---------------------------------------------------------------------------

/// Rendert die neue `config.vdf`, in der `name` der Standard-Build ist.
///
/// Rein: validiert die Eingabe als VDF, ersetzt bzw. fügt gezielt ein
/// (nur der Skalarwert von `name` wird angefasst; `config`, `Priority`,
/// Kommentare und unbekannte Schlüssel bleiben unangetastet) und prüft das
/// Ergebnis erneut inkl. Rücklese-Prüfung. Das eigentliche Schreiben in die
/// echte Steam-Konfiguration ist nicht implementiert
/// ([`GamingState::set_default`] schlägt fehl).
pub fn render_default_config(original: &str, name: &str) -> Result<String, String> {
    if name.is_empty() || name.contains('\0') || name.contains('\n') || name.contains('\r') {
        return Err(text::DEFAULT_NOT_SET.to_owned());
    }
    let b = original.as_bytes();
    let end = b.len();
    if !validate_vdf_range(b, 0, end, 0) {
        return Err(text::DEFAULT_NOT_SET.to_owned());
    }
    let VdfFind::Found(steam) = find_steam_vdf_block(b) else {
        return Err(text::DEFAULT_NOT_SET.to_owned());
    };
    let Some((s_open, s_close)) = steam.block_range() else {
        return Err(text::DEFAULT_NOT_SET.to_owned());
    };
    let quoted_name = format!("\"{}\"", escaped_vdf(name));
    let entry = format!(
        "\"0\"\n\t\t\t\t{{\n\t\t\t\t\t\"name\"\t\t{quoted_name}\n\t\t\t\t\t\"config\"\t\"\"\n\t\t\t\t\t\"Priority\"\t\t\"250\"\n\t\t\t\t}}"
    );
    let mapping_find = find_unique_vdf_entry(b, s_open + 1, s_close, "CompatToolMapping");
    let result: String = match mapping_find {
        VdfFind::Invalid => return Err(text::DEFAULT_NOT_SET.to_owned()),
        VdfFind::Found(mapping) => {
            let Some((m_open, m_close)) = mapping.block_range() else {
                return Err(text::DEFAULT_NOT_SET.to_owned());
            };
            match find_unique_vdf_entry(b, m_open + 1, m_close, "0") {
                VdfFind::Invalid => return Err(text::DEFAULT_NOT_SET.to_owned()),
                VdfFind::Found(zero) => {
                    let Some((z_open, z_close)) = zero.block_range() else {
                        return Err(text::DEFAULT_NOT_SET.to_owned());
                    };
                    match find_unique_vdf_entry(b, z_open + 1, z_close, "name") {
                        VdfFind::Invalid => return Err(text::DEFAULT_NOT_SET.to_owned()),
                        VdfFind::Found(name_entry) => {
                            if name_entry.block {
                                return Err(text::DEFAULT_NOT_SET.to_owned());
                            }
                            let (Some(value_start), Some(value_end)) =
                                (name_entry.value_start, name_entry.value_end)
                            else {
                                return Err(text::DEFAULT_NOT_SET.to_owned());
                            };
                            if value_end < value_start {
                                return Err(text::DEFAULT_NOT_SET.to_owned());
                            }
                            let mut rendered =
                                String::with_capacity(original.len() + name.len());
                            rendered.push_str(
                                original
                                    .get(..value_start)
                                    .ok_or_else(|| text::DEFAULT_NOT_SET.to_owned())?,
                            );
                            rendered.push_str(&quoted_name);
                            rendered.push_str(
                                original
                                    .get(value_end..)
                                    .ok_or_else(|| text::DEFAULT_NOT_SET.to_owned())?,
                            );
                            rendered
                        }
                        VdfFind::NotFound => {
                            let mut rendered =
                                String::with_capacity(original.len() + name.len() + 32);
                            rendered.push_str(
                                original
                                    .get(..z_open + 1)
                                    .ok_or_else(|| text::DEFAULT_NOT_SET.to_owned())?,
                            );
                            rendered.push_str("\n\t\t\t\t\t\"name\"\t\t");
                            rendered.push_str(&quoted_name);
                            rendered.push_str(
                                original
                                    .get(z_open + 1..)
                                    .ok_or_else(|| text::DEFAULT_NOT_SET.to_owned())?,
                            );
                            rendered
                        }
                    }
                }
                VdfFind::NotFound => {
                    let mut rendered =
                        String::with_capacity(original.len() + entry.len() + 8);
                    rendered.push_str(
                        original
                            .get(..m_open + 1)
                            .ok_or_else(|| text::DEFAULT_NOT_SET.to_owned())?,
                    );
                    rendered.push_str("\n\t\t\t\t");
                    rendered.push_str(&entry);
                    rendered.push_str(
                        original
                            .get(m_open + 1..)
                            .ok_or_else(|| text::DEFAULT_NOT_SET.to_owned())?,
                    );
                    rendered
                }
            }
        }
        VdfFind::NotFound => {
            let block =
                format!("\n\t\t\t\"CompatToolMapping\"\n\t\t\t{{\n\t\t\t\t{entry}\n\t\t\t}}");
            let mut rendered = String::with_capacity(original.len() + block.len());
            rendered.push_str(
                original
                    .get(..s_open + 1)
                    .ok_or_else(|| text::DEFAULT_NOT_SET.to_owned())?,
            );
            rendered.push_str(&block);
            rendered.push_str(
                original
                    .get(s_open + 1..)
                    .ok_or_else(|| text::DEFAULT_NOT_SET.to_owned())?,
            );
            rendered
        }
    };
    let rb = result.as_bytes();
    if !validate_vdf_range(rb, 0, rb.len(), 0) {
        return Err(text::DEFAULT_NOT_SET.to_owned());
    }
    match steam_default_name(&result) {
        Some(effective) if effective == name => Ok(result),
        _ => Err(text::DEFAULT_NOT_SET.to_owned()),
    }
}

// ---------------------------------------------------------------------------
// Archivprüfung (Port von decodeTarPath/validateArchiveListing/safeComponent
// aus der gehärteten Vorlage) und URL-/Größenprüfungen
// ---------------------------------------------------------------------------

/// Dekodiert eine von `tar --quoting-style=c` verschlüsselte Pfadzeile.
/// Steuerzeichen (< 0x20, 0x7f) und ungültiges UTF-8 werden abgelehnt.
pub fn decode_tar_path(line: &str) -> Option<String> {
    let input = line.as_bytes();
    if input.len() < 2 || input[0] != b'"' || input[input.len() - 1] != b'"' {
        return None;
    }
    let limit = input.len() - 1;
    let mut out: Vec<u8> = Vec::new();
    let mut i = 1usize;
    while i < limit {
        let mut c = input[i];
        if c == b'"' {
            return None;
        }
        if c == b'\\' {
            i += 1;
            if i >= limit {
                return None;
            }
            c = input[i];
            match c {
                b'a' => c = 0x07,
                b'b' => c = 0x08,
                b't' => c = 0x09,
                b'n' => c = 0x0a,
                b'v' => c = 0x0b,
                b'f' => c = 0x0c,
                b'r' => c = 0x0d,
                b'\\' => c = b'\\',
                b'"' => c = b'"',
                b'?' => c = b'?',
                _ => {
                    if (b'0'..=b'7').contains(&c) {
                        let mut value: u32 = 0;
                        let mut digits = 0;
                        while i < limit && digits < 3 && (b'0'..=b'7').contains(&input[i]) {
                            value = value * 8 + u32::from(input[i] - b'0');
                            i += 1;
                            digits += 1;
                        }
                        i -= 1;
                        if value > 255 {
                            return None;
                        }
                        c = value as u8;
                    } else if c == b'x' {
                        let mut value: u32 = 0;
                        let mut digits = 0;
                        while i + 1 < limit && digits < 2 {
                            let digit = input[i + 1];
                            let number = match digit {
                                b'0'..=b'9' => digit - b'0',
                                b'a'..=b'f' => digit - b'a' + 10,
                                b'A'..=b'F' => digit - b'A' + 10,
                                _ => break,
                            };
                            value = value * 16 + u32::from(number);
                            i += 1;
                            digits += 1;
                        }
                        if digits == 0 {
                            return None;
                        }
                        c = value as u8;
                    } else {
                        return None;
                    }
                }
            }
        }
        if c < 0x20 || c == 0x7f {
            return None;
        }
        out.push(c);
        i += 1;
    }
    String::from_utf8(out).ok()
}

/// Ob `name` ein sicherer einzelner Pfadbestandteil ist (kein `/`, `\`,
/// `..`, absolut, Laufwerksbuchstabe, NUL).
pub fn safe_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && !name.starts_with('/')
        && !has_drive_letter(name)
}

/// `^[A-Za-z]:` — Windows-Laufwerksangabe.
fn has_drive_letter(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// Nur `https`-URLs mit Host und ohne Steuerzeichen/Leerzeichen
/// (Port von `secureHttpsUrl`; die QUrl-Grammatik ist vereinfacht).
pub fn secure_https_url(text: &str) -> bool {
    if text.is_empty() || text.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return false;
    }
    let Some(scheme_end) = text.find("://") else {
        return false;
    };
    if !text[..scheme_end].eq_ignore_ascii_case("https") {
        return false;
    }
    let rest = &text[scheme_end + 3..];
    let host_end = rest
        .find(|c| c == '/' || c == '?' || c == '#')
        .unwrap_or(rest.len());
    !rest[..host_end].is_empty()
}

/// Größenlimit für Proton-Archive (2 GiB; neu gegenüber der alten App).
pub const MAX_ARCHIVE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Größenlimit für Prüfsummen-Textdateien (1 MiB).
pub const MAX_CHECKSUM_BYTES: u64 = 1024 * 1024;

/// Prüft gemeldete und tatsächliche Größe gegen das Archiv-Limit.
pub fn check_size_cap(declared: u64, actual: u64) -> Result<(), String> {
    if declared > MAX_ARCHIVE_BYTES {
        return Err(format!(
            "{}: gemeldete {declared} Bytes über dem Limit von {MAX_ARCHIVE_BYTES}",
            text::SIZE_CAP_EXCEEDED
        ));
    }
    if actual == 0 {
        return Err(text::EMPTY_FILE.to_owned());
    }
    if actual > MAX_ARCHIVE_BYTES {
        return Err(format!(
            "{}: tatsächliche {actual} Bytes über dem Limit von {MAX_ARCHIVE_BYTES}",
            text::SIZE_CAP_EXCEEDED
        ));
    }
    Ok(())
}

/// Prüft die Größe einer Prüfsummen-Textdatei gegen ihr Limit.
pub fn check_checksum_cap(actual: u64) -> Result<(), String> {
    if actual == 0 {
        return Err(text::EMPTY_FILE.to_owned());
    }
    if actual > MAX_CHECKSUM_BYTES {
        return Err(format!(
            "{}: {actual} Bytes über dem Limit von {MAX_CHECKSUM_BYTES}",
            text::SIZE_CAP_EXCEEDED
        ));
    }
    Ok(())
}

/// Zeilen einer tar-Ausgabe (`\n`-getrennt, letzte Leerzeile entfällt).
fn listing_lines(output: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = output.split('\n').collect();
    if let Some(last) = lines.last() {
        if last.is_empty() {
            lines.pop();
        }
    }
    lines
}

/// Prüft die Listen-Ausgabe von `tar -tf` gegen `tar -tvf` (jeweils mit
/// `--quoting-style=c`) und liefert den obersten Ordner, wenn das Archiv ein
/// sicherer Proton-Build ist: nur normale Dateien/Verzeichnisse (keine
/// Links, FIFOs, Devices), keine absoluten Pfade, kein `..`, keine
/// Backslashes, genau ein gemeinsamer oberster Ordner, keine Duplikate, kein
/// Datei-Vorgänger anderer Einträge und eine `<top>/compatibilitytool.vdf`
/// als normale Datei.
pub fn validate_archive_listing(paths_output: &str, verbose_output: &str) -> Option<String> {
    let path_lines = listing_lines(paths_output);
    let verbose_lines = listing_lines(verbose_output);
    if path_lines.is_empty() || path_lines.len() != verbose_lines.len() {
        return None;
    }
    let mut top = String::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut types: HashMap<String, bool> = HashMap::new();
    let mut has_tool_file = false;
    for i in 0..path_lines.len() {
        let verbose = verbose_lines[i];
        let vb = verbose.as_bytes();
        if vb.len() < 2 || vb[vb.len() - 1] != b'"' {
            return None;
        }
        let type_char = vb[0];
        let is_dir = type_char == b'd';
        if !is_dir && type_char != b'-' {
            // Symlink (l), Hardlink (h), FIFO (p), Device (c/b) u. a. ablehnen.
            return None;
        }
        let path = decode_tar_path(path_lines[i])?;
        if path.is_empty()
            || path.contains('\\')
            || path.starts_with('/')
            || has_drive_letter(&path)
        {
            return None;
        }
        let trailing_slash = path.ends_with('/');
        if trailing_slash && !is_dir {
            return None;
        }
        let without_trailing = if trailing_slash {
            &path[..path.len() - 1]
        } else {
            &path[..]
        };
        let parts: Vec<&str> = without_trailing.split('/').collect();
        for part in &parts {
            if part.is_empty() || *part == "." || *part == ".." {
                return None;
            }
        }
        // Eine einzelne normale Datei auf oberster Ebene ist kein Build.
        if parts.len() == 1 && !is_dir {
            return None;
        }
        if top.is_empty() {
            top = parts[0].to_owned();
            if !safe_component(&top) {
                return None;
            }
        } else if parts[0] != top.as_str() {
            return None;
        }
        let normalized = parts.join("/");
        if !seen.insert(normalized.clone()) {
            return None;
        }
        types.insert(normalized.clone(), is_dir);
        if !is_dir && normalized == format!("{top}/compatibilitytool.vdf") {
            has_tool_file = true;
        }
    }
    if top.is_empty() || !has_tool_file {
        return None;
    }
    // Eine später gelistete Datei darf nicht Vorgaenger eines anderen
    // Eintrags sein (etwa "build" als Datei und "build/file").
    for key in types.keys() {
        let mut slash = key.find('/');
        while let Some(position) = slash {
            let ancestor = &key[..position];
            if let Some(false) = types.get(ancestor) {
                return None;
            }
            slash = key[position + 1..].find('/').map(|next| next + position + 1);
        }
    }
    Some(top)
}

// ---------------------------------------------------------------------------
// Prüfsummen (Port von expectedChecksum; SHA-256/SHA-512 eigene
// Implementationen, weil das Projekt keine Krypto-Crate einbindet)
// ---------------------------------------------------------------------------

/// Parst eine sha256sum/sha512sum-Textdatei eindeutig nach dem Digest für
/// `file_name`. Mehrdeutiges (zwei nackte Zeilen, widersprüchliche Digests,
/// falsche Längen, ungültige Zeilen) wird abgelehnt.
pub fn expected_checksum(text: &str, algo: &str, file_name: &str) -> Option<String> {
    let length = match algo {
        "sha256" => 64,
        "sha512" => 128,
        _ => return None,
    };
    if !safe_component(file_name) {
        return None;
    }
    let mut found: Option<String> = None;
    let mut plain_lines = 0usize;
    for raw in text
        .split(|c| c == '\r' || c == '\n')
        .filter(|s| !s.is_empty())
    {
        let line = raw.trim();
        if line.is_empty() {
            // Eine nur aus Leerraum bestehende Zeile verletzt das Format.
            return None;
        }
        let hex_len = line.bytes().take_while(|b| b.is_ascii_hexdigit()).count();
        if hex_len == 0 {
            return None;
        }
        let digest = &line[..hex_len];
        if digest.len() != length {
            return None;
        }
        let rest = &line[hex_len..];
        let named: Option<&str> = if rest.is_empty() {
            None
        } else {
            if !rest.starts_with(char::is_whitespace) {
                return None;
            }
            let rest = rest.trim_start();
            let rest = rest.strip_prefix('*').unwrap_or(rest);
            let name = rest.trim();
            if name.is_empty() {
                None
            } else {
                Some(name)
            }
        };
        let digest = digest.to_ascii_lowercase();
        match named {
            None => {
                plain_lines += 1;
                if plain_lines > 1 {
                    return None; // ohne Dateinamen wäre die Zuordnung mehrdeutig
                }
            }
            Some(name) if name != file_name => continue,
            Some(_) => {}
        }
        if let Some(existing) = &found {
            if *existing != digest {
                return None;
            }
        }
        found = Some(digest);
    }
    found
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256 als Hexstring (FIPS 180-4).
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            *word = u32::from_be_bytes([
                block[4 * i],
                block[4 * i + 1],
                block[4 * i + 2],
                block[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

const SHA512_K: [u64; 80] = [
    0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc,
    0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118,
    0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2,
    0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235, 0xc19bf174cf692694,
    0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65,
    0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5,
    0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4,
    0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70,
    0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed, 0x53380d139d95b3df,
    0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
    0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30,
    0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8,
    0x19a4c116b8d2d0c8, 0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8,
    0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec,
    0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b,
    0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178,
    0x06f067aa72176fba, 0x0a637dc5a2c898a6, 0x113f9804bef90dae, 0x1b710b35131c471b,
    0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c,
    0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
];

/// SHA-512 als Hexstring (FIPS 180-4).
pub fn sha512_hex(data: &[u8]) -> String {
    let mut h: [u64; 8] = [
        0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1,
        0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179,
    ];
    let bit_len = (data.len() as u128).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 144);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 128 != 112 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.chunks_exact(128) {
        let mut w = [0u64; 80];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(&block[8 * i..8 * i + 8]);
            *word = u64::from_be_bytes(bytes);
        }
        for i in 16..80 {
            let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..80 {
            let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA512_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = String::with_capacity(128);
    for word in h {
        out.push_str(&format!("{word:016x}"));
    }
    out
}

/// Hash eines Algorithms ("sha256"/"sha512") als Hexstring.
pub fn hash_hex(algo: &str, data: &[u8]) -> Option<String> {
    match algo {
        "sha256" => Some(sha256_hex(data)),
        "sha512" => Some(sha512_hex(data)),
        _ => None,
    }
}

/// Hasht eine lokale Datei und vergleicht mit dem erwarteten Digest
/// (Groß-/Kleinschreibung egal). Respektiert [`MAX_ARCHIVE_BYTES`].
pub fn verify_file_checksum(path: &Path, algo: &str, expected: &str) -> Result<bool, String> {
    let meta = fs::metadata(path)
        .map_err(|error| format!("{} konnte nicht gelesen werden: {error}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} ist keine normale Datei", path.display()));
    }
    if meta.len() > MAX_ARCHIVE_BYTES {
        return Err(text::SIZE_CAP_EXCEEDED.to_owned());
    }
    let data = fs::read(path)
        .map_err(|error| format!("{} konnte nicht gelesen werden: {error}", path.display()))?;
    let Some(actual) = hash_hex(algo, &data) else {
        return Err(format!("Unbekannter Prüfsummen-Algorithmus {algo:?}"));
    };
    Ok(actual.eq_ignore_ascii_case(expected))
}

// ---------------------------------------------------------------------------
// Versionsordnung (Port der gehärteten Vorlage: normalizedVersion,
// numericParts, compareVersions, containsVersionTag, updateAvailable,
// prereleaseName)
// ---------------------------------------------------------------------------

/// Länge des an Position 0 passenden Musters von `normalizedVersion`.
fn normalized_match_len(rest: &[u8]) -> Option<usize> {
    if rest.starts_with(b"x86_64") || rest.starts_with(b"x86-64") {
        return Some(6);
    }
    if rest.starts_with(b"x8664") {
        return Some(5);
    }
    if rest.starts_with(b"aarch64") {
        return Some(7);
    }
    if rest.starts_with(b"arm64") || rest.starts_with(b"wow64") {
        return Some(5);
    }
    if rest.starts_with(b"_v") || rest.starts_with(b"-v") {
        if rest.len() >= 3 && (b'2'..=b'4').contains(&rest[2]) {
            // Look ahead (?=\D|$): nächste Stelle keine ASCII-Ziffer oder Ende.
            let after_ok = rest.get(3).map(|b| !b.is_ascii_digit()).unwrap_or(true);
            if after_ok {
                return Some(3);
            }
        }
    }
    None
}

/// Entfernt Architektur- und Fassungs-Zusätze (x86_64, aarch64, arm64,
/// wow64, _v2.._v4) — Groß-/Kleinschreibung egal, Rest bleibt original.
pub fn normalized_version(text: &str) -> String {
    let lower: Vec<u8> = text.bytes().map(|b| b.to_ascii_lowercase()).collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < text.len() {
        match normalized_match_len(&lower[i..]) {
            Some(len) => i += len, // entfernt; Muster sind ASCII, also Grenzen sicher
            None => {
                let Some(ch) = text[i..].chars().next() else {
                    break;
                };
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    out
}

/// Die Ziffernblöcke einer Version (max. 32), nach [`normalized_version`].
pub fn numeric_parts(text: &str) -> Vec<String> {
    let normalized = normalized_version(text);
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    for ch in normalized.chars() {
        if ch.is_ascii_digit() {
            current.push(ch);
        } else if !current.is_empty() {
            parts.push(std::mem::take(&mut current));
            if parts.len() >= 32 {
                return parts;
            }
        }
    }
    if !current.is_empty() && parts.len() < 32 {
        parts.push(current);
    }
    parts
}

/// Zahlenvergleich ohne führende Nullen (längere Zahl > kürzere).
fn compare_numbers(a: &str, b: &str) -> std::cmp::Ordering {
    let a = a.trim_start_matches('0');
    let b = b.trim_start_matches('0');
    let a = if a.is_empty() { "0" } else { a };
    let b = if b.is_empty() { "0" } else { b };
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// Vergleicht zwei Versionsstrings numerisch; `None`, wenn genau eine Seite
/// kein bekanntes Format hat (dann wird kein Downgrade angeboten).
pub fn compare_versions(installed: &str, latest: &str) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering;
    let a = numeric_parts(installed);
    let b = numeric_parts(latest);
    if a.is_empty() || b.is_empty() {
        if !a.is_empty() || !b.is_empty() {
            return None;
        }
        let na = normalized_version(installed);
        let nb = normalized_version(latest);
        return Some(na.trim().to_lowercase().cmp(&nb.trim().to_lowercase()));
    }
    let common = a.len().min(b.len());
    for i in 0..common {
        let ord = compare_numbers(&a[i], &b[i]);
        if ord != Ordering::Equal {
            return Some(ord);
        }
    }
    let mut rest_a = a.len();
    let mut rest_b = b.len();
    while rest_a > common && compare_numbers(&a[rest_a - 1], "0") == Ordering::Equal {
        rest_a -= 1;
    }
    while rest_b > common && compare_numbers(&b[rest_b - 1], "0") == Ordering::Equal {
        rest_b -= 1;
    }
    if rest_a != rest_b {
        return Some(rest_a.cmp(&rest_b));
    }
    Some(Ordering::Equal)
}

/// Ob `tag` in `candidate` als eigenes Wort vorkommt (Grenzen: keine
/// alphanumerischen Zeichen davor/danach, Groß-/Kleinschreibung egal).
pub fn contains_version_tag(candidate: &str, tag: &str) -> bool {
    if candidate.is_empty() || tag.is_empty() {
        return false;
    }
    let cand = candidate.to_lowercase();
    let needle = tag.to_lowercase();
    let mut start = 0usize;
    while start <= cand.len() {
        let Some(relative) = cand[start..].find(&needle) else {
            return false;
        };
        let abs = start + relative;
        let before_ok = abs == 0
            || !cand[..abs]
                .chars()
                .next_back()
                .map(|c| c.is_ascii_alphanumeric())
                .unwrap_or(false);
        let after_idx = abs + needle.len();
        let after_ok = after_idx >= cand.len()
            || !cand[after_idx..]
                .chars()
                .next()
                .map(|c| c.is_ascii_alphanumeric())
                .unwrap_or(false);
        if before_ok && after_ok {
            return true;
        }
        start = abs + 1;
        while start < cand.len() && !cand.is_char_boundary(start) {
            start += 1;
        }
    }
    false
}

/// Ob für einen installierten Build ein Update auf `latest` existiert.
/// Kandidaten sind version, dir und interner Name; widersprüchliche Angaben
/// oder ein enthaltener Tag bedeuten "kein Update" (kein Downgrade).
pub fn update_available(version: &str, dir: &str, id: &str, latest: &str) -> bool {
    use std::cmp::Ordering;
    if latest.is_empty() {
        return false;
    }
    let mut comparison: Option<Ordering> = None;
    for candidate in [version, dir, id] {
        if candidate.is_empty() {
            continue;
        }
        if contains_version_tag(candidate, latest) {
            return false;
        }
        let Some(current) = compare_versions(candidate, latest) else {
            continue;
        };
        match comparison {
            Some(existing) if existing != current => return false,
            None => comparison = Some(current),
            _ => {}
        }
    }
    comparison == Some(Ordering::Less)
}

/// Ob ein Name eine Vorabversion bezeichnet (beta/alpha/nightly oder
/// rc/pre/preview als eigenes Wort).
pub fn prerelease_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    if lower.contains("beta") || lower.contains("alpha") || lower.contains("nightly") {
        return true;
    }
    for (i, _) in lower.char_indices() {
        let rest = &lower[i..];
        for alt in ["rc", "pre", "preview"] {
            if !rest.starts_with(alt) {
                continue;
            }
            let before_ok = i == 0
                || lower[..i]
                    .chars()
                    .next_back()
                    .map(|c| matches!(c, '-' | '.' | '_' | ' '))
                    .unwrap_or(false);
            let after_ok = rest[alt.len()..]
                .chars()
                .next()
                .map(|c| matches!(c, '-' | '.' | '_' | ' ' | '0'..='9'))
                .unwrap_or(true);
            if before_ok && after_ok {
                return true;
            }
        }
    }
    false
}

// ---------------------------------------------------------------------------
// Releases (reiner Port von parseReleases/withInstallState — das Abholen per
// curl ist nicht implementiert, siehe fetch_releases_argv)
// ---------------------------------------------------------------------------

/// Eine Fassung einer Quelle (`{tag, date, size, url, sha, algo, file,
/// variant, installed}` der alten App).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionEntry {
    pub tag: String,
    pub date: String,
    pub size: u64,
    pub url: String,
    pub sha_url: String,
    pub algo: String,
    pub file: String,
    pub variant: String,
    pub installed: bool,
}

/// Parst die JSON-Antwort der GitHub-Releases-API nach den Fassungen, die zu
/// `patterns` passen (Entwürfe, Vorabversionen und Beta-Dateien fallen heraus;
/// neuste zuerst). Rein — kein Netzwerk.
pub fn parse_releases(json: &str, patterns: &[&str]) -> Result<Vec<VersionEntry>, String> {
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|error| format!("{}: {error}", text::VERSIONS_NOT_JSON))?;
    let Some(releases) = value.as_array() else {
        return Err(text::VERSIONS_NOT_JSON.to_owned());
    };
    let mut list: Vec<VersionEntry> = Vec::new();
    for release in releases {
        let Some(obj) = release.as_object() else {
            continue;
        };
        let tag = obj
            .get("tag_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();
        let draft = obj.get("draft").and_then(|v| v.as_bool()).unwrap_or(false);
        let prerelease = obj
            .get("prerelease")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if draft || prerelease || tag.is_empty() || prerelease_name(&tag) {
            continue;
        }
        let mut assets: Vec<(String, &serde_json::Value)> = Vec::new();
        if let Some(arr) = obj.get("assets").and_then(|v| v.as_array()) {
            for asset in arr {
                let name = asset.get("name").and_then(|v| v.as_str()).unwrap_or("");
                if name.is_empty() || prerelease_name(name) {
                    continue;
                }
                assets.push((name.to_owned(), asset));
            }
        }
        // Sortiert statt QHash-Reihenfolge: deterministisch bei Mehrfachtreffern.
        assets.sort_by(|a, b| a.0.cmp(&b.0));
        let mut chosen: Option<(String, &'static str)> = None;
        for pattern in patterns {
            let want = pattern.replace("$tag", &tag);
            for (name, _) in &assets {
                if let Some(ext) = archive_ext(name) {
                    if name.strip_suffix(ext) == Some(want.as_str()) {
                        chosen = Some((name.clone(), ext));
                        break;
                    }
                }
            }
            if chosen.is_some() {
                break;
            }
        }
        let Some((file_name, ext)) = chosen else {
            continue;
        };
        let stem = file_name
            .strip_suffix(ext)
            .unwrap_or(file_name.as_str())
            .to_owned();
        let mut sha_url = String::new();
        let mut algo = String::new();
        for (name, asset) in &assets {
            let (bare, candidate_algo) = if let Some(bare) = name.strip_suffix(".sha512sum") {
                (bare, "sha512")
            } else if let Some(bare) = name.strip_suffix(".sha256sum") {
                (bare, "sha256")
            } else {
                continue;
            };
            if bare == stem || bare == file_name.as_str() {
                sha_url = asset
                    .get("browser_download_url")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_owned();
                algo = candidate_algo.to_owned();
                break;
            }
        }
        let chosen_asset = assets
            .iter()
            .find(|(name, _)| *name == file_name)
            .map(|(_, asset)| *asset);
        let size = chosen_asset
            .and_then(|asset| asset.get("size"))
            .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f as u64)))
            .unwrap_or(0);
        let url = chosen_asset
            .and_then(|asset| asset.get("browser_download_url"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();
        let date: String = obj
            .get("published_at")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .chars()
            .take(10)
            .collect();
        list.push(VersionEntry {
            tag,
            date,
            size,
            url,
            sha_url,
            algo,
            variant: variant_label(&file_name).to_owned(),
            file: file_name,
            installed: false,
        });
    }
    list.sort_by(|a, b| {
        b.date
            .cmp(&a.date)
            .then_with(|| match compare_versions(&a.tag, &b.tag) {
                Some(ord) => ord.reverse(),
                None => b.tag.cmp(&a.tag),
            })
    });
    Ok(list)
}

/// Markiert Fassungen als installiert, deren Tag in version, dir oder Name
/// eines installierten Builds als eigenes Wort vorkommt.
pub fn with_install_state(versions: &mut [VersionEntry], tools: &[InstalledBuild]) {
    for entry in versions.iter_mut() {
        let tag = entry.tag.clone();
        entry.installed = !tag.is_empty()
            && tools.iter().any(|tool| {
                contains_version_tag(&tool.version, &tag)
                    || contains_version_tag(&tool.dir, &tag)
                    || contains_version_tag(&tool.name, &tag)
            });
    }
}

// ---------------------------------------------------------------------------
// Paketmanager (Port von packagemanager.cpp, nur pacman wie updates.rs)
// ---------------------------------------------------------------------------

/// Welche Paketmanager dieses Backend kennt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManagerKind {
    Pacman,
    None,
}

/// Der erkannte Paketmanager und seine Aufrufargumente. Die Argumente sind
/// nur *Argumente*; das Programm wird bei privilegierten Läufen über
/// [`trusted_executable`] absolut aufgelöst.
#[derive(Clone, Debug)]
pub struct PackageManager {
    pub kind: ManagerKind,
    /// z. B. `"pacman"`.
    pub program: &'static str,
    /// Anzeigename, z. B. `"pacman"`.
    pub label: &'static str,
}

impl PackageManager {
    pub const PACMAN: Self = Self {
        kind: ManagerKind::Pacman,
        program: "pacman",
        label: "pacman",
    };
    pub const NONE: Self = Self {
        kind: ManagerKind::None,
        program: "",
        label: "",
    };

    /// Erkennung wie in der alten App: `MICA_PACKAGE_MANAGER` überstimmt,
    /// akzeptiert aber nur `pacman` (apt/dnf/zypper sind in diesem Port nicht
    /// implementiert); sonst wird `pacman` vertrauenswürdig aufgelöst.
    pub fn detect() -> Self {
        if let Ok(chosen) = env::var("MICA_PACKAGE_MANAGER") {
            if chosen == "pacman" {
                return if trusted_executable("pacman").is_some() {
                    Self::PACMAN
                } else {
                    Self::NONE
                };
            }
            if !chosen.is_empty() {
                log::warn!(
                    "MICA_PACKAGE_MANAGER={chosen:?} wird nicht unterstützt; dieses Backend kennt nur pacman"
                );
            }
        }
        if trusted_executable("pacman").is_some() {
            Self::PACMAN
        } else {
            Self::NONE
        }
    }

    /// Nur der fest verdrahtete pacman-Eintrag ist gültig.
    pub fn valid(&self) -> bool {
        matches!(self.kind, ManagerKind::Pacman) && self.program == "pacman"
    }

    /// Steam heißt überall gleich (Port von `steamPackages`).
    pub fn steam_packages() -> [&'static str; 1] {
        ["steam"]
    }

    /// Die MangoHud-Pakete dieser Distribution (Port von `mangoHudPackages`,
    /// pacman-Zweig).
    pub fn mangohud_packages(&self) -> &'static [&'static str] {
        match self.kind {
            ManagerKind::Pacman => &["mangohud", "lib32-mangohud"],
            ManagerKind::None => &[],
        }
    }

    /// Install-Argumente (Port von `Manager::install`, pacman-Zweig).
    pub fn install_args(&self, packages: &[&str]) -> Vec<String> {
        match self.kind {
            ManagerKind::Pacman => {
                let mut args = vec!["-S".to_owned(), "--noconfirm".to_owned()];
                args.extend(packages.iter().map(|p| (*p).to_owned()));
                args
            }
            ManagerKind::None => Vec::new(),
        }
    }

    /// Remove-Argumente (Port von `Manager::remove`, pacman-Zweig).
    pub fn remove_args(&self, packages: &[&str]) -> Vec<String> {
        match self.kind {
            ManagerKind::Pacman => {
                let mut args = vec!["-Rns".to_owned(), "--noconfirm".to_owned()];
                args.extend(packages.iter().map(|p| (*p).to_owned()));
                args
            }
            ManagerKind::None => Vec::new(),
        }
    }
}

/// Vollständiges Install-Kommando (Programm + Argumente); leer bei
/// ungültigem Manager. Builder — wird nie gestartet.
pub fn install_argv(manager: &PackageManager, packages: &[&str]) -> Vec<String> {
    if !manager.valid() {
        return Vec::new();
    }
    let mut argv = vec![manager.program.to_owned()];
    argv.extend(manager.install_args(packages));
    argv
}

/// Vollständiges Remove-Kommando; leer bei ungültigem Manager.
pub fn remove_argv(manager: &PackageManager, packages: &[&str]) -> Vec<String> {
    if !manager.valid() {
        return Vec::new();
    }
    let mut argv = vec![manager.program.to_owned()];
    argv.extend(manager.remove_args(packages));
    argv
}

/// `pacman -S --noconfirm steam` (Builder).
pub fn steam_install_argv(manager: &PackageManager) -> Vec<String> {
    install_argv(manager, &PackageManager::steam_packages())
}

/// `pacman -S --noconfirm mangohud lib32-mangohud` (Builder).
pub fn mangohud_install_argv(manager: &PackageManager) -> Vec<String> {
    install_argv(manager, manager.mangohud_packages())
}

/// `pacman -Rns --noconfirm mangohud lib32-mangohud` (Builder).
pub fn mangohud_remove_argv(manager: &PackageManager) -> Vec<String> {
    remove_argv(manager, manager.mangohud_packages())
}

// ---------------------------------------------------------------------------
// Vertrauenswürdige Programmauflösung und privilegierte Builder
// (Port der gehärteten privileged.h aus fixes/worktree, wie updates.rs)
// ---------------------------------------------------------------------------

/// Löst ein Programm ohne den PATH des Benutzers auf: nur feste
/// Systemverzeichnisse, und nur wenn die kanonische Datei und *jedes*
/// Elternverzeichnis root-eigen und nicht gruppen-/anderen-schreibbar ist.
pub fn trusted_executable(program: &str) -> Option<PathBuf> {
    if program.is_empty() || program.contains('/') || program.contains('\0') {
        return None;
    }
    for dir in ["/usr/bin", "/usr/sbin", "/bin", "/sbin"] {
        if let Some(resolved) = trusted_file(&Path::new(dir).join(program)) {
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

/// Baut `sudo -n <absolutes-programm> …` aus bereits geprüften Pfaden. Rein.
pub fn sudo_argv(sudo: &Path, program: &Path, args: &[String]) -> Vec<String> {
    let mut argv = vec![
        sudo.to_string_lossy().into_owned(),
        "-n".to_owned(),
        program.to_string_lossy().into_owned(),
    ];
    argv.extend(args.iter().cloned());
    argv
}

/// Baut das vollständige argv für einen privilegierten Lauf: `sudo` und das
/// Programm werden über [`trusted_executable`] kanonisch und absolut
/// aufgelöst. Es gibt keinen interaktiven oder grafischen Fallback (kein
/// pkexec). Die Passwortprüfung und der Lauf selbst sind nicht implementiert
/// — diese Funktion startet nichts.
pub fn privileged_argv(args: &[String]) -> Result<Vec<String>, String> {
    let Some(program_name) = args.first() else {
        return Err("Es wurde kein privilegiertes Programm übergeben".to_owned());
    };
    let program = trusted_executable(program_name).ok_or_else(|| {
        format!("Kein vertrauenswürdiges root-eigenes Programm für {program_name:?} gefunden")
    })?;
    let sudo = trusted_executable("sudo").ok_or_else(|| {
        "Kein vertrauenswürdiges root-eigenes sudo gefunden; privilegierte Aktionen benötigen sudo -n"
            .to_owned()
    })?;
    Ok(sudo_argv(&sudo, &program, &args[1..]))
}

/// Privilegiertes Install-Kommando als argv (Builder; startet nichts).
pub fn privileged_install_argv(
    manager: &PackageManager,
    packages: &[&str],
) -> Result<Vec<String>, String> {
    let argv = install_argv(manager, packages);
    if argv.is_empty() {
        return Err(text::NO_MANAGER.to_owned());
    }
    privileged_argv(&argv)
}

// ---------------------------------------------------------------------------
// Kommando-Builder für die Download-Kette (nie ausgeführt)
// ---------------------------------------------------------------------------

/// Ob `repo` die Form "besitzer/name" mit harmlosen Zeichen hat.
pub fn valid_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    [owner, name].iter().all(|part| {
        !part.is_empty()
            && *part != "."
            && *part != ".."
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    })
}

/// curl-Argumente für die Releases-API (https erzwungen). Builder.
pub fn fetch_releases_argv(repo: &str) -> Result<Vec<String>, String> {
    if !valid_repo(repo) {
        return Err(format!("Ungültige Quelle {repo:?}"));
    }
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=40");
    if !secure_https_url(&url) {
        return Err(text::INVALID_HTTPS_URL.to_owned());
    }
    Ok(vec![
        "curl".to_owned(),
        "-q".to_owned(),
        "-fsSL".to_owned(),
        "--proto".to_owned(),
        "=https".to_owned(),
        "--proto-redir".to_owned(),
        "=https".to_owned(),
        "--connect-timeout".to_owned(),
        "20".to_owned(),
        url,
    ])
}

/// curl-Argumente für den Archiv-Download: HTTPS-URL Pflicht, sicherer
/// Zielname, Größenlimit auf die gemeldete Größe. Builder.
pub fn download_argv(url: &str, dest: &Path, declared_size: u64) -> Result<Vec<String>, String> {
    if !secure_https_url(url) {
        return Err(text::INVALID_HTTPS_URL.to_owned());
    }
    let Some(file_name) = dest.file_name().and_then(|name| name.to_str()) else {
        return Err(format!("Ungültiges Ziel {}", dest.display()));
    };
    if !safe_component(file_name) {
        return Err(format!("Unsicherer Dateiname {file_name:?}"));
    }
    if declared_size > MAX_ARCHIVE_BYTES {
        return Err(text::SIZE_CAP_EXCEEDED.to_owned());
    }
    Ok(vec![
        "curl".to_owned(),
        "-q".to_owned(),
        "-fL".to_owned(),
        "--retry".to_owned(),
        "2".to_owned(),
        "--connect-timeout".to_owned(),
        "20".to_owned(),
        "--proto".to_owned(),
        "=https".to_owned(),
        "--proto-redir".to_owned(),
        "=https".to_owned(),
        "-o".to_owned(),
        dest.to_string_lossy().into_owned(),
        url.to_owned(),
    ])
}

/// curl-Argumente für das Holen der Prüfsummen-Datei. Builder.
pub fn checksum_fetch_argv(sha_url: &str) -> Result<Vec<String>, String> {
    if !secure_https_url(sha_url) {
        return Err(text::INVALID_HTTPS_URL.to_owned());
    }
    Ok(vec![
        "curl".to_owned(),
        "-q".to_owned(),
        "-fsSL".to_owned(),
        "--connect-timeout".to_owned(),
        "20".to_owned(),
        "--proto".to_owned(),
        "=https".to_owned(),
        "--proto-redir".to_owned(),
        "=https".to_owned(),
        sha_url.to_owned(),
    ])
}

/// `tar -tf <archiv> --quoting-style=c` (Builder).
pub fn tar_list_argv(archive: &Path) -> Vec<String> {
    vec![
        "tar".to_owned(),
        "-tf".to_owned(),
        archive.to_string_lossy().into_owned(),
        "--quoting-style=c".to_owned(),
    ]
}

/// `tar -tvf <archiv> --quoting-style=c --numeric-owner` (Builder).
pub fn tar_verbose_list_argv(archive: &Path) -> Vec<String> {
    vec![
        "tar".to_owned(),
        "-tvf".to_owned(),
        archive.to_string_lossy().into_owned(),
        "--quoting-style=c".to_owned(),
        "--numeric-owner".to_owned(),
    ]
}

/// `tar -xf <archiv> -C <ziel> --no-same-owner --no-same-permissions` (Builder).
pub fn tar_extract_argv(archive: &Path, dest_dir: &Path) -> Vec<String> {
    vec![
        "tar".to_owned(),
        "-xf".to_owned(),
        archive.to_string_lossy().into_owned(),
        "-C".to_owned(),
        dest_dir.to_string_lossy().into_owned(),
        "--no-same-owner".to_owned(),
        "--no-same-permissions".to_owned(),
    ]
}

/// `cp -a -- <quelle> <ziel>` für die Steam-Übernahme; Quelle muss absolut
/// sein und einen sicheren Namen haben. Builder.
pub fn adopt_copy_argv(source: &Path, staged: &Path) -> Result<Vec<String>, String> {
    if !source.is_absolute() {
        return Err(format!("Quelle {} ist nicht absolut", source.display()));
    }
    let Some(name) = source.file_name().and_then(|name| name.to_str()) else {
        return Err(format!("Ungültige Quelle {}", source.display()));
    };
    if !safe_component(name) {
        return Err(format!("Unsicherer Quellenname {name:?}"));
    }
    Ok(vec![
        "cp".to_owned(),
        "-a".to_owned(),
        "--".to_owned(),
        source.to_string_lossy().into_owned(),
        staged.to_string_lossy().into_owned(),
    ])
}

// ---------------------------------------------------------------------------
// Lese-Modell (lokale Dateien; die *_from-Funktionen nehmen explizite Pfade
// und sind so in Tests mit Temp-Verzeichnissen prüfbar)
// ---------------------------------------------------------------------------

/// Ein installierter Proton-Build (`{dir, name, version, source, isDefault,
/// update}` der alten App, ergänzt um `latest` aus der Update-Suche).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledBuild {
    pub dir: String,
    /// Anzeigename = Steam-interne Identität (erster Name nach
    /// `compat_tools`), Fallback Ordnername.
    pub name: String,
    pub version: String,
    /// Quellen-id oder `""`.
    pub source: String,
    pub is_default: bool,
    pub update: bool,
    pub latest: String,
}

/// Ein Proton-Build, den Steam selbst mitgebracht hat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamBuild {
    pub dir: String,
    pub path: PathBuf,
    pub name: String,
    pub version: String,
}

/// HOME des Benutzers.
pub fn home_dir() -> Result<PathBuf, String> {
    let home = env::var("HOME").map_err(|_| "HOME ist nicht gesetzt".to_owned())?;
    if home.is_empty() {
        return Err("HOME ist leer".to_owned());
    }
    Ok(PathBuf::from(home))
}

/// `~/.local/share/Steam/compatibilitytools.d`.
pub fn compatibility_tools_dir(home: &Path) -> PathBuf {
    home.join(".local")
        .join("share")
        .join("Steam")
        .join("compatibilitytools.d")
}

/// `~/.steam/root/config/config.vdf`.
pub fn steam_config_path(home: &Path) -> PathBuf {
    home.join(".steam")
        .join("root")
        .join("config")
        .join("config.vdf")
}

/// Die drei Steam-Roots, in denen eigene Proton-Builds liegen.
pub fn steam_common_roots(home: &Path) -> [PathBuf; 3] {
    [
        home.join(".local")
            .join("share")
            .join("Steam")
            .join("steamapps")
            .join("common"),
        home.join(".steam")
            .join("root")
            .join("steamapps")
            .join("common"),
        home.join(".steam")
            .join("steam")
            .join("steamapps")
            .join("common"),
    ]
}

/// Ob ein Programm im `PATH` liegt und ausführbar ist (lesende Präsenz-
/// prüfung wie `QStandardPaths::findExecutable`; leere PATH-Segmente werden
/// übersprungen).
pub fn find_executable(name: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    if name.is_empty() || name.contains('/') || name.contains('\0') {
        return false;
    }
    let Ok(path_var) = env::var("PATH") else {
        return false;
    };
    path_var.split(':').any(|dir| {
        if dir.is_empty() {
            return false;
        }
        let candidate = Path::new(dir).join(name);
        fs::metadata(&candidate)
            .map(|meta| meta.is_file() && meta.mode() & 0o111 != 0)
            .unwrap_or(false)
    })
}

/// Der `index`-te durch einzelne Leerzeichen getrennte Abschnitt
/// (QString::section-Semantik: aufeinanderfolgende Trenner erzeugen leere
/// Abschnitte; außerhalb des Bereichs -> "").
pub fn section_space(text: &str, index: usize) -> String {
    text.split(' ').nth(index).unwrap_or("").to_owned()
}

/// Inhalt einer `version`-Datei: `whole` = ganzer getrimmter Inhalt (Steam-
/// Builds), sonst der zweite Abschnitt (installierte Builds — die Dateien
/// enthalten real "`<unix-zeit> <version>`").
pub fn parse_version_file(text: &str, whole: bool) -> String {
    let trimmed = text.trim();
    if whole {
        trimmed.to_owned()
    } else {
        section_space(trimmed, 1)
    }
}

/// Liest den Standard-Build aus einer `config.vdf`; `""` bei Fehler.
pub fn read_default_from(path: &Path) -> String {
    match fs::read(path) {
        Ok(bytes) => steam_default_name(&String::from_utf8_lossy(&bytes)).unwrap_or_default(),
        Err(_) => String::new(),
    }
}

/// Liest die installierten Builds aus einem `compatibilitytools.d`.
/// Einträge ohne lesbare `compatibilitytool.vdf` und Symlinks werden
/// übersprungen (alte App bzw. gehärtete Vorlage); sortiert nach Ordnername.
pub fn read_tools_from(base: &Path, default: &str) -> Vec<InstalledBuild> {
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(read_dir) = fs::read_dir(base) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_dir() {
                continue;
            }
            entries.push((entry.file_name().to_string_lossy().into_owned(), path));
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let mut list = Vec::new();
    for (dir_name, path) in entries {
        let vdf_path = path.join("compatibilitytool.vdf");
        let Ok(bytes) = fs::read(&vdf_path) else {
            continue; // wie die alte App: ohne VDF kein Eintrag
        };
        let (id, _display_name) = compat_tool_identity(&String::from_utf8_lossy(&bytes));
        let name = if id.is_empty() { dir_name.clone() } else { id };
        let version = fs::read(path.join("version"))
            .map(|bytes| parse_version_file(&String::from_utf8_lossy(&bytes), false))
            .unwrap_or_default();
        list.push(InstalledBuild {
            source: source_of_folder(&dir_name).to_owned(),
            is_default: name == default,
            dir: dir_name,
            name,
            version,
            update: false,
            latest: String::new(),
        });
    }
    list
}

/// Liest die Proton-Builds, die Steam selbst mitgebracht hat (drei Roots,
/// `Proton*`-Ordner mit `proton`-Datei, Deduplikation nach Name, Symlinks
/// werden übersprungen).
pub fn read_steam_builds_from(roots: &[PathBuf]) -> Vec<SteamBuild> {
    let mut list = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for root in roots {
        let Ok(read_dir) = fs::read_dir(root) else {
            continue;
        };
        let mut entries: Vec<(String, PathBuf)> = Vec::new();
        for entry in read_dir.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("Proton") {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_dir() {
                continue;
            }
            entries.push((name, path));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, path) in entries {
            if seen.contains(&name) {
                continue;
            }
            if !path.join("proton").exists() {
                continue;
            }
            seen.insert(name.clone());
            let version = fs::read(path.join("version"))
                .map(|bytes| parse_version_file(&String::from_utf8_lossy(&bytes), true))
                .unwrap_or_default();
            list.push(SteamBuild {
                dir: name.clone(),
                path,
                name,
                version,
            });
        }
    }
    list
}

// ---------------------------------------------------------------------------
// Gesamtzustand der Seite (Spiegel der Q_PROPERTYs der alten App)
// ---------------------------------------------------------------------------

/// Gesamter Lese-Zustand der Gaming-Seite.
#[derive(Clone, Debug)]
pub struct GamingState {
    pub manager: PackageManager,
    pub mango_hud: bool,
    pub steam: bool,
    /// Die sieben Quellen in alter Reihenfolge.
    pub sources: Vec<SourceInfo>,
    /// Installierte Builds mit Standard-/Update-Stand.
    pub tools: Vec<InstalledBuild>,
    /// Von Steam mitgebrachte Builds.
    pub steam_builds: Vec<SteamBuild>,
    /// Name des Standard-Builds aus Steams `config.vdf`.
    pub default: String,
    /// Die acht Startoptions-Schalter.
    pub options: Vec<LaunchOption>,
    /// Zuletzt geladene Fassungen (nie automatisch; Netzwerk ist aus).
    pub versions: Vec<VersionEntry>,
    pub versions_of: String,
    pub busy: bool,
    pub checking: bool,
    pub progress: String,
    /// Letzte Fehlermeldung (Signal `failed` der alten App).
    pub error: String,
}

impl GamingState {
    /// Neuer Zustand: Manager erkennen, Quellen setzen, Optionen aus der
    /// (gelesenen) Benutzerkonfiguration laden, Bestand einlesen.
    pub fn load() -> Self {
        let mut state = Self {
            manager: PackageManager::detect(),
            mango_hud: false,
            steam: false,
            sources: source_infos(),
            tools: Vec::new(),
            steam_builds: Vec::new(),
            default: String::new(),
            options: default_options(),
            versions: Vec::new(),
            versions_of: String::new(),
            busy: false,
            checking: false,
            progress: String::new(),
            error: String::new(),
        };
        if let Ok(path) = options_config_path() {
            state.options = read_options_from(&path);
        }
        state.refresh();
        state
    }

    /// Liest den lokalen Bestand neu (nur lesend): Präsenz von MangoHud und
    /// Steam, Standard-Build, installierte Builds, Steam-eigene Builds.
    pub fn refresh(&mut self) {
        self.mango_hud = find_executable("mangohud");
        self.steam = find_executable("steam");
        if let Ok(home) = home_dir() {
            self.default = read_default_from(&steam_config_path(&home));
            self.tools = read_tools_from(&compatibility_tools_dir(&home), &self.default);
            self.steam_builds = read_steam_builds_from(&steam_common_roots(&home));
        }
    }

    /// Die zusammengesetzte Startoptions-Zeile.
    pub fn launch_options(&self) -> String {
        compose_launch_line(&self.options)
    }

    /// Der Text, der bei "Kopieren" in die Zwischenablage käme.
    pub fn clipboard_text(&self) -> String {
        clipboard_text(&self.launch_options())
    }

    /// Schalter umlegen — **nur im Speicher**; das Persistieren in die echte
    /// Benutzerkonfiguration ist nicht verdrahtet ([`Self::persist_options`]).
    /// Liefert `false` bei unbekannter id.
    pub fn set_option(&mut self, id: &str, on: bool) -> bool {
        let Some(option) = self.options.iter_mut().find(|option| option.id == id) else {
            return false;
        };
        option.on = on;
        true
    }

    /// ⚠ Nicht implementiert: die echte Benutzerkonfiguration wird von
    /// diesem Port nie geschrieben. Für Temp-Tests steht
    /// [`write_options_atomic`] zur Verfügung.
    pub fn persist_options(&self) -> Result<(), String> {
        Err(text::UNSUPPORTED_PERSIST.to_owned())
    }

    fn unsupported(&mut self, message: &str) -> Result<(), String> {
        self.error = message.to_owned();
        Err(message.to_owned())
    }

    /// ⚠ Nicht implementiert (privilegierte Paketaktion); Builder:
    /// [`steam_install_argv`]/[`privileged_install_argv`].
    pub fn install_steam(&mut self) -> Result<(), String> {
        self.unsupported(text::UNSUPPORTED_PRIVILEGED)
    }

    /// ⚠ Nicht implementiert (privilegierte Paketaktion); Builder:
    /// [`mangohud_install_argv`].
    pub fn install_mangohud(&mut self) -> Result<(), String> {
        self.unsupported(text::UNSUPPORTED_PRIVILEGED)
    }

    /// ⚠ Nicht implementiert (privilegierte Paketaktion); Builder:
    /// [`mangohud_remove_argv`].
    pub fn remove_mangohud(&mut self) -> Result<(), String> {
        self.unsupported(text::UNSUPPORTED_PRIVILEGED)
    }

    /// ⚠ Nicht implementiert (Netzwerk). Die Guards der alten App sind
    /// übernommen: unbekannte Quelle bzw. Valves Proton werden abgelehnt,
    /// bevor der Netzwerk-Fehler steht. Parser: [`parse_releases`].
    pub fn load_versions(&mut self, source: &str) -> Result<(), String> {
        let Some(chosen) = source_by_id(source) else {
            return self.unsupported(text::UNKNOWN_SOURCE);
        };
        if chosen.repo.is_empty() {
            return self.unsupported(text::FROM_STEAM);
        }
        self.versions_of = source.to_owned();
        self.unsupported(text::UNSUPPORTED_NETWORK)
    }

    /// ⚠ Nicht implementiert (Netzwerk/Download).
    pub fn install_newest(&mut self, source: &str) -> Result<(), String> {
        let Some(chosen) = source_by_id(source) else {
            return self.unsupported(text::UNKNOWN_SOURCE);
        };
        if chosen.repo.is_empty() {
            return self.unsupported(text::FROM_STEAM);
        }
        self.unsupported(text::UNSUPPORTED_NETWORK)
    }

    /// ⚠ Nicht implementiert (Netzwerk/Download). Die vollständige
    /// Prüfkette liegt rein vor: [`secure_https_url`], [`check_size_cap`],
    /// [`expected_checksum`], [`verify_file_checksum`],
    /// [`validate_archive_listing`] und die `*_argv`-Builder.
    pub fn install_version(&mut self, source: &str, tag: &str) -> Result<(), String> {
        let Some(chosen) = source_by_id(source) else {
            return self.unsupported(text::UNKNOWN_SOURCE);
        };
        if chosen.repo.is_empty() {
            return self.unsupported(text::FROM_STEAM);
        }
        if tag.is_empty() {
            return self.unsupported(text::NO_VERSION);
        }
        self.unsupported(text::UNSUPPORTED_NETWORK)
    }

    /// ⚠ Nicht implementiert (Netzwerk). Die Update-Logik liegt rein vor:
    /// [`update_available`].
    pub fn check_updates(&mut self) -> Result<(), String> {
        self.unsupported(text::UNSUPPORTED_NETWORK)
    }

    /// ⚠ Nicht implementiert (schreibend). Builder: [`adopt_copy_argv`].
    pub fn adopt_steam_build(&mut self, dir: &str) -> Result<(), String> {
        if !safe_component(dir) {
            return self.unsupported(text::BUILD_NOT_FOUND);
        }
        self.unsupported(text::UNSUPPORTED_WRITE)
    }

    /// ⚠ Nicht implementiert (schreibend/löschend).
    pub fn remove_tool(&mut self, dir: &str) -> Result<(), String> {
        if !safe_component(dir) {
            return self.unsupported(text::BUILD_NOT_REMOVED);
        }
        self.unsupported(text::UNSUPPORTED_WRITE)
    }

    /// ⚠ Nicht implementiert (schreibt Steams `config.vdf`). Der reine
    /// Renderer liegt vor: [`render_default_config`].
    pub fn set_default(&mut self, dir: &str) -> Result<(), String> {
        if !safe_component(dir) {
            return self.unsupported(text::DEFAULT_NOT_SET);
        }
        self.unsupported(text::UNSUPPORTED_WRITE)
    }
}

// ---------------------------------------------------------------------------
// Deutsche Texte (aus i18n/mica-settings_de.ts, Kontexte "Gaming"/
// "GamingPage", ergänzt um die Unsupported-Meldungen dieses Ports)
// ---------------------------------------------------------------------------

pub mod text {
    //! Deutsche UI-Texte wie in der alten QML-App.

    pub const NO_MANAGER: &str = "Es wurde kein Paketmanager gefunden";
    pub const VERSIONS_NOT_FETCHED: &str = "Die Versionsliste ließ sich nicht holen";
    pub const VERSIONS_NOT_JSON: &str = "Die Versionsliste war kein gültiges JSON";
    pub const FROM_STEAM: &str = "Dieser Build kommt von Steam und wird von dort übernommen";
    pub const NO_VERSION: &str = "Keine Fassung genannt";
    pub const NO_FILE: &str = "Für diese Fassung wurde keine Datei gefunden";
    pub const NO_CHECKSUM: &str = "Für diese Datei wurde keine gültige Prüfsumme gefunden";
    pub const CHECKSUM_FORMAT: &str =
        "Die Prüfsumme hatte ein ungültiges oder mehrdeutiges Format";
    pub const CHECKSUM_MISMATCH: &str = "Die Datei passt nicht zu ihrer Prüfsumme";
    pub const DOWNLOAD_FAILED: &str = "Das Herunterladen ist fehlgeschlagen";
    pub const ARCHIVE_UNREADABLE: &str = "Das Archiv ließ sich nicht lesen";
    pub const ARCHIVE_UNSAFE: &str = "Das Archiv hat eine unsichere oder unerwartete Struktur (Links, absolute Pfade und '..' sind nicht erlaubt)";
    pub const ARCHIVE_NO_BUILD: &str = "Im Archiv war kein Proton-Build";
    pub const BUILD_NOT_FOUND: &str = "Dieser Build wurde nicht gefunden";
    pub const BUILD_NOT_REMOVED: &str = "Der Build ließ sich nicht entfernen";
    pub const DEFAULT_NOT_SET: &str = "Der Standard ließ sich nicht setzen (läuft Steam?)";
    pub const STEAM_INSTALL_FAILED: &str = "Steam ließ sich nicht installieren";
    pub const MANGOHUD_INSTALL_FAILED: &str = "MangoHud ließ sich nicht installieren";
    pub const MANGOHUD_REMOVE_FAILED: &str = "MangoHud ließ sich nicht entfernen";
    pub const LOOKED_FOR_UPDATES: &str = "Nach Aktualisierungen wurde gesucht";
    pub const UNKNOWN_SOURCE: &str = "Unbekannte Quelle";
    pub const INVALID_HTTPS_URL: &str = "Keine gültige HTTPS-URL";
    pub const SIZE_CAP_EXCEEDED: &str = "Die Datei überschreitet die Größenbegrenzung";
    pub const EMPTY_FILE: &str = "Die Datei ist leer";

    pub const UNSUPPORTED_NETWORK: &str = "Netzwerkzugriffe (GitHub-Abfragen und Downloads) sind in diesem Port nicht implementiert; Prüf- und Builder-Funktionen liegen rein vor";
    pub const UNSUPPORTED_WRITE: &str = "Schreibende Aktionen (installieren, entfernen, übernehmen, Standard setzen) sind in diesem Port nicht implementiert";
    pub const UNSUPPORTED_PRIVILEGED: &str = "Privilegierte Paketaktionen sind in diesem Port nicht implementiert (nur argv-Builder mit sudo -n und absoluten Pfaden)";
    pub const UNSUPPORTED_PERSIST: &str = "Das Speichern der Startoptionen in der echten Benutzerkonfiguration ist in diesem Port nicht verdrahtet";
}

// ---------------------------------------------------------------------------
// Tests (rein — keine Prozesse, kein Netzwerk, keine schreibenden Zugriffe
// außerhalb von Temp-Verzeichnissen)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering as AtomicOrdering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// Temp-Verzeichnis, das beim Verlassen des Tests aufgeräumt wird.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let n = COUNTER.fetch_add(1, AtomicOrdering::SeqCst);
            let path = env::temp_dir().join(format!("mica-gaming-test-{}-{n}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn owned(rows: &[&str]) -> Vec<String> {
        rows.iter().map(|row| (*row).to_owned()).collect()
    }

    fn test_state() -> GamingState {
        GamingState {
            manager: PackageManager::PACMAN,
            mango_hud: false,
            steam: false,
            sources: source_infos(),
            tools: Vec::new(),
            steam_builds: Vec::new(),
            default: String::new(),
            options: default_options(),
            versions: Vec::new(),
            versions_of: String::new(),
            busy: false,
            checking: false,
            progress: String::new(),
            error: String::new(),
        }
    }

    // -- Quellen ---------------------------------------------------------------

    #[test]
    fn sources_in_old_order() {
        let infos = source_infos();
        let ids: Vec<&str> = infos.iter().map(|info| info.id).collect();
        assert_eq!(
            ids,
            ["cachyos", "ge", "em", "wineland", "dw", "rtsp", "valve"]
        );
        // Nur Valve ist nicht herunterladbar (kommt mit Steam).
        for info in &infos {
            assert_eq!(info.downloadable, info.id != "valve", "Quelle {}", info.id);
        }
        // Nur CachyOS ist empfohlen.
        assert!(infos[0].recommended);
        assert!(infos[1..].iter().all(|info| !info.recommended));
        assert_eq!(infos[0].name, "Proton-CachyOS");
        assert_eq!(infos[6].name, "Proton (Valve)");
        assert_eq!(SOURCES[0].repo, "CachyOS/proton-cachyos");
        assert_eq!(SOURCES[6].repo, "");
    }

    #[test]
    fn source_by_id_lookup() {
        assert_eq!(source_by_id("ge").map(|s| s.repo), Some("GloriousEggroll/proton-ge-custom"));
        assert!(source_by_id("valve").is_some());
        assert!(source_by_id("nope").is_none());
        assert!(source_by_id("").is_none());
    }

    #[test]
    fn asset_patterns_match_old_app() {
        use CpuLevel::*;
        assert_eq!(
            asset_patterns("cachyos", X86_64V3),
            ["proton-$tag-x86_64_v3", "proton-$tag-x86_64"]
        );
        assert_eq!(asset_patterns("cachyos", X86_64), ["proton-$tag-x86_64"]);
        assert_eq!(asset_patterns("cachyos", Aarch64), ["proton-$tag-arm64"]);
        assert_eq!(asset_patterns("ge", X86_64), ["$tag-x86_64", "$tag"]);
        assert_eq!(asset_patterns("ge", Aarch64), ["$tag-aarch64"]);
        assert_eq!(asset_patterns("em", X86_64), ["proton-$tag"]);
        assert_eq!(
            asset_patterns("wineland", X86_64V3),
            [
                "proton-$tag-x86_64_v3",
                "proton-$tag-x86_64_wow64",
                "proton-$tag-x86_64"
            ]
        );
        assert_eq!(
            asset_patterns("wineland", X86_64),
            ["proton-$tag-x86_64", "proton-$tag-x86_64_wow64"]
        );
        assert_eq!(asset_patterns("dw", X86_64), ["$tag-x86_64"]);
        assert_eq!(asset_patterns("rtsp", X86_64), ["$tag"]);
        assert!(asset_patterns("valve", X86_64).is_empty());
        assert!(asset_patterns("nope", X86_64).is_empty());
    }

    #[test]
    fn archive_ext_detection() {
        assert_eq!(archive_ext("a.tar.gz"), Some(".tar.gz"));
        assert_eq!(archive_ext("a.tar.xz"), Some(".tar.xz"));
        assert_eq!(archive_ext("a.tar.zst"), Some(".tar.zst"));
        assert_eq!(archive_ext("a.tar.bz2"), Some(".tar.bz2"));
        assert_eq!(archive_ext("a.tar.lz4"), Some(".tar.lz4"));
        assert_eq!(archive_ext("a.tgz"), Some(".tgz"));
        assert_eq!(archive_ext("a.zip"), Some(".zip"));
        assert_eq!(archive_ext("a.tar"), Some(".tar"));
        assert_eq!(archive_ext("a.rar"), None);
        assert_eq!(archive_ext("tar"), None);
        assert_eq!(archive_ext(""), None);
        // „.tar.gz“ endet nicht auf „.tgz“ — die Reihenfolge stimmt.
        assert_eq!(archive_ext("x.tar.gz"), Some(".tar.gz"));
    }

    #[test]
    fn variant_label_detection() {
        assert_eq!(variant_label("proton-x-x86_64_v3.tar.gz"), "x86-64-v3");
        assert_eq!(variant_label("proton-x-x86_64_wow64.tar.gz"), "x86-64 (wow64)");
        assert_eq!(variant_label("proton-x-aarch64.tar.gz"), "arm64");
        assert_eq!(variant_label("proton-x-arm64.tar.gz"), "arm64");
        assert_eq!(variant_label("proton-x-x86_64.tar.gz"), "x86-64");
    }

    #[test]
    fn source_of_folder_mapping() {
        assert_eq!(source_of_folder("proton-wineland-1"), "wineland");
        assert_eq!(source_of_folder("GE-Proton9-20"), "ge");
        assert_eq!(source_of_folder("dwproton-1"), "dw");
        assert_eq!(source_of_folder("dw-proton-1"), "dw");
        assert_eq!(source_of_folder("proton-rtsp-1"), "rtsp");
        assert_eq!(source_of_folder("proton-em-1"), "em");
        assert_eq!(source_of_folder("em-1"), "em");
        assert_eq!(source_of_folder("proton-cachyos-11.0-x86_64_v3"), "cachyos");
        assert_eq!(source_of_folder("Proton-GE Latest"), "");
        assert_eq!(source_of_folder("irgendwas"), "");
    }

    // -- Startoptionen ---------------------------------------------------------

    #[test]
    fn launch_line_composition() {
        let mut options = default_options();
        assert_eq!(options.len(), 8);
        assert_eq!(compose_launch_line(&options), "%command%");

        options[0].on = true; // MANGOHUD
        assert_eq!(compose_launch_line(&options), "MANGOHUD=1 %command%");

        options[1].on = true; // DXVK_HUD
        assert_eq!(
            compose_launch_line(&options),
            "MANGOHUD=1 DXVK_HUD=fps,frametime %command%"
        );

        for option in options.iter_mut() {
            option.on = true;
        }
        let line = compose_launch_line(&options);
        assert!(line.starts_with("MANGOHUD=1 DXVK_HUD=fps,frametime PROTON_USE_WINED3D=1"));
        assert!(line.ends_with(" PROTON_LOG=1 %command%"));
        // Reihenfolge folgt der Schalterliste, nicht der Eingabe.
        assert_eq!(line.matches("%command%").count(), 1);
    }

    #[test]
    fn clipboard_text_removal() {
        assert_eq!(clipboard_text("%command%"), "%command%");
        assert_eq!(clipboard_text("MANGOHUD=1 %command%"), "MANGOHUD=1");
        assert_eq!(
            clipboard_text("MANGOHUD=1 DXVK_HUD=fps,frametime %command%"),
            "MANGOHUD=1 DXVK_HUD=fps,frametime"
        );
    }

    #[test]
    fn ini_options_parsing() {
        // Format, wie QSettings es schreibt (vgl. echte gaming.conf).
        let text = "[option]\nDXVK_ASYNC=true\nDXVK_HUD=false\nMANGOHUD=true\nUNKNOWN=1\n\n[preference]\nmailbox=0\n";
        let parsed = parse_options_ini(text);
        assert_eq!(
            parsed,
            vec![
                ("DXVK_ASYNC".to_owned(), true),
                ("DXVK_HUD".to_owned(), false),
                ("MANGOHUD".to_owned(), true),
            ]
        );
        // General-Form mit option/-Präfix.
        assert_eq!(
            parse_options_ini("[General]\noption/PROTON_LOG=true\n"),
            vec![("PROTON_LOG".to_owned(), true)]
        );
        // Bool-Varianten.
        for (value, expected) in [
            ("true", true),
            ("TRUE", true),
            ("1", true),
            ("yes", true),
            ("on", true),
            ("false", false),
            ("0", false),
            ("no", false),
            ("", false),
        ] {
            let text = format!("[option]\nMANGOHUD={value}\n");
            assert_eq!(
                parse_options_ini(&text),
                vec![("MANGOHUD".to_owned(), expected)],
                "Wert {value:?}"
            );
        }
        // Kommentare und Leerzeilen stören nicht.
        assert!(parse_options_ini("# comment\n; auch\n\n[option]\n").is_empty());
    }

    #[test]
    fn options_atomic_roundtrip_temp() {
        let temp = TempDir::new();
        let path = temp.path().join("gaming.conf");
        let mut options = default_options();
        options[0].on = true; // MANGOHUD
        options[7].on = true; // PROTON_LOG
        let text = options_ini_text(&options);
        assert!(text.starts_with("[option]\nMANGOHUD=true\n"));
        assert!(text.contains("PROTON_LOG=true\n"));

        write_options_atomic(&path, &text).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), text);

        let read_back = read_options_from(&path);
        assert!(read_back[0].on);
        assert!(read_back[7].on);
        assert!(read_back[1..7].iter().all(|option| !option.on));

        // Überschreiben funktioniert auch atomar; keine Temporärdatei bleibt.
        let mut off = default_options();
        off[2].on = true;
        write_options_atomic(&path, &options_ini_text(&off)).unwrap();
        let read_back = read_options_from(&path);
        assert!(!read_back[0].on);
        assert!(read_back[2].on);
        let entries: Vec<_> = fs::read_dir(temp.path()).unwrap().collect();
        assert_eq!(entries.len(), 1, "Temporärdatei liegen geblieben");

        // Fehlende Datei -> alle aus (Standard der alten App).
        let missing = read_options_from(&temp.path().join("gibt-es-nicht.conf"));
        assert!(missing.iter().all(|option| !option.on));
    }

    // -- VDF-Parser ------------------------------------------------------------

    /// Realistisches compatibilitytool.vdf (Format wie bei echten Builds).
    const TOOL_VDF: &str = "\"compatibilitytools\"\n{\n  \"compat_tools\"\n  {\n    \"Proton-GE Latest\" // Internal name of this tool\n    {\n      \"install_path\" \".\"\n      \"display_name\" \"Proton-GE Latest\"\n      \"from_oslist\" \"windows\"\n    }\n  }\n}\n";

    #[test]
    fn vdf_compat_tool_identity() {
        let (id, display) = compat_tool_identity(TOOL_VDF);
        assert_eq!(id, "Proton-GE Latest");
        assert_eq!(display, "Proton-GE Latest");

        // Kommentare (// und /* */) werden übersprungen.
        let with_comments = "\"compatibilitytools\"\n{\n/* block\n comment */\n\"compat_tools\"\n{\n\"internal-name\"\n{\n\"display_name\" \"Anzeigename\"\n}\n}\n}\n// zeilenkommentar\n";
        let (id, display) = compat_tool_identity(with_comments);
        assert_eq!(id, "internal-name");
        assert_eq!(display, "Anzeigename");

        // Escapes in verschlüsselten Token.
        let escaped = "\"compat_tools\"\n{\n\"a\\\"b\"\n{\n}\n}\n";
        assert_eq!(compat_tool_identity(escaped).0, "a\"b");

        // Ohne compat_tools: leer (Aufrufer fällt auf den Ordnernamen zurück).
        assert_eq!(compat_tool_identity("\"other\"\n{\n}\n"), (String::new(), String::new()));
        // Kaputt (offene Klammer, offenes Quote): wird abgelehnt, nicht geraten.
        assert_eq!(compat_tool_identity("\"compat_tools\"\n{\n"), (String::new(), String::new()));
        assert_eq!(
            compat_tool_identity("\"compat_tools\" \"unclosed\n"),
            (String::new(), String::new())
        );
        // Skalares compat_tools: der Wert ist der Name (altes Regex-Verhalten).
        assert_eq!(compat_tool_identity("\"compat_tools\" \"scalar-name\"\n").0, "scalar-name");
    }

    /// Realistisches config.vdf (Verschachtelung wie bei Steam).
    const CONFIG_VDF: &str = "\"InstallConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"CompatToolMapping\"\n\t\t\t\t{\n\t\t\t\t\t\"0\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"name\"\t\t\"protonplus-proton-cachyos-latest-x86-64-v3\"\n\t\t\t\t\t\t\"config\"\t\t\"\"\n\t\t\t\t\t\t\"priority\"\t\t\"75\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n";

    #[test]
    fn vdf_steam_default_name() {
        assert_eq!(
            steam_default_name(CONFIG_VDF).as_deref(),
            Some("protonplus-proton-cachyos-latest-x86-64-v3")
        );
        // Direkter Steam-Block obenauf.
        let direct = "\"Steam\"\n{\n\"CompatToolMapping\"\n{\n\"0\"\n{\n\"name\" \"x\"\n}\n}\n}\n";
        assert_eq!(steam_default_name(direct).as_deref(), Some("x"));
        // Beides zusammen ist mehrdeutig -> abgelehnt.
        let both = format!("{direct}\"InstallConfigStore\"\n{{\n\"Software\"\n{{\n\"Valve\"\n{{\n\"Steam\"\n{{\n\"CompatToolMapping\"\n{{\n\"0\"\n{{\n\"name\" \"y\"\n}}\n}}\n}}\n}}\n}}\n}}\n");
        assert_eq!(steam_default_name(&both), None);
        // Fehlende Teile -> None.
        assert_eq!(steam_default_name("\"Steam\"\n{\n}\n"), None);
        assert_eq!(steam_default_name(""), None);
        assert_eq!(steam_default_name("kein vdf {{"), None);
        // "name" als Block statt Skalar -> None.
        let block_name = "\"Steam\"\n{\n\"CompatToolMapping\"\n{\n\"0\"\n{\n\"name\"\n{\n}\n}\n}\n}\n";
        assert_eq!(steam_default_name(block_name), None);
    }

    #[test]
    fn vdf_validate_range_depth_and_balance() {
        let b = CONFIG_VDF.as_bytes();
        assert!(validate_vdf_range(b, 0, b.len(), 0));
        // Unbalanciert.
        let open = "\"a\"\n{\n\"b\"\n{\n}\n".as_bytes().to_vec();
        assert!(!validate_vdf_range(&open, 0, open.len(), 0));
        // Tiefenlimit: 70 verschachtelte Blöcke.
        let mut deep = String::new();
        for i in 0..70 {
            deep.push_str(&format!("\"k{i}\"\n{{\n"));
        }
        for _ in 0..70 {
            deep.push_str("}\n");
        }
        let db = deep.as_bytes();
        assert!(!validate_vdf_range(db, 0, db.len(), 0));
        // 10 verschachtelte Blöcke sind okay.
        let mut ok = String::new();
        for i in 0..10 {
            ok.push_str(&format!("\"k{i}\"\n{{\n"));
        }
        for _ in 0..10 {
            ok.push_str("}\n");
        }
        let ob = ok.as_bytes();
        assert!(validate_vdf_range(ob, 0, ob.len(), 0));
    }

    // -- Standard-Build rendern -------------------------------------------------

    #[test]
    fn render_default_config_replaces_name() {
        let rendered = render_default_config(CONFIG_VDF, "GE-Proton9-20").unwrap();
        assert_eq!(steam_default_name(&rendered).as_deref(), Some("GE-Proton9-20"));
        // Übliche Schlüssel bleiben unangetastet.
        assert!(rendered.contains("\"priority\"\t\t\"75\""));
        assert!(rendered.contains("\"config\"\t\t\"\""));
        assert!(!rendered.contains("protonplus-proton-cachyos-latest"));
        // Namenswerte mit Anführungszeichen werden maskiert.
        let rendered = render_default_config(CONFIG_VDF, "a\"b\\c").unwrap();
        assert_eq!(steam_default_name(&rendered).as_deref(), Some("a\"b\\c"));
    }

    #[test]
    fn render_default_config_insert_variants() {
        // "0"-Block ohne "name": name wird eingefügt.
        let no_name = "\"Steam\"\n{\n\"CompatToolMapping\"\n{\n\"0\"\n{\n\"config\" \"\"\n}\n}\n}\n";
        let rendered = render_default_config(no_name, "neu").unwrap();
        assert_eq!(steam_default_name(&rendered).as_deref(), Some("neu"));
        assert!(rendered.contains("\"config\" \"\""));

        // Mapping ohne "0": kompletter Eintrag wird eingefügt.
        let no_zero = "\"Steam\"\n{\n\"CompatToolMapping\"\n{\n\"1\"\n{\n\"name\" \"anderer\"\n}\n}\n}\n";
        let rendered = render_default_config(no_zero, "neu").unwrap();
        assert_eq!(steam_default_name(&rendered).as_deref(), Some("neu"));
        assert!(rendered.contains("\"1\"")); // bestehender Eintrag bleibt

        // Steam-Block ohne Mapping: Mapping-Block wird eingefügt.
        let no_mapping = "\"Steam\"\n{\n\"Other\" \"x\"\n}\n";
        let rendered = render_default_config(no_mapping, "neu").unwrap();
        assert_eq!(steam_default_name(&rendered).as_deref(), Some("neu"));
        assert!(rendered.contains("\"Other\" \"x\""));
    }

    #[test]
    fn render_default_config_rejects() {
        assert!(render_default_config(CONFIG_VDF, "").is_err());
        assert!(render_default_config(CONFIG_VDF, "a\nb").is_err());
        assert!(render_default_config(CONFIG_VDF, "a\rb").is_err());
        assert!(render_default_config(CONFIG_VDF, "a\0b").is_err());
        // Kaputte Eingabe.
        assert!(render_default_config("kein vdf {{", "x").is_err());
        // Kein Steam-Block.
        assert!(render_default_config("\"Other\"\n{\n}\n", "x").is_err());
        // Mehrdeutige Steam-Blöcke.
        let direct = "\"Steam\"\n{\n}\n";
        let nested = "\"InstallConfigStore\"\n{\n\"Software\"\n{\n\"Valve\"\n{\n\"Steam\"\n{\n}\n}\n}\n}\n";
        assert!(render_default_config(&format!("{direct}{nested}"), "x").is_err());
    }

    // -- Tar-/Archivprüfung ------------------------------------------------------

    #[test]
    fn decode_tar_path_decoding() {
        assert_eq!(decode_tar_path("\"proton-9.0/file\"").as_deref(), Some("proton-9.0/file"));
        assert_eq!(decode_tar_path("\"a\\101b\"").as_deref(), Some("aAb")); // oktal
        assert_eq!(decode_tar_path("\"a\\x41b\"").as_deref(), Some("aAb")); // hex
        assert_eq!(decode_tar_path("\"a\\\\b\"").as_deref(), Some("a\\b"));
        assert_eq!(decode_tar_path("\"a\\\"b\"").as_deref(), Some("a\"b"));
        assert_eq!(decode_tar_path("\"\"").as_deref(), Some(""));
        // Ablehnungen.
        assert_eq!(decode_tar_path("plain"), None); // ohne Anführungszeichen
        assert_eq!(decode_tar_path("\"a\\qb\""), None); // unbekannter Escape
        assert_eq!(decode_tar_path("\"a\\777b\""), None); // oktal > 255
        assert_eq!(decode_tar_path("\"a\\nb\""), None); // Steuerzeichen
        assert_eq!(decode_tar_path("\"a\tb\""), None); // rohes Tab
        assert_eq!(decode_tar_path("\"a\\xffb\""), None); // ungültiges UTF-8
        assert_eq!(decode_tar_path("\"a\"b\""), None); // Quote mitten drin
    }

    #[test]
    fn safe_component_validation() {
        for ok in ["Proton-9.0-4", ".hidden", "a", "GE-Proton9-20"] {
            assert!(safe_component(ok), "{ok:?} sollte erlaubt sein");
        }
        for bad in [
            "",
            ".",
            "..",
            "a/b",
            "a\\b",
            "/abs",
            "C:",
            "c:/x",
            "a\0b",
        ] {
            assert!(!safe_component(bad), "{bad:?} sollte abgelehnt werden");
        }
    }

    #[test]
    fn secure_https_url_validation() {
        for ok in [
            "https://github.com/CachyOS/proton-cachyos/releases/download/x/a.tar.gz",
            "HTTPS://example.com/x",
            "https://example.com",
        ] {
            assert!(secure_https_url(ok), "{ok:?} sollte erlaubt sein");
        }
        for bad in [
            "",
            "http://example.com/x",
            "ftp://example.com/x",
            "https://",
            "https:///path",
            "https://exa mple.com/",
            "https://example.com/\t",
            "https://example.com/\u{7f}",
            "example.com/x",
        ] {
            assert!(!secure_https_url(bad), "{bad:?} sollte abgelehnt werden");
        }
    }

    #[test]
    fn size_caps() {
        assert!(check_size_cap(1000, 1000).is_ok());
        assert!(check_size_cap(0, 1).is_ok());
        assert!(check_size_cap(MAX_ARCHIVE_BYTES, MAX_ARCHIVE_BYTES).is_ok());
        assert!(check_size_cap(MAX_ARCHIVE_BYTES + 1, 1).is_err());
        assert!(check_size_cap(1, MAX_ARCHIVE_BYTES + 1).is_err());
        assert!(check_size_cap(1, 0).is_err()); // leere Datei
        assert!(check_checksum_cap(100).is_ok());
        assert!(check_checksum_cap(0).is_err());
        assert!(check_checksum_cap(MAX_CHECKSUM_BYTES + 1).is_err());
    }

    fn verbose_line(type_char: char, path: &str) -> String {
        format!("{type_char}rw-r--r-- 0/0  100 2026-01-01 00:00 \"{path}\"")
    }

    #[test]
    fn validate_archive_listing_accepts_safe_build() {
        let paths = "\"build/\"\n\"build/compatibilitytool.vdf\"\n\"build/proton\"\n";
        let verbose = format!(
            "{}\n{}\n{}\n",
            verbose_line('d', "build/"),
            verbose_line('-', "build/compatibilitytool.vdf"),
            verbose_line('-', "build/proton")
        );
        assert_eq!(
            validate_archive_listing(paths, &verbose).as_deref(),
            Some("build")
        );
    }

    #[test]
    fn validate_archive_listing_rejects_unsafe() {
        let safe_verbose = format!(
            "{}\n{}\n",
            verbose_line('d', "build/"),
            verbose_line('-', "build/compatibilitytool.vdf")
        );
        let safe_paths = "\"build/\"\n\"build/compatibilitytool.vdf\"\n";

        // Symlink-Eintrag.
        let paths = "\"build/\"\n\"build/link\"\n\"build/compatibilitytool.vdf\"\n";
        let verbose = format!(
            "{}\n{}\n{}\n",
            verbose_line('d', "build/"),
            verbose_line('l', "build/link"),
            verbose_line('-', "build/compatibilitytool.vdf")
        );
        assert_eq!(validate_archive_listing(paths, &verbose), None);

        // Absoluter Pfad.
        let paths = "\"build/\"\n\"/etc/passwd\"\n\"build/compatibilitytool.vdf\"\n";
        let verbose = format!(
            "{}\n{}\n{}\n",
            verbose_line('d', "build/"),
            verbose_line('-', "/etc/passwd"),
            verbose_line('-', "build/compatibilitytool.vdf")
        );
        assert_eq!(validate_archive_listing(paths, &verbose), None);

        // ".." im Pfad.
        let paths = "\"build/\"\n\"build/../evil\"\n\"build/compatibilitytool.vdf\"\n";
        let verbose = format!(
            "{}\n{}\n{}\n",
            verbose_line('d', "build/"),
            verbose_line('-', "build/../evil"),
            verbose_line('-', "build/compatibilitytool.vdf")
        );
        assert_eq!(validate_archive_listing(paths, &verbose), None);

        // Zwei oberste Ordner.
        let paths = "\"build/\"\n\"other/\"\n\"build/compatibilitytool.vdf\"\n";
        let verbose = format!(
            "{}\n{}\n{}\n",
            verbose_line('d', "build/"),
            verbose_line('d', "other/"),
            verbose_line('-', "build/compatibilitytool.vdf")
        );
        assert_eq!(validate_archive_listing(paths, &verbose), None);

        // Ohne compatibilitytool.vdf.
        let paths = "\"build/\"\n\"build/proton\"\n";
        let verbose = format!("{}\n{}\n", verbose_line('d', "build/"), verbose_line('-', "build/proton"));
        assert_eq!(validate_archive_listing(paths, &verbose), None);

        // Duplikat.
        let paths = "\"build/\"\n\"build/compatibilitytool.vdf\"\n\"build/compatibilitytool.vdf\"\n";
        let verbose = format!(
            "{}\n{}\n{}\n",
            verbose_line('d', "build/"),
            verbose_line('-', "build/compatibilitytool.vdf"),
            verbose_line('-', "build/compatibilitytool.vdf")
        );
        assert_eq!(validate_archive_listing(paths, &verbose), None);

        // Datei als Vorgaenger eines anderen Eintrags.
        let paths = "\"build/\"\n\"build/compatibilitytool.vdf\"\n\"build/compatibilitytool.vdf/x\"\n";
        let verbose = format!(
            "{}\n{}\n{}\n",
            verbose_line('d', "build/"),
            verbose_line('-', "build/compatibilitytool.vdf"),
            verbose_line('-', "build/compatibilitytool.vdf/x")
        );
        assert_eq!(validate_archive_listing(paths, &verbose), None);

        // Backslash im Pfad.
        let paths = "\"build/\"\n\"build\\\\evil\"\n\"build/compatibilitytool.vdf\"\n";
        let verbose = format!(
            "{}\n{}\n{}\n",
            verbose_line('d', "build/"),
            verbose_line('-', "build\\evil"),
            verbose_line('-', "build/compatibilitytool.vdf")
        );
        assert_eq!(validate_archive_listing(paths, &verbose), None);

        // Laufwerksbuchstabe.
        let paths = "\"build/\"\n\"C:/evil\"\n\"build/compatibilitytool.vdf\"\n";
        let verbose = format!(
            "{}\n{}\n{}\n",
            verbose_line('d', "build/"),
            verbose_line('-', "C:/evil"),
            verbose_line('-', "build/compatibilitytool.vdf")
        );
        assert_eq!(validate_archive_listing(paths, &verbose), None);

        // Einzelne Datei auf oberster Ebene ist kein Build.
        let paths = "\"lonely\"\n";
        let verbose = format!("{}\n", verbose_line('-', "lonely"));
        assert_eq!(validate_archive_listing(paths, &verbose), None);

        // trailing slash bei normaler Datei.
        let paths = "\"build/\"\n\"build/x/\"\n\"build/compatibilitytool.vdf\"\n";
        let verbose = format!(
            "{}\n{}\n{}\n",
            verbose_line('d', "build/"),
            verbose_line('-', "build/x/"),
            verbose_line('-', "build/compatibilitytool.vdf")
        );
        assert_eq!(validate_archive_listing(paths, &verbose), None);

        // Zeilenanzahl passt nicht.
        assert_eq!(validate_archive_listing(safe_paths, &verbose_line('d', "build/")), None);
        // Leere Listen.
        assert_eq!(validate_archive_listing("", ""), None);
        // Verbose-Zeile ohne schließendes Quote.
        let verbose = format!("{}\n{}\n", verbose_line('d', "build/"), "-rw-r--r-- 0/0 100 date build/compatibilitytool.vdf");
        assert_eq!(validate_archive_listing(safe_paths, &verbose), None);
        // Safe-Referenz zum Vergleich.
        assert!(validate_archive_listing(safe_paths, &safe_verbose).is_some());
    }

    // -- Prüfsummen --------------------------------------------------------------

    const SHA256_ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn expected_checksum_parsing() {
        // Standardformat: Digest + zwei Leerzeichen + Dateiname.
        let text = format!("{SHA256_ABC}  file.tar.gz\n");
        assert_eq!(
            expected_checksum(&text, "sha256", "file.tar.gz").as_deref(),
            Some(SHA256_ABC)
        );
        // Binary-Kennzeichnung "*".
        let text = format!("{SHA256_ABC} *file.tar.gz\n");
        assert_eq!(
            expected_checksum(&text, "sha256", "file.tar.gz").as_deref(),
            Some(SHA256_ABC)
        );
        // Nackte Digest-Zeile (eindeutig).
        let text = format!("{SHA256_ABC}\n");
        assert_eq!(
            expected_checksum(&text, "sha256", "file.tar.gz").as_deref(),
            Some(SHA256_ABC)
        );
        // Großschreibung wird normalisiert.
        let text = format!("{}  file.tar.gz\n", SHA256_ABC.to_uppercase());
        assert_eq!(
            expected_checksum(&text, "sha256", "file.tar.gz").as_deref(),
            Some(SHA256_ABC)
        );
        // Andere Datei wird übersprungen.
        let text = format!("{SHA256_ABC}  other.tar.gz\n");
        assert_eq!(expected_checksum(&text, "sha256", "file.tar.gz"), None);
        let text = format!("{SHA256_ABC}  other.tar.gz\n{SHA256_ABC}  file.tar.gz\n");
        assert_eq!(
            expected_checksum(&text, "sha256", "file.tar.gz").as_deref(),
            Some(SHA256_ABC)
        );
        // Mehrdeutig / kaputt.
        let two_plain = format!("{SHA256_ABC}\n{SHA256_ABC}\n");
        assert_eq!(expected_checksum(&two_plain, "sha256", "file.tar.gz"), None);
        let wrong_len = format!("{}  file.tar.gz\n", &SHA256_ABC[..63]);
        assert_eq!(expected_checksum(&wrong_len, "sha256", "file.tar.gz"), None);
        assert_eq!(expected_checksum("zzz  file.tar.gz\n", "sha256", "file.tar.gz"), None);
        let conflict = format!("{SHA256_ABC}  file.tar.gz\n{}  file.tar.gz\n", "0".repeat(64));
        assert_eq!(expected_checksum(&conflict, "sha256", "file.tar.gz"), None);
        let whitespace_line = format!("{SHA256_ABC}\n   \n");
        assert_eq!(expected_checksum(&whitespace_line, "sha256", "file.tar.gz"), None);
        // sha512 (128 Hexzeichen).
        let digest512 = "ab".repeat(64);
        let text = format!("{digest512}  file.tar.gz\n");
        assert_eq!(
            expected_checksum(&text, "sha512", "file.tar.gz").as_deref(),
            Some(digest512.as_str())
        );
        // Unbekannter Algorithmus / unsicherer Dateiname.
        assert_eq!(expected_checksum(&text, "md5", "file.tar.gz"), None);
        assert_eq!(expected_checksum(&text, "sha512", "../evil"), None);
    }

    #[test]
    fn sha256_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(sha256_hex(b"abc"), SHA256_ABC);
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // Eine Million "a" (viele Blöcke).
        let million = vec![b'a'; 1_000_000];
        assert_eq!(
            sha256_hex(&million),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn sha512_vectors() {
        assert_eq!(
            sha512_hex(b""),
            "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e"
        );
        assert_eq!(
            sha512_hex(b"abc"),
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        );
        assert_eq!(
            sha512_hex(
                b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"
            ),
            "8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909"
        );
    }

    #[test]
    fn verify_file_checksum_temp() {
        let temp = TempDir::new();
        let path = temp.path().join("datei.bin");
        fs::write(&path, b"abc").unwrap();
        assert_eq!(
            verify_file_checksum(&path, "sha256", SHA256_ABC),
            Ok(true)
        );
        // Groß-/Kleinschreibung egal.
        assert_eq!(
            verify_file_checksum(&path, "sha256", &SHA256_ABC.to_uppercase()),
            Ok(true)
        );
        assert_eq!(
            verify_file_checksum(&path, "sha256", &"0".repeat(64)),
            Ok(false)
        );
        assert!(verify_file_checksum(&path, "md5", SHA256_ABC).is_err());
        assert!(verify_file_checksum(&temp.path().join("fehlt.bin"), "sha256", SHA256_ABC).is_err());
        // Verzeichnis ist keine Datei.
        assert!(verify_file_checksum(temp.path(), "sha256", SHA256_ABC).is_err());
    }

    // -- Versionsordnung ---------------------------------------------------------

    #[test]
    fn normalized_version_and_numeric_parts() {
        assert_eq!(normalized_version("proton-9.0-x86_64_v3"), "proton-9.0-");
        assert_eq!(normalized_version("GE-Proton9-20"), "GE-Proton9-20");
        assert_eq!(normalized_version("x-aarch64"), "x-");
        assert_eq!(normalized_version("x-wow64"), "x-");
        assert_eq!(normalized_version("x_v2"), "x");
        assert_eq!(normalized_version("x-v4"), "x");
        // _v5 gehört nicht zum Muster.
        assert_eq!(normalized_version("x_v5"), "x_v5");
        assert_eq!(
            numeric_parts("cachyos-11.0-20261015-slr"),
            vec!["11", "0", "20261015"]
        );
        assert!(numeric_parts("ohne-ziffern").is_empty());
    }

    #[test]
    fn compare_versions_ordering() {
        use std::cmp::Ordering::*;
        assert_eq!(compare_versions("9.0-1", "9.0-2"), Some(Less));
        assert_eq!(compare_versions("9.0-2", "9.0-1"), Some(Greater));
        assert_eq!(compare_versions("GE-Proton9-20", "GE-Proton9-4"), Some(Greater));
        assert_eq!(compare_versions("proton-9.0", "9.0"), Some(Equal));
        assert_eq!(compare_versions("9.0", "9.0.0"), Some(Equal));
        assert_eq!(compare_versions("10.0", "9.0"), Some(Greater)); // längere Zahl gewinnt
        // Unbekanntes Format auf genau einer Seite -> None (kein Downgrade).
        assert_eq!(compare_versions("abc", "9.0"), None);
        assert_eq!(compare_versions("9.0", "abc"), None);
        // Beide ohne Ziffern: lexikografisch.
        assert_eq!(compare_versions("abc", "abd"), Some(Less));
        assert_eq!(compare_versions("abc", "abc"), Some(Equal));
    }

    #[test]
    fn contains_version_tag_boundaries() {
        assert!(contains_version_tag("GE-Proton9-20", "GE-Proton9-20"));
        assert!(contains_version_tag("version 9-20 x", "9-20"));
        assert!(contains_version_tag("9-20", "9-20"));
        // Keine Wortgrenze: davor/danach alphanumerisch.
        assert!(!contains_version_tag("GE-Proton9-20", "9-20"));
        assert!(!contains_version_tag("x9-20", "9-20"));
        assert!(!contains_version_tag("9-20x", "9-20"));
        assert!(!contains_version_tag("", "9-20"));
        assert!(!contains_version_tag("9-20", ""));
        // Groß-/Kleinschreibung egal.
        assert!(contains_version_tag("ge-proton9-20", "GE-PROTON9-20"));
    }

    #[test]
    fn update_available_logic() {
        assert!(update_available("9.0-1", "dir", "name", "9.0-2"));
        // Installierte Version enthält den Tag -> kein Update.
        assert!(!update_available("9.0-2", "dir", "name", "9.0-2"));
        // Neuer als das Neueste -> kein Downgrade anbieten.
        assert!(!update_available("9.0-3", "dir", "name", "9.0-2"));
        // Leere Angaben.
        assert!(!update_available("", "", "", "9.0-2"));
        assert!(!update_available("9.0-1", "dir", "name", ""));
        // Widersprüchliche Kandidaten -> kein Update.
        assert!(!update_available("9.0-1", "9.0-5", "", "9.0-2"));
        // Unbekanntes Format wird übersprungen, andere Kandidaten zählen.
        assert!(update_available("9.0-1", "ohne-ziffern", "", "9.0-2"));
    }

    #[test]
    fn prerelease_name_detection() {
        for pre in [
            "GE-Proton9-20-beta",
            "proton-alpha-1",
            "nightly-build",
            "rc1",
            "my-rc.2",
            "preview-build",
            "pre2",
            "x_rc-1",
        ] {
            assert!(prerelease_name(pre), "{pre:?} sollte Vorabversion sein");
        }
        for stable in ["proton-9.0", "GE-Proton9-20", "cachyos-11.0-20261015-slr", ""] {
            assert!(!prerelease_name(stable), "{stable:?} sollte stabil sein");
        }
    }

    // -- Releases-JSON ------------------------------------------------------------

    fn sample_releases_json() -> String {
        r#"[
          {
            "tag_name": "cachyos-11.0-20261015-slr",
            "draft": false,
            "prerelease": false,
            "published_at": "2026-10-15T12:00:00Z",
            "assets": [
              {"name": "proton-cachyos-11.0-20261015-slr-x86_64.tar.gz", "size": 1, "browser_download_url": "https://example.com/other"},
              {"name": "proton-cachyos-11.0-20261015-slr-x86_64_v3.tar.gz", "size": 123456789, "browser_download_url": "https://example.com/v3"},
              {"name": "proton-cachyos-11.0-20261015-slr-x86_64_v3.tar.gz.sha256sum", "size": 100, "browser_download_url": "https://example.com/sha"},
              {"name": "proton-cachyos-11.0-20261015-slr-x86_64_v3.tar.gz.beta", "size": 5, "browser_download_url": "https://example.com/beta"}
            ]
          },
          {
            "tag_name": "cachyos-10.0-1",
            "draft": false,
            "prerelease": false,
            "published_at": "2026-01-01T00:00:00Z",
            "assets": [
              {"name": "proton-cachyos-10.0-1-x86_64.tar.gz", "size": 42, "browser_download_url": "https://example.com/old"}
            ]
          },
          {"tag_name": "entwurf", "draft": true, "published_at": "2026-12-01T00:00:00Z", "assets": []},
          {"tag_name": "cachyos-11.1-beta", "draft": false, "prerelease": false, "published_at": "2026-11-01T00:00:00Z", "assets": []},
          {"tag_name": "ohne-passendes-asset", "draft": false, "prerelease": false, "published_at": "2026-06-01T00:00:00Z", "assets": [{"name": "readme.txt", "size": 1, "browser_download_url": "https://example.com/readme"}]}
        ]"#
        .to_owned()
    }

    #[test]
    fn parse_releases_filters_and_sorts() {
        let patterns = asset_patterns("cachyos", CpuLevel::X86_64V3);
        let pattern_refs: Vec<&str> = patterns.clone();
        let list = parse_releases(&sample_releases_json(), &pattern_refs).unwrap();
        // Entwurf, Beta-Tag und Release ohne passendes Asset fallen heraus.
        assert_eq!(list.len(), 2);
        // Neuestes zuerst (Datum).
        assert_eq!(list[0].tag, "cachyos-11.0-20261015-slr");
        assert_eq!(list[1].tag, "cachyos-10.0-1");
        // Bestes Muster gewinnt (v3 vor x86_64).
        assert_eq!(
            list[0].file,
            "proton-cachyos-11.0-20261015-slr-x86_64_v3.tar.gz"
        );
        assert_eq!(list[0].variant, "x86-64-v3");
        assert_eq!(list[0].size, 123456789);
        assert_eq!(list[0].url, "https://example.com/v3");
        assert_eq!(list[0].date, "2026-10-15");
        // Prüfsummen-Asset gefunden.
        assert_eq!(list[0].algo, "sha256");
        assert_eq!(list[0].sha_url, "https://example.com/sha");
        // Zweiter Release: Fallback-Muster x86_64, keine Prüfsumme.
        assert_eq!(list[1].file, "proton-cachyos-10.0-1-x86_64.tar.gz");
        assert_eq!(list[1].variant, "x86-64");
        assert_eq!(list[1].algo, "");
        assert_eq!(list[1].sha_url, "");
        assert!(!list[0].installed);

        // Kaputte Eingaben.
        assert!(parse_releases("kein json", &pattern_refs).is_err());
        assert!(parse_releases("{}", &pattern_refs).is_err());
        assert_eq!(parse_releases("[]", &pattern_refs).unwrap().len(), 0);
    }

    #[test]
    fn with_install_state_marks_installed() {
        let patterns = asset_patterns("cachyos", CpuLevel::X86_64V3);
        let mut list = parse_releases(&sample_releases_json(), &patterns).unwrap();
        let tools = vec![InstalledBuild {
            dir: "proton-cachyos-11.0-20261015-slr-x86_64_v3".to_owned(),
            name: "proton-cachyos-11.0-20261015-slr-x86_64_v3".to_owned(),
            version: "cachyos-11.0-20261015-slr".to_owned(),
            source: "cachyos".to_owned(),
            is_default: false,
            update: false,
            latest: String::new(),
        }];
        with_install_state(&mut list, &tools);
        assert!(list[0].installed);
        assert!(!list[1].installed);
        // Ohne Tools nichts installiert.
        let mut empty = parse_releases(&sample_releases_json(), &patterns).unwrap();
        with_install_state(&mut empty, &[]);
        assert!(empty.iter().all(|entry| !entry.installed));
    }

    // -- Kommando-Builder ---------------------------------------------------------

    #[test]
    fn package_manager_argv() {
        assert!(PackageManager::PACMAN.valid());
        assert!(!PackageManager::NONE.valid());
        assert_eq!(
            mangohud_install_argv(&PackageManager::PACMAN),
            owned(&["pacman", "-S", "--noconfirm", "mangohud", "lib32-mangohud"])
        );
        assert_eq!(
            mangohud_remove_argv(&PackageManager::PACMAN),
            owned(&["pacman", "-Rns", "--noconfirm", "mangohud", "lib32-mangohud"])
        );
        assert_eq!(
            steam_install_argv(&PackageManager::PACMAN),
            owned(&["pacman", "-S", "--noconfirm", "steam"])
        );
        // Kein Manager -> leere Builder.
        assert!(mangohud_install_argv(&PackageManager::NONE).is_empty());
        assert!(mangohud_remove_argv(&PackageManager::NONE).is_empty());
        assert!(steam_install_argv(&PackageManager::NONE).is_empty());
        // Gefälschter Manager wird abgelehnt.
        let forged = PackageManager {
            kind: ManagerKind::Pacman,
            program: "/tmp/pacman",
            label: "pacman",
        };
        assert!(!forged.valid());
        assert!(install_argv(&forged, &["steam"]).is_empty());
    }

    #[test]
    fn download_pipeline_argv() {
        // Releases-API.
        let argv = fetch_releases_argv("CachyOS/proton-cachyos").unwrap();
        assert_eq!(argv[0], "curl");
        assert_eq!(
            argv.last().map(String::as_str),
            Some("https://api.github.com/repos/CachyOS/proton-cachyos/releases?per_page=40")
        );
        assert!(argv.contains(&"--proto".to_owned()));
        assert!(argv.contains(&"=https".to_owned()));
        for bad in ["", "../evil", "a/b/c", "owner/name mit leerzeichen", "owner/.."] {
            assert!(fetch_releases_argv(bad).is_err(), "Repo {bad:?}");
        }

        // Download.
        let dest = Path::new("/tmp/cache/proton.tar.gz");
        let argv = download_argv("https://example.com/proton.tar.gz", dest, 1000).unwrap();
        assert_eq!(argv[0], "curl");
        assert!(argv.contains(&"-o".to_owned()));
        assert!(argv.contains(&"/tmp/cache/proton.tar.gz".to_owned()));
        assert!(argv.contains(&"=https".to_owned()));
        assert!(download_argv("http://example.com/proton.tar.gz", dest, 1000).is_err());
        assert!(download_argv("https://example.com/x", Path::new("/tmp/cache/.."), 1).is_err());
        assert!(
            download_argv("https://example.com/x", dest, MAX_ARCHIVE_BYTES + 1).is_err()
        );

        // Prüfsummen-Download.
        assert!(checksum_fetch_argv("https://example.com/sha").is_ok());
        assert!(checksum_fetch_argv("http://example.com/sha").is_err());

        // tar.
        let archive = Path::new("/tmp/cache/proton.tar.gz");
        assert_eq!(
            tar_list_argv(archive),
            owned(&["tar", "-tf", "/tmp/cache/proton.tar.gz", "--quoting-style=c"])
        );
        assert_eq!(
            tar_verbose_list_argv(archive),
            owned(&[
                "tar",
                "-tvf",
                "/tmp/cache/proton.tar.gz",
                "--quoting-style=c",
                "--numeric-owner"
            ])
        );
        assert_eq!(
            tar_extract_argv(archive, Path::new("/tmp/stage")),
            owned(&[
                "tar",
                "-xf",
                "/tmp/cache/proton.tar.gz",
                "-C",
                "/tmp/stage",
                "--no-same-owner",
                "--no-same-permissions"
            ])
        );

        // Steam-Übernahme.
        assert_eq!(
            adopt_copy_argv(Path::new("/steam/Proton 9.0"), Path::new("/stage/build")).unwrap(),
            owned(&["cp", "-a", "--", "/steam/Proton 9.0", "/stage/build"])
        );
        assert!(adopt_copy_argv(Path::new("relativ"), Path::new("/stage/build")).is_err());
        assert!(adopt_copy_argv(Path::new("/x/.."), Path::new("/stage/build")).is_err());
    }

    #[test]
    fn privileged_builders() {
        // Reiner sudo-Builder.
        assert_eq!(
            sudo_argv(
                Path::new("/usr/bin/sudo"),
                Path::new("/usr/bin/pacman"),
                &owned(&["-S", "--noconfirm"])
            ),
            owned(&["/usr/bin/sudo", "-n", "/usr/bin/pacman", "-S", "--noconfirm"])
        );
        // Pfad-basierte Namen werden nie aufgelöst.
        for bad in ["", "/usr/bin/pacman", "./pacman", "../pacman", "pacman\0"] {
            assert!(trusted_executable(bad).is_none(), "Programm {bad:?}");
        }
        assert!(privileged_argv(&[]).is_err());
        assert!(privileged_argv(&owned(&["../evil"])).is_err());
        assert_eq!(
            privileged_install_argv(&PackageManager::NONE, &["steam"]).unwrap_err(),
            text::NO_MANAGER
        );
        // Wenn die Maschine sudo+pacman vertrauenswürdig auflöst, muss das
        // argv die Form sudo -n <abs> <abs> … haben und kein pkexec enthalten.
        if let Ok(argv) = privileged_install_argv(&PackageManager::PACMAN, &["steam"]) {
            assert_eq!(argv[1], "-n");
            assert!(Path::new(&argv[0]).is_absolute());
            assert!(Path::new(&argv[2]).is_absolute());
            assert!(!argv.iter().any(|arg| arg == "pkexec"));
            assert!(argv.ends_with(&owned(&["-S", "--noconfirm", "steam"])));
        }
    }

    // -- Lese-Modell (Temp-Verzeichnisse) ----------------------------------------

    #[test]
    fn read_tools_from_temp() {
        let temp = TempDir::new();
        let base = temp.path().join("compatibilitytools.d");
        let cachyos = base.join("proton-cachyos-11.0-20261015-slr-x86_64_v3");
        let ge = base.join("Proton-GE Latest");
        let no_vdf = base.join("OhneVdf");
        fs::create_dir_all(&cachyos).unwrap();
        fs::create_dir_all(&ge).unwrap();
        fs::create_dir_all(&no_vdf).unwrap();
        fs::write(
            cachyos.join("compatibilitytool.vdf"),
            "\"compatibilitytools\"\n{\n\"compat_tools\"\n{\n\"proton-cachyos-11.0-20261015-slr-x86_64_v3\"\n{\n\"display_name\" \"CachyOS\"\n}\n}\n}\n",
        )
        .unwrap();
        fs::write(cachyos.join("version"), "1792531047 cachyos-11.0-20261015-slr\n").unwrap();
        fs::write(ge.join("compatibilitytool.vdf"), TOOL_VDF).unwrap();
        fs::write(ge.join("version"), "1797275376 GE-Proton11-19\n").unwrap();
        // Symlink wird übersprungen.
        std::os::unix::fs::symlink(&cachyos, base.join("verweis")).unwrap();

        let tools = read_tools_from(&base, "Proton-GE Latest");
        // OhneVdf (keine VDF) und verweis (Symlink) fallen heraus.
        assert_eq!(tools.len(), 2);
        // Sortiert nach Ordnername: "Proton-GE Latest" < "proton-cachyos…".
        assert_eq!(tools[0].dir, "Proton-GE Latest");
        assert_eq!(tools[0].name, "Proton-GE Latest");
        assert!(tools[0].is_default);
        assert_eq!(tools[0].version, "GE-Proton11-19");
        assert_eq!(tools[1].dir, "proton-cachyos-11.0-20261015-slr-x86_64_v3");
        assert_eq!(tools[1].name, "proton-cachyos-11.0-20261015-slr-x86_64_v3");
        assert!(!tools[1].is_default);
        assert_eq!(tools[1].version, "cachyos-11.0-20261015-slr");
        assert_eq!(tools[1].source, "cachyos");
        assert!(!tools[1].update);

        // Anderer Standard.
        let tools = read_tools_from(&base, "proton-cachyos-11.0-20261015-slr-x86_64_v3");
        assert!(!tools[0].is_default);
        assert!(tools[1].is_default);
        // Fehlendes Verzeichnis -> leer.
        assert!(read_tools_from(&temp.path().join("gibt-es-nicht"), "").is_empty());
    }

    #[test]
    fn read_steam_builds_from_temp() {
        let temp = TempDir::new();
        let root0 = temp.path().join("root0");
        let root1 = temp.path().join("root1");
        let proton = root0.join("Proton 9.0");
        let empty = root0.join("Proton Empty");
        let other = root0.join("Other");
        let hotfix = root1.join("Proton Hotfix");
        let duplicate = root1.join("Proton 9.0");
        for dir in [&proton, &empty, &other, &hotfix, &duplicate] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(proton.join("proton"), b"").unwrap();
        fs::write(proton.join("version"), "9.0-4\n").unwrap();
        fs::write(hotfix.join("proton"), b"").unwrap();
        fs::write(duplicate.join("proton"), b"").unwrap();
        // Symlink wird übersprungen.
        std::os::unix::fs::symlink(&proton, root0.join("Proton Link")).unwrap();

        let builds = read_steam_builds_from(&[root0, root1]);
        // "Proton Empty" (ohne proton-Datei), "Other" (Name), "Proton Link"
        // (Symlink) und das Duplikat aus root1 fallen heraus.
        assert_eq!(builds.len(), 2);
        assert_eq!(builds[0].dir, "Proton 9.0");
        assert_eq!(builds[0].version, "9.0-4");
        assert_eq!(builds[0].path, proton);
        assert_eq!(builds[1].dir, "Proton Hotfix");
        assert_eq!(builds[1].version, ""); // keine version-Datei
    }

    #[test]
    fn read_default_from_temp() {
        let temp = TempDir::new();
        let path = temp.path().join("config.vdf");
        fs::write(&path, CONFIG_VDF).unwrap();
        assert_eq!(
            read_default_from(&path),
            "protonplus-proton-cachyos-latest-x86-64-v3"
        );
        assert_eq!(read_default_from(&temp.path().join("fehlt.vdf")), "");
        fs::write(&path, "kaputt {{").unwrap();
        assert_eq!(read_default_from(&path), "");
    }

    #[test]
    fn find_executable_rejects_bad_names() {
        assert!(!find_executable(""));
        assert!(!find_executable("a/b"));
        assert!(!find_executable("a\0b"));
    }

    #[test]
    fn section_space_and_version_file() {
        // Real-Format: "<unix-zeit> <version>".
        assert_eq!(
            section_space("1792531047 cachyos-11.0-20261015-slr", 1),
            "cachyos-11.0-20261015-slr"
        );
        assert_eq!(section_space("single", 1), "");
        assert_eq!(section_space("a  b", 1), ""); // leerer Mittelabschnitt
        assert_eq!(section_space("a b c", 2), "c");
        assert_eq!(parse_version_file("1797275376 GE-Proton11-19\n", false), "GE-Proton11-19");
        assert_eq!(parse_version_file("  9.0-4 \n", true), "9.0-4");
        assert_eq!(parse_version_file("", false), "");
    }

    // -- Gesamtzustand ------------------------------------------------------------

    #[test]
    fn state_options_and_unsupported() {
        let mut state = test_state();
        assert_eq!(state.sources.len(), 7);
        assert_eq!(state.options.len(), 8);
        assert_eq!(state.launch_options(), "%command%");

        assert!(state.set_option("MANGOHUD", true));
        assert_eq!(state.launch_options(), "MANGOHUD=1 %command%");
        assert_eq!(state.clipboard_text(), "MANGOHUD=1");
        assert!(state.set_option("DXVK_HUD", true));
        assert_eq!(
            state.launch_options(),
            "MANGOHUD=1 DXVK_HUD=fps,frametime %command%"
        );
        assert!(!state.set_option("GIBT-NICHT", true));

        // Persistenz in die echte Konfiguration: nie.
        assert_eq!(
            state.persist_options().unwrap_err(),
            text::UNSUPPORTED_PERSIST
        );

        // Alle schreibenden/Netzwerk-Aktionen: explizite Fehler + error-Stand.
        assert_eq!(state.install_steam().unwrap_err(), text::UNSUPPORTED_PRIVILEGED);
        assert_eq!(state.error, text::UNSUPPORTED_PRIVILEGED);
        assert_eq!(
            state.install_mangohud().unwrap_err(),
            text::UNSUPPORTED_PRIVILEGED
        );
        assert_eq!(
            state.remove_mangohud().unwrap_err(),
            text::UNSUPPORTED_PRIVILEGED
        );
        assert_eq!(state.check_updates().unwrap_err(), text::UNSUPPORTED_NETWORK);
        assert_eq!(state.load_versions("nope").unwrap_err(), text::UNKNOWN_SOURCE);
        assert_eq!(state.load_versions("valve").unwrap_err(), text::FROM_STEAM);
        assert_eq!(
            state.load_versions("ge").unwrap_err(),
            text::UNSUPPORTED_NETWORK
        );
        assert_eq!(state.versions_of, "ge");
        assert_eq!(
            state.install_newest("valve").unwrap_err(),
            text::FROM_STEAM
        );
        assert_eq!(
            state.install_version("ge", "").unwrap_err(),
            text::NO_VERSION
        );
        assert_eq!(
            state.install_version("ge", "GE-Proton9-20").unwrap_err(),
            text::UNSUPPORTED_NETWORK
        );
        assert_eq!(
            state.adopt_steam_build("../evil").unwrap_err(),
            text::BUILD_NOT_FOUND
        );
        assert_eq!(
            state.adopt_steam_build("Proton 9.0").unwrap_err(),
            text::UNSUPPORTED_WRITE
        );
        assert_eq!(
            state.remove_tool("build").unwrap_err(),
            text::UNSUPPORTED_WRITE
        );
        assert_eq!(
            state.set_default("build").unwrap_err(),
            text::UNSUPPORTED_WRITE
        );
    }
}
