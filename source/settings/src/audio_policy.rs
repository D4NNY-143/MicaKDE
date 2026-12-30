//! Reine, seiteneffektfreie Hotplug-Diffs und Audio-Policy-Empfehlungen.
//!
//! Dieses Modul führt absichtlich **keine** Änderungen aus. Eine Empfehlung
//! ist nur ein Plan auf Basis eines Snapshots: Vor einem optionalen Apply muss
//! die Parent-Integration neu lesen, stabile Namen erneut auflösen, den Nutzer
//! bestätigen und danach den Ist-Zustand zurücklesen. Exponiert bedeutet nicht
//! automatisch stabil oder hochwertig.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    AudioState, Availability, CapabilitySource, DeviceInfo, Direction, EndpointCapability,
    EndpointInfo, ProfileInfo, STANDARD_RATES, format_bits,
};

// ---------------------------------------------------------------------------
// Stabile Snapshot-Identität und Diff
// ---------------------------------------------------------------------------

/// Stabile Geräteidentität: device.name zuerst, object.serial nur als
/// Fallback. Die PipeWire-Laufzeit-ID `DeviceInfo::id` wird niemals benutzt.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeviceKey {
    Name(String),
    Serial(u64),
}

/// Stabile Endpunktidentität einschließlich Richtung. node.name ist über
/// Neustarts hinweg die primäre Identität; object.serial ist der Fallback.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EndpointKey {
    Name(Direction, String),
    Serial(Direction, u64),
}

impl DeviceInfo {
    pub fn stable_key(&self) -> Option<DeviceKey> {
        if !self.name.is_empty() {
            Some(DeviceKey::Name(self.name.clone()))
        } else if self.serial != 0 {
            Some(DeviceKey::Serial(self.serial))
        } else {
            None
        }
    }
}

impl EndpointInfo {
    pub fn stable_key(&self) -> Option<EndpointKey> {
        if !self.name.is_empty() {
            Some(EndpointKey::Name(self.direction, self.name.clone()))
        } else if self.serial != 0 {
            Some(EndpointKey::Serial(self.direction, self.serial))
        } else {
            None
        }
    }
}

/// Ein inhaltlich geändertes Objekt. `key` ist die stabile Identität nach dem
/// Snapshot; bei einer über die Seriennummer erkannten Umbenennung stehen alter
/// und neuer Name in `before`/`after`.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotChange<T, K> {
    pub key: K,
    pub before: T,
    pub after: T,
}

pub type DeviceChange = SnapshotChange<DeviceInfo, DeviceKey>;
pub type EndpointChange = SnapshotChange<EndpointInfo, EndpointKey>;

/// Reine Differenz zweier vollständiger, verfügbarer Snapshots.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioSnapshotDiff {
    pub added_devices: Vec<DeviceInfo>,
    pub removed_devices: Vec<DeviceInfo>,
    pub changed_devices: Vec<DeviceChange>,
    pub added_endpoints: Vec<EndpointInfo>,
    pub removed_endpoints: Vec<EndpointInfo>,
    pub changed_endpoints: Vec<EndpointChange>,
    /// Doppelte oder fehlende stabile Identitäten werden nicht anhand von
    /// Laufzeit-IDs geraten, sondern hier ehrlich gemeldet.
    pub warnings: Vec<String>,
}

impl AudioSnapshotDiff {
    pub fn is_empty(&self) -> bool {
        self.added_devices.is_empty()
            && self.removed_devices.is_empty()
            && self.changed_devices.is_empty()
            && self.added_endpoints.is_empty()
            && self.removed_endpoints.is_empty()
            && self.changed_endpoints.is_empty()
    }

    /// Nur Hotplug, keine reine Einstellungs-/Lautstärkeänderung.
    pub fn has_hotplug_changes(&self) -> bool {
        !self.added_devices.is_empty()
            || !self.removed_devices.is_empty()
            || !self.added_endpoints.is_empty()
            || !self.removed_endpoints.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotDiffError {
    BeforeUnavailable,
    AfterUnavailable,
}

impl SnapshotDiffError {
    pub fn message(self) -> &'static str {
        match self {
            Self::BeforeUnavailable => {
                "der vorherige Audio-Snapshot ist nicht verfügbar; kein Diff möglich"
            }
            Self::AfterUnavailable => {
                "der neue Audio-Snapshot ist nicht verfügbar; kein Remove-Diff aus einem Ladefehler ableiten"
            }
        }
    }
}

struct ItemDiff<T, K> {
    added: Vec<(K, T)>,
    removed: Vec<(K, T)>,
    changed: Vec<SnapshotChange<T, K>>,
    warnings: Vec<String>,
}

impl<T, K> Default for ItemDiff<T, K> {
    fn default() -> Self {
        Self {
            added: Vec::new(),
            removed: Vec::new(),
            changed: Vec::new(),
            warnings: Vec::new(),
        }
    }
}

fn grouped_by_key<'a, T, K, F>(
    items: &'a [T],
    key_of: &F,
    kind: &str,
    warnings: &mut Vec<String>,
) -> (BTreeMap<K, &'a T>, BTreeSet<K>)
where
    K: Ord + Clone,
    F: Fn(&T) -> Option<K>,
{
    let mut grouped: BTreeMap<K, Vec<&T>> = BTreeMap::new();
    for item in items {
        if let Some(key) = key_of(item) {
            grouped.entry(key).or_default().push(item);
        } else {
            warnings.push(format!(
                "{kind} ohne stabilen Namen und ohne Seriennummer übersprungen"
            ));
        }
    }
    let mut unique = BTreeMap::new();
    let mut duplicates = BTreeSet::new();
    for (key, values) in grouped {
        if values.len() == 1 {
            unique.insert(key, values[0]);
        } else {
            warnings.push(format!(
                "{kind}: doppelte stabile Identität; kein ID-basierter Match versucht"
            ));
            duplicates.insert(key);
        }
    }
    (unique, duplicates)
}

/// Generischer Diff mit primärem stabilem Schlüssel und optionalem
/// Seriennummern-Sekundärschlüssel. Letzterer erkennt auch Umbenennungen oder
/// ein fehlendes name-Feld, ohne jemals auf rohe Objekt-IDs zurückzufallen.
fn diff_items<T, K, KF, SF, EF>(
    before: &[T],
    after: &[T],
    key_of: KF,
    secondary_of: SF,
    content_eq: EF,
    kind: &str,
) -> ItemDiff<T, K>
where
    T: Clone,
    K: Ord + Clone,
    KF: Fn(&T) -> Option<K>,
    SF: Fn(&T) -> Option<String>,
    EF: Fn(&T, &T) -> bool,
{
    let mut result = ItemDiff::default();
    let (before_map, before_duplicates) =
        grouped_by_key(before, &key_of, kind, &mut result.warnings);
    let (after_map, after_duplicates) =
        grouped_by_key(after, &key_of, kind, &mut result.warnings);
    let blocked: BTreeSet<K> = before_duplicates
        .union(&after_duplicates)
        .cloned()
        .collect();
    let mut matched_before = BTreeSet::new();
    let mut matched_after = BTreeSet::new();

    for (key, old) in &before_map {
        if let Some(new) = after_map.get(key) {
            matched_before.insert(key.clone());
            matched_after.insert(key.clone());
            if !content_eq(old, new) {
                result.changed.push(SnapshotChange {
                    key: key.clone(),
                    before: (*old).clone(),
                    after: (*new).clone(),
                });
            }
        }
    }

    // Sekundärmatch nur für bisher nicht zugeordnete, eindeutige Objekte.
    let mut old_secondary: BTreeMap<String, Vec<K>> = BTreeMap::new();
    let mut new_secondary: BTreeMap<String, Vec<K>> = BTreeMap::new();
    for (key, item) in &before_map {
        if !matched_before.contains(key) && !blocked.contains(key) {
            if let Some(secondary) = secondary_of(item) {
                old_secondary.entry(secondary).or_default().push(key.clone());
            }
        }
    }
    for (key, item) in &after_map {
        if !matched_after.contains(key) && !blocked.contains(key) {
            if let Some(secondary) = secondary_of(item) {
                new_secondary.entry(secondary).or_default().push(key.clone());
            }
        }
    }
    for (secondary, old_keys) in &old_secondary {
        let Some(new_keys) = new_secondary.get(secondary) else {
            continue;
        };
        if old_keys.len() != 1 || new_keys.len() != 1 {
            result.warnings.push(format!(
                "{kind}: mehrdeutige Seriennummer beim Sekundärmatch; übersprungen"
            ));
            continue;
        }
        let old_key = &old_keys[0];
        let new_key = &new_keys[0];
        let old = before_map[old_key];
        let new = after_map[new_key];
        matched_before.insert(old_key.clone());
        matched_after.insert(new_key.clone());
        if !content_eq(old, new) {
            result.changed.push(SnapshotChange {
                key: new_key.clone(),
                before: old.clone(),
                after: new.clone(),
            });
        }
    }

    for item in before {
        let Some(key) = key_of(item) else {
            continue;
        };
        if blocked.contains(&key) || matched_before.contains(&key) {
            continue;
        }
        result.removed.push((key, item.clone()));
    }
    for item in after {
        let Some(key) = key_of(item) else {
            continue;
        };
        if blocked.contains(&key) || matched_after.contains(&key) {
            continue;
        }
        result.added.push((key, item.clone()));
    }

    result.added.sort_by(|a, b| a.0.cmp(&b.0));
    result.removed.sort_by(|a, b| a.0.cmp(&b.0));
    result.changed.sort_by(|a, b| a.key.cmp(&b.key));
    result.warnings.sort();
    result.warnings.dedup();
    result
}

fn device_content_eq(old: &DeviceInfo, new: &DeviceInfo) -> bool {
    let mut old = old.clone();
    let mut new = new.clone();
    old.id = 0;
    new.id = 0;
    old == new
}

fn endpoint_content_eq(old: &EndpointInfo, new: &EndpointInfo) -> bool {
    let mut old = old.clone();
    let mut new = new.clone();
    // device_id ist eine Laufzeit-Referenz. Die stabile Zuordnung device_name
    // bleibt selbstverständlich Teil des Vergleichs.
    old.id = 0;
    new.id = 0;
    old.device_id = 0;
    new.device_id = 0;
    old == new
}

/// Diff zwei frische `load_state()`-Ergebnisse. Ein fehlgeschlagener neuer
/// Ladevorgang ist ausdrücklich ein Fehler und niemals ein Massen-Remove.
pub fn diff_audio_snapshots(
    before: &AudioState,
    after: &AudioState,
) -> Result<AudioSnapshotDiff, SnapshotDiffError> {
    if !before.available {
        return Err(SnapshotDiffError::BeforeUnavailable);
    }
    if !after.available {
        return Err(SnapshotDiffError::AfterUnavailable);
    }

    let devices = diff_items(
        &before.devices,
        &after.devices,
        DeviceInfo::stable_key,
        |device| (device.serial != 0).then(|| format!("serial:{}", device.serial)),
        device_content_eq,
        "Gerät",
    );
    let endpoints = diff_items(
        &before.endpoints,
        &after.endpoints,
        EndpointInfo::stable_key,
        |endpoint| {
            (endpoint.serial != 0).then(|| {
                format!("{}:serial:{}", endpoint.direction.kind(), endpoint.serial)
            })
        },
        endpoint_content_eq,
        "Endpunkt",
    );
    let mut warnings = devices.warnings;
    warnings.extend(endpoints.warnings);
    warnings.sort();
    warnings.dedup();
    Ok(AudioSnapshotDiff {
        added_devices: devices.added.into_iter().map(|(_, item)| item).collect(),
        removed_devices: devices.removed.into_iter().map(|(_, item)| item).collect(),
        changed_devices: devices.changed,
        added_endpoints: endpoints.added.into_iter().map(|(_, item)| item).collect(),
        removed_endpoints: endpoints.removed.into_iter().map(|(_, item)| item).collect(),
        changed_endpoints: endpoints.changed,
        warnings,
    })
}

// ---------------------------------------------------------------------------
// Policy-Modelle: Anfrage und Empfehlung sind strikt vom Apply getrennt
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChannelLayout {
    #[default]
    Other,
    Mono,
    Stereo,
    Surround51,
    Surround71,
}

impl ChannelLayout {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Other => "other/unknown",
            Self::Mono => "mono",
            Self::Stereo => "stereo",
            Self::Surround51 => "5.1",
            Self::Surround71 => "7.1",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayoutPreference {
    /// Aktuelles Layout behalten; nur Rate/Format kann angefragt werden.
    #[default]
    KeepCurrent,
    BestExposed,
    Mono,
    Stereo,
    Surround51,
    Surround71,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RatePreference {
    #[default]
    KeepCurrent,
    /// 48000 Hz, falls exponiert; sonst höchste exponierte Standardrate <= 48k.
    /// Niemals allein wegen einer Range eine höhere Rate als stabil behaupten.
    Conservative,
    /// Höchste tatsächlich exponierte Standardrate; weiterhin read-back-pflichtig.
    BestExposed,
    Exact(u32),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FormatPreference {
    #[default]
    KeepCurrent,
    /// Aktuell exponiertes Format behalten, sonst S16LE bzw. lowest exposed bits.
    Conservative,
    /// Höchste exponierte Bittiefe, ausdrücklich ohne Qualitäts-/Stabilitätsclaim.
    BestExposed,
    Exact(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PolicyRequest {
    pub output_layout: LayoutPreference,
    pub input_layout: LayoutPreference,
    pub rate: RatePreference,
    pub format: FormatPreference,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RequestStatus {
    #[default]
    NotRequested,
    /// In einem EnumFormat-Eintrag exponiert.
    Exposed,
    /// In diesem WirePlumber-Snapshot nicht exponiert; keine Hardware-Aussage.
    NotExposed,
    /// Nur beobachtet oder wegen fehlender optionaler Felder unbekannt.
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileRecommendation {
    pub current: Option<String>,
    /// Stabiler Profilname. Ein Apply muss diesen Namen im frischen Snapshot
    /// erneut zum dann gültigen Index auflösen.
    pub recommended: Option<String>,
    pub change_recommended: bool,
    pub reasons: Vec<String>,
    pub fallbacks: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EndpointPolicyRecommendation {
    /// Stabiler node.name; keine Objekt-ID und keine Default-Routenänderung.
    pub endpoint_name: Option<String>,
    pub layout: Option<ChannelLayout>,
    pub positions: Vec<String>,
    pub sample_rate: Option<u32>,
    pub format: Option<String>,
    pub capability_source: Option<CapabilitySource>,
    pub layout_status: RequestStatus,
    pub rate_status: RequestStatus,
    pub format_status: RequestStatus,
    pub change_recommended: bool,
    pub reasons: Vec<String>,
    pub fallbacks: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DevicePolicyRecommendation {
    pub device_name: String,
    pub output_profile: ProfileRecommendation,
    pub input_profile: ProfileRecommendation,
    pub output: EndpointPolicyRecommendation,
    pub input: EndpointPolicyRecommendation,
    pub reasons: Vec<String>,
    pub fallbacks: Vec<String>,
    pub warnings: Vec<String>,
}

impl DevicePolicyRecommendation {
    pub fn has_changes(&self) -> bool {
        self.output_profile.change_recommended
            || self.input_profile.change_recommended
            || self.output.change_recommended
            || self.input.change_recommended
    }

    /// Es gibt bewusst keine automatische Apply-Schaltfläche in dieser API.
    pub fn requires_user_confirmation(&self) -> bool {
        self.has_changes()
    }

    pub fn requires_readback(&self) -> bool {
        self.has_changes()
    }

    pub fn has_not_exposed_requests(&self) -> bool {
        [
            self.output.layout_status,
            self.output.rate_status,
            self.output.format_status,
            self.input.layout_status,
            self.input.rate_status,
            self.input.format_status,
        ]
        .contains(&RequestStatus::NotExposed)
    }
}

// ---------------------------------------------------------------------------
// Layout-/Profilerkennung: generische Standardnamen, keine Vendor-Regeln
// ---------------------------------------------------------------------------

fn contains_position(positions: &[String], expected: &str) -> bool {
    positions.iter().any(|position| position == expected)
}

/// Erkennt nur tatsächlich durch Kanalzahl/Positionen belegte Standardlayouts.
/// Zwei AUX-Kanäle werden beispielsweise nicht erfunden als Stereo umgedeutet.
pub fn classify_channel_layout(positions: &[String], channels: u32) -> Option<ChannelLayout> {
    let channels = if channels == 0 {
        positions.len() as u32
    } else {
        channels
    };
    if channels == 0 && positions.is_empty() {
        return None;
    }
    if channels == 1 && positions.len() <= 1 {
        return Some(ChannelLayout::Mono);
    }
    if channels == 2
        && positions.len() == 2
        && contains_position(positions, "FL")
        && contains_position(positions, "FR")
    {
        return Some(ChannelLayout::Stereo);
    }
    if channels == 6
        && positions.len() == 6
        && ["FL", "FR", "FC", "LFE"]
            .iter()
            .all(|position| contains_position(positions, position))
        && (contains_position(positions, "RL") || contains_position(positions, "SL"))
        && (contains_position(positions, "RR") || contains_position(positions, "SR"))
    {
        return Some(ChannelLayout::Surround51);
    }
    if channels == 8
        && positions.len() == 8
        && ["FL", "FR", "FC", "LFE", "RL", "RR", "SL", "SR"]
            .iter()
            .all(|position| contains_position(positions, position))
    {
        return Some(ChannelLayout::Surround71);
    }
    Some(ChannelLayout::Other)
}

fn layout_from_profile_token(token: &str) -> Option<ChannelLayout> {
    let normalized: String = token
        .to_lowercase()
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect();
    if normalized.contains("surround71") || normalized.contains("surround7dot1") {
        Some(ChannelLayout::Surround71)
    } else if normalized.contains("surround51") || normalized.contains("surround5dot1") {
        Some(ChannelLayout::Surround51)
    } else if normalized.contains("stereo") {
        Some(ChannelLayout::Stereo)
    } else if normalized.contains("mono") {
        Some(ChannelLayout::Mono)
    } else if normalized.contains("surround") {
        Some(ChannelLayout::Other)
    } else {
        None
    }
}

#[derive(Default)]
struct ProfileLayouts {
    output: Option<ChannelLayout>,
    input: Option<ChannelLayout>,
}

fn profile_layouts(name: &str) -> ProfileLayouts {
    let mut layouts = ProfileLayouts::default();
    for part in name.split('+') {
        let Some((direction, token)) = part.split_once(':') else {
            continue;
        };
        let layout = layout_from_profile_token(token);
        match direction {
            "output" => layouts.output = layout,
            "input" => layouts.input = layout,
            _ => {}
        }
    }
    layouts
}

fn profile_layout(profile: &ProfileInfo, direction: Direction) -> Option<ChannelLayout> {
    let layouts = profile_layouts(&profile.name);
    match direction {
        Direction::Output => layouts.output,
        Direction::Input => layouts.input,
    }
}

/// Output bevorzugt bei BestExposed mehr exponierte Standardkanäle; Input
/// bevorzugt Mono aus Kompatibilitätsgründen. Das ist eine Policy, kein
/// Hardware-Qualitätsurteil.
fn layout_rank(direction: Direction, layout: ChannelLayout) -> u8 {
    match (direction, layout) {
        (_, ChannelLayout::Other) => 0,
        (Direction::Output, ChannelLayout::Mono) => 1,
        (Direction::Output, ChannelLayout::Stereo) => 2,
        (Direction::Output, ChannelLayout::Surround51) => 3,
        (Direction::Output, ChannelLayout::Surround71) => 4,
        (Direction::Input, ChannelLayout::Surround71) => 1,
        (Direction::Input, ChannelLayout::Surround51) => 2,
        (Direction::Input, ChannelLayout::Stereo) => 3,
        (Direction::Input, ChannelLayout::Mono) => 4,
    }
}

fn exact_layout(preference: LayoutPreference) -> Option<ChannelLayout> {
    match preference {
        LayoutPreference::Mono => Some(ChannelLayout::Mono),
        LayoutPreference::Stereo => Some(ChannelLayout::Stereo),
        LayoutPreference::Surround51 => Some(ChannelLayout::Surround51),
        LayoutPreference::Surround71 => Some(ChannelLayout::Surround71),
        LayoutPreference::KeepCurrent | LayoutPreference::BestExposed => None,
    }
}

fn not_exposed_wording(direction: Direction, requested: &str) -> String {
    format!(
        "{} {} ist in diesem WirePlumber-Snapshot nicht exponiert; das ist keine Aussage über headset-interne/virtuelle Modi. Alternatives Profil/Route neu einlesen; kein Apply erzwingen.",
        direction.kind(),
        requested
    )
}

fn recommend_profile(
    device: &DeviceInfo,
    direction: Direction,
    preference: LayoutPreference,
) -> ProfileRecommendation {
    let current = device.current_profile_name().map(str::to_owned);
    let mut result = ProfileRecommendation {
        current: current.clone(),
        recommended: current.clone(),
        ..ProfileRecommendation::default()
    };
    if preference == LayoutPreference::KeepCurrent {
        result.reasons.push(format!(
            "{} Profil bleibt aus konservativer Policy unverändert",
            direction.kind()
        ));
        return result;
    }

    let current_profile = device
        .profiles
        .iter()
        .find(|profile| Some(profile.name.as_str()) == current.as_deref());
    let current_layout = current_profile.and_then(|profile| profile_layout(profile, direction));
    let requested = exact_layout(preference);
    if let (Some(requested), Some(current_layout)) = (requested, current_layout) {
        if requested == current_layout {
            result.reasons.push(format!(
                "aktuelles Profil exponiert bereits das angefragte {} Layout",
                requested.as_str()
            ));
            return result;
        }
    }

    let mut candidates: Vec<(&ProfileInfo, ChannelLayout)> = device
        .profiles
        .iter()
        .filter(|profile| {
            profile.name != "off"
                && !profile.name.is_empty()
                && profile.availability != Availability::No
        })
        .filter_map(|profile| {
            profile_layout(profile, direction).map(|layout| (profile, layout))
        })
        .filter(|(_, layout)| requested.map(|wanted| wanted == *layout).unwrap_or(true))
        .collect();
    candidates.sort_by(|(old_profile, old_layout), (new_profile, new_layout)| {
        layout_rank(direction, *new_layout)
            .cmp(&layout_rank(direction, *old_layout))
            .then_with(|| new_profile.priority.cmp(&old_profile.priority))
            .then_with(|| old_profile.name.cmp(&new_profile.name))
    });

    if preference == LayoutPreference::BestExposed
        && current.is_some()
        && !device.off
        && current_layout.is_none()
    {
        result.fallbacks.push(format!(
            "aktuelles {} Profil hat kein explizit erkanntes Layout; eine strikt bessere Alternative ist nicht beweisbar und bleibt unverändert",
            direction.kind()
        ));
        return result;
    }

    let minimum_rank = if preference == LayoutPreference::BestExposed {
        current_layout
            .map(|layout| layout_rank(direction, layout) + 1)
            .unwrap_or(1)
    } else {
        1
    };
    let candidate = candidates.iter().find(|(profile, layout)| {
        profile.availability == Availability::Yes
            && layout_rank(direction, *layout) >= minimum_rank
            && *layout != ChannelLayout::Other
    });

    if let Some((profile, layout)) = candidate {
        result.recommended = Some(profile.name.clone());
        result.change_recommended = current.as_deref() != Some(profile.name.as_str());
        if result.change_recommended {
            result.reasons.push(format!(
                "Profil \"{}\" exponiert explizit {} {} mit availability=yes; Priorität nur als Tie-Break, Apply nur nach Bestätigung und read-back",
                profile.name,
                layout.as_str(),
                direction.kind()
            ));
        }
    } else {
        if let Some(requested) = requested {
            result.fallbacks.push(not_exposed_wording(direction, requested.as_str()));
        } else {
            result.fallbacks.push(format!(
                "keine strikt bessere, mit availability=yes exponierte {} Alternative; aktuelles Profil bleibt erhalten",
                direction.kind()
            ));
        }
        if candidates
            .iter()
            .any(|(profile, _)| profile.availability == Availability::Unknown)
        {
            result.warnings.push(
                "Mindestens ein Kandidat meldet availability=unknown; das reicht nicht für einen Profilwechsel".into(),
            );
        }
    }
    result
}

// ---------------------------------------------------------------------------
// Endpunkt-Kandidaten: immer eine ganze exponierte Kombinationszeile
// ---------------------------------------------------------------------------

fn observed_capability(endpoint: &EndpointInfo) -> Option<EndpointCapability> {
    let rate = if endpoint.rate > 0 {
        endpoint.rate
    } else {
        endpoint.fixed_rate
    };
    let format = if !endpoint.format.is_empty() {
        endpoint.format.clone()
    } else {
        endpoint.fixed_format.clone()
    };
    if endpoint.positions.is_empty() && rate == 0 && format.is_empty() {
        return None;
    }
    Some(EndpointCapability {
        positions: endpoint.positions.clone(),
        channels: endpoint.positions.len() as u32,
        rates: (rate > 0).then_some(rate).into_iter().collect(),
        formats: (!format.is_empty()).then_some(format).into_iter().collect(),
        source: CapabilitySource::Observed,
    })
}

fn capabilities_of(endpoint: &EndpointInfo) -> Vec<EndpointCapability> {
    let mut capabilities = endpoint.capabilities.clone();
    if let Some(observed) = observed_capability(endpoint) {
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
    capabilities
}

fn current_endpoint<'a>(
    endpoints: &[&'a EndpointInfo],
    direction: Direction,
) -> Option<&'a EndpointInfo> {
    endpoints
        .iter()
        .copied()
        .filter(|endpoint| endpoint.direction == direction)
        .max_by(|old, new| {
            old.is_default
                .cmp(&new.is_default)
                .then_with(|| old.running.cmp(&new.running))
                .then_with(|| {
                    (old.availability == Availability::Yes)
                        .cmp(&(new.availability == Availability::Yes))
                })
                // max_by wählt bei Gleichstand das letzte Element; Namen
                // umkehren, damit lexikografisch der kleinste stabile Name gewinnt.
                .then_with(|| new.name.cmp(&old.name))
                .then_with(|| new.serial.cmp(&old.serial))
        })
}

fn exposed_rates(endpoint: &EndpointInfo, capability: &EndpointCapability) -> Vec<u32> {
    let mut rates: Vec<u32> = capability
        .rates
        .iter()
        .copied()
        .filter(|rate| STANDARD_RATES.contains(rate))
        .filter(|rate| {
            endpoint.allowed_rates.is_empty() || endpoint.allowed_rates.contains(rate)
        })
        .collect();
    rates.sort_unstable();
    rates.dedup();
    rates
}

fn exposed_formats(endpoint: &EndpointInfo, capability: &EndpointCapability) -> Vec<String> {
    let mut formats: Vec<String> = capability
        .formats
        .iter()
        .filter(|format| {
            endpoint.fixed_format.is_empty()
                || endpoint.fixed_format.as_str() == format.as_str()
        })
        .cloned()
        .collect();
    formats.sort();
    formats.dedup();
    formats
}

fn source_status(source: CapabilitySource) -> RequestStatus {
    match source {
        CapabilitySource::EnumFormat => RequestStatus::Exposed,
        CapabilitySource::Observed => RequestStatus::Unknown,
    }
}

fn conservative_rate(rates: &[u32]) -> Option<u32> {
    if rates.contains(&48000) {
        Some(48000)
    } else {
        rates.iter().copied().filter(|rate| *rate <= 48000).max()
    }
}

fn current_rate(endpoint: &EndpointInfo) -> u32 {
    if endpoint.rate > 0 {
        endpoint.rate
    } else {
        endpoint.fixed_rate
    }
}

fn current_format(endpoint: &EndpointInfo) -> String {
    if !endpoint.format.is_empty() {
        endpoint.format.clone()
    } else {
        endpoint.fixed_format.clone()
    }
}

struct RateChoice {
    selected: Option<u32>,
    status: RequestStatus,
    fallbacks: Vec<String>,
    warnings: Vec<String>,
}

fn choose_rate(
    endpoint: &EndpointInfo,
    capability: &EndpointCapability,
    rates: &[u32],
    preference: RatePreference,
    is_current_endpoint: bool,
) -> RateChoice {
    let mut choice = RateChoice {
        selected: None,
        status: RequestStatus::NotRequested,
        fallbacks: Vec::new(),
        warnings: Vec::new(),
    };
    match preference {
        RatePreference::KeepCurrent => {
            let current = current_rate(endpoint);
            if current > 0 && rates.contains(&current) {
                choice.selected = Some(current);
            } else if current > 0 && !is_current_endpoint {
                choice.selected = conservative_rate(rates);
                choice.fallbacks.push(format!(
                    "aktuelle Rate {} Hz ist für diesen Kandidaten nicht exponiert; konservativer Fallback statt ungeprüfter Übernahme",
                    current
                ));
            } else if current == 0 {
                choice.status = RequestStatus::Unknown;
                choice.warnings.push("keine aktuelle Rate beobachtet; keine Rate erfunden".into());
            }
        }
        RatePreference::Conservative => {
            choice.selected = conservative_rate(rates);
            choice.status = choice
                .selected
                .map(|_| source_status(capability.source))
                .unwrap_or(RequestStatus::Unknown);
            if choice.selected.is_none() {
                choice.fallbacks.push(
                    "48000 Hz und keine niedrigere Standardrate sind für diesen Kandidaten exponiert; Rate bleibt unangetastet".into(),
                );
            }
        }
        RatePreference::BestExposed => {
            choice.selected = rates.iter().copied().max();
            choice.status = choice
                .selected
                .map(|_| source_status(capability.source))
                .unwrap_or(RequestStatus::Unknown);
            if choice.selected.map(|rate| rate > 48000).unwrap_or(false) {
                choice.warnings.push(
                    "höhere Rate ist nur exponiert, nicht als universell stabil oder hochwertig verifiziert; read-back und Hörprobe nötig".into(),
                );
            }
        }
        RatePreference::Exact(requested) => {
            if rates.contains(&requested) {
                choice.selected = Some(requested);
                choice.status = source_status(capability.source);
            } else {
                choice.status = RequestStatus::NotExposed;
                choice.selected = conservative_rate(rates);
                choice.fallbacks.push(format!(
                    "angefragte Rate {} Hz ist in dieser Kombinationszeile nicht exponiert; konservativer Fallback {:?}; kein Hardware-Nicht-support daraus ableiten",
                    requested, choice.selected
                ));
            }
        }
    }
    choice
}

struct FormatChoice {
    selected: Option<String>,
    status: RequestStatus,
    fallbacks: Vec<String>,
    warnings: Vec<String>,
}

fn conservative_format(formats: &[String], preferred_current: Option<&str>) -> Option<String> {
    if let Some(current) = preferred_current {
        if formats.iter().any(|format| format == current) {
            return Some(current.to_owned());
        }
    }
    if formats.iter().any(|format| format == "S16LE") {
        return Some("S16LE".into());
    }
    formats
        .iter()
        .filter(|format| format_bits(format) > 0)
        .min_by(|old, new| {
            format_bits(old)
                .cmp(&format_bits(new))
                .then_with(|| old.cmp(new))
        })
        .cloned()
}

fn choose_format(
    endpoint: &EndpointInfo,
    capability: &EndpointCapability,
    formats: &[String],
    preference: &FormatPreference,
    is_current_endpoint: bool,
) -> FormatChoice {
    let mut choice = FormatChoice {
        selected: None,
        status: RequestStatus::NotRequested,
        fallbacks: Vec::new(),
        warnings: Vec::new(),
    };
    match preference {
        FormatPreference::KeepCurrent => {
            let current = current_format(endpoint);
            if !current.is_empty() && formats.contains(&current) {
                choice.selected = Some(current);
            } else if !current.is_empty() && !is_current_endpoint {
                choice.selected = conservative_format(formats, None);
                choice.fallbacks.push(format!(
                    "aktuelles Format {} ist für diesen Kandidaten nicht exponiert; konservativer Fallback statt ungeprüfter Übernahme",
                    current
                ));
            } else if current.is_empty() {
                choice.status = RequestStatus::Unknown;
                choice.warnings.push("kein aktuelles Format beobachtet; keines erfunden".into());
            }
        }
        FormatPreference::Conservative => {
            choice.selected = conservative_format(formats, Some(&current_format(endpoint)));
            choice.status = choice
                .selected
                .as_ref()
                .map(|_| source_status(capability.source))
                .unwrap_or(RequestStatus::Unknown);
        }
        FormatPreference::BestExposed => {
            choice.selected = formats
                .iter()
                .filter(|format| format_bits(format) > 0)
                .max_by(|old, new| {
                    format_bits(old)
                        .cmp(&format_bits(new))
                        .then_with(|| new.cmp(old))
                })
                .cloned();
            choice.status = choice
                .selected
                .as_ref()
                .map(|_| source_status(capability.source))
                .unwrap_or(RequestStatus::Unknown);
            if choice.selected.is_some() {
                choice.warnings.push(
                    "höchste exponierte Bittiefe ist kein Beweis für höchste Qualität oder Stabilität; read-back nötig".into(),
                );
            }
        }
        FormatPreference::Exact(requested) => {
            if formats.contains(requested) {
                choice.selected = Some(requested.clone());
                choice.status = source_status(capability.source);
            } else {
                choice.status = RequestStatus::NotExposed;
                choice.selected = conservative_format(formats, Some(&current_format(endpoint)));
                choice.fallbacks.push(format!(
                    "angefragtes Format {} ist in dieser Kombinationszeile nicht exponiert; konservativer Fallback {:?}. Alternative ALSA-Profile/Routen können es erst nach fresh read exponieren; keine Hardware-Aussage und kein erzwungener Switch",
                    requested, choice.selected
                ));
            }
        }
    }
    choice
}

struct Candidate<'a> {
    endpoint: &'a EndpointInfo,
    capability: EndpointCapability,
    layout: ChannelLayout,
    rate: RateChoice,
    format: FormatChoice,
    full_match: bool,
    is_current: bool,
}

fn fallback_endpoint(
    current: Option<&EndpointInfo>,
    direction: Direction,
    request: &PolicyRequest,
    preference: LayoutPreference,
) -> EndpointPolicyRecommendation {
    let mut result = EndpointPolicyRecommendation {
        endpoint_name: current.map(|endpoint| endpoint.name.clone()),
        layout: current.and_then(|endpoint| {
            classify_channel_layout(&endpoint.positions, endpoint.positions.len() as u32)
        }),
        positions: current.map(|endpoint| endpoint.positions.clone()).unwrap_or_default(),
        sample_rate: current.map(current_rate).filter(|rate| *rate > 0),
        format: current.map(current_format).filter(|format| !format.is_empty()),
        capability_source: current.map(|_| CapabilitySource::Observed),
        ..EndpointPolicyRecommendation::default()
    };
    if exact_layout(preference).is_some() {
        result.layout_status = RequestStatus::NotExposed;
        result.fallbacks.push(not_exposed_wording(
            direction,
            exact_layout(preference).unwrap().as_str(),
        ));
    } else if preference == LayoutPreference::BestExposed {
        result.layout_status = RequestStatus::Unknown;
    }
    if matches!(request.rate, RatePreference::Exact(_)) {
        result.rate_status = RequestStatus::NotExposed;
        result.fallbacks.push(
            "angefragte Rate ist ohne passende EnumFormat-Zeile nicht exponiert; aktuelle/konservative Einstellung bleibt, fresh read nötig".into(),
        );
    }
    if matches!(request.format, FormatPreference::Exact(_)) {
        result.format_status = RequestStatus::NotExposed;
        result.fallbacks.push(
            "angefragtes Format ist ohne passende EnumFormat-Zeile nicht exponiert; kein Switch allein aufgrund externer Hardware-Behauptung".into(),
        );
    }
    if current.is_none() {
        result.warnings.push(format!(
            "kein verfügbarer {} Endpunkt mit stabiler Gerätezuordnung gefunden",
            direction.kind()
        ));
    }
    result
}

fn recommend_endpoint(
    endpoints: &[&EndpointInfo],
    direction: Direction,
    request: &PolicyRequest,
    preference: LayoutPreference,
) -> EndpointPolicyRecommendation {
    let current = current_endpoint(endpoints, direction);
    if preference == LayoutPreference::KeepCurrent
        && request.rate == RatePreference::KeepCurrent
        && request.format == FormatPreference::KeepCurrent
    {
        return fallback_endpoint(current, direction, request, preference);
    }
    let mut candidates = Vec::new();
    for endpoint in endpoints
        .iter()
        .copied()
        .filter(|endpoint| endpoint.direction == direction && endpoint.available)
    {
        let is_current = current.map(|item| item.name == endpoint.name).unwrap_or(false);
        for capability in capabilities_of(endpoint) {
            let Some(layout) = classify_channel_layout(&capability.positions, capability.channels)
            else {
                continue;
            };
            let layout_matches = match preference {
                LayoutPreference::KeepCurrent => {
                    let current_layout = classify_channel_layout(
                        &endpoint.positions,
                        endpoint.positions.len() as u32,
                    );
                    capability.positions == endpoint.positions
                        || (current_layout != Some(ChannelLayout::Other)
                            && current_layout == Some(layout))
                }
                LayoutPreference::BestExposed => true,
                _ => exact_layout(preference) == Some(layout),
            };
            if !layout_matches {
                continue;
            }
            let rates = exposed_rates(endpoint, &capability);
            let formats = exposed_formats(endpoint, &capability);
            let rate = choose_rate(
                endpoint,
                &capability,
                &rates,
                request.rate,
                is_current,
            );
            let format = choose_format(
                endpoint,
                &capability,
                &formats,
                &request.format,
                is_current,
            );
            let rate_match = !matches!(request.rate, RatePreference::Exact(_))
                || rate.status != RequestStatus::NotExposed;
            let format_match = !matches!(request.format, FormatPreference::Exact(_))
                || format.status != RequestStatus::NotExposed;
            candidates.push(Candidate {
                endpoint,
                capability,
                layout,
                rate,
                format,
                full_match: rate_match && format_match,
                is_current,
            });
        }
    }

    if candidates.is_empty() {
        return fallback_endpoint(current, direction, request, preference);
    }

    candidates.sort_by(|old, new| {
        let layout_order = if preference == LayoutPreference::BestExposed {
            layout_rank(direction, new.layout).cmp(&layout_rank(direction, old.layout))
        } else {
            std::cmp::Ordering::Equal
        };
        let current_order = if preference == LayoutPreference::KeepCurrent {
            new.is_current.cmp(&old.is_current)
        } else {
            std::cmp::Ordering::Equal
        };
        layout_order
            .then(current_order)
            .then_with(|| new.full_match.cmp(&old.full_match))
            .then_with(|| {
                if preference == LayoutPreference::KeepCurrent {
                    std::cmp::Ordering::Equal
                } else {
                    new.is_current.cmp(&old.is_current)
                }
            })
            .then_with(|| {
                (new.endpoint.availability == Availability::Yes)
                    .cmp(&(old.endpoint.availability == Availability::Yes))
            })
            .then_with(|| old.endpoint.name.cmp(&new.endpoint.name))
            .then_with(|| old.capability.positions.cmp(&new.capability.positions))
            .then_with(|| old.capability.rates.cmp(&new.capability.rates))
            .then_with(|| old.capability.formats.cmp(&new.capability.formats))
    });
    let selected = candidates.remove(0);
    let endpoint = selected.endpoint;
    let current_values = current.map(|endpoint| {
        (
            endpoint.name.clone(),
            endpoint.positions.clone(),
            current_rate(endpoint),
            current_format(endpoint),
        )
    });
    let change_recommended = current_values
        .as_ref()
        .map(|(name, positions, rate, format)| {
            Some(name.as_str()) != Some(endpoint.name.as_str())
                || *positions != selected.capability.positions
                || (selected.rate.selected.is_some()
                    && selected.rate.selected != Some(*rate))
                || (selected.format.selected.is_some()
                    && selected.format.selected.as_deref() != Some(format.as_str()))
        })
        .unwrap_or(true);

    let layout_status = match preference {
        LayoutPreference::KeepCurrent => RequestStatus::NotRequested,
        LayoutPreference::BestExposed => {
            if selected.layout == ChannelLayout::Other {
                RequestStatus::Unknown
            } else {
                source_status(selected.capability.source)
            }
        }
        _ => source_status(selected.capability.source),
    };
    let mut result = EndpointPolicyRecommendation {
        endpoint_name: Some(endpoint.name.clone()),
        layout: Some(selected.layout),
        positions: selected.capability.positions.clone(),
        sample_rate: selected.rate.selected,
        format: selected.format.selected.clone(),
        capability_source: Some(selected.capability.source),
        layout_status,
        rate_status: selected.rate.status,
        format_status: selected.format.status,
        change_recommended,
        reasons: vec![format!(
            "Kandidat aus einer einzigen {} Kombinationszeile; Rate/Format/Layout wurden nicht aus verschiedenen Einträgen kombiniert",
            match selected.capability.source {
                CapabilitySource::EnumFormat => "EnumFormat",
                CapabilitySource::Observed => "beobachtete",
            }
        )],
        fallbacks: selected.rate.fallbacks,
        warnings: selected.rate.warnings,
    };
    result.fallbacks.extend(selected.format.fallbacks);
    result.warnings.extend(selected.format.warnings);
    if endpoint.availability == Availability::Unknown {
        result.warnings.push(
            "Endpoint availability=unknown; vor einem optionalen Apply frisch prüfen".into(),
        );
    }
    if selected.capability.source == CapabilitySource::Observed {
        result.warnings.push(
            "nur laufender/konfigurierter Ist-Zustand beobachtet; das beweist keine alternative Hardware-Fähigkeit".into(),
        );
    }
    result
}

fn deferred_endpoint(
    endpoints: &[&EndpointInfo],
    direction: Direction,
    reason: String,
) -> EndpointPolicyRecommendation {
    let current = current_endpoint(endpoints, direction);
    EndpointPolicyRecommendation {
        endpoint_name: current.map(|endpoint| endpoint.name.clone()),
        layout_status: RequestStatus::Unknown,
        rate_status: RequestStatus::Unknown,
        format_status: RequestStatus::Unknown,
        fallbacks: vec![reason],
        ..EndpointPolicyRecommendation::default()
    }
}

/// Reine Policy für genau ein stabil benanntes Gerät. Sie liest weder Tools
/// noch Hardware und verändert `state` nicht. `Err` bedeutet nur fehlende/
/// mehrdeutige Eingabe; nicht exponierte Wünsche stehen stattdessen als
/// `RequestStatus::NotExposed` plus Fallback in der Empfehlung.
pub fn recommend_device_policy(
    state: &AudioState,
    device_name: &str,
    request: &PolicyRequest,
) -> Result<DevicePolicyRecommendation, String> {
    if !state.available {
        return Err("Audio-Snapshot ist nicht verfügbar; keine Policy-Empfehlung".into());
    }
    if device_name.is_empty() {
        return Err("Gerät braucht einen stabilen device.name für die Policy".into());
    }
    let mut matches = state
        .devices
        .iter()
        .filter(|device| device.name == device_name);
    let device = matches
        .next()
        .ok_or_else(|| format!("Gerät \"{device_name}\" nicht gefunden"))?;
    if matches.next().is_some() {
        return Err(format!("Gerätename \"{device_name}\" ist mehrdeutig"));
    }

    let output_profile = recommend_profile(device, Direction::Output, request.output_layout);
    let input_profile = recommend_profile(device, Direction::Input, request.input_layout);
    let endpoints: Vec<&EndpointInfo> = state
        .endpoints
        .iter()
        .filter(|endpoint| endpoint.device_name == device_name)
        .collect();
    let profile_change = output_profile.change_recommended || input_profile.change_recommended;
    let (output, input) = if profile_change {
        let reason = "Profilwechsel empfohlen: Endpunkt-/Rate-/Format-Werte erst nach fresh load_state() und erneutem Capability-Check planen; keine Werte aus dem alten Profil übernehmen".to_string();
        (
            deferred_endpoint(&endpoints, Direction::Output, reason.clone()),
            deferred_endpoint(&endpoints, Direction::Input, reason),
        )
    } else {
        (
            recommend_endpoint(&endpoints, Direction::Output, request, request.output_layout),
            recommend_endpoint(&endpoints, Direction::Input, request, request.input_layout),
        )
    };

    let mut result = DevicePolicyRecommendation {
        device_name: device_name.to_owned(),
        output_profile,
        input_profile,
        output,
        input,
        ..DevicePolicyRecommendation::default()
    };
    result.reasons.extend(result.output_profile.reasons.clone());
    result.reasons.extend(result.input_profile.reasons.clone());
    result.reasons.extend(result.output.reasons.clone());
    result.reasons.extend(result.input.reasons.clone());
    result.fallbacks.extend(result.output_profile.fallbacks.clone());
    result.fallbacks.extend(result.input_profile.fallbacks.clone());
    result.fallbacks.extend(result.output.fallbacks.clone());
    result.fallbacks.extend(result.input.fallbacks.clone());
    result.warnings.extend(result.output_profile.warnings.clone());
    result.warnings.extend(result.input_profile.warnings.clone());
    result.warnings.extend(result.output.warnings.clone());
    result.warnings.extend(result.input.warnings.clone());
    if result.output_profile.change_recommended
        && result.input_profile.change_recommended
        && result.output_profile.recommended != result.input_profile.recommended
    {
        result.warnings.push(
            "Output und Input schlagen unterschiedliche Profile vor; niemals beide aus demselben veralteten Snapshot anwenden, sondern dazwischen neu lesen".into(),
        );
    }
    if result.has_changes() {
        result.warnings.push(
            "Nur Empfehlung: frisch auflösen, Nutzer bestätigen, optional anwenden und anschließend Ist-Zustand plus fallback prüfen; universelle Stabilität/Qualität ist nicht garantiert".into(),
        );
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::parse_pw_dump;
    use serde_json::{Value, json};

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn profile(index: i64, name: &str, availability: Availability, priority: i64) -> ProfileInfo {
        ProfileInfo {
            index,
            name: name.into(),
            description: name.into(),
            available: availability != Availability::No,
            availability,
            priority,
        }
    }

    fn device(name: &str, current: &str, profiles: Vec<ProfileInfo>) -> DeviceInfo {
        let active_index = profiles
            .iter()
            .find(|profile| profile.name == current)
            .map(|profile| profile.index)
            .unwrap_or(-1);
        DeviceInfo {
            id: 3,
            serial: 30,
            name: name.into(),
            description: "Generic test card".into(),
            profiles,
            profile: active_index,
            active_profile_name: current.into(),
            off: current == "off",
            ..DeviceInfo::default()
        }
    }

    fn capability(positions: &[&str], rates: &[u32], formats: &[&str]) -> EndpointCapability {
        EndpointCapability {
            positions: strings(positions),
            channels: positions.len() as u32,
            rates: rates.to_vec(),
            formats: strings(formats),
            source: CapabilitySource::EnumFormat,
        }
    }

    fn endpoint(
        name: &str,
        direction: Direction,
        device_name: &str,
        positions: &[&str],
        capabilities: Vec<EndpointCapability>,
    ) -> EndpointInfo {
        let current = capabilities.first();
        EndpointInfo {
            id: 7,
            serial: 70,
            name: name.into(),
            direction,
            positions: strings(positions),
            available: true,
            availability: Availability::Yes,
            device_id: 3,
            device_name: device_name.into(),
            rate: current
                .and_then(|capability| capability.rates.first().copied())
                .unwrap_or(0),
            format: current
                .and_then(|capability| capability.formats.first().cloned())
                .unwrap_or_default(),
            running: current.is_some(),
            capabilities,
            ..EndpointInfo::default()
        }
    }

    fn state(device: DeviceInfo, endpoints: Vec<EndpointInfo>) -> AudioState {
        AudioState {
            available: true,
            defaults_known: true,
            devices: vec![device],
            endpoints,
            ..AudioState::default()
        }
    }

    fn parser_fixture() -> Value {
        json!([
            {
                "id": 0,
                "type": "PipeWire:Interface:Core",
                "info": { "props": { "core.name": "pipewire-0" } }
            },
            {
                "id": 50,
                "type": "PipeWire:Interface:Device",
                "info": {
                    "props": {
                        "media.class": "Audio/Device",
                        "device.name": "card-generic",
                        "device.description": "Generic card",
                        "object.serial": "30"
                    },
                    "params": {
                        "EnumProfile": [
                            { "index": 0, "name": "off", "available": "yes", "priority": 0 },
                            { "index": 1, "name": "output:analog-stereo", "available": "yes", "priority": 100 }
                        ],
                        "Profile": [ { "index": 1, "name": "output:analog-stereo" } ],
                        "Route": []
                    }
                }
            },
            {
                "id": 60,
                "type": "PipeWire:Interface:Node",
                "info": {
                    "state": "running",
                    "props": {
                        "media.class": "Audio/Sink",
                        "node.name": "sink-generic",
                        "device.id": "50",
                        "object.serial": "70",
                        "audio.position": "[ FL FR ]",
                        "audio.channels": 2
                    },
                    "params": {
                        "EnumFormat": [
                            {
                                "format": { "default": "S16LE", "alt1": "S24_3LE" },
                                "rate": 48000,
                                "channels": 2,
                                "position": ["FL", "FR"]
                            },
                            {
                                "format": "S24_3LE",
                                "rate": 96000,
                                "channels": 2,
                                "position": ["FL", "FR"]
                            }
                        ],
                        "Format": [
                            { "format": "S16LE", "rate": 48000, "channels": 2 }
                        ]
                    }
                }
            }
        ])
    }

    #[test]
    fn id_only_changes_are_not_hotplug_or_content_changes() {
        let card = device(
            "card-a",
            "output:analog-stereo",
            vec![profile(1, "output:analog-stereo", Availability::Yes, 100)],
        );
        let sink = endpoint(
            "sink-a",
            Direction::Output,
            "card-a",
            &["FL", "FR"],
            vec![capability(&["FL", "FR"], &[48000], &["S16LE"])],
        );
        let before = state(card, vec![sink]);
        let mut after = before.clone();
        after.devices[0].id = 9001;
        after.endpoints[0].id = 9002;
        after.endpoints[0].device_id = 9001;

        let diff = diff_audio_snapshots(&before, &after).unwrap();
        assert!(diff.is_empty(), "ID-only diff: {diff:?}");
    }

    #[test]
    fn hotplug_reports_added_and_removed_by_stable_name() {
        let old_card = device("card-old", "off", vec![]);
        let old_sink = endpoint("sink-old", Direction::Output, "card-old", &[], vec![]);
        let before = state(old_card, vec![old_sink]);
        let mut new_card = device("card-new", "off", vec![]);
        new_card.serial = 31;
        let mut new_sink = endpoint("sink-new", Direction::Output, "card-new", &[], vec![]);
        new_sink.serial = 71;
        let after = state(new_card, vec![new_sink]);

        let diff = diff_audio_snapshots(&before, &after).unwrap();
        assert_eq!(diff.added_devices[0].name, "card-new");
        assert_eq!(diff.removed_devices[0].name, "card-old");
        assert_eq!(diff.added_endpoints[0].name, "sink-new");
        assert_eq!(diff.removed_endpoints[0].name, "sink-old");
        assert!(diff.changed_devices.is_empty());
        assert!(diff.changed_endpoints.is_empty());
        assert!(diff.has_hotplug_changes());
    }

    #[test]
    fn changed_profiles_and_capabilities_are_changed_not_replaced() {
        let card = device(
            "card-a",
            "output:analog-stereo",
            vec![profile(1, "output:analog-stereo", Availability::Yes, 100)],
        );
        let sink = endpoint(
            "sink-a",
            Direction::Output,
            "card-a",
            &["FL", "FR"],
            vec![capability(&["FL", "FR"], &[48000], &["S16LE"])],
        );
        let before = state(card, vec![sink]);
        let mut after = before.clone();
        after.devices[0].id = 800;
        after.devices[0].profiles[0].priority = 200;
        after.endpoints[0].id = 900;
        after.endpoints[0].device_id = 800;
        after.endpoints[0].capabilities[0].rates = vec![96000];

        let diff = diff_audio_snapshots(&before, &after).unwrap();
        assert_eq!(diff.changed_devices.len(), 1);
        assert_eq!(diff.changed_devices[0].key, DeviceKey::Name("card-a".into()));
        assert_eq!(diff.changed_endpoints.len(), 1);
        assert_eq!(
            diff.changed_endpoints[0].key,
            EndpointKey::Name(Direction::Output, "sink-a".into())
        );
        assert!(diff.added_devices.is_empty() && diff.removed_devices.is_empty());
        assert!(diff.added_endpoints.is_empty() && diff.removed_endpoints.is_empty());
    }

    #[test]
    fn serial_secondary_match_handles_missing_names_and_renames() {
        let mut old_card = device("", "off", vec![]);
        old_card.serial = 41;
        let mut new_card = old_card.clone();
        new_card.name = "card-renamed".into();
        new_card.id = 999;
        let mut old_sink = endpoint("", Direction::Output, "card", &[], vec![]);
        old_sink.serial = 42;
        let mut new_sink = old_sink.clone();
        new_sink.name = "sink-renamed".into();
        new_sink.id = 1000;
        let before = state(old_card, vec![old_sink]);
        let after = state(new_card, vec![new_sink]);

        let diff = diff_audio_snapshots(&before, &after).unwrap();
        assert!(diff.added_devices.is_empty() && diff.removed_devices.is_empty());
        assert!(diff.added_endpoints.is_empty() && diff.removed_endpoints.is_empty());
        assert_eq!(diff.changed_devices.len(), 1);
        assert_eq!(diff.changed_endpoints.len(), 1);
        assert_eq!(
            diff.changed_devices[0].key,
            DeviceKey::Name("card-renamed".into())
        );
    }

    #[test]
    fn unavailable_reload_cannot_be_interpreted_as_mass_removal() {
        let before = state(device("card-a", "off", vec![]), vec![]);
        let after = AudioState::default();
        assert_eq!(
            diff_audio_snapshots(&before, &after),
            Err(SnapshotDiffError::AfterUnavailable)
        );
        assert_eq!(
            diff_audio_snapshots(&after, &before),
            Err(SnapshotDiffError::BeforeUnavailable)
        );
    }

    #[test]
    fn duplicate_or_missing_identities_warn_without_id_matching() {
        let mut before = state(device("card-duplicate", "off", vec![]), vec![]);
        let mut duplicate = before.devices[0].clone();
        duplicate.id = 999;
        duplicate.serial = 999;
        before.devices.push(duplicate);
        let after = state(device("card-duplicate", "off", vec![]), vec![]);
        let diff = diff_audio_snapshots(&before, &after).unwrap();
        assert!(diff.added_devices.is_empty());
        assert!(diff.removed_devices.is_empty());
        assert!(diff.changed_devices.is_empty());
        assert!(!diff.warnings.is_empty());

        let mut missing = device("", "off", vec![]);
        missing.serial = 0;
        let unnamed = state(missing, vec![]);
        let diff = diff_audio_snapshots(&unnamed, &unnamed).unwrap();
        assert!(diff.is_empty());
        assert!(diff.warnings.iter().any(|warning| warning.contains("ohne stabilen")));
    }

    #[test]
    fn parser_preserves_capability_tuples_availability_and_serials() {
        let parsed = parse_pw_dump(&parser_fixture().to_string()).unwrap();
        assert_eq!(parsed.devices[0].serial, 30);
        assert_eq!(parsed.devices[0].profiles[1].availability, Availability::Yes);
        assert_eq!(parsed.devices[0].current_profile_name(), Some("output:analog-stereo"));
        let sink = &parsed.endpoints[0];
        assert_eq!(sink.serial, 70);
        assert_eq!(sink.capabilities.len(), 2);
        assert_eq!(sink.capabilities[0].rates, vec![48000]);
        assert_eq!(sink.capabilities[0].formats, strings(&["S16LE", "S24_3LE"]));
        assert_eq!(sink.capabilities[1].rates, vec![96000]);
        assert_eq!(sink.capabilities[1].formats, strings(&["S24_3LE"]));
        assert_eq!(sink.capabilities[0].positions, strings(&["FL", "FR"]));
    }

    #[test]
    fn fresh_parse_with_new_fields_and_changed_ids_has_empty_diff() {
        let before = parse_pw_dump(&parser_fixture().to_string()).unwrap();
        let mut json = parser_fixture();
        json[1]["id"] = json!(500);
        json[1]["future-top-level"] = json!({ "ignored": true });
        json[1]["info"]["params"]["EnumProfile"][0]["future-profile-field"] = json!(42);
        json[2]["id"] = json!(900);
        json[2]["info"]["props"]["device.id"] = json!("500");
        json[2]["info"]["props"]["future-optional-prop"] = json!("ignored");
        json[2]["info"]["params"]["EnumFormat"][0]["future-format-field"] = json!([1, 2, 3]);
        let after = parse_pw_dump(&json.to_string()).unwrap();

        let diff = diff_audio_snapshots(&before, &after).unwrap();
        assert!(diff.is_empty(), "update-tolerant diff: {diff:?}");
    }

    #[test]
    fn fresh_parse_simulates_hotplug_without_using_object_ids() {
        let before = parse_pw_dump(&parser_fixture().to_string()).unwrap();
        let mut json = parser_fixture();
        json[1]["id"] = json!(1000);
        json[1]["info"]["props"]["device.name"] = json!("card-new");
        json[1]["info"]["props"]["object.serial"] = json!("31");
        json[2]["id"] = json!(1001);
        json[2]["info"]["props"]["device.id"] = json!("1000");
        json[2]["info"]["props"]["node.name"] = json!("sink-new");
        json[2]["info"]["props"]["object.serial"] = json!("71");
        let after = parse_pw_dump(&json.to_string()).unwrap();

        let diff = diff_audio_snapshots(&before, &after).unwrap();
        assert_eq!(diff.removed_devices[0].name, "card-generic");
        assert_eq!(diff.added_devices[0].name, "card-new");
        assert_eq!(diff.removed_endpoints[0].name, "sink-generic");
        assert_eq!(diff.added_endpoints[0].name, "sink-new");
    }

    const STEREO: &[&str] = &["FL", "FR"];
    const SURROUND51: &[&str] = &["FL", "FR", "FC", "LFE", "RL", "RR"];
    const SURROUND71: &[&str] = &["FL", "FR", "FC", "LFE", "RL", "RR", "SL", "SR"];

    fn stereo_state() -> AudioState {
        let card = device(
            "card-generic",
            "output:analog-stereo",
            vec![
                profile(0, "off", Availability::Yes, 0),
                profile(1, "output:analog-stereo", Availability::Yes, 100),
            ],
        );
        let sink = endpoint(
            "sink-generic",
            Direction::Output,
            "card-generic",
            STEREO,
            vec![capability(STEREO, &[48000], &["S16LE"])],
        );
        state(card, vec![sink])
    }

    #[test]
    fn layout_classification_requires_real_positions_and_consistent_channels() {
        assert_eq!(classify_channel_layout(&strings(STEREO), 2), Some(ChannelLayout::Stereo));
        assert_eq!(classify_channel_layout(&strings(SURROUND51), 6), Some(ChannelLayout::Surround51));
        assert_eq!(classify_channel_layout(&strings(SURROUND71), 8), Some(ChannelLayout::Surround71));
        assert_eq!(classify_channel_layout(&strings(&["MONO"]), 1), Some(ChannelLayout::Mono));
        assert_eq!(classify_channel_layout(&strings(&["AUX0", "AUX1"]), 2), Some(ChannelLayout::Other));
        assert_eq!(classify_channel_layout(&strings(&["MONO"]), 2), Some(ChannelLayout::Other));
        assert_eq!(classify_channel_layout(&[], 0), None);
    }

    #[test]
    fn generic_71_output_and_mono_input_use_exposed_capabilities() {
        let combined = "output:analog-surround-71+input:analog-mono";
        let card = device(
            "card-generic",
            combined,
            vec![
                profile(0, "off", Availability::Yes, 0),
                profile(1, combined, Availability::Yes, 100),
                // Höhere Priorität allein darf das exponierte Wunschlayout nicht verdrängen.
                profile(2, "output:analog-stereo", Availability::Yes, 9999),
            ],
        );
        let output = endpoint(
            "sink-71",
            Direction::Output,
            "card-generic",
            SURROUND71,
            vec![capability(
                SURROUND71,
                &[48000, 96000],
                &["S16LE", "S24_3LE"],
            )],
        );
        let input = endpoint(
            "source-mono",
            Direction::Input,
            "card-generic",
            &["MONO"],
            vec![capability(&["MONO"], &[48000], &["S16LE"])],
        );
        let state = state(card, vec![output, input]);
        let request = PolicyRequest {
            output_layout: LayoutPreference::Surround71,
            input_layout: LayoutPreference::Mono,
            rate: RatePreference::Conservative,
            format: FormatPreference::Conservative,
        };

        let recommendation = recommend_device_policy(&state, "card-generic", &request).unwrap();
        assert_eq!(recommendation.output.layout, Some(ChannelLayout::Surround71));
        assert_eq!(recommendation.output.sample_rate, Some(48000));
        assert_eq!(recommendation.output.format.as_deref(), Some("S16LE"));
        assert_eq!(recommendation.output.layout_status, RequestStatus::Exposed);
        assert_eq!(recommendation.input.layout, Some(ChannelLayout::Mono));
        assert_eq!(recommendation.input.layout_status, RequestStatus::Exposed);
        assert!(!recommendation.output_profile.change_recommended);
        assert!(!recommendation.input_profile.change_recommended);
    }

    #[test]
    fn best_exposed_input_prefers_mono_then_falls_back_to_stereo() {
        let card = device(
            "card-generic",
            "pro-audio",
            vec![
                profile(0, "off", Availability::Yes, 0),
                profile(1, "pro-audio", Availability::Yes, 1),
                profile(2, "input:analog-mono", Availability::Yes, 10),
                profile(3, "input:analog-stereo", Availability::Yes, 999),
            ],
        );
        let mut stereo = endpoint(
            "source-stereo",
            Direction::Input,
            "card-generic",
            STEREO,
            vec![capability(STEREO, &[48000], &["S16LE"])],
        );
        stereo.is_default = true;
        let mono = endpoint(
            "source-mono",
            Direction::Input,
            "card-generic",
            &["MONO"],
            vec![capability(&["MONO"], &[48000], &["S16LE"])],
        );
        let mixed_state = state(card.clone(), vec![stereo.clone(), mono]);
        let request = PolicyRequest {
            input_layout: LayoutPreference::BestExposed,
            ..PolicyRequest::default()
        };
        let recommendation = recommend_device_policy(&mixed_state, "card-generic", &request).unwrap();
        assert_eq!(recommendation.input.layout, Some(ChannelLayout::Mono));
        assert_eq!(recommendation.input.endpoint_name.as_deref(), Some("source-mono"));
        assert_eq!(recommendation.input_profile.recommended.as_deref(), Some("pro-audio"));

        let stereo_only = state(card, vec![stereo]);
        let recommendation = recommend_device_policy(&stereo_only, "card-generic", &request).unwrap();
        assert_eq!(recommendation.input.layout, Some(ChannelLayout::Stereo));
        assert_eq!(recommendation.input.layout_status, RequestStatus::Exposed);
    }

    #[test]
    fn requested_71_and_high_rate_are_honestly_not_exposed() {
        let mut state = stereo_state();
        state.devices[0].profiles.push(profile(
            2,
            "output:analog-surround-51",
            Availability::Yes,
            50,
        ));
        let request = PolicyRequest {
            output_layout: LayoutPreference::Surround71,
            rate: RatePreference::Exact(192000),
            format: FormatPreference::Exact("S24_3LE".into()),
            ..PolicyRequest::default()
        };
        let recommendation = recommend_device_policy(&state, "card-generic", &request).unwrap();
        assert_eq!(
            recommendation.output_profile.recommended.as_deref(),
            Some("output:analog-stereo")
        );
        assert!(!recommendation.output_profile.change_recommended);
        assert_eq!(recommendation.output.layout_status, RequestStatus::NotExposed);
        assert_eq!(recommendation.output.rate_status, RequestStatus::NotExposed);
        assert_eq!(recommendation.output.format_status, RequestStatus::NotExposed);
        assert!(!recommendation.output.change_recommended);
        assert!(recommendation.has_not_exposed_requests());
        let fallback = recommendation.fallbacks.join("\n");
        assert!(fallback.contains("nicht exponiert"));
        assert!(fallback.contains("headset-interne/virtuelle"));
        assert!(!fallback.contains("Hardware unterstützt nicht"));
    }

    #[test]
    fn unknown_profile_availability_cannot_displace_working_pro_audio() {
        let card = device(
            "card-generic",
            "pro-audio",
            vec![
                profile(0, "off", Availability::Yes, 0),
                profile(1, "pro-audio", Availability::Yes, 1),
                profile(
                    2,
                    "output:iec958-ac3-surround-51",
                    Availability::Unknown,
                    300,
                ),
            ],
        );
        let sink = endpoint(
            "sink-pro",
            Direction::Output,
            "card-generic",
            &["AUX0", "AUX1"],
            vec![capability(&["AUX0", "AUX1"], &[48000], &["S16LE"])],
        );
        let state = state(card, vec![sink]);
        let request = PolicyRequest {
            output_layout: LayoutPreference::Surround51,
            ..PolicyRequest::default()
        };
        let recommendation = recommend_device_policy(&state, "card-generic", &request).unwrap();
        assert_eq!(recommendation.output_profile.recommended.as_deref(), Some("pro-audio"));
        assert!(!recommendation.output_profile.change_recommended);
        assert!(recommendation.output_profile.warnings.join(" ").contains("unknown"));
        assert_eq!(recommendation.output.layout_status, RequestStatus::NotExposed);
    }

    #[test]
    fn higher_priority_is_not_strict_improvement_over_unknown_current_layout() {
        let card = device(
            "card-generic",
            "pro-audio",
            vec![
                profile(1, "pro-audio", Availability::Yes, 1),
                profile(2, "output:analog-stereo", Availability::Yes, 6500),
            ],
        );
        let sink = endpoint(
            "sink-pro",
            Direction::Output,
            "card-generic",
            &["AUX0", "AUX1"],
            vec![capability(&["AUX0", "AUX1"], &[48000], &["S16LE"])],
        );
        let state = state(card, vec![sink]);
        let request = PolicyRequest {
            output_layout: LayoutPreference::BestExposed,
            ..PolicyRequest::default()
        };
        let recommendation = recommend_device_policy(&state, "card-generic", &request).unwrap();
        assert_eq!(recommendation.output_profile.recommended.as_deref(), Some("pro-audio"));
        assert!(!recommendation.output_profile.change_recommended);
        assert!(recommendation.output_profile.fallbacks.join(" ").contains("strikt bessere"));
    }

    #[test]
    fn profile_change_defers_all_stale_endpoint_format_settings() {
        let card = device(
            "card-generic",
            "off",
            vec![
                profile(0, "off", Availability::Yes, 0),
                profile(1, "output:analog-stereo", Availability::Yes, 100),
            ],
        );
        let sink = endpoint(
            "sink-old",
            Direction::Output,
            "card-generic",
            &["AUX0", "AUX1"],
            vec![capability(&["AUX0", "AUX1"], &[48000], &["S16LE"])],
        );
        let state = state(card, vec![sink]);
        let request = PolicyRequest {
            output_layout: LayoutPreference::Stereo,
            rate: RatePreference::Exact(96000),
            format: FormatPreference::Exact("S24_3LE".into()),
            ..PolicyRequest::default()
        };
        let recommendation = recommend_device_policy(&state, "card-generic", &request).unwrap();
        assert!(recommendation.output_profile.change_recommended);
        assert_eq!(recommendation.output.sample_rate, None);
        assert_eq!(recommendation.output.format, None);
        assert_eq!(recommendation.output.rate_status, RequestStatus::Unknown);
        assert!(recommendation.output.fallbacks.join(" ").contains("fresh load_state"));
        assert!(recommendation.requires_user_confirmation());
        assert!(recommendation.requires_readback());
    }

    #[test]
    fn conservative_rate_uses_48k_or_lower_exposed_standard_rate() {
        let mut state = stereo_state();
        state.endpoints[0].capabilities[0].rates = vec![44100, 96000];
        let request = PolicyRequest {
            rate: RatePreference::Conservative,
            ..PolicyRequest::default()
        };
        let recommendation = recommend_device_policy(&state, "card-generic", &request).unwrap();
        assert_eq!(recommendation.output.sample_rate, Some(44100));

        state.endpoints[0].capabilities[0].rates = vec![96000];
        state.endpoints[0].rate = 96000;
        let recommendation = recommend_device_policy(&state, "card-generic", &request).unwrap();
        assert_eq!(recommendation.output.sample_rate, None);
        assert!(recommendation.output.fallbacks.join(" ").contains("48000"));
    }

    #[test]
    fn best_rate_is_highest_standard_exposed_not_nonstandard_or_promised_stable() {
        let mut state = stereo_state();
        state.endpoints[0].capabilities[0].rates = vec![44100, 48000, 96000, 384000];
        let request = PolicyRequest {
            rate: RatePreference::BestExposed,
            ..PolicyRequest::default()
        };
        let recommendation = recommend_device_policy(&state, "card-generic", &request).unwrap();
        assert_eq!(recommendation.output.sample_rate, Some(96000));
        assert!(recommendation.output.warnings.join(" ").contains("nicht als universell stabil"));
    }

    #[test]
    fn exact_unsupported_rate_falls_back_to_48k_with_status() {
        let state = stereo_state();
        let request = PolicyRequest {
            rate: RatePreference::Exact(192000),
            ..PolicyRequest::default()
        };
        let recommendation = recommend_device_policy(&state, "card-generic", &request).unwrap();
        assert_eq!(recommendation.output.rate_status, RequestStatus::NotExposed);
        assert_eq!(recommendation.output.sample_rate, Some(48000));
        assert!(recommendation.output.fallbacks.join(" ").contains("192000"));
    }

    #[test]
    fn rate_and_format_are_never_combined_across_capability_rows() {
        let mut state = stereo_state();
        state.endpoints[0].capabilities = vec![
            capability(STEREO, &[48000], &["S16LE"]),
            capability(STEREO, &[96000], &["S24_3LE"]),
        ];
        let request = PolicyRequest {
            rate: RatePreference::Exact(96000),
            format: FormatPreference::Exact("S16LE".into()),
            ..PolicyRequest::default()
        };
        let recommendation = recommend_device_policy(&state, "card-generic", &request).unwrap();
        let pair = (recommendation.output.sample_rate, recommendation.output.format.as_deref());
        assert_ne!(pair, (Some(96000), Some("S16LE")));
        assert!(
            pair == (Some(48000), Some("S16LE"))
                || pair == (Some(96000), Some("S24_3LE")),
            "fabriziertes Paar: {pair:?}"
        );
        assert!(recommendation.has_not_exposed_requests());
    }

    #[test]
    fn fixed_rate_and_format_constraints_filter_candidates() {
        let mut state = stereo_state();
        state.endpoints[0].allowed_rates = vec![48000];
        state.endpoints[0].fixed_rate = 48000;
        state.endpoints[0].fixed_format = "S16LE".into();
        state.endpoints[0].capabilities[0].rates = vec![48000, 96000];
        state.endpoints[0].capabilities[0].formats = strings(&["S16LE", "S24_3LE"]);
        let request = PolicyRequest {
            rate: RatePreference::BestExposed,
            format: FormatPreference::BestExposed,
            ..PolicyRequest::default()
        };
        let recommendation = recommend_device_policy(&state, "card-generic", &request).unwrap();
        assert_eq!(recommendation.output.sample_rate, Some(48000));
        assert_eq!(recommendation.output.format.as_deref(), Some("S16LE"));
    }

    #[test]
    fn missing_optional_capabilities_never_fabricate_rate_or_format() {
        let card = device(
            "card-generic",
            "output:analog-stereo",
            vec![profile(1, "output:analog-stereo", Availability::Yes, 100)],
        );
        let sink = endpoint(
            "sink-generic",
            Direction::Output,
            "card-generic",
            STEREO,
            vec![],
        );
        let state = state(card, vec![sink]);
        let request = PolicyRequest {
            rate: RatePreference::Exact(48000),
            format: FormatPreference::Exact("S24_3LE".into()),
            ..PolicyRequest::default()
        };
        let recommendation = recommend_device_policy(&state, "card-generic", &request).unwrap();
        assert_eq!(recommendation.output.sample_rate, None);
        assert_eq!(recommendation.output.format, None);
        assert_eq!(recommendation.output.rate_status, RequestStatus::NotExposed);
        assert_eq!(recommendation.output.format_status, RequestStatus::NotExposed);
        assert!(!recommendation.output.change_recommended);
    }

    #[test]
    fn s24_is_deferred_until_a_fresh_snapshot_exposes_it_then_readback_is_required() {
        let mut state = stereo_state();
        let request = PolicyRequest {
            format: FormatPreference::Exact("S24_3LE".into()),
            ..PolicyRequest::default()
        };
        let first = recommend_device_policy(&state, "card-generic", &request).unwrap();
        assert_eq!(first.output.format_status, RequestStatus::NotExposed);
        assert_eq!(first.output.format.as_deref(), Some("S16LE"));
        assert!(!first.output.change_recommended);
        assert!(first.output.fallbacks.join(" ").contains("Alternative ALSA-Profile/Routen"));

        // Erst ein frischer Snapshot mit tatsächlicher EnumFormat-Exposition
        // macht aus der externen ALSA-Altset-Evidenz einen wählbaren Kandidaten.
        state.endpoints[0].capabilities.push(capability(
            STEREO,
            &[48000],
            &["S24_3LE"],
        ));
        let second = recommend_device_policy(&state, "card-generic", &request).unwrap();
        assert_eq!(second.output.format_status, RequestStatus::Exposed);
        assert_eq!(second.output.format.as_deref(), Some("S24_3LE"));
        assert_eq!(second.output.sample_rate, Some(48000));
        assert!(second.output.change_recommended);
        assert!(second.requires_user_confirmation());
        assert!(second.requires_readback());
    }

    #[test]
    fn priority_only_breaks_ties_between_equivalent_explicit_profiles() {
        let card = device(
            "card-generic",
            "off",
            vec![
                profile(0, "off", Availability::Yes, 0),
                profile(1, "output:analog-stereo", Availability::Yes, -10),
                profile(2, "output:iec958-stereo", Availability::Yes, 20),
                profile(3, "output:analog-surround-71", Availability::Yes, 10000),
            ],
        );
        let state = state(card, vec![]);
        let request = PolicyRequest {
            output_layout: LayoutPreference::Stereo,
            ..PolicyRequest::default()
        };
        let recommendation = recommend_device_policy(&state, "card-generic", &request).unwrap();
        assert_eq!(
            recommendation.output_profile.recommended.as_deref(),
            Some("output:iec958-stereo")
        );
    }

    #[test]
    fn policy_is_vendor_independent_pure_and_repeatable() {
        let request = PolicyRequest {
            output_layout: LayoutPreference::Stereo,
            rate: RatePreference::Conservative,
            format: FormatPreference::Conservative,
            ..PolicyRequest::default()
        };
        let first_state = stereo_state();
        let mut second_state = stereo_state();
        second_state.devices[0].name = "another-card".into();
        second_state.endpoints[0].name = "another-sink".into();
        second_state.endpoints[0].device_name = "another-card".into();
        let original = first_state.clone();

        let first = recommend_device_policy(&first_state, "card-generic", &request).unwrap();
        let repeated = recommend_device_policy(&first_state, "card-generic", &request).unwrap();
        let second = recommend_device_policy(&second_state, "another-card", &request).unwrap();
        assert_eq!(first_state, original);
        assert_eq!(first, repeated);
        assert_eq!(first.output.layout, second.output.layout);
        assert_eq!(first.output.sample_rate, second.output.sample_rate);
        assert_eq!(first.output.format, second.output.format);
        assert_eq!(first.output.layout_status, second.output.layout_status);
    }

    #[test]
    fn default_keep_current_returns_observed_values_not_an_alternate_candidate() {
        let mut state = stereo_state();
        state.endpoints[0].is_default = true;
        state.endpoints.push(endpoint(
            "sink-alternate",
            Direction::Output,
            "card-generic",
            SURROUND71,
            vec![capability(SURROUND71, &[96000], &["S24_3LE"])],
        ));
        let recommendation = recommend_device_policy(
            &state,
            "card-generic",
            &PolicyRequest::default(),
        )
        .unwrap();
        assert_eq!(recommendation.output.endpoint_name.as_deref(), Some("sink-generic"));
        assert_eq!(recommendation.output.layout, Some(ChannelLayout::Stereo));
        assert_eq!(recommendation.output.sample_rate, Some(48000));
        assert_eq!(recommendation.output.format.as_deref(), Some("S16LE"));
        assert!(!recommendation.has_changes());
    }
}
