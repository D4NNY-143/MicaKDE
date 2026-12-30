//! Accounts-Backend: das eigene Konto und die anderen lokalen Benutzer.
//!
//! Port der alten `settings/src/accounts.cpp`/`accounts.h` und
//! `qml/pages/AccountsPage.qml` (inklusive der gehärteten Variante aus
//! `fixes/worktree`) auf org.freedesktop.Accounts (AccountsService) am
//! System-Bus.
//!
//! Lesen (wird ausgeführt, rein lesend): ausschließlich über das
//! vertrauenswürdige absolute `busctl` (`trusted_executable`: root-eigen,
//! nicht gruppen-/anderen-schreibbar, alle Elternverzeichnisse ebenso) mit
//! `--system --json=short`, Zeitlimit und serde_json-Auswertung wie in
//! `bluetooth.rs`. Gelesen werden `FindUserByName`, `ListCachedUsers` sowie
//! die Properties `UserName`, `RealName` und `AccountType` (1 =
//! Administrator) auf `org.freedesktop.Accounts.User`. JSON-Formen (live
//! aufgenommen, systemd 263, accounts-daemon 26.27.3):
//! - `get-property`: `{"type":"<signatur>","data":<wert>}`
//! - `call`: `{"type":"<signatur>","data":[<rückgabe>, ...]}` — data ist
//!   immer die Liste der Rückgabewerte; `ListCachedUsers` (ao) hat daher
//!   `data`: `[["/org/freedesktop/Accounts/User1000", ...]]`.
//! - Fehler: Exit-Code 1 und Klartext auf stderr (auch mit --json=short).
//!
//! Schreiben (`set_real_name`, `set_password`, `create_user`) ist nur Code
//! und wurde während der Entwicklung nie ausgeführt:
//! - Login und Name werden validiert (reine Funktionen, getestet).
//! - Passwörter landen niemals in argv oder Logs. `busctl call` nimmt
//!   Methodenargumente ausschließlich über argv entgegen; es gibt keinen
//!   stdin-Mechanismus (live geprüft: `busctl --help`, systemd 263 — anders
//!   als `nmcli --ask` in network.rs). `set_password` liefert deshalb nach
//!   der Validierung immer einen ausdrücklichen „nicht unterstützt"-Fehler,
//!   statt das Passwort in die Prozessliste zu stellen. `create_user`
//!   bricht mit demselben Fehler ab, BEVOR ein Konto angelegt würde, wenn
//!   ein Passwort gesetzt werden soll — es soll nie ein Konto ohne das
//!   gewünschte Passwort entstehen.
//! - Privilegierte Aufrufe laufen ausschließlich über vertrauenswürdige
//!   root-eigene absolute Programme mit `sudo -n` (Port aus
//!   network.rs/updates.rs); interaktives polkit
//!   (`--allow-interactive-authorization`) und pkexec gibt es nicht.
//! - Nach jedem schreibenden Aufruf wird zurückgelesen und verifiziert.
//! - Es wird keine Shell benutzt; jedes Argument geht direkt an den
//!   Prozess, Argumente-Injection ist so ausgeschlossen. Benutzerpfade
//!   werden zusätzlich formal geprüft (`valid_user_path`).

#![allow(dead_code)] // Complete backend API; the UI integrates it in page waves.

use std::{
    env, fs,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

/// Der D-Bus-Name des AccountsService auf dem System-Bus.
pub const BUS_NAME: &str = "org.freedesktop.Accounts";
/// Der Wurzel-Objektpfad des AccountsService.
pub const ROOT_PATH: &str = "/org/freedesktop/Accounts";
/// Die Schnittstelle am Wurzel-Objekt (FindUserByName, ListCachedUsers,
/// CreateUser).
pub const ACCOUNTS_INTERFACE: &str = "org.freedesktop.Accounts";
/// Die Schnittstelle der Benutzer-Objekte (Properties und Set-Methoden).
pub const USER_INTERFACE: &str = "org.freedesktop.Accounts.User";

/// AccountType-Property: 1 = Administrator, 0 = Standardbenutzer.
pub const ACCOUNT_TYPE_ADMINISTRATOR: i64 = 1;

/// Zeitlimit für lesende busctl-Aufrufe (Watchdog; busctl selbst bekommt
/// --timeout=10).
const READ_TIMEOUT: Duration = Duration::from_secs(15);
/// Zeitlimit für schreibende busctl-Aufrufe (Watchdog; busctl selbst
/// bekommt --timeout=30). Wie die alte App (120 s) großzügig bemessen,
/// weil AccountsService bei privilegierten Aufrufen arbeiten muss.
const WRITE_TIMEOUT: Duration = Duration::from_secs(45);

/// Ein anderer zwischengespeicherter Benutzer (ListCachedUsers ohne das
/// eigene Konto): Anmeldename, echter Name, Administrator-Flag. Entspricht
/// den Einträgen der QML-Property `others` ({loginName, realName,
/// administrator}).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OtherUser {
    pub login_name: String,
    pub real_name: String,
    pub administrator: bool,
}

/// Der öffentliche Lese-Zustand der Kontoseite: das eigene Konto (Login,
/// echter Name, Administrator-Flag), die anderen zwischengespeicherten
/// Benutzer und die beim Lesen aufgetretenen Fehler.
#[derive(Clone, Debug, Default)]
pub struct AccountsState {
    pub login_name: String,
    pub real_name: String,
    pub administrator: bool,
    /// true, wenn das eigene Konto über FindUserByName gefunden wurde.
    pub ready: bool,
    pub others: Vec<OtherUser>,
    pub errors: Vec<String>,
}

// ---------------------------------------------------------------------------
// Kommandoausführung (nur std, Zeitlimit, kein Shell)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct CommandOutput {
    success: bool,
    code: i32,
    stdout: String,
    stderr: String,
}

fn read_pipe<R: Read>(pipe: Option<R>) -> Vec<u8> {
    let mut buffer = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_end(&mut buffer);
    }
    buffer
}

/// Startet ein Programm mit null-stdin (nie interaktiv) und überwacht es
/// mit einem Zeitlimit; stdout und stderr werden in eigenen Threads
/// gelesen, damit ein gesprächiges Kind nicht gegen eine volle Pipe
/// deadlockt (Port aus network.rs). Das Zeitlimit Fehlertext nennt nur das
/// Programm, niemals die Argumente.
fn run<S: AsRef<str>>(program: &str, args: &[S], timeout: Duration) -> Result<CommandOutput, String> {
    let mut child = Command::new(program)
        .args(args.iter().map(|arg| arg.as_ref()))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{program} konnte nicht gestartet werden: {error}"))?;

    let stdout_thread = thread::spawn({
        let pipe = child.stdout.take();
        move || read_pipe(pipe)
    });
    let stderr_thread = thread::spawn({
        let pipe = child.stderr.take();
        move || read_pipe(pipe)
    });

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_thread.join();
                    let _ = stderr_thread.join();
                    return Err(format!(
                        "{program} hat das Zeitlimit von {} s überschritten",
                        timeout.as_secs()
                    ));
                }
                thread::sleep(Duration::from_millis(15));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(format!("{program} konnte nicht überwacht werden: {error}"));
            }
        }
    };

    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();
    Ok(CommandOutput {
        success: status.success(),
        code: status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

// ---------------------------------------------------------------------------
// Vertrauenswürdige Programmauflösung (Port aus network.rs/updates.rs)
// ---------------------------------------------------------------------------

/// Reine Entscheidung: eine vertrauenswürdige Datei ist eine root-eigene
/// reguläre Datei mit gesetztem Execute-Bit.
fn trusted_file_meta(is_file: bool, uid: u32, mode: u32) -> bool {
    is_file && uid == 0 && mode & 0o111 != 0
}

/// Reine Entscheidung: jedes Elternverzeichnis muss root-eigen und nicht
/// gruppen-/anderen-schreibbar sein (0o022).
fn trusted_dir_meta(is_dir: bool, uid: u32, mode: u32) -> bool {
    is_dir && uid == 0 && mode & 0o022 == 0
}

/// Löst ein Programm ohne den PATH des Benutzers auf: nur feste
/// Systemverzeichnisse, und nur wenn die kanonische Datei und jedes
/// Elternverzeichnis root-eigen und nicht gruppen-/anderen-schreibbar ist.
fn trusted_executable(program: &str) -> Option<String> {
    use std::os::unix::fs::MetadataExt;

    fn trusted(candidate: &str) -> Option<String> {
        let path = Path::new(candidate);
        if !path.is_absolute() {
            return None;
        }
        let canonical = path.canonicalize().ok()?;
        let meta = fs::metadata(&canonical).ok()?;
        if !trusted_file_meta(meta.is_file(), meta.uid(), meta.mode()) {
            return None;
        }
        let mut directory = canonical.parent()?;
        loop {
            let meta = fs::metadata(directory).ok()?;
            if !trusted_dir_meta(meta.is_dir(), meta.uid(), meta.mode()) {
                return None;
            }
            match directory.parent() {
                Some(parent) if parent != directory => directory = parent,
                _ => break,
            }
        }
        Some(canonical.to_string_lossy().into_owned())
    }

    if program.is_empty() || program.contains('\0') {
        return None;
    }
    if program.contains('/') {
        return trusted(program);
    }
    for directory in ["/usr/bin", "/usr/sbin", "/bin", "/sbin"] {
        if let Some(found) = trusted(&format!("{directory}/{program}")) {
            return Some(found);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Lesender busctl-Zugriff auf org.freedesktop.Accounts
// ---------------------------------------------------------------------------

/// Führt das vertrauenswürdige absolute busctl am System-Bus aus und
/// liefert stdout. Fehler stehen bei busctl auf stderr (Exit-Code 1, auch
/// mit --json=short); die Fehlermeldung enthält niemals die Argumente.
fn run_busctl(args: &[&str], timeout: Duration) -> Result<String, String> {
    let busctl = trusted_executable("busctl")
        .ok_or_else(|| "Kein vertrauenswürdiges root-eigenes busctl gefunden".to_owned())?;
    let mut full: Vec<String> = vec!["--system".to_owned(), "--json=short".to_owned()];
    full.extend(args.iter().map(|arg| (*arg).to_owned()));
    let output = run(&busctl, &full, timeout)?;
    if !output.success {
        let detail = output.stderr.trim();
        return Err(if detail.is_empty() {
            format!("busctl fehlgeschlagen (Status {})", output.code)
        } else {
            format!("busctl: {detail}")
        });
    }
    Ok(output.stdout)
}

/// `FindUserByName` am Wurzel-Objekt: Anmeldename → Benutzer-Objektpfad.
fn find_user_by_name(login: &str) -> Result<String, String> {
    let json = run_busctl(
        &[
            "--timeout=10",
            "call",
            BUS_NAME,
            ROOT_PATH,
            ACCOUNTS_INTERFACE,
            "FindUserByName",
            "s",
            login,
        ],
        READ_TIMEOUT,
    )?;
    let path = parse_object_path_reply(&json, "FindUserByName")?;
    if !valid_user_path(&path) {
        return Err(format!("FindUserByName lieferte einen ungültigen Pfad: {path:?}"));
    }
    Ok(path)
}

/// `ListCachedUsers` am Wurzel-Objekt: die zwischengespeicherten
/// Benutzer-Objektpfade.
fn list_cached_users() -> Result<Vec<String>, String> {
    let json = run_busctl(
        &[
            "--timeout=10",
            "call",
            BUS_NAME,
            ROOT_PATH,
            ACCOUNTS_INTERFACE,
            "ListCachedUsers",
        ],
        READ_TIMEOUT,
    )?;
    parse_object_path_array_reply(&json, "ListCachedUsers")
}

/// Rohe JSON-Antwort einer Property-Abfrage (`get-property`) an einem
/// Benutzer-Objekt. Der Pfad wird formal geprüft, bevor er in argv landet.
fn get_user_property(path: &str, property: &str) -> Result<String, String> {
    if !valid_user_path(path) {
        return Err(format!("Ungültiger Benutzerpfad: {path:?}"));
    }
    run_busctl(
        &[
            "--timeout=10",
            "get-property",
            BUS_NAME,
            path,
            USER_INTERFACE,
            property,
        ],
        READ_TIMEOUT,
    )
}

/// String-Property eines Benutzer-Objekts (UserName, RealName).
fn get_string_property(path: &str, property: &str) -> Result<String, String> {
    let json = get_user_property(path, property)?;
    parse_string_property(&json, property)
}

/// Ganzzahl-Property eines Benutzer-Objekts (AccountType).
fn get_int_property(path: &str, property: &str) -> Result<i64, String> {
    let json = get_user_property(path, property)?;
    parse_int_property(&json, property)
}

/// Der Anmeldename des eigenen Prozesses: erst `id -un` über den
/// vertrauenswürdigen absoluten Pfad (getuid-basiert, nicht durch $USER
/// spoofbar), dann die Umgebungsvariable $USER wie in der alten App.
fn current_login_name() -> Result<String, String> {
    if let Some(id) = trusted_executable("id") {
        if let Ok(output) = run(&id, &["-un"], READ_TIMEOUT) {
            let name = output.stdout.trim();
            if output.success && !name.is_empty() {
                return Ok(name.to_owned());
            }
        }
    }
    match env::var("USER") {
        Ok(user) if !user.is_empty() => Ok(user),
        _ => Err("Der eigene Anmeldename ist nicht ermittelbar (id -un und $USER schlagen fehl)".to_owned()),
    }
}

/// Der Objektpfad des eigenen Kontos (nur lesend).
fn own_user_path() -> Result<String, String> {
    let login = current_login_name()?;
    find_user_by_name(&login)
}

/// Liest einen Benutzer mit Einzelfehlern weiter (wie die alte App, die pro
/// Property nur qWarning loggte): fehlende Werte bleiben auf dem Standard,
/// die Fehler landen in `errors`.
fn read_user_resilient(path: &str, errors: &mut Vec<String>) -> OtherUser {
    let mut user = OtherUser::default();
    match get_string_property(path, "UserName") {
        Ok(value) => user.login_name = value,
        Err(error) => errors.push(format!("UserName von {path}: {error}")),
    }
    match get_string_property(path, "RealName") {
        Ok(value) => user.real_name = value,
        Err(error) => errors.push(format!("RealName von {path}: {error}")),
    }
    match get_int_property(path, "AccountType") {
        Ok(value) => user.administrator = account_type_is_administrator(value),
        Err(error) => errors.push(format!("AccountType von {path}: {error}")),
    }
    user
}

impl AccountsState {
    /// Liest den gesamten Zustand frisch ein (nur lesend).
    pub fn load() -> Self {
        let mut state = Self::default();
        state.refresh();
        state
    }

    /// Port von `Accounts::refresh`: eigenes Konto über FindUserByName,
    /// danach ListCachedUsers ohne das eigene Konto. Einzelfehler werden
    /// gesammelt, statt den ganzen Lesevorgang abzubrechen.
    pub fn refresh(&mut self) {
        self.errors.clear();
        self.ready = false;
        self.login_name.clear();
        self.real_name.clear();
        self.administrator = false;
        self.others.clear();

        let login = match current_login_name() {
            Ok(login) => login,
            Err(error) => {
                self.errors.push(error);
                return;
            }
        };
        let path = match find_user_by_name(&login) {
            Ok(path) => path,
            Err(error) => {
                self.errors.push(format!("Kein Konto für {login}: {error}"));
                return;
            }
        };

        let me = read_user_resilient(&path, &mut self.errors);
        self.login_name = me.login_name;
        self.real_name = me.real_name;
        self.administrator = me.administrator;
        self.ready = true;

        match list_cached_users() {
            Ok(paths) => {
                for other_path in paths {
                    if other_path == path {
                        continue;
                    }
                    let user = read_user_resilient(&other_path, &mut self.errors);
                    self.others.push(user);
                }
            }
            Err(error) => self.errors.push(format!("ListCachedUsers: {error}")),
        }
    }
}

// ---------------------------------------------------------------------------
// Reine Parser für die busctl-JSON-Antworten
// ---------------------------------------------------------------------------

/// Die Wurzel einer busctl-JSON-Antwort mit erwarteter Signatur: das
/// `data` des Wurzelobjekts als eigener Wert.
fn typed_root(json: &str, expected: &str, what: &str) -> Result<Value, String> {
    let root: Value =
        serde_json::from_str(json).map_err(|error| format!("{what}: ungültiges JSON: {error}"))?;
    let object = root
        .as_object()
        .ok_or_else(|| format!("{what}: kein JSON-Objekt"))?;
    let actual = object
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{what}: \"type\" fehlt"))?;
    if actual != expected {
        return Err(format!("{what}: Signatur \"{actual}\" statt \"{expected}\""));
    }
    object
        .get("data")
        .cloned()
        .ok_or_else(|| format!("{what}: \"data\" fehlt"))
}

/// `get-property` eines Strings: `{"type":"s","data":"…"}`.
fn parse_string_property(json: &str, what: &str) -> Result<String, String> {
    typed_root(json, "s", what)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("{what}: kein String-Wert"))
}

/// `get-property` einer Ganzzahl: `{"type":"i","data":1}`.
fn parse_int_property(json: &str, what: &str) -> Result<i64, String> {
    typed_root(json, "i", what)?
        .as_i64()
        .ok_or_else(|| format!("{what}: kein ganzzahliger Wert"))
}

/// Methodenantwort mit einem Objektpfad: `{"type":"o","data":["/…"]}` —
/// data ist bei `call` immer die Liste der Rückgabewerte.
fn parse_object_path_reply(json: &str, what: &str) -> Result<String, String> {
    let data = typed_root(json, "o", what)?;
    let values = data
        .as_array()
        .ok_or_else(|| format!("{what}: data ist keine Liste"))?;
    values
        .first()
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("{what}: kein Objektpfad in der Antwort"))
}

/// Methodenantwort mit einer Objektpfad-Liste:
/// `{"type":"ao","data":[["/…", …]]}` (die äußere Liste sind die
/// Rückgabewerte, die innere die Pfade).
fn parse_object_path_array_reply(json: &str, what: &str) -> Result<Vec<String>, String> {
    let data = typed_root(json, "ao", what)?;
    let values = data
        .as_array()
        .ok_or_else(|| format!("{what}: data ist keine Liste"))?;
    let list = values
        .first()
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{what}: keine Pfadliste in der Antwort"))?;
    list.iter()
        .map(|entry| {
            entry
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("{what}: ungültiger Pfad-Eintrag"))
        })
        .collect()
}

/// AccountType 1 ist Administrator, alles andere (0, unbekannt) nicht —
/// wie die alte App (`.toInt() == 1`).
fn account_type_is_administrator(account_type: i64) -> bool {
    account_type == ACCOUNT_TYPE_ADMINISTRATOR
}

/// Formal gültiger AccountsService-Benutzerpfad:
/// `/org/freedesktop/Accounts/User<uid>` mit rein numerischer uid.
fn valid_user_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("/org/freedesktop/Accounts/User") else {
        return false;
    };
    !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
}

// ---------------------------------------------------------------------------
// Reine Validierung (getestet, ohne Prozessstart)
// ---------------------------------------------------------------------------

/// Validiert einen Anmeldenamen für `create_user`: getrimmt, 1–32 Zeichen,
/// nach useradd(8) `[a-z_][a-z0-9_-]*` mit optional abschließendem `$`.
/// Gibt den getrimmten Namen zurück.
pub fn validate_login_name(login: &str) -> Result<String, String> {
    let clean = login.trim();
    if clean.is_empty() {
        return Err("Ein Anmeldename ist nötig".to_owned());
    }
    if clean.chars().count() > 32 {
        return Err(format!(
            "Der Anmeldename ist zu lang (höchstens 32 Zeichen): {clean:?}"
        ));
    }
    let body = clean.strip_suffix('$').unwrap_or(clean);
    let mut chars = body.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() || first == '_' => {}
        _ => {
            return Err(format!(
                "Der Anmeldename muss mit a–z oder _ beginnen: {clean:?}"
            ));
        }
    }
    if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-') {
        return Err(format!(
            "Der Anmeldename enthält ungültige Zeichen (erlaubt: a–z, 0–9, _, -): {clean:?}"
        ));
    }
    Ok(clean.to_owned())
}

/// Validiert einen echten Namen (RealName): getrimmt, höchstens 256
/// Zeichen, ohne Doppelpunkt (Feldtrenner in /etc/passwd) und ohne
/// Steuerzeichen. Bei `allow_empty = false` ist leer ein Fehler (für
/// `set_real_name`); `create_user` erlaubt einen leeren Namen.
/// Gibt den getrimmten Namen zurück.
pub fn validate_real_name(name: &str, allow_empty: bool) -> Result<String, String> {
    let clean = name.trim();
    if clean.is_empty() {
        return if allow_empty {
            Ok(String::new())
        } else {
            Err("Ein Name ist nötig".to_owned())
        };
    }
    if clean.chars().count() > 256 {
        return Err("Der Name ist zu lang (höchstens 256 Zeichen)".to_owned());
    }
    if clean.contains(':') {
        return Err("Der Name darf keinen Doppelpunkt enthalten".to_owned());
    }
    if clean.chars().any(|c| c.is_control()) {
        return Err("Der Name darf keine Steuerzeichen enthalten".to_owned());
    }
    Ok(clean.to_owned())
}

/// Validiert ein neues Passwort: nicht leer, höchstens 512 Zeichen.
/// Die Fehlermeldungen enthalten niemals das Passwort selbst.
fn validate_password(password: &str) -> Result<(), String> {
    if password.is_empty() {
        return Err("Das Passwort ist leer".to_owned());
    }
    if password.chars().count() > 512 {
        return Err("Das Passwort ist zu lang (höchstens 512 Zeichen)".to_owned());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Privilegierte Aufrufe (nur Code, nie ausgeführt; sudo -n, kein polkit)
// ---------------------------------------------------------------------------

/// Prüft, ob `sudo -n` passwortlos funktioniert; dabei wird ein absolut
/// aufgelöstes `true` benutzt und stdin ist null (Port aus updates.rs).
fn sudo_passwordless(sudo: &str) -> Result<bool, String> {
    let true_program = trusted_executable("true").ok_or_else(|| {
        "Kein vertrauenswürdiges root-eigenes true für die sudo -n-Prüfung gefunden".to_owned()
    })?;
    run(sudo, &["-n", true_program.as_str()], READ_TIMEOUT)
        .map(|output| output.success)
        .map_err(|error| format!("sudo -n zur Passwortprüfung konnte nicht gestartet werden: {error}"))
}

/// Baut `sudo -n <busctl> --system --json=short <args>` aus bereits
/// geprüften absoluten Pfaden. Rein gehalten, damit es getestet werden
/// kann; kein interaktives polkit, kein pkexec.
fn privileged_argv(sudo: &str, busctl: &str, args: &[String]) -> Vec<String> {
    let mut argv = vec![
        sudo.to_owned(),
        "-n".to_owned(),
        busctl.to_owned(),
        "--system".to_owned(),
        "--json=short".to_owned(),
    ];
    argv.extend(args.iter().cloned());
    argv
}

/// Löst sudo und busctl vertrauenswürdig auf, prüft `sudo -n` und baut das
/// vollständige argv für einen privilegierten busctl-Aufruf.
fn privileged_busctl_argv(args: &[String]) -> Result<Vec<String>, String> {
    let busctl = trusted_executable("busctl")
        .ok_or_else(|| "Kein vertrauenswürdiges root-eigenes busctl gefunden".to_owned())?;
    let sudo = trusted_executable("sudo").ok_or_else(|| {
        "Kein vertrauenswürdiges root-eigenes sudo gefunden; privilegierte Aktionen benötigen sudo -n"
            .to_owned()
    })?;
    if !sudo_passwordless(&sudo)? {
        return Err(
            "sudo -n ist nicht passwortlos verfügbar; die Aktion wurde nicht ausgeführt".to_owned(),
        );
    }
    Ok(privileged_argv(&sudo, &busctl, args))
}

/// Führt einen privilegierten busctl-Aufruf aus und liefert stdout. Die
/// Fehlermeldung enthält weder argv noch sonst etwas Sensibles.
fn run_privileged_busctl(args: &[String], timeout: Duration) -> Result<String, String> {
    let argv = privileged_busctl_argv(args)?;
    let output = run(&argv[0], &argv[1..], timeout)?;
    if !output.success {
        let detail = output.stderr.trim();
        return Err(if detail.is_empty() {
            format!("Privilegierter busctl-Aufruf fehlgeschlagen (Status {})", output.code)
        } else {
            format!("Privilegierter busctl-Aufruf: {detail}")
        });
    }
    Ok(output.stdout)
}

/// Die Begründung, warum SetPassword über busctl nicht sicher möglich ist.
/// Rein und statisch, damit sie getestet werden kann, ohne etwas
/// auszuführen; sie enthält niemals Passwortdaten.
fn password_set_unsupported_message() -> String {
    "Passwort ändern wird über diesen Pfad nicht unterstützt: busctl kann \
     Methodenargumente nicht über stdin entgegennehmen, und das Passwort darf \
     nicht in argv oder Logs landen. Interaktives polkit/pkexec ist nicht \
     vorgesehen."
        .to_owned()
}

// ---------------------------------------------------------------------------
// Schreibende Funktionen (nur Code, während der Entwicklung nie ausgeführt)
// ---------------------------------------------------------------------------

/// Code only — wird während der Entwicklung nie ausgeführt.
///
/// Validiert den Namen, ruft `SetRealName` am eigenen Benutzer-Objekt über
/// `sudo -n <absolutes busctl>` auf (kein interaktives polkit, kein pkexec)
/// und liest `RealName` zur Verifikation zurück.
pub fn set_real_name(name: &str) -> Result<(), String> {
    let clean = validate_real_name(name, false)?;
    let path = own_user_path()?;
    let args = vec![
        "--timeout=30".to_owned(),
        "call".to_owned(),
        BUS_NAME.to_owned(),
        path.clone(),
        USER_INTERFACE.to_owned(),
        "SetRealName".to_owned(),
        "s".to_owned(),
        clean.clone(),
    ];
    run_privileged_busctl(&args, WRITE_TIMEOUT)?;
    let actual = get_string_property(&path, "RealName")?;
    if actual == clean {
        Ok(())
    } else {
        Err(format!(
            "Der Name wurde nicht übernommen (gelesen: {actual:?}, gewünscht: {clean:?})"
        ))
    }
}

/// Code only — wird während der Entwicklung nie ausgeführt und kann aktuell
/// nichts ausführen: nach der Validierung kommt immer der
/// „nicht unterstützt"-Fehler zurück.
///
/// `busctl call` nimmt Methodenargumente ausschließlich über argv entgegen;
/// einen stdin-Mechanismus gibt es nicht (live geprüft: `busctl --help`,
/// systemd 263). Das Passwort in argv zu stellen würde es in der
/// Prozessliste sichtbar machen; interaktives polkit/pkexec ist
/// ausgeschlossen. Deshalb bricht diese Funktion mit einem ausdrücklichen
/// Fehler ab — das Passwort erscheint weder in argv noch in Logs noch in
/// der Fehlermeldung.
pub fn set_password(password: &str) -> Result<(), String> {
    validate_password(password)?;
    Err(password_set_unsupported_message())
}

/// Code only — wird während der Entwicklung nie ausgeführt.
///
/// Validiert Login und Namen. Soll ein Passwort gesetzt werden, bricht die
/// Funktion mit dem „nicht unterstützt"-Fehler ab, BEVOR ein Konto
/// angelegt wird (es soll nie ein Konto ohne das gewünschte Passwort
/// entstehen; das Passwort erscheint nicht in der Meldung). Ohne Passwort
/// wird `CreateUser` über `sudo -n <absolutes busctl>` aufgerufen und das
/// neue Konto danach per `FindUserByName` zurückgelesen und verifiziert
/// (Name und Administrator-Flag), wie in fixes/worktree nach dem Commit
/// den frischen Stand zu zeigen, statt ein Duplikat zu riskieren.
pub fn create_user(
    login_name: &str,
    real_name: &str,
    password: &str,
    administrator: bool,
) -> Result<(), String> {
    let login = validate_login_name(login_name)?;
    let real = validate_real_name(real_name, true)?;
    if !password.is_empty() {
        validate_password(password)?;
        return Err(format!(
            "{} Das Konto wurde nicht angelegt.",
            password_set_unsupported_message()
        ));
    }
    let account_type = if administrator {
        ACCOUNT_TYPE_ADMINISTRATOR
    } else {
        0
    };
    let args = vec![
        "--timeout=30".to_owned(),
        "call".to_owned(),
        BUS_NAME.to_owned(),
        ROOT_PATH.to_owned(),
        ACCOUNTS_INTERFACE.to_owned(),
        "CreateUser".to_owned(),
        "ssi".to_owned(),
        login.clone(),
        real.clone(),
        account_type.to_string(),
    ];
    // Ein Fehler kann nach serverseitigem Commit mehrdeutig sein
    // (fixes/worktree): lesen, ob das Konto doch existiert, damit kein
    // blindes Duplikat angelegt wird.
    let reply = match run_privileged_busctl(&args, WRITE_TIMEOUT) {
        Ok(reply) => reply,
        Err(error) => {
            return match find_user_by_name(&login) {
                Ok(_) => Err(format!(
                    "CreateUser meldete einen Fehler, aber das Konto {login} existiert inzwischen: {error}. Bitte die Benutzerliste prüfen, bevor es erneut versucht wird."
                )),
                Err(_) => Err(format!("CreateUser fehlgeschlagen: {error}")),
            };
        }
    };
    let path = parse_object_path_reply(&reply, "CreateUser")?;
    if path.is_empty() || !valid_user_path(&path) {
        // CreateUser kann serverseitig schon committed haben: frisch lesen,
        // statt blind zu wiederholen (Port aus fixes/worktree).
        return Err(format!(
            "CreateUser lieferte keinen gültigen Objektpfad ({path:?}); bitte die Benutzerliste prüfen, bevor es erneut versucht wird"
        ));
    }
    let found = find_user_by_name(&login).map_err(|error| {
        format!("Das Konto {login} wurde vermutlich angelegt, aber nicht zurückgelesen: {error}")
    })?;
    let actual_real = get_string_property(&found, "RealName")?;
    let actual_admin = account_type_is_administrator(get_int_property(&found, "AccountType")?);
    if actual_real == real && actual_admin == administrator {
        Ok(())
    } else {
        Err(format!(
            "Das Konto {login} wurde angelegt, aber die Werte weichen ab (Name gelesen: {actual_real:?}, Administrator gelesen: {actual_admin})"
        ))
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // -- Validierung: Anmeldename -----------------------------------------

    #[test]
    fn accepts_valid_login_names() {
        for (input, expected) in [
            ("anna", "anna"),
            ("a", "a"),
            ("_service", "_service"),
            ("user-1", "user-1"),
            ("a1_b-c", "a1_b-c"),
            ("name$", "name$"),
            ("  anna  ", "anna"), // getrimmt
        ] {
            assert_eq!(
                validate_login_name(input).as_deref(),
                Ok(expected),
                "Eingabe: {input:?}"
            );
        }
    }

    #[test]
    fn rejects_invalid_login_names() {
        for input in [
            "",
            "   ",
            "Anna",      // Großbuchstabe
            "1anna",     // Ziffer am Anfang
            "-anna",     // Bindestrich am Anfang
            "ann a",     // Leerzeichen
            "anna:bb",   // Doppelpunkt
            "ann$a",     // $ nicht am Ende
            "a$$",       // doppeltes $
            "$",         // nur $
            "a\0b",      // NUL
        ] {
            assert!(
                validate_login_name(input).is_err(),
                "Eingabe wurde nicht abgelehnt: {input:?}"
            );
        }
        let long = "a".repeat(33);
        assert!(validate_login_name(&long).is_err(), "33 Zeichen");
        assert_eq!(validate_login_name(&"a".repeat(32)).as_deref(), Ok("a".repeat(32).as_str()));
    }

    // -- Validierung: echter Name ------------------------------------------

    #[test]
    fn validates_real_names() {
        assert_eq!(
            validate_real_name("  Anna Müller  ", false).as_deref(),
            Ok("Anna Müller")
        );
        assert_eq!(validate_real_name("", true).as_deref(), Ok(""));
        assert_eq!(validate_real_name("   ", true).as_deref(), Ok(""));
        assert!(validate_real_name("", false).is_err());
        assert!(validate_real_name("   ", false).is_err());
        assert!(validate_real_name("Anna: Müller", true).is_err(), "Doppelpunkt");
        assert!(validate_real_name("Anna\nMüller", true).is_err(), "Steuerzeichen");
        assert!(validate_real_name("Anna\tMüller", true).is_err(), "Tab");
        let long = "a".repeat(257);
        assert!(validate_real_name(&long, true).is_err(), "257 Zeichen");
        assert!(validate_real_name(&"a".repeat(256), true).is_ok(), "256 Zeichen");
    }

    // -- Validierung: Passwort (niemals in Meldungen) ----------------------

    #[test]
    fn password_validation_never_echoes_the_password() {
        assert!(validate_password("").is_err());
        assert!(validate_password("x").is_ok());
        // Canary: eine Fehlermeldung darf das Passwort nicht enthalten.
        let canary = format!("Canary-{}", "z".repeat(600));
        let error = validate_password(&canary).unwrap_err();
        assert!(!error.contains("Canary"), "Meldung enthält das Passwort: {error}");
        assert!(!error.contains(&"z".repeat(600)));
        let unsupported = password_set_unsupported_message();
        assert!(!unsupported.contains("Canary"));
        assert!(unsupported.contains("nicht unterstützt"));
    }

    // -- Parser: live aufgenommene busctl-JSON-Formen ----------------------

    #[test]
    fn parses_string_property() {
        // Live: get-property … UserName / RealName
        assert_eq!(
            parse_string_property("{\"type\":\"s\",\"data\":\"d4nny_143\"}", "UserName").as_deref(),
            Ok("d4nny_143")
        );
        assert_eq!(
            parse_string_property("{\"type\":\"s\",\"data\":\"\"}", "RealName").as_deref(),
            Ok("")
        );
        assert!(parse_string_property("{\"type\":\"i\",\"data\":1}", "UserName").is_err());
        assert!(parse_string_property("kein json", "UserName").is_err());
        assert!(parse_string_property("{\"type\":\"s\"}", "UserName").is_err());
        assert!(parse_string_property("{\"data\":\"x\"}", "UserName").is_err());
        assert!(parse_string_property("[1,2]", "UserName").is_err());
    }

    #[test]
    fn parses_int_property() {
        // Live: get-property … AccountType
        assert_eq!(parse_int_property("{\"type\":\"i\",\"data\":1}", "AccountType").ok(), Some(1));
        assert_eq!(parse_int_property("{\"type\":\"i\",\"data\":0}", "AccountType").ok(), Some(0));
        assert!(parse_int_property("{\"type\":\"s\",\"data\":\"1\"}", "AccountType").is_err());
        assert!(parse_int_property("{\"type\":\"i\",\"data\":\"eins\"}", "AccountType").is_err());
        assert!(parse_int_property("", "AccountType").is_err());
    }

    #[test]
    fn parses_object_path_reply() {
        // Live: call … FindUserByName s <login>
        assert_eq!(
            parse_object_path_reply(
                "{\"type\":\"o\",\"data\":[\"/org/freedesktop/Accounts/User1000\"]}",
                "FindUserByName"
            )
            .as_deref(),
            Ok("/org/freedesktop/Accounts/User1000")
        );
        assert!(
            parse_object_path_reply("{\"type\":\"o\",\"data\":[]}", "FindUserByName").is_err(),
            "leere Rückgabeliste"
        );
        assert!(
            parse_object_path_reply("{\"type\":\"ao\",\"data\":[[]]}", "FindUserByName").is_err(),
            "falsche Signatur"
        );
    }

    #[test]
    fn parses_object_path_array_reply() {
        // Live: call … ListCachedUsers
        assert_eq!(
            parse_object_path_array_reply(
                "{\"type\":\"ao\",\"data\":[[\"/org/freedesktop/Accounts/User1000\"]]}",
                "ListCachedUsers"
            )
            .ok()
            .as_deref(),
            Some(&["/org/freedesktop/Accounts/User1000".to_owned()][..])
        );
        assert_eq!(
            parse_object_path_array_reply(
                "{\"type\":\"ao\",\"data\":[[\"/org/freedesktop/Accounts/User1000\",\"/org/freedesktop/Accounts/User1001\"]]}",
                "ListCachedUsers"
            )
            .ok()
            .as_deref(),
            Some(
                &[
                    "/org/freedesktop/Accounts/User1000".to_owned(),
                    "/org/freedesktop/Accounts/User1001".to_owned()
                ][..]
            )
        );
        assert_eq!(
            parse_object_path_array_reply("{\"type\":\"ao\",\"data\":[[]]}", "ListCachedUsers")
                .ok()
                .as_deref(),
            Some(&[][..]),
            "leere Benutzerliste ist kein Fehler"
        );
        assert!(parse_object_path_array_reply("{\"type\":\"ao\",\"data\":[]}", "ListCachedUsers").is_err());
        assert!(
            parse_object_path_array_reply("{\"type\":\"ao\",\"data\":[[1]]}", "ListCachedUsers").is_err()
        );
    }

    // -- Reine Entscheidungen ----------------------------------------------

    #[test]
    fn account_type_mapping_matches_old_app() {
        assert!(account_type_is_administrator(1));
        assert!(!account_type_is_administrator(0));
        assert!(!account_type_is_administrator(2));
        assert!(!account_type_is_administrator(-1));
    }

    #[test]
    fn user_path_validation() {
        assert!(valid_user_path("/org/freedesktop/Accounts/User1000"));
        assert!(valid_user_path("/org/freedesktop/Accounts/User0"));
        assert!(!valid_user_path("/org/freedesktop/Accounts/User"));
        assert!(!valid_user_path("/org/freedesktop/Accounts/Userabc"));
        assert!(!valid_user_path("/org/freedesktop/Accounts/User1000/extra"));
        assert!(!valid_user_path("/org/freedesktop/Accounts"));
        assert!(!valid_user_path(""));
    }

    #[test]
    fn trusted_meta_decisions() {
        assert!(trusted_file_meta(true, 0, 0o755));
        assert!(!trusted_file_meta(true, 1000, 0o755), "nicht root-eigen");
        assert!(!trusted_file_meta(true, 0, 0o644), "ohne Execute-Bit");
        assert!(!trusted_file_meta(false, 0, 0o755), "keine reguläre Datei");
        assert!(trusted_dir_meta(true, 0, 0o755));
        assert!(!trusted_dir_meta(true, 0, 0o775), "gruppen-schreibbar");
        assert!(!trusted_dir_meta(true, 0, 0o707), "andere-schreibbar");
        assert!(!trusted_dir_meta(true, 1000, 0o755), "nicht root-eigen");
        assert!(!trusted_dir_meta(false, 0, 0o755), "kein Verzeichnis");
    }

    #[test]
    fn trusted_executable_rejects_untrusted_names() {
        // Wie network.rs: absolute Pfade sind erlaubt, wenn Datei und alle
        // Elternverzeichnisse vertrauenswürdig sind; relative Pfade, leere
        // Namen, NUL und nicht Auffindbares werden abgelehnt.
        assert!(trusted_executable("").is_none());
        assert!(trusted_executable("busctl\0").is_none());
        assert!(trusted_executable("./busctl").is_none(), "relativer Pfad");
        assert!(trusted_executable("../busctl").is_none(), "relativer Pfad");
        assert!(trusted_executable("/nonexistent/busctl").is_none());
        assert!(trusted_executable("definitely-not-installed-xyz").is_none());
    }

    #[test]
    fn privileged_argv_is_absolute_and_non_interactive() {
        let args = vec![
            "--timeout=30".to_owned(),
            "call".to_owned(),
            BUS_NAME.to_owned(),
            ROOT_PATH.to_owned(),
            ACCOUNTS_INTERFACE.to_owned(),
            "CreateUser".to_owned(),
            "ssi".to_owned(),
            "anna".to_owned(),
            "Anna".to_owned(),
            "1".to_owned(),
        ];
        let argv = privileged_argv("/usr/bin/sudo", "/usr/bin/busctl", &args);
        assert_eq!(
            argv,
            vec![
                "/usr/bin/sudo",
                "-n",
                "/usr/bin/busctl",
                "--system",
                "--json=short",
                "--timeout=30",
                "call",
                BUS_NAME,
                ROOT_PATH,
                ACCOUNTS_INTERFACE,
                "CreateUser",
                "ssi",
                "anna",
                "Anna",
                "1",
            ]
        );
        assert!(Path::new(&argv[0]).is_absolute());
        assert!(Path::new(&argv[2]).is_absolute());
        assert!(!argv.iter().any(|arg| arg.contains("pkexec")));
        assert!(
            !argv
                .iter()
                .any(|arg| arg.contains("allow-interactive-authorization")),
            "kein interaktives polkit"
        );
    }

    // -- Live-Smoke-Test (nur lesend, explizit aufzurufen) -----------------

    /// Nur lesend: liest das eigene Konto und die zwischengespeicherten
    /// Benutzer über den System-Bus. Läuft nicht im Standard-Testlauf:
    /// `cargo test -- --ignored live_read_current_user_smoke`.
    #[test]
    #[ignore]
    fn live_read_current_user_smoke() {
        let state = AccountsState::load();
        assert!(state.ready, "Eigenes Konto nicht lesbar: {:?}", state.errors);
        assert!(!state.login_name.is_empty(), "login_name ist leer");
        assert!(
            state.others.iter().all(|other| other.login_name != state.login_name),
            "das eigene Konto darf nicht in others auftauchen"
        );
        println!(
            "login={:?} real={:?} admin={} others={} errors={:?}",
            state.login_name,
            state.real_name,
            state.administrator,
            state.others.len(),
            state.errors
        );
    }
}
