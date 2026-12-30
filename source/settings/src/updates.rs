//! Updates-Backend für die Seite **System > Updates** auf diesem pacman-System.
//!
//! Port der alten App (QML/C++):
//! - `updates.cpp`/`updates.h` — Ablauf, Statustexte, Parser der Install-Ausgabe
//! - `packagemanager.cpp`/`packagemanager.h` — Manager-Erkennung und Argumente
//! - `qml/pages/UpdatesPage.qml` + `i18n/mica-settings_de.ts` — deutsche UI-Texte
//! - gehärtete Vorlage `fixes/worktree/source/settings/src/privileged.h` —
//!   vertrauenswürdige Programmauflösung für root-Läufe (root-eigen, weder
//!   gruppen- noch anderen-schreibbar, nur feste Systemverzeichnisse)
//!
//! ## Gefahr-Stufen
//!
//! - **lesend:** `pacman -Qu` ([`read_pending`]) und `date +%z`
//!   ([`local_utc_offset_seconds`]) werden über vertrauenswürdige, absolute
//!   Programmpfade ausgeführt; Zustandsdatei lesen ([`load_last_check`]).
//! - **schreibend:** [`UpdatesState::check`]/[`check_now`]/[`refresh_sources`]
//!   führen als root `sudo -n <absoluter-pacman-pfad> -Syy` aus (Paketdatenbanken
//!   werden refresht) und speichern danach den Zeitstempel atomar in der eigenen
//!   Zustandsdatei ([`store_last_check`]).
//! - **zerstörend:** [`UpdatesState::install`] führt als root
//!   `sudo -n <absoluter-pacman-pfad> -Syyuu --noconfirm --color never`
//!   (vollständiges Systemupgrade) und danach die Cache-Bereinigung
//!   (`paccache -rk1`, `paccache -ruk0`) aus. **Niemals aus Tests aufrufen.**
//!   Während der Entwicklung dieses Moduls wurde keiner dieser Befehle
//!   ausgeführt.
//!
//! Privilegierte Aufrufe kennen keinen interaktiven oder grafischen Fallback:
//! Programm und `sudo` müssen vertrauenswürdig und absolut aufgelöst sein;
//! ohne passwortloses `sudo -n` wird ein Fehler zurückgegeben.
//!
//! ## Bewusst nicht portiert
//!
//! - apt/dnf/zypper (Erkennung, Parser, Install-Zweige): Dieses System ist
//!   pacman; die anderen Manager der alten App sind nicht Teil dieses Ports.
//! - `MICA_UPDATE_FAKE` (Test-Hook der alten App): Eine Umgebungsvariable, die
//!   ein beliebiges Programm *als root* voranstellen würde — aus
//!   Sicherheitsgründen nicht übernommen.
//! - `MICA_PACKAGE_MANAGER` bleibt als Override erhalten, akzeptiert aber nur
//!   `pacman`.
//!
//! ## Persistenz (Neuerung gegenüber der alten App)
//!
//! Die alte App hielt `lastCheck` nur im Speicher. Dieses Modul speichert den
//! Zeitstempel der letzten abgeschlossenen Suche atomar (Temporärdatei +
//! `rename`) unter `$XDG_STATE_HOME/mica-settings-gpui/updates.json` bzw.
//! `~/.local/state/mica-settings-gpui/updates.json` ([`state_dir`]).
//!
//! ## Asynchrone Anbindung (später)
//!
//! [`UpdatesState::check`] und [`UpdatesState::install`] sind synchron und
//! blockierend. Für eine GPUI-Anbindung später: [`UpdatesState::begin_check`]
//! im UI-Thread, dann in einem Worker-Thread [`refresh_sources`],
//! [`read_pending`], [`store_last_check`] aufrufen und mit
//! [`UpdatesState::apply_check`] zurückmelden. Während eines Installationslaufs
//! schreibt [`parse_install_line`] den Zustand zeilenweise fort; die Typen
//! [`Activity`], [`Phase`], [`InstallProgress`] und [`UpdatesState`] sind dafür
//! ausgelegt, aus einem Worker-Thread gespiegelt zu werden.
#![allow(dead_code)] // Noch nicht in `main.rs` eingebunden (Integration folgt).

use std::{
    env,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

// ---------------------------------------------------------------------------
// Paketmanager (Port von packagemanager.cpp, nur pacman)
// ---------------------------------------------------------------------------

/// Welche Paketmanager dieses Backend kennt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManagerKind {
    Pacman,
    None,
}

/// Der erkannte Paketmanager und seine Aufrufargumente.
///
/// Die Argumente sind nur *Argumente*; das Programm selbst wird bei
/// root-Läufen über `trusted_executable` absolut aufgelöst.
#[derive(Clone, Debug)]
pub struct PackageManager {
    pub kind: ManagerKind,
    /// z. B. `"pacman"`.
    pub program: &'static str,
    /// Anzeigename für die Seite, z. B. `"pacman"`.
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
    /// sonst wird `pacman` über `trusted_executable` absolut aufgelöst.
    pub fn detect() -> Self {
        if let Ok(chosen) = env::var("MICA_PACKAGE_MANAGER") {
            if chosen == "pacman" {
                // Auch der Override darf keinen ungeprüften Pfad als gültig melden.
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

    /// Nur der fest verdrahtete pacman-Eintrag ist gültig; ein manipulierter
    /// `program`-Wert darf kein anderes Programm auswählen.
    pub fn valid(&self) -> bool {
        match self.kind {
            ManagerKind::Pacman => self.program == "pacman",
            ManagerKind::None => false,
        }
    }

    /// Paketquellen refreshen — **schreibend**, nur als root sinnvoll.
    pub fn refresh_args(&self) -> &'static [&'static str] {
        match self.kind {
            ManagerKind::Pacman => &["-Syy"],
            ManagerKind::None => &[],
        }
    }

    /// Verfügbare Updates auflisten — lesend, kein root nötig.
    pub fn list_outdated_args(&self) -> &'static [&'static str] {
        match self.kind {
            ManagerKind::Pacman => &["-Qu"],
            ManagerKind::None => &[],
        }
    }

    /// Vollständiges Systemupgrade — **zerstörend**.
    pub fn upgrade_args(&self) -> &'static [&'static str] {
        match self.kind {
            // -Syyuu: Datenbanken auffrischen und alles, auch Rückstufungen.
            ManagerKind::Pacman => &["-Syyuu", "--noconfirm", "--color", "never"],
            ManagerKind::None => &[],
        }
    }

    /// Cache-Bereinigung nach einem Upgrade: erst alte Versionen, dann
    /// Deinstalliertes (Reihenfolge wie in der alten App).
    pub fn clean_steps(&self) -> Vec<Vec<String>> {
        clean_steps_for(self.kind, trusted_executable("paccache").is_some())
    }
}

/// Reine Variante von [`PackageManager::clean_steps`] für Tests.
///
/// Treu zur alten App: Ohne `paccache` hängt die alte App `pacman -Sc
/// --noconfirm` für *beide* `clean()`-Aufrufe an — der Schritt läuft also
/// bewusst zweimal (zweites Mal ohne Wirkung).
pub fn clean_steps_for(kind: ManagerKind, paccache_available: bool) -> Vec<Vec<String>> {
    match kind {
        ManagerKind::Pacman => {
            if paccache_available {
                // -rk1: neueste Fassung behalten; -ruk0: Deinstalliertes ganz weg.
                vec![
                    vec!["paccache".to_owned(), "-rk1".to_owned()],
                    vec!["paccache".to_owned(), "-ruk0".to_owned()],
                ]
            } else {
                vec![
                    vec!["pacman".to_owned(), "-Sc".to_owned(), "--noconfirm".to_owned()],
                    vec!["pacman".to_owned(), "-Sc".to_owned(), "--noconfirm".to_owned()],
                ]
            }
        }
        ManagerKind::None => Vec::new(),
    }
}

/// Vollständiges Kommando (Programm + Argumente) für die drei Aktionen.
pub fn refresh_argv(manager: &PackageManager) -> Vec<String> {
    argv(manager, manager.refresh_args())
}

pub fn list_outdated_argv(manager: &PackageManager) -> Vec<String> {
    argv(manager, manager.list_outdated_args())
}

pub fn upgrade_argv(manager: &PackageManager) -> Vec<String> {
    argv(manager, manager.upgrade_args())
}

fn argv(manager: &PackageManager, args: &[&str]) -> Vec<String> {
    if !manager.valid() {
        return Vec::new();
    }
    let mut argv = vec![manager.program.to_owned()];
    argv.extend(args.iter().map(|arg| (*arg).to_owned()));
    argv
}

// ---------------------------------------------------------------------------
// Vertrauenswürdige Programmauflösung (Port der gehärteten privileged.h)
// ---------------------------------------------------------------------------

/// Löst ein Programm für root-Läufe auf, ohne den PATH des Benutzers zu
/// befragen: nur feste Systemverzeichnisse, und nur wenn die kanonische Datei
/// und *jedes* Elternverzeichnis root-eigen und nicht gruppen-/anderen-
/// schreibbar ist.
fn trusted_executable(program: &str) -> Option<PathBuf> {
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
    if !meta.is_file()
        || meta.mode() & 0o111 == 0
        || meta.mode() & 0o022 != 0
        || meta.uid() != 0
    {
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

// ---------------------------------------------------------------------------
// Root-Läufe (Port von Updates::runAsRoot: ausschließlich sudo -n)
// ---------------------------------------------------------------------------

/// Baut das vollständige argv für einen root-Lauf. Sowohl `sudo` als auch
/// das auszuführende Programm werden über `trusted_executable` kanonisch und
/// absolut aufgelöst. Die Passwortprüfung verwendet ebenfalls ein absolut
/// aufgelöstes `true`; es gibt keinen interaktiven oder grafischen Fallback.
fn privileged_argv(args: &[String]) -> Result<Vec<String>, String> {
    let Some(program_name) = args.first() else {
        return Err("Es wurde kein privilegiertes Programm übergeben".to_owned());
    };
    let program = trusted_executable(program_name).ok_or_else(|| {
        format!("Kein vertrauenswürdiges root-eigenes Programm für {program_name:?} gefunden")
    })?;
    let sudo = trusted_executable("sudo").ok_or_else(|| {
        "Kein vertrauenswürdiges root-eigenes sudo gefunden; privilegierte Aktionen benötigen sudo -n".to_owned()
    })?;

    if !sudo_passwordless(&sudo)? {
        return Err(
            "sudo -n ist nicht passwortlos verfügbar; die privilegierte Aktion wurde nicht ausgeführt"
                .to_owned(),
        );
    }

    Ok(sudo_argv(&sudo, &program, &args[1..]))
}

/// Baut `sudo -n <absolutes-programm> …` aus bereits geprüften Pfaden.
fn sudo_argv(sudo: &Path, program: &Path, args: &[String]) -> Vec<String> {
    let mut argv = vec![
        sudo.to_string_lossy().into_owned(),
        "-n".to_owned(),
        program.to_string_lossy().into_owned(),
    ];
    argv.extend(args.iter().cloned());
    argv
}

fn sudo_passwordless(sudo: &Path) -> Result<bool, String> {
    let true_program = trusted_executable("true").ok_or_else(|| {
        "Kein vertrauenswürdiges root-eigenes true für die sudo -n-Prüfung gefunden".to_owned()
    })?;
    // Der absolute true-Pfad verhindert auch hier eine PATH- oder
    // secure_path-Suche nach einem anderen Programm.
    Command::new(sudo)
        .arg("-n")
        .arg(true_program)
        .env_remove("SUDO_ASKPASS")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .map_err(|error| format!("sudo -n zur Passwortprüfung konnte nicht gestartet werden: {error}"))
}

/// Führt ein Kommando als root aus und sammelt die gesamte Ausgabe.
fn run_collect(args: &[String]) -> Result<(i32, String), String> {
    run_core(args, &mut |_| {})
}

/// Führt ein Kommando als root aus und meldet jede Ausgabezeile (stdout und
/// stderr, wie die alte App mit MergedChannels) an `on_line`.
fn run_streaming(args: &[String], on_line: &mut dyn FnMut(&str)) -> Result<(i32, String), String> {
    run_core(args, on_line)
}

/// Gemeinsamer Kern: startet das privilegierte argv mit `LC_ALL=C`, liest
/// stdout und stderr in zwei Threads zeilenweise (getrennt an `\r` und `\n`,
/// wie die alte App) und liefert (Exitcode, gesammelte Ausgabe).
fn run_core(args: &[String], on_line: &mut dyn FnMut(&str)) -> Result<(i32, String), String> {
    let argv = privileged_argv(args)?;
    let mut child = Command::new(&argv[0])
        .args(&argv[1..])
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .env_remove("SUDO_ASKPASS")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{} konnte nicht gestartet werden: {error}", argv[0]))?;

    let stdout = match child.stdout.take() {
        Some(stdout) => stdout,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("stdout des Prozesses fehlte".to_owned());
        }
    };
    let stderr = match child.stderr.take() {
        Some(stderr) => stderr,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("stderr des Prozesses fehlte".to_owned());
        }
    };

    let (tx, rx) = std::sync::mpsc::channel::<(bool, String)>();
    let out_thread = spawn_line_reader(stdout, false, tx.clone());
    let err_thread = spawn_line_reader(stderr, true, tx);

    let mut collected = String::new();
    while let Ok((_is_err, line)) = rx.recv() {
        collected.push_str(&line);
        collected.push('\n');
        on_line(&line);
    }
    let _ = out_thread.join();
    let _ = err_thread.join();

    let status = child
        .wait()
        .map_err(|error| format!("Warten auf {} fehlgeschlagen: {error}", argv[0]))?;
    Ok((status.code().unwrap_or(-1), collected))
}

/// Liest einen Strom roh und zerlegt ihn an `\r` und `\n` (pacman-
/// Fortschrittszeilen enden mit `\r` ohne `\n`); der Rest bleibt stehen.
fn spawn_line_reader<R: Read + Send + 'static>(
    reader: R,
    is_err: bool,
    tx: std::sync::mpsc::Sender<(bool, String)>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = reader;
        let mut buffer: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    buffer.extend_from_slice(&chunk[..n]);
                    let mut start = 0;
                    for (i, byte) in buffer.iter().enumerate() {
                        if *byte == b'\r' || *byte == b'\n' {
                            if i > start {
                                let _ = tx.send((
                                    is_err,
                                    String::from_utf8_lossy(&buffer[start..i]).into_owned(),
                                ));
                            }
                            start = i + 1;
                        }
                    }
                    if start > 0 {
                        drop(buffer.drain(..start));
                    }
                }
                Err(_) => break,
            }
        }
        if !buffer.is_empty() {
            let _ = tx.send((is_err, String::from_utf8_lossy(&buffer).into_owned()));
        }
    })
}

// ---------------------------------------------------------------------------
// Ausstehende Updates (pacman -Qu)
// ---------------------------------------------------------------------------

/// Ein aktualisierbares Paket: `name from -> to`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingUpdate {
    pub name: String,
    pub from: String,
    pub to: String,
}

/// Parst eine Zeile von `pacman -Qu` ("bash 5.2.037-1 -> 5.2.037-2").
///
/// Entspricht dem regulären Ausdruck `^(\S+)\s+(\S+)\s+->\s+(\S+)$` der alten
/// App; alles andere (Warnungen, Leerzeilen) wird verworfen.
pub fn parse_outdated_line(line: &str) -> Option<PendingUpdate> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.len() != 4 || tokens[2] != "->" {
        return None;
    }
    Some(PendingUpdate {
        name: tokens[0].to_owned(),
        from: tokens[1].to_owned(),
        to: tokens[3].to_owned(),
    })
}

/// Parst die komplette Ausgabe von `pacman -Qu`.
pub fn parse_outdated(output: &str) -> Vec<PendingUpdate> {
    output.lines().filter_map(parse_outdated_line).collect()
}

/// Listet die ausstehenden Updates **lesend** mit `pacman -Qu` (kein root).
/// Das Programm wird über `trusted_executable` absolut aufgelöst, niemals
/// über `PATH`.
///
/// Exitcode 0 (Updates gelistet) und 1 (keine Updates — auf diesem System
/// verifiziert) gelten als normal; 100 akzeptierte die alte App für dnf.
pub fn read_pending(manager: &PackageManager) -> Result<Vec<PendingUpdate>, String> {
    if !manager.valid() {
        return Err(text::NO_MANAGER.to_owned());
    }
    let program = trusted_executable(manager.program).ok_or_else(|| {
        format!(
            "Kein vertrauenswürdiges root-eigenes Programm für {:?} gefunden",
            manager.program
        )
    })?;
    let output = Command::new(&program)
        .args(manager.list_outdated_args())
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("{} konnte nicht gestartet werden: {error}", program.display()))?;
    let code = output.status.code().unwrap_or(-1);
    if code != 0 && code != 1 && code != 100 {
        let detail = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        return Err(format!(
            "pacman -Qu schlug fehl (Code {code}): {}",
            tail(detail.trim(), 400)
        ));
    }
    Ok(parse_outdated(&String::from_utf8_lossy(&output.stdout)))
}

// ---------------------------------------------------------------------------
// Zustandsdatei (atomar persistierter Zeitstempel der letzten Suche)
// ---------------------------------------------------------------------------

/// Name der Zustandsdatei im eigenen State-Verzeichnis der App.
pub const STATE_FILE: &str = "updates.json";
/// Verzeichnisname unter `$XDG_STATE_HOME` bzw. `~/.local/state`.
pub const STATE_DIR_NAME: &str = "mica-settings-gpui";

/// Eigenes State-Verzeichnis der App (XDG State Home, Fallback
/// `~/.local/state`). Relative `XDG_STATE_HOME`-Werte werden ignoriert.
pub fn state_dir() -> Result<PathBuf, String> {
    if let Ok(xdg) = env::var("XDG_STATE_HOME") {
        let path = PathBuf::from(&xdg);
        if !xdg.is_empty() && path.is_absolute() {
            return Ok(path.join(STATE_DIR_NAME));
        }
    }
    let home = env::var("HOME").map_err(|_| "HOME ist nicht gesetzt".to_owned())?;
    Ok(PathBuf::from(home).join(".local/state").join(STATE_DIR_NAME))
}

/// Aktuelle Unix-Zeit in Sekunden.
pub fn now_unix() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(|error| format!("Systemzeit liegt vor 1970: {error}"))
}

/// Serialisiert den Zustand (rein, für Tests).
fn state_json(unix: u64) -> String {
    serde_json::json!({ "last_check_unix": unix }).to_string()
}

/// Parst den Zustand (rein, für Tests).
fn parse_state_json(text: &str) -> Result<u64, String> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| format!("Zustandsdatei ist kein gültiges JSON: {error}"))?;
    value
        .get("last_check_unix")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| "Zustandsdatei ohne gültiges 'last_check_unix'".to_owned())
}

/// Liest den persistierten Zeitstempel; `Ok(None)`, wenn noch keiner
/// gespeichert wurde.
pub fn load_last_check() -> Result<Option<u64>, String> {
    let path = state_dir()?.join(STATE_FILE);
    match fs::read_to_string(&path) {
        Ok(text) => parse_state_json(&text).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!(
            "Zustandsdatei {} konnte nicht gelesen werden: {error}",
            path.display()
        )),
    }
}

/// Speichert den Zeitstempel **atomar**: Temporärdatei im selben Verzeichnis
/// (mit `fsync`), dann `rename` über die Zieldatei.
pub fn store_last_check(unix: u64) -> Result<(), String> {
    let dir = state_dir()?;
    fs::create_dir_all(&dir).map_err(|error| {
        format!(
            "Statusverzeichnis {} konnte nicht angelegt werden: {error}",
            dir.display()
        )
    })?;
    let path = dir.join(STATE_FILE);
    let tmp = dir.join(format!(".{STATE_FILE}.{}.tmp", std::process::id()));
    let write_result = (|| -> Result<(), String> {
        let mut file = fs::File::create(&tmp).map_err(|error| {
            format!(
                "Temporärdatei {} konnte nicht angelegt werden: {error}",
                tmp.display()
            )
        })?;
        file.write_all(state_json(unix).as_bytes()).map_err(|error| {
            format!(
                "Temporärdatei {} konnte nicht geschrieben werden: {error}",
                tmp.display()
            )
        })?;
        file.sync_all().map_err(|error| {
            format!(
                "Temporärdatei {} konnte nicht synchronisiert werden: {error}",
                tmp.display()
            )
        })?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    if let Err(error) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "Zustandsdatei {} konnte nicht ersetzt werden: {error}",
            path.display()
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Aktivitäts- und Fortschrittszustand (für eine spätere asynchrone Anbindung)
// ---------------------------------------------------------------------------

/// Aktivität der Seite — Strings wie in der alten App ("idle", "checking",
/// "install").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Idle,
    Checking,
    Install,
}

impl Activity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Checking => "checking",
            Self::Install => "install",
        }
    }
}

/// Phase während einer Aktion ("syncing", "preparing", "downloading",
/// "verifying", "installing", "hooks", "cleaning").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Syncing,
    Preparing,
    Downloading,
    Verifying,
    Installing,
    Hooks,
    Cleaning,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Syncing => "syncing",
            Self::Preparing => "preparing",
            Self::Downloading => "downloading",
            Self::Verifying => "verifying",
            Self::Installing => "installing",
            Self::Hooks => "hooks",
            Self::Cleaning => "cleaning",
        }
    }
}

/// Zähler während einer Installation (Port der Mitgliedsvariablen der alten
/// App). `done` benutzte die alte App nur für apt/zypper; pacman läuft über
/// die Zählerzeilen.
#[derive(Clone, Debug, Default)]
pub struct InstallProgress {
    pub total_packages: usize,
    pub downloaded: usize,
    pub current_percent: u32,
    pub done: usize,
    pub in_hooks: bool,
    pub errors: Vec<String>,
}

/// Ergebnis einer abgeschlossenen Suche.
#[derive(Clone, Debug)]
pub struct CheckResult {
    pub updates: Vec<PendingUpdate>,
    pub last_check_unix: u64,
    /// Ob der Zeitstempel auch in die Zustandsdatei geschrieben werden konnte.
    pub persisted: bool,
}

/// Gesamter Zustand der Updates-Seite (Spiegel der Q_PROPERTYs der alten App).
#[derive(Clone, Debug)]
pub struct UpdatesState {
    pub manager: PackageManager,
    pub activity: Activity,
    pub phase: Option<Phase>,
    pub status_text: String,
    /// 0 bis 100 (wie `qBound(0, progress, 100)` in der alten App).
    pub progress: i32,
    pub updates: Vec<PendingUpdate>,
    pub last_check_unix: Option<u64>,
    pub checked: bool,
    pub error: String,
    /// Ein Paket, aus dem Mica selbst läuft, wurde ersetzt: neu anmelden.
    pub needs_relogin: bool,
    pub install: InstallProgress,
}

impl UpdatesState {
    /// Neuer Zustand; ohne gültigen Manager steht im Statustext wie in der
    /// alten App "Es wurde kein Paketmanager gefunden".
    pub fn new(manager: PackageManager) -> Self {
        let status_text = if manager.valid() {
            String::new()
        } else {
            text::NO_MANAGER.to_owned()
        };
        Self {
            manager,
            activity: Activity::Idle,
            phase: None,
            status_text,
            progress: 0,
            updates: Vec::new(),
            last_check_unix: None,
            checked: false,
            error: String::new(),
            needs_relogin: false,
            install: InstallProgress::default(),
        }
    }

    /// Zustand beim Start: Manager erkennen und den persistierten Zeitstempel
    /// der letzten Suche wiederherstellen. Die Paketliste wird **nicht**
    /// automatisch gelesen — dafür [`UpdatesState::refresh_pending`] aufrufen
    /// (lesend) oder direkt [`UpdatesState::load_with_pending`].
    pub fn load() -> Self {
        let mut state = Self::new(PackageManager::detect());
        match load_last_check() {
            Ok(Some(unix)) => {
                state.last_check_unix = Some(unix);
                state.checked = true;
            }
            Ok(None) => {}
            Err(error) => {
                log::warn!("Gespeicherter Update-Stand konnte nicht gelesen werden: {error}")
            }
        }
        state
    }

    /// Bequemlichkeit für den Start: laden und die Paketliste lesend nachziehen.
    pub fn load_with_pending() -> Self {
        let mut state = Self::load();
        if state.manager.valid() {
            if let Err(error) = state.refresh_pending() {
                log::warn!("Verfügbare Updates konnten nicht gelesen werden: {error}");
            }
        }
        state
    }

    pub fn busy(&self) -> bool {
        self.activity != Activity::Idle
    }

    pub fn count(&self) -> usize {
        self.updates.len()
    }

    pub fn set_activity(&mut self, activity: Activity) {
        self.activity = activity;
    }

    /// Status setzen wie `Updates::say` in der alten App (Progress geclampt).
    pub fn say(&mut self, phase: Option<Phase>, status: &str, progress: i32) {
        self.phase = phase;
        self.status_text = status.to_owned();
        self.progress = progress.clamp(0, 100);
    }

    /// Start einer Suche: Guard + Aktivitätswechsel + erster Statustext.
    pub fn begin_check(&mut self) -> Result<(), String> {
        if self.busy() {
            return Err("Es läuft bereits eine Aktion".to_owned());
        }
        if !self.manager.valid() {
            return Err(text::NO_MANAGER.to_owned());
        }
        self.error.clear();
        self.set_activity(Activity::Checking);
        self.say(Some(Phase::Syncing), text::REFRESHING_SOURCES, 0);
        Ok(())
    }

    /// Paketliste **lesend** nachziehen (`pacman -Qu`). Setzt bewusst *nicht*
    /// `checked`/Zeitstempel — das tut nur eine abgeschlossene Suche
    /// ([`UpdatesState::check`]), wie in der alten App.
    pub fn refresh_pending(&mut self) -> Result<(), String> {
        let updates = read_pending(&self.manager)?;
        self.updates = updates;
        Ok(())
    }

    /// Ergebnis einer Suche übernehmen (Ende von `listUpgradable` in der alten
    /// App).
    pub fn apply_check(&mut self, result: CheckResult) {
        self.updates = result.updates;
        self.last_check_unix = Some(result.last_check_unix);
        self.checked = true;
        self.error.clear();
        self.set_activity(Activity::Idle);
        if self.updates.is_empty() {
            self.say(None, text::UP_TO_DATE, 100);
        } else {
            let count = self.updates.len();
            self.install.total_packages = count;
            self.say(None, &text::updates_available(count), 0);
        }
    }

    /// Suche komplett: Quellen refreshen (**schreibend**, als root), Paketliste
    /// lesen, Zeitstempel atomar speichern.
    pub fn check(&mut self) -> Result<(), String> {
        self.begin_check()?;
        let manager = self.manager.clone();
        match check_now(&manager) {
            Ok(result) => {
                self.apply_check(result);
                Ok(())
            }
            Err(message) => {
                self.error = message.clone();
                self.set_activity(Activity::Idle);
                self.say(None, &message, 0);
                Err(message)
            }
        }
    }

    /// ⚠⚠ **ZERSTÖREND — niemals aus Tests aufrufen.**
    ///
    /// Vollständiges Systemupgrade als root samt Hooks und Cache-Bereinigung,
    /// 1:1 aus `Updates::install`/`cleanCache`/`fertigAufraeumen` portiert.
    pub fn install(&mut self) -> Result<(), String> {
        self.install_observed(|_| {})
    }

    /// Variante für die Oberfläche: meldet nach jeder geparsten Ausgabezeile
    /// einen Schnappschuss, damit Fortschritt und Status live angezeigt werden
    /// können. Auch diese Funktion wird nur durch eine ausdrückliche
    /// Benutzeraktion aufgerufen, niemals aus Tests.
    pub fn install_observed(
        &mut self,
        mut observer: impl FnMut(&UpdatesState),
    ) -> Result<(), String> {
        if self.busy() {
            return Err("Es läuft bereits eine Aktion".to_owned());
        }
        if !self.manager.valid() {
            return Err(text::NO_MANAGER.to_owned());
        }
        self.error.clear();
        self.install = InstallProgress::default();
        self.needs_relogin = false;
        if self.install.total_packages == 0 {
            self.install.total_packages = self.updates.len();
        }
        self.set_activity(Activity::Install);
        self.say(Some(Phase::Preparing), text::PREPARING_UPDATE, 0);
        observer(self);

        let argv = upgrade_argv(&self.manager);
        let (code, out) = {
            let state = &mut *self;
            run_streaming(&argv, &mut |line| {
                parse_install_line(state, line);
                observer(state);
            })?
        };
        if self.install.errors.is_empty() && code != 0 {
            self.install.errors.push(tail(out.trim(), 400));
        }
        let result = self.finish_install(code);
        observer(self);
        result
    }

    /// Ende eines Installationslaufs (Port von `finishInstall`).
    fn finish_install(&mut self, code: i32) -> Result<(), String> {
        if code != 0 {
            let joined = self.install.errors.join("\n");
            self.error = tail(&joined, 600);
            if self.error.is_empty() {
                self.error = text::exit_code(code);
            }
            self.set_activity(Activity::Idle);
            let progress = self.progress;
            self.say(None, text::UPDATE_FAILED, progress);
            return Err(self.error.clone());
        }
        self.clean_cache()
    }

    /// Cache-Bereinigung nach erfolgreichem Upgrade (Port von `cleanCache`);
    /// die Exitcodes der einzelnen Schritte ignoriert die alte App.
    fn clean_cache(&mut self) -> Result<(), String> {
        self.say(Some(Phase::Cleaning), text::CLEANING_CACHE, 100);
        for step in self.manager.clean_steps() {
            if let Err(error) = run_collect(&step) {
                log::warn!("Cache-Bereinigung {step:?} fehlgeschlagen: {error}");
            }
        }
        self.finish_cleanup()
    }

    /// Abschluss nach der Bereinigung (Port von `fertigAufraeumen`, plus
    /// persistierter Zeitstempel — die alte App hielt ihn nur im Speicher).
    fn finish_cleanup(&mut self) -> Result<(), String> {
        self.updates.clear();
        self.install.total_packages = 0;
        let now = now_unix()?;
        if let Err(error) = store_last_check(now) {
            log::warn!("Update-Zeitstempel konnte nicht gespeichert werden: {error}");
        }
        self.last_check_unix = Some(now);
        self.checked = true;
        self.set_activity(Activity::Idle);
        self.say(None, text::UPDATE_COMPLETE, 100);
        Ok(())
    }

    // -- UI-Texte (Logik aus UpdatesPage.qml) ---------------------------------

    /// Karten-Titel (`zustand()` in UpdatesPage.qml).
    pub fn status_title(&self) -> String {
        match self.activity {
            Activity::Checking => text::LOOKING.to_owned(),
            Activity::Install => text::UPDATE_RUNNING.to_owned(),
            Activity::Idle => {
                if !self.error.is_empty() {
                    text::DID_NOT_WORK.to_owned()
                } else if self.count() > 0 {
                    text::updates_available(self.count())
                } else if self.checked {
                    text::UP_TO_DATE.to_owned()
                } else {
                    text::NOT_LOOKED_YET.to_owned()
                }
            }
        }
    }

    /// Karten-Beschreibung (`wann()` in UpdatesPage.qml). `now_unix` und
    /// `offset_secs` kommen vom Aufrufer, damit die Funktion rein bleibt.
    pub fn status_description(&self, now_unix: u64, offset_secs: i64) -> String {
        if self.busy() {
            return self.status_text.clone();
        }
        if !self.checked {
            return text::LOOKS_IN_SOURCES.to_owned();
        }
        match self.last_check_unix {
            Some(last) => format_last_check(last, now_unix, offset_secs),
            None => text::LOOKS_IN_SOURCES.to_owned(),
        }
    }

    /// Knopfbeschriftung: Installieren, wenn es Updates gibt und nichts läuft.
    pub fn action_label(&self) -> &'static str {
        if self.count() > 0 && !self.busy() {
            text::INSTALL_UPDATES
        } else {
            text::LOOK_FOR_UPDATES
        }
    }

    /// "Paketmanager: %1".
    pub fn manager_line(&self) -> String {
        text::manager_line(self.manager.label)
    }

    /// Fortschrittszeile wie in UpdatesPage.qml:
    /// `statusText + "  ·  " + progress + " %"`.
    pub fn progress_line(&self) -> String {
        format!("{}  ·  {} %", self.status_text, self.progress)
    }
}

/// Zeilenformat der Update-Liste in UpdatesPage.qml: `from + "  →  " + to`.
pub fn version_transition(update: &PendingUpdate) -> String {
    format!("{}  →  {}", update.from, update.to)
}

// ---------------------------------------------------------------------------
// Aktionen als freie Funktionen (für eine asynchrone Anbindung)
// ---------------------------------------------------------------------------

/// ⚠ **SCHREIBEND:** refresht die Paketdatenbanken als root über `sudo -n`
/// und einen vertrauenswürdig absolut aufgelösten pacman-Pfad. Ohne
/// passwortloses `sudo -n` wird ein Fehler zurückgegeben.
pub fn refresh_sources(manager: &PackageManager) -> Result<(), String> {
    if !manager.valid() {
        return Err(text::NO_MANAGER.to_owned());
    }
    let (code, out) = run_collect(&refresh_argv(manager))?;
    if code != 0 {
        let detail = tail(out.trim(), 400);
        return Err(if detail.is_empty() {
            text::SOURCES_NOT_REFRESHED.to_owned()
        } else {
            format!("{}: {detail}", text::SOURCES_NOT_REFRESHED)
        });
    }
    Ok(())
}

/// ⚠ **SCHREIBEND:** komplette Suche — Quellen refreshen (als root), Paketliste
/// lesend einlesen, Zeitstempel atomar speichern.
pub fn check_now(manager: &PackageManager) -> Result<CheckResult, String> {
    refresh_sources(manager)?;
    let updates = read_pending(manager)?;
    let now = now_unix()?;
    let persisted = match store_last_check(now) {
        Ok(()) => true,
        Err(error) => {
            log::warn!("Update-Zeitstempel konnte nicht gespeichert werden: {error}");
            false
        }
    };
    Ok(CheckResult {
        updates,
        last_check_unix: now,
        persisted,
    })
}

// ---------------------------------------------------------------------------
// Parser der Install-Ausgabe (Port von Updates::parseInstallLine, pacman-Zweig)
// ---------------------------------------------------------------------------

/// " pacman-7.0.0-1-x86_64  1.5 MiB  3.0 MiB/s 00:01 [####--] 42%"
/// -> ("pacman-7.0.0-1-x86_64", 42).
///
/// Entspricht `^\s*(\S+)\s+[\d.]+\s*[KMGTP]?i?B\s+.*?\]\s*(\d+)%` der alten App.
pub fn parse_download_line(line: &str) -> Option<(String, u32)> {
    let trimmed = line.trim_start();
    let spans = token_spans(trimmed);
    if spans.len() < 3 {
        return None;
    }
    let name = &trimmed[spans[0].0..spans[0].1];
    let size = &trimmed[spans[1].0..spans[1].1];
    let unit = &trimmed[spans[2].0..spans[2].1];
    if !size.chars().any(|c| c.is_ascii_digit())
        || !size.chars().all(|c| c.is_ascii_digit() || c == '.')
    {
        return None;
    }
    if !is_size_unit(unit) {
        return None;
    }
    let rest = &trimmed[spans[2].1..];
    // Der Regex verlangt \s+ nach der Einheit.
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    for (i, c) in rest.char_indices() {
        if c != ']' {
            continue;
        }
        let after = rest[i + 1..].trim_start();
        let digits_len = after.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits_len == 0 || !after[digits_len..].starts_with('%') {
            continue;
        }
        let Ok(percent) = after[..digits_len].parse::<u32>() else {
            continue;
        };
        return Some((name.to_owned(), percent));
    }
    None
}

/// `[KMGTP]?i?B` — z. B. "B", "KiB", "MiB", "MB".
fn is_size_unit(unit: &str) -> bool {
    let Some(prefix) = unit.strip_suffix('B') else {
        return false;
    };
    match prefix.len() {
        0 => true,
        1 => matches!(prefix, "K" | "M" | "G" | "T" | "P"),
        2 => {
            let mut chars = prefix.chars();
            matches!(chars.next(), Some('K' | 'M' | 'G' | 'T' | 'P')) && chars.next() == Some('i')
        }
        _ => false,
    }
}

/// Byte-Spans der Whitespace-getrennten Token.
fn token_spans(s: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in s.char_indices() {
        if c.is_whitespace() {
            if let Some(token_start) = start.take() {
                spans.push((token_start, i));
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(token_start) = start {
        spans.push((token_start, s.len()));
    }
    spans
}

/// "( 3/12) installing bash" -> (3, 12, "installing bash").
///
/// Entspricht `^\(\s*(\d+)\s*/\s*(\d+)\)\s*(.*)$` der alten App.
pub fn parse_counter_line(line: &str) -> Option<(u32, u32, String)> {
    let rest = line.trim().strip_prefix('(')?;
    let rest = rest.trim_start();
    let (current, rest) = take_digits(rest)?;
    let rest = rest.trim_start().strip_prefix('/')?;
    let rest = rest.trim_start();
    let (total, rest) = take_digits(rest)?;
    let rest = rest.trim_start().strip_prefix(')')?;
    Some((current, total, rest.trim_start().to_owned()))
}

fn take_digits(s: &str) -> Option<(u32, &str)> {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    if end == 0 {
        return None;
    }
    Some((s[..end].parse::<u32>().ok()?, &s[end..]))
}

/// "Packages (12) …" -> 12. Entspricht `^Packages \((\d+)\)` der alten App.
pub fn parse_package_count(line: &str) -> Option<usize> {
    let rest = line.trim().strip_prefix("Packages (")?;
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    if end == 0 || !rest[end..].starts_with(')') {
        return None;
    }
    rest[..end].parse::<usize>().ok()
}

/// Schreibt eine Ausgabezeile des Upgrades in den Zustand fort
/// (pacman-Zweig von `Updates::parseInstallLine`). Rein — kein I/O.
pub fn parse_install_line(state: &mut UpdatesState, line: &str) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }

    // Gemeinsame Zeilen: Fehler.
    if trimmed.starts_with("error:")
        || trimmed.starts_with("E:")
        || trimmed.starts_with("Fehler:")
    {
        state.install.errors.push(trimmed.to_owned());
        return;
    }

    if trimmed.contains("Synchronizing package databases") {
        let progress = state.progress;
        state.say(Some(Phase::Syncing), text::UPDATING_DATABASES, progress);
        return;
    }
    if trimmed.contains("Starting full system upgrade") {
        let progress = state.progress;
        state.say(Some(Phase::Preparing), text::PREPARING_SYSTEM, progress);
        return;
    }
    if let Some(count) = parse_package_count(trimmed) {
        state.install.total_packages = count;
        return;
    }
    if trimmed.contains("Retrieving packages") {
        let progress = state.progress;
        state.say(Some(Phase::Downloading), text::DOWNLOADING_PACKAGES, progress);
        return;
    }
    if trimmed.contains("checking keys in keyring")
        || trimmed.contains("checking package integrity")
        || trimmed.contains("checking available disk space")
        || trimmed.contains("loading package files")
    {
        let progress = state.progress;
        state.say(Some(Phase::Verifying), text::CHECKING_PACKAGES, progress);
        return;
    }
    if trimmed.contains("Running post-transaction hooks") {
        state.install.in_hooks = true;
        state.say(Some(Phase::Hooks), text::RUNNING_HOOKS, 100);
        return;
    }
    if trimmed.contains("there is nothing to do") {
        state.say(Some(Phase::Cleaning), text::NOTHING_TO_DO, 100);
        return;
    }

    // Download-Fortschritt (gegen die ungetrimmte Zeile, wie die alte App).
    if let Some((name, percent)) = parse_download_line(line) {
        if percent >= 100 && state.install.current_percent < 100 {
            state.install.downloaded += 1;
        }
        state.install.current_percent = percent;
        let gesamt = state
            .install
            .total_packages
            .max(state.install.downloaded + 1);
        let progress = ((state.install.downloaded as f64 + f64::from(percent) / 100.0) * 100.0
            / gesamt as f64) as i32;
        state.say(
            Some(Phase::Downloading),
            &text::downloading(&name, percent),
            progress,
        );
        return;
    }

    // Zählerzeilen "(i/N) …".
    if let Some((current, total, rest)) = parse_counter_line(trimmed) {
        if state.install.in_hooks {
            hook_text(state, &rest);
            return;
        }
        if rest.starts_with("installing")
            || rest.starts_with("upgrading")
            || rest.starts_with("reinstalling")
            || rest.starts_with("downgrading")
            || rest.starts_with("removing")
        {
            if rest.contains("mica-") {
                state.needs_relogin = true;
            }
            let progress = if total > 0 {
                (f64::from(current) * 100.0 / f64::from(total)) as i32
            } else {
                state.progress
            };
            state.say(
                Some(Phase::Installing),
                &text::step_of(&rest, current, total),
                progress,
            );
        }
    }
}

/// Hook-Texte (Port von `Updates::hookText`).
fn hook_text(state: &mut UpdatesState, rest: &str) {
    let lower = rest.to_lowercase();
    if lower.contains("uki") || lower.contains("unified kernel") {
        state.say(Some(Phase::Hooks), text::UPDATING_UKI, 100);
    } else if lower.contains("mkinitcpio")
        || lower.contains("initramfs")
        || lower.contains("initrd")
    {
        state.say(Some(Phase::Hooks), text::BUILDING_INITRAMFS, 100);
    } else {
        state.say(Some(Phase::Hooks), &text::hook(rest), 100);
    }
}

/// Letzte `max_chars` Zeichen (wie QString::right in der alten App).
fn tail(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    text.chars().skip(count - max_chars).collect()
}

// ---------------------------------------------------------------------------
// Zeitformatierung für "Zuletzt gesucht: …" (rein, ohne chrono)
// ---------------------------------------------------------------------------

/// Kalenderdatum mit Uhrzeit in lokaler Zeit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CivilTime {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

/// Tage seit 1970-01-01 für ein Datum (Howard Hinnants Algorithmus).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64; // [0, 399]
    let mp: u64 = if m > 2 { u64::from(m - 3) } else { u64::from(m + 9) };
    let doy = (153 * mp + 2) / 5 + u64::from(d - 1); // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    era * 146_097 + doe as i64 - 719_468
}

/// Umkehrung von [`days_from_civil`].
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m: u32 = if mp < 10 { (mp + 3) as u32 } else { (mp - 9) as u32 }; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Unix-Zeit + Offset in lokale Kalenderzeit umrechnen.
pub fn civil_from_unix(unix: u64, offset_secs: i64) -> CivilTime {
    let local = unix as i64 + offset_secs;
    let days = local.div_euclid(86_400);
    let secs = local.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    CivilTime {
        year,
        month,
        day,
        hour: (secs / 3600) as u32,
        minute: ((secs % 3600) / 60) as u32,
    }
}

/// Parst die Ausgabe von `date +%z` ("+0530" -> 19800).
pub fn parse_tz_offset(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    let (sign, digits) = match trimmed.as_bytes().first().copied()? {
        b'+' => (1i64, &trimmed[1..]),
        b'-' => (-1i64, &trimmed[1..]),
        _ => return None,
    };
    if digits.len() != 4 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let hours: i64 = digits[..2].parse().ok()?;
    let minutes: i64 = digits[2..].parse().ok()?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    Some(sign * (hours * 3600 + minutes * 60))
}

/// Lokaler UTC-Offset in Sekunden über `date +%z` (lesend); Fallback 0 (UTC).
/// `date` wird wie die anderen Programme über `trusted_executable` absolut
/// aufgelöst, damit auch hier keine `PATH`-Suche stattfindet.
pub fn local_utc_offset_seconds() -> i64 {
    let Some(date) = trusted_executable("date") else {
        return 0;
    };
    Command::new(date)
        .arg("+%z")
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| parse_tz_offset(String::from_utf8_lossy(&output.stdout).trim()))
        .unwrap_or(0)
}

/// "Zuletzt gesucht: heute, 14:03" / "gestern, …" / "28.12.26, 14:03"
/// (deutsche Kurzformate wie Qt `Locale.ShortFormat`; der Tageswechsel zählt
/// lokal, nicht in UTC).
pub fn format_last_check(last_unix: u64, now_unix: u64, offset_secs: i64) -> String {
    let last = civil_from_unix(last_unix, offset_secs);
    let clock = format!("{:02}:{:02}", last.hour, last.minute);
    let last_day = (last_unix as i64 + offset_secs).div_euclid(86_400);
    let now_day = (now_unix as i64 + offset_secs).div_euclid(86_400);
    match now_day - last_day {
        0 => format!("Zuletzt gesucht: heute, {clock}"),
        1 => format!("Zuletzt gesucht: gestern, {clock}"),
        _ => format!(
            "Zuletzt gesucht: {:02}.{:02}.{:02}, {clock}",
            last.day,
            last.month,
            last.year.rem_euclid(100)
        ),
    }
}

// ---------------------------------------------------------------------------
// Deutsche Texte (aus i18n/mica-settings_de.ts, Kontexte "Updates"/"UpdatesPage")
// ---------------------------------------------------------------------------

pub mod text {
    //! Deutsche UI-Texte wie in der alten QML-App.

    pub const NO_MANAGER: &str = "Es wurde kein Paketmanager gefunden";
    pub const REFRESHING_SOURCES: &str = "Paketquellen werden aktualisiert";
    pub const SOURCES_NOT_REFRESHED: &str = "Die Paketquellen ließen sich nicht aktualisieren";
    pub const FINDING_UPDATES: &str = "Verfügbare Aktualisierungen werden ermittelt";
    pub const UP_TO_DATE: &str = "Alles ist aktuell";
    pub const PREPARING_UPDATE: &str = "Aktualisierung wird vorbereitet";
    pub const UPDATING_DATABASES: &str = "Paketdatenbanken werden aktualisiert";
    pub const PREPARING_SYSTEM: &str = "Systemaktualisierung wird vorbereitet";
    pub const DOWNLOADING_PACKAGES: &str = "Pakete werden heruntergeladen";
    pub const CHECKING_PACKAGES: &str = "Pakete werden geprüft";
    pub const RUNNING_HOOKS: &str = "Hooks werden ausgeführt";
    pub const NOTHING_TO_DO: &str = "Es war nichts zu tun";
    pub const UPDATING_UKI: &str = "UKI wird aktualisiert";
    pub const BUILDING_INITRAMFS: &str = "Initramfs wird erstellt";
    pub const UPDATE_FAILED: &str = "Die Aktualisierung ist fehlgeschlagen";
    pub const CLEANING_CACHE: &str = "Paket-Cache wird bereinigt";
    pub const UPDATE_COMPLETE: &str = "Die Aktualisierung ist abgeschlossen";

    pub const LOOKING: &str = "Nach Aktualisierungen wird gesucht …";
    pub const UPDATE_RUNNING: &str = "Aktualisierung läuft";
    pub const DID_NOT_WORK: &str = "Das hat nicht geklappt";
    pub const NOT_LOOKED_YET: &str = "Es wurde noch nicht gesucht";
    pub const LOOKS_IN_SOURCES: &str = "Sucht in den Paketquellen, was aktualisiert werden kann.";
    pub const INSTALL_UPDATES: &str = "Updates installieren";
    pub const LOOK_FOR_UPDATES: &str = "Nach Aktualisierungen suchen";
    pub const RELOGIN_HINT: &str =
        "Zum Abschließen ab- und wieder anmelden; bis dahin läuft die bisherige Fassung weiter.";

    /// "%n Aktualisierung(en) verfügbar" (Numerus wie in der alten App).
    pub fn updates_available(count: usize) -> String {
        if count == 1 {
            "1 Aktualisierung verfügbar".to_owned()
        } else {
            format!("{count} Aktualisierungen verfügbar")
        }
    }

    /// "%n Paket(e) wird/werden aktualisiert:".
    pub fn packages_header(count: usize) -> String {
        if count == 1 {
            "1 Paket wird aktualisiert:".to_owned()
        } else {
            format!("{count} Pakete werden aktualisiert:")
        }
    }

    pub fn manager_line(label: &str) -> String {
        format!("Paketmanager: {label}")
    }

    /// "Lade %1 (%2 %)".
    pub fn downloading(name: &str, percent: u32) -> String {
        format!("Lade {name} ({percent} %)")
    }

    /// "%1 (%2 von %3)".
    pub fn step_of(rest: &str, current: u32, total: u32) -> String {
        format!("{rest} ({current} von {total})")
    }

    /// "Hook: %1".
    pub fn hook(rest: &str) -> String {
        format!("Hook: {rest}")
    }

    /// "Der Paketmanager brach mit Code %1 ab".
    pub fn exit_code(code: i32) -> String {
        format!("Der Paketmanager brach mit Code {code} ab")
    }
}

// ---------------------------------------------------------------------------
// Tests (rein — keine Prozesse, keine Paketmanager- oder sudo-Aufrufe,
// keine schreibenden Dateisystemzugriffe)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn test_state() -> UpdatesState {
        UpdatesState::new(PackageManager::PACMAN)
    }

    fn pending(name: &str) -> PendingUpdate {
        PendingUpdate {
            name: name.to_owned(),
            from: "1".to_owned(),
            to: "2".to_owned(),
        }
    }

    fn owned(rows: &[&str]) -> Vec<String> {
        rows.iter().map(|row| (*row).to_owned()).collect()
    }

    fn epoch(y: i64, m: u32, d: u32, hour: u32, minute: u32, offset: i64) -> u64 {
        (days_from_civil(y, m, d) * 86_400 + i64::from(hour) * 3600 + i64::from(minute) * 60
            - offset) as u64
    }

    // -- Sicherheits-Guards (ohne Prozessstart) -------------------------------

    #[test]
    fn trusted_executable_rejects_path_based_names() {
        for program in ["", "/usr/bin/pacman", "./pacman", "../pacman", "pacman\0"] {
            assert!(
                trusted_executable(program).is_none(),
                "Programmname wurde nicht abgelehnt: {program:?}"
            );
        }
    }

    #[test]
    fn sudo_argv_uses_absolute_non_interactive_command() {
        let argv = sudo_argv(
            Path::new("/usr/bin/sudo"),
            Path::new("/usr/bin/pacman"),
            &owned(&["-Qu"]),
        );
        assert_eq!(
            argv,
            owned(&["/usr/bin/sudo", "-n", "/usr/bin/pacman", "-Qu"])
        );
        assert!(Path::new(&argv[0]).is_absolute());
        assert!(Path::new(&argv[2]).is_absolute());
    }

    #[test]
    fn forged_manager_is_rejected_before_reading() {
        let forged = PackageManager {
            kind: ManagerKind::Pacman,
            program: "/tmp/pacman",
            label: "pacman",
        };
        assert!(!forged.valid());
        assert_eq!(read_pending(&forged), Err(text::NO_MANAGER.to_owned()));
    }

    // -- pacman -Qu -----------------------------------------------------------

    #[test]
    fn parses_pacman_outdated_line() {
        assert_eq!(
            parse_outdated_line("bash 5.2.037-1 -> 5.2.037-2"),
            Some(PendingUpdate {
                name: "bash".to_owned(),
                from: "5.2.037-1".to_owned(),
                to: "5.2.037-2".to_owned(),
            })
        );
        let update = parse_outdated_line("  linux 6.12.1-1 -> 6.12.2-1  ").unwrap();
        assert_eq!(update.name, "linux");
        assert_eq!(update.from, "6.12.1-1");
        assert_eq!(update.to, "6.12.2-1");
    }

    #[test]
    fn rejects_non_update_lines() {
        for line in [
            "",
            "   ",
            "warning: database file for 'extra' does not exist",
            "bash 5.2-1",
            "a -> b",
            "a b -> c d",
            "Packages (12)",
            "(1/2) installing bash",
        ] {
            assert_eq!(parse_outdated_line(line), None, "Zeile: {line:?}");
        }
    }

    #[test]
    fn parses_outdated_output_skipping_noise() {
        let output = "warning: something\nbash 5.2.037-1 -> 5.2.037-2\n\nlinux 6.1-1 -> 6.2-1\n";
        let updates = parse_outdated(output);
        assert_eq!(updates.len(), 2);
        assert_eq!(updates[0].name, "bash");
        assert_eq!(updates[1].name, "linux");
        assert_eq!(updates[1].to, "6.2-1");
        assert!(parse_outdated("").is_empty());
    }

    // -- Download-Zeilen -------------------------------------------------------

    #[test]
    fn parses_download_line() {
        assert_eq!(
            parse_download_line(" pacman-7.0.0-1-x86_64  1.5 MiB  3.0 MiB/s 00:01 [####--] 42%"),
            Some(("pacman-7.0.0-1-x86_64".to_owned(), 42))
        );
        assert_eq!(
            parse_download_line("bash-5.2-1-x86_64  1500 KiB  2.0 MiB/s 00:01 [######] 100%"),
            Some(("bash-5.2-1-x86_64".to_owned(), 100))
        );
        assert_eq!(
            parse_download_line("bash 1.5 B [##] 7%"),
            Some(("bash".to_owned(), 7))
        );
        // Der Regex der alten App hat kein $-Ende: Text nach % ist erlaubt.
        assert_eq!(
            parse_download_line("bash 1.5 MiB [##] 42% rest"),
            Some(("bash".to_owned(), 42))
        );
    }

    #[test]
    fn rejects_non_download_lines() {
        for line in [
            "",
            "(1/2) installing bash",
            "bash 1.5 MiB [####--]",
            "bash 1.5 MiB 42%",
            "bash MiB [##] 42%",
            "bash 1.5 XB [##] 42%",
            "bash 1.5 MiB[##] 42%",
            "bash x.5 MiB [##] 42%",
        ] {
            assert_eq!(parse_download_line(line), None, "Zeile: {line:?}");
        }
    }

    // -- Zählerzeilen ----------------------------------------------------------

    #[test]
    fn parses_counter_line() {
        assert_eq!(
            parse_counter_line("( 3/12) installing bash"),
            Some((3, 12, "installing bash".to_owned()))
        );
        assert_eq!(
            parse_counter_line("(3/12) upgrading linux"),
            Some((3, 12, "upgrading linux".to_owned()))
        );
        assert_eq!(
            parse_counter_line("( 1 / 2 ) removing foo"),
            Some((1, 2, "removing foo".to_owned()))
        );
        assert_eq!(parse_counter_line("(1/2)"), Some((1, 2, String::new())));
        assert_eq!(
            parse_counter_line("(3/12)installing bash"),
            Some((3, 12, "installing bash".to_owned()))
        );
    }

    #[test]
    fn rejects_non_counter_lines() {
        for line in [
            "",
            "3/12 installing bash",
            "(3/12 installing bash",
            "(a/12) installing",
            "(3/b) installing",
            "() installing",
        ] {
            assert_eq!(parse_counter_line(line), None, "Zeile: {line:?}");
        }
    }

    // -- Paketanzahl -----------------------------------------------------------

    #[test]
    fn parses_package_count() {
        assert_eq!(parse_package_count("Packages (12) bash-5.2-1"), Some(12));
        assert_eq!(parse_package_count("Packages (1)"), Some(1));
        assert_eq!(parse_package_count("  Packages (3)  "), Some(3));
        assert_eq!(parse_package_count("Packages ()"), None);
        assert_eq!(parse_package_count("Packages (12"), None);
        assert_eq!(parse_package_count("installing bash"), None);
    }

    // -- Install-Zustandsmaschine ----------------------------------------------

    #[test]
    fn install_line_errors_and_phases() {
        let mut state = test_state();

        parse_install_line(&mut state, "error: failed to commit transaction");
        assert_eq!(
            state.install.errors,
            vec!["error: failed to commit transaction".to_owned()]
        );

        parse_install_line(&mut state, ":: Synchronizing package databases...");
        assert_eq!(state.phase, Some(Phase::Syncing));
        assert_eq!(state.status_text, text::UPDATING_DATABASES);

        parse_install_line(&mut state, ":: Starting full system upgrade...");
        assert_eq!(state.phase, Some(Phase::Preparing));
        assert_eq!(state.status_text, text::PREPARING_SYSTEM);

        parse_install_line(&mut state, "Packages (12) bash-5.2-1");
        assert_eq!(state.install.total_packages, 12);

        parse_install_line(&mut state, ":: Retrieving packages...");
        assert_eq!(state.phase, Some(Phase::Downloading));
        assert_eq!(state.status_text, text::DOWNLOADING_PACKAGES);

        parse_install_line(&mut state, ":: checking keys in keyring...");
        assert_eq!(state.phase, Some(Phase::Verifying));
        assert_eq!(state.status_text, text::CHECKING_PACKAGES);

        parse_install_line(&mut state, ":: Running post-transaction hooks...");
        assert!(state.install.in_hooks);
        assert_eq!(state.phase, Some(Phase::Hooks));
        assert_eq!(state.status_text, text::RUNNING_HOOKS);
        assert_eq!(state.progress, 100);

        parse_install_line(&mut state, ":: there is nothing to do");
        assert_eq!(state.phase, Some(Phase::Cleaning));
        assert_eq!(state.status_text, text::NOTHING_TO_DO);
        assert_eq!(state.progress, 100);

        // Leerzeilen und unbekannte Zeilen ändern nichts.
        let before = state.status_text.clone();
        parse_install_line(&mut state, "   ");
        parse_install_line(&mut state, ":: irgendeine andere Meldung");
        assert_eq!(state.status_text, before);
    }

    #[test]
    fn install_download_progress_counts_packages() {
        let mut state = test_state();
        state.install.total_packages = 2;

        parse_install_line(
            &mut state,
            " bash-5.2-1-x86_64  1.5 MiB  3.0 MiB/s 00:01 [####--] 40%",
        );
        assert_eq!(state.install.downloaded, 0);
        assert_eq!(state.install.current_percent, 40);
        assert_eq!(state.phase, Some(Phase::Downloading));
        assert_eq!(state.status_text, "Lade bash-5.2-1-x86_64 (40 %)");
        // (0 + 0,40) * 100 / 2 = 20
        assert_eq!(state.progress, 20);

        parse_install_line(
            &mut state,
            " bash-5.2-1-x86_64  1.5 MiB  3.0 MiB/s 00:01 [######] 100%",
        );
        assert_eq!(state.install.downloaded, 1);
        // (1 + 1,00) * 100 / 2 = 100
        assert_eq!(state.progress, 100);

        // Keine Doppelzählung bei erneut 100 %.
        parse_install_line(
            &mut state,
            " bash-5.2-1-x86_64  1.5 MiB  3.0 MiB/s 00:01 [######] 100%",
        );
        assert_eq!(state.install.downloaded, 1);

        parse_install_line(
            &mut state,
            " linux-6.2-1-x86_64  80.0 MiB  3.0 MiB/s 00:01 [##----] 50%",
        );
        assert_eq!(state.install.current_percent, 50);
        assert_eq!(state.install.downloaded, 1);

        parse_install_line(
            &mut state,
            " linux-6.2-1-x86_64  80.0 MiB  3.0 MiB/s 00:01 [######] 100%",
        );
        assert_eq!(state.install.downloaded, 2);
    }

    #[test]
    fn install_counter_line_reports_steps_and_relogin() {
        let mut state = test_state();

        parse_install_line(&mut state, "( 3/12) installing bash");
        assert_eq!(state.phase, Some(Phase::Installing));
        assert_eq!(state.status_text, "installing bash (3 von 12)");
        // 3 * 100 / 12 = 25
        assert_eq!(state.progress, 25);

        parse_install_line(&mut state, "( 1/2) upgrading mica-shell");
        assert!(state.needs_relogin);
        assert_eq!(state.status_text, "upgrading mica-shell (1 von 2)");
        assert_eq!(state.progress, 50);

        // Andere Präfixe werden geschluckt, ändern aber nichts.
        parse_install_line(&mut state, "( 4/12) configuring bash");
        assert_eq!(state.status_text, "upgrading mica-shell (1 von 2)");
    }

    #[test]
    fn install_hook_lines() {
        let mut state = test_state();
        parse_install_line(&mut state, ":: Running post-transaction hooks...");

        parse_install_line(&mut state, "(1/2) Arming ConditionNeedsUpdate...");
        assert_eq!(state.status_text, "Hook: Arming ConditionNeedsUpdate...");
        assert_eq!(state.phase, Some(Phase::Hooks));

        parse_install_line(&mut state, "(2/2) Updating the UKI...");
        assert_eq!(state.status_text, text::UPDATING_UKI);

        let mut other = test_state();
        parse_install_line(&mut other, ":: Running post-transaction hooks...");
        parse_install_line(&mut other, "(1/1) Generating initramfs");
        assert_eq!(other.status_text, text::BUILDING_INITRAMFS);
    }

    // -- Zustand und UI-Texte ---------------------------------------------------

    #[test]
    fn say_clamps_progress() {
        let mut state = test_state();
        state.say(Some(Phase::Downloading), "x", 150);
        assert_eq!(state.progress, 100);
        state.say(None, "x", -5);
        assert_eq!(state.progress, 0);
        assert_eq!(state.phase, None);
    }

    #[test]
    fn status_title_matches_qml_logic() {
        let mut state = test_state();
        assert_eq!(state.status_title(), text::NOT_LOOKED_YET);

        state.checked = true;
        assert_eq!(state.status_title(), text::UP_TO_DATE);

        state.updates = vec![pending("a"), pending("b")];
        assert_eq!(state.status_title(), "2 Aktualisierungen verfügbar");

        state.error = "kaputt".to_owned();
        assert_eq!(state.status_title(), text::DID_NOT_WORK);

        state.error.clear();
        state.set_activity(Activity::Checking);
        assert_eq!(state.status_title(), text::LOOKING);

        state.set_activity(Activity::Install);
        assert_eq!(state.status_title(), text::UPDATE_RUNNING);
    }

    #[test]
    fn status_description_matches_qml_logic() {
        let now = epoch(2026, 12, 30, 15, 0, 0);
        let mut state = test_state();
        assert_eq!(state.status_description(now, 0), text::LOOKS_IN_SOURCES);

        state.checked = true;
        state.last_check_unix = Some(epoch(2026, 12, 30, 14, 3, 0));
        assert_eq!(
            state.status_description(now, 0),
            "Zuletzt gesucht: heute, 14:03"
        );

        state.set_activity(Activity::Checking);
        state.status_text = text::REFRESHING_SOURCES.to_owned();
        assert_eq!(state.status_description(now, 0), text::REFRESHING_SOURCES);
    }

    #[test]
    fn numerus_forms() {
        assert_eq!(text::updates_available(1), "1 Aktualisierung verfügbar");
        assert_eq!(text::updates_available(5), "5 Aktualisierungen verfügbar");
        assert_eq!(text::packages_header(1), "1 Paket wird aktualisiert:");
        assert_eq!(text::packages_header(3), "3 Pakete werden aktualisiert:");
    }

    #[test]
    fn action_label_switches() {
        let mut state = test_state();
        assert_eq!(state.action_label(), text::LOOK_FOR_UPDATES);
        state.updates = vec![pending("a")];
        assert_eq!(state.action_label(), text::INSTALL_UPDATES);
        state.set_activity(Activity::Checking);
        assert_eq!(state.action_label(), text::LOOK_FOR_UPDATES);
    }

    #[test]
    fn manager_and_list_formatting() {
        let state = test_state();
        assert_eq!(state.manager_line(), "Paketmanager: pacman");
        assert_eq!(version_transition(&pending("bash")), "1  →  2");

        let mut state = test_state();
        state.status_text = "Pakete werden geprüft".to_owned();
        state.progress = 42;
        assert_eq!(state.progress_line(), "Pakete werden geprüft  ·  42 %");
    }

    #[test]
    fn begin_check_guards() {
        let mut busy = test_state();
        busy.set_activity(Activity::Install);
        assert!(busy.begin_check().is_err());

        let mut none = UpdatesState::new(PackageManager::NONE);
        assert_eq!(none.begin_check(), Err(text::NO_MANAGER.to_owned()));
        // Konstruktor wie die alte App: Statustext bei fehlendem Manager.
        assert_eq!(none.status_text, text::NO_MANAGER);
        assert!(!none.manager.valid());

        let mut ok = test_state();
        assert!(ok.begin_check().is_ok());
        assert_eq!(ok.activity, Activity::Checking);
        assert_eq!(ok.status_text, text::REFRESHING_SOURCES);
        assert!(ok.busy());
    }

    #[test]
    fn apply_check_updates_state() {
        let mut state = test_state();
        state.set_activity(Activity::Checking);
        state.apply_check(CheckResult {
            updates: vec![pending("bash")],
            last_check_unix: 1_735_123_456,
            persisted: true,
        });
        assert_eq!(state.count(), 1);
        assert!(state.checked);
        assert_eq!(state.last_check_unix, Some(1_735_123_456));
        assert!(!state.busy());
        assert_eq!(state.status_text, "1 Aktualisierung verfügbar");
        assert_eq!(state.install.total_packages, 1);

        let mut empty = test_state();
        empty.apply_check(CheckResult {
            updates: Vec::new(),
            last_check_unix: 1,
            persisted: false,
        });
        assert_eq!(empty.status_text, text::UP_TO_DATE);
        assert_eq!(empty.progress, 100);
    }

    #[test]
    fn manager_validity_and_commands() {
        assert!(PackageManager::PACMAN.valid());
        assert!(!PackageManager::NONE.valid());
        assert_eq!(PackageManager::PACMAN.label, "pacman");
        assert_eq!(Activity::Install.as_str(), "install");
        assert_eq!(Phase::Downloading.as_str(), "downloading");

        // Logische Kommandos wie in der alten packagemanager.cpp. Die
        // tatsächliche Ausführung löst Programme zusätzlich vertrauenswürdig
        // und absolut auf; diese reinen Builder starten nichts.
        assert_eq!(
            refresh_argv(&PackageManager::PACMAN),
            owned(&["pacman", "-Syy"])
        );
        assert_eq!(
            list_outdated_argv(&PackageManager::PACMAN),
            owned(&["pacman", "-Qu"])
        );
        assert_eq!(
            upgrade_argv(&PackageManager::PACMAN),
            owned(&["pacman", "-Syyuu", "--noconfirm", "--color", "never"])
        );
        assert_eq!(
            clean_steps_for(ManagerKind::Pacman, true),
            vec![owned(&["paccache", "-rk1"]), owned(&["paccache", "-ruk0"])]
        );
        // Ohne paccache läuft -Sc zweimal (treu zur alten App).
        assert_eq!(
            clean_steps_for(ManagerKind::Pacman, false),
            vec![
                owned(&["pacman", "-Sc", "--noconfirm"]),
                owned(&["pacman", "-Sc", "--noconfirm"])
            ]
        );
        assert!(clean_steps_for(ManagerKind::None, true).is_empty());
        assert!(refresh_argv(&PackageManager::NONE).is_empty());
    }

    // -- Zustandsdatei (reine Serialisierung) -----------------------------------

    #[test]
    fn state_json_roundtrip() {
        let json = state_json(1_735_123_456);
        assert_eq!(parse_state_json(&json), Ok(1_735_123_456));
        assert!(parse_state_json("{}").is_err());
        assert!(parse_state_json("kein json").is_err());
        assert!(parse_state_json("{\"last_check_unix\": -5}").is_err());
        assert!(parse_state_json("{\"last_check_unix\": \"heute\"}").is_err());
        assert!(parse_state_json("{\"last_check_unix\": 1.5}").is_err());
    }

    #[test]
    fn tail_keeps_last_chars() {
        assert_eq!(tail("abcdef", 3), "def");
        assert_eq!(tail("abc", 5), "abc");
        assert_eq!(tail("äöüß", 2), "üß");
        assert_eq!(tail("", 10), "");
    }

    // -- Zeitformatierung --------------------------------------------------------

    #[test]
    fn civil_roundtrip() {
        assert_eq!(
            civil_from_unix(0, 0),
            CivilTime {
                year: 1970,
                month: 1,
                day: 1,
                hour: 0,
                minute: 0
            }
        );
        // 2026-01-01 00:00 UTC
        assert_eq!(
            civil_from_unix(1_767_225_600, 0),
            CivilTime {
                year: 2026,
                month: 1,
                day: 1,
                hour: 0,
                minute: 0
            }
        );
        let time = civil_from_unix(epoch(2026, 12, 30, 14, 3, 0), 0);
        assert_eq!(
            (time.year, time.month, time.day, time.hour, time.minute),
            (2026, 12, 30, 14, 3)
        );
        // UTC+1 macht aus 23:30 UTC den nächsten Tag 00:30.
        let time = civil_from_unix(epoch(2026, 12, 30, 23, 30, 0), 3600);
        assert_eq!(
            (time.year, time.month, time.day, time.hour, time.minute),
            (2026, 12, 31, 0, 30)
        );
        assert_eq!(days_from_civil(1970, 1, 1), 0);
    }

    #[test]
    fn last_check_formatting() {
        let now = epoch(2026, 12, 30, 15, 0, 0);
        assert_eq!(
            format_last_check(epoch(2026, 12, 30, 14, 3, 0), now, 0),
            "Zuletzt gesucht: heute, 14:03"
        );
        assert_eq!(
            format_last_check(epoch(2026, 12, 29, 14, 3, 0), now, 0),
            "Zuletzt gesucht: gestern, 14:03"
        );
        assert_eq!(
            format_last_check(epoch(2026, 12, 28, 14, 3, 0), now, 0),
            "Zuletzt gesucht: 28.12.26, 14:03"
        );
        // Lokale Mitternacht zählt, nicht UTC: bei UTC+1 ist 23:30 UTC schon
        // der 31., und "now" ist lokal ebenfalls am 31.
        let now = epoch(2026, 12, 31, 1, 0, 0);
        assert_eq!(
            format_last_check(epoch(2026, 12, 30, 23, 30, 0), now, 3600),
            "Zuletzt gesucht: heute, 00:30"
        );
    }

    #[test]
    fn tz_offset_parsing() {
        assert_eq!(parse_tz_offset("+0530"), Some(19_800));
        assert_eq!(parse_tz_offset("-0400"), Some(-14_400));
        assert_eq!(parse_tz_offset("+0000"), Some(0));
        assert_eq!(parse_tz_offset("+05:30"), None);
        assert_eq!(parse_tz_offset("0000"), None);
        assert_eq!(parse_tz_offset("+2460"), None);
        assert_eq!(parse_tz_offset(""), None);
    }
}



