# Umgebung – installierbare Mica-Desktop-Konfiguration

Die Mica-Desktop-Umgebung aus diesem Projekt als installierbares Paket:
Theme, Shell, Taskleiste, Startmenü, Dateimanager, GTK/KDE-Einstellungen,
Standard-Apps und Wallpaper. Bereinigt, damit sie auf jedem Rechner
installierbar ist – persönliche Pfade, Zugangsdaten und hardwareabhängige
Einstellungen sind entfernt bzw. durch Platzhalter ersetzt.

Mica-Desktop selbst ist ein eigenständiger Wayland-Desktop (Compositor, Shell,
Dateimanager, Einstellungen) von Brando Giuffrida, lizenziert unter
GPL-3.0-or-later. Aufbau und Bauanleitung stehen im Projekt oben im
Hauptverzeichnis (`README.md`, `bauen.sh`).

## Installation

```sh
git clone https://github.com/D4NNY-143/MicaKDE.git
cd MicaKDE/umgebung
./install.sh
```

Der Installer legt vor dem Überschreiben ein Backup unter
`~/.config/mica-desktop-backup-<Zeitstempel>/` an. Nach dem Einloggen in eine
Mica-Sitzung die Einstellungen einmal öffnen; Mica lädt die Dateien beim Start.

## Was enthalten ist

| Datei | Ziel |
| --- | --- |
| `config/mica/mica.conf` | `~/.config/mica/mica.conf` – Grundsettings (Theme, Nachtlicht, Animationen) |
| `config/mica/gaming.conf` | `~/.config/mica/gaming.conf` – DXVK/MangoHud/Proton-Optionen |
| `config/mica/themes/app-color.conf` | `~/.config/mica/themes/app-color.conf` – Titelleisten in App-Farbe |
| `config/Mica/mica-shell.conf` | `~/.config/Mica/mica-shell.conf` – Shell-Theme, Wallpaper, Startmenü, Taskbar |
| `config/Mica/mica-files.conf` | `~/.config/Mica/mica-files.conf` – Dateimanager-Ansicht |
| `config/gtk-3.0`, `config/gtk-4.0` | GTK-Einstellungen (Fensterknöpfe rechts) |
| `config/kdeglobals`, `katerc`, `konsolerc` | KDE-App-Einstellungen |
| `config/mimeapps.list` | Standard-Apps |
| `config/autostart/wl-clip-persist.desktop` | Zwischenablage-Persistenz |
| `config/MangoHud/MangoHud.conf` | MangoHud-Overlay (GPU/VRAM/CPU/FPS) |
| `wallpapers/fish-oled-dark-4r.jpg` | Wallpaper |

Dazu `system/packages-explicit.txt` mit den explizit installierten Paketen als
Referenz für den Nachbau (nicht Teil der Installation).

## Dienste (ClamAV, UFW, AdGuard Home, MangoHud)

Die Mica-Einstellungen binden Systemdienste ein. Details und Befehle stehen in
`system/dienste/README.md`; das optionale Setup-Skript richtet sie ein:

```sh
sudo ./system/dienste/setup.sh
```

- **ClamAV** (`clamav`): Echtzeitschutz für `/home` über `clamav-daemon` und
  `clamav-clamonacc`; Quarantäne `/root/quarantine`; Signatur-Updates über
  `clamav-freshclam`.
- **UFW** (`ufw`, `ufw-extras`): eingehend DROP, ausgehend ACCEPT, IPv6 an;
  Regeln verwaltet die Firewall-Seite von Mica.
- **AdGuard Home** (manuell, `/opt/AdGuardHome`): DNS-Filter mit
  Cloudflare-DNS-over-TLS als Upstream und den Filtern AdGuard DNS + AdAway.
  Die Zugangsdaten sind **nicht** enthalten und werden einmal in Mica
  eingetragen.
- **MangoHud** (`mangohud`, `lib32-mangohud`): Overlay-Konfiguration, wird von
  `install.sh` nach `~/.config/MangoHud/` kopiert. **ProtonPlus** ist als Paket
  gelistet, hat keine eigene Konfiguration.

## Bewusst nicht enthalten

- **Zugangsdaten** (AdGuard-Panel-Login aus `mica.conf`), Token, Schlüssel.
  Die AdGuard-Einstellungen selbst stehen in `system/dienste/adguard/README.md`.
- **Persönliche Pfade und App-Verknüpfungen**: absolute Pfade sind durch
  `@HOME@`, `@DOWNLOAD@`, `@DOCUMENTS@` usw. ersetzt und werden beim
  Installieren aufgelöst; der Installer fragt die XDG-Ordner ab.
- **Desktop-Icon-Positionen** (`[desktop-positions]`), da sie von den
  vorhandenen Apps abhängen.
- **`outputs.conf`** (Monitore): wird von Mica automatisch erzeugt. Ein Beispiel
  liegt unter `examples/outputs.conf`.
- **Persönliche Autostarts** (z. B. Vibe/LeChat aus `~/Programme`).

## Voraussetzungen

- Mica-Desktop (siehe Projekt), getestet unter CachyOS mit Wayland
- Optional für die Dienste: `clamav`, `ufw`, `mangohud`/`lib32-mangohud`,
  `protonplus` (siehe `system/dienste/`)
- Optional: `wl-clip-persist` für den Autostart-Eintrag
- Optional: KDE-Apps (Kate, Konsole, Dolphin, …) für die gepinnten Startmenü-Einträge

Fehlende Startmenü-/Taskbar-Einträge ignoriert Mica; die Pins lassen sich in den
Einstellungen anpassen.

## Anpassen

- **Wallpaper:** wird nach `~/.local/share/wallpapers/mica/` installiert und in
  `mica-shell.conf` gesetzt.
- **Monitore:** nach dem ersten Login unter Einstellungen → Anzeige einrichten.
- **AdGuard:** falls gewünscht, Zugangsdaten in den Mica-Einstellungen neu eintragen.

## Wallpaper-Hinweis

Das Wallpaper (`wallpapers/fish-oled-dark-4r.jpg`) stammt aus einer externen
Quelle; die Lizenz ist nicht dokumentiert. Es ist als Teil dieser Umgebung
enthalten. Wer das Repo weiterverwendet oder veröffentlicht, sollte es durch
ein freies Wallpaper ersetzen.
