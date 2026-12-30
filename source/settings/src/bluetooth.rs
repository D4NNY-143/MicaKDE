//! Bluetooth-Backend: Client für den Session-Dienst `org.mica.Bluetooth`
//! (`/org/mica/Bluetooth`) von mica-bluetooth, aufgerufen über
//! `busctl --user --json=short` und mit serde_json ausgewertet.
//!
//! Vorbild ist der QML-Client `common/bluetooth` (Bluetooth-Singleton) sowie
//! `DeviceState.qml`, `BluetoothPage.qml`, `BluetoothDevice.qml` und
//! `AddDeviceDialog.qml` der alten App; die D-Bus-Schnittstelle ist in
//! `docs/bluetooth.md` §7 beschrieben (Daemon: `source/bluetooth/src/service.c`,
//! `model.c`). Gelesen werden die Properties Available, PlatformBlocked,
//! Active, Adapter, Adapters, Search und StillVisible sowie die Methode
//! Devices. Die schreibenden Methoden (SetPowered, UseAdapter, Connect,
//! Disconnect, Rename, Remove, Cancel, StartSearch, StopSearch,
//! StopBeingVisible) sind implementiert, werden von diesem Modul aber nur
//! auf ausdrücklichen Aufruf hin ausgeführt.
//!
//! JSON-Form von `busctl --json=short` (systemd 263, live geprüft):
//! - `get-property`: `{"type":"<signatur>","data":<wert>}`
//! - `call`: `{"type":"<signatur>","data":[<rückgabe>, ...]}` — data ist
//!   immer eine Liste der Rückgabewerte.
//! - Varianten in a{sv}: `{"type":"<signatur>","data":<wert>}`; a{sv} wird
//!   zum JSON-Objekt Schlüssel → Varianten-Wrapper, aa{sv} zum Array davon.
//! - Devices (`a{oa{sv}}`): `data[0]` ist ein JSON-Objekt, das den Geräte-Pfad
//!   auf sein Varianten-Wörterbuch abbildet; leer: `{"type":"a{oa{sv}}","data":[{}]}`.
//! - Fehler: Exit-Code 1 und Klartext auf stderr (auch mit --json=short).
//!
//! Nicht unterstützt auf diesem Pfad: die Pairing-Fragen (Questions,
//! PresentQuestions, Answer sowie Add mit promptsHere=true). Der Daemon lässt
//! sie gemäß docs/bluetooth.md §7.3 nur für die Mica-eigenen Programme
//! (mica-shell, mica-settings; feste installierte Pfade, geprüft über
//! /proc/PID/exe) zu und würde sie für dieses Binary (mica-settings-gpui)
//! mit org.mica.Bluetooth.Error.NotAllowed ablehnen. `questions()` und
//! `answer()` liefern deshalb immer einen erklärenden Fehler. `Add` ist
//! bewusst nicht angeboten: Mit promptsHere=true würde es abgelehnt, mit
//! promptsHere=false zeichnet die Shell die Fragen — beides ist hier kein
//! Pairing-Dialog in dieser App.

#![allow(dead_code)] // Complete backend API; the UI integrates it in page waves.

use std::process::Command;

use serde_json::Value;

/// Der D-Bus-Name des Dienstes auf der Session-Bus.
pub const BUS_NAME: &str = "org.mica.Bluetooth";
/// Der Objektpfad des Dienstes.
pub const OBJECT_PATH: &str = "/org/mica/Bluetooth";
/// Die Schnittstelle, die alle Properties und Methoden trägt.
pub const INTERFACE: &str = "org.mica.Bluetooth";

/// Timeout für schreibende Aufrufe in Sekunden. Wie der QML-Client
/// (callTimeout = 40000 ms): Der Daemon antwortet erst, wenn die Operation
/// beendet ist; seine Schritt-Zeitlimits liegen bei 30 s.
const WRITE_TIMEOUT_SECS: &str = "40";

/// Der Adapter in Benutzung (Property `Adapter`, a{sv}).
///
/// Fehlende Schlüssel werden wie im QML-Client auf Standardwerte abgebildet;
/// unbekannte Schlüssel werden ignoriert (docs/bluetooth.md §7: Wörterbücher
/// dürfen wachsen).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdapterInfo {
    pub path: String,
    pub address: String,
    pub name: String,
    pub powered: bool,
    pub power_state: String,
    pub discoverable: bool,
    pub discovering: bool,
}

/// Ein Eintrag der Property `Adapters` (aa{sv}): path, address, name, inUse.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdapterEntry {
    pub path: String,
    pub address: String,
    pub name: String,
    pub in_use: bool,
}

/// Ein Gerät aus der Methode `Devices` (a{oa{sv}}), plus der aus dem Pfad
/// bestehenden Schlüssel `path`.
///
/// Entspricht den Feldern, die BluetoothPage.qml, BluetoothDevice.qml,
/// DeviceState.qml und AddDeviceDialog.qml lesen. Wie im QML-Client:
/// `battery` ist -1, wenn der Daemon keinen Wert meldet, `rssi` ist 0 ohne
/// Signalwert, `operation`/`error`/`message` sind "" wenn nichts läuft bzw.
/// nichts fehlgeschlagen ist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub path: String,
    pub address: String,
    pub name: String,
    pub icon: String,
    /// Der Schlüssel `type` des Daemons: mouse, keyboard, gamepad, tablet,
    /// headset, headphones, speaker, phone, computer oder other.
    pub device_type: String,
    pub paired: bool,
    pub trusted: bool,
    pub connected: bool,
    pub blocked: bool,
    /// Prozent, -1 wenn unbekannt (QML-Konvention).
    pub battery: i64,
    /// Signalstärke, 0 wenn unbekannt (QML-Konvention).
    pub rssi: i64,
    /// Der laufende Schritt: pairing, trusting, connecting, disconnecting,
    /// removing oder renaming; "" wenn keiner läuft.
    pub operation: String,
    /// Der stabile Fehlercode der letzten fehlgeschlagenen Operation, "" wenn
    /// keine.
    pub error: String,
    /// Die Klartext-Meldung dazu, "" wenn keine.
    pub message: String,
    /// Ob eine Pairing-Frage zu diesem Gerät offen ist. Auf diesem Pfad
    /// immer false: Die offene Frage kann nicht gelesen werden, siehe
    /// [`questions`].
    pub waiting: bool,
}

impl Default for DeviceInfo {
    /// Wie der QML-Client: ohne Akku-Angabe ist `battery` -1 (unbekannt),
    /// nicht 0 — 0 Prozent wäre eine falsche Meldung.
    fn default() -> Self {
        Self {
            path: String::new(),
            address: String::new(),
            name: String::new(),
            icon: String::new(),
            device_type: String::new(),
            paired: false,
            trusted: false,
            connected: false,
            blocked: false,
            battery: -1,
            rssi: 0,
            operation: String::new(),
            error: String::new(),
            message: String::new(),
            waiting: false,
        }
    }
}

impl DeviceInfo {
    /// DeviceState.qml `state()` (deutsche Texte aus mica-settings_de.ts):
    /// wartet eine Frage, der laufende Schritt, die Fehlermeldung der letzten
    /// Operation oder der Paarungs-/Verbindungszustand.
    pub fn state_text(&self) -> String {
        if self.waiting {
            return "Warten Sie ...".into();
        }
        let operation = match self.operation.as_str() {
            "pairing" | "trusting" => Some("Kopplung ..."),
            "connecting" => Some("Verbindung wird hergestellt…"),
            "disconnecting" => Some("Wird getrennt"),
            "removing" => Some("Wird entfernt..."),
            "renaming" => Some("Umbenennung..."),
            _ => None,
        };
        if let Some(text) = operation {
            return text.into();
        }
        if !self.message.is_empty() {
            return self.message.clone();
        }
        if !self.paired {
            return String::new();
        }
        if self.connected {
            "Verbunden".into()
        } else {
            "Gekoppelt".into()
        }
    }

    /// DeviceState.qml `description()`: der Zustand, mit Akku-Angabe
    /// (" · "-getrennt), wenn das Gerät eine meldet.
    pub fn description_text(&self) -> String {
        let state = self.state_text();
        if self.battery >= 0 {
            let battery = format!("Akku {} %", self.battery);
            if state.is_empty() {
                battery
            } else {
                format!("{state} · {battery}")
            }
        } else {
            state
        }
    }

    /// DeviceState.qml `icon()`: BlueZ' Icon-Name, oder
    /// "preferences-system-bluetooth", wenn der Daemon "bluetooth" (kein
    /// Icon) meldet.
    pub fn icon_name(&self) -> &str {
        if !self.icon.is_empty() && self.icon != "bluetooth" {
            &self.icon
        } else {
            "preferences-system-bluetooth"
        }
    }

    /// DeviceState.qml `cancellable()`: die Schritte, die Cancel stoppen
    /// kann (docs/bluetooth.md §6.3).
    pub fn cancellable(&self) -> bool {
        matches!(self.operation.as_str(), "pairing" | "trusting" | "connecting")
    }

    /// BluetoothDevice.qml `busy`: eine Operation läuft.
    pub fn busy(&self) -> bool {
        !self.operation.is_empty()
    }
}

/// Die Property `Search` (docs/bluetooth.md §6.6): "" ohne Lease, "visible"
/// mit Discoverable-Filter, "shared" wenn ein anderer Client bereits
/// suchte, "plain" wenn kein Lease Sichtbarkeit wollte. Unbekannte Werte
/// bleiben als `Unknown` erhalten, statt den Lesevorgang scheitern zu
/// lassen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchMode {
    None,
    Visible,
    Shared,
    Plain,
    Unknown(String),
}

impl SearchMode {
    pub fn as_str(&self) -> &str {
        match self {
            Self::None => "",
            Self::Visible => "visible",
            Self::Shared => "shared",
            Self::Plain => "plain",
            Self::Unknown(value) => value,
        }
    }
}

impl std::str::FromStr for SearchMode {
    type Err = std::convert::Infallible;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Ok(match value {
            "" => Self::None,
            "visible" => Self::Visible,
            "shared" => Self::Shared,
            "plain" => Self::Plain,
            other => Self::Unknown(other.to_owned()),
        })
    }
}

/// Eine Pairing-Frage, wie docs/bluetooth.md §7.2 sie beschreibt
/// (Questions → a(toa{sv})). Wird auf diesem Pfad nie erzeugt: siehe
/// [`questions`]. Das Struct dokumentiert nur die Form für eine mögliche
/// spätere Anbindung als vertrauenswürdige Mica-UI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuestionInfo {
    pub id: u64,
    pub device: String,
    pub kind: String,
    pub name: String,
    pub icon: String,
    pub address: String,
    pub unsolicited: bool,
    pub drawn_by: String,
}

/// Ein eingelesener Stand des Dienstes: alle Properties plus die Geräte aus
/// `Devices`. Die Geräte enthält der Daemon nur für den Adapter in Benutzung
/// (mica_bt_device_listed).
#[derive(Clone, Debug, Default)]
pub struct BluetoothState {
    pub available: bool,
    pub platform_blocked: bool,
    pub active: bool,
    /// Der Adapter in Benutzung; None, wenn der Daemon ein leeres Wörterbuch
    /// meldet (kein Adapter).
    pub adapter: Option<AdapterInfo>,
    pub adapters: Vec<AdapterEntry>,
    pub search: SearchMode,
    pub still_visible: bool,
    pub devices: Vec<DeviceInfo>,
}

impl Default for SearchMode {
    fn default() -> Self {
        Self::None
    }
}

impl BluetoothState {
    /// Liest alle Properties und die Geräteliste über busctl ein.
    ///
    /// Schlägt fehl, wenn der Dienst nicht erreichbar ist oder eine Antwort
    /// nicht dem erwarteten JSON-Form entspricht; der Aufrufer kann das wie
    /// die alte App als "nicht verfügbar" darstellen.
    pub fn load() -> Result<Self, String> {
        Ok(Self {
            available: parse_bool_property(&get_property("Available")?, "Available")?,
            platform_blocked: parse_bool_property(&get_property("PlatformBlocked")?, "PlatformBlocked")?,
            active: parse_bool_property(&get_property("Active")?, "Active")?,
            adapter: parse_adapter_property(&get_property("Adapter")?, "Adapter")?,
            adapters: parse_adapters_property(&get_property("Adapters")?, "Adapters")?,
            search: parse_string_property(&get_property("Search")?, "Search")?
                .parse()
                .unwrap_or(SearchMode::None),
            still_visible: parse_bool_property(&get_property("StillVisible")?, "StillVisible")?,
            devices: parse_devices_reply(&call_method(&["Devices"])?, "Devices")?,
        })
    }

    /// Bluetooth.powered der alten App ohne deren Requested-Logik: der
    /// tatsächliche Stand des Adapters (available && adapter.powered). Die
    /// alte App zeigte am Schalter zwischenzeitlich den gewünschten Wert;
    /// das müsste die Oberfläche selbst nachziehen.
    pub fn powered(&self) -> bool {
        self.available && self.adapter.as_ref().is_some_and(|adapter| adapter.powered)
    }

    /// Der Name des Adapters in Benutzung, "" wenn keiner da ist
    /// (Bluetooth.adapter.name in BluetoothPage.qml).
    pub fn adapter_name(&self) -> &str {
        self.adapter.as_ref().map(|adapter| adapter.name.as_str()).unwrap_or("")
    }

    /// Bluetooth.adapter.discoverable, false wenn kein Adapter da ist.
    pub fn adapter_discoverable(&self) -> bool {
        self.adapter.as_ref().is_some_and(|adapter| adapter.discoverable)
    }

    /// Die Beschreibung der Power-Karte in BluetoothPage.qml: "Aus", "Ein"
    /// oder 'Sichtbar als „<Name>“' (BlueZ' eigener Discoverable-Stand).
    pub fn power_description(&self) -> String {
        if !self.powered() {
            "Aus".into()
        } else if self.adapter_discoverable() {
            format!("Sichtbar als „{}“", self.adapter_name())
        } else {
            "Ein".into()
        }
    }

    /// Bluetooth.paired: die gekoppelten Geräte, Verbundene zuerst, dann nach
    /// Name (stabile Sortierung wie im QML-Client; dort localeAwareCompare,
    /// hier byteweise — bei nicht-ASCII-Namen kann die Reihenfolge abweichen).
    pub fn paired(&self) -> Vec<DeviceInfo> {
        let mut list: Vec<DeviceInfo> =
            self.devices.iter().filter(|device| device.paired).cloned().collect();
        list.sort_by(|a, b| {
            if a.connected != b.connected {
                return if a.connected { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
            }
            a.name.cmp(&b.name)
        });
        list
    }

    /// Bluetooth.found: die nicht gekoppelten Geräte, die nähesten zuerst
    /// (höheres rssi zuerst, Geräte ohne Signalwert zuletzt), dann nach Name.
    pub fn found(&self) -> Vec<DeviceInfo> {
        let mut list: Vec<DeviceInfo> =
            self.devices.iter().filter(|device| !device.paired).cloned().collect();
        list.sort_by(|a, b| {
            let a_silent = a.rssi == 0;
            let b_silent = b.rssi == 0;
            if a_silent != b_silent {
                return if b_silent { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
            }
            if a.rssi != b.rssi {
                return b.rssi.cmp(&a.rssi);
            }
            a.name.cmp(&b.name)
        });
        list
    }

    /// Ob irgendein Client einen Such-Lease hält (Search != ""). Achtung:
    /// Das QML-Client-Singleton meldet unter `searching` nur den *eigenen*
    /// Lease; wer hier startet, verfolgt seine Lease-ID aus
    /// [`start_search`] selbst.
    pub fn search_active(&self) -> bool {
        !matches!(self.search, SearchMode::None)
    }

    /// Bluetooth.searchShared: ein anderer Client suchte bereits, dieser PC
    /// wird nicht sichtbar gemacht (docs/bluetooth.md §6.6, Regel 1).
    pub fn search_shared(&self) -> bool {
        matches!(self.search, SearchMode::Shared)
    }

    /// Bluetooth.pairing soweit aus den Gerätedaten ableitbar: das Gerät mit
    /// laufendem pairing/trusting. Die eigenen Add- und Frage-Anteile des
    /// QML-Clients entfallen hier (siehe [`questions`]).
    pub fn pairing_path(&self) -> Option<&str> {
        self.devices
            .iter()
            .find(|device| matches!(device.operation.as_str(), "pairing" | "trusting"))
            .map(|device| device.path.as_str())
    }
}

// ------------------------------------------------------------ busctl --

/// Führt busctl aus und liefert stdout. Fehlermeldungen stehen bei busctl
/// auf stderr (Exit-Code 1), auch mit --json=short.
fn run_busctl(args: &[&str]) -> Result<String, String> {
    let output = Command::new("busctl")
        .args(args)
        .output()
        .map_err(|error| format!("busctl konnte nicht gestartet werden: {error}"))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if message.is_empty() {
            format!("busctl {} fehlgeschlagen (Status {})", args.join(" "), output.status)
        } else {
            format!("busctl {}: {message}", args.join(" "))
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// `busctl --user --json=short get-property … <property>` (nur lesend).
fn get_property(property: &str) -> Result<String, String> {
    run_busctl(&["--user", "--json=short", "get-property", BUS_NAME, OBJECT_PATH, INTERFACE, property])
}

/// `busctl --user --json=short call … <argumente>` (nur lesend, z. B. Devices).
fn call_method(arguments: &[&str]) -> Result<String, String> {
    let mut args = vec!["--user", "--json=short", "call", BUS_NAME, OBJECT_PATH, INTERFACE];
    args.extend_from_slice(arguments);
    run_busctl(&args)
}

/// Wie [`call_method`], aber für schreibende Methoden mit dem Timeout des
/// QML-Clients (40 s). Wird nur von den öffentlichen Aktionsfunktionen
/// aufgerufen, niemals beim Lesen.
fn call_write(arguments: &[&str]) -> Result<String, String> {
    let mut args = vec![
        "--user",
        "--json=short",
        "--timeout",
        WRITE_TIMEOUT_SECS,
        "call",
        BUS_NAME,
        OBJECT_PATH,
        INTERFACE,
    ];
    args.extend_from_slice(arguments);
    run_busctl(&args)
}

// ------------------------------------------------------------ Parser --

/// Ein busctl-JSON-Wert: `{"type": "<signatur>", "data": <wert>}`.
fn typed<'a>(value: &'a Value, what: &str) -> Result<(&'a str, &'a Value), String> {
    let object = value.as_object().ok_or_else(|| format!("{what}: kein JSON-Objekt"))?;
    let signature =
        object.get("type").and_then(Value::as_str).ok_or_else(|| format!("{what}: \"type\" fehlt"))?;
    let data = object.get("data").ok_or_else(|| format!("{what}: \"data\" fehlt"))?;
    Ok((signature, data))
}

/// Die Wurzel einer busctl-Antwort mit erwarteter Signatur: das `data` des
/// Wurzelobjekts als eigener Wert.
fn typed_root(json: &str, signature: &str, what: &str) -> Result<Value, String> {
    let root: Value =
        serde_json::from_str(json).map_err(|error| format!("{what}: ungültiges JSON: {error}"))?;
    let (actual, data) = typed(&root, what)?;
    if actual != signature {
        return Err(format!("{what}: Signatur \"{actual}\" statt \"{signature}\""));
    }
    Ok(data.clone())
}

/// Ein Varianten-Eintrag eines a{sv}-Wörterbuchs: Schlüssel →
/// (`Signatur`, Wert). Fehlende oder formal kaputte Einträge werden wie im
/// QML-Client ignoriert (Standardwert), mit einer Warnung im Log.
fn variant<'a>(dict: &'a Value, key: &str) -> Option<(&'a str, &'a Value)> {
    let entry = dict.get(key)?;
    match typed(entry, key) {
        Ok(pair) => Some(pair),
        Err(error) => {
            log::warn!("Bluetooth: {error}");
            None
        }
    }
}

/// String-Feld eines a{sv}-Wörterbuchs, "" wenn fehlend oder anders typisiert.
fn str_field(dict: &Value, key: &str) -> String {
    match variant(dict, key) {
        Some((_, Value::String(value))) => value.clone(),
        _ => String::new(),
    }
}

/// Bool-Feld eines a{sv}-Wörterbuchs, false wenn fehlend oder anders typisiert.
fn bool_field(dict: &Value, key: &str) -> bool {
    match variant(dict, key) {
        Some((_, Value::Bool(value))) => *value,
        _ => false,
    }
}

/// Ganzzahliges Feld (y, n, q, u, t) eines a{sv}-Wörterbuchs, 0 wenn fehlend.
fn int_field(dict: &Value, key: &str) -> i64 {
    match variant(dict, key) {
        Some((_, Value::Number(value))) => value.as_i64().unwrap_or(0),
        _ => 0,
    }
}

/// Property vom Typ b: `{"type":"b","data":true|false}`.
fn parse_bool_property(json: &str, what: &str) -> Result<bool, String> {
    typed_root(json, "b", what)?
        .as_bool()
        .ok_or_else(|| format!("{what}: kein boolescher Wert"))
}

/// Property vom Typ s: `{"type":"s","data":"…"}`.
fn parse_string_property(json: &str, what: &str) -> Result<String, String> {
    typed_root(json, "s", what)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("{what}: kein String-Wert"))
}

/// Property `Adapter` (a{sv}): die Felder des Adapters in Benutzung; ein
/// leeres Wörterbuch bedeutet kein Adapter → None.
fn parse_adapter_property(json: &str, what: &str) -> Result<Option<AdapterInfo>, String> {
    let data = typed_root(json, "a{sv}", what)?;
    let dict = data.as_object().ok_or_else(|| format!("{what}: kein Wörterbuch"))?;
    if dict.is_empty() {
        return Ok(None);
    }
    Ok(Some(AdapterInfo {
        path: str_field(&data, "path"),
        address: str_field(&data, "address"),
        name: str_field(&data, "name"),
        powered: bool_field(&data, "powered"),
        power_state: str_field(&data, "powerState"),
        discoverable: bool_field(&data, "discoverable"),
        discovering: bool_field(&data, "discovering"),
    }))
}

/// Property `Adapters` (aa{sv}): Array von Wörterbüchern mit path, address,
/// name, inUse.
fn parse_adapters_property(json: &str, what: &str) -> Result<Vec<AdapterEntry>, String> {
    let data = typed_root(json, "aa{sv}", what)?;
    let entries = data.as_array().ok_or_else(|| format!("{what}: kein Array"))?;
    Ok(entries
        .iter()
        .filter(|entry| entry.is_object())
        .map(|entry| AdapterEntry {
            path: str_field(entry, "path"),
            address: str_field(entry, "address"),
            name: str_field(entry, "name"),
            in_use: bool_field(entry, "inUse"),
        })
        .collect())
}

/// Antwort der Methode `Devices` (a{oa{sv}}): `data` ist die Liste der
/// Rückgabewerte, `data[0]` das Wörterbuch Geräte-Pfad → Varianten-Wörterbuch.
/// Leer ist `{"type":"a{oa{sv}}","data":[{}]}`. Die Geräte werden wie die
/// QMap des QML-Clients nach Pfad sortiert.
fn parse_devices_reply(json: &str, what: &str) -> Result<Vec<DeviceInfo>, String> {
    let data = typed_root(json, "a{oa{sv}}", what)?;
    let replies = data.as_array().ok_or_else(|| format!("{what}: kein Array der Rückgabewerte"))?;
    let dict = replies
        .first()
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{what}: kein Geräte-Wörterbuch in data[0]"))?;
    let mut devices: Vec<DeviceInfo> = dict
        .iter()
        .filter(|(_, details)| details.is_object())
        .map(|(path, details)| DeviceInfo {
            path: path.clone(),
            address: str_field(details, "address"),
            name: str_field(details, "name"),
            icon: str_field(details, "icon"),
            device_type: str_field(details, "type"),
            paired: bool_field(details, "paired"),
            trusted: bool_field(details, "trusted"),
            connected: bool_field(details, "connected"),
            blocked: bool_field(details, "blocked"),
            battery: if details.get("battery").is_some() { int_field(details, "battery") } else { -1 },
            rssi: int_field(details, "rssi"),
            operation: str_field(details, "operation"),
            error: str_field(details, "error"),
            message: str_field(details, "message"),
            waiting: false,
        })
        .collect();
    devices.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(devices)
}

/// Antwort von `StartSearch` (t): `{"type":"t","data":[<lease>]}`.
fn parse_lease_reply(json: &str) -> Result<u64, String> {
    let data = typed_root(json, "t", "StartSearch")?;
    data.as_array()
        .and_then(|replies| replies.first())
        .and_then(Value::as_u64)
        .ok_or_else(|| "StartSearch: keine Lease-ID in der Antwort".to_owned())
}

// ------------------------------------------------------------ Aktionen --
//
// Alle schreiben über denselben Dienst wie der QML-Client. Sie werden von
// diesem Modul nirgends von selbst aufgerufen; das Lesen (load) benutzt
// ausschließlich get_property/call_method.

/// SetPowered(b): den Adapter in Benutzung ein- oder ausschalten
/// (docs/bluetooth.md §6.3). Antwortet erst, wenn der Wechsel durch ist.
pub fn set_powered(on: bool) -> Result<(), String> {
    call_write(&["SetPowered", "b", if on { "true" } else { "false" }])?;
    Ok(())
}

/// UseAdapter(s address): den Adapter wechseln; die Wahl speichert der
/// Daemon in mica.conf. Unbekannte Adressen quittiert er mit UnknownAdapter.
pub fn use_adapter(address: &str) -> Result<(), String> {
    if address.is_empty() {
        return Err("UseAdapter: keine Adapter-Adresse angegeben".into());
    }
    call_write(&["UseAdapter", "s", address])?;
    Ok(())
}

/// Gemeinsamer Rumpf für die Geräte-Methoden mit einem o-Argument.
fn device_call(member: &str, path: &str) -> Result<(), String> {
    if !valid_object_path(path) {
        return Err(format!("{member}: ungültiger Geräte-Pfad \"{path}\""));
    }
    call_write(&[member, "o", path])?;
    Ok(())
}

/// Connect(o): ein gekoppeltes Gerät verbinden.
pub fn connect(path: &str) -> Result<(), String> {
    device_call("Connect", path)
}

/// Disconnect(o): ein Gerät trennen.
pub fn disconnect(path: &str) -> Result<(), String> {
    device_call("Disconnect", path)
}

/// Remove(o): ein Gerät entfernen (danach ist erneutes Pairing nötig).
pub fn remove(path: &str) -> Result<(), String> {
    device_call("Remove", path)
}

/// Cancel(o): eine laufende Operation des Geräts abbrechen; funktioniert
/// auch, wenn die Session nicht vorn ist.
pub fn cancel(path: &str) -> Result<(), String> {
    device_call("Cancel", path)
}

/// Rename(o, s): ein Gerät umbenennen. Der Name wird wie der Daemon geprüft
/// (mica_bt_valid_name): höchstens 248 Bytes, keine Steuerzeichen. Den
/// Trimm und das Nicht-Leer-Sein erzwang bei der alten App der Dialog.
pub fn rename(path: &str, name: &str) -> Result<(), String> {
    if !valid_object_path(path) {
        return Err(format!("Rename: ungültiger Geräte-Pfad \"{path}\""));
    }
    if !valid_device_name(name) {
        return Err("Rename: ungültiger Name (höchstens 248 Bytes, keine Steuerzeichen)".into());
    }
    call_write(&["Rename", "os", path, name])?;
    Ok(())
}

/// StartSearch(b discoverable) → Lease-ID (t). Die alte App suchte immer
/// discoverable=true ("Add a device"); die Lease-ID muss der Aufrufer für
/// [`stop_search`] aufheben.
pub fn start_search(discoverable: bool) -> Result<u64, String> {
    let reply = call_write(&["StartSearch", "b", if discoverable { "true" } else { "false" }])?;
    parse_lease_reply(&reply)
}

/// StopSearch(t lease): den eigenen Such-Lease beenden; ein bereits
/// beendeter Lease ist kein Fehler.
pub fn stop_search(lease: u64) -> Result<(), String> {
    call_write(&["StopSearch", "t", &lease.to_string()])?;
    Ok(())
}

/// StopBeingVisible(): "Nicht mehr sichtbar sein" — Discoverable false auf
/// dem Adapter in Benutzung (docs/bluetooth.md §6.6, Regel 3).
pub fn stop_being_visible() -> Result<(), String> {
    call_write(&["StopBeingVisible"])?;
    Ok(())
}

/// Die Erklärung, warum Pairing-Fragen auf diesem Pfad nicht gehen
/// (docs/bluetooth.md §7.3): Der Daemon lässt Questions, PresentQuestions,
/// Answer und Add mit promptsHere=true nur für die installierten
/// Mica-Programme mica-shell und mica-settings zu (geprüft über
/// /proc/PID/exe) und lehnt andere mit org.mica.Bluetooth.Error.NotAllowed
/// ab. mica-settings-gpui gehört nicht dazu.
fn questions_unsupported() -> String {
    "Pairing-Anfragen (Questions/Answer) werden von diesem Programm nicht unterstützt: \
     Der Bluetooth-Dienst lässt sie nur für die Mica-eigenen Programme (mica-shell, \
     mica-settings) zu und würde sie hier mit org.mica.Bluetooth.Error.NotAllowed \
     ablehnen."
    .into()
}

/// Questions() → a(toa{sv}): **immer ein Fehler**, siehe
/// [`questions_unsupported`]. Die offene Pairing-Frage kann von diesem
/// Binary nicht gelesen werden; `DeviceInfo::waiting` bleibt deshalb false.
pub fn questions() -> Result<Vec<QuestionInfo>, String> {
    Err(questions_unsupported())
}

/// Answer(t id, s response, s value): **immer ein Fehler**, siehe
/// [`questions_unsupported`]. Pairing-Fragen darf dieses Binary weder
/// erhalten noch beantworten.
pub fn answer(_id: u64, _response: &str, _value: &str) -> Result<(), String> {
    Err(questions_unsupported())
}

// ------------------------------------------------------------ Prüfung --

/// D-Bus-Objektpfad: "/" oder mit "/" beginnend, Elemente aus
/// [A-Za-z0-9_], keine leeren Elemente, kein abschließendes "/".
fn valid_object_path(path: &str) -> bool {
    if path == "/" {
        return true;
    }
    if !path.starts_with('/') || path.ends_with('/') {
        return false;
    }
    path[1..].split('/').all(|element| {
        !element.is_empty() && element.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    })
}

/// Wie mica_bt_valid_name des Daemons (describe.c): höchstens 248 Bytes,
/// keine Steuerzeichen (C0, DEL, C1). Gültiges UTF-8 ist bei &str gegeben.
fn valid_device_name(name: &str) -> bool {
    name.len() <= 248
        && !name.chars().any(|character| {
            let point = character as u32;
            point < 0x20 || (0x7f..=0x9f).contains(&point)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    // -------------------------------------------------------- Fixtures --
    // Formen, die busctl --json=short (systemd 263) live ausgibt.

    const BOOL_TRUE: &str = r#"{"type":"b","data":true}"#;
    const BOOL_FALSE: &str = r#"{"type":"b","data":false}"#;
    const STRING_EMPTY: &str = r#"{"type":"s","data":""}"#;
    const STRING_SHARED: &str = r#"{"type":"s","data":"shared"}"#;

    // Live aufgenommen: busctl --user --json=short get-property … Adapter
    const ADAPTER_FULL: &str = r#"{"type":"a{sv}","data":{"path":{"type":"o","data":"/org/bluez/hci0"},"address":{"type":"s","data":"C8:7F:54:99:B0:53"},"name":{"type":"s","data":"d4nny143"},"powered":{"type":"b","data":false},"powerState":{"type":"s","data":"off"},"discoverable":{"type":"b","data":false},"discovering":{"type":"b","data":false}}}"#;
    const ADAPTER_EMPTY: &str = r#"{"type":"a{sv}","data":{}}"#;

    // Wie die Live-Ausgabe von Adapters, mit zwei Adaptern.
    const ADAPTERS_TWO: &str = r#"{"type":"aa{sv}","data":[{"path":{"type":"o","data":"/org/bluez/hci0"},"address":{"type":"s","data":"C8:7F:54:99:B0:53"},"name":{"type":"s","data":"d4nny143"},"inUse":{"type":"b","data":true}},{"path":{"type":"o","data":"/org/bluez/hci1"},"address":{"type":"s","data":"11:22:33:44:55:66"},"name":{"type":"s","data":"zweiter"},"inUse":{"type":"b","data":false}}]}"#;
    const ADAPTERS_EMPTY: &str = r#"{"type":"aa{sv}","data":[]}"#;

    // Live aufgenommen: Devices ohne Geräte.
    const DEVICES_EMPTY: &str = r#"{"type":"a{oa{sv}}","data":[{}]}"#;

    // Nach mica_bt_append_device (model.c) gebaut: ein gekoppeltes Headset
    // mit Akku und rssi, ein Suchgerät mitten in der Kopplung mit Fehler
    // der letzten Operation und einem unbekannten Zusatzschlüssel.
    const DEVICES_TWO: &str = r#"{"type":"a{oa{sv}}","data":[{"/org/bluez/hci0/dev_11_22_33_44_55_66":{"address":{"type":"s","data":"11:22:33:44:55:66"},"name":{"type":"s","data":"Headset"},"icon":{"type":"s","data":"audio-headset"},"type":{"type":"s","data":"headset"},"paired":{"type":"b","data":true},"trusted":{"type":"b","data":true},"connected":{"type":"b","data":true},"blocked":{"type":"b","data":false},"battery":{"type":"y","data":80},"rssi":{"type":"n","data":-45}},"/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF":{"address":{"type":"s","data":"AA:BB:CC:DD:EE:FF"},"name":{"type":"s","data":"Maus"},"icon":{"type":"s","data":"input-mouse"},"type":{"type":"s","data":"mouse"},"paired":{"type":"b","data":false},"trusted":{"type":"b","data":false},"connected":{"type":"b","data":false},"blocked":{"type":"b","data":false},"rssi":{"type":"n","data":-70},"operation":{"type":"s","data":"pairing"},"error":{"type":"s","data":"Failed"},"message":{"type":"s","data":"Das Gerät antwortet nicht.","futureKey":{"type":"s","data":"wird ignoriert"}}}}]}"#;

    const LEASE: &str = r#"{"type":"t","data":[123456789]}"#;

    fn state_with(devices: Vec<DeviceInfo>) -> BluetoothState {
        BluetoothState {
            available: true,
            adapter: Some(AdapterInfo {
                path: "/org/bluez/hci0".into(),
                address: "C8:7F:54:99:B0:53".into(),
                name: "d4nny143".into(),
                powered: true,
                power_state: "on".into(),
                discoverable: false,
                discovering: false,
            }),
            devices,
            ..Default::default()
        }
    }

    fn device(path: &str, name: &str, paired: bool, connected: bool, rssi: i64) -> DeviceInfo {
        DeviceInfo {
            path: path.into(),
            name: name.into(),
            paired,
            connected,
            rssi,
            ..Default::default()
        }
    }

    // --------------------------------------------------------- Parser --

    #[test]
    fn bool_property() {
        assert_eq!(parse_bool_property(BOOL_TRUE, "Available").unwrap(), true);
        assert_eq!(parse_bool_property(BOOL_FALSE, "Available").unwrap(), false);
        assert!(parse_bool_property(STRING_EMPTY, "Available").is_err());
        assert!(parse_bool_property(r#"{"type":"b","data":"yes"}"#, "Available").is_err());
        assert!(parse_bool_property("kein json", "Available").is_err());
    }

    #[test]
    fn string_property() {
        assert_eq!(parse_string_property(STRING_EMPTY, "Search").unwrap(), "");
        assert_eq!(parse_string_property(STRING_SHARED, "Search").unwrap(), "shared");
        assert!(parse_string_property(BOOL_TRUE, "Search").is_err());
    }

    #[test]
    fn adapter_property_full() {
        let adapter = parse_adapter_property(ADAPTER_FULL, "Adapter").unwrap().unwrap();
        assert_eq!(adapter.path, "/org/bluez/hci0");
        assert_eq!(adapter.address, "C8:7F:54:99:B0:53");
        assert_eq!(adapter.name, "d4nny143");
        assert!(!adapter.powered);
        assert_eq!(adapter.power_state, "off");
        assert!(!adapter.discoverable);
        assert!(!adapter.discovering);
    }

    #[test]
    fn adapter_property_empty_means_none() {
        assert_eq!(parse_adapter_property(ADAPTER_EMPTY, "Adapter").unwrap(), None);
    }

    #[test]
    fn adapters_property() {
        let adapters = parse_adapters_property(ADAPTERS_TWO, "Adapters").unwrap();
        assert_eq!(adapters.len(), 2);
        assert_eq!(adapters[0].path, "/org/bluez/hci0");
        assert!(adapters[0].in_use);
        assert_eq!(adapters[1].name, "zweiter");
        assert!(!adapters[1].in_use);
        assert!(parse_adapters_property(ADAPTERS_EMPTY, "Adapters").unwrap().is_empty());
        assert!(parse_adapters_property(ADAPTER_FULL, "Adapters").is_err());
    }

    #[test]
    fn devices_empty() {
        assert!(parse_devices_reply(DEVICES_EMPTY, "Devices").unwrap().is_empty());
    }

    #[test]
    fn devices_fields_and_defaults() {
        let devices = parse_devices_reply(DEVICES_TWO, "Devices").unwrap();
        assert_eq!(devices.len(), 2);
        // Nach Pfad sortiert wie die QMap des QML-Clients.
        assert_eq!(devices[0].path, "/org/bluez/hci0/dev_11_22_33_44_55_66");
        let headset = &devices[0];
        assert_eq!(headset.address, "11:22:33:44:55:66");
        assert_eq!(headset.name, "Headset");
        assert_eq!(headset.icon, "audio-headset");
        assert_eq!(headset.device_type, "headset");
        assert!(headset.paired && headset.trusted && headset.connected);
        assert!(!headset.blocked);
        assert_eq!(headset.battery, 80);
        assert_eq!(headset.rssi, -45);
        assert_eq!(headset.operation, "");
        assert_eq!(headset.error, "");
        assert_eq!(headset.message, "");
        assert!(!headset.waiting);

        let mouse = &devices[1];
        assert!(!mouse.paired);
        // Fehlende battery → -1, fehlende Werte → ""/0 (QML-Konvention).
        assert_eq!(mouse.battery, -1);
        assert_eq!(mouse.rssi, -70);
        assert_eq!(mouse.operation, "pairing");
        assert_eq!(mouse.error, "Failed");
        assert_eq!(mouse.message, "Das Gerät antwortet nicht.");
    }

    #[test]
    fn devices_malformed() {
        assert!(parse_devices_reply("kein json", "Devices").is_err());
        assert!(parse_devices_reply(BOOL_TRUE, "Devices").is_err());
        // data ohne Rückgabewert.
        assert!(parse_devices_reply(r#"{"type":"a{oa{sv}}","data":[]}"#, "Devices").is_err());
        // data[0] kein Wörterbuch.
        assert!(parse_devices_reply(r#"{"type":"a{oa{sv}}","data":[[]]}"#, "Devices").is_err());
    }

    #[test]
    fn lease_reply() {
        assert_eq!(parse_lease_reply(LEASE).unwrap(), 123456789);
        assert!(parse_lease_reply(r#"{"type":"t","data":[]}"#).is_err());
        assert!(parse_lease_reply(BOOL_TRUE).is_err());
    }

    #[test]
    fn search_mode_roundtrip() {
        for (text, mode) in [
            ("", SearchMode::None),
            ("visible", SearchMode::Visible),
            ("shared", SearchMode::Shared),
            ("plain", SearchMode::Plain),
        ] {
            let parsed: SearchMode = text.parse().unwrap();
            assert_eq!(parsed, mode);
            assert_eq!(parsed.as_str(), text);
        }
        let unknown: SearchMode = "zukunft".parse().unwrap();
        assert_eq!(unknown, SearchMode::Unknown("zukunft".into()));
        assert_eq!(unknown.as_str(), "zukunft");
    }

    // ------------------------------------------------- Sortierung/Format --

    #[test]
    fn paired_connected_first_then_name() {
        let state = state_with(vec![
            device("/a", "Zoo", true, false, 0),
            device("/b", "Alpha", true, false, 0),
            device("/c", "Beta", true, true, 0),
            device("/d", "NichtGekoppelt", false, false, -50),
        ]);
        let paired = state.paired();
        let names: Vec<&str> = paired.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["Beta", "Alpha", "Zoo"]);
    }

    #[test]
    fn found_nearest_first_silent_last() {
        let state = state_with(vec![
            device("/a", "OhneSignal", false, false, 0),
            device("/b", "Schwach", false, false, -80),
            device("/c", "Stark", false, false, -40),
            device("/d", "Gekoppelt", true, true, -30),
        ]);
        let found = state.found();
        let names: Vec<&str> = found.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["Stark", "Schwach", "OhneSignal"]);
    }

    #[test]
    fn device_state_texts() {
        let mut d = device("/a", "Headset", true, true, 0);
        assert_eq!(d.state_text(), "Verbunden");
        d.connected = false;
        assert_eq!(d.state_text(), "Gekoppelt");
        d.paired = false;
        assert_eq!(d.state_text(), "");
        d.operation = "pairing".into();
        assert_eq!(d.state_text(), "Kopplung ...");
        d.operation = "trusting".into();
        assert_eq!(d.state_text(), "Kopplung ...");
        d.operation = "connecting".into();
        assert_eq!(d.state_text(), "Verbindung wird hergestellt…");
        d.operation = "disconnecting".into();
        assert_eq!(d.state_text(), "Wird getrennt");
        d.operation = "removing".into();
        assert_eq!(d.state_text(), "Wird entfernt...");
        d.operation = "renaming".into();
        assert_eq!(d.state_text(), "Umbenennung...");
        d.operation = String::new();
        d.message = "Das Gerät antwortet nicht.".into();
        assert_eq!(d.state_text(), "Das Gerät antwortet nicht.");
        d.waiting = true;
        assert_eq!(d.state_text(), "Warten Sie ...");
    }

    #[test]
    fn device_description_with_battery() {
        let mut d = device("/a", "Headset", true, true, 0);
        assert_eq!(d.description_text(), "Verbunden");
        d.battery = 80;
        assert_eq!(d.description_text(), "Verbunden · Akku 80 %");
        d.paired = false;
        d.connected = false;
        assert_eq!(d.description_text(), "Akku 80 %");
        d.battery = -1;
        assert_eq!(d.description_text(), "");
    }

    #[test]
    fn device_icon_and_cancellable() {
        let mut d = device("/a", "Headset", true, true, 0);
        d.icon = "audio-headset".into();
        assert_eq!(d.icon_name(), "audio-headset");
        d.icon = "bluetooth".into();
        assert_eq!(d.icon_name(), "preferences-system-bluetooth");
        d.icon = String::new();
        assert_eq!(d.icon_name(), "preferences-system-bluetooth");

        assert!(!d.cancellable() && !d.busy());
        for operation in ["pairing", "trusting", "connecting"] {
            d.operation = operation.into();
            assert!(d.cancellable() && d.busy());
        }
        for operation in ["disconnecting", "removing", "renaming"] {
            d.operation = operation.into();
            assert!(!d.cancellable() && d.busy());
        }
    }

    #[test]
    fn power_description_and_helpers() {
        let mut state = state_with(vec![]);
        assert!(state.powered());
        assert_eq!(state.power_description(), "Ein");
        state.adapter.as_mut().unwrap().discoverable = true;
        assert_eq!(state.power_description(), "Sichtbar als „d4nny143“");
        state.adapter.as_mut().unwrap().powered = false;
        assert!(!state.powered());
        assert_eq!(state.power_description(), "Aus");
        state.available = false;
        assert!(!state.powered());

        let ohne_adapter = BluetoothState::default();
        assert!(!ohne_adapter.powered());
        assert_eq!(ohne_adapter.adapter_name(), "");
        assert!(!ohne_adapter.adapter_discoverable());
        assert_eq!(ohne_adapter.power_description(), "Aus");
    }

    #[test]
    fn search_helpers() {
        let mut state = BluetoothState::default();
        assert!(!state.search_active() && !state.search_shared());
        state.search = SearchMode::Shared;
        assert!(state.search_active() && state.search_shared());
        state.search = SearchMode::Visible;
        assert!(state.search_active() && !state.search_shared());
    }

    #[test]
    fn pairing_path_findet_kopplung() {
        let mut state = state_with(vec![
            device("/a", "Eins", true, true, 0),
            device("/b", "Zwei", false, false, -60),
        ]);
        assert_eq!(state.pairing_path(), None);
        state.devices[1].operation = "trusting".into();
        assert_eq!(state.pairing_path(), Some("/b"));
    }

    // -------------------------------------------------------- Prüfung --

    #[test]
    fn object_path_validation() {
        assert!(valid_object_path("/"));
        assert!(valid_object_path("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF"));
        assert!(!valid_object_path(""));
        assert!(!valid_object_path("org/bluez"));
        assert!(!valid_object_path("/org/bluez/"));
        assert!(!valid_object_path("/org//bluez"));
        assert!(!valid_object_path("/org/bluez/hci-0"));
        assert!(!valid_object_path("/org/bluez/hci 0"));
    }

    #[test]
    fn device_name_validation() {
        assert!(valid_device_name("Headset"));
        assert!(valid_device_name(""));
        assert!(valid_device_name(&"a".repeat(248)));
        assert!(!valid_device_name(&"a".repeat(249)));
        assert!(!valid_device_name("Zeile\nUmbruch"));
        assert!(!valid_device_name("Del\u{7f}"));
        assert!(!valid_device_name("C1\u{85}"));
        assert!(valid_device_name("Müller’s Kopfhörer"));
    }

    // --------------------------------------------------- Nicht unterstützt --

    #[test]
    fn questions_and_answer_are_explicitly_unsupported() {
        // Darf niemals busctl aufrufen: beide liefern sofort einen Fehler.
        let error = questions().unwrap_err();
        assert!(error.contains("nicht unterstützt"));
        assert!(error.contains("NotAllowed"));
        let error = answer(1, "accept", "").unwrap_err();
        assert!(error.contains("nicht unterstützt"));
    }
}
