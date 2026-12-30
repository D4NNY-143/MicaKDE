use crate::PageId;

#[derive(Clone, Copy, Debug)]
pub struct InfoItem {
    pub title: &'static str,
    pub description: &'static str,
    pub target: Option<PageId>,
    pub glyph: &'static str,
}

const fn item(title: &'static str, description: &'static str) -> InfoItem {
    InfoItem { title, description, target: None, glyph: "@nav" }
}

const fn icon_item(glyph: &'static str, title: &'static str, description: &'static str) -> InfoItem {
    InfoItem { title, description, target: None, glyph }
}

fn system_content(page: PageId) -> Vec<InfoItem> {
    match page {
        // Notifications, Focus, Power, Clipboard, CredentialSetup und NightLight
        // werden live aus preferences::Preferences gerendert (siehe app.rs).
        PageId::Notifications
        | PageId::Focus
        | PageId::Power
        | PageId::Clipboard
        | PageId::CredentialSetup
        | PageId::NightLight => vec![],
        // Storage und Nearby haben eigene Views. Nearby bleibt ehrlich
        // deaktiviert, weil weder die alte App noch diese App eine Bridge hat.
        PageId::Storage | PageId::Nearby => vec![],
        PageId::Multitasking => vec![
            item("Andockfenster", "Fenster nebeneinander anordnen und Andock-Layouts verwenden · Optionen noch nicht angebunden."),
            item("Desktops", "Virtuelle Desktops für getrennte Arbeitsbereiche · Verwaltung noch nicht angebunden."),
            item("Aufgabenwechsel", "Zwischen geöffneten Apps und Fenstern wechseln · Optionen noch nicht angebunden."),
        ],
        PageId::Advanced => vec![
            item("Leistungsoptimierung", "Energie- und Leistungsoptionen für dieses Gerät · Optionen noch nicht angebunden."),
            item("Entwicklerfeatures", "Entwickler- und Diagnoseoptionen · In der zweiten App noch nicht angebunden."),
        ],
        _ => vec![],
    }
}

fn device_content(page: PageId) -> Vec<InfoItem> {
    match page {
        // Mouse und Touchpad werden live aus preferences::Preferences gerendert.
        PageId::Mouse | PageId::Touchpad => vec![],
        // Sound, SoundDevice und VolumeMixer werden live aus audio::AudioState
        // gerendert (siehe app.rs); hier gibt es keine statischen Platzhalter.
        PageId::Sound | PageId::SoundDevice | PageId::VolumeMixer => vec![],
        PageId::Network | PageId::Ethernet => vec![],
        _ => vec![],
    }
}

fn personalization_content(page: PageId) -> Vec<InfoItem> {
    match page {
        // Background und Colors werden live aus preferences::Preferences
        // sowie den installierten Systembildern gerendert.
        PageId::Background | PageId::Colors => vec![],
        PageId::Taskbar => vec![],
        PageId::Themes => vec![
            item("Aktives Design", "Das derzeit verwendete Mica-Design anzeigen · Anzeige noch nicht angebunden."),
            item("Systemschrift", "Schrift für Mica, Titelleisten sowie KDE- und Qt-Apps · Auswahl noch nicht angebunden."),
            item("Symboldesign", "Symbole für Mica sowie KDE- und Qt-Apps · Auswahl noch nicht angebunden."),
            item("Zeigerdesign", "Mauszeiger in allen Apps · Auswahl noch nicht angebunden."),
            item("Zeigergröße", "Größe des Mauszeigers bei 100 % Skalierung · Regelung noch nicht angebunden."),
            item("Eigene Designs", "Eigene Designs verwalten und zurücksetzen · Funktionen noch nicht angebunden."),
        ],
        PageId::DynamicLighting => vec![
            item("Verbundene Geräte", "Beleuchtungsgeräte finden und verwalten · noch nicht angebunden."),
            item("Effekte", "Lichteffekte und Wiedergabe anpassen · noch nicht angebunden."),
            item("App-Einstellungen", "Beleuchtung für einzelne Apps festlegen · noch nicht angebunden."),
        ],
        PageId::LockScreen => vec![
            item("Sperrbildschirmbilder", "Bilder für den Sperrbildschirm auswählen · noch nicht angebunden."),
            item("Apps", "Apps und deren Status auf dem Sperrbildschirm · noch nicht angebunden."),
            item("Animationen", "Animationen beim Sperren und Entsperren · noch nicht angebunden."),
        ],
        PageId::Start => vec![
            item("Angeheftete Apps anzeigen", "Angeheftete Apps über allen Apps anzeigen · Option noch nicht angebunden."),
            item("Verknüpfungen neben dem Power-Knopf", "Einstellungen, Dateien, Dokumente, Downloads, Bilder, Musik, Videos und weitere Orte · Optionen noch nicht angebunden."),
            item("Buchstaben auswählen", "Apps über die Alphabetleiste, Maus, Touchpad oder Tastatur filtern · Optionen noch nicht angebunden."),
            item("Ausgeblendete Apps", "Apps verwalten, die im Startmenü und in der Suche ausgeblendet sind · Verwaltung noch nicht angebunden."),
            item("App-Nutzung merken", "Häufig geöffnete Apps bei gleichen Treffern bevorzugen · Option noch nicht angebunden."),
            item("Verlauf löschen", "Gespeicherte App-Nutzung löschen · Aktion noch nicht angebunden."),
            item("Design", "Darstellung des Startmenüs anpassen · Auswahl noch nicht angebunden."),
        ],
        PageId::ContextMenu => vec![
            item("Menüs", "Einträge für Dateien, Ordner, Apps, Taskleiste und Startmenü verwalten · Verwaltung noch nicht angebunden."),
            item("Von Apps hinzugefügte Einträge", "Erweiterungen von Apps in Datei- und Ordnermenüs anzeigen · Anzeige noch nicht angebunden."),
            item("Alle Einträge wieder anzeigen", "Ausgeblendete Menüeinträge zurückholen · Aktion noch nicht angebunden."),
        ],
        PageId::TimeLanguage => vec![],
        _ => vec![],
    }
}

fn apps_content(page: PageId) -> Vec<InfoItem> {
    match page {
        // InstalledApps, DefaultApps und DefaultApp werden live aus dem
        // apps-Backend gerendert (siehe app.rs); hier gibt es keine
        // statischen Platzhalter mehr.
        PageId::InstalledApps | PageId::DefaultApps | PageId::DefaultApp => vec![],
        // DateTime wird live aus datetime::DateTimeState gerendert (siehe app.rs).
        PageId::DateTime => vec![],
        // Keyboard, KeyboardLayouts und KeyboardTyping werden live aus
        // preferences::Preferences gerendert (siehe app.rs).
        PageId::Keyboard | PageId::KeyboardLayouts | PageId::KeyboardTyping => vec![],
        PageId::KeyboardShortcuts => vec![
            item("Tastenkombinationen", "Eigene Shortcuts anzeigen, bearbeiten und entfernen · Verwaltung noch nicht angebunden."),
            item("Tastenkombination hinzufügen", "App, Befehl, Link oder Datei mit einer Tastenkombination öffnen · Dialog noch nicht angebunden."),
            item("Konflikte prüfen", "Vorhandene Belegungen und gleichzeitige Änderungen berücksichtigen · Prüfung noch nicht angebunden."),
        ],
        _ => vec![],
    }
}

fn misc_content(page: PageId) -> Vec<InfoItem> {
    match page {
        // Gaming wird live aus gaming::GamingState gerendert (siehe app.rs);
        // die alten statischen Platzhalter sind durch echte Lesedaten ersetzt.
        PageId::Gaming => vec![],
        // Accessibility wird live aus preferences::Preferences gerendert.
        PageId::Accessibility => vec![],
        // Virus, Firewall und AdGuard werden live aus privacy::PrivacyState
        // gerendert; hier gibt es keine statischen Inhaltselemente mehr.
        PageId::Virus | PageId::Firewall | PageId::AdGuard => vec![],
        PageId::Updates => vec![],
        PageId::About => vec![
            icon_item("@hwinfo", "Detaillierte Systeminformationen", "Hardware, Treiber und Firmware · externe Anzeige noch nicht angebunden."),
            icon_item("@utilities-system-monitor", "Task-Manager", "Prozesse, Leistung, CPU und Arbeitsspeicher · externe Anzeige noch nicht angebunden."),
        ],
        _ => vec![],
    }
}

pub fn info_items(page: PageId) -> Vec<InfoItem> {
    for items in [
        system_content(page),
        device_content(page),
        personalization_content(page),
        apps_content(page),
        misc_content(page),
    ] {
        if !items.is_empty() {
            return items;
        }
    }
    Vec::new()
}
