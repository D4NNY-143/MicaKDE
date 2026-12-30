//! Audio-Backend: PipeWire/WirePlumber über die installierten Werkzeuge
//! `pw-dump`, `wpctl`, `pw-metadata`, `pw-cli` und `busctl` (D-Bus).
//!
//! Vorbild sind die drei Sound-Seiten der alten App (`SoundPage.qml`,
//! `SoundDevicePage.qml`, `VolumeMixerPage.qml`) und deren natives Modell
//! (`common/audio`, `docs/audio.md` §5–§8). Die alte App spricht
//! libwireplumber direkt; dieses Modul liest denselben Zustand über
//! `pw-dump` (JSON) und schreibt über `wpctl` / `pw-metadata` / `pw-cli`,
//! damit WirePlumber weiter die policy macht und alles Gespeicherte
//! (`~/.local/state/wireplumber`) für andere Werkzeuge (`wpctl`,
//! pavucontrol) genauso gilt.
//!
//! Gelesen wird (nur lesend, mit Zeitlimit und begrenzter JSON-Größe):
//! - Geräte (Soundkarten, Bluetooth-Headsets): Name, Beschreibung, Icon,
//!   Profile (`EnumProfile`) mit Verfügbarkeit und Priorität, aktives
//!   Profil (`Profile`), aus-Zustand ("off"-Profil aktiv).
//! - Endpunkte (Outputs = `Audio/Sink`, Inputs = `Audio/Source`): Name
//!   (`node.name`), Beschreibung, Icon, Lautstärke und Stummschaltung
//!   (pro Kanal, kubische Skala wie `wpctl`), Balance, Standard-Gerät,
//!   Verfügbarkeit (Route des Geräts), Volume-Schrittweite, Formate und
//!   Sampleraten (`EnumFormat`, `mica.audio.rates`/`mica.audio.formats`,
//!   `audio.allowed-rates`, `audio.format`), laufendes Format nur solange
//!   der Knoten läuft.
//! - Streams/Apps (`Stream/Output/Audio`, `Stream/Input/Audio`): App-
//!   Identität, Lautstärke, Stummschaltung, verbundenes Ziel (Links),
//!   gewähltes Ziel (`target.object` in den `default`-Metadaten), Lauf-
//!   zustand, Sample-Rate.
//! - Standard-Ausgabe/-Eingabe (`default.audio.sink`/`default.audio.source`
//!   in den `default`-Metadaten) und System-Samplerate (`clock.rate`,
//!   `clock.allowed-rates` in den `settings`-Metadaten).
//!
//! Lautstärke-Skala: `pw-dump` meldet `channelVolumes` **linear**; `wpctl`
//! und die alte App zeigen **kubisch** (cbrt). Dieses Modul rechnet beim
//! Lesen linear → kubisch um und beim Schreiben (Balance über `pw-cli`)
//! kubisch → linear zurück. Verifiziert am Livesystem: Knoten 46
//! `channelVolumes [0.063997]` ↔ `wpctl get-volume 46` = 0.40 (0.4³ = 0.064).
//!
//! Schreibende Funktionen (`set_*`, `restart_audio`) sind **nur Code**: Sie
//! wurden bei der Erstellung nicht ausgeführt (keine Lautstärke-Änderungen,
//! kein Neustart, keine Testtöne) und verifizieren jedes Schreiben durch
//! erneutes Lesen. Schlägt die Verifikation fehl, melden sie einen
//! ehrlichen Fehler, statt Erfolg vorzutäuschen. Keine interaktiven
//! Prompts, kein pkexec.
//!
//! Bewusste Grenzen (ehrlich statt erfunden):
//! - App-Namen/Icons kommen roh aus den Stream-Properties
//!   (`application.name`, `application.icon-name`); die alte App löst sie
//!   zusätzlich über `.desktop`-Dateien auf (Resolver `audioAppResolver`).
//! - Umbenennungen aus `~/.config/wireplumber/wireplumber.conf.d/90-mica.conf`
//!   werden nicht ausgewertet; WirePlumber wendet sie beim Erzeugen der
//!   Knoten ohnehin an, sichtbar ist hier der aktuelle `node.description`.
//! - Die Balance eines stummen Endpunkts liest sich als 0 (gerade); die alte
//!   App merkt sich die Balance aus lauten Phasen über Snapshots hinweg.
//! - `set_sample_rate` schreibt nur die Laufzeit-Metadaten; die persistente
//!   Datei `~/.config/pipewire/pipewire.conf.d/90-mica.conf` schreibt dieses
//!   Modul nicht.
//! - Pegelmesser (LevelMeter) und Testton brauchen eigene `pw_stream`-Streams
//!   und sind hier nicht implementiert.

#![allow(dead_code)] // Complete backend API; the UI integrates it in page waves.

use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Map, Value};

/// Reine Snapshot-Diffs und kapazitätsbasierte Empfehlungen. Dieses Modul
/// enthält bewusst keine Apply-/Schreibfunktion; die Parent-Integration muss
/// Empfehlungen frisch auflösen, bestätigen und anschließend zurücklesen.
#[path = "audio_policy.rs"]
pub mod audio_policy;
#[allow(unused_imports)]
pub use audio_policy::*;

/// Polling-Integration: entprellt Hotplug-Meldungen, ohne selbst zu schreiben.
#[path = "audio_hotplug.rs"]
pub mod audio_hotplug;
#[allow(unused_imports)]
pub use audio_hotplug::*;

// ---------------------------------------------------------------------------
// Vertrauenswürdige Werkzeuge: absolute Pfade, zur Laufzeit geprüft
// ---------------------------------------------------------------------------

/// `wpctl` (WirePlumber): Lautstärke, Stummschaltung, Standard-Gerät, Profile.
const WPCTL: &str = "/usr/bin/wpctl";
/// `pw-dump` (PipeWire): der komplette Graph als JSON — die Lese-Quelle.
const PW_DUMP: &str = "/usr/bin/pw-dump";
/// `pw-metadata` (PipeWire): Metadaten schreiben (`target.object`, Samplerate).
const PW_METADATA: &str = "/usr/bin/pw-metadata";
/// `pw-cli` (PipeWire): Parameter setzen (Balance über `Props`).
const PW_CLI: &str = "/usr/bin/pw-cli";
/// `busctl`: D-Bus-Aufrufe, im Projekt schon benutzt (system.rs, bluetooth.rs).
const BUSCTL: &str = "/usr/bin/busctl";

/// Zeitlimit für lesende Aufrufe. `pw-dump` auf einem vollen Graph kann
/// kurz dauern; 10 s sind großzügig bemessen.
const TIMEOUT_READ: Duration = Duration::from_secs(10);
/// Zeitlimit für schreibende Aufrufe.
const TIMEOUT_WRITE: Duration = Duration::from_secs(15);
/// Wie lange nach `restart_audio` auf PipeWire gewartet wird.
const RESTART_WAIT: Duration = Duration::from_secs(20);
/// Obere Grenze für die JSON-Antwort von `pw-dump` (begrenztes Parsen).
/// Live measured: ~240 KiB auf diesem System.
const MAX_JSON_BYTES: usize = 16 * 1024 * 1024;
/// Obere Grenze für die Zahl der Graph-Objekte.
const MAX_OBJECTS: usize = 20_000;
/// Obere Grenze für Profile pro Gerät und Kanäle pro Knoten.
const MAX_PROFILES: usize = 256;
const MAX_CHANNELS: usize = 64;

fn executable_file(path: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(Path::new(path))
        .map(|meta| meta.is_file() && meta.mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Ehrlicher Fehler, wenn ein Werkzeug fehlt oder nicht ausführbar ist.
fn require_executable(path: &str) -> Result<(), String> {
    if executable_file(path) {
        Ok(())
    } else {
        Err(format!("{path} fehlt oder ist nicht ausführbar"))
    }
}

// ---------------------------------------------------------------------------
// Kommando-Ausführung (Muster aus network.rs: Threads gegen Pipe-Deadlock,
// Polling mit Zeitlimit, Kill bei Überschreitung)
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
    require_executable(program)?;
    let mut command = Command::new(program);
    command
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    let mut child = command
        .spawn()
        .map_err(|error| format!("{program} konnte nicht gestartet werden: {error}"))?;

    // Beide Pipes auf eigenen Threads leeren, damit ein gesprächiges Kind
    // nie gegen einen vollen Pipe-Puffer deadlockted.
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

/// Striktes Capture: Exit-Code ungleich 0 ist ein Fehler.
fn capture(program: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
    let output = run(program, args, timeout)?;
    if !output.success {
        let detail = output.stderr.trim();
        if detail.is_empty() {
            return Err(format!("{program} {}: Exitstatus {}", args.join(" "), output.code));
        }
        return Err(format!("{program} {}: {detail}", args.join(" ")));
    }
    Ok(output.stdout)
}

// ---------------------------------------------------------------------------
// Reine Hilfsfunktionen (portiert aus common/audio/model.h, volumesteps.h,
// audio.cpp, core.cpp der alten App) — ohne Seiteneffekte, separat testbar
// ---------------------------------------------------------------------------

/// Die Standard-Sampleraten, die Mica anbietet (docs/audio.md §8.1).
pub const STANDARD_RATES: [u32; 6] = [44100, 48000, 88200, 96000, 176400, 192000];

/// Eine Liste, wie SPA-JSON sie schreibt ("[ 44100 48000 ]",
/// "[ \"S16LE\" ]"): Klammern ab, Kommas zu Leerzeichen, Anführungszeichen
/// weg. Port von `parseList` (model.h).
pub fn parse_spa_list(text: &str) -> Vec<String> {
    let mut list = text.trim();
    if let Some(rest) = list.strip_prefix('[') {
        list = rest;
    }
    if let Some(rest) = list.strip_suffix(']') {
        list = rest;
    }
    list.replace(',', " ")
        .replace('"', "")
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// Kanal-Positionen ("[ FL FR ]", "FL,FR" -> FL, FR). Port von
/// `parsePositions` (core.cpp): wie `parse_spa_list`, aber ohne das
/// Entfernen von Anführungszeichen.
pub fn parse_positions(text: &str) -> Vec<String> {
    text.replace(['[', ']'], "")
        .replace(',', " ")
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// Sampleraten aus einer SPA-JSON-Liste; nur positive, dedupliziert.
/// Port von `parseRates` (model.h).
pub fn parse_rates(text: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for item in parse_spa_list(text) {
        if let Ok(rate) = item.parse::<u32>() {
            if rate > 0 && !out.contains(&rate) {
                out.push(rate);
            }
        }
    }
    out
}

/// Die Bittiefe eines Sample-Formats ("S24_32LE" -> 24, "F32P" -> 32);
/// 0: unbekannt. Port von `formatBits` (model.h).
pub fn format_bits(format: &str) -> u32 {
    if format.starts_with("S24") {
        24
    } else if format.starts_with("S16") || format.starts_with("U16") {
        16
    } else if format.starts_with("S32") || format.starts_with("F32") || format.starts_with("U32") {
        32
    } else if format.starts_with("F64") {
        64
    } else if format.starts_with("S8") || format.starts_with("U8") {
        8
    } else {
        0
    }
}

/// Linear → kubisch (die Skala, die `wpctl` und die alte App zeigen).
/// `pw-dump` meldet `channelVolumes` linear; 1.0 = 100 % in beiden Skalen.
pub fn linear_to_cubic(linear: f64) -> f64 {
    if linear <= 0.0 {
        0.0
    } else {
        linear.powf(1.0 / 3.0)
    }
}

/// Kubisch → linear (für Schreibzugriffe auf `Props`/`Route`).
pub fn cubic_to_linear(cubic: f64) -> f64 {
    let clamped = cubic.clamp(0.0, 1.0);
    clamped * clamped * clamped
}

// --- Lautstärke-Raster (Port von volumesteps.h) ---

/// Ab so wenigen Geräte-Positionen funktioniert das gerade Raster.
pub const EVEN_GRID: i32 = 50;
/// Die absolute Toleranz, mit der ein Schreiben bestätigt wird.
pub const READBACK_TOLERANCE: f64 = 0.006;

/// Die Intervalle zwischen den Geräte-Positionen aus PipeWires
/// `volumeStep` (1 / Zahl der Positionen, Route-Parameter): Bluetooth
/// A2DP 128 Positionen -> 127, HFP 16 -> 15; Soundkarten sind continuously
/// (65536). Ohne `volumeStep` (0): continuously -> gerades Raster.
pub fn volume_intervals(volume_step: f64) -> i32 {
    if !(volume_step > 0.0) || volume_step >= 1.0 {
        return EVEN_GRID;
    }
    std::cmp::max(1, (1.0 / volume_step).round() as i32 - 1)
}

/// Das Raster, auf dem sich die Lautstärke bewegt: 2 Punkte oder die
/// eigenen Positionen des Geräts, wenn sie weiter auseinander liegen.
pub fn volume_grid(device_intervals: i32) -> i32 {
    std::cmp::min(device_intervals, EVEN_GRID)
}

/// Der nächste Rasterpunkt in `direction`-Richtung (Port von `step`).
pub fn volume_step(value: f64, direction: i32, device_intervals: i32) -> f64 {
    let n = volume_grid(device_intervals);
    let position = value.clamp(0.0, 1.0) * f64::from(n);
    let nearest = position.round();
    // Ein Gerät mit mehr Positionen als das Raster setzt die nächste zu
    // der angefragten: bis zu einer halben eigenen Schrittweite entfernt.
    // Halbe Geräte-Schrittweite in Raster-Einheiten (position läuft 0..n).
    let device_error = if device_intervals > n {
        0.5 * f64::from(n) / f64::from(device_intervals) + 1e-9
    } else {
        0.0
    };
    let aligned = if (position - nearest).abs()
        < (READBACK_TOLERANCE * f64::from(n)).max(device_error)
    {
        nearest
    } else {
        position
    };
    let next = if direction > 0 {
        aligned.floor() + 1.0
    } else {
        aligned.ceil() - 1.0
    };
    next.clamp(0.0, f64::from(n)) / f64::from(n)
}

/// Der nächste Rasterpunkt (ein von Hand gezogener Regler). Port von `snap`.
pub fn volume_snap(value: f64, device_intervals: i32) -> f64 {
    let n = volume_grid(device_intervals);
    (value * f64::from(n)).round().clamp(0.0, f64::from(n)) / f64::from(n)
}

/// Die Toleranz für die Lesebestätigung eines Lautstärke-Schreibens, in
/// Lautstärke-Einheiten (0..1): die größere aus absoluter Toleranz und
/// halber Geräte-Schrittweite, wenn das Gerät feiner ist als das Raster
/// (60 % auf 64 Intervallen liest sich als 59.375 % zurück; die halbe
/// Schrittweite 0.5/64 = 0.0078 deckt das ab). Port der Toleranz-Logik
/// aus `step` (volumesteps.h), von Raster- in Lautstärke-Einheiten
/// umgerechnet.
pub fn readback_tolerance(device_intervals: i32) -> f64 {
    let n = volume_grid(device_intervals);
    if device_intervals > n {
        READBACK_TOLERANCE.max(0.5 / f64::from(device_intervals) + 1e-9)
    } else {
        READBACK_TOLERANCE
    }
}

// --- Balance (Port aus model.h) ---

/// Welche Seite ein Kanal hat: -1 links, 1 rechts, 0 keiner (Center, LFE,
/// Mono, Aux) — so zählt PulseAudios Balance.
pub fn side_of(position: &str) -> i32 {
    const LEFT: [&str; 12] = [
        "FL", "RL", "SL", "FLC", "RLC", "FLW", "FLH", "TFL", "TRL", "TSL", "TFLC", "LLFE",
    ];
    const RIGHT: [&str; 12] = [
        "FR", "RR", "SR", "FRC", "RRC", "FRW", "FRH", "TFR", "TRR", "TSR", "TFRC", "RLFE",
    ];
    if LEFT.contains(&position) {
        -1
    } else if RIGHT.contains(&position) {
        1
    } else {
        0
    }
}

/// Kanäle auf beiden Seiten: die Balance ist einstellbar.
pub fn has_stereo(positions: &[String]) -> bool {
    let mut left = false;
    let mut right = false;
    for position in positions {
        left = left || side_of(position) < 0;
        right = right || side_of(position) > 0;
    }
    left && right
}

/// Die Links/Rechts-Balance (-1 nur links, 1 nur rechts, 0 beide gleich),
/// wie PulseAudio sie rechnet. Port von `stereoBalance`.
pub fn stereo_balance(positions: &[String], channels: &[f64]) -> f64 {
    let mut left = 0.0_f64;
    let mut right = 0.0_f64;
    for (i, channel) in channels.iter().enumerate() {
        match positions.get(i).map(|p| side_of(p)).unwrap_or(0) {
            -1 => left = left.max(*channel),
            1 => right = right.max(*channel),
            _ => {}
        }
    }
    if left == right {
        return 0.0;
    }
    if left > right {
        -(1.0 - right / left)
    } else {
        1.0 - left / right
    }
}

/// Die Kanäle mit neuer Balance: die lautere Seite behält ihren Pegel, die
/// andere wird heruntergeregelt; Center und LFE bleiben unangetastet.
/// Port von `withStereoBalance`.
pub fn with_stereo_balance(positions: &[String], channels: &[f64], balance: f64) -> Vec<f64> {
    let balance = balance.clamp(-1.0, 1.0);
    let mut left = 0.0_f64;
    let mut right = 0.0_f64;
    for (i, channel) in channels.iter().enumerate() {
        match positions.get(i).map(|p| side_of(p)).unwrap_or(0) {
            -1 => left = left.max(*channel),
            1 => right = right.max(*channel),
            _ => {}
        }
    }
    let loudest = left.max(right);
    let new_left = if balance <= 0.0 { loudest } else { (1.0 - balance) * loudest };
    let new_right = if balance >= 0.0 { loudest } else { (1.0 + balance) * loudest };
    let mut out = channels.to_vec();
    for (i, item) in out.iter_mut().enumerate() {
        let side = positions.get(i).map(|p| side_of(p)).unwrap_or(0);
        if side == 0 {
            continue;
        }
        let from = if side < 0 { left } else { right };
        let to = if side < 0 { new_left } else { new_right };
        *item = if from > 0.0 { *item * to / from } else { to }.clamp(0.0, 1.0);
    }
    out
}

/// Jeder Kanal über dem lautesten; in Stille leer. Port von `balanceOf`.
pub fn balance_of(channels: &[f64]) -> Vec<f64> {
    let loudest = channels.iter().copied().fold(0.0_f64, f64::max);
    if loudest <= 0.0 {
        return Vec::new();
    }
    channels.iter().map(|c| c / loudest).collect()
}

/// Eine neue Gesamtlautstärke mit gehaltener Balance: jeder Kanal wird mit
/// demselben Faktor skaliert, sodass der lauteste auf `volume` landet.
/// Aus Stille gibt `balance` (jeder Kanal über dem lautesten, gemerkt
/// solange die Lautstärke oben war) die Form zurück; ohne sie sind alle
/// Kanäle gleich. Port von `scaledChannels`.
pub fn scaled_channels(channels: &[f64], volume: f64, balance: &[f64]) -> Vec<f64> {
    let volume = volume.clamp(0.0, 1.0);
    let loudest = channels.iter().copied().fold(0.0_f64, f64::max);
    let mut out = Vec::with_capacity(channels.len());
    for (i, channel) in channels.iter().enumerate() {
        let shape = if loudest > 0.0 {
            channel / loudest
        } else if balance.len() == channels.len() {
            balance[i]
        } else {
            1.0
        };
        out.push((shape * volume).clamp(0.0, 1.0));
    }
    out
}

// --- System-Samplerate (Port aus audio.cpp/model.h) ---

/// Die Standard-Rate (clock.rate) für diese erlaubten Raten. PipeWire
/// verwirft eine Allowed-Liste ohne seine Default-Rate und behält
/// [ 48000 ], daher ist eine einzelne Rate auch die Default-Rate; sonst
/// PipeWires eigene, 48000. Port von `defaultRateFor`.
pub fn default_rate_for(rates: &[u32]) -> u32 {
    if rates.len() == 1 || !rates.contains(&48000) {
        rates.first().copied().unwrap_or(48000)
    } else {
        48000
    }
}

/// Die Raten des Graphen, wie Mica sie nennt: 0 = "Automatic", eine Rate =
/// fest, -1 = irgendetwas anderes ("custom"). Port von `sampleRateOf`.
pub fn sample_rate_of(allowed_rates: &[u32], clock_rate: u32) -> i64 {
    let mut rates = allowed_rates.to_vec();
    rates.sort_unstable();
    if rates == STANDARD_RATES {
        return 0;
    }
    if rates.len() == 1 && rates[0] > 0 && STANDARD_RATES.contains(&rates[0]) {
        return i64::from(rates[0]);
    }
    if rates.is_empty() {
        return if clock_rate > 0 { i64::from(clock_rate) } else { 48000 };
    }
    -1
}

/// Der Modus zur Rate: "automatic", "fixed", "custom". Port von
/// `sampleRateModeOf`.
pub fn sample_rate_mode(rate: i64) -> &'static str {
    if rate == 0 {
        "automatic"
    } else if rate > 0 {
        "fixed"
    } else {
        "custom"
    }
}

// --- Icons (Port von `iconFor`, core.cpp) ---

/// Ein Theme-Icon für einen Endpunkt ohne eigenes.
pub fn icon_for(direction: Direction, form_factor: &str, bus: &str, name: &str) -> String {
    if form_factor == "headset" || form_factor == "hands-free" || form_factor == "handset" {
        return "audio-headset".into();
    }
    if form_factor == "headphone" {
        return "audio-headphones".into();
    }
    if form_factor == "webcam" {
        return "camera-web".into();
    }
    let lower = name.to_lowercase();
    if lower.contains("hdmi") || lower.contains("displayport") {
        return "video-display".into();
    }
    if direction == Direction::Input {
        return "audio-input-microphone".into();
    }
    if bus == "bluetooth" {
        "audio-headphones".into()
    } else {
        "audio-speakers".into()
    }
}

// --- wpctl-Text (kompatibel zu system.rs `volume`) ---

/// Parst die Ausgabe von `wpctl get-volume`: "Volume: 1.00" optional mit
/// " [MUTED]". Liefer (Lautstärke, stumm). Dieselbe Lesart wie in
/// system.rs, damit beide Module übereinstimmen.
pub fn parse_wpctl_volume(text: &str) -> Result<(f32, bool), String> {
    let value = text
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| format!("Lautstärke fehlt in: {text}"))?
        .parse::<f32>()
        .map_err(|error| format!("Lautstärke ist ungültig: {error}"))?;
    Ok((value, text.contains("[MUTED]")))
}

/// Formatiert eine Lautstärke für `wpctl set-volume` (kubische Skala,
/// zwei Nachkommastellen wie system.rs).
pub fn format_volume_arg(value: f64) -> String {
    format!("{:.2}", value.clamp(0.0, 1.0))
}

/// Formatiert eine SPA-JSON-Ratenliste ("[ 44100 48000 ]"), wie
/// `setAllowedRates` sie in die `settings`-Metadaten schreibt.
pub fn format_rates_arg(rates: &[u32]) -> String {
    let list = rates
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    format!("[ {list} ]")
}

// ---------------------------------------------------------------------------
// Modell (entspricht den Feldern, die die alten QML-Seiten lesen)
// ---------------------------------------------------------------------------

/// Die Richtung eines Endpunkts oder Streams.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Direction {
    #[default]
    Output,
    Input,
}

impl Direction {
    /// Der Kind-String der alten QML-Seiten ("output" / "input").
    pub fn kind(self) -> &'static str {
        match self {
            Direction::Output => "output",
            Direction::Input => "input",
        }
    }
}

/// Die gemeldete Verfügbarkeit. `Unknown` ist nicht dasselbe wie ein
/// verifiziertes "yes": Die alte boolesche UI-Sicht darf unknown weiterhin
/// anzeigen, eine automatische Policy-Entscheidung darf es nicht als Beweis
/// verwenden.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Availability {
    Yes,
    No,
    #[default]
    Unknown,
}

impl Availability {
    pub fn from_pipewire(value: &str) -> Self {
        match value {
            "yes" => Self::Yes,
            "no" => Self::No,
            _ => Self::Unknown,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Yes => "yes",
            Self::No => "no",
            Self::Unknown => "unknown",
        }
    }
}

/// Eines der Profile eines Geräts (EnumProfile).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileInfo {
    pub index: i64,
    pub name: String,
    pub description: String,
    /// False, wenn das Nötige fehlt (HDMI ohne Monitor). "unknown" gilt
    /// wie in der alten App als verfügbar; nur "no" ist unavailable.
    pub available: bool,
    /// Die unverkürzte Meldung; für Policy-Entscheidungen maßgeblich.
    pub availability: Availability,
    pub priority: i64,
}

/// Eine Soundkarte oder ein Bluetooth-Headset (Audio/Device).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceInfo {
    /// Laufzeit-Objekt-ID, niemals Identität über Snapshots hinweg.
    pub id: u64,
    /// object.serial: nur Fallback-/Sekundäridentität, keine Objekt-ID.
    pub serial: u64,
    /// device.name: stabil über Neustarts hinweg.
    pub name: String,
    pub description: String,
    pub icon: String,
    pub bluetooth: bool,
    pub profiles: Vec<ProfileInfo>,
    /// Der Index des aktiven Profils; -1: unbekannt. Für Empfehlungen wird
    /// der Profilname frisch aufgelöst, nicht dieser laufzeitabhängige Index.
    pub profile: i64,
    /// Name aus dem Profile-Parameter, auch wenn EnumProfile fehlt.
    pub active_profile_name: String,
    /// Ausgeschaltet: das "off"-Profil ist aktiv.
    pub off: bool,
}

impl DeviceInfo {
    /// Das aktive Profil, wenn bekannt.
    pub fn active_profile(&self) -> Option<&ProfileInfo> {
        self.profiles.iter().find(|p| p.index == self.profile)
    }

    /// Aktiver Profilname ohne Abhängigkeit von EnumProfile oder Index.
    pub fn current_profile_name(&self) -> Option<&str> {
        if !self.active_profile_name.is_empty() {
            Some(&self.active_profile_name)
        } else {
            self.active_profile().map(|profile| profile.name.as_str())
        }
    }

    /// Das beste Profil zum Einschalten: verfügbar, nicht "off", höchste
    /// Priorität (SoundDevicePage.qml `bestProfile`).
    pub fn best_profile(&self) -> Option<&ProfileInfo> {
        let mut best: Option<&ProfileInfo> = None;
        for profile in &self.profiles {
            if profile.name != "off"
                && profile.available
                && best.map(|b| profile.priority > b.priority).unwrap_or(true)
            {
                best = Some(profile);
            }
        }
        best
    }
}

/// Ein Sample-Format mit seiner Bittiefe (eine pro Tiefe, tiefste zuerst).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormatInfo {
    pub name: String,
    pub bits: u32,
}

/// Eine App, die auf einem Endpunkt mit anderer Rate läuft ("converted").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConvertedApp {
    pub name: String,
    pub rate: u32,
}

/// Woher eine einzelne Format-Kombination stammt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CapabilitySource {
    /// Aus einem EnumFormat-Eintrag; Rate, Format und Layout gehören zusammen.
    #[default]
    EnumFormat,
    /// Aus dem laufenden Format beobachtet, nicht aus einer vollen Liste.
    Observed,
}

/// Eine tatsächlich exponierte EnumFormat-/Beobachtungs-Kombination.
///
/// Bewusst nicht in globale Raten-, Format- und Layout-Listen zerlegt: Die
/// Policy darf niemals eine Rate aus Eintrag A mit einem Format aus Eintrag B
/// kombinieren, wenn PipeWire diese Kombination nicht exponiert hat.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EndpointCapability {
    pub positions: Vec<String>,
    pub channels: u32,
    /// Exponierte Standard-Raten dieses Eintrags.
    pub rates: Vec<u32>,
    pub formats: Vec<String>,
    pub source: CapabilitySource,
}

/// Ein Output (Audio/Sink) oder Input (Audio/Source).
///
/// Entspricht den Feldern, die SoundPage.qml, SoundDevicePage.qml und
/// VolumeMixerPage.qml von `Audio.outputs`/`Audio.inputs` lesen.
/// Lautstärken sind kubisch (die Skala von `wpctl`), 1.0 = 100 %.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EndpointInfo {
    pub id: u64,
    pub serial: u64,
    /// node.name: stabil über Neustarts hinweg.
    pub name: String,
    pub description: String,
    pub icon: String,
    pub direction: Direction,
    /// Das Layout (audio.position: FL, FR ...).
    pub positions: Vec<String>,
    /// Die Position jedes Kanals aus channel_volumes (channelMap).
    pub volume_positions: Vec<String>,
    /// Eine Lautstärke pro Kanal, kubisch. Ein suspendierter Knoten kann
    /// weniger melden als Kanäle hat.
    pub channel_volumes: Vec<f64>,
    pub muted: bool,
    /// Die Gesamtlautstärke: der lauteste Kanal, auf 1.0 begrenzt
    /// (die alte App zeigt über 100 % als 100 %).
    pub volume: f64,
    /// Der Volume-Schritt des Geräts (volumeStep der Route, linear);
    /// 0.0: unbekannt.
    pub volume_step: f64,
    /// Die Raster-Intervalle daraus (volume_intervals); 50 bei unbekannt.
    pub intervals: i32,
    /// Hat links und rechts; dann bedeutet balance etwas.
    pub stereo: bool,
    /// -1 nur links .. 1 nur rechts; 0.0 bei nicht stereo oder in Stille.
    pub balance: f64,
    pub is_default: bool,
    /// False, wenn die Route des Geräts sagt, dass die Buchse raus ist.
    pub available: bool,
    /// Unverkürzte Routen-Verfügbarkeit für konservative Policy-Entscheidungen.
    pub availability: Availability,
    /// Die Geräte-ID; 0: keins (virtuell, Null-Senken). Nur Laufzeit-Referenz,
    /// niemals Snapshot-Identität; device_name ist die stabile Zuordnung.
    pub device_id: u64,
    /// Der Name des Geräts; "" bei virtuellen.
    pub device_name: String,
    pub bluetooth_address: String,
    /// Ein ALSA-Knoten: Rate und Format sind wählbar (docs/audio.md §8.1).
    pub can_format: bool,
    /// Was er gerade läuft (Format-Parameter); 0/"" solange er nicht läuft.
    pub rate: u32,
    pub format: String,
    pub bits: u32,
    /// Die Standard-Raten, die er kann (EnumFormat oder mica.audio.rates).
    /// Für Apply-Empfehlungen sind stattdessen capabilities maßgeblich.
    pub rates: Vec<u32>,
    /// Seine Sample-Formate, eine pro Tiefe, tiefste zuerst (UI-Kompatibilität).
    pub formats: Vec<FormatInfo>,
    /// Einzelne exponierte Rate/Format/Layout-Kombinationen für die Policy.
    pub capabilities: Vec<EndpointCapability>,
    /// Seine Einschränkungen (audio.allowed-rates), wer auch immer sie
    /// gesetzt hat.
    pub allowed_rates: Vec<u32>,
    /// Seine einzige erlaubte Rate; 0: er folgt dem System.
    pub fixed_rate: u32,
    /// audio.format; "" = unbekannt/best.
    pub fixed_format: String,
    /// Apps, die auf ihm mit anderer Rate laufen.
    pub converted: Vec<ConvertedApp>,
    /// Läuft der Knoten gerade (state == "running")?
    pub running: bool,
}

impl EndpointInfo {
    /// Die Positionen, zu denen channel_volumes gehören (wie die alte App:
    /// channelMap, wenn die Längen passen, sonst positions, sonst leer).
    pub fn effective_volume_positions(&self) -> Vec<String> {
        if self.volume_positions.len() == self.channel_volumes.len() && !self.volume_positions.is_empty() {
            self.volume_positions.clone()
        } else if self.positions.len() == self.channel_volumes.len() {
            self.positions.clone()
        } else {
            Vec::new()
        }
    }
}

/// Ein Playback- (Stream/Output/Audio) oder Recording-Stream
/// (Stream/Input/Audio).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreamInfo {
    pub id: u64,
    pub serial: u64,
    pub direction: Direction,
    /// Der Schlüssel der App: binary, sonst Name, sonst node.name.
    pub app_key: String,
    pub app_name: String,
    pub app_icon: String,
    pub app_binary: String,
    pub app_id: String,
    pub portal_app_id: String,
    pub node_name: String,
    pub media_role: String,
    /// Pro Kanal, kubisch.
    pub channel_volumes: Vec<f64>,
    pub muted: bool,
    /// min(1.0, lautester Kanal).
    pub volume: f64,
    /// Der Endpunkt, mit dem er verbunden ist; 0: keiner.
    pub endpoint_id: u64,
    /// Der für ihn gewählte Endpunkt (target.object) als node.name;
    /// "" : er folgt dem Standard-Gerät.
    pub target: String,
    pub running: bool,
    /// Seine Sample-Rate (Format); 0: nicht verhandelt.
    pub rate: u32,
    /// stream.monitor: ein Pegelmesser, keine App.
    pub monitor: bool,
    /// Nimmt einen Output auf (stream.capture.sink oder an einer Senke).
    pub captures_output: bool,
    /// Teil eines Filters (node.link-group) oder virtuell: keine App.
    pub internal: bool,
}

impl StreamInfo {
    /// Ein eigener Stream einer App, wie die Mixer ihn zeigen.
    pub fn is_app(&self) -> bool {
        !self.monitor && !self.captures_output && !self.internal
    }
}

/// Eine App im Mixer (VolumeMixerPage.qml): eine pro Programm, egal wie
/// viele Streams es hat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppInfo {
    pub key: String,
    pub name: String,
    pub icon: String,
    pub playing: bool,
    pub recording: bool,
    pub volume: f64,
    pub muted: bool,
    /// Der gewählte Output als node.name; "" : folgt dem Standard.
    pub output: String,
    pub output_description: String,
    /// Der gewählte Input als node.name; "" : folgt dem Standard.
    pub input: String,
    pub input_description: String,
    /// Die Stream-IDs der App (für Schreibzugriffe).
    pub stream_ids: Vec<u64>,
}

/// Die System-Samplerate (Sound › Advanced).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SampleRateInfo {
    /// Die `settings`-Metadaten sind da: die Raten sind bekannt.
    pub known: bool,
    /// "", "automatic", "fixed" oder "custom" ("" wenn unbekannt).
    pub mode: String,
    /// 0 = automatic, > 0 = feste Rate, -1 = custom.
    pub rate: i64,
    /// clock.rate (die Default-Rate des Graphen).
    pub clock_rate: u32,
    /// clock.allowed-rates.
    pub allowed_rates: Vec<u32>,
    /// Die angebotenen Auswahl-Raten (STANDARD_RATES).
    pub choices: Vec<u32>,
}

/// Ein Snapshot des Audio-Zustands, wie die alten Seiten ihn lesen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioState {
    /// PipeWire ist erreichbar (pw-dump lief und ein Core-Objekt ist da).
    pub available: bool,
    /// Die `default`-Metadaten sind da (WirePlumber läuft). Ohne sie sind
    /// die Standards unbekannt, nicht "keins".
    pub defaults_known: bool,
    /// node.name der Standard-Ausgabe; "" wenn unbekannt.
    pub default_output: String,
    /// node.name der Standard-Eingabe; "" wenn unbekannt.
    pub default_input: String,
    pub devices: Vec<DeviceInfo>,
    /// Alle Endpunkte (auch nicht verfügbare).
    pub endpoints: Vec<EndpointInfo>,
    /// Wie `Audio.outputs` der alten App: nicht verfügbare Outputs außer
    /// dem Standard sind herausgefiltert.
    pub outputs: Vec<EndpointInfo>,
    /// Wie `Audio.inputs`: alle Inputs (die alte App filtert hier nicht).
    pub inputs: Vec<EndpointInfo>,
    pub streams: Vec<StreamInfo>,
    pub apps: Vec<AppInfo>,
    pub sample_rate: SampleRateInfo,
    /// Ehrliche Fehler beim Lesen einzelner Teile.
    pub errors: Vec<String>,
}

impl AudioState {
    /// Der Standard-Output, wenn bekannt.
    pub fn default_output(&self) -> Option<&EndpointInfo> {
        self.outputs.iter().find(|e| e.is_default)
    }

    /// Der Standard-Input, wenn bekannt.
    pub fn default_input(&self) -> Option<&EndpointInfo> {
        self.inputs.iter().find(|e| e.is_default)
    }

    /// Die ausgeschalteten Geräte (SoundPage.qml `offDevices`).
    pub fn off_devices(&self) -> Vec<&DeviceInfo> {
        self.devices.iter().filter(|d| d.off).collect()
    }

    /// Ein Endpunkt nach node.name.
    pub fn endpoint(&self, name: &str) -> Option<&EndpointInfo> {
        self.endpoints.iter().find(|e| e.name == name)
    }

    /// Ein Gerät nach device.name.
    pub fn device(&self, name: &str) -> Option<&DeviceInfo> {
        self.devices.iter().find(|d| d.name == name)
    }
}

// ---------------------------------------------------------------------------
// JSON-Zugriffshelfer (pw-dump-Werte sind typisiert: String, Zahl, Bool)
// ---------------------------------------------------------------------------

fn obj_id(object: &Value) -> u64 {
    object.get("id").and_then(Value::as_u64).unwrap_or(0)
}

fn obj_type(object: &Value) -> &str {
    object.get("type").and_then(Value::as_str).unwrap_or("")
}

/// Der `info`-Block eines Objekts; Metadaten-Objekte tragen `props` und
/// `metadata` auf oberster Ebene statt unter `info`.
fn info_of(object: &Value) -> Option<&Map<String, Value>> {
    object.get("info").and_then(Value::as_object)
}

fn props_of(object: &Value) -> Option<&Map<String, Value>> {
    if let Some(info) = info_of(object) {
        if let Some(props) = info.get("props").and_then(Value::as_object) {
            return Some(props);
        }
    }
    object.get("props").and_then(Value::as_object)
}

fn params_of(object: &Value) -> Option<&Map<String, Value>> {
    info_of(object)?.get("params").and_then(Value::as_object)
}

/// Ein Property als String; Zahlen und Bools werden ihrer Textform
/// gelesen (pw-dump hält z. B. device.id als String, alsa.card als Zahl).
fn prop_string(props: &Map<String, Value>, key: &str) -> String {
    match props.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn prop_u64(props: &Map<String, Value>, key: &str) -> u64 {
    match props.get(key) {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

fn prop_i64(props: &Map<String, Value>, key: &str) -> Option<i64> {
    match props.get(key) {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.parse().ok(),
        _ => None,
    }
}

fn prop_f64(props: &Map<String, Value>, key: &str) -> Option<f64> {
    match props.get(key) {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.parse().ok(),
        _ => None,
    }
}

fn prop_bool(props: &Map<String, Value>, key: &str) -> bool {
    match props.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => s == "true" || s == "1",
        Some(Value::Number(n)) => n.as_i64().map(|v| v != 0).unwrap_or(false),
        _ => false,
    }
}

/// Ein JSON-Wert als f64 (Zahl oder String).
fn val_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// Ein JSON-Wert als u64 (Zahl oder String).
fn val_u64(value: &Value) -> Option<u64> {
    match value {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// Eine vorzeichenbehaftete Zahl (Profile-Indizes/Prioritäten können negativ
/// sein); fehlend oder ungültig bleibt ehrlich unbekannt.
fn val_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// Eine Zahl, die als SPA-Choice-Objekt vorliegen kann
/// ({"default": 48000, "min": ..., "max": ...} oder {"default": ..., "alt1": ...}).
/// Liefer (default, alle Werte, ist_range).
fn choice_values(value: &Value) -> (Option<f64>, Vec<f64>, bool) {
    match value {
        Value::Number(_) | Value::String(_) => {
            let single = val_f64(value);
            (single, single.into_iter().collect(), false)
        }
        Value::Object(map) => {
            let default = map.get("default").and_then(val_f64);
            let min = map.get("min").and_then(val_f64);
            let max = map.get("max").and_then(val_f64);
            if let (Some(min), Some(max)) = (min, max) {
                return (default, vec![default.unwrap_or(min), min, max], true);
            }
            let mut values = Vec::new();
            if let Some(default) = default {
                values.push(default);
            }
            // alt1, alt2, ... in numerischer Reihenfolge.
            let mut alts: Vec<(u32, f64)> = map
                .iter()
                .filter_map(|(key, value)| {
                    key.strip_prefix("alt")
                        .and_then(|rest| rest.parse::<u32>().ok())
                        .and_then(|index| val_f64(value).map(|v| (index, v)))
                })
                .collect();
            alts.sort_by_key(|(index, _)| *index);
            values.extend(alts.into_iter().map(|(_, v)| v));
            (default, values, false)
        }
        _ => (None, Vec::new(), false),
    }
}

// ---------------------------------------------------------------------------
// pw-dump parsen (rein: Text hinein, AudioState heraus — separat testbar)
// ---------------------------------------------------------------------------

/// Eine Route aus dem `Route`-Parameter eines Geräts: die Hardware-Seite
/// eines Endpunkts (Lautstärke, Stummschaltung, Schrittweite, Verfügbarkeit).
/// Die alte App liest sie über die mixer-api; `pw-dump` legt sie offen.
#[derive(Clone, Debug, Default)]
struct RouteRow {
    /// Das "device"-Feld der Route; matcht card.profile.device des Knotens.
    device: i64,
    direction: String,
    /// "yes" / "no" / "unknown".
    available: String,
    /// Linear (wie pw-dump sie meldet).
    channel_volumes: Vec<f64>,
    mute: bool,
    /// Linear; 0.0: unbekannt.
    volume_step: f64,
    channel_map: Vec<String>,
}

/// Die rohen Teile eines Geräts, die die Endpunkte später brauchen.
#[derive(Clone, Debug, Default)]
struct DeviceRaw {
    info: DeviceInfo,
    routes: Vec<RouteRow>,
    icon: String,
    form_factor: String,
    bus: String,
    bluetooth_address: String,
    bluez_path: String,
}

fn param_array<'a>(params: &'a Map<String, Value>, name: &str) -> Option<&'a Vec<Value>> {
    params.get(name).and_then(Value::as_array)
}

/// Der erste Objekteintrag eines Params-Arrays, der einen der Schlüssel
/// trägt (Props ist ein Array aus Objekten; der Mischer steht vorn).
fn first_object_with<'a>(array: &'a [Value], keys: &[&str]) -> Option<&'a Map<String, Value>> {
    array.iter().find_map(|item| {
        let object = item.as_object()?;
        keys.iter().any(|key| object.contains_key(*key)).then_some(object)
    })
}

/// Kanal-Lautstärken aus einem Props-/Route-Objekt, linear → kubisch.
fn channel_volumes_cubic(object: &Map<String, Value>) -> Vec<f64> {
    match object.get("channelVolumes").and_then(Value::as_array) {
        Some(array) => array
            .iter()
            .take(MAX_CHANNELS)
            .map(|value| linear_to_cubic(val_f64(value).unwrap_or(0.0)))
            .collect(),
        None => Vec::new(),
    }
}

/// Kanal-Namen aus einem Props-/Route-Objekt (channelMap).
fn channel_map(object: &Map<String, Value>) -> Vec<String> {
    match object.get("channelMap").and_then(Value::as_array) {
        Some(array) => array
            .iter()
            .take(MAX_CHANNELS)
            .filter_map(|value| value.as_str().map(str::to_owned))
            .collect(),
        None => Vec::new(),
    }
}

/// Standard-Raten aus einer SPA-Choice. Eine Range exponiert die enthaltenen
/// Standard-Raten; aus Min/Max allein wird keine einzelne Wunschrate erfunden.
fn rate_choice_values(value: &Value) -> Vec<u32> {
    let (_, values, is_range) = choice_values(value);
    let mut rates = Vec::new();
    for standard in STANDARD_RATES {
        let standard_f = f64::from(standard);
        let can = if is_range {
            values.len() >= 3 && standard_f >= values[1] && standard_f <= values[2]
        } else {
            values.contains(&standard_f)
        };
        if can {
            rates.push(standard);
        }
    }
    rates
}

/// Formatnamen aus einem String oder default/alt1/...-Choice.
fn format_choice_names(value: &Value) -> Vec<String> {
    let mut names = Vec::new();
    match value {
        Value::String(s) if !s.is_empty() => names.push(s.clone()),
        Value::Object(map) => {
            if let Some(default) = map.get("default").and_then(Value::as_str) {
                if !default.is_empty() {
                    names.push(default.to_owned());
                }
            }
            let mut alts: Vec<(u32, String)> = map
                .iter()
                .filter_map(|(key, value)| {
                    let index = key.strip_prefix("alt")?.parse::<u32>().ok()?;
                    value
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(|s| (index, s.to_owned()))
                })
                .collect();
            alts.sort_by_key(|(index, _)| *index);
            names.extend(alts.into_iter().map(|(_, name)| name));
        }
        _ => {}
    }
    let mut unique = Vec::new();
    for name in names {
        if !unique.contains(&name) {
            unique.push(name);
        }
    }
    unique
}

/// Kanalpositionen aus einer JSON-Liste oder SPA-Listenchreibweise.
fn position_choice_values(value: &Value) -> Vec<String> {
    match value {
        Value::Array(array) => array
            .iter()
            .take(MAX_CHANNELS)
            .filter_map(|value| value.as_str().map(str::to_owned))
            .collect(),
        Value::String(text) => parse_positions(text),
        _ => Vec::new(),
    }
}

/// Raten, Formate und — neu für die Policy — die zusammengehörigen
/// EnumFormat-Kombinationen. Die alten aggregierten Listen bleiben für die UI
/// erhalten; Empfehlungen verwenden ausschließlich `capabilities`.
fn enum_format_capabilities(
    params: &Map<String, Value>,
) -> (Vec<u32>, Vec<String>, Vec<EndpointCapability>) {
    let mut rates: Vec<u32> = Vec::new();
    let mut formats: Vec<String> = Vec::new();
    let mut capabilities = Vec::new();
    let Some(entries) = param_array(params, "EnumFormat") else {
        return (rates, formats, capabilities);
    };
    for entry in entries.iter().take(MAX_PROFILES) {
        let Some(object) = entry.as_object() else {
            continue;
        };
        let capability_rates = object.get("rate").map(rate_choice_values).unwrap_or_default();
        let capability_formats = object
            .get("format")
            .map(format_choice_names)
            .unwrap_or_default();
        let positions = object
            .get("position")
            .map(position_choice_values)
            .unwrap_or_default();
        let channels = object
            .get("channels")
            .and_then(val_u64)
            .unwrap_or(positions.len() as u64)
            .min(MAX_CHANNELS as u64) as u32;
        if positions.is_empty()
            && channels == 0
            && capability_rates.is_empty()
            && capability_formats.is_empty()
        {
            continue;
        }
        for rate in &capability_rates {
            if !rates.contains(rate) {
                rates.push(*rate);
            }
        }
        for format in &capability_formats {
            if !formats.contains(format) {
                formats.push(format.clone());
            }
        }
        capabilities.push(EndpointCapability {
            positions,
            channels,
            rates: capability_rates,
            formats: capability_formats,
            source: CapabilitySource::EnumFormat,
        });
    }
    rates.sort_unstable();
    (rates, formats, capabilities)
}

/// Das gerade verhandelte Format aus dem `Format`-Parameter; nur solange
/// der Knoten läuft liest die alte App es aus (ein idle Knoten behält
/// sein letztes Format). Liefer (rate, format).
fn current_format(params: &Map<String, Value>, running: bool) -> (u32, String) {
    if !running {
        return (0, String::new());
    }
    let Some(entries) = param_array(params, "Format") else {
        return (0, String::new());
    };
    for entry in entries.iter().take(MAX_CHANNELS) {
        let Some(object) = entry.as_object() else {
            continue;
        };
        let rate = object
            .get("rate")
            .map(|value| choice_values(value).0.unwrap_or(0.0) as u32)
            .unwrap_or(0);
        if rate > 0 {
            let format = object
                .get("format")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            return (rate, format);
        }
    }
    (0, String::new())
}

/// Ein Metadaten-Eintrag: (subject, key, value).
fn metadata_entries(object: &Value) -> Vec<(u64, String, Value)> {
    let mut out = Vec::new();
    if let Some(entries) = object.get("metadata").and_then(Value::as_array) {
        for entry in entries.iter().take(MAX_OBJECTS) {
            let subject = entry.get("subject").and_then(val_u64).unwrap_or(0);
            let key = entry
                .get("key")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let value = entry.get("value").cloned().unwrap_or(Value::Null);
            out.push((subject, key, value));
        }
    }
    out
}

/// Der Name aus einem Metadaten-Wert wie `default.audio.sink`: pw-dump
/// löst Spa:String:JSON zu einem Objekt {"name": "..."} auf; roh kann auch
/// ein JSON-String oder ein nackter Name stehen.
fn metadata_name(value: &Value) -> String {
    match value {
        Value::Object(map) => map
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.starts_with('{') {
                if let Ok(parsed) = serde_json::from_str::<Value>(trimmed) {
                    return metadata_name(&parsed);
                }
            }
            trimmed.trim_matches('"').to_owned()
        }
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// Parst die komplette `pw-dump`-Ausgabe in einen Snapshot.
///
/// Begrenzt: Die Textgröße prüft der Aufrufer (MAX_JSON_BYTES); hier sind
/// die Objekt-, Profil- und Kanalzahlen gedeckelt. Unbekanntes wird
/// ignoriert, Fehlendes als leer/0 abgebildet — erfunden wird nichts.
pub fn parse_pw_dump(text: &str) -> Result<AudioState, String> {
    if text.len() > MAX_JSON_BYTES {
        return Err(format!(
            "pw-dump-Antwort zu groß ({} Bytes, Limit {})",
            text.len(),
            MAX_JSON_BYTES
        ));
    }
    let root: Value = serde_json::from_str(text)
        .map_err(|error| format!("pw-dump lieferte ungültiges JSON: {error}"))?;
    let objects = root
        .as_array()
        .ok_or_else(|| "pw-dump: Wurzel ist kein JSON-Array".to_string())?;
    if objects.len() > MAX_OBJECTS {
        return Err(format!(
            "pw-dump: zu viele Objekte ({}, Limit {})",
            objects.len(),
            MAX_OBJECTS
        ));
    }

    let mut state = AudioState::default();
    let mut core_present = false;
    let mut devices_raw: Vec<DeviceRaw> = Vec::new();
    let mut nodes: Vec<&Value> = Vec::new();
    let mut port_node: HashMap<u64, u64> = HashMap::new();
    let mut links_raw: Vec<&Value> = Vec::new();
    let mut links: Vec<(u64, u64)> = Vec::new(); // (output-node, input-node)
    let mut default_entries: Option<Vec<(u64, String, Value)>> = None;
    let mut settings_entries: Option<Vec<(u64, String, Value)>> = None;

    // --- Erste Runde: Objekte sortieren ---
    for object in objects {
        match obj_type(object) {
            "PipeWire:Interface:Core" => core_present = true,
            "PipeWire:Interface:Device" => {
                let Some(props) = props_of(object) else {
                    continue;
                };
                if prop_string(props, "media.class") != "Audio/Device" {
                    continue;
                }
                devices_raw.push(parse_device(object, props));
            }
            "PipeWire:Interface:Node" => nodes.push(object),
            "PipeWire:Interface:Port" => {
                if let Some(props) = props_of(object) {
                    let node = prop_u64(props, "node.id");
                    if node != 0 {
                        port_node.insert(obj_id(object), node);
                    }
                }
            }
            "PipeWire:Interface:Link" => {
                // In der zweiten Runde auflösen (unten): Die alte App liest
                // link.output.node / link.input.node (Knoten-IDs); pw-dump
                // kann stattdessen Port-IDs nennen, deren Knoten dann erst
                // bekannt sein müssen.
                links_raw.push(object);
            }
            "PipeWire:Interface:Metadata" => {
                let name = props_of(object)
                    .map(|p| prop_string(p, "metadata.name"))
                    .unwrap_or_default();
                match name.as_str() {
                    "default" => default_entries = Some(metadata_entries(object)),
                    "settings" => settings_entries = Some(metadata_entries(object)),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    state.available = core_present;
    if !core_present {
        state.errors.push(
            "pw-dump lief, aber kein PipeWire-Core-Objekt gefunden (läuft PipeWire?)".into(),
        );
        return Ok(state);
    }

    // --- Zweite Runde: Links auflösen (nachdem alle Ports bekannt sind) ---
    for object in links_raw {
        let info = info_of(object);
        let props = props_of(object);
        let out_node = props
            .map(|p| prop_u64(p, "link.output.node"))
            .filter(|id| *id != 0)
            .or_else(|| {
                info.and_then(|i| i.get("output-port-id"))
                    .and_then(val_u64)
                    .and_then(|port| port_node.get(&port).copied())
            });
        let in_node = props
            .map(|p| prop_u64(p, "link.input.node"))
            .filter(|id| *id != 0)
            .or_else(|| {
                info.and_then(|i| i.get("input-port-id"))
                    .and_then(val_u64)
                    .and_then(|port| port_node.get(&port).copied())
            });
        if let (Some(out), Some(in_)) = (out_node, in_node) {
            if !links.contains(&(out, in_)) {
                links.push((out, in_));
            }
        }
    }

    // --- Geräte ---
    let mut routes_by_device: HashMap<u64, Vec<RouteRow>> = HashMap::new();
    for raw in &devices_raw {
        routes_by_device.insert(raw.info.id, raw.routes.clone());
        state.devices.push(raw.info.clone());
    }

    // --- default-Metadaten: Standards und Stream-Ziele ---
    let mut targets_raw: HashMap<u64, String> = HashMap::new();
    if let Some(entries) = &default_entries {
        state.defaults_known = true;
        for (subject, key, value) in entries {
            match key.as_str() {
                "default.audio.sink" => state.default_output = metadata_name(value),
                "default.audio.source" => state.default_input = metadata_name(value),
                "target.object" | "target.node" => {
                    let raw = metadata_name(value);
                    if !raw.is_empty() && raw != "-1" {
                        // target.object hat Vorrang (wie in core.cpp).
                        if key == "target.object" || !targets_raw.contains_key(subject) {
                            targets_raw.insert(*subject, raw);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // --- settings-Metadaten: System-Samplerate ---
    let mut clock_rate = 0u32;
    let mut allowed_rates: Vec<u32> = Vec::new();
    if let Some(entries) = &settings_entries {
        state.sample_rate.known = true;
        for (_, key, value) in entries {
            match key.as_str() {
                "clock.rate" => {
                    clock_rate = val_u64(value).unwrap_or(0) as u32;
                }
                "clock.allowed-rates" => {
                    allowed_rates = match value {
                        Value::String(s) => parse_rates(s),
                        Value::Number(n) => n.as_u64().map(|v| vec![v as u32]).unwrap_or_default(),
                        Value::Array(array) => array
                            .iter()
                            .filter_map(val_u64)
                            .map(|v| v as u32)
                            .filter(|v| *v > 0)
                            .collect(),
                        _ => Vec::new(),
                    };
                }
                _ => {}
            }
        }
    }
    let rate = sample_rate_of(&allowed_rates, clock_rate);
    state.sample_rate = SampleRateInfo {
        known: state.sample_rate.known,
        mode: if state.sample_rate.known {
            sample_rate_mode(rate).to_owned()
        } else {
            String::new()
        },
        rate,
        clock_rate,
        allowed_rates,
        choices: STANDARD_RATES.to_vec(),
    };

    // --- Knoten: Endpunkte und Streams ---
    let mut streams: Vec<StreamInfo> = Vec::new();
    for node in &nodes {
        let Some(props) = props_of(node) else {
            continue;
        };
        let media_class = prop_string(props, "media.class");
        let is_sink = media_class.starts_with("Audio/Sink");
        let is_source = media_class.starts_with("Audio/Source");
        let is_output_stream = media_class == "Stream/Output/Audio";
        let is_input_stream = media_class == "Stream/Input/Audio";
        if !is_sink && !is_source && !is_output_stream && !is_input_stream {
            continue;
        }
        let params = params_of(node);
        let id = obj_id(node);
        let running = info_of(node)
            .and_then(|info| info.get("state"))
            .and_then(Value::as_str)
            .map(|state| state == "running")
            .unwrap_or(false);

        if is_sink || is_source {
            let direction = if is_sink { Direction::Output } else { Direction::Input };
            state.endpoints.push(parse_endpoint(
                props,
                params,
                id,
                direction,
                running,
                &devices_raw,
                &routes_by_device,
                &state.default_output,
                &state.default_input,
            ));
        } else {
            streams.push(parse_stream(
                props,
                params,
                id,
                if is_output_stream { Direction::Output } else { Direction::Input },
                running,
            ));
        }
    }

    // --- Streams mit Endpunkten verbinden (Links) ---
    for stream in &mut streams {
        // Die alte App: Output-Streams -> sendsTo (eigene Output-Ports),
        // Input-Streams -> receivesFrom (eigene Input-Ports).
        for (out, in_) in &links {
            let peer = match stream.direction {
                Direction::Output if *out == stream.id => Some(*in_),
                Direction::Input if *in_ == stream.id => Some(*out),
                _ => None,
            };
            if let Some(peer) = peer {
                if state.endpoints.iter().any(|e| e.id == peer) {
                    stream.endpoint_id = peer;
                }
                if stream.direction == Direction::Input
                    && state.endpoints.iter().any(|e| e.id == peer && e.direction == Direction::Output)
                {
                    stream.captures_output = true;
                }
            }
        }
        // Das gewählte Ziel aus den Metadaten auflösen: Name, oder numerisch
        // seriel/id (Port der Logik aus core.cpp).
        if let Some(raw) = targets_raw.get(&stream.id) {
            let numeric = raw.parse::<u64>().ok();
            for endpoint in &state.endpoints {
                if endpoint.name == *raw
                    || numeric.map(|n| n == endpoint.serial || n == endpoint.id).unwrap_or(false)
                {
                    stream.target = endpoint.name.clone();
                    break;
                }
            }
        }
    }

    // --- "converted": Apps auf einem Endpunkt mit anderer Rate ---
    for endpoint in &mut state.endpoints {
        let mut seen: Vec<String> = Vec::new();
        for stream in &streams {
            if stream.endpoint_id == endpoint.id
                && stream.is_app()
                && stream.running
                && stream.rate > 0
                && endpoint.rate > 0
                && stream.rate != endpoint.rate
                && !seen.contains(&stream.app_key)
            {
                seen.push(stream.app_key.clone());
                endpoint.converted.push(ConvertedApp {
                    name: stream.app_name.clone(),
                    rate: stream.rate,
                });
            }
        }
    }

    // --- Apps gruppieren (Port der appValue-Logik aus audio.cpp) ---
    state.apps = build_apps(&streams, &state.endpoints);
    state.streams = streams;

    // --- Outputs/Inputs wie Audio.outputs/Audio.inputs der alten App ---
    for endpoint in &state.endpoints {
        match endpoint.direction {
            Direction::Output => {
                // Wie Windows: was nicht eingesteckt ist, wird nicht
                // angeboten — außer dem Standard.
                if endpoint.available || endpoint.is_default {
                    state.outputs.push(endpoint.clone());
                }
            }
            Direction::Input => state.inputs.push(endpoint.clone()),
        }
    }

    Ok(state)
}

/// Ein Gerät (Audio/Device) mit Profilen und Routen.
fn parse_device(object: &Value, props: &Map<String, Value>) -> DeviceRaw {
    let params = params_of(object);
    let name = prop_string(props, "device.name");
    let mut description = prop_string(props, "device.description");
    if description.is_empty() {
        description = prop_string(props, "device.nick");
    }
    if description.is_empty() {
        description = name.clone();
    }
    let bus = prop_string(props, "device.bus");
    let form_factor = prop_string(props, "device.form-factor");
    let bluetooth_address = prop_string(props, "api.bluez5.address");
    let bluetooth = bus == "bluetooth" || !bluetooth_address.is_empty();
    let mut icon = prop_string(props, "device.icon-name");
    if icon.is_empty() {
        icon = icon_for(Direction::Output, &form_factor, &bus, &name);
    }

    // Profile (EnumProfile) und das aktive (Profile).
    let mut profiles = Vec::new();
    if let Some(params) = params {
        if let Some(entries) = param_array(params, "EnumProfile") {
            for entry in entries.iter().take(MAX_PROFILES) {
                let Some(object) = entry.as_object() else {
                    continue;
                };
                let availability = object
                    .get("available")
                    .and_then(Value::as_str)
                    .map(Availability::from_pipewire)
                    .unwrap_or(Availability::Unknown);
                profiles.push(ProfileInfo {
                    index: object.get("index").and_then(val_i64).unwrap_or(0),
                    name: object
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    description: object
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    // "yes" und "unknown" gelten für die alte UI als verfügbar.
                    available: availability != Availability::No,
                    availability,
                    priority: object.get("priority").and_then(val_i64).unwrap_or(0),
                });
            }
        }
    }
    let mut active = -1i64;
    let mut active_name = String::new();
    if let Some(params) = params {
        if let Some(entries) = param_array(params, "Profile") {
            if let Some(object) = entries.first().and_then(Value::as_object) {
                active = object.get("index").and_then(val_i64).unwrap_or(0);
                active_name = object
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
            }
        }
    }
    let off = (active_name == "off")
        || profiles.iter().any(|p| p.index == active && p.name == "off");

    // Routen (Route): die Hardware-Seite der Endpunkte.
    let mut routes = Vec::new();
    if let Some(params) = params {
        if let Some(entries) = param_array(params, "Route") {
            for entry in entries.iter().take(MAX_PROFILES) {
                let Some(object) = entry.as_object() else {
                    continue;
                };
                let route_props = object.get("props").and_then(Value::as_object);
                routes.push(RouteRow {
                    device: object.get("device").and_then(val_i64).unwrap_or(0),
                    direction: object
                        .get("direction")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    available: object
                        .get("available")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown")
                        .to_owned(),
                    channel_volumes: route_props
                        .map(|p| {
                            p.get("channelVolumes")
                                .and_then(Value::as_array)
                                .map(|array| {
                                    array
                                        .iter()
                                        .take(MAX_CHANNELS)
                                        .map(|v| val_f64(v).unwrap_or(0.0))
                                        .collect::<Vec<f64>>()
                                })
                                .unwrap_or_default()
                        })
                        .unwrap_or_default(),
                    mute: route_props
                        .map(|p| prop_bool(p, "mute"))
                        .unwrap_or(false),
                    volume_step: route_props
                        .and_then(|p| prop_f64(p, "volumeStep"))
                        .unwrap_or(0.0),
                    channel_map: route_props.map(channel_map).unwrap_or_default(),
                });
            }
        }
    }

    DeviceRaw {
        info: DeviceInfo {
            id: obj_id(object),
            serial: prop_u64(props, "object.serial"),
            name,
            description,
            icon: icon.clone(),
            bluetooth,
            profiles,
            profile: active,
            active_profile_name: active_name,
            off,
        },
        routes,
        icon,
        form_factor,
        bus,
        bluetooth_address,
        bluez_path: prop_string(props, "api.bluez5.path"),
    }
}

/// Ein Endpunkt (Audio/Sink oder Audio/Source).
///
/// Lautstärke/Stummschaltung kommen — wie bei der mixer-api der alten App —
/// bei Geräten aus der passenden Route (Hardware-Mischer), sonst aus den
/// Props des Knotens (virtuelle Knoten, Streams). Beides ist linear und
/// wird kubisch umgerechnet.
#[allow(clippy::too_many_arguments)]
fn parse_endpoint(
    props: &Map<String, Value>,
    params: Option<&Map<String, Value>>,
    id: u64,
    direction: Direction,
    running: bool,
    devices_raw: &[DeviceRaw],
    routes_by_device: &HashMap<u64, Vec<RouteRow>>,
    default_output: &str,
    default_input: &str,
) -> EndpointInfo {
    let name = prop_string(props, "node.name");
    let mut description = prop_string(props, "node.description");
    if description.is_empty() {
        description = prop_string(props, "node.nick");
    }
    if description.is_empty() {
        description = name.clone();
    }
    let device_id = prop_u64(props, "device.id");
    let device = devices_raw.iter().find(|d| d.info.id == device_id);

    // Props des Knotens (Fallback und virtuelle Knoten).
    let node_props = params
        .and_then(|p| param_array(p, "Props"))
        .and_then(|array| first_object_with(array, &["channelVolumes", "volume", "mute"]));
    let mut channel_volumes = node_props.map(channel_volumes_cubic).unwrap_or_default();
    let mut volume_positions = node_props.map(channel_map).unwrap_or_default();
    let mut muted = node_props.map(|p| prop_bool(p, "mute")).unwrap_or(false);
    let mut volume_step = 0.0f64;
    let mut available = true;
    let mut availability = Availability::Yes;

    // Die Route des Geräts, die zu diesem Knoten gehört
    // (card.profile.device == route.device): Hardware-Mischer.
    if let Some(device) = device {
        let route_device = prop_i64(props, "card.profile.device");
        if let (Some(route_device), Some(routes)) =
            (route_device, routes_by_device.get(&device.info.id))
        {
            for route in routes {
                if route.device == route_device {
                    if !route.channel_volumes.is_empty() {
                        channel_volumes =
                            route.channel_volumes.iter().map(|v| linear_to_cubic(*v)).collect();
                    }
                    if !route.channel_map.is_empty() {
                        volume_positions = route.channel_map.clone();
                    }
                    muted = route.mute;
                    volume_step = route.volume_step;
                    availability = Availability::from_pipewire(&route.available);
                    available = availability != Availability::No;
                    break;
                }
            }
        }
    }

    let positions = parse_positions(&prop_string(props, "audio.position"));
    let volume = channel_volumes.iter().copied().fold(0.0_f64, f64::max).min(1.0);
    let effective_positions = if volume_positions.len() == channel_volumes.len()
        && !volume_positions.is_empty()
    {
        volume_positions.clone()
    } else if positions.len() == channel_volumes.len() {
        positions.clone()
    } else {
        Vec::new()
    };
    let stereo = has_stereo(&effective_positions);
    // In Stille liest sich die Balance als 0; die alte App merkt sie sich
    // über Snapshots hinweg (dieses Modul ist zustandslos pro Lesezugriff).
    let balance = if stereo && volume > 0.0 {
        stereo_balance(&effective_positions, &channel_volumes)
    } else {
        0.0
    };

    // Was er kann: EnumFormat, übersteuert von mica.audio.rates/formats
    // (was das Gerät anbot, bevor Mica es einschränkte, docs/audio.md §8.1).
    let (mut rates, mut formats, mut capabilities) = params
        .map(enum_format_capabilities)
        .unwrap_or_default();
    let before_rates = parse_rates(&prop_string(props, "mica.audio.rates"));
    if !before_rates.is_empty() {
        rates = before_rates;
    }
    let before_formats = parse_spa_list(&prop_string(props, "mica.audio.formats"));
    if !before_formats.is_empty() {
        formats = before_formats;
    }
    // Eine Format-Auswahl pro Tiefe, tiefste zuerst (audio.cpp).
    let mut depths: Vec<u32> = Vec::new();
    let mut format_infos: Vec<FormatInfo> = Vec::new();
    for format in &formats {
        let bits = format_bits(format);
        if bits > 0 && !depths.contains(&bits) {
            depths.push(bits);
            format_infos.push(FormatInfo { name: format.clone(), bits });
        }
    }
    format_infos.sort_by(|a, b| b.bits.cmp(&a.bits));

    let allowed_rates = parse_rates(&prop_string(props, "audio.allowed-rates"));
    let fixed_rate = if allowed_rates.len() == 1 { allowed_rates[0] } else { 0 };
    let fixed_format = prop_string(props, "audio.format");
    let (rate, format) = params.map(|p| current_format(p, running)).unwrap_or_default();
    // Ein laufender Knoten ist eine Beobachtung, keine volle Capability-Liste.
    // Sie hält aktuelle Einstellungen bei fehlenden/neuen EnumFormat-Feldern
    // stabil, ohne daraus weitere Raten oder Formate zu erfinden.
    if running && rate > 0 && !format.is_empty() {
        let observed = EndpointCapability {
            positions: positions.clone(),
            channels: prop_u64(props, "audio.channels")
                .max(positions.len() as u64)
                .min(MAX_CHANNELS as u64) as u32,
            rates: vec![rate],
            formats: vec![format.clone()],
            source: CapabilitySource::Observed,
        };
        if !capabilities.iter().any(|capability| {
            capability.positions == observed.positions
                && observed
                    .rates
                    .iter()
                    .all(|rate| capability.rates.contains(rate))
                && observed
                    .formats
                    .iter()
                    .all(|format| capability.formats.contains(format))
        }) {
            capabilities.push(observed);
        }
    }

    // Icon: Knoten, sonst Gerät, sonst aus Form-Faktor/Bus.
    let mut icon = prop_string(props, "device.icon-name");
    let mut form_factor = prop_string(props, "device.form-factor");
    let mut bus = prop_string(props, "device.bus");
    let mut bluetooth_address = prop_string(props, "api.bluez5.address");
    if let Some(device) = device {
        if icon.is_empty() {
            icon = device.icon.clone();
        }
        if form_factor.is_empty() {
            form_factor = device.form_factor.clone();
        }
        if bus.is_empty() {
            bus = device.bus.clone();
        }
        if bluetooth_address.is_empty() {
            bluetooth_address = device.bluetooth_address.clone();
        }
    }
    if icon.is_empty() {
        icon = icon_for(direction, &form_factor, &bus, &name);
    }

    let is_default = match direction {
        Direction::Output => !default_output.is_empty() && name == default_output,
        Direction::Input => !default_input.is_empty() && name == default_input,
    };

    EndpointInfo {
        id,
        serial: prop_u64(props, "object.serial"),
        name,
        description,
        icon,
        direction,
        positions,
        volume_positions,
        channel_volumes,
        muted,
        volume,
        volume_step,
        intervals: volume_intervals(volume_step),
        stereo,
        balance,
        is_default,
        available,
        availability,
        device_id,
        device_name: device.map(|d| d.info.name.clone()).unwrap_or_default(),
        bluetooth_address,
        can_format: prop_string(props, "device.api") == "alsa",
        rate,
        bits: format_bits(&format),
        format,
        rates,
        formats: format_infos,
        capabilities,
        allowed_rates,
        fixed_rate,
        fixed_format,
        converted: Vec::new(),
        running,
    }
}

/// Ein Stream (Stream/Output/Audio oder Stream/Input/Audio).
fn parse_stream(
    props: &Map<String, Value>,
    params: Option<&Map<String, Value>>,
    id: u64,
    direction: Direction,
    running: bool,
) -> StreamInfo {
    let binary = prop_string(props, "application.process.binary");
    let app_name = prop_string(props, "application.name");
    let node_name = prop_string(props, "node.name");
    // Der Schlüssel: binary, sonst Name, sonst node.name (docs/audio.md §5.2).
    let app_key = if !binary.is_empty() {
        binary.clone()
    } else if !app_name.is_empty() {
        app_name.clone()
    } else {
        node_name.clone()
    };
    let node_props = params
        .and_then(|p| param_array(p, "Props"))
        .and_then(|array| first_object_with(array, &["channelVolumes", "volume", "mute"]));
    let channel_volumes = node_props.map(channel_volumes_cubic).unwrap_or_default();
    let volume = channel_volumes.iter().copied().fold(0.0_f64, f64::max).min(1.0);
    let (rate, _) = params.map(|p| current_format(p, running)).unwrap_or_default();
    StreamInfo {
        id,
        serial: prop_u64(props, "object.serial"),
        direction,
        app_key,
        app_name: if app_name.is_empty() { binary.clone() } else { app_name },
        app_icon: prop_string(props, "application.icon-name"),
        app_binary: binary,
        app_id: prop_string(props, "application.id"),
        portal_app_id: prop_string(props, "pipewire.access.portal.app_id"),
        node_name,
        media_role: prop_string(props, "media.role"),
        channel_volumes,
        muted: node_props.map(|p| prop_bool(p, "mute")).unwrap_or(false),
        volume,
        endpoint_id: 0,
        target: String::new(),
        running,
        rate,
        monitor: prop_bool(props, "stream.monitor"),
        captures_output: prop_bool(props, "stream.capture.sink"),
        internal: props.contains_key("node.link-group") || prop_bool(props, "node.virtual"),
    }
}

/// Die Apps aus den Streams gruppieren. Port der appValue-Logik aus
/// audio.cpp: Lautstärke = der lauteste Output-Stream (auf 1.0 begrenzt),
/// stumm = alle Output-Streams stumm, Ziel = das erste gesetzte target.
fn build_apps(streams: &[StreamInfo], endpoints: &[EndpointInfo]) -> Vec<AppInfo> {
    let mut apps: Vec<AppInfo> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for stream in streams {
        if !stream.is_app() || seen.contains(&stream.app_key) {
            continue;
        }
        seen.push(stream.app_key.clone());
        let key = stream.app_key.clone();
        let own: Vec<&StreamInfo> = streams
            .iter()
            .filter(|s| s.is_app() && s.app_key == key)
            .collect();
        let outputs: Vec<&&StreamInfo> = own.iter().filter(|s| s.direction == Direction::Output).collect();
        let inputs: Vec<&&StreamInfo> = own.iter().filter(|s| s.direction == Direction::Input).collect();

        let volume = outputs
            .iter()
            .map(|s| s.volume)
            .fold(0.0_f64, f64::max)
            .min(1.0);
        let muted = !outputs.is_empty() && outputs.iter().all(|s| s.muted);
        let target_of = |list: &[&&StreamInfo]| -> String {
            list.iter()
                .find(|s| !s.target.is_empty())
                .map(|s| s.target.clone())
                .unwrap_or_default()
        };
        let output = target_of(&outputs);
        let input = target_of(&inputs);
        let description_of = |target: &str| -> String {
            if target.is_empty() {
                return String::new();
            }
            endpoints
                .iter()
                .find(|e| e.name == target)
                .map(|e| e.description.clone())
                .unwrap_or_else(|| target.to_owned())
        };
        apps.push(AppInfo {
            key: key.clone(),
            name: stream.app_name.clone(),
            icon: stream.app_icon.clone(),
            playing: !outputs.is_empty(),
            recording: !inputs.is_empty(),
            volume,
            muted,
            output_description: description_of(&output),
            output,
            input_description: description_of(&input),
            input,
            stream_ids: own.iter().map(|s| s.id).collect(),
        });
    }
    apps
}

// ---------------------------------------------------------------------------
// Live lesen (nur lesend)
// ---------------------------------------------------------------------------

/// Liest den kompletten Audio-Zustand live über `pw-dump`.
///
/// Fehler (Werkzeug fehlt, Zeitlimit, ungültiges JSON) landen in
/// `errors` und `available` bleibt false — wie die alte App, die bei
/// fehlendem PipeWire "Sound isn't available" zeigt und weiter versucht.
pub fn load_state() -> AudioState {
    match capture(PW_DUMP, &[], TIMEOUT_READ) {
        Ok(text) => match parse_pw_dump(&text) {
            Ok(state) => state,
            Err(error) => AudioState {
                errors: vec![error],
                ..AudioState::default()
            },
        },
        Err(error) => AudioState {
            errors: vec![error],
            ..AudioState::default()
        },
    }
}

/// `wpctl get-volume <target>`: (Lautstärke, stumm) auf der kubischen
/// Skala. Target wie bei wpctl: eine ID oder @DEFAULT_AUDIO_SINK@ /
/// @DEFAULT_AUDIO_SOURCE@. Dieselbe Lesart wie system.rs `volume`.
pub fn get_volume(target: &str) -> Result<(f32, bool), String> {
    let text = capture(WPCTL, &["get-volume", target], TIMEOUT_READ)?;
    parse_wpctl_volume(text.trim())
}

// ---------------------------------------------------------------------------
// Schreiben — NUR CODE, bei der Erstellung nicht ausgeführt.
//
// Jede Funktion liest vor dem Schreiben den Zustand, führt genau einen
// Werkzeug-Aufruf pro Ziel aus und verifiziert danach durch erneutes
// Lesen. Schlägt die Verifikation fehl, gibt sie einen ehrlichen Fehler
// zurück. Kein pkexec, keine interaktiven Prompts, keine Testtöne.
// ---------------------------------------------------------------------------

/// Toleranz für die Balance-Bestätigung (der Regler der alten App schreitet
/// in 0.02-Schritten).
const BALANCE_READBACK_TOLERANCE: f64 = 0.02;

fn ensure_available(state: &AudioState) -> Result<(), String> {
    if state.available {
        Ok(())
    } else {
        Err(format!(
            "Audio ist nicht verfügbar: {}",
            state.errors.join("; ")
        ))
    }
}

fn find_endpoint<'a>(
    state: &'a AudioState,
    direction: Direction,
    name: &str,
) -> Result<&'a EndpointInfo, String> {
    state
        .endpoints
        .iter()
        .find(|e| e.direction == direction && e.name == name)
        .ok_or_else(|| format!("Endpunkt \"{name}\" ({}) nicht gefunden", direction.kind()))
}

/// Die Output-Stream-IDs einer App (die alte App schreibt App-Lautstärke
/// und Stummschaltung nur auf die Output-Streams, audio.cpp).
fn app_output_stream_ids(state: &AudioState, key: &str) -> Result<Vec<u64>, String> {
    let ids: Vec<u64> = state
        .streams
        .iter()
        .filter(|s| s.is_app() && s.app_key == key && s.direction == Direction::Output)
        .map(|s| s.id)
        .collect();
    if ids.is_empty() {
        return Err(format!("App \"{key}\" hat keine Output-Streams"));
    }
    Ok(ids)
}

/// Setzt das Standard-Gerät (`wpctl set-default`) und verifiziert es über
/// die `default`-Metadaten. NUR CODE — nicht ausgeführt.
pub fn set_default(direction: Direction, name: &str) -> Result<(), String> {
    let state = load_state();
    ensure_available(&state)?;
    let endpoint = find_endpoint(&state, direction, name)?;
    let id = endpoint.id.to_string();
    capture(WPCTL, &["set-default", &id], TIMEOUT_WRITE)?;
    let after = load_state();
    let actual = match direction {
        Direction::Output => &after.default_output,
        Direction::Input => &after.default_input,
    };
    if actual == name {
        Ok(())
    } else {
        Err(format!(
            "Standard-{} wurde nicht übernommen (\"{actual}\" statt \"{name}\")",
            direction.kind()
        ))
    }
}

/// Setzt die Lautstärke eines Endpunkts (`wpctl set-volume`, kubisch
/// 0..1) und verifiziert sie mit der Raster-Toleranz. NUR CODE.
pub fn set_volume(direction: Direction, name: &str, value: f64) -> Result<(), String> {
    let value = value.clamp(0.0, 1.0);
    let state = load_state();
    ensure_available(&state)?;
    let endpoint = find_endpoint(&state, direction, name)?;
    let id = endpoint.id.to_string();
    let arg = format_volume_arg(value);
    capture(WPCTL, &["set-volume", &id, &arg], TIMEOUT_WRITE)?;
    let after = load_state();
    let actual = find_endpoint(&after, direction, name)?.volume;
    let tolerance = readback_tolerance(endpoint.intervals);
    if (actual - value).abs() <= tolerance {
        Ok(())
    } else {
        Err(format!(
            "Lautstärke wurde nicht übernommen ({actual:.3} statt {value:.3})"
        ))
    }
}

/// Setzt die Stummschaltung eines Endpunkts (`wpctl set-mute`) und
/// verifiziert sie. NUR CODE.
pub fn set_muted(direction: Direction, name: &str, muted: bool) -> Result<(), String> {
    let state = load_state();
    ensure_available(&state)?;
    let endpoint = find_endpoint(&state, direction, name)?;
    let id = endpoint.id.to_string();
    capture(
        WPCTL,
        &["set-mute", &id, if muted { "1" } else { "0" }],
        TIMEOUT_WRITE,
    )?;
    let after = load_state();
    let actual = find_endpoint(&after, direction, name)?.muted;
    if actual == muted {
        Ok(())
    } else {
        Err(format!(
            "Stummschaltung wurde nicht übernommen ({actual} statt {muted})"
        ))
    }
}

/// Setzt die Balance eines Stereo-Endpunkts über `pw-cli set-param` auf
/// dessen `Props` (pro Kanal, linear umgerechnet) und verifiziert sie.
///
/// NUR CODE — nicht ausgeführt und an Live-Hardware ungetestet. Achtung:
/// Die mixer-api-Konvention der alten App schreibt bei ALSA-Geräten in den
/// `Route`-Parameter des Geräts (mit save: true), nicht in die Knoten-Props;
/// WirePlumber kann einen direkten Props-Eingriff überschreiben. Die
/// Lesebestätigung erkennt das und meldet dann ehrlich einen Fehler.
pub fn set_balance(direction: Direction, name: &str, balance: f64) -> Result<(), String> {
    let balance = balance.clamp(-1.0, 1.0);
    let state = load_state();
    ensure_available(&state)?;
    let endpoint = find_endpoint(&state, direction, name)?;
    if !endpoint.stereo {
        return Err(format!("Endpunkt \"{name}\" hat keine Stereo-Kanäle"));
    }
    if endpoint.volume <= 0.0 {
        return Err(format!(
            "Endpunkt \"{name}\" ist stumm: Balance ist in Stille nicht setzbar"
        ));
    }
    let positions = endpoint.effective_volume_positions();
    let new_cubic = with_stereo_balance(&positions, &endpoint.channel_volumes, balance);
    // Props erwartet lineare Kanalwerte: kubisch → linear zurückrechnen.
    let linear: Vec<f64> = new_cubic.iter().map(|v| cubic_to_linear(*v)).collect();
    let body = serde_json::json!({
        "channelVolumes": linear,
        "channelMap": positions,
        "mute": endpoint.muted,
    });
    let id = endpoint.id.to_string();
    capture(
        PW_CLI,
        &["set-param", &id, "Props", &body.to_string()],
        TIMEOUT_WRITE,
    )?;
    let after = load_state();
    let actual = find_endpoint(&after, direction, name)?.balance;
    if (actual - balance).abs() <= BALANCE_READBACK_TOLERANCE {
        Ok(())
    } else {
        Err(format!(
            "Balance wurde nicht übernommen ({actual:.3} statt {balance:.3}); bei ALSA-Geräten schreibt die mixer-api-Konvention in die Route des Geräts"
        ))
    }
}

/// Setzt die Lautstärke einer App auf allen ihren Output-Streams
/// (`wpctl set-volume` je Stream) und verifiziert jeden. NUR CODE.
pub fn set_app_volume(key: &str, value: f64) -> Result<(), String> {
    let value = value.clamp(0.0, 1.0);
    let state = load_state();
    ensure_available(&state)?;
    let ids = app_output_stream_ids(&state, key)?;
    let arg = format_volume_arg(value);
    for id in &ids {
        let id = id.to_string();
        capture(WPCTL, &["set-volume", &id, &arg], TIMEOUT_WRITE)?;
    }
    let after = load_state();
    let tolerance = readback_tolerance(EVEN_GRID);
    for id in &ids {
        let stream = after
            .streams
            .iter()
            .find(|s| s.id == *id)
            .ok_or_else(|| format!("Stream {id} ist nach dem Schreiben verschwunden"))?;
        if (stream.volume - value).abs() > tolerance {
            return Err(format!(
                "App-Lautstärke wurde nicht übernommen (Stream {id}: {:.3} statt {value:.3})",
                stream.volume
            ));
        }
    }
    Ok(())
}

/// Setzt die Stummschaltung einer App auf allen ihren Output-Streams
/// (`wpctl set-mute` je Stream) und verifiziert jeden. NUR CODE.
pub fn set_app_muted(key: &str, muted: bool) -> Result<(), String> {
    let state = load_state();
    ensure_available(&state)?;
    let ids = app_output_stream_ids(&state, key)?;
    for id in &ids {
        let id = id.to_string();
        capture(
            WPCTL,
            &["set-mute", &id, if muted { "1" } else { "0" }],
            TIMEOUT_WRITE,
        )?;
    }
    let after = load_state();
    for id in &ids {
        let stream = after
            .streams
            .iter()
            .find(|s| s.id == *id)
            .ok_or_else(|| format!("Stream {id} ist nach dem Schreiben verschwunden"))?;
        if stream.muted != muted {
            return Err(format!(
                "App-Stummschaltung wurde nicht übernommen (Stream {id})"
            ));
        }
    }
    Ok(())
}

/// Weist einer App ein Aus- oder Eingabegerät zu (`target.object` in den
/// `default`-Metadaten, Typ Spa:Id mit der Seriennummer des Endpunkts —
/// genau wie core.cpp `setTarget`). Leerer `target`: folgt wieder dem
/// Standard ("-1"). NUR CODE — nicht ausgeführt.
pub fn set_app_target(key: &str, direction: Direction, target: &str) -> Result<(), String> {
    let state = load_state();
    ensure_available(&state)?;
    if !state.defaults_known {
        return Err("Die default-Metadaten fehlen (läuft WirePlumber?)".into());
    }
    let streams: Vec<&StreamInfo> = state
        .streams
        .iter()
        .filter(|s| s.is_app() && s.app_key == key && s.direction == direction)
        .collect();
    if streams.is_empty() {
        return Err(format!(
            "App \"{key}\" hat keine {} -Streams",
            direction.kind()
        ));
    }
    // Das Ziel auflösen: leer = Standard, sonst der Endpunkt der Richtung.
    let serial = if target.is_empty() {
        None
    } else {
        let endpoint = state
            .endpoints
            .iter()
            .find(|e| e.direction == direction && e.name == target)
            .ok_or_else(|| format!("Ziel \"{target}\" ({}) nicht gefunden", direction.kind()))?;
        Some(endpoint.serial)
    };
    for stream in &streams {
        let id = stream.id.to_string();
        // target.node löschen (core.cpp macht das vor target.object).
        let _ = capture(
            PW_METADATA,
            &["-n", "default", "-d", &id, "target.node"],
            TIMEOUT_WRITE,
        );
        let value = serial.map(|s| s.to_string()).unwrap_or_else(|| "-1".into());
        capture(
            PW_METADATA,
            &["-n", "default", &id, "target.object", &value, "Spa:Id"],
            TIMEOUT_WRITE,
        )?;
    }
    let after = load_state();
    for stream in &streams {
        let actual = after
            .streams
            .iter()
            .find(|s| s.id == stream.id)
            .map(|s| s.target.clone())
            .unwrap_or_default();
        if actual != target {
            return Err(format!(
                "App-Ziel wurde nicht übernommen (Stream {}: \"{actual}\" statt \"{target}\")",
                stream.id
            ));
        }
    }
    Ok(())
}

/// Nimmt jeder App das gewählte Aus-/Eingabegerät weg (Reset im Mixer:
/// alle folgen wieder den Standards). NUR CODE.
pub fn reset_apps() -> Result<(), String> {
    let state = load_state();
    ensure_available(&state)?;
    if !state.defaults_known {
        return Err("Die default-Metadaten fehlen (läuft WirePlumber?)".into());
    }
    let streams: Vec<&StreamInfo> = state
        .streams
        .iter()
        .filter(|s| s.is_app() && !s.target.is_empty())
        .collect();
    for stream in &streams {
        let id = stream.id.to_string();
        let _ = capture(
            PW_METADATA,
            &["-n", "default", "-d", &id, "target.node"],
            TIMEOUT_WRITE,
        );
        capture(
            PW_METADATA,
            &["-n", "default", &id, "target.object", "-1", "Spa:Id"],
            TIMEOUT_WRITE,
        )?;
    }
    let after = load_state();
    let remaining = after
        .streams
        .iter()
        .filter(|s| s.is_app() && !s.target.is_empty())
        .count();
    if remaining == 0 {
        Ok(())
    } else {
        Err(format!("{remaining} Streams haben noch ein gewähltes Ziel"))
    }
}

/// Setzt das Profil eines Geräts (`wpctl set-profile <device-id> <index>`)
/// und verifiziert es. NUR CODE.
pub fn set_profile(device_name: &str, index: i64) -> Result<(), String> {
    let state = load_state();
    ensure_available(&state)?;
    let device = state
        .device(device_name)
        .ok_or_else(|| format!("Gerät \"{device_name}\" nicht gefunden"))?;
    if !device.profiles.iter().any(|p| p.index == index) {
        return Err(format!(
            "Gerät \"{device_name}\" hat kein Profil mit Index {index}"
        ));
    }
    let id = device.id.to_string();
    let index_arg = index.to_string();
    capture(WPCTL, &["set-profile", &id, &index_arg], TIMEOUT_WRITE)?;
    let after = load_state();
    let actual = after.device(device_name).map(|d| d.profile).unwrap_or(-1);
    if actual == index {
        Ok(())
    } else {
        Err(format!(
            "Profil wurde nicht übernommen ({actual} statt {index}); das Gerät kann belegt sein"
        ))
    }
}

/// Setzt die System-Samplerate über die `settings`-Metadaten
/// (`clock.rate` zuerst, dann `clock.allowed-rates` — PipeWire prüft die
/// erlaubten Raten gegen die Default-Rate). 0 = "Automatic" (alle
/// Standard-Raten), sonst genau diese eine Standard-Rate.
///
/// NUR CODE — nicht ausgeführt. Schreibt nur die Laufzeit-Metadaten; die
/// persistente Datei `~/.config/pipewire/pipewire.conf.d/90-mica.conf`
/// schreibt dieses Modul nicht (nach einem PipeWire-Neustart gilt wieder
/// der Datei-Stand).
pub fn set_sample_rate(rate: u32) -> Result<(), String> {
    let rates: Vec<u32> = if rate == 0 {
        STANDARD_RATES.to_vec()
    } else {
        if !STANDARD_RATES.contains(&rate) {
            return Err(format!("{rate} Hz ist keine Standard-Samplerate"));
        }
        vec![rate]
    };
    let state = load_state();
    ensure_available(&state)?;
    if !state.sample_rate.known {
        return Err("Die settings-Metadaten fehlen (läuft PipeWire?)".into());
    }
    let clock = default_rate_for(&rates);
    let clock_arg = clock.to_string();
    let allowed_arg = format_rates_arg(&rates);
    capture(
        PW_METADATA,
        &["-n", "settings", "0", "clock.rate", &clock_arg],
        TIMEOUT_WRITE,
    )?;
    capture(
        PW_METADATA,
        &["-n", "settings", "0", "clock.allowed-rates", &allowed_arg],
        TIMEOUT_WRITE,
    )?;
    let after = load_state();
    let mut expected = rates.clone();
    expected.sort_unstable();
    let mut actual = after.sample_rate.allowed_rates.clone();
    actual.sort_unstable();
    if after.sample_rate.known && actual == expected && after.sample_rate.rate == sample_rate_of(&rates, clock) {
        Ok(())
    } else {
        Err(format!(
            "Samplerate wurde nicht übernommen (erlaubt: {:?}, Modus: {})",
            after.sample_rate.allowed_rates, after.sample_rate.mode
        ))
    }
}

/// Startet PipeWire über den systemd-User-Manager neu (D-Bus `RestartUnit`,
/// wie docs/audio.md §8: wireplumber und pipewire-pulse sind an
/// pipewire.service gebunden und folgen). Wartet danach bis PipeWire und
/// die Standards wieder da sind.
///
/// NUR CODE — nicht ausgeführt. Der Ton stoppt für ein paar Sekunden.
pub fn restart_audio() -> Result<(), String> {
    capture(
        BUSCTL,
        &[
            "--user",
            "call",
            "org.freedesktop.systemd1",
            "/org/freedesktop/systemd1",
            "org.freedesktop.systemd1.Manager",
            "RestartUnit",
            "ss",
            "pipewire.service",
            "replace",
        ],
        TIMEOUT_WRITE,
    )?;
    let start = Instant::now();
    loop {
        let state = load_state();
        if state.available && state.defaults_known {
            return Ok(());
        }
        if start.elapsed() >= RESTART_WAIT {
            return Err(format!(
                "PipeWire ist nach dem Neustart nicht zurückgekommen: {}",
                state.errors.join("; ")
            ));
        }
        thread::sleep(Duration::from_millis(500));
    }
}

// ---------------------------------------------------------------------------
// Tests: reine Parser-/Formatierungs-/Mathe-Tests mit real aufgenommenen
// Strukturen (pw-dump 1.6.12 auf diesem System) plus ein optionaler
// Live-Smoke-Test (nur lesend, standardmäßig ignoriert).
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // --- SPA-Listen und Formate ---

    #[test]
    fn spa_list_parsing() {
        assert_eq!(parse_spa_list("[ 44100 48000 ]"), vec!["44100", "48000"]);
        assert_eq!(
            parse_spa_list("[ \"S24LE\" \"S16LE\" ]"),
            vec!["S24LE", "S16LE"]
        );
        assert_eq!(parse_spa_list("[]"), Vec::<String>::new());
        assert_eq!(parse_spa_list("  [ 48000 ]  "), vec!["48000"]);
        assert_eq!(parse_spa_list("FL,FR"), vec!["FL", "FR"]);
    }

    #[test]
    fn positions_parsing() {
        // Live: audio.position = "[ AUX0, AUX1 ]" am Arctis-Knoten.
        assert_eq!(parse_positions("[ AUX0, AUX1 ]"), vec!["AUX0", "AUX1"]);
        assert_eq!(parse_positions("FL,FR"), vec!["FL", "FR"]);
        assert_eq!(parse_positions("[FL FR]"), vec!["FL", "FR"]);
        assert_eq!(parse_positions(""), Vec::<String>::new());
    }

    #[test]
    fn rates_parsing() {
        assert_eq!(parse_rates("[ 48000 ]"), vec![48000]);
        // Duplikate, 0 und Unparsbares fallen heraus (model.h parseRates).
        assert_eq!(
            parse_rates("[ 48000 48000 0 abc 44100 ]"),
            vec![48000, 44100]
        );
        assert_eq!(parse_rates(""), Vec::<u32>::new());
    }

    #[test]
    fn format_bits_detection() {
        assert_eq!(format_bits("S24_32LE"), 24);
        assert_eq!(format_bits("S24LE"), 24);
        assert_eq!(format_bits("S16LE"), 16);
        assert_eq!(format_bits("U16LE"), 16);
        assert_eq!(format_bits("S32LE"), 32);
        assert_eq!(format_bits("F32P"), 32);
        assert_eq!(format_bits("F64LE"), 64);
        assert_eq!(format_bits("U8"), 8);
        assert_eq!(format_bits("UNKNOWN"), 0);
        assert_eq!(format_bits(""), 0);
    }

    // --- Lautstärke-Skala (linear ↔ kubisch) ---

    #[test]
    fn volume_scale_conversion() {
        // Live verifiziert: Knoten 46 channelVolumes [0.063997] ↔ wpctl 0.40;
        // Knoten 60 [0.216007] ↔ wpctl 0.60.
        assert!((linear_to_cubic(0.063997) - 0.40).abs() < 1e-3);
        assert!((linear_to_cubic(0.216007) - 0.60).abs() < 1e-3);
        assert!((cubic_to_linear(0.40) - 0.064).abs() < 1e-3);
        assert_eq!(linear_to_cubic(0.0), 0.0);
        assert_eq!(linear_to_cubic(-1.0), 0.0);
        assert_eq!(linear_to_cubic(1.0), 1.0);
        assert_eq!(cubic_to_linear(1.0), 1.0);
        assert_eq!(cubic_to_linear(2.0), 1.0); // begrenzt
        let roundtrip = cubic_to_linear(linear_to_cubic(0.3));
        assert!((roundtrip - 0.3).abs() < 1e-9);
    }

    // --- Lautstärke-Raster (volumesteps.h) ---

    #[test]
    fn volume_intervals_from_step() {
        assert_eq!(volume_intervals(0.0), EVEN_GRID); // unbekannt → gerade
        assert_eq!(volume_intervals(1.0), EVEN_GRID);
        assert_eq!(volume_intervals(2.0), EVEN_GRID);
        // Live: Route volumeStep 1.5e-05 (Internes Audio) → continuously.
        assert_eq!(volume_intervals(1.5e-05), 66666);
        // Bluetooth A2DP 128 Positionen → 127, HFP 16 → 15 (Doku).
        assert_eq!(volume_intervals(1.0 / 128.0), 127);
        assert_eq!(volume_intervals(1.0 / 16.0), 15);
    }

    #[test]
    fn volume_grid_and_snap() {
        assert_eq!(volume_grid(66666), 50);
        assert_eq!(volume_grid(15), 15);
        assert_eq!(volume_snap(0.333, 50), 0.34);
        assert_eq!(volume_snap(1.5, 50), 1.0);
        assert_eq!(volume_snap(-0.5, 50), 0.0);
        assert_eq!(volume_snap(0.97, 15), 1.0); // 14.55 → 15
    }

    #[test]
    fn volume_step_direction() {
        // Auf dem Raster: eine Position weiter.
        assert_eq!(volume_step(0.32, 1, 50), 0.34);
        assert_eq!(volume_step(0.34, -1, 50), 0.32);
        // Neben dem Raster (0.33): erste Bewegung landet auf dem Raster.
        assert_eq!(volume_step(0.33, 1, 50), 0.34);
        assert_eq!(volume_step(0.33, -1, 50), 0.32);
        // Enden halten.
        assert_eq!(volume_step(0.0, -1, 50), 0.0);
        assert_eq!(volume_step(1.0, 1, 50), 1.0);
    }

    #[test]
    fn readback_tolerance_units() {
        assert_eq!(readback_tolerance(50), READBACK_TOLERANCE);
        assert_eq!(readback_tolerance(15), READBACK_TOLERANCE);
        // 64 Intervalle: halbe Schrittweite 0.5/64 = 0.0078125 deckt
        // 59.375 % statt 60 % ab (Doku-Beispiel).
        assert!((readback_tolerance(64) - 0.0078125).abs() < 1e-9);
        // 100 Intervalle: 0.005 < 0.006 → absolute Toleranz gewinnt.
        assert_eq!(readback_tolerance(100), READBACK_TOLERANCE);
    }

    // --- Balance (model.h) ---

    #[test]
    fn channel_sides() {
        assert_eq!(side_of("FL"), -1);
        assert_eq!(side_of("FR"), 1);
        assert_eq!(side_of("RL"), -1);
        assert_eq!(side_of("RR"), 1);
        assert_eq!(side_of("LFE"), 0);
        assert_eq!(side_of("MONO"), 0);
        assert_eq!(side_of("AUX0"), 0); // Live: Arctis nutzt AUX0/AUX1
        assert_eq!(side_of("FC"), 0);
    }

    #[test]
    fn stereo_detection() {
        assert!(has_stereo(&["FL".into(), "FR".into()]));
        assert!(!has_stereo(&["MONO".into()]));
        assert!(!has_stereo(&["AUX0".into(), "AUX1".into()]));
        assert!(!has_stereo(&[]));
    }

    #[test]
    fn balance_math() {
        let positions = vec!["FL".to_string(), "FR".to_string()];
        // Links lauter: -0.5 ( -(1 - 0.4/0.8) ).
        assert_eq!(stereo_balance(&positions, &[0.8, 0.4]), -0.5);
        assert_eq!(stereo_balance(&positions, &[0.4, 0.8]), 0.5);
        assert_eq!(stereo_balance(&positions, &[0.5, 0.5]), 0.0);
        assert_eq!(stereo_balance(&positions, &[0.0, 0.0]), 0.0);

        // Neue Balance: die lautere Seite behält ihren Pegel.
        // (Float-Vergleiche mit Epsilon: 0.4 * 0.8/0.4 ist nicht exakt 0.8.)
        let close = |a: &[f64], b: &[f64]| {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
        };
        assert!(close(&with_stereo_balance(&positions, &[0.8, 0.4], 0.0), &[0.8, 0.8]));
        assert!(close(&with_stereo_balance(&positions, &[0.8, 0.4], 1.0), &[0.0, 0.8]));
        assert!(close(&with_stereo_balance(&positions, &[0.8, 0.4], -1.0), &[0.8, 0.0]));
        // Roundtrip: gesetzt → gelesen.
        let set = with_stereo_balance(&positions, &[0.8, 0.8], -0.5);
        assert!((stereo_balance(&positions, &set) - -0.5).abs() < 1e-9);
        // Center/LFE bleiben unangetastet.
        let surround = vec!["FL".to_string(), "FR".to_string(), "FC".to_string(), "LFE".to_string()];
        let out = with_stereo_balance(&surround, &[0.8, 0.4, 0.7, 0.6], 1.0);
        assert_eq!(out[2], 0.7);
        assert_eq!(out[3], 0.6);
    }

    #[test]
    fn channel_scaling_keeps_balance() {
        // Gesamtlautstärke skaliert alle Kanäle gleich (model.h scaledChannels).
        assert_eq!(scaled_channels(&[0.8, 0.4], 0.5, &[]), vec![0.5, 0.25]);
        // Aus Stille gibt die gemerkte Balance die Form zurück.
        assert_eq!(
            scaled_channels(&[0.0, 0.0], 0.5, &[1.0, 0.5]),
            vec![0.5, 0.25]
        );
        // Ohne gemerkte Balance: alle Kanäle gleich.
        assert_eq!(scaled_channels(&[0.0, 0.0], 0.5, &[]), vec![0.5, 0.5]);
        assert_eq!(balance_of(&[0.8, 0.4]), vec![1.0, 0.5]);
        assert_eq!(balance_of(&[0.0, 0.0]), Vec::<f64>::new());
    }

    // --- System-Samplerate (audio.cpp/model.h) ---

    #[test]
    fn sample_rate_modes() {
        assert_eq!(sample_rate_of(&STANDARD_RATES, 48000), 0);
        assert_eq!(sample_rate_mode(0), "automatic");
        assert_eq!(sample_rate_of(&[48000], 48000), 48000);
        assert_eq!(sample_rate_mode(48000), "fixed");
        assert_eq!(sample_rate_of(&[44100, 96000], 48000), -1);
        assert_eq!(sample_rate_mode(-1), "custom");
        // Leere Liste: die clock.rate, sonst 48000.
        assert_eq!(sample_rate_of(&[], 96000), 96000);
        assert_eq!(sample_rate_of(&[], 0), 48000);
        // Unsortierte Eingabe wird sortiert verglichen.
        let mut shuffled = STANDARD_RATES;
        shuffled.reverse();
        assert_eq!(sample_rate_of(&shuffled, 48000), 0);
    }

    #[test]
    fn default_rate_selection() {
        assert_eq!(default_rate_for(&STANDARD_RATES), 48000);
        assert_eq!(default_rate_for(&[96000]), 96000);
        // Ohne 48000 in der Liste: die erste Rate (PipeWire verwirft sonst
        // die Liste, docs/audio.md §8.1).
        assert_eq!(default_rate_for(&[44100, 96000]), 44100);
        assert_eq!(default_rate_for(&[]), 48000);
    }

    // --- wpctl-Text (kompatibel zu system.rs) ---

    #[test]
    fn wpctl_volume_text() {
        assert_eq!(parse_wpctl_volume("Volume: 1.00").unwrap(), (1.0, false));
        assert_eq!(
            parse_wpctl_volume("Volume: 0.40 [MUTED]").unwrap(),
            (0.4, true)
        );
        assert!(parse_wpctl_volume("").is_err());
        assert!(parse_wpctl_volume("Volume: abc").is_err());
        assert_eq!(format_volume_arg(0.6), "0.60");
        assert_eq!(format_volume_arg(1.5), "1.00"); // begrenzt auf 100 %
        assert_eq!(format_volume_arg(-1.0), "0.00");
        assert_eq!(format_rates_arg(&[44100, 48000]), "[ 44100 48000 ]");
        assert_eq!(format_rates_arg(&[48000]), "[ 48000 ]");
    }

    // --- Icons (core.cpp iconFor) ---

    #[test]
    fn icon_fallbacks() {
        assert_eq!(icon_for(Direction::Output, "headset", "", ""), "audio-headset");
        assert_eq!(icon_for(Direction::Output, "headphone", "", ""), "audio-headphones");
        assert_eq!(icon_for(Direction::Output, "webcam", "", ""), "camera-web");
        assert_eq!(
            icon_for(Direction::Output, "", "", "alsa_output.pci.hdmi-stereo"),
            "video-display"
        );
        assert_eq!(
            icon_for(Direction::Input, "", "", "alsa_input.mic"),
            "audio-input-microphone"
        );
        assert_eq!(icon_for(Direction::Output, "", "bluetooth", "x"), "audio-headphones");
        assert_eq!(icon_for(Direction::Output, "", "pci", "x"), "audio-speakers");
    }

    // --- Der große Parser-Test mit real aufgenommenen Strukturen ---

    /// Kompaktes pw-dump-Bild, nachgebildet aus der Live-Ausgabe dieses
    /// Systems (PipeWire 1.6.12): zwei Geräte (eines mit Routen, eines ohne),
    /// drei Senken (eine unavailable), eine Quelle, ein App-Stream mit Link
    /// und target.object, die default- und settings-Metadaten.
    fn sample_dump() -> String {
        r#"[
  { "id": 0, "type": "PipeWire:Interface:Core", "info": { "props": { "core.name": "pipewire-0" } } },
  {
    "id": 50, "type": "PipeWire:Interface:Device",
    "info": {
      "props": {
        "media.class": "Audio/Device",
        "device.name": "alsa_card.pci-0000_01_00.1",
        "device.description": "GB203 High Definition Audio Controller",
        "device.icon-name": "audio-card-analog-pci",
        "device.bus": "pci",
        "device.api": "alsa"
      },
      "params": {
        "EnumProfile": [
          { "index": 0, "name": "off", "description": "Aus", "priority": 0, "available": "yes" },
          { "index": 1, "name": "output:hdmi-stereo", "description": "Digitales Stereo (HDMI)-Ausgabe", "priority": 5900, "available": "yes" },
          { "index": 2, "name": "output:hdmi-stereo-extra1", "description": "Digital Stereo (HDMI 2)-Ausgabe", "priority": 5700, "available": "no" }
        ],
        "Profile": [ { "index": 1, "name": "output:hdmi-stereo" } ],
        "Route": [
          { "index": 0, "direction": "Output", "available": "yes", "device": 4,
            "props": { "mute": false, "channelVolumes": [0.216007, 0.216007], "volumeStep": 1.5e-05, "channelMap": ["FL", "FR"] } },
          { "index": 1, "direction": "Output", "available": "no", "device": 5,
            "props": { "mute": false, "channelVolumes": [0.5, 0.5], "volumeStep": 0.0, "channelMap": ["FL", "FR"] } }
        ]
      }
    }
  },
  {
    "id": 51, "type": "PipeWire:Interface:Device",
    "info": {
      "props": {
        "media.class": "Audio/Device",
        "device.name": "alsa_card.usb-SteelSeries-00",
        "device.description": "Arctis Nova Pro Wireless",
        "device.bus": "usb",
        "device.form-factor": "headset",
        "device.api": "alsa"
      },
      "params": {
        "EnumProfile": [
          { "index": 0, "name": "off", "description": "Aus", "priority": 0, "available": "yes" },
          { "index": 7, "name": "pro-audio", "description": "Pro Audio", "priority": 1, "available": "yes" }
        ],
        "Profile": [ { "index": 7, "name": "pro-audio" } ],
        "Route": []
      }
    }
  },
  {
    "id": 52, "type": "PipeWire:Interface:Device",
    "info": {
      "props": {
        "media.class": "Audio/Device",
        "device.name": "alsa_card.pci-0000_00_1f.3",
        "device.description": "Internes Audio",
        "device.bus": "pci",
        "device.api": "alsa"
      },
      "params": {
        "EnumProfile": [
          { "index": 0, "name": "off", "description": "Aus", "priority": 0, "available": "yes" },
          { "index": 3, "name": "output:iec958-stereo+input:analog-stereo", "description": "Digitales Stereo", "priority": 5565, "available": "yes" }
        ],
        "Profile": [ { "index": 0, "name": "off" } ],
        "Route": []
      }
    }
  },
  {
    "id": 36, "type": "PipeWire:Interface:Node",
    "info": {
      "state": "running",
      "props": {
        "media.class": "Audio/Sink",
        "node.name": "alsa_output.usb-SteelSeries-00.pro-output-0",
        "node.description": "Arctis Nova Pro Wireless Pro",
        "device.id": "51",
        "card.profile.device": "0",
        "device.api": "alsa",
        "device.icon-name": "audio-card-analog",
        "device.form-factor": "headset",
        "device.bus": "usb",
        "object.serial": "61",
        "audio.position": "[ AUX0, AUX1 ]",
        "audio.allowed-rates": "[ 48000 ]",
        "audio.format": "S16LE",
        "mica.audio.rates": "[ 48000 ]",
        "mica.audio.formats": "[ \"S24LE\" \"S16LE\" ]"
      },
      "params": {
        "Props": [
          { "volume": 1.0, "mute": false, "channelVolumes": [1.0, 1.0], "channelMap": ["AUX0", "AUX1"] }
        ],
        "EnumFormat": [
          { "mediaType": "audio", "mediaSubtype": "raw", "format": "S16LE",
            "rate": { "default": 48000, "alt1": 48000 }, "channels": 2, "position": ["AUX0", "AUX1"] }
        ],
        "Format": [
          { "mediaType": "audio", "mediaSubtype": "raw", "format": "S16LE", "rate": 48000, "channels": 2 }
        ]
      }
    }
  },
  {
    "id": 60, "type": "PipeWire:Interface:Node",
    "info": {
      "state": "suspended",
      "props": {
        "media.class": "Audio/Sink",
        "node.name": "alsa_output.pci-0000_01_00.1.hdmi-stereo",
        "node.description": "GB203 Digitales Stereo (HDMI)",
        "device.id": "50",
        "card.profile.device": "4",
        "device.api": "alsa",
        "object.serial": "62",
        "audio.position": "[ FL, FR ]",
        "audio.allowed-rates": "[ 48000 ]",
        "audio.format": "S16LE"
      },
      "params": {
        "Props": [
          { "volume": 1.0, "mute": false, "channelVolumes": [0.216007, 0.216007], "channelMap": ["FL", "FR"] }
        ],
        "EnumFormat": [
          { "format": "S16LE", "rate": { "default": 48000, "min": 32000, "max": 192000 }, "channels": 2 }
        ],
        "Format": []
      }
    }
  },
  {
    "id": 61, "type": "PipeWire:Interface:Node",
    "info": {
      "state": "suspended",
      "props": {
        "media.class": "Audio/Sink",
        "node.name": "alsa_output.pci-0000_01_00.1.hdmi-stereo-extra1",
        "node.description": "GB203 HDMI 2 (raus)",
        "device.id": "50",
        "card.profile.device": "5",
        "device.api": "alsa",
        "object.serial": "63",
        "audio.position": "[ FL, FR ]"
      },
      "params": {
        "Props": [
          { "volume": 1.0, "mute": false, "channelVolumes": [0.5, 0.5], "channelMap": ["FL", "FR"] }
        ]
      }
    }
  },
  {
    "id": 99, "type": "PipeWire:Interface:Node",
    "info": {
      "state": "suspended",
      "props": {
        "media.class": "Audio/Source",
        "node.name": "alsa_input.usb-RODE-00.mono-fallback",
        "node.description": "RØDE NT-USB+ Mono",
        "device.id": "98",
        "card.profile.device": "2",
        "device.api": "alsa",
        "object.serial": "64",
        "audio.position": "[ MONO ]"
      },
      "params": {
        "Props": [
          { "volume": 1.0, "mute": false, "channelVolumes": [1.0], "channelMap": ["MONO"] }
        ]
      }
    }
  },
  {
    "id": 75, "type": "PipeWire:Interface:Node",
    "info": {
      "state": "running",
      "props": {
        "media.class": "Stream/Output/Audio",
        "node.name": "firefox-75",
        "application.process.binary": "firefox",
        "application.name": "Firefox",
        "application.icon-name": "firefox",
        "application.id": "org.mozilla.firefox",
        "object.serial": "80",
        "media.role": "Music"
      },
      "params": {
        "Props": [
          { "volume": 0.5, "mute": false, "channelVolumes": [0.125, 0.125], "channelMap": ["FL", "FR"] }
        ],
        "Format": [
          { "format": "S16LE", "rate": 44100, "channels": 2 }
        ]
      }
    }
  },
  {
    "id": 90, "type": "PipeWire:Interface:Link",
    "info": { "props": { "link.output.node": "75", "link.input.node": "36" } }
  },
  {
    "id": 42, "type": "PipeWire:Interface:Metadata",
    "props": { "metadata.name": "default" },
    "metadata": [
      { "subject": 0, "key": "default.audio.sink", "type": "Spa:String:JSON", "value": { "name": "alsa_output.usb-SteelSeries-00.pro-output-0" } },
      { "subject": 0, "key": "default.audio.source", "type": "Spa:String:JSON", "value": { "name": "alsa_input.usb-RODE-00.mono-fallback" } },
      { "subject": 75, "key": "target.object", "type": "Spa:Id", "value": "61" }
    ]
  },
  {
    "id": 31, "type": "PipeWire:Interface:Metadata",
    "props": { "metadata.name": "settings" },
    "metadata": [
      { "subject": 0, "key": "clock.rate", "type": "", "value": 48000 },
      { "subject": 0, "key": "clock.allowed-rates", "type": "", "value": "[ 48000 ]" }
    ]
  }
]"#
        .to_string()
    }

    #[test]
    fn parse_full_snapshot() {
        let state = parse_pw_dump(&sample_dump()).expect("sample parst");
        assert!(state.available);
        assert!(state.defaults_known);
        assert_eq!(state.default_output, "alsa_output.usb-SteelSeries-00.pro-output-0");
        assert_eq!(state.default_input, "alsa_input.usb-RODE-00.mono-fallback");
        assert!(state.errors.is_empty(), "errors: {:?}", state.errors);

        // Geräte: Profile, aktives, off-Zustand.
        assert_eq!(state.devices.len(), 3);
        let nv = state.device("alsa_card.pci-0000_01_00.1").unwrap();
        assert_eq!(nv.profiles.len(), 3);
        assert_eq!(nv.profile, 1);
        assert!(!nv.off);
        assert!(!nv.bluetooth);
        assert_eq!(nv.profiles[2].available, false); // "no"
        let arctis = state.device("alsa_card.usb-SteelSeries-00").unwrap();
        assert_eq!(arctis.profile, 7);
        assert_eq!(arctis.best_profile().map(|p| p.name.as_str()), Some("pro-audio"));
        let intern = state.device("alsa_card.pci-0000_00_1f.3").unwrap();
        assert!(intern.off); // aktives Profil "off"
        assert_eq!(state.off_devices().len(), 1);

        // Endpunkte: alle vier da (drei Senken + eine Quelle).
        assert_eq!(state.endpoints.len(), 4);

        // Der Standard-Output (Arctis): kubische Lautstärke, mica-Formate.
        let arctis_out = state.endpoint("alsa_output.usb-SteelSeries-00.pro-output-0").unwrap();
        assert!(arctis_out.is_default);
        assert_eq!(arctis_out.direction, Direction::Output);
        assert!((arctis_out.volume - 1.0).abs() < 1e-9);
        assert!(!arctis_out.muted);
        assert!(arctis_out.can_format);
        assert_eq!(arctis_out.device_name, "alsa_card.usb-SteelSeries-00");
        assert_eq!(arctis_out.rates, vec![48000]); // mica.audio.rates
        assert_eq!(arctis_out.formats.len(), 2); // eine pro Tiefe, tiefste zuerst
        assert_eq!(arctis_out.formats[0].name, "S24LE");
        assert_eq!(arctis_out.formats[0].bits, 24);
        assert_eq!(arctis_out.formats[1].bits, 16);
        assert_eq!(arctis_out.fixed_rate, 48000); // einzige allowed rate
        assert_eq!(arctis_out.fixed_format, "S16LE");
        assert_eq!(arctis_out.rate, 48000); // läuft → Format gelesen
        assert_eq!(arctis_out.bits, 16);
        assert!(arctis_out.running);
        // AUX0/AUX1 sind keine Links/Rechts-Positionen: nicht stereo.
        assert!(!arctis_out.stereo);
        assert_eq!(arctis_out.balance, 0.0);
        // Kein Route-Eintrag am Gerät 51 → Knoten-Props, step unbekannt.
        assert_eq!(arctis_out.volume_step, 0.0);
        assert_eq!(arctis_out.intervals, EVEN_GRID);
        // Converted: Firefox läuft mit 44100 auf dem 48000-Endpunkt.
        assert_eq!(arctis_out.converted.len(), 1);
        assert_eq!(arctis_out.converted[0].name, "Firefox");
        assert_eq!(arctis_out.converted[0].rate, 44100);

        // HDMI-Senke: Route gematcht (card.profile.device 4 == route.device 4).
        let hdmi = state.endpoint("alsa_output.pci-0000_01_00.1.hdmi-stereo").unwrap();
        assert!(!hdmi.is_default);
        // linear 0.216007 → kubisch 0.60 (live gegen wpctl verifiziert).
        assert!((hdmi.volume - 0.60).abs() < 1e-3, "volume: {}", hdmi.volume);
        assert!(hdmi.available); // Route "yes"
        assert!((hdmi.volume_step - 1.5e-05).abs() < 1e-12);
        assert_eq!(hdmi.intervals, 66666);
        assert!(hdmi.stereo); // FL/FR aus der Route-channelMap
        assert_eq!(hdmi.balance, 0.0); // beide Kanäle gleich
        assert_eq!(hdmi.rate, 0); // suspendiert → kein Format
        // EnumFormat-Range 32000..192000 → Standard-Raten darin.
        assert_eq!(hdmi.rates, vec![44100, 48000, 88200, 96000, 176400, 192000]);

        // Nicht verfügbare Senke: in endpoints, aber nicht in outputs.
        let unplugged = state.endpoint("alsa_output.pci-0000_01_00.1.hdmi-stereo-extra1").unwrap();
        assert!(!unplugged.available); // Route "no"
        assert!(!state.outputs.iter().any(|e| e.id == 61));
        assert_eq!(state.outputs.len(), 2); // 36 + 60 (61 herausgefiltert)
        assert_eq!(state.inputs.len(), 1);

        // Quelle: Standard-Input, Mono → nicht stereo.
        let mic = state.endpoint("alsa_input.usb-RODE-00.mono-fallback").unwrap();
        assert!(mic.is_default);
        assert_eq!(mic.direction, Direction::Input);
        assert!(!mic.stereo);

        // Stream: Identität, kubische Lautstärke, Link, target.object.
        assert_eq!(state.streams.len(), 1);
        let stream = &state.streams[0];
        assert_eq!(stream.app_key, "firefox");
        assert_eq!(stream.app_name, "Firefox");
        assert_eq!(stream.direction, Direction::Output);
        assert!((stream.volume - 0.5).abs() < 1e-3); // cbrt(0.125)
        assert!(stream.running);
        assert_eq!(stream.rate, 44100);
        assert_eq!(stream.endpoint_id, 36); // über den Link
        assert_eq!(stream.target, "alsa_output.usb-SteelSeries-00.pro-output-0"); // serial 61
        assert!(stream.is_app());

        // App-Gruppe (appValue-Logik).
        assert_eq!(state.apps.len(), 1);
        let app = &state.apps[0];
        assert_eq!(app.key, "firefox");
        assert!(app.playing);
        assert!(!app.recording);
        assert!((app.volume - 0.5).abs() < 1e-3);
        assert!(!app.muted);
        assert_eq!(app.output, "alsa_output.usb-SteelSeries-00.pro-output-0");
        assert_eq!(app.output_description, "Arctis Nova Pro Wireless Pro");
        assert_eq!(app.input, "");
        assert_eq!(app.stream_ids, vec![75]);

        // System-Samplerate: [ 48000 ] → fixed 48000 (Live-Stand).
        assert!(state.sample_rate.known);
        assert_eq!(state.sample_rate.mode, "fixed");
        assert_eq!(state.sample_rate.rate, 48000);
        assert_eq!(state.sample_rate.clock_rate, 48000);
        assert_eq!(state.sample_rate.allowed_rates, vec![48000]);
        assert_eq!(state.sample_rate.choices, STANDARD_RATES.to_vec());

        // Komfort-Zugriffe.
        assert_eq!(state.default_output().map(|e| e.id), Some(36));
        assert_eq!(state.default_input().map(|e| e.id), Some(99));
    }

    #[test]
    fn parse_bounds_and_errors() {
        // Ungültiges JSON.
        assert!(parse_pw_dump("kein json").is_err());
        // Wurzel kein Array.
        assert!(parse_pw_dump("{\"id\": 1}").is_err());
        // Zu groß (Limit überschritten).
        let huge = "x".repeat(MAX_JSON_BYTES + 1);
        assert!(parse_pw_dump(&huge).is_err());
        // Leerer Graph: kein Core → nicht verfügbar, ehrlicher Fehler.
        let state = parse_pw_dump("[]").unwrap();
        assert!(!state.available);
        assert!(!state.errors.is_empty());
        // Core ohne Metadaten: verfügbar, Standards unbekannt.
        let state = parse_pw_dump(
            r#"[{ "id": 0, "type": "PipeWire:Interface:Core", "info": { "props": {} } }]"#,
        )
        .unwrap();
        assert!(state.available);
        assert!(!state.defaults_known);
        assert!(!state.sample_rate.known);
        assert_eq!(state.sample_rate.mode, "");
        assert_eq!(state.default_output, "");
    }

    #[test]
    fn parse_stream_filters() {
        // Monitore, Output-Aufnahmen und interne Streams sind keine Apps.
        let dump = r#"[
          { "id": 0, "type": "PipeWire:Interface:Core", "info": { "props": {} } },
          { "id": 36, "type": "PipeWire:Interface:Node", "info": { "state": "running",
              "props": { "media.class": "Audio/Sink", "node.name": "sink-a", "object.serial": "61" },
              "params": { "Props": [ { "channelVolumes": [1.0, 1.0], "mute": false } ] } } },
          { "id": 75, "type": "PipeWire:Interface:Node", "info": { "state": "running",
              "props": { "media.class": "Stream/Output/Audio", "node.name": "s1",
                "application.process.binary": "app1", "stream.monitor": true },
              "params": { "Props": [ { "channelVolumes": [1.0], "mute": false } ] } } },
          { "id": 76, "type": "PipeWire:Interface:Node", "info": { "state": "running",
              "props": { "media.class": "Stream/Input/Audio", "node.name": "s2",
                "application.process.binary": "app2", "stream.capture.sink": true },
              "params": { "Props": [ { "channelVolumes": [1.0], "mute": false } ] } } },
          { "id": 77, "type": "PipeWire:Interface:Node", "info": { "state": "running",
              "props": { "media.class": "Stream/Output/Audio", "node.name": "s3",
                "application.process.binary": "app3", "node.link-group": "filter" },
              "params": { "Props": [ { "channelVolumes": [1.0], "mute": false } ] } } },
          { "id": 78, "type": "PipeWire:Interface:Node", "info": { "state": "running",
              "props": { "media.class": "Stream/Output/Audio", "node.name": "s4",
                "application.name": "OhneBinary" },
              "params": { "Props": [ { "channelVolumes": [0.125], "mute": true } ] } } }
        ]"#;
        let state = parse_pw_dump(dump).unwrap();
        assert_eq!(state.streams.len(), 4);
        assert!(!state.streams[0].is_app()); // Monitor
        assert!(!state.streams[1].is_app()); // capture.sink
        assert!(!state.streams[2].is_app()); // link-group
        assert!(state.streams[3].is_app());
        // Nur eine App; Schlüssel fällt auf application.name zurück.
        assert_eq!(state.apps.len(), 1);
        assert_eq!(state.apps[0].key, "OhneBinary");
        assert!(state.apps[0].muted);
        assert!((state.apps[0].volume - 0.5).abs() < 1e-3);
    }

    #[test]
    fn parse_metadata_value_forms() {
        // default.audio.sink als Objekt (pw-dump löst Spa:String:JSON auf),
        // als JSON-String und als nackter Name.
        let dump = r#"[
          { "id": 0, "type": "PipeWire:Interface:Core", "info": { "props": {} } },
          { "id": 36, "type": "PipeWire:Interface:Node", "info": { "state": "suspended",
              "props": { "media.class": "Audio/Sink", "node.name": "sink-a", "object.serial": "61" },
              "params": {} } },
          { "id": 42, "type": "PipeWire:Interface:Metadata",
            "props": { "metadata.name": "default" },
            "metadata": [
              { "subject": 0, "key": "default.audio.sink", "value": "{\"name\":\"sink-a\"}" }
            ] }
        ]"#;
        let state = parse_pw_dump(dump).unwrap();
        assert_eq!(state.default_output, "sink-a");
        assert!(state.endpoint("sink-a").unwrap().is_default);

        let dump = r#"[
          { "id": 0, "type": "PipeWire:Interface:Core", "info": { "props": {} } },
          { "id": 42, "type": "PipeWire:Interface:Metadata",
            "props": { "metadata.name": "default" },
            "metadata": [
              { "subject": 0, "key": "default.audio.sink", "value": "sink-b" }
            ] }
        ]"#;
        let state = parse_pw_dump(dump).unwrap();
        assert_eq!(state.default_output, "sink-b");
    }

    #[test]
    fn parse_links_via_ports() {
        // Link mit Port-IDs statt Knoten-IDs; die Ports stehen absichtlich
        // HINTER dem Link im Array (zweite Auflösungsrunde).
        let dump = r#"[
          { "id": 0, "type": "PipeWire:Interface:Core", "info": { "props": {} } },
          { "id": 36, "type": "PipeWire:Interface:Node", "info": { "state": "running",
              "props": { "media.class": "Audio/Sink", "node.name": "sink-a", "object.serial": "61" },
              "params": { "Props": [ { "channelVolumes": [1.0, 1.0], "mute": false } ] } } },
          { "id": 75, "type": "PipeWire:Interface:Node", "info": { "state": "running",
              "props": { "media.class": "Stream/Output/Audio", "node.name": "s1",
                "application.process.binary": "app1" },
              "params": { "Props": [ { "channelVolumes": [1.0], "mute": false } ] } } },
          { "id": 90, "type": "PipeWire:Interface:Link",
            "info": { "output-port-id": 501, "input-port-id": 502 } },
          { "id": 501, "type": "PipeWire:Interface:Port",
            "info": { "props": { "node.id": 75 } } },
          { "id": 502, "type": "PipeWire:Interface:Port",
            "info": { "props": { "node.id": 36 } } }
        ]"#;
        let state = parse_pw_dump(dump).unwrap();
        assert_eq!(state.streams.len(), 1);
        assert_eq!(state.streams[0].endpoint_id, 36);
    }

    /// Live-Smoke-Test (nur lesend): `cargo test -- --ignored`.
    /// Vergleicht den pw-dump-Snapshot mit `wpctl get-volume` (derselben
    /// Lesart wie system.rs). Schreibt nichts, startet nichts.
    #[test]
    #[ignore = "live read-only smoke test: cargo test -- --ignored"]
    fn live_smoke_read_only() {
        let state = load_state();
        assert!(state.available, "pw-dump Fehler: {:?}", state.errors);
        assert!(state.defaults_known, "default-Metadaten fehlen");
        eprintln!(
            "live: {} Geräte, {} Outputs, {} Inputs, {} Apps, Sample-Rate {} ({})",
            state.devices.len(),
            state.outputs.len(),
            state.inputs.len(),
            state.apps.len(),
            state.sample_rate.rate,
            state.sample_rate.mode
        );
        if let Some(default) = state.default_output() {
            let (volume, muted) =
                get_volume("@DEFAULT_AUDIO_SINK@").expect("wpctl get-volume Sink");
            assert!(
                (f64::from(volume) - default.volume).abs() < 0.05,
                "wpctl {} vs pw-dump {}",
                volume,
                default.volume
            );
            assert_eq!(muted, default.muted, "Mute-Zustand widerspricht sich");
        }
        if let Some(default) = state.default_input() {
            let (volume, muted) =
                get_volume("@DEFAULT_AUDIO_SOURCE@").expect("wpctl get-volume Source");
            assert!(
                (f64::from(volume) - default.volume).abs() < 0.05,
                "wpctl {} vs pw-dump {}",
                volume,
                default.volume
            );
            assert_eq!(muted, default.muted, "Mute-Zustand widerspricht sich");
        }
    }
}
