# Vela-Einstellungen: Windows-11-Aufbau (MicaDesktop)

Anpassung der **Einstellungen-App** (`vela-settings`) an die drei Vorbilder in
`~/Downloads/Desktop-ziel` (`MicaDesktop-SettingsApp.jpg`,
`MicaDesktop-Settings-Apps.jpg`, `MicaDesktop-Settings-Personal.jpg`).

Basis: Vela **v0.1.1**, passend zur installierten Version. Die Änderungen
stecken als Patch daneben: **`vela-settings-einstellungen.patch`**.

## Was anders ist

**Suchfeld** (`qml/Main.qml`)

* „Find a setting“ sitzt jetzt **oben, mittig**, als **Pille mit runden Ecken**
  (Radius = halbe Höhe), mit der Lupe links. Vorher stand es links unter dem
  Konto.
* Daneben, links oben, steht „Settings“ mit einem **Zurück-Pfeil**, wie in
  Windows 11.

**Navigation** (`qml/Main.qml`)

* Reihenfolge wie im Vorbild: System, Bluetooth & devices, Network & internet,
  Personalization, Apps, **Accounts**, Time & language, **Gaming**,
  Accessibility, **Privacy & security**, **Updates**. (Home bleibt als
  Startseite oben stehen.)
* Die Zeilen sind 40 px hoch mit 24-px-Symbolen.

**Die Icons sind jetzt die Originale aus Windows 11**

* Die **Seiten-Symbole** der Navigation sind Microsofts eigene PNGs, 32 × 32 mit
  Alpha, aus der Einstellungen-App (`settings/assets/nav/*.png`; Bezug über das
  Windows-11-Settings-Projekt `win11react/windows11-settings`, das genau diese
  Originaldateien mitliefert). Kein Nachzeichnen aus den Screenshots mehr.
* Die **Symbole der Einträge** (Bildschirm, Sound, Benachrichtigungen, Leistung,
  Speicher, In der Nähe freigeben) sind Glyphen aus **Segoe Fluent Icons**
  (`settings/assets/fonts/SegoeFluentIcons.ttf`, als Ressource eingebettet und
  beim Start per `QFontDatabase` geladen). `Card.qml` hat dafür ein neues
  `glyph`-Feld und zeichnet den Glyph als Text – scharf in jeder Größe.
* Nur „Fokus“ benutzt Microsofts **Fluent-UI-System-Icon** „target“ als SVG
  (`settings/assets/focus.svg`), weil die Ringe im Screenshot kein Glyph der
  installierten Segoe-Version sind.
* Das **Kontobild** ist Microsofts Original (`settings/assets/account.png`).

**System-Seite** (`qml/pages/SystemPage.qml`)

* Oben der Geräteblock (Vorschaubild, Name, Modell, „Rename“).
* Darunter genau die Einträge des Vorbilds: **Display, Sound, Notifications,
  Focus, Power & battery, Storage, Nearby sharing**.
* Die Update-Mechanik ist hier **raus** (siehe Updates).

**Konten** (`qml/pages/AccountsPage.qml` + `src/accounts.{h,cpp}`)

* Neu. Zeigt das eigene Konto (Name, Administrator/Standard) und kann es
  steuern: **Namen ändern**, **Kennwort ändern**.
* Unter „Other users“: **„Add someone else to this PC“** legt ein neues lokales
  Konto an (Benutzername, voller Name, Kennwort, Administrator-Schalter).
* Umsetzung über **AccountsService** (`org.freedesktop.Accounts`, D-Bus). Die
  privilegierten Aufrufe laufen mit `interactiveAuthorizationAllowed`, polkit
  fragt also nach dem Kennwort – in Vela zeichnet das der eigene Agent.

**Spielen / Datenschutz und Sicherheit**

* `qml/pages/GamingPage.qml` und `qml/pages/PrivacyPage.qml`: bewusst **leere
  Dummy-Seiten**, wie gewünscht (nur der Titel).

**Updates**

* Aus „Windows Update“ im System wird eine eigene Rubrik **„Updates“** ganz
  unten (`qml/pages/UpdatesPage.qml`, schon vorhanden); die Update-Mechanik
  (Status-Karte, Kanal, „Nach Updates suchen“) liegt jetzt dort statt in System.

**Kleinigkeiten**

* `qml/Card.qml`: `glyph` (Segoe-Fluent-Glyph) und `icon`-Quellen mit `qrc:`
  werden verstanden.
* `src/main.cpp`: `Accounts` als Kontext-Property, Icon-Font geladen.
* `CMakeLists.txt`: `accounts.cpp`, die neuen QML-Seiten und die Ressource
  `settings-artwork` (Icons, Konto, Focus-SVG, Font).

## Datenschutz und Sicherheit: „Sicherheit auf einen Blick“ + ClamAV

Die Seite `qml/pages/PrivacyPage.qml` sieht jetzt aus wie das Vorbild
`MicaDesktop-Settings-AntiVirus.jpg`: Überschrift **„Sicherheit auf einen
Blick“** (der Navigationspunkt heißt weiter *Datenschutz und Sicherheit*,
`pages.privacy.navTitle`), der erklärende Satz darunter und ein **Raster aus
acht Kacheln** (`qml/SecurityTile.qml`): je Microsofts Symbol aus Segoe Fluent
Icons, ein **grüner Haken**, Titel und Zustandszeile. Darunter **„Zugehöriger
Support“**.

### ClamAV

ClamAV steckt in der ersten Kachel, **Viren- und Bedrohungsschutz**
(`qml/pages/VirusPage.qml`, Backend `src/antivirus.{h,cpp}`, Kontext-Property
`Antivirus`):

* **Echtzeitschutz** (Live-Prüfung beim Öffnen): Schalter, der
  `clamav-daemon` + `clamav-clamonacc` über `pkexec systemctl` startet/stoppt.
  Der Dienst läuft als root und wacht über `/home` (Fanotify/Inotify).
* **Virendefinitionen**: Version und Datum (aus `clamscan --version` und
  `/var/lib/clamav`), **„Nach Updates suchen“** ruft `pkexec freshclam`.
* **Manueller Scan**: Ordnerfeld + „Prüfen“. Läuft als Benutzer mit
  `clamscan -r --stdout --no-summary`; Fortschritt (Dateizähler + aktueller
  Pfad) live, am Ende die Zusammenfassung. Gefundenes landet unter
  **„Aktuelle Bedrohungen“** (Name + Pfad), „Liste leeren“ räumt sie weg.
  Die privilegierten Aufrufe fragen polkit, in Vela zeichnet das der eigene
  Agent.

Getestet: frischer EICAR-Test in einem Ordner wird erkannt („Eicar-Test-
Signature“), Scan und Fortschritt laufen, die Kachel wechselt auf „Keine
Aktion erforderlich.“, sobald Echtzeitschutz an, Definitionen aktuell und
keine Bedrohung da ist.

### Gaming: MangoHud und Proton

Die Seite **Spielen** (`qml/pages/GamingPage.qml`, Backend `src/gaming.{h,cpp}`,
Kontext-Property `Gaming`):

* **MangoHud**: „Bildrate und Hardware-Overlay“ – installieren/entfernen über
  den Paketmanager (privileged.h).
* **Proton**: sechs ladbare Quellen plus Valves Proton:
  * **Proton-CachyOS** (`CachyOS/proton-cachyos`) – als **Empfohlen** markiert,
  * **Proton-GE** (`GloriousEggroll/proton-ge-custom`),
  * **Proton-EM** (`BananaWorks07/Proton`),
  * **Proton-Wineland** (`nanomatters/proton-cachyos`),
  * **DW-Proton** (`dawn-winery/dwproton-mirror`),
  * **Proton-RTSP** (`SpookySkeletons/proton-rtsp`),
  * **Proton (Valve)** – Valve veröffentlicht kein Archiv; diese Builds liegen
    in Steams `steamapps/common/Proton*` und werden von dort **übernommen**
    (kopiert, nicht verschoben).
* **Datei je Quelle und Fassung**: Zu jeder Veröffentlichung wird die zur
  Maschine passende Datei gewählt – **x86-64-v3** auf CPUs mit AVX2/BMI2,
  sonst `x86_64`, auf ARM `aarch64`/`arm64`. Je Quelle sind die Namensmuster
  hinterlegt (`proton-$tag-x86_64` usw.); die Datei wird über ihren Namen ohne
  Archivendung exakt getroffen, nicht über ein bloßes Suffix.
* **Herunterladen**: curl, danach **Prüfsumme** (`.sha512sum` bzw.
  `.sha256sum`, beides erkannt; sha512 oder sha256 je nach Datei). Erst
  entpacken (muss `compatibilitytool.vdf` enthalten) und **dann** die alte
  Fassung ersetzen.
* **Nach Aktualisierungen suchen** vergleicht die installierten Builds mit der
  neuesten Fassung ihrer Quelle; **Entfernen** löscht einen Build;
  **Als Standard setzen** schreibt Steams globalen Standard
  (`CompatToolMapping` „0“ in `~/.steam/root/config/config.vdf`), mit Sicherung
  daneben und einer Klammerprüfung vor dem Schreiben.
* **Versionen wählen** über den Dialog „Fassungen“ (je Quelle neueste zuerst,
  mit Datum, Größe und Fassung) – die neueste Fassung lässt sich auch direkt
  über „Neueste installieren“ holen.
* Version und Zustand kommen aus dem `version`-Dateichen der Builds bzw. aus
  Steams config.vdf; „Standard“ steht dann an der entsprechenden Version.

### Fenster und Farbe

* Die **Startseite**-Rubrik ist weg (war doppelt) – die Einstellungen öffnen
  auf **System**.
* Der Fensterhintergrund ist jetzt das flache Dunkelgrau des Vorbilds
  (`#202020`, hell `#f3f3f3`) statt Velas wandpapier-getöntem Mica; damit
  stimmen Seite und Karten (`#2b2b2b`) mit den Screenshots überein.
* Nebenicons: Navigationsleiste **20 px**, Kacheln der Sicherheitsseite
  **24 px**.
* Der obere Titel „Einstellungen“ über dem Konto ist entfernt (stand doppelt
  in der Fensterleiste), ebenso der **Zurück-Knopf** (Alt+← geht weiter).
  Profilbild und Name sitzen dadurch höher; die Liste (System, Bluetooth …)
  bleibt durch einen festen Abstand genau, wo sie war.
* AdGuard Home: kein Aus-Schalter mehr, es **läuft und startet immer**
  (der Dienst wird still per `systemctl enable --now` angeschlossen), dazu die
  Karte **DNS-Server** mit primärem und sekundärem Server
  (`POST /control/dns_config`) und Vorschlägen (AdGuard DNS, Cloudflare, Quad9).

### Firewall (UFW)

Die Kachel **Firewall und Netzwerkschutz** ist echt (`qml/pages/FirewallPage.qml`,
Backend `src/firewall.{h,cpp}`, Kontext-Property `Firewall`):

* Status, Standardrichtlinien und die Regeln liest die Seite aus UFWs eigenen
  Dateien (`/etc/ufw/ufw.conf`, `/etc/default/ufw`, `/etc/ufw/user.rules`) –
  die darf jeder lesen, es braucht also kein Kennwort, um sie anzuzeigen.
* **Ein-/Ausschalten** und **Regeln ändern** (Port, TCP/UDP, Erlauben/Verweigern
  → `ufw allow|deny <port>/<proto>`, „Entfernen“ → `ufw delete …`) brauchen root.
  Das läuft über `src/privileged.h`: **passwortloses sudo** (`sudo -n`, hier über
  `/etc/sudoers.d/10-nopasswd` schon eingerichtet) und nur, wo sudo fragt,
  **pkexec** mit der Polkit-Abfrage.

### AdGuard Home (eigene Seite, nativ, ohne WebEngine)

Die Kachel **AdGuard Home** führt auf eine eigene Seite
(`qml/pages/AdGuardPage.qml`, Backend `src/adguard.{h,cpp}`, Kontext-Property
`AdGuard`). Keine eingebettete Weboberfläche: die Seite steuert AdGuard über
seine **HTTP-API** auf `127.0.0.1:3000` (Basic Auth, Felder gegen AdGuards
`openapi.yaml` geprüft).

* **Dienst**: AdGuard Home ist der DNS-Auflöser des Rechners, es **läuft und
  startet immer** – die Seite schaltet den Dienst beim Laden still an
  (`systemctl enable --now AdGuardHome.service`, privileged.h). Kein
  Aus-Schalter.
* **DNS-Server**: primärer und sekundärer Server (`POST /control/dns_config`,
  gelesen aus `/control/dns_info`) mit Vorschlägen AdGuard DNS, Cloudflare und
  Quad9.
* **Anmeldung**: Benutzer + Kennwort einmal eintragen; sie stehen als
  `adguard-user` / `adguard-password` in `~/.config/mica/mica.conf`.
  „Abmelden“ löscht sie wieder.
* **Schutz**: „Werbung und Tracker blockieren“ (AdGuards Schutzschalter,
  `POST /control/status`), Zähler aus `/control/stats` (DNS-Anfragen und
  blockierte, mit Prozent).
* **Filterlisten** aus `/control/filtering/status`: jede mit Schalter
  (`set_url`) und Regelzahl, dazu **„Filterlisten aktualisieren“**
  (`/control/filtering/refresh`).

Getestet mit den echten Zugangsdaten: Zähler (10 426 Anfragen, 173 blockiert),
die drei Listen (AdGuard DNS filter 191 253 Regeln, AdAway, EasyList) und die
Schalter werden angezeigt und geschrieben.

### Apps: Systemapps ausgeblendet

Die Liste **Apps → Installierte Apps** zeigt nur noch, was wirklich eine App
ist: was das System **zwingend braucht**, bleibt draußen. Das entscheidet
pacman selbst (`shell/src/appmodel.cpp`, neues `hideSystem`):

* Pakete, die **als Abhängigkeit** installiert wurden (`Install Reason:
  installed as a dependency`) und Pakete, die **base oder vela** brauchen
  (`Required By`) – also Qt-Werkzeuge, KDE-/Plasma-Innereien, Konsole,
  zenity, v4l-utils, hwloc, Portale und Velas eigene Programme.
* Zugeordnet wird über `pacman -Qo` (welches Paket hält die .desktop-Datei),
  alles einmal mit `LC_ALL=C`, damit die Feldnamen lesbar sind.
* Der Filter gilt **nur** in den Einstellungen (`Apps.hideSystem = true` beim
  Öffnen der Seite); Startmenü und Taskleiste zeigen weiterhin alles.
* Aus 102 .desktop-Dateien bleiben so 27 Apps übrig (Firefox, Kate, KWrite,
  Gwenview, Steam, Discord, LM-Studio, Meld, Micro, Vim, btop++, Alacritty,
  OpenCode, ProtonPlus, Lautstärkeregler, NVIDIA-Einstellungen, CachyOS-Tools …).

Nebenbei geradegezogen: maschinell übersetzte Platzhalter, die kaputtgingen
(`%1` wurde zu `1`), sind korrigiert – samt „27 Apps gefunden“.

### Netzwerk: WLAN nur mit WLAN-Hardware

`WirelessHardwareEnabled` von NetworkManager meldet auch ohne jede WLAN-Karte
`true` – deshalb war die WLAN-Rubrik zu sehen. Jetzt zählt die Hardware selbst:
`shell/src/systemstatus.cpp` fragt NetworkManagers Geräteliste ab
(`GetDevices` → `DeviceType`, 2 ist WLAN). Ein Stick oder eine Karte, die
später angesteckt wird, blendet die WLAN-Funktion von allein wieder ein – in
den Einstellungen **und** in den Schnelleinstellungen der Shell.

Außerdem stehen die Geräte in **Netzwerk und Internet** jetzt in fester
Reihenfolge: **Ethernet zuerst**, dann WLAN (`shell/src/network.cpp`).

### Ethernet: die Karte selbst einstellen

Unter **Netzwerk und Internet → Ethernet** (Karte aufklappen → „Weitere
Einstellungen“) liegt eine eigene Seite (`qml/pages/EthernetPage.qml`,
Backend `src/ethernet.{h,cpp}`, Kontext-Property `Ethernet`) mit dem, was
Linux an der Karte kann und **nicht** schon woanders steht (Firewall und
AdGuard haben ihre eigenen Seiten):

* **Verbindung**: Geschwindigkeit, Duplex, automatische Aushandlung, Link,
  Treiber, Bus (aus `ethtool`).
* **Hardware-Beschleunigung**: die abschaltbaren Offloads als Schalter –
  RX/TX-Checksumming, Scatter-Gather, TCP-/Generic-Segmentation-Offload,
  Generic-Receive-Offload, RX-/TX-VLAN-Offload, TX-NoCache-Copy, RX-FCS,
  RX-All, RX-GRO-List, RX-UDP-GRO-Forwarding. Vom Treiber festgelegte
  (`[fixed]`) werden ausgelassen, sie lassen sich nicht ändern.
* **Puffer und Timing**: **Ringpuffer** (RX/TX, mit dem Höchstwert im Text)
  und – wo der Treiber es kann – **Interrupt-Coalescing** (rx/tx-usecs).
* **Energie und Frames**: **Wake-on-LAN**, **Energieeffizientes Ethernet**
  (EEE) und die **MTU**.

Geschrieben wird mit `ethtool -K/-G/-C/-s/--set-eee` und `ip link set mtu`,
also über **passwortloses sudo** (`runPrivileged`, sonst pkexec mit
Polkit-Abfrage). Geprüft an `enp4s0` (1000 Mb/s, Duplex Full, alle Offloads
an, Ringpuffer 256/256, MTU 1500, EEE an, WOL unterstützt/aus).

### Abhängigkeit und Systemeinstellungen

* `packaging/arch/PKGBUILD`: **`clamav`** steht jetzt in `depends`
  (Live-Schutz, Scans und Definitionen).
* Live-Schutz braucht die On-Access-Zeilen in `/etc/clamav/clamd.conf`
  (Vela hängt sie beim Einrichten an):
  `OnAccessIncludePath /home`, `OnAccessExcludeUname root`,
  `OnAccessMaxFileSize 20M`, `OnAccessExtraScanning yes`; dann
  `systemctl enable --now clamav-daemon clamav-clamonacc`.
* Die Definitionen holt `freshclam` (beim Test: daily 28183, main 63).

## Sprache: Deutsch, English, Italiano, wie das System

Vela kannte bisher nur Englisch und Italienisch. Jetzt ist **Deutsch** die
dritte Sprache, überall gleich:

* `shell/src/language.h` (von Shell, Einstellungen, Dateien und Sperrbildschirm
  gemeinsam benutzt) versteht **`de`**: der Wert in
  `~/.config/vela/vela.conf` (`language=de|it|en`, leer = wie das System), die
  Systemsprache (Deutsch → Deutsch) und die Locale (Datums- und Zahlenformat)
  folgen der Wahl.
* In *Zeit und Sprache → Vela language* stehen **Wie das System / Deutsch /
  English / Italiano** (`qml/pages/TimeLanguagePage.qml`).
* Deutsche Kataloge liegen neben den italienischen und werden beim Bauen zu
  `:/i18n/<name>_de.qm` kompiliert:
  `settings/i18n/vela-settings_de.ts` (885 Texte),
  `shell/i18n/vela-shell_de.ts` (420),
  `explorer/i18n/vela-files_de.ts` (275),
  `lock/i18n/vela-lock_de.ts` (3).
* Der Wechsel ist live: der Watcher auf `vela.conf` lädt die Übersetzung neu
  und `QQmlEngine::retranslate()` aktualisiert die Oberfläche, ohne Neustart.

Deine `~/.config/vela/vela.conf` hat schon `language=de`, die Oberfläche ist
nach dem Einspielen also direkt deutsch.

## Kontokopf

Der Name neben dem Profilbild steht in **16 px halbfett** (vorher 14), darunter
klein **„Lokales Konto“** – wie in der Referenz.

## Bauen und einspielen

Die deutschen Kataloge stecken **in beiden** Patches (die Sprachlogik
`language.h` liegt im Shell-Patch, die App-Kataloge im Einstellungen-Patch):
zuerst `vela-shell-taskleiste.patch`, dann
`vela-settings-einstellungen.patch` anwenden.

```bash
git clone https://github.com/vela-desktop/vela.git vela
cd vela && git checkout v0.1.1
git apply ~/Dokumente/Standardprojekt/vela-shell-taskleiste.patch
git apply ~/Dokumente/Standardprojekt/vela-settings-einstellungen.patch

# ClamAV (Live-Schutz im Tab Datenschutz und Sicherheit):
sudo pacman -S clamav

cmake -G Ninja -B build \
  -DVELA_BUILD_COMPOSITOR=OFF -DVELA_BUILD_TOOLS=OFF \
  -DVELA_BUILD_REPORT=OFF -DVELA_BUILD_POLKIT=OFF \
  -DVELA_BUILD_SHELL=ON -DCMAKE_BUILD_TYPE=Release
ninja -C build vela-shell vela-settings vela-files vela-lock

for pair in "shell/vela-shell:/usr/bin/vela-shell" \
            "settings/vela-settings:/usr/bin/vela-settings" \
            "explorer/vela-files:/usr/bin/vela-files" \
            "lock/vela-lock:/usr/bin/vela-lock"; do
  b=${pair%%:*}; d=${pair##*:}
  sudo cp "build/$b" /usr/bin/.new && sudo chmod 755 /usr/bin/.new && sudo mv -f /usr/bin/.new "$d"
done
pkill -x vela-shell   # der Compositor startet die Shell sofort neu
```

Die vorher installierten Programme liegen als Sicherung in
`.backup/vela-settings.vorher.bak` und `.backup/vela-shell.vorher.bak`.

## Woher die Original-Bilder kommen

* Seiten-Icons: `win11react/windows11-settings`, `public/img/nav/*.webp` –
  Microsofts eigene Einstellungen-Symbole (32 × 32, RGBA), hier als PNG.
* Konto-Bild: ebendort `public/img/nav/defAccount.webp`.
* Eintrags-Glyphen: **Segoe Fluent Icons** (Microsoft).
* Fokus: Microsoft **Fluent UI System Icons** (`target`, MIT,
  `microsoft/fluentui-system-icons`).


## Aktualisierungen: pacman statt Vela-Updater

Der eigene Vela-Updater ist **komplett entfernt**: `vela-update`,
`vela-update-daemon`, `vela-update-beta`, `vela-update-state` samt Quellen
(`updates/`, `common/updates/`) und Paketbeschreibungen. Der Compositor startet
ihn nicht mehr (`VELA_UPDATE_DAEMON=0` in `session/vela-session.in`), und die
Shell zeigt keine Aktualisierungshinweise mehr.

An seiner Stelle steuert die Einstellungen-App **pacman** selbst
(`settings/src/pacmanupdates.{h,cpp}`, Seite System > Updates):

* **Nach Updates suchen** — `sudo -n pacman -Syy` (Datenbanken auffrischen,
  versteckt) und `pacman -Qu`; darunter stehen die gefundenen Pakete mit
  alter und neuer Fassung (`bash 5.2.037-1 -> 5.2.037-2`).
* **Updates installieren** — `sudo -n pacman -Syyuu --noconfirm` mit
  **Fortschritt in Prozent** und Statusmeldungen: Datenbanken, Herunterladen
  (je Paket in %), Prüfen, Installieren (`(3 von 12) installing bash`), Hooks
  (`Hook: …`, „UKI wird aktualisiert", „Initramfs wird erstellt"), danach
  **Paket-Cache bereinigen** (`paccache -rk1` und `-ruk0`).
* Läuft **versteckt** mit root-Rechten: passwortloses `sudo -n` (Velas
  Rechner), sonst `pkexec` — der Passwortdialog kommt von Velas
  polkit-Agent, es öffnet sich kein Terminal.
* `VELA_UPDATE_FAKE` lässt einen Ersatzlauf zu (für Prüfungen und Systeme
  ohne pacman).


## Alle Paketmanager: pacman, apt, dnf, zypper

Die Update-Seite und die Spiele-Seite rufen **nicht** mehr pacman fest auf.
`settings/src/packagemanager.{h,cpp}` erkennt beim Start den Paketmanager des
Systems und baut daraus alle Befehle:

| | pacman (Arch) | apt (Debian/Ubuntu) | dnf (Fedora) | zypper (openSUSE) |
|---|---|---|---|---|
| Quellen auffrischen | `-Syy` | `update` | `-q makecache` | `refresh` |
| Was ist neu | `-Qu` | `list --upgradable` | `-q list --upgrades` | `list-updates` |
| Alles aktualisieren | `-Syyuu --noconfirm` | `-y full-upgrade` | `-y upgrade` | `update` |
| Installieren | `-S --noconfirm` | `-y install` | `-y install` | `install` |
| Entfernen | `-Rns --noconfirm` | `-y remove` | `-y remove` | `remove` |
| Cache | `paccache -rk1/-ruk0` | `clean`, `autoremove` | `clean all`, `autoremove` | `clean --all` |

Die Auswertung ist je Manager eigen: `bash 5.2-1 -> 5.2-2` (pacman),
`bash/jammy-updates 5.1-6ubuntu1.1 [upgradable from: 5.1-6ubuntu1]` (apt),
`bash.x86_64 5.2.26-5.fc42 updates` (dnf), die Tabellenzeilen von zypper.
Fortschritt und Status kommen ebenso aus der jeweiligen Ausgabe: pacman
(`(1 von 2) installing bash`, Hooks, UKI), apt (`Entpacke`, `Richte … ein`,
Trigger), dnf (`Upgrading : paket 3/12`), zypper (`Installiere …`).

Auf der Seite steht deshalb **„Paketmanager: pacman"** (bzw. apt/dnf/zypper).

**MangoHud** und **Steam** werden über dieselbe Schicht installiert
(`gaming.cpp`), mit den paketnamen, die die Distribution hat:
`mangohud` + `lib32-mangohud` (Arch) / `mangohud:i386` (Debian) /
`mangohud.i686` (Fedora) / `mangohud-32bit` (openSUSE). Fehlt **Steam**, zeigt
die Spiele-Seite eine Karte zum Installieren — ohne Steam nützen die
Proton-Builds nichts. Die Proton-Builds selbst kommen weiterhin als Tarball aus
CachyOS' Veröffentlichungen (das ist unabhängig von der Distribution).

`VELA_PACKAGE_MANAGER=pacman|apt|dnf|zypper` überstimmt die Erkennung,
`VELA_UPDATE_FAKE` ersetzt die Befehle durch ein Prüfprogramm.
