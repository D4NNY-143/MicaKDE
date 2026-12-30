//! datetime.rs — Port of `settings/src/datetime.cpp`/`.h` and
//! `qml/pages/DateTimePage.qml` (Mica Settings, "Time & language > Date & time",
//! backed by systemd-timedated).
//!
//! Read behavior (executed on demand, all read-only):
//!   - `busctl get-property org.freedesktop.timedate1 /org/freedesktop/timedate1
//!     org.freedesktop.timedate1 Timezone|NTP|CanNTP` on the system bus, via the
//!     trusted root-owned absolute busctl path (port of `privileged.h`), with a
//!     5 s timeout and honest error strings.
//!   - Timezone fallback when the property is empty/unreadable (port of
//!     `QTimeZone::systemTimeZoneId()`): `/etc/timezone`, then the
//!     `/etc/localtime` symlink target below `/usr/share/zoneinfo`.
//!   - Available zones: recursive walk of `/usr/share/zoneinfo` with the C++
//!     filter (only "Continent/City" names; no `Etc/`, `SystemV/`, `posix/`,
//!     `right/`), each zone's current UTC offset parsed from its TZif file
//!     (pure Rust, no chrono) and rendered as `"(UTC+01:00) Europe/Berlin"`.
//!
//! Write methods exist as code only and were never executed during development:
//!   - `set_ntp(on)`       -> `sudo -n <trusted busctl> call … SetNTP bb <on> false`
//!   - `set_timezone(zone)` -> `sudo -n <trusted busctl> call … SetTimezone sb <zone> false`
//!     (zone validated against the read list and against option injection first)
//!   Both read the property back afterwards and verify the new value.
//!
//! Safety notes:
//!   - No shell is involved anywhere; every argument is passed directly to the
//!     process, so no argument injection is possible. Zone names are additionally
//!     validated (`valid_zone_name`) and must be members of the read list.
//!   - Writes resolve `busctl` and `sudo` to root-owned files in root-owned, not
//!     group/other-writable directory chains (port of `privileged.h`, same as
//!     `network.rs`) and run them via `sudo -n`. `-n` means sudo never prompts:
//!     if passwordless sudo is not configured, the write fails with an error.
//!     The D-Bus call passes interactive=false, so timedated/polkit cannot open
//!     an interactive authorization prompt either; running as root, polkit
//!     authorizes implicitly. There is deliberately no pkexec fallback.
//!   - Reads need no privileges (timedate1 properties are world-readable) and
//!     never use sudo.
//!
//! Limitations:
//!   - TZif offsets are computed from the explicit transition table. For
//!     timestamps after the last stored transition the last known offset is
//!     returned (the POSIX footer string of TZif v2+ is not evaluated). For
//!     "now" this is exact on current tzdata (transitions run past 2037).
//!   - Like the C++ original, `format_utc_offset` drops sub-minute parts of
//!     historical LMT offsets.
//!   - The zone list comes from `/usr/share/zoneinfo` (like `QTimeZone::
//!     availableTimeZoneIds()`), not from `timedatectl list-timezones`; the
//!     latter also lists `Etc/*` and legacy top-level names the C++ filter
//!     excludes (518 vs. 598 entries on this machine).

#![allow(dead_code)] // Complete backend API; the UI integrates it in page waves.

use std::{
    fs,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const TIMEDATE1_SERVICE: &str = "org.freedesktop.timedate1";
const TIMEDATE1_PATH: &str = "/org/freedesktop/timedate1";
const TIMEDATE1_INTERFACE: &str = "org.freedesktop.timedate1";

const ZONEINFO_ROOT: &str = "/usr/share/zoneinfo";

const TIMEOUT_CMD: Duration = Duration::from_secs(5);
const TIMEOUT_ACTION: Duration = Duration::from_secs(30);

// ---------------------------------------------------------------------------
// Command execution (std only, timeouts, no panics; same pattern as network.rs)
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

fn run(program: &str, args: &[&str], timeout: Duration) -> Result<CommandOutput, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    let mut child = command
        .spawn()
        .map_err(|error| format!("{program} konnte nicht gestartet werden: {error}"))?;

    // Drain both pipes on separate threads so a chatty child can never
    // deadlock against a full pipe buffer while we poll for the exit status.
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

/// Self-contained error text: the command line plus stderr (or the exit
/// status when stderr is empty).
fn command_error(program: &str, args: &[&str], output: &CommandOutput) -> String {
    let detail = output.stderr.trim();
    if detail.is_empty() {
        format!("{program} {}: Exitstatus {}", args.join(" "), output.code)
    } else {
        format!("{program} {}: {detail}", args.join(" "))
    }
}

/// Strict capture: non-zero exit is an error.
fn capture(program: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
    let output = run(program, args, timeout)?;
    if !output.success {
        return Err(command_error(program, args, &output));
    }
    Ok(output.stdout)
}

// ---------------------------------------------------------------------------
// Trusted executables (port of settings/src/privileged.h, same as network.rs)
// ---------------------------------------------------------------------------

/// Pure decision: a trusted executable is a root-owned regular file with any
/// execute bit set.
fn trusted_file_meta(is_file: bool, uid: u32, mode: u32) -> bool {
    is_file && uid == 0 && mode & 0o111 != 0
}

/// Pure decision: every parent directory must be root-owned and not writable
/// by group or others (WriteGroup | WriteOther = 0o022).
fn trusted_dir_meta(is_dir: bool, uid: u32, mode: u32) -> bool {
    is_dir && uid == 0 && mode & 0o022 == 0
}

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
// busctl output parsers (pure)
// ---------------------------------------------------------------------------

/// Parse `busctl get-property` string output: `s "Europe/Berlin"`.
/// Handles the `\"` and `\\` escapes busctl prints inside strings.
pub fn parse_busctl_string(output: &str) -> Result<String, String> {
    let output = output.trim();
    let Some(rest) = output.strip_prefix('s') else {
        return Err(format!("unerwartete busctl-Antwort (erwartet s \"…\"): {output}"));
    };
    let rest = rest.strip_prefix(' ').ok_or_else(|| format!("busctl-Antwort ohne Wert: {output}"))?;
    if rest.len() < 2 || !rest.starts_with('"') || !rest.ends_with('"') {
        return Err(format!("ungültige busctl-String-Antwort: {output}"));
    }
    let inner = &rest[1..rest.len() - 1];
    let mut value = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('"') => value.push('"'),
                Some('\\') => value.push('\\'),
                Some(other) => return Err(format!("ungültige Escape-Sequenz \\{other} in: {output}")),
                None => return Err(format!("ungültige Escape-Sequenz am Ende in: {output}")),
            }
        } else {
            value.push(ch);
        }
    }
    Ok(value)
}

/// Parse `busctl get-property` boolean output: `b true` / `b false`.
pub fn parse_busctl_bool(output: &str) -> Result<bool, String> {
    let output = output.trim();
    let mut parts = output.split_whitespace();
    let ty = parts.next().ok_or_else(|| "leere busctl-Antwort".to_string())?;
    let value = parts
        .next()
        .ok_or_else(|| format!("busctl-Antwort ohne Wert: {output}"))?;
    if parts.next().is_some() {
        return Err(format!("unerwartete zusätzliche Tokens in: {output}"));
    }
    if ty != "b" {
        return Err(format!("unerwarteter busctl-Typ {ty} (erwartet b)"));
    }
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(format!("ungültiger busctl-Bool: {value}")),
    }
}

// ---------------------------------------------------------------------------
// timedate1 property reads (system bus, trusted absolute busctl, read-only)
// ---------------------------------------------------------------------------

fn busctl_get_property(property: &str) -> Result<String, String> {
    let busctl = trusted_executable("busctl")
        .ok_or_else(|| "busctl wurde nicht als vertrauenswürdiges Programm gefunden".to_string())?;
    capture(
        &busctl,
        &[
            "get-property",
            TIMEDATE1_SERVICE,
            TIMEDATE1_PATH,
            TIMEDATE1_INTERFACE,
            property,
        ],
        TIMEOUT_CMD,
    )
}

fn read_timezone_property() -> Result<String, String> {
    parse_busctl_string(&busctl_get_property("Timezone")?)
}

fn read_ntp_property() -> Result<bool, String> {
    parse_busctl_bool(&busctl_get_property("NTP")?)
}

fn read_can_ntp_property() -> Result<bool, String> {
    parse_busctl_bool(&busctl_get_property("CanNTP")?)
}

/// Port of the `QTimeZone::systemTimeZoneId()` fallback: `/etc/timezone`,
/// then the `/etc/localtime` symlink target below `/usr/share/zoneinfo`.
fn system_timezone_fallback() -> Result<String, String> {
    if let Ok(text) = fs::read_to_string("/etc/timezone") {
        let zone = text.trim();
        if !zone.is_empty() {
            return Ok(zone.to_owned());
        }
    }
    if let Ok(target) = fs::canonicalize("/etc/localtime") {
        let target = target.to_string_lossy();
        if let Some(name) = target.strip_prefix(ZONEINFO_ROOT) {
            let name = name.trim_start_matches('/');
            if !name.is_empty() {
                return Ok(name.to_owned());
            }
        }
    }
    Err("Zeitzone konnte nicht ermittelt werden (weder timedate1 noch /etc/timezone noch /etc/localtime)".into())
}

// ---------------------------------------------------------------------------
// TZif parser (RFC 8536, pure) — replaces QTimeZone::offsetFromUtc
// ---------------------------------------------------------------------------

/// One local-time type record of a TZif file.
#[derive(Clone, Copy, Debug)]
pub struct TtInfo {
    /// UTC offset in seconds.
    pub gmtoff: i32,
    /// Whether this type is daylight saving time.
    pub isdst: bool,
}

/// Parsed TZif transition table (RFC 8536).
#[derive(Clone, Debug)]
pub struct TzifData {
    /// Transition unix times, strictly ascending.
    pub transitions: Vec<i64>,
    /// ttinfo index per transition.
    pub types: Vec<u8>,
    /// Local-time type records.
    pub ttinfos: Vec<TtInfo>,
}

#[derive(Clone, Copy, Debug)]
struct TzifHeader {
    version: u8,
    isutcnt: usize,
    isstdcnt: usize,
    leapcnt: usize,
    timecnt: usize,
    typecnt: usize,
    charcnt: usize,
}

fn be_u32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn parse_tzif_header(bytes: &[u8]) -> Result<TzifHeader, String> {
    if bytes.len() < 44 {
        return Err(format!("TZif-Header zu kurz ({} Bytes)", bytes.len()));
    }
    if &bytes[0..4] != b"TZif" {
        return Err("keine TZif-Datei (Magic fehlt)".into());
    }
    let header = TzifHeader {
        version: bytes[4],
        isutcnt: be_u32(&bytes[20..24]) as usize,
        isstdcnt: be_u32(&bytes[24..28]) as usize,
        leapcnt: be_u32(&bytes[28..32]) as usize,
        timecnt: be_u32(&bytes[32..36]) as usize,
        typecnt: be_u32(&bytes[36..40]) as usize,
        charcnt: be_u32(&bytes[40..44]) as usize,
    };
    // Sanity bounds: type indices are u8, real files have far smaller counts.
    if header.typecnt == 0 || header.typecnt > 256 {
        return Err(format!("TZif typecnt außerhalb des gültigen Bereichs: {}", header.typecnt));
    }
    if header.timecnt > 1_000_000 || header.charcnt > 1_000_000 || header.leapcnt > 10_000 {
        return Err("TZif-Zähler außerhalb des gültigen Bereichs".into());
    }
    Ok(header)
}

/// Size of a TZif body for the given header and transition-time width.
fn tzif_body_len(header: &TzifHeader, time_size: usize) -> usize {
    header.timecnt * time_size            // transition times
        + header.timecnt                  // type indices
        + header.typecnt * 6              // ttinfo records
        + header.charcnt                  // abbreviation chars
        + header.leapcnt * (time_size + 4) // leap second records
        + header.isstdcnt                 // std/wall indicators
        + header.isutcnt                  // ut/local indicators
}

fn parse_tzif_body(bytes: &[u8], header: &TzifHeader, time_size: usize) -> Result<TzifData, String> {
    let needed = tzif_body_len(header, time_size);
    if bytes.len() < needed {
        return Err(format!("TZif-Rumpf zu kurz ({} < {needed} Bytes)", bytes.len()));
    }
    let mut offset = 0;
    let mut transitions = Vec::with_capacity(header.timecnt);
    for _ in 0..header.timecnt {
        let time = if time_size == 8 {
            i64::from_be_bytes(bytes[offset..offset + 8].try_into().expect("slice length checked"))
        } else {
            i32::from_be_bytes(bytes[offset..offset + 4].try_into().expect("slice length checked")) as i64
        };
        transitions.push(time);
        offset += time_size;
    }
    let mut types = Vec::with_capacity(header.timecnt);
    for &index in &bytes[offset..offset + header.timecnt] {
        if index as usize >= header.typecnt {
            return Err(format!("TZif-Typindex {index} außerhalb von typecnt {}", header.typecnt));
        }
        types.push(index);
    }
    offset += header.timecnt;
    let mut ttinfos = Vec::with_capacity(header.typecnt);
    for record in bytes[offset..offset + header.typecnt * 6].chunks_exact(6) {
        ttinfos.push(TtInfo {
            gmtoff: i32::from_be_bytes([record[0], record[1], record[2], record[3]]),
            isdst: record[4] != 0,
        });
    }
    Ok(TzifData { transitions, types, ttinfos })
}

/// Parse a TZif file (version 1, 2, 3 or 4). For version 2+ the 64-bit second
/// body is used, as tzcode does.
pub fn parse_tzif(bytes: &[u8]) -> Result<TzifData, String> {
    let first = parse_tzif_header(bytes)?;
    if first.version >= b'2' {
        let v1_end = 44 + tzif_body_len(&first, 4);
        if bytes.len() < v1_end + 44 {
            return Err("TZif v2+: zweiter Header fehlt".into());
        }
        let second = parse_tzif_header(&bytes[v1_end..])?;
        parse_tzif_body(&bytes[v1_end + 44..], &second, 8)
    } else {
        parse_tzif_body(&bytes[44..], &first, 4)
    }
}

impl TzifData {
    /// UTC offset in seconds at `unix_time`. Before the first transition the
    /// first non-DST type is used (tzcode behavior); after the last transition
    /// the last known offset is returned (the POSIX footer is not evaluated —
    /// see the module limitations).
    pub fn offset_at(&self, unix_time: i64) -> i32 {
        if self.transitions.is_empty() {
            return self.ttinfos[0].gmtoff;
        }
        match self.transitions.binary_search(&unix_time) {
            Ok(index) => self.ttinfos[self.types[index] as usize].gmtoff,
            Err(0) => self
                .ttinfos
                .iter()
                .find(|info| !info.isdst)
                .map(|info| info.gmtoff)
                .unwrap_or(self.ttinfos[0].gmtoff),
            Err(index) => self.ttinfos[self.types[index - 1] as usize].gmtoff,
        }
    }
}

// ---------------------------------------------------------------------------
// Zone list and labels (port of DateTime::timezones / DateTime::describe)
// ---------------------------------------------------------------------------

/// One available timezone with its current UTC offset and display label.
#[derive(Clone, Debug)]
pub struct ZoneEntry {
    /// IANA name, e.g. `"Europe/Berlin"`.
    pub name: String,
    /// Current UTC offset in seconds; `None` when the TZif file could not be parsed.
    pub offset_seconds: Option<i32>,
    /// `"(UTC+01:00) Europe/Berlin"`, or the plain name when no offset is known.
    pub label: String,
}

/// Port of the C++ filter: only "Continent/City" names, like
/// `timedatectl list-timezones`, excluding `Etc/`, `SystemV/`, `posix/`,
/// `right/`.
pub fn filter_zone_name(name: &str) -> bool {
    name.contains('/')
        && !name.starts_with("Etc/")
        && !name.starts_with("SystemV/")
        && !name.starts_with("posix/")
        && !name.starts_with("right/")
}

/// `"+01:00"` / `"-05:30"` for an offset in seconds. Like the C++ original,
/// sub-minute parts are dropped (historical LMT offsets).
pub fn format_utc_offset(offset_seconds: i32) -> String {
    let sign = if offset_seconds < 0 { '-' } else { '+' };
    let abs = offset_seconds.unsigned_abs();
    let hours = abs / 3600;
    let minutes = (abs % 3600) / 60;
    format!("{sign}{hours:02}:{minutes:02}")
}

/// Port of `DateTime::describe`: `"(UTC+01:00) Europe/Berlin"`, with
/// underscores replaced by spaces as in the QML choice list.
pub fn describe_zone(name: &str, offset_seconds: i32) -> String {
    format!("(UTC{}) {}", format_utc_offset(offset_seconds), name.replace('_', " "))
}

fn collect_zone_names(dir: &Path, prefix: &str, out: &mut Vec<String>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|error| format!("{dir:?} konnte nicht gelesen werden: {error}"))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("Verzeichniseintrag in {dir:?} fehlgeschlagen: {error}"))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let relative = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
        if path.is_dir() {
            collect_zone_names(&path, &relative, out)?;
        } else if filter_zone_name(&relative) {
            out.push(relative);
        }
    }
    Ok(())
}

/// All available zones below `root` with their offsets at `now_unix`.
/// Zones whose files are unreadable or not valid TZif are skipped and reported
/// in the returned error list.
fn available_zones_at(root: &Path, now_unix: i64) -> (Vec<ZoneEntry>, Vec<String>) {
    let mut names = Vec::new();
    let mut errors = Vec::new();
    if let Err(error) = collect_zone_names(root, "", &mut names) {
        errors.push(error);
        return (Vec::new(), errors);
    }
    names.sort();
    let mut zones = Vec::with_capacity(names.len());
    for name in names {
        let path = root.join(&name);
        match fs::read(&path)
            .map_err(|error| format!("{path:?} konnte nicht gelesen werden: {error}"))
            .and_then(|bytes| parse_tzif(&bytes).map_err(|error| format!("{name}: {error}")))
        {
            Ok(tzif) => {
                let offset = tzif.offset_at(now_unix);
                zones.push(ZoneEntry {
                    label: describe_zone(&name, offset),
                    name,
                    offset_seconds: Some(offset),
                });
            }
            Err(error) => errors.push(error),
        }
    }
    (zones, errors)
}

/// The filtered available timezone list with `"(UTC±HH:MM)"` labels, offsets
/// computed for the current time.
pub fn available_zones() -> (Vec<ZoneEntry>, Vec<String>) {
    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    available_zones_at(Path::new(ZONEINFO_ROOT), now_unix)
}

// ---------------------------------------------------------------------------
// Zone name validation for writes (pure; option-injection defense)
// ---------------------------------------------------------------------------

/// Strict validation of a timezone name before it is passed as an argument to
/// `busctl call`. Membership in the read list is checked separately in
/// `set_timezone`; this rejects option-injection shapes (`--…`), whitespace,
/// control characters and path tricks. Real zone names match
/// `[A-Za-z0-9_+/-]` and are at most 32 characters long (verified against the
/// local tzdata); the limit below is a generous margin.
pub fn valid_zone_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Leerer Zeitzonenname".into());
    }
    if name.len() > 64 {
        return Err(format!("Zeitzonenname zu lang ({} > 64 Zeichen)", name.len()));
    }
    if name.starts_with('-') || name.starts_with('+') {
        return Err(format!("Zeitzonenname „{name}“ darf nicht mit - oder + beginnen"));
    }
    if !name.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '+' | '/')) {
        return Err(format!("Zeitzonenname „{name}“ enthält ungültige Zeichen"));
    }
    if !name.contains('/') {
        return Err(format!("Zeitzonenname „{name}“ ist kein Continent/City-Name"));
    }
    if name.starts_with('/') || name.ends_with('/') || name.contains("//") {
        return Err(format!("Zeitzonenname „{name}“ hat eine ungültige Struktur"));
    }
    if name.split('/').any(|segment| segment == "." || segment == "..") {
        return Err(format!("Zeitzonenname „{name}“ enthält ungültige Pfadsegmente"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Public read state (port of the DateTime Q_PROPERTYs)
// ---------------------------------------------------------------------------

/// Snapshot of the Date & time page state.
#[derive(Clone, Debug, Default)]
pub struct DateTimeState {
    /// Whether org.freedesktop.timedate1 answered the Timezone property read.
    pub available: bool,
    /// Current timezone name, e.g. `"Europe/Berlin"` (property, else fallback).
    pub timezone: String,
    /// NTP enabled (property `NTP`).
    pub ntp: bool,
    /// Whether a time sync service exists (property `CanNTP`).
    pub can_ntp: bool,
    /// Filtered available zones with `"(UTC±HH:MM)"` labels.
    pub timezones: Vec<ZoneEntry>,
    /// Honest per-item errors; empty when everything read cleanly.
    pub errors: Vec<String>,
}

impl DateTimeState {
    /// Read the whole page state. Never fails wholesale: individual failures
    /// land in `errors` and the remaining fields stay at their defaults.
    pub fn load() -> Self {
        let mut state = Self::default();
        match read_timezone_property() {
            Ok(zone) if !zone.is_empty() => {
                state.available = true;
                state.timezone = zone;
            }
            Ok(_) => {
                // The service answered with an empty property: use the fallback
                // like the C++ original (QTimeZone::systemTimeZoneId()).
                state.available = true;
                match system_timezone_fallback() {
                    Ok(zone) => state.timezone = zone,
                    Err(error) => state.errors.push(error),
                }
            }
            Err(error) => {
                state.errors.push(error);
                if let Ok(zone) = system_timezone_fallback() {
                    state.timezone = zone;
                }
            }
        }
        match read_ntp_property() {
            Ok(ntp) => state.ntp = ntp,
            Err(error) => state.errors.push(error),
        }
        match read_can_ntp_property() {
            Ok(can_ntp) => state.can_ntp = can_ntp,
            Err(error) => state.errors.push(error),
        }
        let (zones, zone_errors) = available_zones();
        state.timezones = zones;
        state.errors.extend(zone_errors);
        state
    }

    /// Display label of the current timezone: the list label when the zone is
    /// in the read list, otherwise the plain name.
    pub fn timezone_label(&self) -> String {
        self.timezones
            .iter()
            .find(|zone| zone.name == self.timezone)
            .map(|zone| zone.label.clone())
            .unwrap_or_else(|| self.timezone.clone())
    }
}

// ---------------------------------------------------------------------------
// Write functions — CODE ONLY, never executed during development.
// ---------------------------------------------------------------------------

/// Resolve the trusted absolute paths of `busctl` and `sudo` for a privileged
/// call. Fails honestly when either is not a root-owned executable in a
/// root-owned directory chain.
fn trusted_write_programs() -> Result<(String, String), String> {
    let busctl = trusted_executable("busctl")
        .ok_or_else(|| "busctl wurde nicht als vertrauenswürdiges Programm gefunden".to_string())?;
    let sudo = trusted_executable("sudo")
        .ok_or_else(|| "sudo wurde nicht als vertrauenswürdiges Programm gefunden".to_string())?;
    Ok((busctl, sudo))
}

/// Set automatic time synchronization (NTP).
///
/// CODE ONLY — never executed during development. Runs
/// `sudo -n <trusted busctl> call org.freedesktop.timedate1 … SetNTP bb <on> false`:
/// `sudo -n` never prompts (it fails instead when a password would be needed),
/// the busctl path is root-owned, and interactive=false forbids any polkit
/// prompt. Afterwards the `NTP` property is read back and verified.
pub fn set_ntp(on: bool) -> Result<(), String> {
    let (busctl, sudo) = trusted_write_programs()?;
    let value = if on { "true" } else { "false" };
    let args = [
        "-n",
        busctl.as_str(),
        "call",
        TIMEDATE1_SERVICE,
        TIMEDATE1_PATH,
        TIMEDATE1_INTERFACE,
        "SetNTP",
        "bb",
        value,
        "false",
    ];
    let output = run(&sudo, &args, TIMEOUT_ACTION)?;
    if !output.success {
        return Err(command_error(&sudo, &args, &output));
    }
    let actual = read_ntp_property()?;
    if actual == on {
        Ok(())
    } else {
        Err(format!("NTP wurde nicht übernommen (ist {actual}, sollte {value} sein)"))
    }
}

/// Set the system timezone.
///
/// CODE ONLY — never executed during development. The zone must pass
/// [`valid_zone_name`] and be a member of the read list [`available_zones`],
/// then runs `sudo -n <trusted busctl> call … SetTimezone sb <zone> false`
/// (same no-prompt guarantees as [`set_ntp`]). Afterwards the `Timezone`
/// property is read back and verified.
pub fn set_timezone(zone: &str) -> Result<(), String> {
    valid_zone_name(zone)?;
    let (zones, errors) = available_zones();
    if !errors.is_empty() {
        return Err(format!("Zeitzonenliste konnte nicht vollständig gelesen werden: {}", errors.join("; ")));
    }
    if !zones.iter().any(|entry| entry.name == zone) {
        return Err(format!("Zeitzone „{zone}“ ist nicht in der Liste verfügbarer Zeitzonen"));
    }
    let (busctl, sudo) = trusted_write_programs()?;
    let args = [
        "-n",
        busctl.as_str(),
        "call",
        TIMEDATE1_SERVICE,
        TIMEDATE1_PATH,
        TIMEDATE1_INTERFACE,
        "SetTimezone",
        "sb",
        zone,
        "false",
    ];
    let output = run(&sudo, &args, TIMEOUT_ACTION)?;
    if !output.success {
        return Err(command_error(&sudo, &args, &output));
    }
    let actual = read_timezone_property()?;
    if actual == zone {
        Ok(())
    } else {
        Err(format!("Zeitzone wurde nicht übernommen (ist „{actual}“, sollte „{zone}“ sein)"))
    }
}

// ---------------------------------------------------------------------------
// Clock formatting helpers (pure; port of the DateTimePage.qml clock lines)
// ---------------------------------------------------------------------------

/// German weekday names, index 0 = Monday … 6 = Sunday
/// (Qt::Monday = 1 … Qt::Sunday = 7, minus one).
pub const GERMAN_WEEKDAYS: [&str; 7] = [
    "Montag",
    "Dienstag",
    "Mittwoch",
    "Donnerstag",
    "Freitag",
    "Samstag",
    "Sonntag",
];

/// German month names, index 0 = January.
pub const GERMAN_MONTHS: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];

/// The big clock line of DateTimePage.qml: `Qt.formatTime(now, "HH:mm")`,
/// e.g. `"14:05"`. `None` when hour/minute are out of range.
pub fn format_clock_hhmm(hour: u32, minute: u32) -> Option<String> {
    (hour <= 23 && minute <= 59).then(|| format!("{hour:02}:{minute:02}"))
}

/// The date line of DateTimePage.qml: `Qt.locale().toString(now, "dddd d MMMM yyyy")`
/// with German locale names, e.g. `"Mittwoch 3 Dezember 2026"` (the QML
/// uppercases the first letter; German names are already uppercase).
/// `weekday` 0 = Monday … 6 = Sunday, `month` 1 = January … 12 = December.
/// `None` when weekday/month are out of range.
pub fn format_date_de(weekday: u32, day: u32, month: u32, year: i32) -> Option<String> {
    let weekday_name = GERMAN_WEEKDAYS.get(weekday as usize)?;
    let month_name = GERMAN_MONTHS.get(month.checked_sub(1)? as usize)?;
    Some(format!("{weekday_name} {day} {month_name} {year}"))
}

// ---------------------------------------------------------------------------
// German UI labels, matching the `DateTimePage` context of
// i18n/mica-settings_de.ts in the old app.
// ---------------------------------------------------------------------------

pub mod labels {
    /// "Set time automatically"
    pub const SET_TIME_AUTOMATICALLY: &str = "Zeit automatisch einstellen";
    /// "Sync the clock with a time server on the Internet"
    pub const SYNC_CLOCK_WITH_TIME_SERVER: &str =
        "Synchronisieren Sie die Uhr mit einem Zeitserver im Internet";
    /// "No time sync service installed"
    pub const NO_TIME_SYNC_SERVICE: &str = "Kein Zeitsynchronisationsdienst installiert";
    /// "Time zone"
    pub const TIME_ZONE: &str = "Zeitzone";
    /// "Related settings" — sic: the source catalog translates this as
    /// "Zugehörige Styles" in every context, including DateTimePage (an
    /// apparent copy-paste bug). This constant matches mica-settings_de.ts
    /// exactly; see RELATED_SETTINGS_FITTING for the sensible German.
    pub const RELATED_SETTINGS: &str = "Zugehörige Styles";
    /// Semantically fitting German for "Related settings" — NOT the .ts string.
    pub const RELATED_SETTINGS_FITTING: &str = "Zugehörige Einstellungen";
    /// "Additional clock settings"
    pub const ADDITIONAL_CLOCK_SETTINGS: &str = "Zusätzliche Uhreinstellungen";
    /// "Set the date and time manually, hardware clock"
    pub const SET_MANUALLY_HARDWARE_CLOCK: &str =
        "Datum und Uhrzeit manuell einstellen, Hardware-Uhr";
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // ----- busctl parsers ---------------------------------------------------

    #[test]
    fn parse_busctl_string_ok() {
        // Live captured on this machine: busctl get-property … Timezone
        assert_eq!(parse_busctl_string("s \"Europe/Berlin\"").unwrap(), "Europe/Berlin");
        assert_eq!(parse_busctl_string("s \"\"").unwrap(), "");
        assert_eq!(parse_busctl_string("  s \"America/Argentina/Buenos_Aires\"\n").unwrap(), "America/Argentina/Buenos_Aires");
        assert_eq!(parse_busctl_string("s \"a\\\"b\"").unwrap(), "a\"b");
        assert_eq!(parse_busctl_string("s \"a\\\\b\"").unwrap(), "a\\b");
    }

    #[test]
    fn parse_busctl_string_errors() {
        assert!(parse_busctl_string("").is_err());
        assert!(parse_busctl_string("b true").is_err());
        assert!(parse_busctl_string("s").is_err());
        assert!(parse_busctl_string("s ").is_err());
        assert!(parse_busctl_string("s \"unterminated").is_err());
        assert!(parse_busctl_string("s \"x\" extra").is_err());
        assert!(parse_busctl_string("s \"bad\\nescape\"").is_err());
        assert!(parse_busctl_string("s \"trailing\\\"").is_err());
    }

    #[test]
    fn parse_busctl_bool_ok() {
        // Live captured on this machine: busctl get-property … NTP / CanNTP
        assert_eq!(parse_busctl_bool("b true").unwrap(), true);
        assert_eq!(parse_busctl_bool("b false").unwrap(), false);
        assert_eq!(parse_busctl_bool("  b true\n").unwrap(), true);
    }

    #[test]
    fn parse_busctl_bool_errors() {
        assert!(parse_busctl_bool("").is_err());
        assert!(parse_busctl_bool("b").is_err());
        assert!(parse_busctl_bool("b 1").is_err());
        assert!(parse_busctl_bool("b yes").is_err());
        assert!(parse_busctl_bool("s \"true\"").is_err());
        assert!(parse_busctl_bool("b true extra").is_err());
    }

    // ----- offset/label formatting ------------------------------------------

    #[test]
    fn utc_offset_formatting() {
        assert_eq!(format_utc_offset(0), "+00:00");
        assert_eq!(format_utc_offset(3600), "+01:00");
        assert_eq!(format_utc_offset(-3600), "-01:00");
        assert_eq!(format_utc_offset(19800), "+05:30");
        assert_eq!(format_utc_offset(-12600), "-03:30");
        assert_eq!(format_utc_offset(12600), "+03:30");
        assert_eq!(format_utc_offset(45992), "+12:46");
        // Like the C++ original, sub-minute parts are dropped: 19232 s is
        // 5 h 20 min 32 s (an LMT-style offset) and renders as "+05:20".
        assert_eq!(format_utc_offset(19232), "+05:20");
        // No panic on the extreme value (unsigned_abs).
        assert!(format_utc_offset(i32::MIN).starts_with('-'));
    }

    #[test]
    fn describe_zone_labels() {
        assert_eq!(describe_zone("Europe/Berlin", 3600), "(UTC+01:00) Europe/Berlin");
        assert_eq!(
            describe_zone("America/Argentina/Buenos_Aires", -10800),
            "(UTC-03:00) America/Argentina/Buenos Aires"
        );
        assert_eq!(describe_zone("Australia/Lord_Howe", 37800), "(UTC+10:30) Australia/Lord Howe");
    }

    // ----- zone name filter and write validation -----------------------------

    #[test]
    fn zone_name_filter() {
        assert!(filter_zone_name("Europe/Berlin"));
        assert!(filter_zone_name("America/Argentina/Buenos_Aires"));
        assert!(!filter_zone_name("Etc/UTC"));
        assert!(!filter_zone_name("SystemV/AST4"));
        assert!(!filter_zone_name("posix/Europe/Berlin"));
        assert!(!filter_zone_name("right/UTC"));
        assert!(!filter_zone_name("CET")); // no slash
        assert!(!filter_zone_name("UTC"));
        assert!(!filter_zone_name(""));
    }

    #[test]
    fn zone_name_validation_accepts_real_names() {
        for name in [
            "Europe/Berlin",
            "America/Argentina/Buenos_Aires",
            "America/Port-au-Prince",
            "Asia/Ust-Nera",
            "Australia/Lord_Howe",
            "US/East-Indiana",
        ] {
            assert!(valid_zone_name(name).is_ok(), "{name} should be accepted");
        }
    }

    #[test]
    fn zone_name_validation_rejects_injection_and_tricks() {
        let too_long = format!("{}/Berlin", "A".repeat(65));
        for name in [
            "",
            "--help",
            "-n",
            "+foo",
            "Berlin",             // no slash: not in the read list shape
            "/Europe/Berlin",
            "Europe/Berlin/",
            "Europe//Berlin",
            "Europe/./Berlin",
            "Europe/../Berlin",
            "Europe/Ber lin",     // whitespace
            "Europe/Berlin\n",
            "Europe/Berlin;rm",   // shell metacharacter
            "Europe/Berlin\u{0}", // NUL
            "Europe/Bérlin",      // non-ASCII
            too_long.as_str(),    // too long
        ] {
            assert!(valid_zone_name(name).is_err(), "{name:?} should be rejected");
        }
    }

    // ----- TZif parser -------------------------------------------------------

    /// Build a synthetic TZif file. `version` selects a v1 (32-bit) or v2
    /// (64-bit, with a distinct v1 body and a footer) layout.
    fn synthetic_tzif(version: u8, v1: (&[i64], &[u8], &[(i32, bool)]), v2: Option<(&[i64], &[u8], &[(i32, bool)])>) -> Vec<u8> {
        fn header(version: u8, timecnt: usize, typecnt: usize) -> Vec<u8> {
            let mut bytes = Vec::new();
            bytes.extend_from_slice(b"TZif");
            bytes.push(version);
            bytes.extend_from_slice(&[0u8; 15]);
            for count in [0u32, 0, 0, timecnt as u32, typecnt as u32, 0] {
                bytes.extend_from_slice(&count.to_be_bytes());
            }
            bytes
        }
        fn body(transitions: &[i64], types: &[u8], ttinfos: &[(i32, bool)], time_size: usize) -> Vec<u8> {
            let mut bytes = Vec::new();
            for time in transitions {
                if time_size == 8 {
                    bytes.extend_from_slice(&time.to_be_bytes());
                } else {
                    bytes.extend_from_slice(&(*time as i32).to_be_bytes());
                }
            }
            bytes.extend_from_slice(types);
            for (gmtoff, isdst) in ttinfos {
                bytes.extend_from_slice(&gmtoff.to_be_bytes());
                bytes.push(*isdst as u8);
                bytes.push(0); // abbrind
            }
            bytes
        }
        let mut bytes = header(version, v1.0.len(), v1.2.len());
        bytes.extend(body(v1.0, v1.1, v1.2, 4));
        if version >= b'2' {
            let (transitions, types, ttinfos) = v2.expect("v2 body required for version >= 2");
            bytes.extend(header(version, transitions.len(), ttinfos.len()));
            bytes.extend(body(transitions, types, ttinfos, 8));
            bytes.extend_from_slice(b"\nCET-1CEST,M3.5.0,M10.5.0/3\n");
        }
        bytes
    }

    #[test]
    fn tzif_v1_offsets() {
        // Two transitions: at t=1000 switch to type 1 (+7200, DST), at t=2000
        // back to type 0 (+3600).
        let bytes = synthetic_tzif(
            0,
            (&[1000, 2000], &[1, 0], &[(3600, false), (7200, true)]),
            None,
        );
        let tzif = parse_tzif(&bytes).unwrap();
        assert_eq!(tzif.offset_at(0), 3600); // before first: first non-DST type
        assert_eq!(tzif.offset_at(999), 3600);
        assert_eq!(tzif.offset_at(1000), 7200); // exact transition match
        assert_eq!(tzif.offset_at(1500), 7200);
        assert_eq!(tzif.offset_at(2000), 3600);
        assert_eq!(tzif.offset_at(10_000), 3600); // after last: last known offset
    }

    #[test]
    fn tzif_v2_uses_64bit_body() {
        // The v1 body deliberately carries different offsets than the v2 body;
        // a transition in the year 2100 proves 64-bit times are used.
        let far_future: i64 = 4_102_444_800; // 2100-01-01T00:00:00Z
        let bytes = synthetic_tzif(
            b'2',
            (&[1000], &[0], &[(111, false)]),
            Some((&[1000, far_future], &[0, 1], &[(3600, false), (7200, true)])),
        );
        let tzif = parse_tzif(&bytes).unwrap();
        assert_eq!(tzif.offset_at(500), 3600); // v2 type 0, not the v1 decoy 111
        assert_eq!(tzif.offset_at(1000), 3600);
        assert_eq!(tzif.offset_at(far_future - 1), 3600);
        assert_eq!(tzif.offset_at(far_future), 7200); // 64-bit transition reached
    }

    #[test]
    fn tzif_without_transitions() {
        let bytes = synthetic_tzif(0, (&[], &[], &[(3600, false)]), None);
        let tzif = parse_tzif(&bytes).unwrap();
        assert_eq!(tzif.offset_at(1_798_634_631), 3600);
    }

    #[test]
    fn tzif_parse_errors() {
        assert!(parse_tzif(b"").is_err());
        assert!(parse_tzif(b"TZif").is_err()); // too short for a header
        assert!(parse_tzif(b"NOPE..........................................").is_err()); // bad magic
        // Type index outside typecnt.
        let mut bytes = synthetic_tzif(0, (&[1000], &[7], &[(3600, false)]), None);
        assert!(parse_tzif(&bytes).is_err());
        // Truncated body.
        bytes = synthetic_tzif(0, (&[1000, 2000], &[0, 1], &[(3600, false), (7200, true)]), None);
        bytes.truncate(bytes.len() - 3);
        assert!(parse_tzif(&bytes).is_err());
        // v2 without the second header.
        let mut bytes = synthetic_tzif(b'2', (&[1000], &[0], &[(3600, false)]), Some((&[1000], &[0], &[(3600, false)])));
        let v1_end = 44 + 4 + 1 + 6;
        bytes.truncate(v1_end + 10);
        assert!(parse_tzif(&bytes).is_err());
    }

    // ----- trusted executable decisions (pure) -------------------------------

    #[test]
    fn trusted_meta_decisions() {
        assert!(trusted_file_meta(true, 0, 0o755));
        assert!(!trusted_file_meta(true, 1000, 0o755)); // not root-owned
        assert!(!trusted_file_meta(true, 0, 0o644)); // not executable
        assert!(!trusted_file_meta(false, 0, 0o755)); // not a file
        assert!(trusted_dir_meta(true, 0, 0o755));
        assert!(!trusted_dir_meta(true, 0, 0o775)); // group-writable
        assert!(!trusted_dir_meta(true, 0, 0o707)); // other-writable
        assert!(!trusted_dir_meta(true, 1000, 0o755)); // not root-owned
        assert!(!trusted_dir_meta(false, 0, 0o755));
    }

    // ----- clock formatting ---------------------------------------------------

    #[test]
    fn clock_hhmm() {
        assert_eq!(format_clock_hhmm(14, 5).unwrap(), "14:05");
        assert_eq!(format_clock_hhmm(0, 0).unwrap(), "00:00");
        assert_eq!(format_clock_hhmm(23, 59).unwrap(), "23:59");
        assert_eq!(format_clock_hhmm(9, 30).unwrap(), "09:30");
        assert!(format_clock_hhmm(24, 0).is_none());
        assert!(format_clock_hhmm(12, 60).is_none());
    }

    #[test]
    fn date_de() {
        // 2026-12-30 is a Wednesday (verified with `date` on this machine).
        assert_eq!(format_date_de(2, 30, 12, 2026).unwrap(), "Mittwoch 30 Dezember 2026");
        assert_eq!(format_date_de(0, 1, 1, 2026).unwrap(), "Montag 1 Januar 2026");
        assert_eq!(format_date_de(6, 31, 12, 2026).unwrap(), "Sonntag 31 Dezember 2026");
        assert_eq!(format_date_de(4, 14, 2, 2026).unwrap(), "Freitag 14 Februar 2026");
        assert!(format_date_de(7, 1, 1, 2026).is_none());
        assert!(format_date_de(0, 1, 0, 2026).is_none());
        assert!(format_date_de(0, 1, 13, 2026).is_none());
    }

    // ----- German labels match i18n/mica-settings_de.ts -----------------------

    #[test]
    fn german_labels_match_ts() {
        assert_eq!(labels::SET_TIME_AUTOMATICALLY, "Zeit automatisch einstellen");
        assert_eq!(
            labels::SYNC_CLOCK_WITH_TIME_SERVER,
            "Synchronisieren Sie die Uhr mit einem Zeitserver im Internet"
        );
        assert_eq!(labels::NO_TIME_SYNC_SERVICE, "Kein Zeitsynchronisationsdienst installiert");
        assert_eq!(labels::TIME_ZONE, "Zeitzone");
        // sic — matches the .ts copy-paste bug, see the constant's doc comment.
        assert_eq!(labels::RELATED_SETTINGS, "Zugehörige Styles");
        assert_eq!(labels::RELATED_SETTINGS_FITTING, "Zugehörige Einstellungen");
        assert_eq!(labels::ADDITIONAL_CLOCK_SETTINGS, "Zusätzliche Uhreinstellungen");
        assert_eq!(
            labels::SET_MANUALLY_HARDWARE_CLOCK,
            "Datum und Uhrzeit manuell einstellen, Hardware-Uhr"
        );
    }

    // ----- Live read-only smoke tests (#[ignore]; run explicitly) -------------
    // These only READ: busctl get-property and files below /usr/share/zoneinfo.
    // Run with: cargo test -- --ignored

    #[test]
    #[ignore = "live read-only smoke test: reads timedate1 via busctl"]
    fn live_smoke_timedate1_read() {
        let busctl = trusted_executable("busctl").expect("trusted busctl not found");
        assert!(busctl.starts_with('/'), "busctl path must be absolute: {busctl}");
        eprintln!("trusted busctl: {busctl}");

        let state = DateTimeState::load();
        eprintln!(
            "available={} timezone={:?} ntp={} can_ntp={} zones={} errors={:?}",
            state.available,
            state.timezone,
            state.ntp,
            state.can_ntp,
            state.timezones.len(),
            state.errors
        );
        assert!(state.available, "timedate1 did not answer: {:?}", state.errors);
        assert!(!state.timezone.is_empty());
        assert!(!state.timezones.is_empty());
        assert!(state.errors.is_empty(), "unexpected errors: {:?}", state.errors);
        let label = state.timezone_label();
        eprintln!("current zone label: {label}");
        assert!(label.starts_with("(UTC"), "label without offset: {label}");
    }

    #[test]
    #[ignore = "live read-only smoke test: parses the host tzdata"]
    fn live_smoke_zoneinfo_offsets() {
        // Europe/Berlin: CET (+01:00) in winter, CEST (+02:00) in summer 2026.
        let bytes = fs::read("/usr/share/zoneinfo/Europe/Berlin").unwrap();
        let tzif = parse_tzif(&bytes).unwrap();
        assert_eq!(tzif.offset_at(1_768_478_400), 3600, "2026-01-15 12:00 UTC");
        assert_eq!(tzif.offset_at(1_784_116_800), 7200, "2026-07-15 12:00 UTC");

        let (zones, errors) = available_zones();
        eprintln!("zones: {}, errors: {:?}", zones.len(), errors);
        assert!(errors.is_empty(), "zone errors: {:?}", errors);
        assert!(zones.len() > 400, "suspiciously few zones: {}", zones.len());
        let berlin = zones.iter().find(|zone| zone.name == "Europe/Berlin").unwrap();
        eprintln!("Europe/Berlin label now: {}", berlin.label);
        assert!(berlin.label.starts_with("(UTC+01:00)") || berlin.label.starts_with("(UTC+02:00)"));
        // Every label carries an offset prefix and no underscores.
        for zone in &zones {
            assert!(zone.label.starts_with("(UTC"), "{}", zone.label);
            assert!(!zone.label.contains('_'), "{}", zone.label);
        }
    }
}
