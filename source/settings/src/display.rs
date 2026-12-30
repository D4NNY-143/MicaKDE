//! Display stage 0: structured, read-only output state from the Mica
//! compositor command socket, plus narrowly scoped brightness helpers.
//!
//! Protocol sources (verified against the compositor and the live socket):
//! - `compositor/src/command.c`: the `state` reply and its `outputs` entries
//!   (`name`, `x`, `y`, `w`, `h`, `scale`, `transform`, `enabled`, `powered`,
//!   `frames`, `missed`, `scanout`, `tearing`, `deliveredScanout`,
//!   `deliveredTearing`, `scanoutFeedback`, `modeWidth`, `modeHeight`,
//!   `refreshMhz`, `adaptiveSync`).
//! - `docs/brightness.md` §7.2 and `compositor/src/brightness_model.c`: the
//!   `brightness` query reply and the `brightness <output> <value>` set line.
//!
//! Hard rules of this module:
//! - **Read-only on the wire.** The only lines ever sent are the two query
//!   constants below (`state`, `brightness`). There is no public function
//!   that sends an arbitrary or a write command.
//! - **No fabricated modes.** The `state` reply contains only the *current*
//!   mode (`modeWidth`/`modeHeight`/`refreshMhz`); it does not list available
//!   modes, so this module deliberately has no modes list. Output-mode
//!   apply/confirm/revert is a different protocol (wlr-output-management
//!   plus `mica-output-preview-v1`, see `docs/configuration.md`) and is
//!   intentionally not implemented here.
//! - **Honest errors.** A structurally broken reply fails the whole query;
//!   a broken single output fails only that output, with the field named.
//! - **No foreign tools.** Nothing here invokes wlr-randr, mica-randr or
//!   any other external display utility.
//!
//! The brightness *set* line is provided as a pure, validated builder
//! ([`build_brightness_set_command`]) only. This module contains no function
//! that transmits it; wiring it to a UI confirmation flow is a later stage.

use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    time::Duration,
};

use serde_json::Value;

/// The only two commands this module ever sends. Both are read-only queries.
const QUERY_STATE: &str = "state";
const QUERY_BRIGHTNESS: &str = "brightness";

// ------------------------------------------------------------ socket --

/// Validates one `WAYLAND_DISPLAY` value as a single safe path component
/// (same rules as `preferences.rs`): non-empty, not `.`/`..`, and only
/// ASCII alphanumerics plus `-`, `_`, `.`.
fn validate_display(display: &str) -> Result<(), String> {
    let valid = !display.is_empty()
        && display != "."
        && display != ".."
        && display
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    if valid {
        Ok(())
    } else {
        Err("WAYLAND_DISPLAY must be one non-empty safe path component".into())
    }
}

/// Builds the compositor command-socket path from explicit parts.
/// Pure and unit-tested; `runtime` must be absolute.
pub fn compositor_socket_path_from(runtime: &str, display: &str) -> Result<PathBuf, String> {
    if !runtime.starts_with('/') {
        return Err("XDG_RUNTIME_DIR must be an absolute path".into());
    }
    validate_display(display)?;
    Ok(PathBuf::from(runtime).join(format!("mica-{display}.sock")))
}

fn compositor_socket_path() -> Result<PathBuf, String> {
    let runtime = env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/run/user/1000".into());
    let display = env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".into());
    let display = if display.is_empty() { "wayland-0" } else { display.as_str() };
    compositor_socket_path_from(&runtime, display)
}

fn compositor_socket() -> Result<UnixStream, String> {
    let path = compositor_socket_path()?;
    let stream = UnixStream::connect(&path)
        .map_err(|error| format!("Compositor-Socket {} ist nicht erreichbar: {error}", path.display()))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|error| format!("Socket-Timeout konnte nicht gesetzt werden: {error}"))?;
    Ok(stream)
}

/// Sends exactly one query line and reads one reply line.
///
/// Read-only contract: callers may only pass [`QUERY_STATE`] or
/// [`QUERY_BRIGHTNESS`]; the debug assertion guards that during tests.
fn compositor_query(command: &str) -> Result<String, String> {
    debug_assert!(
        command == QUERY_STATE || command == QUERY_BRIGHTNESS,
        "display.rs may only send read-only queries"
    );
    let mut stream = compositor_socket()?;
    stream
        .write_all(command.as_bytes())
        .and_then(|_| stream.write_all(b"\n"))
        .map_err(|error| format!("Compositor-Befehl konnte nicht gesendet werden: {error}"))?;
    let mut line = String::new();
    BufReader::new(stream)
        .read_line(&mut line)
        .map_err(|error| format!("Compositor-Antwort konnte nicht gelesen werden: {error}"))?;
    if line.trim().is_empty() {
        return Err("Compositor-Antwort ist leer".into());
    }
    Ok(line.trim().to_owned())
}

// ------------------------------------------------- output state (read) --

/// The wlr output transform enum as sent in `transform` (wlr-output.h).
/// Unknown values are preserved honestly instead of being mapped to a lie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transform {
    Normal,
    Rotate90,
    Rotate180,
    Rotate270,
    Flipped,
    Flipped90,
    Flipped180,
    Flipped270,
    Unknown(u32),
}

impl Transform {
    pub fn from_raw(raw: u32) -> Self {
        match raw {
            0 => Self::Normal,
            1 => Self::Rotate90,
            2 => Self::Rotate180,
            3 => Self::Rotate270,
            4 => Self::Flipped,
            5 => Self::Flipped90,
            6 => Self::Flipped180,
            7 => Self::Flipped270,
            other => Self::Unknown(other),
        }
    }
}

/// The output's *current* mode, as reported by `state`.
///
/// This is not a list of available modes: the protocol exposes none, and
/// none are invented here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurrentMode {
    pub width: u32,
    pub height: u32,
    /// Refresh rate in millihertz, exactly as sent (`refreshMhz`).
    pub refresh_mhz: u32,
    /// Optional preferred-mode flag if a compositor exposes `modePreferred`.
    /// The current command-socket `state` reply does not send it, so `None`
    /// must never be presented as a recommended resolution.
    pub preferred: Option<bool>,
}

impl CurrentMode {
    pub fn refresh_hz(&self) -> f64 {
        self.refresh_mhz as f64 / 1000.0
    }
}

/// The monitor's preferred resolution, read from the first detailed timing
/// of its real EDID. This is only a recommendation marker; it is not a list
/// of modes that this app may apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreferredResolution {
    pub width: u32,
    pub height: u32,
}

/// One output from the `state` reply, fully parsed.
#[derive(Clone, Debug, PartialEq)]
pub struct OutputState {
    pub name: String,
    /// Logical layout position and size (the compositor's output box).
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f64,
    pub transform: Transform,
    pub enabled: bool,
    pub powered: bool,
    pub mode: CurrentMode,
    /// Filled by the live query from the connector's EDID when available.
    /// Pure `parse_state` fixtures leave it `None` and perform no sysfs I/O.
    pub preferred_resolution: Option<PreferredResolution>,
    pub adaptive_sync: bool,
    /// True while the currently presented frame is a direct scanout.
    pub scanout: bool,
    /// True while the currently presented frame was presented with tearing.
    pub tearing: bool,
}

/// One entry of [`DisplayState::outputs`]: either a parsed output or the
/// honest reason why this one output could not be parsed. `name` is
/// best-effort and may be empty when even the name was unreadable.
#[derive(Clone, Debug)]
pub struct OutputItem {
    pub name: String,
    pub result: Result<OutputState, String>,
}

/// The parsed `outputs` array of the `state` reply.
#[derive(Clone, Debug)]
pub struct DisplayState {
    pub outputs: Vec<OutputItem>,
}

fn field<'a>(object: &'a serde_json::Map<String, Value>, key: &str) -> Result<&'a Value, String> {
    object.get(key).ok_or_else(|| format!("Feld \"{key}\" fehlt"))
}

fn as_i32(object: &serde_json::Map<String, Value>, key: &str) -> Result<i32, String> {
    let value = field(object, key)?;
    let raw = value
        .as_i64()
        .ok_or_else(|| format!("Feld \"{key}\" ist keine Ganzzahl"))?;
    i32::try_from(raw).map_err(|_| format!("Feld \"{key}\" ist außerhalb des Bereichs: {raw}"))
}

fn as_u32(object: &serde_json::Map<String, Value>, key: &str) -> Result<u32, String> {
    let value = field(object, key)?;
    let raw = value
        .as_u64()
        .ok_or_else(|| format!("Feld \"{key}\" ist keine positive Ganzzahl"))?;
    u32::try_from(raw).map_err(|_| format!("Feld \"{key}\" ist außerhalb des Bereichs: {raw}"))
}

fn as_bool(object: &serde_json::Map<String, Value>, key: &str) -> Result<bool, String> {
    field(object, key)?
        .as_bool()
        .ok_or_else(|| format!("Feld \"{key}\" ist kein boolescher Wert"))
}

fn parse_output(value: &Value) -> Result<OutputState, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "Ausgabe ist kein JSON-Objekt".to_string())?;
    let name = field(object, "name")?
        .as_str()
        .ok_or_else(|| "Feld \"name\" ist kein Text".to_string())?
        .to_owned();
    if name.is_empty() {
        return Err("Feld \"name\" ist leer".into());
    }
    let scale = field(object, "scale")?
        .as_f64()
        .ok_or_else(|| "Feld \"scale\" ist keine Zahl".to_string())?;
    if !scale.is_finite() || scale <= 0.0 {
        return Err(format!("Feld \"scale\" ist ungültig: {scale}"));
    }
    let transform_raw = as_u32(object, "transform")?;
    Ok(OutputState {
        name,
        x: as_i32(object, "x")?,
        y: as_i32(object, "y")?,
        width: as_i32(object, "w")?,
        height: as_i32(object, "h")?,
        scale,
        transform: Transform::from_raw(transform_raw),
        enabled: as_bool(object, "enabled")?,
        powered: as_bool(object, "powered")?,
        mode: CurrentMode {
            width: as_u32(object, "modeWidth")?,
            height: as_u32(object, "modeHeight")?,
            refresh_mhz: as_u32(object, "refreshMhz")?,
            preferred: match object.get("modePreferred") {
                None => None,
                Some(value) => Some(value.as_bool().ok_or_else(|| {
                    "Feld \"modePreferred\" ist kein boolescher Wert".to_string()
                })?),
            },
        },
        preferred_resolution: None,
        adaptive_sync: as_bool(object, "adaptiveSync")?,
        scanout: as_bool(object, "scanout")?,
        tearing: as_bool(object, "tearing")?,
    })
}

/// Parses the `outputs` array of a `state` reply. Pure; no socket access.
///
/// The outer `Err` covers structural problems (invalid JSON, no `outputs`
/// array). Each entry carries its own result, so one broken output never
/// hides or fabricates the others.
pub fn parse_state(json: &str) -> Result<DisplayState, String> {
    let value: Value =
        serde_json::from_str(json).map_err(|error| format!("Ungültiges state-JSON: {error}"))?;
    let outputs = value
        .get("outputs")
        .and_then(Value::as_array)
        .ok_or_else(|| "outputs fehlt in der state-Antwort oder ist kein Array".to_string())?;
    Ok(DisplayState {
        outputs: outputs
            .iter()
            .map(|entry| {
                let name = entry
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                OutputItem {
                    name,
                    result: parse_output(entry),
                }
            })
            .collect(),
    })
}

impl OutputState {
    /// True only when the compositor explicitly flags the current mode or the
    /// monitor's EDID preferred resolution matches it. Unknown never means yes.
    pub fn current_mode_is_preferred(&self) -> bool {
        self.mode.preferred == Some(true)
            || self.preferred_resolution.is_some_and(|preferred| {
                preferred.width == self.mode.width && preferred.height == self.mode.height
            })
    }
}

/// Live read-only query: sends `state`, parses the reply, and supplements each
/// output with its monitor's EDID preferred resolution when one is readable.
/// A missing/unsupported EDID never fails the otherwise valid compositor state.
pub fn query_state() -> Result<DisplayState, String> {
    let mut state = parse_state(&compositor_query(QUERY_STATE)?)?;
    for item in &mut state.outputs {
        if let Ok(output) = &mut item.result {
            output.preferred_resolution = query_preferred_resolution(&output.name).ok().flatten();
        }
    }
    Ok(state)
}

/// Parses the base EDID block's first detailed timing as the preferred
/// resolution. EDID 1.3/1.4 feature bit 1 must explicitly say that the first
/// detailed timing is preferred. Every block's checksum is verified; malformed
/// data is an error, never a guessed mode.
pub fn preferred_resolution_from_edid(bytes: &[u8]) -> Result<Option<PreferredResolution>, String> {
    if bytes.len() < 128 || bytes.len() % 128 != 0 {
        return Err("EDID length is not a positive multiple of 128 bytes".into());
    }
    if bytes[..8] != [0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00] {
        return Err("EDID header is invalid".into());
    }
    for (index, block) in bytes.chunks_exact(128).enumerate() {
        let sum = block.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
        if sum != 0 {
            return Err(format!("EDID block {index} has an invalid checksum"));
        }
    }
    if bytes[18] != 1 || bytes[19] < 3 || bytes[24] & 0x02 == 0 {
        return Ok(None);
    }
    for offset in [54usize, 72, 90, 108] {
        let timing = &bytes[offset..offset + 18];
        let pixel_clock = u16::from_le_bytes([timing[0], timing[1]]);
        if pixel_clock == 0 {
            continue;
        }
        let width = u32::from(timing[2]) | (u32::from(timing[4] & 0xf0) << 4);
        let height = u32::from(timing[5]) | (u32::from(timing[7] & 0xf0) << 4);
        if width == 0 || height == 0 {
            return Err("EDID preferred timing has a zero dimension".into());
        }
        return Ok(Some(PreferredResolution { width, height }));
    }
    Ok(None)
}

/// Finds exactly one connected DRM connector for the validated output name and
/// reads its EDID directly from sysfs. No external display utility is invoked.
fn query_preferred_resolution(output: &str) -> Result<Option<PreferredResolution>, String> {
    let valid = !output.is_empty()
        && output.len() <= 63
        && output.bytes().all(|byte| byte.is_ascii_graphic());
    if !valid {
        return Err("invalid output name for sysfs lookup".into());
    }
    let suffix = format!("-{output}");
    let mut edids = Vec::new();
    for entry in fs::read_dir("/sys/class/drm")
        .map_err(|error| format!("/sys/class/drm could not be read: {error}"))?
    {
        let entry = entry.map_err(|error| format!("DRM entry could not be read: {error}"))?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue; };
        if !name.starts_with("card") || !name.ends_with(&suffix) {
            continue;
        }
        let connector = entry.path();
        let status = match fs::read_to_string(connector.join("status")) {
            Ok(status) => status,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("{name} status could not be read: {error}")),
        };
        if status.trim() != "connected" {
            continue;
        }
        match fs::read(connector.join("edid")) {
            Ok(bytes) if !bytes.is_empty() => edids.push((name.to_owned(), bytes)),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{name} EDID could not be read: {error}")),
        }
    }
    match edids.len() {
        0 => Ok(None),
        1 => {
            let (name, bytes) = &edids[0];
            preferred_resolution_from_edid(bytes)
                .map_err(|error| format!("{name} EDID is invalid: {error}"))
        }
        _ => Err(format!("multiple connected DRM connectors match {output}")),
    }
}

// ----------------------------------------------------- brightness (read) --

/// How the compositor drives this output's backlight (`mechanism`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrightnessMechanism {
    Ddc,
    Backlight,
    /// Preserved as sent; never guessed.
    Unknown(String),
}

/// The brightness state names of `docs/brightness.md` §7.1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrightnessStatus {
    Probing,
    Ready,
    Unsupported,
    NoAnswer,
    NoAccess,
    NoBus,
    NotResponding,
    Off,
    /// Preserved as sent; never guessed.
    Unknown(String),
}

impl BrightnessStatus {
    fn from_str(name: &str) -> Self {
        match name {
            "probing" => Self::Probing,
            "ready" => Self::Ready,
            "unsupported" => Self::Unsupported,
            "no-answer" => Self::NoAnswer,
            "no-access" => Self::NoAccess,
            "no-bus" => Self::NoBus,
            "not-responding" => Self::NotResponding,
            "off" => Self::Off,
            other => Self::Unknown(other.to_owned()),
        }
    }

    /// Whether a brightness slider is shown for this state
    /// (`docs/brightness.md` §7.1/§8). Unknown states show none.
    pub fn slider_visible(&self) -> bool {
        matches!(self, Self::Ready | Self::NotResponding)
    }

    /// Whether the slider is locked ("This display isn't responding").
    pub fn slider_locked(&self) -> bool {
        matches!(self, Self::NotResponding)
    }
}

/// One output of the `brightness` query reply.
#[derive(Clone, Debug, PartialEq)]
pub struct BrightnessOutput {
    pub name: String,
    pub description: String,
    pub mechanism: BrightnessMechanism,
    pub status: BrightnessStatus,
    /// The shown value 0..=1, or `None` until the monitor has answered.
    pub value: Option<f64>,
    pub pending: bool,
    pub refused: bool,
    /// The device's maximum in its own units; 0 while unknown.
    pub max: u32,
    /// Sequence number of the latest target.
    pub seq: u64,
}

/// One entry of [`BrightnessState::outputs`], with an honest per-item error.
#[derive(Clone, Debug)]
pub struct BrightnessItem {
    pub name: String,
    pub result: Result<BrightnessOutput, String>,
}

/// The parsed `brightness` query reply.
#[derive(Clone, Debug)]
pub struct BrightnessState {
    pub outputs: Vec<BrightnessItem>,
}

fn parse_brightness_output(value: &Value) -> Result<BrightnessOutput, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "Helligkeitseintrag ist kein JSON-Objekt".to_string())?;
    let name = field(object, "name")?
        .as_str()
        .ok_or_else(|| "Feld \"name\" ist kein Text".to_string())?
        .to_owned();
    if name.is_empty() {
        return Err("Feld \"name\" ist leer".into());
    }
    let description = field(object, "description")?
        .as_str()
        .ok_or_else(|| "Feld \"description\" ist kein Text".to_string())?
        .to_owned();
    let mechanism = match field(object, "mechanism")?
        .as_str()
        .ok_or_else(|| "Feld \"mechanism\" ist kein Text".to_string())?
    {
        "ddc" => BrightnessMechanism::Ddc,
        "backlight" => BrightnessMechanism::Backlight,
        other => BrightnessMechanism::Unknown(other.to_owned()),
    };
    let status = BrightnessStatus::from_str(
        field(object, "state")?
            .as_str()
            .ok_or_else(|| "Feld \"state\" ist kein Text".to_string())?,
    );
    // `value` is null until the monitor answered; anything else must be a
    // finite number in 0..=1.
    let value = match field(object, "value")? {
        Value::Null => None,
        other => {
            let number = other
                .as_f64()
                .ok_or_else(|| "Feld \"value\" ist weder null noch eine Zahl".to_string())?;
            if !number.is_finite() || !(0.0..=1.0).contains(&number) {
                return Err(format!("Feld \"value\" ist außerhalb 0..=1: {number}"));
            }
            Some(number)
        }
    };
    Ok(BrightnessOutput {
        name,
        description,
        mechanism,
        status,
        value,
        pending: as_bool(object, "pending")?,
        refused: as_bool(object, "refused")?,
        max: as_u32(object, "max")?,
        seq: field(object, "seq")?
            .as_u64()
            .ok_or_else(|| "Feld \"seq\" ist keine positive Ganzzahl".to_string())?,
    })
}

/// Parses a `brightness` query reply. Pure; no socket access.
/// Same error contract as [`parse_state`].
pub fn parse_brightness(json: &str) -> Result<BrightnessState, String> {
    let value: Value = serde_json::from_str(json)
        .map_err(|error| format!("Ungültiges brightness-JSON: {error}"))?;
    let outputs = value
        .get("outputs")
        .and_then(Value::as_array)
        .ok_or_else(|| "outputs fehlt in der brightness-Antwort oder ist kein Array".to_string())?;
    Ok(BrightnessState {
        outputs: outputs
            .iter()
            .map(|entry| {
                let name = entry
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                BrightnessItem {
                    name,
                    result: parse_brightness_output(entry),
                }
            })
            .collect(),
    })
}

/// Live read-only query: sends `brightness` and parses the reply.
pub fn query_brightness() -> Result<BrightnessState, String> {
    parse_brightness(&compositor_query(QUERY_BRIGHTNESS)?)
}

// ------------------------------------------- brightness set (builder only) --

/// Validates and builds the documented `brightness <output> <value>` set
/// line (`docs/brightness.md` §7.2) **without sending it**.
///
/// Validation mirrors the compositor's own parsing (`command.c`):
/// the output name is everything before the last space and must be at most
/// 63 bytes; the value must be finite and within 0..=1. Names containing
/// whitespace or control characters are rejected because the protocol is
/// space-separated and line-based.
///
/// This module deliberately provides no function that transmits the
/// returned line; executing a write needs a UI confirmation flow, which is
/// a later stage.
pub fn build_brightness_set_command(output: &str, value: f64) -> Result<String, String> {
    if output.is_empty() {
        return Err("Ausgabename ist leer".into());
    }
    if output.len() > 63 {
        return Err(format!("Ausgabename ist länger als 63 Bytes: {output}"));
    }
    // ASCII graphic characters only: no spaces (the protocol is
    // space-separated), no control characters (it is line-based), no
    // non-ASCII bytes.
    if !output.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(format!("Ausgabename enthält unzulässige Zeichen: {output:?}"));
    }
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(format!("Helligkeit muss endlich und in 0..=1 liegen: {value}"));
    }
    Ok(format!("brightness {output} {value}"))
}

// ------------------------------------------- old QML visibility rules --

/// The fixed scale choices of `DisplayPage.qml`. The current custom scale is
/// appended by the UI when it is not one of these values.
pub const DISPLAY_SCALES: [f64; 8] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 3.0];

/// The old recommendation estimates about 96 logical DPI from the preferred
/// mode's height. The current output mode is the fallback when no preferred
/// mode is advertised; this read-only backend only has the current mode.
pub fn recommended_scale(preferred_height: u32) -> f64 {
    if preferred_height >= 2160 {
        1.5
    } else if preferred_height >= 1600 {
        1.25
    } else {
        1.0
    }
}

/// Arrangement editor and output selector exist only for multiple outputs.
pub fn arrangement_visible(output_count: usize) -> bool {
    output_count > 1
}

/// The old page never offers to disconnect the last remaining output and hides
/// this card completely for a single-output machine.
pub fn disconnect_visible(output_count: usize) -> bool {
    output_count > 1
}

/// `Refresh rate` needs a positive rate; the group also stays visible for a
/// multi-output machine because it contains the disconnect card there.
pub fn advanced_visible(output_count: usize, current_refresh_mhz: u32) -> bool {
    current_refresh_mhz > 0 || output_count > 1
}

// ------------------------------------------------------------- tests --

#[cfg(test)]
mod tests {
    use super::*;

    /// Captured verbatim from the live socket (`state`), outputs array
    /// unchanged; unrelated top-level keys trimmed for readability.
    const LIVE_STATE: &str = r#"{
        "locked": false,
        "outputs": [
            {
                "name": "DP-3", "x": 0, "y": 0, "w": 2560, "h": 1440,
                "scale": 1, "transform": 0, "enabled": true, "powered": true,
                "frames": 342681, "missed": 14,
                "scanout": false, "tearing": false,
                "deliveredScanout": false, "deliveredTearing": false,
                "scanoutFeedback": false,
                "modeWidth": 2560, "modeHeight": 1440,
                "refreshMhz": 74968, "adaptiveSync": false
            }
        ]
    }"#;

    /// Captured verbatim from the live socket (`brightness`).
    const LIVE_BRIGHTNESS: &str = r#"{
        "outputs": [
            {
                "name": "DP-3",
                "description": "AOC Q3279WG5B 0x0000D281 (DP-3)",
                "mechanism": "ddc", "state": "no-bus",
                "value": null, "pending": false, "refused": false,
                "max": 0, "seq": 0
            }
        ]
    }"#;

    fn state_json(outputs: &str) -> String {
        format!(r#"{{"outputs":[{outputs}]}}"#)
    }

    fn valid_output(name: &str) -> String {
        format!(
            r#"{{"name":"{name}","x":0,"y":0,"w":1920,"h":1080,"scale":1.5,
                "transform":1,"enabled":true,"powered":false,
                "scanout":true,"tearing":false,
                "modeWidth":1920,"modeHeight":1080,"refreshMhz":59940,
                "adaptiveSync":true}}"#
        )
    }

    #[test]
    fn parses_live_state_fixture() {
        let state = parse_state(LIVE_STATE).expect("live fixture must parse");
        assert_eq!(state.outputs.len(), 1);
        let item = &state.outputs[0];
        assert_eq!(item.name, "DP-3");
        let output = item.result.as_ref().expect("DP-3 must parse");
        assert_eq!(output.name, "DP-3");
        assert_eq!((output.x, output.y, output.width, output.height), (0, 0, 2560, 1440));
        assert_eq!(output.scale, 1.0);
        assert_eq!(output.transform, Transform::Normal);
        assert!(output.enabled && output.powered);
        assert_eq!(output.mode.width, 2560);
        assert_eq!(output.mode.height, 1440);
        assert_eq!(output.mode.refresh_mhz, 74968);
        assert_eq!(output.mode.preferred, None);
        assert!((output.mode.refresh_hz() - 74.968).abs() < 1e-9);
        assert!(!output.adaptive_sync && !output.scanout && !output.tearing);
    }

    #[test]
    fn parses_scaled_rotated_output() {
        let state = parse_state(&state_json(&valid_output("HDMI-A-1"))).unwrap();
        let output = state.outputs[0].result.as_ref().unwrap();
        assert_eq!(output.scale, 1.5);
        assert_eq!(output.transform, Transform::Rotate90);
        assert!(!output.powered);
        assert!(output.scanout && output.adaptive_sync);
        assert!((output.mode.refresh_hz() - 59.94).abs() < 1e-9);
    }

    #[test]
    fn broken_output_fails_only_itself() {
        // Second output misses "powered"; the first must still parse and the
        // broken one must name the missing field.
        let broken = valid_output("DP-1").replace(r#""powered":false,"#, "");
        let json = state_json(&format!("{},{}", valid_output("DP-2"), broken));
        let state = parse_state(&json).unwrap();
        assert_eq!(state.outputs.len(), 2);
        assert!(state.outputs[0].result.is_ok());
        let error = state.outputs[1].result.as_ref().unwrap_err();
        assert!(error.contains("powered"), "error must name the field: {error}");
        assert_eq!(state.outputs[1].name, "DP-1");
    }

    #[test]
    fn structural_errors_fail_the_whole_query() {
        assert!(parse_state("not json").is_err());
        assert!(parse_state(r#"{"windows":[]}"#).is_err());
        assert!(parse_state(r#"{"outputs":{}}"#).is_err());
        assert!(parse_state(r#"{"outputs":[42]}"#).unwrap().outputs[0].result.is_err());
    }

    #[test]
    fn empty_outputs_array_is_valid() {
        let state = parse_state(r#"{"outputs":[]}"#).unwrap();
        assert!(state.outputs.is_empty());
    }

    #[test]
    fn transform_maps_all_wlr_values_and_preserves_unknown() {
        assert_eq!(Transform::from_raw(0), Transform::Normal);
        assert_eq!(Transform::from_raw(1), Transform::Rotate90);
        assert_eq!(Transform::from_raw(2), Transform::Rotate180);
        assert_eq!(Transform::from_raw(3), Transform::Rotate270);
        assert_eq!(Transform::from_raw(4), Transform::Flipped);
        assert_eq!(Transform::from_raw(5), Transform::Flipped90);
        assert_eq!(Transform::from_raw(6), Transform::Flipped180);
        assert_eq!(Transform::from_raw(7), Transform::Flipped270);
        assert_eq!(Transform::from_raw(99), Transform::Unknown(99));
    }

    #[test]
    fn invalid_numbers_are_honest_per_item_errors() {
        // scale must be positive and finite
        let bad_scale = valid_output("DP-1").replace(r#""scale":1.5"#, r#""scale":0"#);
        let state = parse_state(&state_json(&bad_scale)).unwrap();
        assert!(state.outputs[0].result.as_ref().unwrap_err().contains("scale"));

        // negative refresh is rejected (as_u64 fails on -1)
        let bad_refresh = valid_output("DP-1").replace(r#""refreshMhz":59940"#, r#""refreshMhz":-1"#);
        let state = parse_state(&state_json(&bad_refresh)).unwrap();
        assert!(state.outputs[0].result.as_ref().unwrap_err().contains("refreshMhz"));

        // wrong type for a boolean
        let bad_bool = valid_output("DP-1").replace(r#""enabled":true"#, r#""enabled":"yes""#);
        let state = parse_state(&state_json(&bad_bool)).unwrap();
        assert!(state.outputs[0].result.as_ref().unwrap_err().contains("enabled"));

        // empty name
        let bad_name = valid_output("");
        let state = parse_state(&state_json(&bad_name)).unwrap();
        assert!(state.outputs[0].result.as_ref().unwrap_err().contains("name"));
    }

    #[test]
    fn parses_live_brightness_fixture() {
        let state = parse_brightness(LIVE_BRIGHTNESS).expect("live fixture must parse");
        assert_eq!(state.outputs.len(), 1);
        let item = &state.outputs[0];
        assert_eq!(item.name, "DP-3");
        let output = item.result.as_ref().expect("DP-3 must parse");
        assert_eq!(output.description, "AOC Q3279WG5B 0x0000D281 (DP-3)");
        assert_eq!(output.mechanism, BrightnessMechanism::Ddc);
        assert_eq!(output.status, BrightnessStatus::NoBus);
        assert_eq!(output.value, None);
        assert!(!output.pending && !output.refused);
        assert_eq!(output.max, 0);
        assert_eq!(output.seq, 0);
        assert!(!output.status.slider_visible());
        assert!(!output.status.slider_locked());
    }

    #[test]
    fn brightness_ready_value_and_slider_rules() {
        let json = r#"{"outputs":[{
            "name":"eDP-1","description":"Built-in","mechanism":"backlight",
            "state":"ready","value":0.8,"pending":true,"refused":false,
            "max":100,"seq":3}]}"#;
        let state = parse_brightness(json).unwrap();
        let output = state.outputs[0].result.as_ref().unwrap();
        assert_eq!(output.mechanism, BrightnessMechanism::Backlight);
        assert_eq!(output.status, BrightnessStatus::Ready);
        assert_eq!(output.value, Some(0.8));
        assert!(output.pending);
        assert_eq!(output.max, 100);
        assert_eq!(output.seq, 3);
        assert!(output.status.slider_visible());
        assert!(!output.status.slider_locked());

        assert!(BrightnessStatus::NotResponding.slider_visible());
        assert!(BrightnessStatus::NotResponding.slider_locked());
        for hidden in [
            BrightnessStatus::Probing,
            BrightnessStatus::Unsupported,
            BrightnessStatus::NoAnswer,
            BrightnessStatus::NoAccess,
            BrightnessStatus::NoBus,
            BrightnessStatus::Off,
            BrightnessStatus::Unknown("future".into()),
        ] {
            assert!(!hidden.slider_visible(), "{hidden:?} must not show a slider");
            assert!(!hidden.slider_locked());
        }
    }

    #[test]
    fn brightness_unknown_values_are_preserved_not_guessed() {
        let json = r#"{"outputs":[{
            "name":"DP-9","description":"","mechanism":"vendor-x",
            "state":"half-asleep","value":null,"pending":false,
            "refused":false,"max":0,"seq":0}]}"#;
        let state = parse_brightness(json).unwrap();
        let output = state.outputs[0].result.as_ref().unwrap();
        assert_eq!(output.mechanism, BrightnessMechanism::Unknown("vendor-x".into()));
        assert_eq!(output.status, BrightnessStatus::Unknown("half-asleep".into()));
        assert!(!output.status.slider_visible());
    }

    #[test]
    fn brightness_errors_are_honest() {
        // value out of range
        let json = r#"{"outputs":[{"name":"DP-1","description":"","mechanism":"ddc",
            "state":"ready","value":1.5,"pending":false,"refused":false,"max":100,"seq":1}]}"#;
        let state = parse_brightness(json).unwrap();
        assert!(state.outputs[0].result.as_ref().unwrap_err().contains("value"));

        // value of the wrong type
        let json = r#"{"outputs":[{"name":"DP-1","description":"","mechanism":"ddc",
            "state":"ready","value":"high","pending":false,"refused":false,"max":100,"seq":1}]}"#;
        let state = parse_brightness(json).unwrap();
        assert!(state.outputs[0].result.as_ref().unwrap_err().contains("value"));

        // structural problems fail the whole query
        assert!(parse_brightness("not json").is_err());
        assert!(parse_brightness(r#"{"outputs":null}"#).is_err());

        // one broken entry does not hide the others
        let json = format!(
            "{},{}",
            r#"{"name":"DP-1","description":"","mechanism":"ddc","state":"ready","value":0.5,"pending":false,"refused":false,"max":100,"seq":1}"#,
            r#"{"name":"DP-2","description":""}"#
        );
        let state = parse_brightness(&format!(r#"{{"outputs":[{json}]}}"#)).unwrap();
        assert!(state.outputs[0].result.is_ok());
        assert!(state.outputs[1].result.is_err());
        assert_eq!(state.outputs[1].name, "DP-2");
    }

    #[test]
    fn brightness_set_command_builds_valid_lines() {
        assert_eq!(
            build_brightness_set_command("DP-3", 0.75).unwrap(),
            "brightness DP-3 0.75"
        );
        assert_eq!(
            build_brightness_set_command("eDP-1", 1.0).unwrap(),
            "brightness eDP-1 1"
        );
        assert_eq!(
            build_brightness_set_command("DP-3", 0.0).unwrap(),
            "brightness DP-3 0"
        );
        // 63 bytes is the compositor's limit and must be accepted
        let name63 = "a".repeat(63);
        assert_eq!(
            build_brightness_set_command(&name63, 0.5).unwrap(),
            format!("brightness {name63} 0.5")
        );
    }

    #[test]
    fn brightness_set_command_rejects_invalid_input() {
        // empty and over-long names (compositor limit: 63 bytes)
        assert!(build_brightness_set_command("", 0.5).is_err());
        assert!(build_brightness_set_command(&"a".repeat(64), 0.5).is_err());
        // whitespace breaks the space-separated, line-based protocol
        assert!(build_brightness_set_command("DP 3", 0.5).is_err());
        assert!(build_brightness_set_command("DP-3\nlogout", 0.5).is_err());
        assert!(build_brightness_set_command(" DP-3", 0.5).is_err());
        // value must be finite and within 0..=1 (compositor's own rule)
        assert!(build_brightness_set_command("DP-3", -0.1).is_err());
        assert!(build_brightness_set_command("DP-3", 1.5).is_err());
        assert!(build_brightness_set_command("DP-3", f64::NAN).is_err());
        assert!(build_brightness_set_command("DP-3", f64::INFINITY).is_err());
    }

    #[test]
    fn old_single_output_visibility_and_scale_recommendation() {
        assert!(!arrangement_visible(1));
        assert!(!disconnect_visible(1));
        assert!(advanced_visible(1, 74_968));
        assert!(!advanced_visible(1, 0));
        assert!(arrangement_visible(2));
        assert!(disconnect_visible(2));
        assert!(advanced_visible(2, 0));
        assert_eq!(recommended_scale(1440), 1.0);
        assert_eq!(recommended_scale(1600), 1.25);
        assert_eq!(recommended_scale(2160), 1.5);
        assert_eq!(DISPLAY_SCALES.len(), 8);
    }

    #[test]
    fn edid_preferred_resolution_is_verified_and_never_guessed() {
        fn fixture(feature: bool) -> Vec<u8> {
            let mut edid = vec![0u8; 128];
            edid[..8].copy_from_slice(&[0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00]);
            edid[18] = 1;
            edid[19] = 4;
            edid[24] = if feature { 0x02 } else { 0 };
            // First DTD of the real AOC fixture: 2560x1440 at 59.95055 Hz.
            edid[54..72].copy_from_slice(&[
                0x56, 0x5e, 0x00, 0xa0, 0xa0, 0xa0, 0x29, 0x50,
                0x30, 0x20, 0x35, 0x00, 0xd5, 0xac, 0x21, 0x00, 0x00, 0x1e,
            ]);
            let sum = edid.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
            edid[127] = 0u8.wrapping_sub(sum);
            edid
        }
        assert_eq!(
            preferred_resolution_from_edid(&fixture(true)).unwrap(),
            Some(PreferredResolution { width: 2560, height: 1440 })
        );
        assert_eq!(preferred_resolution_from_edid(&fixture(false)).unwrap(), None);
        let mut broken = fixture(true);
        broken[20] ^= 1;
        assert!(preferred_resolution_from_edid(&broken).is_err());
        assert!(preferred_resolution_from_edid(&[0u8; 64]).is_err());

        let state = parse_state(LIVE_STATE).unwrap();
        let mut output = state.outputs[0].result.as_ref().unwrap().clone();
        assert!(!output.current_mode_is_preferred());
        output.preferred_resolution = Some(PreferredResolution { width: 2560, height: 1440 });
        assert!(output.current_mode_is_preferred());
        output.preferred_resolution = Some(PreferredResolution { width: 1920, height: 1080 });
        assert!(!output.current_mode_is_preferred());
        output.mode.preferred = Some(true);
        assert!(output.current_mode_is_preferred());
    }

    #[test]
    fn socket_path_validation() {
        assert_eq!(
            compositor_socket_path_from("/run/user/1000", "wayland-0").unwrap(),
            PathBuf::from("/run/user/1000/mica-wayland-0.sock")
        );
        assert!(compositor_socket_path_from("relative/dir", "wayland-0").is_err());
        for bad in ["", ".", "..", "../etc", "a/b", "way land", "wayland\n"] {
            assert!(
                compositor_socket_path_from("/run/user/1000", bad).is_err(),
                "{bad:?} must be rejected"
            );
        }
    }
}
