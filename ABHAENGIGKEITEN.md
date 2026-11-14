# Abhängigkeiten

Stand: 14. November 2026, CachyOS/Arch. Alle Versionen sind die, mit denen
gebaut und getestet wurde. Namen sind Arch-Pakete; auf anderen Distributionen
heißen sie ähnlich (Fedora/Ubuntu in Klammern, wo es hilft).

## 1. Zum Bauen

| Paket | Version | Wofür |
|---|---|---|
| `cmake` | 4.5.0-1.1 | Bauen (≥ 3.22) |
| `ninja` | 1.13.2-3.1 | Bauen |
| `gcc` | 16.2.1-… | C17/C++20 |
| `pkgconf` | 3.0.10-1.1 | `pkg-config` |
| `wayland-protocols` | 1.50-1 | Protokolle (≥ 1.37) |
| `wayland` | 1.26.0-1.1 | Wayland-Client |
| `qt6-base` | 6.12.0-5.1 | Qt Core/Gui/Widgets/DBus/Network |
| `qt6-declarative` | 6.12.0-4.1 | Qt Quick/QML |
| `qt6-svg` | 6.12.0-1.1 | SVG (Symbole, Bilder) |
| `qt6-tools` | 6.12.0-1.1 | `lupdate`/`lrelease` (Übersetzungen) |
| `qt6-wayland` | 6.12.0-1.1 | Wayland-Integration |
| `layer-shell-qt` | 6.8.2-1.1 | Panel-Fenster (Shell) |
| `wlroots0.20` | 0.20.2-1.1 | nur mit `VELA_BUILD_COMPOSITOR=ON` |
| `git` | 2.56.1-1.1 | Quellen holen, `vela-update` |

Bauen ohne Compositor und ohne Testwerkzeuge:

```bash
cmake -G Ninja -B build \
  -DVELA_BUILD_COMPOSITOR=OFF -DVELA_BUILD_TOOLS=OFF \
  -DVELA_BUILD_REPORT=OFF -DVELA_BUILD_POLKIT=OFF \
  -DVELA_BUILD_SHELL=ON -DCMAKE_BUILD_TYPE=Release
ninja -C build mica-settings mica-shell mica-files mica-lock
```

## 2. Laufzeit — was die Einstellungen-App selbst braucht

| Paket | Version | Wofür |
|---|---|---|
| `qt6-base` | 6.12.0-5.1 | Qt, D-Bus, Netzwerk |
| `qt6-declarative` | 6.12.0-4.1 | die Oberfläche (QML) |
| `qt6-svg` | 6.12.0-1.1 | Symbole |
| `qt6-wayland` | 6.12.0-1.1 | Wayland-Fenster |
| `pam` | 1.7.3-1.1 | Benutzerkonten (Konten-Seite) |
| `polkit` | 128-1.1 | Rechteabfrage (pkexec) |
| `hicolor-icon-theme` | 0.18-1 | Symbole |
| `breeze-icons` | 6.31.0-1.1 | Symbolthema |
| `python` | 3.14.10-2 | Hilfsskripte von Mica |
| `xorg-xwayland` | 24.1.15-1 | X11-Programme |
| `curl` | 8.23.0-2.1 | Spiele-Seite: Proton-Builds und ihre Prüfsummen holen |
| `tar` | 1.35-5 | Spiele-Seite: die geladenen Proton-Archive entpacken |
| `konsole` | 26.08.3-1.1 | Terminal (Deinstallieren, Updates) |
| `xdg-desktop-portal` | 1.22.1-2.1 | Dateidialoge, Bildschirmfreigabe |
| `xdg-desktop-portal-gtk` | 1.15.3-2.1 | dieselbe, GTK-Seite |
| `xdg-desktop-portal-wlr` | 0.8.4-1.1 | Bildschirmfreigabe unter Wayland |
| `pacman-contrib` | 1.13.1-1.2 | `paccache` fuer die Paket-Cache-Bereinigung der Update-Seite (ohne es raeumt pacman -Sc) |
| `ffmpeg` (**geteilte Bibliotheken, voller Codec-Umfang**) | 2:9.0.2-3 | Datei-Manager, zwei Dinge: (1) die **Miniaturbilder von Videos** — der Datei-Manager ruft dafür das `ffmpeg`-**Programm** auf (erstes Bild → PNG); (2) die **geteilten ffmpeg-Bibliotheken** (`libavcodec.so.63`, `libavformat.so.63`, `libswscale.so.10`, `libswresample.so.7`) für die Wiedergabe in der Schnellvorschau. Ohne ffmpeg bleibt beim Video das Dateityp-Symbol |
| `qt6-multimedia` + `qt6-multimedia-ffmpeg` | 6.12.0-1.1 | Schnellvorschau: Videos und Töne abspielen. `qt6-multimedia-ffmpeg` ist das **Backend** (`libffmpegmediaplugin.so`) und linkt die geteilten ffmpeg-Bibliotheken — **`qt6-multimedia` zieht es nicht selbst mit**, es muss dazu installiert werden |
| `xdg-utils` | 1.2.1-2 | „im Browser öffnen“ usw. |
| `pipewire` | 1.6.11-1 | Ton |
| `wireplumber` | 0.5.19-1.1 | Tonverwaltung |
| `systemd-libs` | 262.2-1 | Logind, Hostnamen, Benutzer |

Die Segoe-Fluent-Icons für die Eintragssymbole und die Windows-11-Seitensymbole
sind **in der App eingebettet** (`settings/assets/`) — dafür ist nichts zu
installieren.

## 3. Funktionen — zusätzlich, je nach Bedarf

| Paket | Version | Wofür | Ohne es |
|---|---|---|---|
| `clamav` | 1.5.4-2 | **Viren- und Bedrohungsschutz**: Echtzeitschutz (`clamav-clamonacc`) und manuelle Scans (`clamscan`), Definitionen über `freshclam` | Kachel sagt „ClamAV ist nicht installiert“ |
| `ufw` | 0.36.2-7 | **Firewall und Netzwerkschutz**: an/aus und Regeln | Kachel zeigt „UFW ist nicht installiert“ |
| `nftables` | 1.1.7-3.1 | das Regelwerk unter UFW | — |
| `networkmanager` | 1.58.1-3 | **Netzwerk und Internet**: Geräte, Verbindungen, Ethernet-Einstellungen | Seite sagt „NetworkManager isn’t available“ |
| `ethtool` | 7.2-1.1 | Ethernet-Seite: Offloads, Ringpuffer, EEE, Wake-on-LAN | Ethernet-Seite bleibt leer |
| `iproute2` | 7.3.0-1.1 | MTU setzen (`ip link`) | MTU nicht änderbar |
| `AdGuardHome` | 0.107.80 (in `/opt/AdGuardHome`) | **AdGuard-Home-Seite**: Filter, Statistik, DNS-Server; ist der DNS-Auflöser des Rechners | Kachel ausgeblendet („nicht installiert“) |
| `steam` | 1.0.0.87-3 | **Gaming**: Spiele, Proton | Proton-Liste bleibt leer |
| `protonplus` | 0.6.8-2 | Vorbild für die Proton-Verwaltung (nicht aufgerufen) | — |
| `mangohud` | 0.8.4-1.1 | Gaming: Bildrate/Hardware-Overlay | „Nicht installiert“, Installieren-Knopf |
| `lib32-mangohud` | 0.8.4-1 | dasselbe für 32-Bit-Spiele | — |
| `bluez` | 5.88-1.1 | Bluetooth in der Shell (der Dienst `bluetooth.service` muss laufen) | Bluetooth-Kacheln bleiben aus, `mica-bluetooth` meldet „nicht verfügbar" |

### Wie sie auf den Rechner kommen

* **Feste Abhängigkeiten** (`depends` in `packaging/arch/PKGBUILD`) holt
  `pacman` beim Installieren des Mica-Pakets **von selbst** — dazu gehören
  `clamav`, `git`, `curl`, `sudo`, `pacman-contrib`, `pipewire`/`wireplumber`,
  `systemd-libs` und die Qt-Bausteine.
* **Optionale Abhängigkeiten** (`optdepends`) **rät** pacman nur; sie werden
  **nicht** automatisch installiert. Dazu gehören `ffmpeg`,
  `qt6-multimedia-ffmpeg`, `mangohud`, `lib32-mangohud`, `ufw`, `nftables`,
  `ethtool`, `iproute2`, `networkmanager`, `bluez`, `kimageformats`, `steam`
  und die übrigen Funktionspakete aus § 3. Fehlt eines, läuft Mica ohne dieses
  Stück, und die Seite zeigt „nicht installiert" (Virenschutz, MangoHud, UFW …).
* **Die App selbst** installiert über den Paketmanager nur **MangoHud** und
  **Proton** (Seite *Spielen*, `settings/src/packagemanager.{h,cpp}`) und führt
  auf der *Updates*-Seite das System-Update aus. Alles andere wird nur
  **erkannt**, nicht nachinstalliert.
* **Alles Öffentliche in einem Zug** (Arch/CachyOS):

  ```bash
  sudo pacman -S --needed ffmpeg qt6-multimedia-ffmpeg kimageformats \
      mangohud lib32-mangohud ufw nftables ethtool iproute2 networkmanager bluez steam
  ```

* **AdGuard Home** ist kein Paket aus den Quellen: es liegt als Dienst unter
  `/opt/AdGuardHome` (siehe § 5).
* **Auf anderen Distributionen** heißen die Pakete ähnlich; installiert wird
  dort über den jeweiligen Paketmanager (`apt`, `dnf`, `zypper`) — die
  *Updates*-Seite benutzt genau diese.

## 4. Abhängigkeit im Paket

`packaging/arch/PKGBUILD` trägt **`clamav`** jetzt in `depends` — die
Virenschutz-Seite ist Teil des ausgelieferten Umfangs.

## 5. System-Einstellungen, die dazugehören

* **UFW** muss laufen: `sudo ufw enable` (`ENABLED=yes` in `/etc/ufw/ufw.conf`).
* **ClamAV-Echtzeitschutz** braucht in `/etc/clamav/clamd.conf`:
  `OnAccessIncludePath /home`, `OnAccessExcludeUname root`,
  `OnAccessMaxFileSize 20M`, `OnAccessExtraScanning yes`, dann
  `sudo systemctl enable --now clamav-daemon clamav-clamonacc`.
  Die Definitionen holt `sudo freshclam`.
* **AdGuard Home** als Dienst: `AdGuardHome.service`, Panel auf
  `127.0.0.1:3000`. Die Seite schaltet ihn selbst an
  (`systemctl enable --now AdGuardHome`). Zugang steht als `adguard-user` /
  `adguard-password` in `~/.config/mica/mica.conf`.
* **Bluetooth**: `sudo pacman -S bluez`, dann
  `sudo systemctl enable --now bluetooth.service`. Ohne den Dienst meldet
  `mica-bluetooth` „nicht verfügbar", und die Bluetooth-Kachel im
  Schnellmenü fehlt (der Adapter `hci0` allein genügt nicht).
* **Ohne Passwortabfrage** bei Firewall/AdGuard/Proton/MTU: `sudo` ohne
  Passwort für den Benutzer (hier `/etc/sudoers.d/10-nopasswd`). Fehlt das,
  fragt die App über **pkexec** und den Polkit-Agenten.
* **Anmeldeverwalter**: `plasma-login-manager` (`plasmalogin.service`) startet
  die Sitzung nach dem Boot. Damit dort Vela zuerst kommt und Vorgabe ist,
  gehört der Patch `plasma-login-manager-mica-session.patch` dazu (siehe
  `AENDERUNGEN-Anmeldeverwalter.md`); zusätzlich
  `PreselectedSession=mica.desktop` in `/etc/plasmalogin.conf`.

## 6. Werkzeuge, die nur zum Erstellen der Bilder/Übersetzungen dienten

Nicht nötig zum Laufen: `potrace` (Symbole vektorisieren — verworfen),
`python-fonttools` + `python-brotli` (Zeichensatz prüfen), `apache`/`htpasswd`
(Testbenutzer für AdGuard), `rsvg-convert` (SVG prüfen).
