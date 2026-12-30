//! Privacy-Backend: Firewall (UFW), Virenschutz (ClamAV) und AdGuard Home.
//!
//! Port der alten Seiten PrivacyPage/VirusPage/FirewallPage/AdGuardPage
//! (firewall.cpp, antivirus.cpp, adguard.cpp) mit den gehärteten Regeln aus
//! fixes/worktree (antivirus.cpp, adguard.cpp, privileged.h).
//!
//! Sicherheitsmodell:
//! - Alle `load()`-Funktionen sind rein lesend: Systemdateien, `systemctl
//!   is-active/is-enabled` und HTTP-GET auf Loopback. Sie verändern nichts.
//!   Darf eine Datei nur root lesen, wird `sudo -n cat` versucht (ebenfalls
//!   nur lesend; argv enthält dabei nur den Pfad).
//! - Die Action-Funktionen (`firewall_set_enabled`, `antivirus_set_realtime`,
//!   `adguard_set_protection`, ...) sind Code, der erst beim Aufruf schreibt.
//!   Privilegierte Aktionen laufen ausschließlich über `sudo -n`; ein
//!   pkexec-Fallback ist nicht implementiert und wird als Fehler gemeldet.
//! - Der manuelle Scan läuft bewusst UNprivilegiert als aufrufender Benutzer
//!   (eigene Dateien, kein sudo) und steht im eigenen Abschnitt weiter unten.
//!   Er ist blockierend und gehört in einen Worker-Thread.
//! - AdGuard-Zugangsdaten werden zur Laufzeit aus ~/.config/mica/mica.conf
//!   gelesen. Sie erscheinen nie in Logs (Debug ist geschwärzt), nie in argv
//!   (HTTP läuft über TcpStream, nicht über curl) und nie in Fehlermeldungen.
//!   HTTP nur auf Loopback, mit Timeouts und ohne Weiterleitungen; HTTPS wird
//!   mangels TLS in std ausdrücklich als nicht unterstützt gemeldet, statt ein
//!   falsches Ergebnis zu liefern.
//! - Das automatische Nachstarten von AdGuard Home (ensureService der alten
//!   App) ist absichtlich NICHT implementiert: Laden bleibt lesend, der
//!   Benutzer startet den Dienst über die Action selbst.

use std::{
    collections::HashSet,
    env,
    fs,
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};

use serde_json::{json, Value};

const UFW_CONF: &str = "/etc/ufw/ufw.conf";
const UFW_DEFAULT: &str = "/etc/default/ufw";
const UFW_USER_RULES: &str = "/etc/ufw/user.rules";
const UFW_USER6_RULES: &str = "/etc/ufw/user6.rules";
const CLAMAV_DIR: &str = "/var/lib/clamav";
const ADGUARD_UNIT: &str = "AdGuardHome.service";
const ADGUARD_BINARY: &str = "/opt/AdGuardHome/AdGuardHome";
const ADGUARD_UNIT_PATHS: [&str; 2] = [
    "/etc/systemd/system/AdGuardHome.service",
    "/usr/lib/systemd/system/AdGuardHome.service",
];
pub const ADGUARD_DEFAULT_ADDRESS: &str = "http://127.0.0.1:3000";
const CONFIG_USER_KEY: &str = "adguard-user";
const CONFIG_PASSWORD_KEY: &str = "adguard-password";
const CONFIG_ADDRESS_KEY: &str = "adguard-address";

/// Wie in der gehärteten Vorlage: Definitionen älter als 7 Tage sind alt.
const MAX_DEFINITION_AGE_SECS: i64 = 7 * 24 * 60 * 60;
/// Eine Zukunfts-Datumsangabe über 5 Minuten gilt nicht als Frische.
const FUTURE_TOLERANCE_SECS: i64 = 5 * 60;
/// Grenzen für den HTTP-Client, damit keine Antwort unbegrenzt wächst.
const HTTP_HEAD_CAP: usize = 64 * 1024;
const HTTP_BODY_CAP: usize = 4 * 1024 * 1024;

// ---------------------------------------------------------------------------
// Allgemeine Helfer
// ---------------------------------------------------------------------------

struct CmdOutput {
    code: i32,
    stdout: String,
    stderr: String,
}

/// Startet ein Kommando mit Timeout. Nur für Kommandos mit KLEINER Ausgabe
/// (systemctl, sudo, ufw): die Pipes werden erst nach dem Exit gelesen, eine
/// volle Pipe würde das Kind blockieren. Für große Ausgaben `output()` nutzen.
fn capture_timeout(program: &Path, args: &[&str], timeout: Duration) -> Result<CmdOutput, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("LC_ALL", "C")
        .spawn()
        .map_err(|error| format!("{} konnte nicht gestartet werden: {error}", program.display()))?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let output = child
                    .wait_with_output()
                    .map_err(|error| format!("Ausgabe von {} konnte nicht gelesen werden: {error}", program.display()))?;
                return Ok(CmdOutput {
                    code: output.status.code().unwrap_or(-1),
                    stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                });
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "{} überschritt das Zeitlimit von {} s",
                        program.display(),
                        timeout.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(format!("{} konnte nicht abgefragt werden: {error}", program.display())),
        }
    }
}

/// Gehärtete Programmsuche (privileged.h): keine PATH-Befragung. Die Datei
/// und alle Elternverzeichnisse bis / müssen root gehören; nichts davon darf
/// für Gruppe oder Andere schreibbar sein.
fn trusted_file(candidate: &Path) -> Option<PathBuf> {
    if !candidate.is_absolute() {
        return None;
    }
    let canonical = fs::canonicalize(candidate).ok()?;
    let meta = fs::metadata(&canonical).ok()?;
    if !meta.is_file() || meta.uid() != 0 || meta.mode() & 0o111 == 0 {
        return None;
    }
    let mut dir = canonical.parent();
    while let Some(directory) = dir {
        let meta = fs::metadata(directory).ok()?;
        if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return None;
        }
        dir = directory.parent(); // für "/" ist das None und die Schleife endet
    }
    Some(canonical)
}

fn trusted_executable(name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('\0') {
        return None;
    }
    if name.contains('/') {
        return trusted_file(Path::new(name));
    }
    for directory in ["/usr/bin", "/usr/sbin", "/bin", "/sbin"] {
        if let Some(path) = trusted_file(&Path::new(directory).join(name)) {
            return Some(path);
        }
    }
    None
}

/// Wie `exists`, aber PermissionDenied (z. B. root-only /opt/AdGuardHome)
/// zählt als vorhanden: die Datei ist da, nur für uns nicht lesbar.
fn loose_exists(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(_) => true,
        Err(error) => error.kind() == io::ErrorKind::PermissionDenied,
    }
}

/// Lesend, auch wenn die Datei nur root gehört: erst direkt, bei
/// PermissionDenied über `sudo -n cat -- <pfad>` (nur lesend, kein Sekret in argv).
fn read_text_root(path: &str) -> Result<String, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            let Some(sudo) = trusted_executable("sudo") else {
                return Err(format!("{path} ist nicht lesbar und sudo fehlt: {error}"));
            };
            let out = capture_timeout(&sudo, &["-n", "cat", "--", path], Duration::from_secs(10))
                .map_err(|sudo_error| format!("{path} ist nicht lesbar ({error}); sudo -n cat scheiterte: {sudo_error}"))?;
            if out.code != 0 {
                return Err(format!("{path} ist nicht lesbar ({error}); sudo -n cat: {}", short_output(&out.stderr)));
            }
            Ok(out.stdout)
        }
        Err(error) => Err(format!("{path} konnte nicht gelesen werden: {error}")),
    }
}

/// Ausgabe auf 500 Zeichen kürzen (gehärtete Vorlage: withDetails/shortOutput).
fn short_output(output: &str) -> String {
    let trimmed = output.trim();
    if trimmed.chars().count() > 500 {
        let mut shortened: String = trimmed.chars().take(500).collect();
        shortened.push('…');
        shortened
    } else {
        trimmed.to_owned()
    }
}

fn epoch_secs(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_secs() as i64,
        Err(error) => -(error.duration().as_secs() as i64),
    }
}

fn now_secs() -> i64 {
    epoch_secs(SystemTime::now())
}

// ---------------------------------------------------------------------------
// Firewall (UFW) – firewall.cpp
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirewallRule {
    pub action: String,
    pub proto: String,
    pub port: String,
    pub from: String,
    pub direction: String,
    /// true, wenn die Regel aus user6.rules (IPv6) stammt.
    pub ipv6: bool,
}

#[derive(Clone, Debug, Default)]
pub struct FirewallState {
    /// ufw ist installiert.
    pub available: bool,
    pub enabled: bool,
    /// Standardrichtlinie für eingehend (drop, accept, reject, ...).
    pub incoming: String,
    /// Standardrichtlinie für ausgehend.
    pub outgoing: String,
    pub rules: Vec<FirewallRule>,
    pub errors: Vec<String>,
}

/// Der Wert von "KEY=value" in einer Konfigurationsdatei, Anführungszeichen
/// entfernt (firewall.cpp: value()).
fn config_value(text: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}=");
    text.lines().find_map(|line| {
        let trimmed = line.trim();
        trimmed
            .strip_prefix(prefix.as_str())
            .map(|value| value.replace('"', "").trim().to_owned())
    })
}

/// Die Richtlinien, wie die Seite sie nennt (firewall.cpp: policyName()).
fn policy_name(policy: &str) -> String {
    policy.to_lowercase()
}

/// Die Regeln, die UFW geschrieben hat: eine Zeile
/// "### tuple ### action proto port from any to direction" pro Regel.
fn parse_user_rules(text: &str, ipv6: bool) -> Vec<FirewallRule> {
    let mut rules = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("### tuple ###") else {
            continue;
        };
        let parts: Vec<&str> = rest.split_whitespace().collect();
        if parts.len() < 7 {
            continue;
        }
        rules.push(FirewallRule {
            action: parts[0].to_owned(),
            proto: parts[1].to_owned(),
            port: parts[2].to_owned(),
            from: parts[3].to_owned(),
            direction: parts[6].to_owned(),
            ipv6,
        });
    }
    rules
}

impl FirewallState {
    /// Rein lesend: /etc/ufw/ufw.conf, /etc/default/ufw, user.rules/user6.rules.
    /// Alle Dateien sind normalerweise für jeden lesbar; sonst sudo -n cat.
    pub fn load() -> Self {
        let mut state = Self::default();
        state.available = trusted_executable("ufw").is_some();
        if !state.available {
            return state;
        }
        match read_text_root(UFW_CONF) {
            Ok(text) => {
                state.enabled = config_value(&text, "ENABLED")
                    .map(|value| value.eq_ignore_ascii_case("yes"))
                    .unwrap_or(false);
            }
            Err(error) => state.errors.push(error),
        }
        match read_text_root(UFW_DEFAULT) {
            Ok(text) => {
                state.incoming =
                    config_value(&text, "DEFAULT_INPUT_POLICY").map(|value| policy_name(&value)).unwrap_or_default();
                state.outgoing =
                    config_value(&text, "DEFAULT_OUTPUT_POLICY").map(|value| policy_name(&value)).unwrap_or_default();
            }
            Err(error) => state.errors.push(error),
        }
        match read_text_root(UFW_USER_RULES) {
            Ok(text) => state.rules.extend(parse_user_rules(&text, false)),
            Err(error) => state.errors.push(error),
        }
        // user6.rules (IPv6) fehlt auf manchem System; das ist kein Fehler.
        if Path::new(UFW_USER6_RULES).exists() {
            match read_text_root(UFW_USER6_RULES) {
                Ok(text) => state.rules.extend(parse_user_rules(&text, true)),
                Err(error) => state.errors.push(error),
            }
        }
        state
    }
}

// ---------------------------------------------------------------------------
// Virenschutz (ClamAV) – antivirus.cpp mit den Härtungen aus fixes/worktree
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct AntivirusState {
    /// clamscan ist installiert.
    pub available: bool,
    /// On-Access-Schutz (clamav-clamonacc) läuft.
    pub realtime: bool,
    /// false, wenn der Dienstzustand nicht ermittelt werden konnte.
    pub realtime_known: bool,
    /// Der gemeinsame clamd-Daemon (wird vom Schalter nie gestoppt).
    pub daemon_active: bool,
    /// daily.cld/daily.cvd ist vorhanden.
    pub definitions_present: bool,
    /// Version UND Datum sind bekannt.
    pub definitions_known: bool,
    pub definitions_old: bool,
    /// Signaturversion, die clamscan selbst meldet (z. B. "28226").
    pub definitions_version: String,
    /// Zeitpunkt der täglichen Datenbank in UTC (std hat keine Zeitzonen).
    pub definitions_date: String,
    /// Rohzeit für die lokale Kurzformatierung in der Oberfläche.
    pub definitions_modified_unix: Option<i64>,
    pub errors: Vec<String>,
}

/// Die Signaturversion aus "ClamAV 1.5.5/28226/Wed Dec 30 07:25:04 2026"
/// (gehärtete parseDefinitionVersion: numerisch, alle Teile vorhanden).
fn parse_definition_version(output: &str) -> Option<String> {
    let text = output.trim();
    let parts: Vec<&str> = text.split('/').collect();
    if parts.len() < 3 {
        return None;
    }
    let first = parts[0];
    if !first.starts_with("ClamAV ") || first[7..].trim().is_empty() || parts[2].trim().is_empty() {
        return None;
    }
    let version = parts[1].trim();
    match version.parse::<u64>() {
        Ok(number) if number > 0 => Some(version.to_owned()),
        _ => None,
    }
}

/// is-active für ClamAV: auch Übergänge sind bekannte Zustände (gehärtete
/// publishRefresh), aktiv ist nur "active".
fn parse_antivirus_active(state: &str) -> Option<bool> {
    match state.trim() {
        "active" => Some(true),
        "inactive" | "failed" | "activating" | "deactivating" => Some(false),
        _ => None,
    }
}

/// is-active für AdGuard: Übergänge sind UNBEKANNT, kein Grund für einen
/// automatischen Start (gehärtete querySystemctl).
fn parse_adguard_active(state: &str) -> Option<bool> {
    match state.trim() {
        "active" => Some(true),
        "inactive" | "failed" => Some(false),
        _ => None,
    }
}

/// is-enabled: alle bekannten Systemd-Zustände (gehärtete querySystemctl).
fn parse_is_enabled(state: &str) -> Option<bool> {
    match state.trim() {
        "enabled" | "enabled-runtime" => Some(true),
        "disabled" | "masked" | "masked-runtime" | "static" | "indirect" | "generated" | "transient" => Some(false),
        _ => None,
    }
}

/// systemctl is-active/is-enabled mit LC_ALL=C und Timeout. Der Exit-Code ist
/// bei diesen Verben bewusst egal (inactive/failed laufen auf Exit 3); der
/// Zustand steht in stdout.
fn systemctl_query(verb: &str, unit: &str) -> Result<String, String> {
    let systemctl = trusted_executable("systemctl").ok_or("systemctl wurde nicht gefunden")?;
    let out = capture_timeout(&systemctl, &[verb, unit], Duration::from_secs(5))?;
    Ok(out.stdout.trim().to_owned())
}

struct DefinitionMeta {
    present: bool,
    old: bool,
    modified_secs: i64,
}

/// Alter der Definitionen (gehärtete readDefinitionMetadata): nur die
/// tägliche Datenbank zählt, damit eine frisch angefasste main/bytecode-Datei
/// eine alte daily.cld nicht frisch aussehen lässt.
fn definition_meta(dir: &Path, now: i64) -> DefinitionMeta {
    let mut newest: Option<i64> = None;
    for name in ["daily.cld", "daily.cvd"] {
        if let Ok(meta) = fs::metadata(dir.join(name)) {
            if meta.is_file() {
                if let Ok(modified) = meta.modified() {
                    let secs = epoch_secs(modified);
                    if newest.map(|current| secs > current).unwrap_or(true) {
                        newest = Some(secs);
                    }
                }
            }
        }
    }
    match newest {
        None => DefinitionMeta { present: false, old: true, modified_secs: 0 },
        Some(secs) => DefinitionMeta { present: true, old: definition_age_old(secs, now), modified_secs: secs },
    }
}

fn definition_age_old(modified_secs: i64, now: i64) -> bool {
    let age = now - modified_secs;
    age > MAX_DEFINITION_AGE_SECS || age < -FUTURE_TOLERANCE_SECS
}

/// Howard Hinnants Algorithmus: Tage seit 1970-01-01 -> (Jahr, Monat, Tag).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Datum als "YYYY-MM-DD HH:MM UTC". std hat keine Zeitzonendatenbank, daher
/// bewusst UTC statt einer geratenen lokalen Zeit.
fn format_epoch_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let secs_of_day = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

impl AntivirusState {
    /// Rein lesend: Dateimetadaten unter /var/lib/clamav, `clamscan --version`
    /// und `systemctl is-active` für clamonacc und daemon.
    pub fn load() -> Self {
        let mut state = Self::default();
        let clamscan = trusted_executable("clamscan");
        state.available = clamscan.is_some();
        let now = now_secs();

        let meta = definition_meta(Path::new(CLAMAV_DIR), now);
        state.definitions_present = meta.present;
        if meta.present {
            state.definitions_date = format_epoch_utc(meta.modified_secs);
            state.definitions_modified_unix = Some(meta.modified_secs);
        }

        if let Some(clamscan) = &clamscan {
            match capture_timeout(clamscan, &["--version"], Duration::from_secs(5)) {
                Ok(out) if out.code == 0 => {
                    state.definitions_version = parse_definition_version(&out.stdout).unwrap_or_default();
                }
                Ok(out) => state.errors.push(format!("clamscan --version schlug fehl: {}", short_output(&out.stderr))),
                Err(error) => state.errors.push(error),
            }
        }
        // Gehärtete publishRefresh: bekannt nur mit Datei UND Version.
        state.definitions_known = meta.present && !state.definitions_version.is_empty();
        state.definitions_old = !state.definitions_known || meta.old;

        match systemctl_query("is-active", "clamav-clamonacc") {
            Ok(text) => match parse_antivirus_active(&text) {
                Some(active) => {
                    state.realtime_known = true;
                    state.realtime = active;
                }
                None => state.errors.push(format!("Unbekannter clamav-clamonacc-Zustand: {text}")),
            },
            Err(error) => state.errors.push(error),
        }
        if let Ok(text) = systemctl_query("is-active", "clamav-daemon") {
            state.daemon_active = text == "active";
        }
        state
    }

    /// Die "keine Aktion nötig"-Aussage der Übersicht (ohne Scan-Historie:
    /// die ist Sitzungszustand der Seite, kein Systemzustand).
    pub fn protected_now(&self) -> bool {
        self.available && self.realtime_known && self.realtime && self.definitions_known && !self.definitions_old
    }
}

// ---------------------------------------------------------------------------
// Unprivilegierte Benutzeraktion: manueller Scan (antivirus.cpp)
//
// Bewusst getrennt von allen privilegierten Aktionen: der Scan liest die
// eigenen Dateien des Benutzers und läuft OHNE sudo als aufrufender Benutzer.
// Er ist blockierend (kein Live-Fortschritt, kein Abbruch) und gehört in
// einen Worker-Thread.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanThreat {
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub struct ScanReport {
    pub scanned: u64,
    pub infected: u64,
    pub threats: Vec<ScanThreat>,
    pub summary: String,
}

/// Steuerzeichen, Unicode-Trenner und Ersatzzeichen machen eine Zeile
/// mehrdeutig (gehärtete hasUnsafeCharacters).
fn has_unsafe_chars(text: &str) -> bool {
    text.chars().any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}' || c == '\u{FFFD}')
}

/// Lexikalische Pfadnormalisierung (wie QDir::cleanPath) ohne Dateisystem.
fn clean_path(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    format!("/{}", parts.join("/"))
}

/// Parser für die clamscan-Ausgabe mit den Härtungen aus fixes/worktree:
/// jede Mehrdeutigkeit (Pfad außerhalb des Scan-Wurzels, Duplikat,
/// Steuerzeichen, unbekanntes Zeilenformat) invalidiert das GESAMTE
/// Ergebnis, statt still mitzuzählen.
struct ScanParser<'a> {
    root: &'a str,
    seen: HashSet<String>,
    scanned: u64,
    infected: u64,
    threats: Vec<ScanThreat>,
    valid: bool,
}

impl<'a> ScanParser<'a> {
    fn new(root: &'a str) -> Self {
        Self {
            root,
            seen: HashSet::new(),
            scanned: 0,
            infected: 0,
            threats: Vec::new(),
            valid: true,
        }
    }

    fn plausible(&self, path: &str) -> bool {
        if path.is_empty() || has_unsafe_chars(path) || !path.starts_with('/') {
            return false;
        }
        let candidate = clean_path(path);
        let root = clean_path(self.root);
        if root == "/" {
            candidate != "/"
        } else {
            candidate != root && candidate.starts_with(&format!("{root}/"))
        }
    }

    fn parse_line(&mut self, line: &str) {
        if line.is_empty() {
            return;
        }
        if has_unsafe_chars(line) {
            self.valid = false;
            return;
        }
        let (path, name) = if let Some(stripped) = line.strip_suffix(": OK") {
            (stripped.to_owned(), None)
        } else if line.ends_with(" FOUND") {
            let Some(separator) = line.rfind(": ") else {
                self.valid = false;
                return;
            };
            if separator == 0 {
                self.valid = false;
                return;
            }
            let name_start = separator + 2;
            let name_end = line.len() - 6; // " FOUND"
            if name_end <= name_start {
                self.valid = false;
                return;
            }
            let name = &line[name_start..name_end];
            if name.trim().is_empty() {
                self.valid = false;
                return;
            }
            (line[..separator].to_owned(), Some(name.to_owned()))
        } else {
            self.valid = false;
            return;
        };
        let path = clean_path(&path);
        // Duplikate und eingeschleuste Zeilen dürfen nie zusätzliche Funde
        // oder Zähler erzeugen.
        if !self.plausible(&path) || self.seen.contains(&path) {
            self.valid = false;
            return;
        }
        self.seen.insert(path.clone());
        self.scanned += 1;
        if let Some(name) = name {
            self.infected += 1;
            self.threats.push(ScanThreat { path, name });
        }
    }
}

/// Manueller Scan eines Ordners als aufrufender Benutzer (kein sudo).
/// Leerer Pfad bedeutet das Home-Verzeichnis. Blockierend; Abbruch und
/// Live-Fortschritt sind nicht implementiert.
pub fn scan_user_path(path: &str) -> Result<ScanReport, String> {
    let requested = if path.trim().is_empty() {
        env::var("HOME").map_err(|_| "HOME ist nicht gesetzt".to_string())?
    } else {
        path.trim().to_owned()
    };
    let meta = fs::metadata(&requested).map_err(|error| format!("{requested} wurde nicht gefunden: {error}"))?;
    if !meta.is_dir() {
        return Err(format!("{requested} ist kein Ordner"));
    }
    let canonical =
        fs::canonicalize(&requested).map_err(|error| format!("{requested} konnte nicht aufgelöst werden: {error}"))?;
    let canonical_text = canonical.to_string_lossy().into_owned();
    if has_unsafe_chars(&canonical_text) {
        return Err("Der Ordner hat einen ungültigen oder nicht unterstützten Namen".into());
    }
    let clamscan = trusted_executable("clamscan").ok_or("ClamAV ist nicht installiert")?;
    // Gehärtete Argumente: kein Löschen, keinen Symlinks folgen, der kanonische
    // Pfad steht hinter dem Options-Terminator "--".
    let output = Command::new(&clamscan)
        .args([
            "--recursive=yes",
            "--stdout",
            "--no-summary",
            "--remove=no",
            "--follow-dir-symlinks=0",
            "--follow-file-symlinks=0",
            "--",
        ])
        .arg(&canonical)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("clamscan konnte nicht gestartet werden: {error}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut parser = ScanParser::new(&canonical_text);
    for line in stdout.lines() {
        parser.parse_line(line.strip_suffix('\r').unwrap_or(line));
    }
    let code = output.status.code().unwrap_or(-1);
    let no_errors = stderr.trim().is_empty();
    // Gehärtete finishScan: Exit 0 nur mit null Funden, Exit 1 nur mit Funden,
    // leeres stderr und vollständig gültiges Parsing. Sonst wird nie ein
    // sauberer Status angenommen.
    let consistent =
        parser.valid && no_errors && ((code == 0 && parser.infected == 0) || (code == 1 && parser.infected > 0));
    if !consistent {
        return Err(format!(
            "Das Scan-Ergebnis war inkonsistent (Exit {code}, {} Funde, Parsing gültig: {}, stderr leer: {}); es wurde kein sauberer Status angenommen. {}",
            parser.infected,
            parser.valid,
            no_errors,
            short_output(&stderr)
        ));
    }
    let summary = if code == 0 {
        format!("Keine Bedrohungen gefunden. {} Dateien geprüft.", parser.scanned)
    } else {
        format!("{} Bedrohungen gefunden.", parser.infected)
    };
    Ok(ScanReport {
        scanned: parser.scanned,
        infected: parser.infected,
        threats: parser.threats,
        summary,
    })
}

// ---------------------------------------------------------------------------
// AdGuard Home – adguard.cpp mit den Härtungen aus fixes/worktree
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdGuardFilter {
    pub id: i64,
    pub name: String,
    pub enabled: bool,
    pub rules: i64,
    pub url: String,
}

#[derive(Clone, Debug, Default)]
pub struct AdGuardState {
    /// Lokales Unit/Binary vorhanden oder Panel-Adresse konfiguriert.
    pub available: bool,
    /// Das lokale Unit darf über systemctl verwaltet werden.
    pub service_managed: bool,
    pub running: bool,
    pub running_known: bool,
    pub enabled: bool,
    pub enabled_known: bool,
    /// Normalisierte Panel-Adresse (ohne Zugangsdaten).
    pub address: String,
    pub address_valid: bool,
    /// Die API hat mit den gespeicherten Zugangsdaten geantwortet.
    pub signed_in: bool,
    /// AdGuards eigener Schutzschalter; nur gültig mit protection_known.
    pub protection: bool,
    pub protection_known: bool,
    pub version: String,
    pub queries: u64,
    pub blocked: u64,
    pub stats_known: bool,
    pub filters: Vec<AdGuardFilter>,
    pub filters_known: bool,
    pub primary_dns: String,
    pub secondary_dns: String,
    pub additional_dns: usize,
    pub dns_known: bool,
    pub status_error: String,
    pub errors: Vec<String>,
}

/// Zugangsdaten aus mica.conf. Debug schwärzt das Passwort, damit es nie in
/// Logs landet.
#[derive(Clone, Default)]
struct Credentials {
    user: String,
    password: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Credentials")
            .field("user", &self.user)
            .field("password", &"<geschwärzt>")
            .finish()
    }
}

struct PanelConfig {
    credentials: Option<Credentials>,
    address: Option<String>,
    permission_warning: Option<String>,
}

fn config_path() -> Result<PathBuf, String> {
    if let Ok(config_home) = env::var("XDG_CONFIG_HOME") {
        if !config_home.is_empty() {
            return Ok(Path::new(&config_home).join("mica/mica.conf"));
        }
    }
    let home = env::var("HOME").map_err(|_| "HOME ist nicht gesetzt".to_string())?;
    Ok(Path::new(&home).join(".config/mica/mica.conf"))
}

/// Der Schlüssel vor dem ersten '=' (gehärtete keyOf).
fn key_of(line: &str) -> Option<&str> {
    let equals = line.find('=')?;
    Some(line[..equals].trim())
}

/// Der Wert nach dem ersten '='; nur ein CR von CRLF wird entfernt, andere
/// Leerzeichen bleiben signifikant (gehärtete valueOf).
fn value_of(line: &str) -> Option<&str> {
    let equals = line.find('=')?;
    let value = &line[equals + 1..];
    Some(value.strip_suffix('\r').unwrap_or(value))
}

/// Setzt einen Schlüssel: erste Stelle ersetzen, Duplikate entfernen (keine
/// ältere Dublette darf beim nächsten Lesen gewinnen), sonst vor den leeren
/// Schlusszeilen einfügen (gehärtete setValue).
fn set_value(lines: &mut Vec<String>, key: &str, value: &str) {
    let mut found = false;
    let mut index = 0;
    while index < lines.len() {
        if key_of(&lines[index]) != Some(key) {
            index += 1;
            continue;
        }
        if found {
            lines.remove(index);
            continue;
        }
        lines[index] = format!("{key}={value}");
        found = true;
        index += 1;
    }
    if found {
        return;
    }
    let mut at = lines.len();
    while at > 0 && lines[at - 1].is_empty() {
        at -= 1;
    }
    lines.insert(at, format!("{key}={value}"));
}

fn remove_value(lines: &mut Vec<String>, key: &str) {
    let mut index = 0;
    while index < lines.len() {
        if key_of(&lines[index]) == Some(key) {
            lines.remove(index);
        } else {
            index += 1;
        }
    }
}

/// Liest die AdGuard-Schlüssel aus mica.conf. Die Werte werden nie geloggt.
/// Auffällige Dateirechte werden nur GEMELDET, nicht geändert (Laden bleibt
/// lesend; die gehärtete Vorlage würde hier chmod auf 0600 ausführen).
fn load_panel_config() -> Result<PanelConfig, String> {
    let path = config_path()?;
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(PanelConfig { credentials: None, address: None, permission_warning: None });
        }
        Err(error) => return Err(format!("{} konnte nicht gelesen werden: {error}", path.display())),
    };
    let mut user = String::new();
    let mut password = String::new();
    let mut address = None;
    let mut credentials_found = false;
    for line in text.lines() {
        match key_of(line) {
            Some(CONFIG_USER_KEY) => {
                user = value_of(line).unwrap_or("").trim().to_owned();
                credentials_found = true;
            }
            Some(CONFIG_PASSWORD_KEY) => {
                password = value_of(line).unwrap_or("").to_owned();
                credentials_found = true;
            }
            Some(CONFIG_ADDRESS_KEY) => {
                let value = value_of(line).unwrap_or("").trim();
                if !value.is_empty() {
                    address = Some(value.to_owned());
                }
            }
            _ => {}
        }
    }
    let mut permission_warning = None;
    if credentials_found {
        if let Ok(meta) = fs::metadata(&path) {
            if meta.mode() & 0o777 != 0o600 {
                permission_warning =
                    Some(format!("{} enthält Zugangsdaten, ist aber nicht auf 0600 gesetzt", path.display()));
            }
        }
    }
    if let Some(warning) = &permission_warning {
        log::warn!("{warning}");
    }
    Ok(PanelConfig {
        credentials: if credentials_found { Some(Credentials { user, password }) } else { None },
        address,
        permission_warning,
    })
}

/// Schreibender Zugriff auf mica.conf: atomar über eine temporäre Datei mit
/// 0600 ersetzen. Ein Lesefehler wird nie zu einer leeren Datei, die dann
/// überschrieben wird (gehärtete updateConfig).
fn update_config(edit: impl FnOnce(&mut Vec<String>)) -> Result<(), String> {
    let path = config_path()?;
    let old = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("{} konnte nicht gelesen werden: {error}", path.display())),
    };
    let mut lines: Vec<String> = old.split('\n').map(str::to_owned).collect();
    edit(&mut lines);
    let data = lines.join("\n");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("{} konnte nicht angelegt werden: {error}", parent.display()))?;
    }
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    let result = (|| -> Result<(), String> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true).mode(0o600);
        let mut file = options
            .open(&temp)
            .map_err(|error| format!("{} konnte nicht privat geschrieben werden: {error}", temp.display()))?;
        file.write_all(data.as_bytes())
            .map_err(|error| format!("{} konnte nicht geschrieben werden: {error}", temp.display()))?;
        file.sync_all()
            .map_err(|error| format!("{} konnte nicht synchronisiert werden: {error}", temp.display()))?;
        fs::set_permissions(&temp, fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("Rechte für {} konnten nicht gesetzt werden: {error}", temp.display()))?;
        fs::rename(&temp, &path)
            .map_err(|error| format!("{} konnte nicht ersetzt werden: {error}", path.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

// ----- Panel-Adresse und Loopback-Regeln (gehärtete normalizeAddress) -----

#[derive(Clone, Debug, PartialEq, Eq)]
struct PanelAddress {
    host: String,
    port: u16,
    /// Normalisierte Basis ohne abschließenden Schrägstrich.
    base: String,
}

fn is_loopback_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") || host == "::1" {
        return true;
    }
    let octets: Vec<&str> = host.split('.').collect();
    if octets.len() == 4 {
        let numbers: Option<Vec<u8>> = octets.iter().map(|octet| octet.parse::<u8>().ok()).collect();
        if let Some(numbers) = numbers {
            return numbers[0] == 127;
        }
    }
    false
}

/// Strenge Adressprüfung: http/https, Host ohne Zugangsdaten, ohne Query,
/// Fragment oder Pfad; HTTP nur auf Loopback. HTTPS ist als Adresse gültig,
/// der Transport meldet die fehlende TLS-Unterstützung später explizit.
fn normalize_address(candidate: &str) -> Result<PanelAddress, String> {
    let input = candidate.trim();
    if input.contains('\n') || input.contains('\r') {
        return Err("Die Panel-Adresse muss eine einzelne Zeile sein".into());
    }
    let (scheme, rest) = input
        .split_once("://")
        .ok_or("Der Panel-Adresse fehlt das Schema (http:// oder https://)")?;
    let scheme = scheme.to_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(format!("Nur http:// und https:// sind erlaubt, nicht \"{scheme}\""));
    }
    let authority_end = rest.find(|c| c == '/' || c == '?' || c == '#').unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let tail = &rest[authority_end..];
    if authority.is_empty() {
        return Err("Der Panel-Adresse fehlt der Host".into());
    }
    if authority.contains('@') {
        return Err("Zugangsdaten gehören nicht in die Adresse".into());
    }
    if tail.contains('?') || tail.contains('#') {
        return Err("Die Panel-Adresse darf keine Query und kein Fragment enthalten".into());
    }
    if !tail.is_empty() && tail != "/" {
        return Err("Die Panel-Adresse darf keinen Pfad enthalten".into());
    }
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let end = bracketed.find(']').ok_or("Die IPv6-Adresse ist nicht korrekt eingeklammert")?;
        let host = &bracketed[..end];
        let after = &bracketed[end + 1..];
        let port = if after.is_empty() {
            None
        } else {
            Some(
                after
                    .strip_prefix(':')
                    .ok_or("Ungültige Angabe nach der IPv6-Adresse")?
                    .parse::<u16>()
                    .map_err(|_| "Der Port ist ungültig")?,
            )
        };
        (host.to_owned(), port)
    } else if authority.matches(':').count() > 1 {
        return Err("IPv6-Adressen müssen in eckigen Klammern stehen".into());
    } else if let Some((host, port)) = authority.split_once(':') {
        (host.to_owned(), Some(port.parse::<u16>().map_err(|_| "Der Port ist ungültig")?))
    } else {
        (authority.to_owned(), None)
    };
    if host.is_empty() {
        return Err("Der Panel-Adresse fehlt der Host".into());
    }
    let default_port = if scheme == "https" { 443 } else { 80 };
    let port = port.unwrap_or(default_port);
    if port == 0 {
        return Err("Der Port ist ungültig".into());
    }
    if scheme == "http" && !is_loopback_host(&host) {
        return Err("HTTP ist nur auf diesem Computer erlaubt; für ein entferntes Panel HTTPS verwenden".into());
    }
    let base = if port == default_port {
        format!("{scheme}://{host}")
    } else if host.contains(':') {
        format!("{scheme}://[{host}]:{port}")
    } else {
        format!("{scheme}://{host}:{port}")
    };
    Ok(PanelAddress { host, port, base })
}

/// Die konstante Standardadresse, ohne panic im Fehlerfall.
fn default_address() -> PanelAddress {
    normalize_address(ADGUARD_DEFAULT_ADDRESS).unwrap_or(PanelAddress {
        host: "127.0.0.1".into(),
        port: 3000,
        base: ADGUARD_DEFAULT_ADDRESS.into(),
    })
}

// ----- Minimaler HTTP/1.1-Client nur für Loopback -----
//
// Bewusst ohne curl: Zugangsdaten stehen nur im Speicher (Header), nie in
// argv und nie in Logs. Timeouts auf Connect, Lesen und Schreiben plus eine
// Gesamtfrist; Weiterleitungen werden abgelehnt (Zugangsdaten dürfen nicht an
// einen anderen Host gehen); HTTPS gibt es in std nicht und wird als Fehler
// gemeldet.

struct HttpResponse {
    status: u16,
    body: Vec<u8>,
}

fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|window| window == needle)
}

/// Statuszeile und Header des Antwortkopfs (Namen kleingeschrieben).
fn parse_response_head(head: &str) -> Option<(u16, Vec<(String, String)>)> {
    let mut lines = head.split("\r\n");
    let status_line = lines.next()?;
    if !status_line.starts_with("HTTP/") {
        return None;
    }
    let status = status_line.split_whitespace().nth(1)?.parse::<u16>().ok()?;
    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let (name, value) = line.split_once(':')?;
        headers.push((name.trim().to_lowercase(), value.trim().to_owned()));
    }
    Some((status, headers))
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
}

/// Chunked Transfer-Encoding dekodieren (Chunk-Erweiterungen nach ';' werden
/// ignoriert, Trailer nach dem 0-Chunk ebenfalls).
fn decode_chunked(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    let mut rest = data;
    loop {
        let line_end = rest
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or("Chunked-Antwort ist unvollständig")?;
        let size_text = String::from_utf8_lossy(&rest[..line_end]);
        let size_text = size_text.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16).map_err(|_| "Ungültige Chunk-Größe")?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            break;
        }
        if rest.len() < size + 2 {
            return Err("Chunked-Antwort ist unvollständig".into());
        }
        body.extend_from_slice(&rest[..size]);
        if &rest[size..size + 2] != b"\r\n" {
            return Err("Chunked-Antwort ist fehlerhaft".into());
        }
        rest = &rest[size + 2..];
    }
    Ok(body)
}

fn host_header(address: &PanelAddress) -> String {
    let default_port = if address.base.starts_with("https://") { 443 } else { 80 };
    if address.port == default_port {
        address.host.clone()
    } else if address.host.contains(':') {
        format!("[{}]:{}", address.host, address.port)
    } else {
        format!("{}:{}", address.host, address.port)
    }
}

fn http_request(
    address: &PanelAddress,
    method: &str,
    path: &str,
    credentials: Option<(&str, &str)>,
    body: Option<&str>,
    timeout: Duration,
) -> Result<HttpResponse, String> {
    if address.base.starts_with("https://") {
        return Err("HTTPS wird von dieser App nicht unterstützt (std hat kein TLS); nur HTTP auf Loopback".into());
    }
    if !is_loopback_host(&address.host) {
        return Err("HTTP ist nur auf Loopback erlaubt".into());
    }
    let deadline = Instant::now() + timeout;
    let mut last_error = String::new();
    let mut stream = None;
    let addrs = (address.host.as_str(), address.port)
        .to_socket_addrs()
        .map_err(|error| format!("Host {} konnte nicht aufgelöst werden: {error}", address.host))?;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, Duration::from_secs(5).min(timeout)) {
            Ok(connection) => {
                stream = Some(connection);
                break;
            }
            Err(error) => last_error = format!("{addr}: {error}"),
        }
    }
    let mut stream = stream.ok_or_else(|| format!("Verbindung zu {} scheiterte: {last_error}", address.base))?;
    let remaining = deadline.saturating_duration_since(Instant::now());
    let _ = stream.set_read_timeout(Some(remaining.max(Duration::from_millis(1))));
    let _ = stream.set_write_timeout(Some(remaining.max(Duration::from_millis(1))));

    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nConnection: close\r\n",
        host_header(address)
    );
    if let Some(body) = body {
        request.push_str("Content-Type: application/json\r\n");
        request.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    if let Some((user, password)) = credentials {
        if !user.is_empty() || !password.is_empty() {
            // Nur im Speicher; erscheint nie in argv, Logs oder Fehlern.
            request.push_str(&format!(
                "Authorization: Basic {}\r\n",
                base64_encode(format!("{user}:{password}").as_bytes())
            ));
        }
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .and_then(|_| match body {
            Some(body) => stream.write_all(body.as_bytes()),
            None => Ok(()),
        })
        .map_err(|error| format!("Anfrage konnte nicht gesendet werden: {error}"))?;

    // Antwortkopf lesen.
    let mut raw: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        if let Some(position) = find_subslice(&raw, b"\r\n\r\n") {
            break position;
        }
        if raw.len() > HTTP_HEAD_CAP {
            return Err("Der Antwortkopf ist zu groß".into());
        }
        if Instant::now() >= deadline {
            return Err("Die AdGuard-Home-Anfrage überschritt das Zeitlimit".into());
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        let _ = stream.set_read_timeout(Some(remaining.max(Duration::from_millis(1))));
        match stream.read(&mut chunk) {
            Ok(0) => return Err("Die Verbindung wurde vor dem Antwortkopf geschlossen".into()),
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock || error.kind() == io::ErrorKind::TimedOut => {
                return Err("Die AdGuard-Home-Anfrage überschritt das Zeitlimit".into());
            }
            Err(error) => return Err(format!("Antwort konnte nicht gelesen werden: {error}")),
        }
    };
    let head = String::from_utf8_lossy(&raw[..head_end]).into_owned();
    let (status, headers) = parse_response_head(&head).ok_or("Der Antwortkopf ist ungültig")?;
    if (300..400).contains(&status) {
        return Err(format!("Weiterleitung (HTTP {status}) wurde abgelehnt"));
    }

    // Body: mit Content-Length genau so viel, sonst (chunked oder ohne Länge)
    // bis zum Verbindungsende — wir senden "Connection: close".
    let mut body_bytes: Vec<u8> = raw[head_end + 4..].to_vec();
    let is_chunked = header_value(&headers, "transfer-encoding")
        .map(|value| value.eq_ignore_ascii_case("chunked"))
        .unwrap_or(false);
    let content_length = header_value(&headers, "content-length").and_then(|value| value.parse::<usize>().ok());
    loop {
        if let Some(length) = content_length {
            if !is_chunked && body_bytes.len() >= length {
                break;
            }
        }
        if body_bytes.len() > HTTP_BODY_CAP {
            return Err("Die Antwort ist zu groß".into());
        }
        if Instant::now() >= deadline {
            return Err("Die AdGuard-Home-Anfrage überschritt das Zeitlimit".into());
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        let _ = stream.set_read_timeout(Some(remaining.max(Duration::from_millis(1))));
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => body_bytes.extend_from_slice(&chunk[..n]),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock || error.kind() == io::ErrorKind::TimedOut => {
                return Err("Die AdGuard-Home-Anfrage überschritt das Zeitlimit".into());
            }
            Err(error) => return Err(format!("Antwort konnte nicht gelesen werden: {error}")),
        }
    }
    let body = if is_chunked {
        decode_chunked(&body_bytes)?
    } else if let Some(length) = content_length {
        if body_bytes.len() < length {
            return Err("Die Antwort ist kürzer als Content-Length".into());
        }
        body_bytes.truncate(length);
        body_bytes
    } else {
        body_bytes
    };
    Ok(HttpResponse { status, body })
}

fn panel_get(
    address: &PanelAddress,
    credentials: &Credentials,
    path: &str,
    timeout: Duration,
) -> Result<HttpResponse, String> {
    http_request(address, "GET", path, Some((&credentials.user, &credentials.password)), None, timeout)
}

fn panel_post(
    address: &PanelAddress,
    credentials: &Credentials,
    path: &str,
    body: Value,
    timeout: Duration,
) -> Result<HttpResponse, String> {
    let text = serde_json::to_string(&body).map_err(|error| format!("JSON konnte nicht erzeugt werden: {error}"))?;
    http_request(address, "POST", path, Some((&credentials.user, &credentials.password)), Some(&text), timeout)
}

/// 2xx mit JSON-Body; ein Wurzel-Array wird wie in der gehärteten Vorlage als
/// {"filters": [...]} verpackt. 401/403 sind ein Anmeldefehler.
fn expect_json(response: HttpResponse) -> Result<Value, String> {
    if response.status == 401 || response.status == 403 {
        return Err(format!(
            "AdGuard Home hat Benutzer oder Passwort abgelehnt (HTTP {})",
            response.status
        ));
    }
    if !(200..300).contains(&response.status) {
        return Err(format!("AdGuard Home antwortete mit HTTP {}", response.status));
    }
    let value: Value = serde_json::from_slice(&response.body)
        .map_err(|error| format!("AdGuard Home lieferte ungültiges JSON: {error}"))?;
    Ok(if value.is_array() { json!({ "filters": value }) } else { value })
}

/// Bei einem mutierenden POST ist 2xx die Annahme; ein leerer Body ist gültig
/// (der folgende GET verifiziert den Zustand).
fn expect_accepted(response: HttpResponse) -> Result<(), String> {
    if response.status == 401 || response.status == 403 {
        return Err(format!(
            "AdGuard Home hat Benutzer oder Passwort abgelehnt (HTTP {})",
            response.status
        ));
    }
    if (200..300).contains(&response.status) {
        Ok(())
    } else {
        Err(format!("AdGuard Home antwortete mit HTTP {}", response.status))
    }
}

// ----- Panel-JSON-Leser (gehärtete readStatus/readStats/readDns/readFilters) -----

fn parse_status(json: &Value) -> Option<(bool, String)> {
    let protection = json.get("protection_enabled")?.as_bool()?;
    let version = json.get("version").and_then(Value::as_str).unwrap_or("").to_owned();
    Some((protection, version))
}

fn parse_stats(json: &Value) -> Option<(u64, u64)> {
    let queries = json.get("num_dns_queries")?.as_u64()?;
    let blocked = json.get("num_blocked_filtering")?.as_u64()?;
    Some((queries, blocked))
}

fn parse_dns(json: &Value) -> Option<Vec<String>> {
    let list = json.get("upstream_dns")?.as_array()?;
    list.iter().map(|entry| entry.as_str().map(str::to_owned)).collect()
}

fn parse_filters(json: &Value) -> Option<Vec<AdGuardFilter>> {
    let list = json.get("filters")?.as_array()?;
    let mut filters = Vec::new();
    for entry in list {
        filters.push(AdGuardFilter {
            id: entry.get("id")?.as_i64()?,
            name: entry.get("name")?.as_str()?.to_owned(),
            enabled: entry.get("enabled")?.as_bool()?,
            rules: entry.get("rules_count")?.as_i64()?,
            url: entry.get("url")?.as_str()?.to_owned(),
        });
    }
    Some(filters)
}

impl AdGuardState {
    /// Rein lesend: Unit-Dateien, `systemctl is-active/is-enabled` und — nur
    /// wenn Zugangsdaten in mica.conf stehen und der Dienst läuft — vier
    /// HTTP-GETs auf das Loopback-Panel (je 5 s Timeout). Blockiert kurz und
    /// gehört in einen Worker-Thread.
    pub fn load() -> Self {
        let mut state = Self::default();
        let (credentials, configured_address, permission_warning) = match load_panel_config() {
            Ok(config) => (config.credentials, config.address, config.permission_warning),
            Err(error) => {
                state.errors.push(error);
                (None, None, None)
            }
        };
        if let Some(warning) = permission_warning {
            state.errors.push(warning);
        }

        // /opt/AdGuardHome ist oft root-only: PermissionDenied zählt hier als
        // vorhanden (loose_exists), sonst wäre ein laufendes Panel "nicht
        // installiert".
        let binary_present = loose_exists(Path::new(ADGUARD_BINARY));
        let unit_present = ADGUARD_UNIT_PATHS.iter().any(|path| loose_exists(Path::new(path)));
        let local_service = binary_present && unit_present;

        let mut address_valid = true;
        let address = match &configured_address {
            Some(configured) => match normalize_address(configured) {
                Ok(parsed) => parsed,
                Err(error) => {
                    address_valid = false;
                    state.errors.push(error.clone());
                    state.status_error = error;
                    default_address()
                }
            },
            None => default_address(),
        };
        state.address = address.base.clone();
        state.address_valid = address_valid;
        state.available = local_service || (configured_address.is_some() && address_valid);
        let loopback_http =
            address_valid && !address.base.starts_with("https://") && is_loopback_host(&address.host);
        state.service_managed = local_service && loopback_http;

        if !state.available {
            state.signed_in = false;
            return state;
        }

        if !state.service_managed {
            // Entferntes/eigenständiges Panel: kein lokales Unit zu befragen.
            state.running = true;
            state.running_known = true;
        } else {
            // Unbekannt ist nicht false: aus einem fehlgeschlagenen Query wird
            // keine Aktion abgeleitet.
            match systemctl_query("is-active", ADGUARD_UNIT) {
                Ok(text) => match parse_adguard_active(&text) {
                    Some(active) => {
                        state.running_known = true;
                        state.running = active;
                    }
                    None => state.status_error = format!("Unbekannter AdGuard-Home-Zustand: {text}"),
                },
                Err(error) => state.status_error = error,
            }
            match systemctl_query("is-enabled", ADGUARD_UNIT) {
                Ok(text) => match parse_is_enabled(&text) {
                    Some(enabled) => {
                        state.enabled_known = true;
                        state.enabled = enabled;
                    }
                    None => {
                        if state.status_error.is_empty() {
                            state.status_error = format!("Unbekannter AdGuard-Home-Bootzustand: {text}");
                        }
                    }
                },
                Err(error) => {
                    if state.status_error.is_empty() {
                        state.status_error = error;
                    }
                }
            }
        }

        // Panel nur befragen, wenn es läuft (oder nicht lokal verwaltet wird)
        // und Zugangsdaten vorliegen.
        let panel_reachable = state.running || !state.service_managed;
        let Some(credentials) = credentials else {
            return state;
        };
        if credentials.user.is_empty() || !panel_reachable || !address_valid {
            return state;
        }
        if address.base.starts_with("https://") {
            state.status_error = "HTTPS-Panels werden nicht unterstützt (std hat kein TLS)".into();
            return state;
        }
        let timeout = Duration::from_secs(5);
        match panel_get(&address, &credentials, "/control/status", timeout) {
            Ok(response) => match expect_json(response) {
                Ok(json) => match parse_status(&json) {
                    Some((protection, version)) => {
                        state.signed_in = true;
                        state.protection = protection;
                        state.protection_known = true;
                        state.version = version;
                    }
                    None => state.status_error = "AdGuard Home lieferte einen ungültigen Status".into(),
                },
                Err(error) => state.status_error = error,
            },
            Err(error) => state.status_error = error,
        }
        if !state.signed_in {
            return state;
        }
        // Die übrigen Werte sind ergänzend; ihr Fehler ersetzt nicht den Status.
        match panel_get(&address, &credentials, "/control/dns_info", timeout).and_then(expect_json) {
            Ok(json) => match parse_dns(&json) {
                Some(upstreams) => {
                    state.primary_dns = upstreams.first().cloned().unwrap_or_default();
                    state.secondary_dns = upstreams.get(1).cloned().unwrap_or_default();
                    state.additional_dns = upstreams.len().saturating_sub(2);
                    state.dns_known = true;
                }
                None => state.errors.push("AdGuard Home lieferte eine ungültige DNS-Antwort".into()),
            },
            Err(error) => state.errors.push(error),
        }
        match panel_get(&address, &credentials, "/control/stats", timeout).and_then(expect_json) {
            Ok(json) => match parse_stats(&json) {
                Some((queries, blocked)) => {
                    state.queries = queries;
                    state.blocked = blocked;
                    state.stats_known = true;
                }
                None => state.errors.push("AdGuard Home lieferte eine ungültige Statistik-Antwort".into()),
            },
            Err(error) => state.errors.push(error),
        }
        match panel_get(&address, &credentials, "/control/filtering/status", timeout).and_then(expect_json) {
            Ok(json) => match parse_filters(&json) {
                Some(filters) => {
                    state.filters = filters;
                    state.filters_known = true;
                }
                None => state.errors.push("AdGuard Home lieferte eine ungültige Filter-Antwort".into()),
            },
            Err(error) => state.errors.push(error),
        }
        state
    }

    /// Gehärtete healthKnown: alles bekannt und gesund.
    pub fn healthy(&self) -> bool {
        if !self.available || !self.address_valid || !self.signed_in || !self.protection_known {
            return false;
        }
        !self.service_managed || (self.running_known && self.running)
    }
}

// ---------------------------------------------------------------------------
// Übersicht für die PrivacyPage (Kacheltexte wie in der alten QML-Seite)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct PrivacyState {
    pub firewall: FirewallState,
    pub antivirus: AntivirusState,
    pub adguard: AdGuardState,
}

impl PrivacyState {
    /// Alle drei Bereiche lesen; blockiert kurz (Prozesse + Loopback-HTTP)
    /// und gehört in einen Worker-Thread.
    pub fn load() -> Self {
        Self {
            firewall: FirewallState::load(),
            antivirus: AntivirusState::load(),
            adguard: AdGuardState::load(),
        }
    }

    /// (ok, Beschreibung) für die Kachel "Viren- und Bedrohungsschutz".
    pub fn virus_tile(&self) -> (bool, String) {
        let antivirus = &self.antivirus;
        if !antivirus.available {
            (false, "ClamAV ist nicht installiert.".into())
        } else if !antivirus.realtime_known {
            (false, "Der Echtzeitschutz-Status ist unbekannt.".into())
        } else if !antivirus.realtime {
            (false, "Der Echtzeitschutz ist aus.".into())
        } else if !antivirus.definitions_known {
            (false, "Die Virendefinitionen sind unbekannt.".into())
        } else if antivirus.definitions_old {
            (false, "Die Virendefinitionen sind alt.".into())
        } else {
            (true, "Keine Aktion erforderlich.".into())
        }
    }

    /// (ok, Beschreibung) für die Kachel "Firewall und Netzwerkschutz".
    pub fn firewall_tile(&self) -> (bool, String) {
        if !self.firewall.available {
            (false, "UFW ist nicht installiert.".into())
        } else if self.firewall.enabled {
            (true, "Keine Aktion erforderlich.".into())
        } else {
            (false, "Die Firewall ist aus.".into())
        }
    }

    /// (ok, Beschreibung) für die Kachel "AdGuard Home".
    pub fn adguard_tile(&self) -> (bool, String) {
        let adguard = &self.adguard;
        if !adguard.available {
            (false, "AdGuard Home ist nicht installiert.".into())
        } else if !adguard.running_known {
            (false, "Der AdGuard-Home-Status ist unbekannt.".into())
        } else if !adguard.running {
            (false, "AdGuard Home ist angehalten.".into())
        } else if !adguard.protection_known {
            (false, "Der Filterstatus ist unbekannt (Anmeldung am Panel nötig?).".into())
        } else if !adguard.protection {
            (false, "Der Werbefilter ist pausiert.".into())
        } else {
            (true, "Keine Aktion erforderlich.".into())
        }
    }
}

// ---------------------------------------------------------------------------
// Privilegierte Aktionen (sudo -n). Code, der erst beim Aufruf schreibt;
// während der Entwicklung wurde keiner davon ausgeführt.
// ---------------------------------------------------------------------------

/// Führt `sudo -n <programm> <args...>` aus. Zuerst der Probe `sudo -n true`:
/// fragt sudo nach einem Passwort, gibt es einen klaren Fehler statt zu
/// hängen. Ein pkexec-Fallback ist nicht implementiert.
fn privileged_run(program: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
    let program_path = trusted_executable(program)
        .ok_or_else(|| format!("Kein vertrauenswürdiges, root-eigenes Programm für \"{program}\" gefunden"))?;
    let sudo = trusted_executable("sudo").ok_or("sudo wurde nicht gefunden")?;
    let probe = capture_timeout(&sudo, &["-n", "true"], Duration::from_secs(5))?;
    if probe.code != 0 {
        return Err(
            "Passwordloses sudo (sudo -n) ist nicht verfügbar; ein pkexec-Fallback ist in dieser App noch nicht implementiert"
                .into(),
        );
    }
    let program_text = program_path.to_str().ok_or("Programmpfad ist kein gültiges UTF-8")?;
    let mut full_args: Vec<&str> = vec!["-n", program_text];
    full_args.extend_from_slice(args);
    let out = capture_timeout(&sudo, &full_args, timeout)?;
    let combined = format!("{}\n{}", out.stdout, out.stderr);
    if out.code == 0 {
        Ok(short_output(&combined))
    } else {
        Err(format!(
            "sudo -n {program} {} schlug fehl (Exit {}): {}",
            args.join(" "),
            out.code,
            short_output(&combined)
        ))
    }
}

/// UFW ein-/ausschalten (alte setEnabled: --force, damit keine Rückfrage im
/// Terminal erscheint). Danach wird der Zustand aus ufw.conf verifiziert.
pub fn firewall_set_enabled(on: bool) -> Result<String, String> {
    if trusted_executable("ufw").is_none() {
        return Err("UFW ist nicht installiert".into());
    }
    let args: &[&str] = if on { &["--force", "enable"] } else { &["disable"] };
    privileged_run("ufw", args, Duration::from_secs(30))?;
    let state = FirewallState::load();
    if state.enabled == on {
        Ok(if on { "Die Firewall ist an".into() } else { "Die Firewall ist aus".into() })
    } else {
        Err("Die Firewall hat den Schaltzustand nicht übernommen".into())
    }
}

fn validate_port(port: &str) -> Result<String, String> {
    let cleaned = port.trim();
    if cleaned.is_empty() {
        return Err("Ein Port muss angegeben werden".into());
    }
    if cleaned.chars().all(|c| c.is_ascii_digit()) {
        let number = cleaned.parse::<u32>().map_err(|_| "Der Port ist ungültig")?;
        if (1..=65535).contains(&number) {
            return Ok(cleaned.to_owned());
        }
        return Err("Der Port muss zwischen 1 und 65535 liegen".into());
    }
    // Dienstname wie in /etc/services (z. B. "ssh").
    let valid_name = cleaned.len() <= 32
        && cleaned.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && cleaned.chars().next().map(|c| c.is_ascii_alphabetic()).unwrap_or(false);
    if valid_name {
        return Ok(cleaned.to_owned());
    }
    Err("Der Port ist ungültig (Zahl 1-65535 oder Dienstname)".into())
}

fn validate_proto(proto: &str) -> Result<String, String> {
    match proto.trim().to_lowercase().as_str() {
        "tcp" => Ok("tcp".into()),
        "udp" => Ok("udp".into()),
        _ => Err("Das Protokoll muss tcp oder udp sein".into()),
    }
}

/// "ufw allow 53/tcp" bzw. "ufw delete allow 53/tcp" (alte changeRule).
/// Bei numerischen Ports wird die Regel in user.rules/user6.rules verifiziert;
/// bei Dienstnamen löst UFW den Port selbst auf, dann gilt der Exit-Code.
fn firewall_change_rule(port: &str, proto: &str, allow: bool, remove: bool) -> Result<String, String> {
    if trusted_executable("ufw").is_none() {
        return Err("UFW ist nicht installiert".into());
    }
    let port = validate_port(port)?;
    let proto = validate_proto(proto)?;
    let verdict = if allow { "allow" } else { "deny" };
    let spec = format!("{port}/{proto}");
    let args: Vec<&str> = if remove { vec!["delete", verdict, &spec] } else { vec![verdict, &spec] };
    privileged_run("ufw", &args, Duration::from_secs(30))?;
    if port.chars().all(|c| c.is_ascii_digit()) {
        let state = FirewallState::load();
        let present = state.rules.iter().any(|rule| rule.port == port && rule.proto == proto && rule.action == verdict);
        if present == remove {
            return Err(if remove {
                "Die Regel wurde nicht entfernt".into()
            } else {
                "Die Regel wurde nicht übernommen".into()
            });
        }
    }
    Ok(if remove { "Die Regel wurde entfernt".into() } else { "Die Regel wurde hinzugefügt".into() })
}

pub fn firewall_add_rule(port: &str, proto: &str, allow: bool) -> Result<String, String> {
    firewall_change_rule(port, proto, allow, false)
}

pub fn firewall_remove_rule(port: &str, proto: &str, allow: bool) -> Result<String, String> {
    firewall_change_rule(port, proto, allow, true)
}

/// On-Access-Schutz umschalten (gehärtete setRealtime): Anschalten mit
/// enable --now für daemon UND clamonacc; Ausschalten deaktiviert nur
/// clamonacc — der gemeinsame clamd-Daemon wird nie mitgestoppt.
pub fn antivirus_set_realtime(on: bool) -> Result<String, String> {
    if trusted_executable("clamscan").is_none() {
        return Err("ClamAV ist nicht installiert".into());
    }
    let args: &[&str] = if on {
        &["enable", "--now", "clamav-daemon", "clamav-clamonacc"]
    } else {
        &["disable", "--now", "clamav-clamonacc"]
    };
    privileged_run("systemctl", args, Duration::from_secs(30))?;
    let state = AntivirusState::load();
    if state.realtime_known && state.realtime == on {
        Ok(if on { "Der Echtzeitschutz ist an".into() } else { "Der Echtzeitschutz ist aus".into() })
    } else {
        Err("Der Schutzdienst hat den Schaltzustand nicht übernommen".into())
    }
}

/// Definitions-Update anfordern (gehärtete updateDefinitions): SIGUSR1 weckt
/// den vorhandenen freshclam-Daemon; ein zweiter freshclam-Prozess würde um
/// dessen Datenbank-Locks konkurrieren. Die Anfrage wird nicht als
/// abgeschlossener Update gemeldet.
pub fn antivirus_update_definitions() -> Result<String, String> {
    if trusted_executable("clamscan").is_none() {
        return Err("ClamAV ist nicht installiert".into());
    }
    privileged_run(
        "systemctl",
        &["kill", "--kill-whom=main", "--signal=SIGUSR1", "clamav-freshclam"],
        Duration::from_secs(15),
    )?;
    Ok("Update-Prüfung angefordert; freshclam arbeitet im Hintergrund weiter".into())
}

fn adguard_require_local_service() -> Result<(), String> {
    let binary_present = loose_exists(Path::new(ADGUARD_BINARY));
    let unit_present = ADGUARD_UNIT_PATHS.iter().any(|path| loose_exists(Path::new(path)));
    if binary_present && unit_present {
        Ok(())
    } else {
        Err("Dieses AdGuard-Home-Panel verwaltet nicht den lokalen Dienst".into())
    }
}

/// AdGuard Home starten/stoppen (systemctl, danach verifiziert).
pub fn adguard_set_running(on: bool) -> Result<String, String> {
    adguard_require_local_service()?;
    let action = if on { "start" } else { "stop" };
    privileged_run("systemctl", &[action, ADGUARD_UNIT], Duration::from_secs(30))?;
    let text = systemctl_query("is-active", ADGUARD_UNIT)?;
    if parse_adguard_active(&text) == Some(on) {
        Ok(if on { "AdGuard Home läuft".into() } else { "AdGuard Home ist angehalten".into() })
    } else {
        Err("AdGuard Home hat den Schaltzustand nicht übernommen".into())
    }
}

/// Autostart von AdGuard Home umschalten (danach verifiziert).
pub fn adguard_set_enabled(on: bool) -> Result<String, String> {
    adguard_require_local_service()?;
    let action = if on { "enable" } else { "disable" };
    privileged_run("systemctl", &[action, ADGUARD_UNIT], Duration::from_secs(30))?;
    let text = systemctl_query("is-enabled", ADGUARD_UNIT)?;
    if parse_is_enabled(&text) == Some(on) {
        Ok(if on {
            "AdGuard Home startet mit dem System".into()
        } else {
            "AdGuard Home startet nicht mit dem System".into()
        })
    } else {
        Err("AdGuard Home hat den Schaltzustand nicht übernommen".into())
    }
}

// ---------------------------------------------------------------------------
// AdGuard-Panel-Aktionen (Loopback-HTTP mit den gespeicherten Zugangsdaten).
// Auch diese sind nur Code und wurden während der Entwicklung nicht ausgeführt.
// ---------------------------------------------------------------------------

fn require_panel() -> Result<(PanelAddress, Credentials), String> {
    let config = load_panel_config()?;
    let credentials = config
        .credentials
        .ok_or("Es sind keine AdGuard-Zugangsdaten gespeichert; bitte zuerst anmelden")?;
    if credentials.user.is_empty() {
        return Err("Es sind keine AdGuard-Zugangsdaten gespeichert; bitte zuerst anmelden".into());
    }
    let address = match &config.address {
        Some(configured) => normalize_address(configured)?,
        None => default_address(),
    };
    if address.base.starts_with("https://") {
        return Err("HTTPS-Panels werden nicht unterstützt (std hat kein TLS); nur HTTP auf Loopback".into());
    }
    Ok((address, credentials))
}

/// AdGuards Schutzschalter (POST /control/status, danach per GET verifiziert —
/// der neue Zustand wird nie aus dem POST abgeleitet).
pub fn adguard_set_protection(on: bool) -> Result<String, String> {
    let (address, credentials) = require_panel()?;
    let timeout = Duration::from_secs(15);
    let response = panel_post(&address, &credentials, "/control/status", json!({ "protection_enabled": on }), timeout)?;
    expect_accepted(response)?;
    let verify = panel_get(&address, &credentials, "/control/status", timeout).and_then(expect_json)?;
    let (protection, _) = parse_status(&verify).ok_or("AdGuard Home lieferte einen ungültigen Status")?;
    if protection == on {
        Ok(if on { "Der Filter ist an".into() } else { "Der Filter ist aus".into() })
    } else {
        Err("AdGuard Home hat die Änderung nicht übernommen".into())
    }
}

/// Eine Filterliste ein-/ausschalten (POST /control/filtering/set_url mit
/// Adresse und Name der Liste, wie in der alten und gehärteten Vorlage).
pub fn adguard_set_filter_enabled(id: i64, on: bool) -> Result<String, String> {
    let (address, credentials) = require_panel()?;
    let timeout = Duration::from_secs(15);
    let current = panel_get(&address, &credentials, "/control/filtering/status", timeout).and_then(expect_json)?;
    let filters = parse_filters(&current).ok_or("AdGuard Home lieferte eine ungültige Filterantwort")?;
    let filter = filters
        .iter()
        .find(|filter| filter.id == id)
        .ok_or("Die Filterliste wurde nicht gefunden; bitte aktualisieren")?;
    if filter.url.is_empty() {
        return Err("Die Filterliste hat keine Adresse".into());
    }
    let body = json!({
        "url": filter.url.clone(),
        "data": { "enabled": on, "name": filter.name.clone(), "url": filter.url.clone() },
    });
    let response = panel_post(&address, &credentials, "/control/filtering/set_url", body, timeout)?;
    expect_accepted(response)?;
    Ok("Die Filterliste wurde geändert".into())
}

/// Filterlisten aktualisieren (POST /control/filtering/refresh) mit langem
/// Timeout, weil das Neuladen Minuten dauern kann.
pub fn adguard_update_filters() -> Result<String, String> {
    let (address, credentials) = require_panel()?;
    let response = panel_post(
        &address,
        &credentials,
        "/control/filtering/refresh",
        json!({ "whitelist": false }),
        Duration::from_secs(120),
    )?;
    expect_accepted(response)?;
    Ok("Die Aktualisierung der Filterlisten wurde angefordert".into())
}

/// Upstream-DNS setzen (POST /control/dns_config). Nur die ersten beiden
/// Upstreams werden bearbeitet; alle weiteren bleiben erhalten (gehärtete
/// setDns).
pub fn adguard_set_dns(primary: &str, secondary: &str) -> Result<String, String> {
    let (address, credentials) = require_panel()?;
    let primary = primary.trim();
    let secondary = secondary.trim();
    if primary.is_empty() {
        return Err("Ein DNS-Server muss angegeben werden".into());
    }
    let timeout = Duration::from_secs(15);
    let current = panel_get(&address, &credentials, "/control/dns_info", timeout).and_then(expect_json)?;
    let mut upstreams = parse_dns(&current).ok_or("AdGuard Home lieferte eine ungültige DNS-Antwort")?;
    if upstreams.is_empty() {
        upstreams.push(primary.to_owned());
    } else {
        upstreams[0] = primary.to_owned();
    }
    if upstreams.len() == 1 {
        if !secondary.is_empty() {
            upstreams.push(secondary.to_owned());
        }
    } else if secondary.is_empty() {
        upstreams.remove(1); // Einträge dahinter rücken auf, keiner geht verloren
    } else {
        upstreams[1] = secondary.to_owned();
    }
    let response =
        panel_post(&address, &credentials, "/control/dns_config", json!({ "upstream_dns": upstreams }), timeout)?;
    expect_accepted(response)?;
    Ok("Die DNS-Server wurden gesetzt".into())
}

/// Anmelden: Die Kandidaten-Zugangsdaten werden genau einmal gegen
/// /control/status geprüft und ERST bei Erfolg atomar mit 0600 in mica.conf
/// gespeichert (gehärtete signIn). Das Passwort erscheint nie in Logs oder
/// Fehlermeldungen.
pub fn adguard_sign_in(user: &str, password: &str, address: &str) -> Result<String, String> {
    let user = user.trim();
    if user.is_empty() {
        return Err("Ein Benutzer muss angegeben werden".into());
    }
    if user.contains('\n') || user.contains('\r') || password.contains('\n') || password.contains('\r') {
        return Err("Benutzer und Passwort müssen einzeilig sein".into());
    }
    let address = normalize_address(address)?;
    if address.base.starts_with("https://") {
        return Err("HTTPS-Panels werden nicht unterstützt (std hat kein TLS); nur HTTP auf Loopback".into());
    }
    let candidate = Credentials { user: user.to_owned(), password: password.to_owned() };
    let response = panel_get(&address, &candidate, "/control/status", Duration::from_secs(15))?;
    let json = expect_json(response)?;
    if parse_status(&json).is_none() {
        return Err("AdGuard Home lieferte einen ungültigen Status".into());
    }
    update_config(|lines| {
        set_value(lines, CONFIG_USER_KEY, user);
        set_value(lines, CONFIG_PASSWORD_KEY, password);
        set_value(lines, CONFIG_ADDRESS_KEY, &address.base);
    })?;
    Ok("Bei AdGuard Home angemeldet".into())
}

/// Abmelden: Benutzer und Passwort werden aus mica.conf entfernt (die Adresse
/// bleibt wie in der gehärteten Vorlage erhalten).
pub fn adguard_sign_out() -> Result<String, String> {
    update_config(|lines| {
        remove_value(lines, CONFIG_USER_KEY);
        remove_value(lines, CONFIG_PASSWORD_KEY);
    })?;
    Ok("Die AdGuard-Zugangsdaten wurden vergessen".into())
}

// ---------------------------------------------------------------------------
// Tests: reine Parser und Formatierer, kein Systemzugriff
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ufw_config_values() {
        let conf = "# Kommentar\nENABLED=yes\nLOGLEVEL=low\n";
        assert_eq!(config_value(conf, "ENABLED"), Some("yes".to_owned()));
        assert_eq!(config_value(conf, "LOGLEVEL"), Some("low".to_owned()));
        assert_eq!(config_value(conf, "FEHLT"), None);
        let defaults = "DEFAULT_INPUT_POLICY=\"DROP\"\nDEFAULT_OUTPUT_POLICY=\"ACCEPT\"\n";
        assert_eq!(config_value(defaults, "DEFAULT_INPUT_POLICY"), Some("DROP".to_owned()));
        assert_eq!(config_value(defaults, "DEFAULT_OUTPUT_POLICY"), Some("ACCEPT".to_owned()));
    }

    #[test]
    fn policy_names_are_lowercase() {
        assert_eq!(policy_name("DROP"), "drop");
        assert_eq!(policy_name("Accept"), "accept");
        assert_eq!(policy_name("REJECT"), "reject");
    }

    #[test]
    fn parses_ufw_tuples() {
        let text = "*filter\n:ufw-user-input - [0:0]\n### RULES ###\n\
                    ### tuple ### allow tcp 22 0.0.0.0/0 any 0.0.0.0/0 in\n\
                    -A ufw-user-input -p tcp --dport 22 -j ACCEPT\n\
                    ### tuple ### deny udp 53 192.168.1.0/24 any 0.0.0.0/0 in\n\
                    ### END RULES ###\n";
        let rules = parse_user_rules(text, false);
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].action, "allow");
        assert_eq!(rules[0].proto, "tcp");
        assert_eq!(rules[0].port, "22");
        assert_eq!(rules[0].from, "0.0.0.0/0");
        assert_eq!(rules[0].direction, "in");
        assert!(!rules[0].ipv6);
        assert_eq!(rules[1].action, "deny");
        assert_eq!(rules[1].port, "53");
        // Zu kurze Tupel werden übersprungen.
        assert!(parse_user_rules("### tuple ### allow tcp\n", true).is_empty());
        assert!(parse_user_rules("### RULES ###\n", false).is_empty());
    }

    #[test]
    fn parses_clamscan_version() {
        assert_eq!(
            parse_definition_version("ClamAV 1.5.5/28226/Wed Dec 30 07:25:04 2026"),
            Some("28226".to_owned())
        );
        assert_eq!(
            parse_definition_version("  ClamAV 1.5.4/27655/Sat May 10 10:00:00 2025\n"),
            Some("27655".to_owned())
        );
        assert!(parse_definition_version("ClamAV 1.5.5/abc/Wed Dec 30 07:25:04 2026").is_none());
        assert!(parse_definition_version("ClamAV 1.5.5/0/Wed Dec 30 07:25:04 2026").is_none());
        assert!(parse_definition_version("ClamAV 1.5.5/28226/").is_none());
        assert!(parse_definition_version("ClamAV/28226/x").is_none());
        assert!(parse_definition_version("irgendwas").is_none());
    }

    #[test]
    fn parses_systemctl_states() {
        assert_eq!(parse_antivirus_active("active"), Some(true));
        assert_eq!(parse_antivirus_active("failed\n"), Some(false));
        assert_eq!(parse_antivirus_active("activating"), Some(false));
        assert_eq!(parse_antivirus_active("unbekannt"), None);
        // AdGuard: Übergänge sind unbekannt, kein Grund für einen Start.
        assert_eq!(parse_adguard_active("active"), Some(true));
        assert_eq!(parse_adguard_active("inactive"), Some(false));
        assert_eq!(parse_adguard_active("failed"), Some(false));
        assert_eq!(parse_adguard_active("activating"), None);
        assert_eq!(parse_is_enabled("enabled"), Some(true));
        assert_eq!(parse_is_enabled("enabled-runtime"), Some(true));
        assert_eq!(parse_is_enabled("disabled"), Some(false));
        assert_eq!(parse_is_enabled("masked"), Some(false));
        assert_eq!(parse_is_enabled("masked-runtime"), Some(false));
        assert_eq!(parse_is_enabled("static"), Some(false));
        assert_eq!(parse_is_enabled("indirect"), Some(false));
        assert_eq!(parse_is_enabled("generated"), Some(false));
        assert_eq!(parse_is_enabled("transient"), Some(false));
        assert_eq!(parse_is_enabled("alias"), None);
    }

    #[test]
    fn definition_age_rules() {
        let now = 1_767_225_600; // 2026-01-01 00:00:00 UTC
        assert!(!definition_age_old(now - 6 * 86_400, now)); // 6 Tage: frisch
        assert!(definition_age_old(now - 8 * 86_400, now)); // 8 Tage: alt
        assert!(definition_age_old(now + 600, now)); // Zukunft über Toleranz: alt
        assert!(!definition_age_old(now + 60, now)); // geringe Uhrdifferenz: frisch
    }

    #[test]
    fn formats_epoch_utc() {
        assert_eq!(format_epoch_utc(0), "1970-01-01 00:00 UTC");
        assert_eq!(format_epoch_utc(86_400), "1970-01-02 00:00 UTC");
        assert_eq!(format_epoch_utc(1_735_689_600), "2025-01-01 00:00 UTC");
        assert_eq!(format_epoch_utc(1_767_225_600), "2026-01-01 00:00 UTC");
        assert_eq!(format_epoch_utc(1_767_225_599), "2025-12-31 23:59 UTC");
    }

    #[test]
    fn detects_unsafe_characters() {
        assert!(!has_unsafe_chars("/home/user/normal.txt"));
        assert!(has_unsafe_chars("mit\u{2028}trenner"));
        assert!(has_unsafe_chars("steuer\u{0007}zeichen"));
        assert!(has_unsafe_chars("ersatz\u{FFFD}zeichen"));
    }

    #[test]
    fn cleans_paths_lexically() {
        assert_eq!(clean_path("/a//b/./c"), "/a/b/c");
        assert_eq!(clean_path("/a/b/../c"), "/a/c");
        assert_eq!(clean_path("/../a"), "/a");
        assert_eq!(clean_path("/"), "/");
        assert_eq!(clean_path("/a/"), "/a");
        assert_eq!(clean_path("/a/b/../../.."), "/");
    }

    #[test]
    fn scan_parser_counts_ok_and_found() {
        let mut parser = ScanParser::new("/home/user");
        parser.parse_line("/home/user/a.txt: OK");
        parser.parse_line("/home/user/sub/b.exe: Eicar-Signature FOUND");
        assert!(parser.valid);
        assert_eq!(parser.scanned, 2);
        assert_eq!(parser.infected, 1);
        assert_eq!(
            parser.threats,
            vec![ScanThreat {
                path: "/home/user/sub/b.exe".to_owned(),
                name: "Eicar-Signature".to_owned()
            }]
        );
    }

    #[test]
    fn scan_parser_rejects_path_outside_root() {
        let mut parser = ScanParser::new("/home/user");
        parser.parse_line("/etc/passwd: OK");
        assert!(!parser.valid);
        // Der Wurzelordner selbst ist kein gültiger Fund.
        let mut parser = ScanParser::new("/home/user");
        parser.parse_line("/home/user: OK");
        assert!(!parser.valid);
    }

    #[test]
    fn scan_parser_rejects_duplicates() {
        let mut parser = ScanParser::new("/home/user");
        parser.parse_line("/home/user/a.txt: OK");
        parser.parse_line("/home/user/a.txt: OK");
        assert!(!parser.valid);
    }

    #[test]
    fn scan_parser_rejects_garbage_and_relative_paths() {
        let mut parser = ScanParser::new("/home/user");
        parser.parse_line("keine Statuszeile");
        assert!(!parser.valid);
        let mut parser = ScanParser::new("/home/user");
        parser.parse_line("relativ/a.txt: OK");
        assert!(!parser.valid);
    }

    #[test]
    fn scan_parser_rejects_empty_threat_name() {
        let mut parser = ScanParser::new("/home/user");
        parser.parse_line("/home/user/x:  FOUND");
        assert!(!parser.valid);
    }

    #[test]
    fn scan_parser_accepts_root_scan() {
        let mut parser = ScanParser::new("/");
        parser.parse_line("/etc/passwd: OK");
        assert!(parser.valid);
        assert_eq!(parser.scanned, 1);
        let mut parser = ScanParser::new("/");
        parser.parse_line("/: OK");
        assert!(!parser.valid);
    }

    #[test]
    fn encodes_base64() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn loopback_detection() {
        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host("LOCALHOST"));
        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host("127.1.2.3"));
        assert!(is_loopback_host("::1"));
        assert!(!is_loopback_host("128.0.0.1"));
        assert!(!is_loopback_host("::2"));
        assert!(!is_loopback_host("example.com"));
        assert!(!is_loopback_host("0.0.0.0"));
        assert!(!is_loopback_host("2130706433")); // 127.0.0.1 als Dezimalzahl
    }

    #[test]
    fn normalizes_loopback_addresses() {
        let addr = normalize_address("http://127.0.0.1:3000").unwrap();
        assert_eq!(addr.host, "127.0.0.1");
        assert_eq!(addr.port, 3000);
        assert_eq!(addr.base, "http://127.0.0.1:3000");
        assert_eq!(normalize_address("http://localhost:3000/").unwrap().base, "http://localhost:3000");
        assert_eq!(normalize_address("http://[::1]:3000").unwrap().host, "::1");
        assert_eq!(normalize_address("  http://127.0.0.1:3000  ").unwrap().port, 3000);
        assert_eq!(normalize_address("http://127.0.0.1").unwrap().port, 80);
        // HTTPS ist als Adresse gültig; der Transport meldet es später explizit.
        assert!(normalize_address("https://panel.example.com").is_ok());
    }

    #[test]
    fn rejects_unsafe_addresses() {
        assert!(normalize_address("http://192.168.1.5:3000").is_err()); // HTTP nur Loopback
        assert!(normalize_address("http://user:pass@127.0.0.1:3000").is_err());
        assert!(normalize_address("http://127.0.0.1:3000/pfad").is_err());
        assert!(normalize_address("http://127.0.0.1:3000?x=1").is_err());
        assert!(normalize_address("http://127.0.0.1:3000#frag").is_err());
        assert!(normalize_address("ftp://127.0.0.1").is_err());
        assert!(normalize_address("http://127.0.0.1:30\n00").is_err());
        assert!(normalize_address("127.0.0.1:3000").is_err());
        assert!(normalize_address("http://127.0.0.1:99999").is_err());
        assert!(normalize_address("http://127.0.0.1:0").is_err());
        assert!(normalize_address("http://:3000").is_err());
    }

    #[test]
    fn config_line_editors() {
        assert_eq!(key_of("adguard-user = bob"), Some("adguard-user"));
        assert_eq!(key_of("ohne gleichheit"), None);
        assert_eq!(value_of("key=Wert\r"), Some("Wert")); // CRLF: \r gehört nicht zum Wert
        assert_eq!(value_of("key=  Wert  "), Some("  Wert  ")); // andere Leerzeichen bleiben
        let mut lines = vec![
            "a=1".to_owned(),
            "adguard-user=alt".to_owned(),
            "".to_owned(),
            "adguard-user=dup".to_owned(),
            "".to_owned(),
        ];
        set_value(&mut lines, "adguard-user", "neu");
        assert_eq!(lines.iter().filter(|line| key_of(line) == Some("adguard-user")).count(), 1);
        assert!(lines.contains(&"adguard-user=neu".to_owned()));
        remove_value(&mut lines, "adguard-user");
        assert!(lines.iter().all(|line| key_of(line) != Some("adguard-user")));
        // Neue Schlüssel landen vor den leeren Schlusszeilen.
        let mut lines = vec!["a=1".to_owned(), "".to_owned()];
        set_value(&mut lines, "b", "2");
        assert_eq!(lines, vec!["a=1".to_owned(), "b=2".to_owned(), "".to_owned()]);
    }

    #[test]
    fn parses_response_head_and_headers() {
        let (status, headers) = parse_response_head("HTTP/1.1 200 OK\r\nContent-Length: 5\r\nX-A: b").unwrap();
        assert_eq!(status, 200);
        assert_eq!(header_value(&headers, "content-length"), Some("5"));
        assert_eq!(header_value(&headers, "x-a"), Some("b"));
        assert_eq!(parse_response_head("HTTP/1.1 401 Unauthorized").unwrap().0, 401);
        assert!(parse_response_head("KEINE HTTP ANTWORT").is_none());
    }

    #[test]
    fn decodes_chunked_bodies() {
        assert_eq!(decode_chunked(b"4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n").unwrap(), b"Wikipedia");
        assert_eq!(decode_chunked(b"4;ext=1\r\nWiki\r\n0\r\n\r\n").unwrap(), b"Wiki");
        assert!(decode_chunked(b"4\r\nWik").is_err());
        assert!(decode_chunked(b"xyz\r\nWiki\r\n0\r\n\r\n").is_err());
    }

    #[test]
    fn parses_panel_status() {
        let json = json!({"protection_enabled": true, "version": "v0.107.43"});
        assert_eq!(parse_status(&json), Some((true, "v0.107.43".to_owned())));
        assert!(parse_status(&json!({"version": "x"})).is_none());
        assert!(parse_status(&json!({"protection_enabled": "ja"})).is_none());
    }

    #[test]
    fn parses_panel_stats() {
        assert_eq!(
            parse_stats(&json!({"num_dns_queries": 10, "num_blocked_filtering": 3})),
            Some((10, 3))
        );
        assert!(parse_stats(&json!({"num_dns_queries": -1, "num_blocked_filtering": 3})).is_none());
        assert!(parse_stats(&json!({"num_dns_queries": 10})).is_none());
    }

    #[test]
    fn parses_panel_dns() {
        assert_eq!(
            parse_dns(&json!({"upstream_dns": ["1.1.1.1", "9.9.9.9"]})),
            Some(vec!["1.1.1.1".to_owned(), "9.9.9.9".to_owned()])
        );
        assert!(parse_dns(&json!({"upstream_dns": [1]})).is_none());
        assert!(parse_dns(&json!({})).is_none());
    }

    #[test]
    fn parses_panel_filters() {
        let json = json!({"filters": [{
            "id": 1, "name": "Liste", "enabled": true, "rules_count": 42, "url": "https://example/list.txt"
        }]});
        let filters = parse_filters(&json).unwrap();
        assert_eq!(filters.len(), 1);
        assert_eq!(filters[0].id, 1);
        assert_eq!(filters[0].rules, 42);
        assert!(filters[0].enabled);
        assert!(parse_filters(&json!({"filters": [{"id": 1}]})).is_none());
        assert!(parse_filters(&json!({})).is_none());
    }

    #[test]
    fn validates_rule_input() {
        assert_eq!(validate_port("53").unwrap(), "53");
        assert_eq!(validate_port(" 443 ").unwrap(), "443");
        assert_eq!(validate_port("ssh").unwrap(), "ssh");
        assert!(validate_port("").is_err());
        assert!(validate_port("0").is_err());
        assert!(validate_port("65536").is_err());
        assert!(validate_port("53/tcp").is_err());
        assert!(validate_port("-1").is_err());
        assert_eq!(validate_proto("tcp").unwrap(), "tcp");
        assert_eq!(validate_proto("UDP").unwrap(), "udp");
        assert!(validate_proto("icmp").is_err());
    }

    #[test]
    fn trusted_executable_rejects_untrusted_paths() {
        assert!(trusted_executable("").is_none());
        assert!(trusted_executable("foo/bar").is_none()); // relativ mit Slash
        assert!(trusted_executable("/nonexistent-x/foo").is_none());
        // Eine ausführbare Datei im Besitz des Benutzers ist nie vertrauenswürdig.
        let dir = env::temp_dir().join(format!("privacy-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("fake-tool");
        fs::write(&file, b"#!/bin/sh\n").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(trusted_executable(file.to_str().unwrap()).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn credentials_debug_redacts_password() {
        let credentials = Credentials { user: "bob".into(), password: "geheim".into() };
        let text = format!("{credentials:?}");
        assert!(text.contains("bob"));
        assert!(!text.contains("geheim"));
    }

    #[test]
    fn tile_descriptions_follow_the_old_page() {
        let mut privacy = PrivacyState::default();
        assert_eq!(privacy.virus_tile().1, "ClamAV ist nicht installiert.");
        assert_eq!(privacy.firewall_tile().1, "UFW ist nicht installiert.");
        assert_eq!(privacy.adguard_tile().1, "AdGuard Home ist nicht installiert.");

        privacy.firewall.available = true;
        privacy.firewall.enabled = true;
        assert_eq!(privacy.firewall_tile(), (true, "Keine Aktion erforderlich.".to_owned()));
        privacy.firewall.enabled = false;
        assert_eq!(privacy.firewall_tile(), (false, "Die Firewall ist aus.".to_owned()));

        privacy.antivirus.available = true;
        privacy.antivirus.realtime_known = true;
        privacy.antivirus.realtime = true;
        privacy.antivirus.definitions_known = true;
        assert!(privacy.antivirus.protected_now());
        assert_eq!(privacy.virus_tile(), (true, "Keine Aktion erforderlich.".to_owned()));
        privacy.antivirus.definitions_old = true;
        assert!(!privacy.antivirus.protected_now());
        assert_eq!(privacy.virus_tile().1, "Die Virendefinitionen sind alt.");

        privacy.adguard.available = true;
        privacy.adguard.address_valid = true;
        privacy.adguard.signed_in = true;
        privacy.adguard.running_known = true;
        privacy.adguard.running = true;
        privacy.adguard.protection_known = true;
        privacy.adguard.protection = true;
        assert_eq!(privacy.adguard_tile(), (true, "Keine Aktion erforderlich.".to_owned()));
        assert!(privacy.adguard.healthy());
        privacy.adguard.protection = false;
        assert_eq!(privacy.adguard_tile().1, "Der Werbefilter ist pausiert.");
    }
}
