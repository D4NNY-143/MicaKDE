# Mica Desktop — im Windows-11-Look (ein Fork von Vela-Desktop)

Alle Anpassungen für **Shell (Taskleiste, Startmenü, Desktop), Einstellungen,
Datei-Manager, Sperrbildschirm, die Datei-Dialoge** (Portal-Anbieter) und den
**Anmeldeverwalter**, wie in den Referenzbildern. Alles hier ist der
**Quellcode zum Bauen** plus die Abhängigkeiten und die fertigen Patches.

> **Stand 14.11.2026:** `quellcode/` ist der vollständige, baubare Quellbaum.
> `./bauen.sh` aus diesem Ordner heraus baut und installiert **alles**: den
> Compositor, die Shell, Einstellungen, Dateien, Sperrbildschirm, den
> Portal-Anbieter `mica-portal` samt D-Bus-Aktivierung, die Portal-Auswahl
> (`mica-portals.conf`), die Anwendungseinträge und die systemweiten
> Zuordnungen (Ordner, Papierkorb, Archive).

## Inhalt

| Datei / Ordner | Was es ist |
|---|---|
| `quellcode/` | der komplette Quellbaum **mit allen Anpassungen** (aus Vela v0.1.1 umbenannt auf Mica) — so baut er sich direkt |
| `vela-settings-einstellungen.patch` | die Änderungen an den Einstellungen (und an Dateien/Sperrbildschirm/Packaging) |
| `vela-shell-taskleiste.patch` | die Änderungen an der Shell (Taskleiste, App-Modell, Sprachlogik) |
| `plasma-login-manager-mica-session.patch` | die Änderung am Anmeldeverwalter (Plasma Login Manager): Mica-Sitzung zuerst und als Vorgabe |
| `vela-mica-umbenennung.patch` | die Umbenennung Vela → Mica außerhalb von Shell und Einstellungen (`.github`, `docs`, `tools`, `compositor`, `images`, `protocols`, `report`, `brightness`, `capture`, `tests`) |
| `AENDERUNGEN-Einstellungen.md` | was an der Einstellungen-App geändert wurde |
| `AENDERUNGEN-Taskleiste.md` | was an Taskleiste, Startmenü und Desktop geändert wurde |
| `AENDERUNGEN-Dateimanager.md` | was am Datei-Manager, an den Datei-Dialogen anderer Apps (Portal) und am Desktop-Raster geändert wurde |
| `AENDERUNGEN-Anmeldeverwalter.md` | was am Anmeldeverwalter (Plasma Login Manager) geändert wurde |
| `AENDERUNGEN-Sprachen.md` | die fünf Sprachen (Englisch, Französisch, Spanisch, Deutsch, Italienisch) und die Regel „englisch bleibt englisch“ |
| `AENDERUNGEN-Name-und-Fork.md` | die Umbenennung Vela → Mica und der Fork-Hinweis in den Einstellungen |
| `ABHAENGIGKEITEN.md` | **alle** Abhängigkeiten (Bauen, Laufzeit, Funktionen) mit Versionen |
| `bauen.sh` | Bau- und Einspielskript |
| `referenzen/` | die **Referenzbilder** des Projekts: Taskleiste/Menüs (`referenzen/`), Desktop-Ziel (`referenzen/desktop-ziel/`: Startmenü `MicaDesktop-Startmenu.jpg` und der Datei-Manager `Desktop-ziel/` mit Hauptfenster, Fortschrittsfenstern und Ordner-Auswählen) |
| `werkzeuge/fixde.py` | das Skript, das die deutschen Kataloge (`*_de.ts`) nach `ninja …_lupdate` mit den geprüften Übersetzungen füllt (läuft normalerweise aus `/tmp`) |
| `umgebung/` | die installierbare Mica-Umgebung (Theme, Shell, Taskleiste, GTK/KDE-Einstellungen, Standard-Apps, Wallpaper) mit `install.sh` und eigener `README.md` – ohne persönliche Daten, Pfade als Platzhalter |

## Kurz bauen

```bash
cd "~/Dokumente/mica-desktop"
./bauen.sh          # baut und installiert Einstellungen + Shell + Dateien + Sperrbildschirm
```

Oder von Hand, siehe `bauen.sh` und `ABHAENGIGKEITEN.md`.

**Geprüfter Weg auf einem anderen Rechner** (und der Maßstab für „ist alles
drin"): frischer v0.1.1-Checkout, **alle drei Patches** anwenden, dann bauen und
installieren. Es entsteht der **Mica-Desktop** (umbenannt, siehe
`AENDERUNGEN-Name-und-Fork.md`):

```bash
git clone --depth 1 --branch v0.1.1 https://github.com/vela-desktop/vela vela
cd vela
git apply "~/Dokumente/mica-desktop/vela-shell-taskleiste.patch"
git apply "~/Dokumente/mica-desktop/vela-settings-einstellungen.patch"
git apply "~/Dokumente/mica-desktop/vela-mica-umbenennung.patch"
cmake -G Ninja -B build -S . -DCMAKE_INSTALL_PREFIX=/usr -DCMAKE_INSTALL_LIBEXECDIR=lib/mica \
      -DMICA_BUILD_COMPOSITOR=OFF -DMICA_BUILD_TOOLS=OFF -DMICA_BUILD_REPORT=OFF \
      -DMICA_BUILD_POLKIT=OFF -DMICA_BUILD_SHELL=ON -DCMAKE_BUILD_TYPE=Release
ninja -C build mica-shell mica-settings mica-files mica-lock mica-portal
sudo cmake --install build

# Die drei Sitzungsdateien gehören zum Sitzungs-Verzeichnis, das nur mit
# -DMICA_BUILD_COMPOSITOR=ON konfiguriert wird — bei diesem Bau (ohne
# Compositor) müssen sie einzeln kopiert werden (macht bauen.sh):
sudo cp session/mica-portals.conf      /usr/share/xdg-desktop-portal/
sudo cp session/mimeapps.list          /usr/share/applications/mimeapps.list
sudo cp session/mica-session-env       /usr/lib/mica/mica-session-env

# Danach einmal ab- und wieder anmelden (die Sitzungsumgebung setzt
# GTK_USE_PORTAL=1), und eine vorhandene /etc/xdg/mimeapps.list um unsere
# Dateimanager-Zeilen ergänzen (macht bauen.sh von selbst, siehe unten).
```

Die Patches enthalten auch die **oberste `CMakeLists.txt`** — ohne die fehlt
der neue Portal-Dienst `mica-portal` beim Bauen.

## Neu aus dem Quellcode aufsetzen

```bash
git clone https://github.com/vela-desktop/vela.git vela
cd vela && git checkout v0.1.1
git apply "~/Dokumente/mica-desktop/vela-settings-einstellungen.patch"
git apply "~/Dokumente/mica-desktop/vela-shell-taskleiste.patch"
git apply "~/Dokumente/mica-desktop/vela-mica-umbenennung.patch"
```

## Was drin ist (Kurzfassung)

* **Einstellungen** auf Deutsch (mit Englisch/Italienisch und „wie das System“),
  Suchfeld oben als Pille, Windows-11-Aufbau, Original-Symbole von Microsoft.
* **Datenschutz und Sicherheit** als Kachelübersicht „Sicherheit auf einen
  Blick“, darin **ClamAV** (Echtzeitschutz + manueller Scan), **UFW**
  (an/aus, Regeln), **AdGuard Home** (nativ über die API, DNS-Serverwahl),
  **Konten**, **Gaming** (MangoHud + Proton), **Ethernet** (Offloads, Ringe,
  MTU, Wake-on-LAN, EEE), Systemapps in „Apps“ ausgeblendet.
* **Taskleiste**: Aufklappmenü für die Tray-Symbole, größere Netz-/Lautstärke-
  Symbole aus dem Referenzbild, Datum mit Punkten, Uhr größer.
* **Schnellmenü (Win+A)**: nur echte Schalter (WLAN, Bluetooth, Mikrofon
  stumm, Leistung als 3-Fach-Schalter, Nachtlicht, Bitte nicht stören, Wach
  bleiben), Beschriftungen auf zwei Zeilen, die Trennlinien des Vorbilds und
  das Ausgabe-Symbol am Lautstärke-Regler.
* **Datei-Manager**: Referenzfenster (Farben `#191919`/`#1a1a1a`/`#212121`,
  Titel nur der Ordnername), Startseite weg, **Dieser PC** als Standard,
  `/home/BENUTZER` angeheftet, Schreibtisch in der Seitenleiste aus, deutsche
  Menüs („Neu", „Anzeigen", „Papierkorb"), Fortschritts**fenster** statt
  Mitteilungen, Ordner-Auswählen für andere Apps über den Portal-Anbieter.
* **Desktop-Raster**: 75 × 75 px pro Zelle wie Windows 11 (Symbole 96/48/32).
* **Rechtsklickmenü des Desktops**: Windows 11's eigene Symbole
  (Segoe Fluent Icons) und die deutschen Begriffe des Systems
  (Anzeigeeinstellungen, Anpassen, Weitere Optionen anzeigen …).
* **Startmenü**: der neue Ein-Seiten-Aufbau von Windows 11 (25H2/26H2) wie im
  Referenzbild — Suche, ein- und ausklappbares „Angeheftet", „Alle" mit drei
  Ansichten (**Kategorie** mit Rubrikkarten, die ihre Apps an der Kachel
  aufpoppen lassen, **Raster**, und eine einspaltige scrollbare **Liste**) und
  die Fußzeile mit Konto, Ordner, Einstellungen und Energie-Menü. Maße und
  Farben aus dem Referenzbild (672 × 680 px, 8 Spalten im Raster).
  Reine Toolkit-Werkzeuge (Qt Assistant/Designer/Linguist/D-Bus/V4L2, lstopo,
  Mica Report) sind ausgeblendet.
* **Dark Mode deckend und neutral**: die Shell-Flächen sind im dunklen Modus
  undurchsichtig und treffen die Grautöne der Referenzbilder (hell bleibt Acryl).
