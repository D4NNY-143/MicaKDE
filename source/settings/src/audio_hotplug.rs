//! Entprellte Hotplug-Meldungen aus aufeinanderfolgenden Audio-Snapshots.
//!
//! Diese Integration verändert keine Geräte. Ein unvollständiger oder
//! fehlgeschlagener Snapshot wird weder als Entfernen interpretiert noch
//! ersetzt er den letzten gültigen Stand.

use std::collections::{BTreeMap, BTreeSet};

use super::audio_policy::{
    DeviceKey, EndpointKey, SnapshotDiffError, diff_audio_snapshots,
};
use super::{AudioState, DeviceInfo, EndpointInfo};

/// Mindestzahl aufeinanderfolgender gültiger Snapshots, in denen ein Objekt
/// fehlen muss, bevor es als entfernt gemeldet wird.
pub const REMOVAL_CONFIRMATION_SNAPSHOTS: u8 = 3;

#[derive(Clone, Debug, PartialEq)]
pub enum AudioHotplugEvent {
    DeviceAdded(DeviceInfo),
    DeviceRemoved(DeviceInfo),
    EndpointAdded(EndpointInfo),
    EndpointRemoved(EndpointInfo),
}

impl AudioHotplugEvent {
    pub fn description(&self) -> String {
        match self {
            Self::DeviceAdded(device) => format!("Gerät verbunden: {}", device.description),
            Self::DeviceRemoved(device) => format!("Gerät entfernt: {}", device.description),
            Self::EndpointAdded(endpoint) => {
                format!("Audio-Endpunkt hinzugefügt: {}", endpoint.description)
            }
            Self::EndpointRemoved(endpoint) => {
                format!("Audio-Endpunkt entfernt: {}", endpoint.description)
            }
        }
    }

    pub fn is_removal(&self) -> bool {
        matches!(
            self,
            Self::DeviceRemoved(_) | Self::EndpointRemoved(_)
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioHotplugUpdate {
    pub events: Vec<AudioHotplugEvent>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
struct PendingDevice {
    device: DeviceInfo,
    missing_snapshots: u8,
}

#[derive(Clone, Debug)]
struct PendingEndpoint {
    endpoint: EndpointInfo,
    missing_snapshots: u8,
}

/// Zustand für den Polling-Loop. `previous` ist ausschließlich der letzte
/// erfolgreich gelesene Snapshot; Ladefehler lassen ihn unverändert.
#[derive(Debug, Default)]
pub struct AudioHotplugTracker {
    previous: Option<AudioState>,
    pending_devices: BTreeMap<DeviceKey, PendingDevice>,
    pending_endpoints: BTreeMap<EndpointKey, PendingEndpoint>,
}

impl AudioHotplugTracker {
    pub fn reset(&mut self) {
        self.previous = None;
        self.pending_devices.clear();
        self.pending_endpoints.clear();
    }

    pub fn has_previous(&self) -> bool {
        self.previous.is_some()
    }

    /// Verarbeitet genau einen frisch und vollständig gelesenen Snapshot.
    /// Hinzufügungen erscheinen sofort; Entfernungen erst nach drei gültigen
    /// aufeinanderfolgenden Snapshots ohne das jeweilige stabile Objekt.
    pub fn observe(
        &mut self,
        after: &AudioState,
    ) -> Result<AudioHotplugUpdate, SnapshotDiffError> {
        if !after.available {
            return Err(SnapshotDiffError::AfterUnavailable);
        }
        let Some(before) = self.previous.as_ref() else {
            self.previous = Some(after.clone());
            return Ok(AudioHotplugUpdate::default());
        };
        let diff = diff_audio_snapshots(before, after)?;
        let mut update = AudioHotplugUpdate {
            warnings: diff.warnings,
            ..AudioHotplugUpdate::default()
        };

        let old_devices = std::mem::take(&mut self.pending_devices);
        let mut reconnected_devices = BTreeSet::new();
        for (key, mut pending) in old_devices {
            let present = after
                .devices
                .iter()
                .any(|device| device.stable_key().as_ref() == Some(&key));
            if present {
                reconnected_devices.insert(key);
                continue;
            }
            pending.missing_snapshots = pending.missing_snapshots.saturating_add(1);
            if pending.missing_snapshots >= REMOVAL_CONFIRMATION_SNAPSHOTS {
                update
                    .events
                    .push(AudioHotplugEvent::DeviceRemoved(pending.device));
            } else {
                self.pending_devices.insert(key, pending);
            }
        }
        for device in diff.removed_devices {
            let Some(key) = device.stable_key() else {
                continue;
            };
            self.pending_devices
                .entry(key)
                .or_insert(PendingDevice {
                    device,
                    missing_snapshots: 1,
                });
        }
        for device in diff.added_devices {
            let Some(key) = device.stable_key() else {
                continue;
            };
            if !reconnected_devices.contains(&key) {
                update.events.push(AudioHotplugEvent::DeviceAdded(device));
            }
        }

        let old_endpoints = std::mem::take(&mut self.pending_endpoints);
        let mut reconnected_endpoints = BTreeSet::new();
        for (key, mut pending) in old_endpoints {
            let present = after
                .endpoints
                .iter()
                .any(|endpoint| endpoint.stable_key().as_ref() == Some(&key));
            if present {
                reconnected_endpoints.insert(key);
                continue;
            }
            pending.missing_snapshots = pending.missing_snapshots.saturating_add(1);
            if pending.missing_snapshots >= REMOVAL_CONFIRMATION_SNAPSHOTS {
                update
                    .events
                    .push(AudioHotplugEvent::EndpointRemoved(pending.endpoint));
            } else {
                self.pending_endpoints.insert(key, pending);
            }
        }
        for endpoint in diff.removed_endpoints {
            let Some(key) = endpoint.stable_key() else {
                continue;
            };
            self.pending_endpoints
                .entry(key)
                .or_insert(PendingEndpoint {
                    endpoint,
                    missing_snapshots: 1,
                });
        }
        for endpoint in diff.added_endpoints {
            let Some(key) = endpoint.stable_key() else {
                continue;
            };
            if !reconnected_endpoints.contains(&key) {
                update
                    .events
                    .push(AudioHotplugEvent::EndpointAdded(endpoint));
            }
        }

        self.previous = Some(after.clone());
        Ok(update)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::Direction;

    fn device(name: &str, id: u64) -> DeviceInfo {
        DeviceInfo {
            id,
            name: name.into(),
            description: format!("Description {name}"),
            ..DeviceInfo::default()
        }
    }

    fn endpoint(name: &str, id: u64) -> EndpointInfo {
        EndpointInfo {
            id,
            name: name.into(),
            description: format!("Description {name}"),
            direction: Direction::Output,
            ..EndpointInfo::default()
        }
    }

    fn state(devices: Vec<DeviceInfo>, endpoints: Vec<EndpointInfo>) -> AudioState {
        AudioState {
            available: true,
            defaults_known: true,
            devices,
            endpoints,
            ..AudioState::default()
        }
    }

    #[test]
    fn initial_snapshot_is_a_baseline_not_a_mass_addition() {
        let mut tracker = AudioHotplugTracker::default();
        let update = tracker
            .observe(&state(vec![device("card-a", 1)], vec![endpoint("sink-a", 2)]))
            .unwrap();
        assert!(update.events.is_empty());
        assert!(tracker.has_previous());
    }

    #[test]
    fn runtime_id_changes_are_not_hotplug_events() {
        let mut tracker = AudioHotplugTracker::default();
        tracker
            .observe(&state(vec![device("card-a", 1)], vec![endpoint("sink-a", 2)]))
            .unwrap();
        let update = tracker
            .observe(&state(vec![device("card-a", 91)], vec![endpoint("sink-a", 92)]))
            .unwrap();
        assert!(update.events.is_empty(), "{:?}", update.events);
    }

    #[test]
    fn additions_are_immediate_and_removals_need_three_valid_snapshots() {
        let mut tracker = AudioHotplugTracker::default();
        tracker.observe(&state(vec![], vec![])).unwrap();
        let added = tracker
            .observe(&state(vec![device("card-a", 1)], vec![endpoint("sink-a", 2)]))
            .unwrap();
        assert_eq!(added.events.len(), 2);
        assert!(added.events.iter().all(|event| !event.is_removal()));

        let empty = state(vec![], vec![]);
        assert!(tracker.observe(&empty).unwrap().events.is_empty());
        assert!(tracker.observe(&empty).unwrap().events.is_empty());
        let removed = tracker.observe(&empty).unwrap();
        assert_eq!(removed.events.len(), 2);
        assert!(removed.events.iter().all(AudioHotplugEvent::is_removal));
    }

    #[test]
    fn failed_reload_preserves_baseline_and_does_not_advance_removal_debounce() {
        let mut tracker = AudioHotplugTracker::default();
        let present = state(vec![device("card-a", 1)], vec![]);
        tracker.observe(&present).unwrap();
        let empty = state(vec![], vec![]);
        tracker.observe(&empty).unwrap();
        tracker.observe(&empty).unwrap();

        let unavailable = AudioState {
            available: false,
            errors: vec!["read failed".into()],
            ..AudioState::default()
        };
        assert_eq!(
            tracker.observe(&unavailable),
            Err(SnapshotDiffError::AfterUnavailable)
        );
        // Das ist erst der dritte gültige fehlende Snapshot; der Fehlversuch
        // dazwischen zählt nicht mit.
        assert_eq!(tracker.observe(&empty).unwrap().events.len(), 1);
        assert!(tracker.observe(&empty).unwrap().events.is_empty());
    }

    #[test]
    fn brief_disconnect_is_cancelled_without_remove_add_pair() {
        let mut tracker = AudioHotplugTracker::default();
        let present = state(vec![device("card-a", 1)], vec![]);
        tracker.observe(&present).unwrap();
        let empty = state(vec![], vec![]);
        tracker.observe(&empty).unwrap();
        tracker.observe(&empty).unwrap();
        let reconnected = tracker.observe(&present).unwrap();
        assert!(reconnected.events.is_empty(), "{:?}", reconnected.events);
        assert!(tracker.observe(&present).unwrap().events.is_empty());
    }

    #[test]
    fn reset_prevents_stale_tasks_from_reporting_old_removals() {
        let mut tracker = AudioHotplugTracker::default();
        tracker
            .observe(&state(vec![device("card-a", 1)], vec![]))
            .unwrap();
        tracker.observe(&state(vec![], vec![])).unwrap();
        tracker.reset();
        let baseline = tracker.observe(&state(vec![], vec![])).unwrap();
        assert!(baseline.events.is_empty());
    }
}
