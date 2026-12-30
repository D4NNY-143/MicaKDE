#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PageId {
    System,
    Display,
    NightLight,
    Sound,
    SoundDevice,
    VolumeMixer,
    Notifications,
    Focus,
    Power,
    Storage,
    CredentialSetup,
    Nearby,
    Multitasking,
    Advanced,
    Bluetooth,
    BluetoothDevices,
    Mouse,
    Touchpad,
    Network,
    Ethernet,
    Personalization,
    Background,
    Colors,
    Taskbar,
    Themes,
    DynamicLighting,
    LockScreen,
    Start,
    ContextMenu,
    Apps,
    InstalledApps,
    DefaultApps,
    DefaultApp,
    Accounts,
    TimeLanguage,
    DateTime,
    Keyboard,
    KeyboardLayouts,
    KeyboardTyping,
    KeyboardShortcuts,
    Gaming,
    Accessibility,
    Clipboard,
    Privacy,
    Virus,
    Firewall,
    AdGuard,
    Updates,
    About,
}

pub const LAYOUT_NOTE: &str = "Nur Layout – noch nicht mit dem System verbunden.";

impl PageId {
    pub const NAV: &'static [PageId] = &[
        Self::System,
        Self::Bluetooth,
        Self::Network,
        Self::Personalization,
        Self::Apps,
        Self::Accounts,
        Self::TimeLanguage,
        Self::Gaming,
        Self::Accessibility,
        Self::Privacy,
        Self::Updates,
    ];

    pub const ALL: &'static [PageId] = &[
        Self::System,
        Self::Display,
        Self::NightLight,
        Self::Sound,
        Self::SoundDevice,
        Self::VolumeMixer,
        Self::Notifications,
        Self::Focus,
        Self::Power,
        Self::Storage,
        Self::CredentialSetup,
        Self::Nearby,
        Self::Multitasking,
        Self::Advanced,
        Self::Clipboard,
        Self::About,
        Self::Bluetooth,
        Self::BluetoothDevices,
        Self::Mouse,
        Self::Touchpad,
        Self::Network,
        Self::Ethernet,
        Self::Personalization,
        Self::Background,
        Self::Colors,
        Self::Taskbar,
        Self::Themes,
        Self::DynamicLighting,
        Self::LockScreen,
        Self::Start,
        Self::ContextMenu,
        Self::Apps,
        Self::InstalledApps,
        Self::DefaultApps,
        Self::DefaultApp,
        Self::Accounts,
        Self::TimeLanguage,
        Self::DateTime,
        Self::Keyboard,
        Self::KeyboardLayouts,
        Self::KeyboardTyping,
        Self::KeyboardShortcuts,
        Self::Gaming,
        Self::Accessibility,
        Self::Privacy,
        Self::Virus,
        Self::Firewall,
        Self::AdGuard,
        Self::Updates,
    ];

    pub fn nav_pages() -> impl Iterator<Item = PageId> {
        Self::NAV.iter().copied()
    }

    pub fn children(page: PageId) -> impl Iterator<Item = PageId> {
        Self::ALL
            .iter()
            .copied()
            .filter(move |candidate| (*candidate).parent() == Some(page))
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Display => "Anzeige",
            Self::NightLight => "Nachtlicht",
            Self::Sound => "Sound",
            Self::SoundDevice => "Soundgeräte",
            Self::VolumeMixer => "Lautstärkemixer",
            Self::Notifications => "Benachrichtigungen",
            Self::Focus => "Fokus",
            Self::Power => "Leistung und Akku",
            Self::Storage => "Speicher",
            Self::CredentialSetup => "Passwortspeicher",
            Self::Nearby => "In der Nähe freigeben",
            Self::Multitasking => "Multitasking",
            Self::Advanced => "Erweitert",
            Self::Bluetooth => "Bluetooth und Geräte",
            Self::BluetoothDevices => "Geräte",
            Self::Mouse => "Maus",
            Self::Touchpad => "Touchpad",
            Self::Network => "Netzwerk und Internet",
            Self::Ethernet => "Ethernet",
            Self::Personalization => "Personalisierung",
            Self::Background => "Hintergrund",
            Self::Colors => "Farben",
            Self::Taskbar => "Taskleiste",
            Self::Themes => "Designs",
            Self::DynamicLighting => "Dynamische Beleuchtung",
            Self::LockScreen => "Sperrbildschirm",
            Self::Start => "Start",
            Self::ContextMenu => "Kontextmenüs",
            Self::Apps => "Apps",
            Self::InstalledApps => "Installierte Apps",
            Self::DefaultApps => "Standard-Apps",
            Self::DefaultApp => "App-Details",
            Self::Accounts => "Konten",
            Self::TimeLanguage => "Zeit und Sprache",
            Self::DateTime => "Datum und Uhrzeit",
            Self::Keyboard => "Tastatur",
            Self::KeyboardLayouts => "Tastaturlayouts",
            Self::KeyboardTyping => "Tasteingabe",
            Self::KeyboardShortcuts => "Tastenkombinationen",
            Self::Gaming => "Spielen",
            Self::Accessibility => "Barrierefreiheit",
            Self::Clipboard => "Zwischenablage",
            Self::Privacy => "Datenschutz und Sicherheit",
            Self::Virus => "Viren- und Bedrohungsschutz",
            Self::Firewall => "Firewall und Netzwerkschutz",
            Self::AdGuard => "AdGuard Home",
            Self::Updates => "Updates",
            Self::About => "Über",
        }
    }

    /// Der Seitenkopf über dem Inhalt. Die Übersichtsseite heißt hier wie in
    /// der alten App "Sicherheit auf einen Blick", während Navigation,
    /// Seitenleiste und Suche `title()` ("Datenschutz und Sicherheit")
    /// behalten. Auch die Brotkrumen der Unterseiten nutzen diesen Kopf.
    pub fn heading(self) -> &'static str {
        match self {
            Self::Privacy => "Sicherheit auf einen Blick",
            Self::SoundDevice => "Eigenschaften",
            _ => self.title(),
        }
    }

    pub fn parent(self) -> Option<PageId> {
        match self {
            Self::System
            | Self::Bluetooth
            | Self::Network
            | Self::Personalization
            | Self::Apps
            | Self::Accounts
            | Self::TimeLanguage
            | Self::Gaming
            | Self::Accessibility
            | Self::Privacy
            | Self::Updates => None,
            Self::About => Some(Self::System),
            Self::NightLight => Some(Self::Display),
            Self::SoundDevice | Self::VolumeMixer => Some(Self::Sound),
            Self::Display
            | Self::Sound
            | Self::Notifications
            | Self::Focus
            | Self::Power
            | Self::Storage
            | Self::CredentialSetup
            | Self::Nearby
            | Self::Multitasking
            | Self::Advanced
            | Self::Clipboard => Some(Self::System),
            Self::BluetoothDevices | Self::Mouse | Self::Touchpad => Some(Self::Bluetooth),
            Self::Ethernet => Some(Self::Network),
            Self::Background
            | Self::Colors
            | Self::Taskbar
            | Self::Themes
            | Self::DynamicLighting
            | Self::LockScreen
            | Self::Start
            | Self::ContextMenu => Some(Self::Personalization),
            Self::DefaultApp => Some(Self::DefaultApps),
            Self::InstalledApps | Self::DefaultApps => Some(Self::Apps),
            Self::DateTime | Self::Keyboard => Some(Self::TimeLanguage),
            Self::KeyboardLayouts | Self::KeyboardTyping | Self::KeyboardShortcuts => Some(Self::Keyboard),
            Self::Virus | Self::Firewall | Self::AdGuard => Some(Self::Privacy),
        }
    }

    /// Maps the page ids accepted by the old `mica-settings --page` (the
    /// shell, session helper and desktop files use them) to this app's pages.
    pub fn from_cli(name: &str) -> Option<PageId> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "home" | "system" => Self::System,
            "display" => Self::Display,
            "night-light" | "nightlight" => Self::NightLight,
            "sound" => Self::Sound,
            "sound-device" => Self::SoundDevice,
            "volume-mixer" => Self::VolumeMixer,
            "notifications" => Self::Notifications,
            "focus" => Self::Focus,
            "power" => Self::Power,
            "storage" => Self::Storage,
            "credential-setup" => Self::CredentialSetup,
            "nearby" | "nearby-sharing" => Self::Nearby,
            "multitasking" => Self::Multitasking,
            "advanced" => Self::Advanced,
            "bluetooth" => Self::Bluetooth,
            "bluetooth-devices" => Self::BluetoothDevices,
            "mouse" => Self::Mouse,
            "touchpad" => Self::Touchpad,
            "network" => Self::Network,
            "ethernet" => Self::Ethernet,
            "personalization" => Self::Personalization,
            "background" => Self::Background,
            "colors" => Self::Colors,
            "taskbar" => Self::Taskbar,
            "themes" => Self::Themes,
            "dynamic-lighting" => Self::DynamicLighting,
            "lock-screen" => Self::LockScreen,
            "start" => Self::Start,
            "context-menu" => Self::ContextMenu,
            "apps" => Self::Apps,
            "installed-apps" => Self::InstalledApps,
            "default-apps" => Self::DefaultApps,
            "default-app" => Self::DefaultApp,
            "accounts" => Self::Accounts,
            "time-language" => Self::TimeLanguage,
            "datetime" => Self::DateTime,
            "keyboard" => Self::Keyboard,
            "keyboard-layouts" => Self::KeyboardLayouts,
            "keyboard-typing" => Self::KeyboardTyping,
            "keyboard-shortcuts" => Self::KeyboardShortcuts,
            "gaming" => Self::Gaming,
            "accessibility" => Self::Accessibility,
            "clipboard" => Self::Clipboard,
            "privacy" => Self::Privacy,
            "virus" => Self::Virus,
            "firewall" => Self::Firewall,
            "adguard" => Self::AdGuard,
            "updates" => Self::Updates,
            "about" => Self::About,
            _ => return None,
        })
    }

    pub fn section(mut self) -> PageId {
        while let Some(parent) = self.parent() {
            self = parent;
        }
        self
    }

    /// None for modules with a real bridge in this app. Other modules say so in the UI.
    pub fn module_note(self) -> Option<&'static str> {
        match self {
            Self::Display => None,
            Self::Gaming => Some("MangoHud, Steam, Proton-Quellen, installierte Builds und Startoptionen werden lokal nur lesend angezeigt. Installation, Aktualisierung, Übernahme, Standardwahl, Kopieren und das Speichern der Schalter sind nicht angebunden."),
            Self::Clipboard => Some("Verlauf und Löschen sind über den preferences-Backend angebunden. Die Bildschirmaufnahme (Snipping Tool) ist in der zweiten App noch nicht angebunden."),
            Self::CredentialSetup => Some("Die Backend-Auswahl ist angebunden und zeigt den konfigurierten Stand aus mica.conf. Der Laufzeitstatus des Passwortspeichers und die Installationsprüfung (gnome-keyring, ksecretd) sind noch nicht angebunden."),
            Self::KeyboardTyping => Some("Wiederholungsverzögerung und Wiederholrate sind angebunden. Feststelltaste, Compose-Taste, untere linke Tasten, Ziffernblock, Num-Lock beim Start, Caps-Lock-Anzeige und Start mit der Super-Taste sind noch nicht angebunden."),
            Self::System
            | Self::Accounts
            | Self::Bluetooth
            | Self::BluetoothDevices
            | Self::NightLight
            | Self::Personalization
            | Self::Background
            | Self::Colors
            | Self::Sound
            | Self::SoundDevice
            | Self::VolumeMixer
            | Self::Power
            | Self::Storage
            | Self::Nearby
            | Self::Notifications
            | Self::Focus
            | Self::Mouse
            | Self::Touchpad
            | Self::Accessibility
            | Self::Taskbar
            | Self::TimeLanguage
            | Self::DateTime
            | Self::Keyboard
            | Self::KeyboardLayouts
            | Self::Network
            | Self::Ethernet
            | Self::Privacy
            | Self::Virus
            | Self::Firewall
            | Self::AdGuard
            | Self::Updates
            | Self::About
            // Installierte Apps, Standard-Apps und App-Details werden live aus
            // apps.rs gerendert; die verbleibenden Einschränkungen (kein
            // Deinstallations-Executor, keine Schreibzugriffe auf
            // mimeapps.list) stehen neutral auf den Seiten selbst.
            | Self::InstalledApps
            | Self::DefaultApps
            | Self::DefaultApp => None,
            _ => Some(LAYOUT_NOTE),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Card {
    pub target: PageId,
    pub title: &'static str,
    pub description: &'static str,
    pub glyph: &'static str,
    pub keywords: &'static str,
}

const SYSTEM_CARDS: &[Card] = &[
    Card { target: PageId::Display, title: "Anzeige", description: "Monitore, Helligkeit, Nachtmodus, Anzeigeprofil", glyph: "\u{e7f4}", keywords: "display anzeige monitor helligkeit auflösung skalierung nachtlicht" },
    Card { target: PageId::Sound, title: "Sound", description: "Lautstärkepegel, Ausgabe, Eingabe, Audiogeräte", glyph: "\u{e767}", keywords: "audio lautstärke lautsprecher mikrofon ausgabe eingabe" },
    Card { target: PageId::Notifications, title: "Benachrichtigungen", description: "Benachrichtigungen von Apps und vom System, bitte nicht stören", glyph: "\u{ea8f}", keywords: "notifications bitte nicht stören dnd banner" },
    Card { target: PageId::Focus, title: "Fokus", description: "Ablenkungen verringern", glyph: "@focus", keywords: "fokus konzentration fokus-sitzung" },
    Card { target: PageId::Power, title: "Leistung und Akku", description: "Bildschirm und Ruhezustand, Energiemodus", glyph: "\u{e7e8}", keywords: "power energie akku energieprofil performance energiesparen" },
    Card { target: PageId::Storage, title: "Speicher", description: "Speicherplatz, Laufwerke, Konfigurationsregeln", glyph: "\u{eda2}", keywords: "storage ssd festplatte laufwerk speicherplatz" },
    Card { target: PageId::CredentialSetup, title: "Passwortspeicher", description: "Wo Apps wie Discord ihre Anmeldungen speichern", glyph: "\u{e8d7}", keywords: "passwortspeicher keyring kwallet zugangsdaten anmeldung" },
    Card { target: PageId::Nearby, title: "In der Nähe freigeben", description: "Erkennbarkeit, Speicherort der empfangenen Dateien", glyph: "\u{e72d}", keywords: "nearby sharing freigabe geräte dateien" },
];

// Kept searchable without adding non-reference cards to the System page.
const EXTRA_CARDS: &[Card] = &[
    Card { target: PageId::About, title: "Über", description: "Geräte- und Systeminformationen", glyph: "@help-about", keywords: "about system information gerät system" },
    Card { target: PageId::Clipboard, title: "Zwischenablage", description: "Zwischenablage-Verlauf, Löschaktionen und Bildschirmaufnahme.", glyph: "@edit-paste", keywords: "clipboard zwischenablage verlauf bildschirmaufnahme" },
];

const DISPLAY_CARDS: &[Card] = &[
    Card { target: PageId::NightLight, title: "Nachtlicht", description: "Wärmere Farben für die Abend- und Nachtstunden", glyph: "@nav", keywords: "nachtlicht blau licht filter farbtemperatur" },
    Card { target: PageId::Background, title: "Hintergrund", description: "Bild, Farbe und Diashow für den Desktop", glyph: "@nav", keywords: "hintergrund wallpaper bild farbe diashow" },
];

const SOUND_CARDS: &[Card] = &[
    Card { target: PageId::SoundDevice, title: "Soundgeräte", description: "Ausgabe, Eingabe und Eigenschaften der Soundgeräte", glyph: "@nav", keywords: "sound geräte ausgabe eingabe lautstärke format" },
    Card { target: PageId::VolumeMixer, title: "Lautstärkemixer", description: "Lautstärke und Ausgabegeräte der einzelnen Apps", glyph: "@nav", keywords: "lautstärkemixer apps strom ausgabegerät" },
];

const BLUETOOTH_CARDS: &[Card] = &[
    Card { target: PageId::Mouse, title: "Maus", description: "Tasten, Zeigergeschwindigkeit, Scrollen", glyph: "@input-mouse", keywords: "maus zeiger scrollen tasten" },
    Card { target: PageId::Touchpad, title: "Touchpad", description: "Tippen, Gesten, Scrollrichtung", glyph: "@input-touchpad", keywords: "touchpad gesten scrollen tippen" },
    Card { target: PageId::Sound, title: "Sound", description: "Ausgabegeräte und Klang verbundener Geräte", glyph: "@audio-speakers", keywords: "sound audio ausgabe bluetooth geräte" },
];

const NETWORK_CARDS: &[Card] = &[
    Card { target: PageId::Ethernet, title: "Ethernet", description: "Kabelgebundene Verbindung und Adapterdetails", glyph: "@nav", keywords: "ethernet kabel netzwerk adapter ip dns" },
];

const PERSONALIZATION_CARDS: &[Card] = &[
    Card { target: PageId::Background, title: "Hintergrund", description: "Hintergrundbild, Farbe und Diashow für den Desktop", glyph: "\u{e8b9}", keywords: "hintergrund wallpaper bild farbe diashow" },
    Card { target: PageId::Colors, title: "Farben", description: "Akzentfarbe, Transparenzeffekte und Farbmodus", glyph: "\u{e790}", keywords: "farben akzent farbmodus hell dunkel" },
    Card { target: PageId::Keyboard, title: "Texteingabe", description: "Bildschirmtastatur, Spracheingabe, Emojis und Eingabemethoden", glyph: "\u{e765}", keywords: "texteingabe tastatur sprache emoji eingabe" },
    Card { target: PageId::Taskbar, title: "Taskleiste", description: "Verhalten der Taskleiste und angeheftete Systemelemente", glyph: "\u{e7c4}", keywords: "taskleiste ausrichtung elemente" },
];

const APPS_CARDS: &[Card] = &[
    Card { target: PageId::InstalledApps, title: "Installierte Apps", description: "Apps deinstallieren und suchen", glyph: "\u{f2c7}", keywords: "apps installierte deinstallieren suchen" },
    Card { target: PageId::DefaultApps, title: "Standard-Apps", description: "Apps für Webseiten, E-Mails, Musik, Fotos und andere Dateien", glyph: "\u{e71d}", keywords: "standard apps browser mail dateitypen" },
];

const TIME_CARDS: &[Card] = &[
    Card { target: PageId::DateTime, title: "Datum und Uhrzeit", description: "Zeitzone und automatische Uhrzeiteinstellungen", glyph: "@nav", keywords: "datum uhrzeit zeitzone ntp" },
    Card { target: PageId::Keyboard, title: "Tastatur", description: "Tastaturlayouts und Tastenwiederholung", glyph: "@nav", keywords: "tastatur layout wiederholung" },
];

const KEYBOARD_CARDS: &[Card] = &[
    Card { target: PageId::KeyboardLayouts, title: "Tastaturlayouts", description: "Installierte Layouts hinzufügen, anzeigen und sortieren", glyph: "@nav", keywords: "tastaturlayouts layout sprache tastatur" },
    Card { target: PageId::KeyboardTyping, title: "Tasteingabe", description: "Wiederholungsverzögerung und Wiederholrate", glyph: "@nav", keywords: "tasteingabe wiederholrate verzögerung" },
];

const PRIVACY_CARDS: &[Card] = &[
    Card { target: PageId::Virus, title: "Viren- und Bedrohungsschutz", description: "ClamAV, Echtzeitschutz und manuelle Scans", glyph: "\u{ea18}", keywords: "viren clamav scanner bedrohung" },
    Card { target: PageId::Firewall, title: "Firewall und Netzwerkschutz", description: "UFW-Status und Firewall-Regeln", glyph: "\u{e701}", keywords: "firewall ufw netzwerk regeln" },
    Card { target: PageId::AdGuard, title: "AdGuard Home", description: "DNS-Filter und Filterlisten", glyph: "\u{ea18}", keywords: "adguard dns filter werbung tracker" },
];

fn card_groups() -> [&'static [Card]; 9] {
    [
        SYSTEM_CARDS,
        DISPLAY_CARDS,
        SOUND_CARDS,
        BLUETOOTH_CARDS,
        NETWORK_CARDS,
        PERSONALIZATION_CARDS,
        APPS_CARDS,
        TIME_CARDS,
        KEYBOARD_CARDS,
    ]
}

pub fn cards(page: PageId) -> &'static [Card] {
    match page {
        PageId::System => SYSTEM_CARDS,
        PageId::Display => DISPLAY_CARDS,
        PageId::Sound => SOUND_CARDS,
        PageId::Bluetooth => &[],
        PageId::Network => &[],
        PageId::Personalization => PERSONALIZATION_CARDS,
        PageId::Apps => APPS_CARDS,
        PageId::TimeLanguage => TIME_CARDS,
        PageId::Keyboard => KEYBOARD_CARDS,
        // Die Sicherheitsübersicht rendert ihre Kacheln live aus PrivacyState;
        // PRIVACY_CARDS bleibt nur über all_cards() für die Suche erhalten.
        PageId::Privacy => &[],
        _ => &[],
    }
}

pub fn all_cards() -> impl Iterator<Item = &'static Card> {
    card_groups()
        .into_iter()
        .flatten()
        .chain(PRIVACY_CARDS.iter())
        .chain(EXTRA_CARDS.iter())
}

pub fn detail_description(page: PageId) -> &'static str {
    match page {
        PageId::Display => "",
        PageId::NightLight => "",
        PageId::Sound | PageId::SoundDevice | PageId::VolumeMixer => "",
        PageId::Power => "Bildschirm ausschalten, beim Ausschalten sperren und das aktive UPower-Energieprofil.",
        PageId::CredentialSetup => "GNOME Keyring oder KWallet auswählen; angezeigt wird der konfigurierte Stand des zentralen Passwortspeichers.",
        PageId::Clipboard => "Zwischenablage-Verlauf und Löschaktion über den Mica-Dienst.",
        PageId::Bluetooth => "",
        PageId::BluetoothDevices => "",
        PageId::DynamicLighting => "Verbundene Geräte, Effekte und App-Einstellungen · In der zweiten App noch nicht angebunden.",
        PageId::LockScreen => "Sperrbildschirmbilder, Apps und Animationen · In der zweiten App noch nicht angebunden.",
        PageId::Network | PageId::Ethernet => "",
        PageId::Keyboard => "Tastaturlayouts und Tastenwiederholung, gelesen aus der Mica-Konfiguration.",
        PageId::KeyboardLayouts => "Installierte Tastaturlayouts anzeigen, sortieren, entfernen und hinzufügen.",
        PageId::KeyboardTyping => "Wiederholungsverzögerung, Wiederholrate und ein Testfeld für die Tastenwiederholung.",
        PageId::KeyboardShortcuts => "Eigene Tastenkombinationen anzeigen und verwalten.",
        PageId::DefaultApp => "",
        PageId::Accounts => "",
        PageId::Privacy => "",
        PageId::About => "Live-Geräte- und Systeminformationen aus dem System und dem Mica-Compositor.",
        _ => "",
    }
}
