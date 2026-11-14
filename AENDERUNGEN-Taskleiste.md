# Vela-Shell: Taskleiste (Windows-11-/MicaDesktop-Look)

Diese Änderungen passen die rechte Seite der Vela-Taskleiste an die zwei
Referenzbilder aus `~/Downloads/Taskleiste` an
(`MicaDesktop-Taskbar-Right.jpg`, `MicaDesktop-Taskbar-middle.jpg`).

Betroffenes Programm: **vela-shell** (der Qt-Quick-Shell von Vela), nicht
Mission Center. Basis: Vela **v0.1.1** (`git tag v0.1.1`), passend zur
installierten Version (`pacman` meldet `vela 0.1.1-1`).

## Was war das Problem

* Rechts fehlte das Aufklapp-Menü (der Windows-Chevron für versteckte
  Tray-Symbole).
* Die Tray-Symbole (Discord …) und die Kaffee-Tasse lagen offen auf der Leiste
  und wirkten klein und unruhig.
* Netzwerk- und Lautstärke-Symbol waren kleiner gezeichnet als im Vorbild.
* Das Datum stand als `14/11/2026` da, im Vorbild als `13.05.2026`.

## Was jetzt anders ist

Datei `shell/qml/Taskbar.qml`:

* Die App-Symbole der Notification-Area (der bisherige `tray`-Row inline) sind
  von der Leiste verschwunden. An ihrer Stelle sitzt links von den
  System-Symbolen ein **Chevron** (`^`) – nur sichtbar, wenn es überhaupt
  Tray-Symbole gibt.
* Der Chevron öffnet das neue **Aufklapp-Menü** über der Leiste; ein Klick auf
  das Menü oder daneben, und es schließt wieder (Hover-Timer wie bei den
  Taskbar-Vorschauen).
* Das System-Symbol-Dreieck (Netzwerk, Lautstärke, Akku) wird mit **18**
  Einheiten gezeichnet statt mit 16, mit dem engeren Abstand des Vorbilds.
* Netzwerk- und Lautstärke-Symbol sind jetzt **die Symbole aus dem
  Referenzbild selbst**: `shell/assets/network-wired.svg` (Monitor mit
  Ethernet-Kabel) und `shell/assets/audio-volume.svg` (Lautsprecher mit
  Wellen). Sie wurden aus `MicaDesktop-Taskbar-Right.jpg` herausgelöst und mit
  potrace zu Vektoren nachgezeichnet (Datei `scripts`-frei, Ergebnis liegt in
  `shell/assets/`), bleiben also bei jeder Größe scharf – kein Hochskalieren
  eines 16-px-Rasters wie bei den Theme-Symbolen.
  Über `qt_add_resources` (Ziel `taskbar-icons`, Präfix `/vela`) stecken sie in
  der Shell; geladen werden sie als `qrc:/vela/assets/…`.
  Für die Fälle, die das Referenzbild nicht zeigt, bleibt das Theme-Symbol:
  eine **WLAN**-Verbindung und ein **stummgeschalteter** Ausgang.
* Die Benachrichtigungs-Glocke (bei „Nicht stören") ist größer: 22 statt 14
  Einheiten, im runden Abzeichen auf 24 statt 18. Sie kommt weiter aus dem
  Icon-Theme (24 px, nativ scharf); das Referenzbild zeigt keine Glocke.
* Die Kaffee-Tasse ist nur noch sichtbar, solange Caffeine **an** ist.
* Das Datum steht als `dd.MM.yyyy` (Punkte statt Schrägstriche).
* Der Dateitransfer-Indikator hängt jetzt links an der Mikrofon-Anzeige
  (vorher links am entfernten `tray`).

Datei `shell/qml/TrayOverflow.qml` (neu):

* Das Aufklapp-Menü selbst: ein kleines Panel über der Leiste mit den
  Tray-Symbolen; Linksklick aktiviert die App, Rechtsklick öffnet ihr eigenes
  Menü, Mittelklick wie auf der Leiste, Mausrad wird durchgereicht.

Datei `shell/qml/Menus.qml`:

* `trayOverflow`, `trayOverflowHovered`, `trayOverflowButtonHovered` – der
  Zustand des Menüs, wie `Menus.preview` bei den Fenster-Vorschauen.

Datei `shell/src/main.cpp`:

* Der neue Panel-Eintrag `{ "TrayOverflow", "vela-tray-overflow", … }`
  (layer-top, unten links, über die Taskbar gelegt).

Datei `shell/CMakeLists.txt`:

* `qml/TrayOverflow.qml` in `VELA_QML_FILES` aufgenommen.

Die vollständige Änderung liegt als Patch daneben:
**`vela-shell-taskleiste.patch`**.

## Quick-Menü und Rechtsklickmenü

Zwei weitere Referenzbilder aus `~/Downloads/Desktop-ziel`
(`MicaDesktop-QuickMenu.jpg`, `MicaDesktop-RightClickMenu.jpg`) geben das
Schnellmenü (Win+A bzw. Klick auf die System-Symbole) und das
Rechtsklick-Menü des Desktops vor.

### Quick-Menü (`shell/qml/QuickSettings.qml`)

* **Nur echte Schalter, keine Platzhalter.** Die Kacheln sind jetzt:
  **WLAN** (nur auf Geräten mit WLAN-Hardware), **Bluetooth**, **Mikrofon**
  (stumm), **Leistung**, **Nachtlicht**, **Bitte nicht stören**
  (Windows' „Focus", `Notifications.doNotDisturb`) und **Wach bleiben**
  (Caffeine des Compositors, `Access.caffeine`). Die Kacheln des
  Referenzbilds ohne Funktion – die frühere Netzwerk-Info-Kachel,
  „Flugzeugmodus", „Barrierefreiheit" und „Liveuntertitel" – sind entfernt.
* **Die Leistungs-Kachel ist ein 3-Fach-Schalter** statt eines bloßen
  Energiespar-Schalters: ein Klick geht der Reihe nach durch
  **Energiesparen**, **Ausgeglichen** und **Maximale Leistung** (die Profile
  von power-profiles-daemon, in der Reihenfolge, die das System meldet,
  `Status.powerProfiles`). Kachel, Symbol und Beschriftung zeigen, wo es
  gerade steht; in Akzentfarbe leuchtet sie, sobald ein Profil gewählt ist,
  das nicht „Ausgeglichen" ist.
* **Kachelbeschriftungen** laufen auf **zwei Zeilen** um („Flugzeug-modus"
  im Vorbild); die Kachel wächst mit, die Reihe folgt – statt der festen
  82 Einheiten.
* **Die Linien des Vorbilds**: eine über dem Lautstärke-Bereich und eine über
  dem Fußbereich (dort mit dem eigenen, etwas dunkleren Hintergrund).
* **Der Pfeil am Lautstärke-Regler** trägt jetzt das Ausgabe-Symbol des
  Vorbilds (Regler-Knopf oben, Lautsprecher mit Wellen darunter) und daneben
  den Chevron. Das Symbol ist neu als Vektor nachgezeichnet:
  `shell/assets/audio-output.svg` (in der Shell als Ressource, wie die
  Taskleisten-Symbole).
* Deutsche Texte berichtigt: „Energy///Saver" → **Energiesparmodus**,
  „Airplane mode" → **Flugzeugmodus**, dazu die bis dahin englischen
  Zeilen der Untermenüs (WLAN/Bluetooth/Anzeige/Lautstärke, „Zurück",
  „Stummschalten", …).

### Rechtsklickmenü (`shell/qml/MenuPanel.qml`, `shell/qml/Wallpaper.qml`)

* **Windows 11's eigene Symbole.** Das Vorbild zeigt die Symbole des Systems,
  nicht die des Icon-Themes. Deshalb steckt jetzt **Segoe Fluent Icons**
  (Microsofts Zeichensatz, dasselbe TTF wie in den Einstellungen) in der
  Shell (`shell/CMakeLists.txt`, `shell/src/main.cpp`), und `MenuPanel.qml`
  versteht an einem Eintrag `glyph` (das Zeichen) sowie `glyphBadge` /
  `glyphBadgeColor` (das kleine Abzeichen unten rechts, z. B. das blaue
  Zahnrad der Anzeigeeinstellungen). Fehlt `glyph`, bleibt alles wie vorher
  (Theme-Symbol wie bei einem `icon`).
* Das **Desktop-Menü** (`desktopEntries()` in `Wallpaper.qml`) benutzt die
  Zeichen aus dem Vorbild:

  | Eintrag | Zeichen |
  |---|---|
  | Ansicht | `\uE80A` (vier Quadrate) |
  | Sortieren nach | `\uE8CB` (Pfeil auf/ab) |
  | Aktualisieren | `\uE72C` (Kreis-Pfeil) |
  | Neu | `\uECC8` (Plus im Kreis, **in der Akzentfarbe**) |
  | Anzeigeeinstellungen | `\uE7F4` + Abzeichen `\uE713` (Monitor + Zahnrad, Akzent) |
  | Anpassen | `\uE771` (Pinsel) |
  | In Terminal öffnen | `\uE756` (Eingabeaufforderung) |
  | Weitere Optionen anzeigen | `\uE8A7` (Fenster mit Pfeil) |

  Das Tastenkürzel „(Umschalt+F10)" am letzten Eintrag ist weg – das Vorbild
  zeigt keines (die Taste geht weiter).
* Deutsche Texte auf die Begriffe von Windows 11 gebracht:
  „Anzeigen" → **Anzeigeeinstellungen**, „Personalisieren" → **Anpassen**,
  „Im Terminal öffnen" → **In Terminal öffnen**,
  „Mehr Optionen anzeigen" → **Weitere Optionen anzeigen**.

### Bluetooth

Das Vorbild zeigt eine Bluetooth-Kachel; der Rechner hat den Adapter (hci0),
aber es fehlte der BlueZ-Dienst. Nachinstalliert und dauerhaft aktiviert:

```bash
sudo pacman -S bluez
sudo systemctl enable --now bluetooth.service
```

Erst damit liefert `vela-bluetooth` „verfügbar", und Bluetooth- (und früher
auch Flugzeugmodus-)Kachel erscheinen.

## Startmenü (Windows 11 25H2 / 26H2)

Das Referenzbild `MicaDesktop-Startmenu.jpg` zeigt das **neue** Startmenü
(den Ein-Seiten-Aufbau ab KB5067036): Suche, „Angeheftet", darunter „Alle", und
die Fußzeile mit Konto und Netz-Schalter. Es ist ein 1:1-Ausschnitt aus einem
1440p-Screenshot, die Maße sind also echte Pixel — daran ist alles ausgerichtet.

### `shell/src/appmodel.cpp` / `.h` (neue Daten)

Diese Übersicht braucht Kategorien, und die liest Vela jetzt aus den
`.desktop`-Dateien (`Categories=`):

* `Entry::categories` – die freedesktop-Kategorien des Eintrags.
* `categoryKey()` – bildet sie auf **Windows' eigene Rubriken** ab
  (`productivity`, `utilities`, `social`, `entertainment`, `music`,
  `creativity`, `games`, `education`, `other`). Eine feste Reihenfolge
  entscheidet, damit z. B. Steam (`Network;FileTransfer;Game`) unter **Spiele**
  landet und nicht unter Soziales.
* `visibleApps()` – die gerade sichtbaren Apps als einfaches Array, damit alle
  drei Ansichten dieselbe Liste zeigen können.
* `categoryGroups()` – die Apps nach Rubrik, die **vollste zuerst** (Windows
  zeigt die meistgenutzten oben), „Weitere" immer zuletzt.

Die deutschen Rubriknamen stehen bewusst in QML (`qsTr`), weil dort die
Übersetzungskataloge liegen: Produktivität, Dienstprogramme & Tools, Soziales,
Unterhaltung, Musik, Kreativität, Spiele, Bildung, Weitere.

### `shell/qml/StartMenu.qml`

* **Ein durchgehendes, scrollbares Blatt** statt getrennter Seiten: oben die
  Suche (mit Lupe in der Akzentfarbe und dem Text „Nach Apps, Einstellungen und
  Dokumenten suchen"), darunter „Angeheftet" und „Alle". Über der Suche **und**
  unter dem Blatt liegt je ein **etwas dunkleres Band** (`#1c1c1c` gegen
  `#242424`), wie im Referenzbild; das Suchfeld darin ist `#202020`.
* **„Angeheftet"** zeigt zwei Reihen; gibt es mehr, erscheint rechts am Titel
  „Alle anzeigen" / „Weniger anzeigen" (Windows 25H2) — **kein Chevron**, denn
  in Windows klappt dort nichts ein. **Ohne Anheftungen verschwindet der
  Bereich samt Überschrift**, dann steht „Alle" oben.
* **Die Ansicht „Alle" hat drei Ansichten** (Auswahl-Flyout an „Ansicht:"):
  * **Kategorie** – die Rubriken als Karten: ein Feld mit bis zu vier
    App-Symbolen, der Name darunter. Ein Klick lässt die **Kachel zu einer
    großen Fläche im Vordergrund wachsen**, genau wie in Windows (nachgemessen
    an einem Screenshot des Originals): 54 % der Menübreite, mittig, der
    Rubrikname groß und zentriert oben, darunter die Apps als Kacheln im
    Raster (vier je Reihe, scrollbar). Das Menü bleibt dahinter sichtbar; ein
    Klick daneben oder Esc schließt die Fläche.
  * **Raster** – alphabetisch, 8 Symbole je Reihe.
  * **Liste** – eine **einspaltige, scrollbare Liste** aus Symbol und Name.
* **Aufbau der App-Fläche:** eine `ListView` mit einer Zeile je Reihe — vier
  Kategoriekarten, acht Raster-Kacheln oder eine Listenzeile. Die geöffnete
  Rubrik liegt als eigene Fläche (mit Schatten) darüber.
* **Maße wie das Referenzbild, in der Größe, in der es betrachtet wird** (der
  1440p-Ausschnitt liegt in Gwenview bei 81 %): Panel **706 × 728** (5 % über
  dem Bild, damit die Kacheln Luft haben), Außenecken-Radius **12**, Innenrand
  **44** (Kartenreihe und Fußzeile gleich weit innen, wie im Bild), Band oben
  48, Fußzeile 49, 8 Spalten für Angeheftetes/Raster, Kategorie-Zelle 146 mit
  Karte 130 (Icon 30), Rubriktitel **12** px (gemessen: das Bild zeigt
  63 px Breite für „Angeheftet"), „Ansicht: …" 13 px.
* **Die Symbole einer Kategoriekarte folgen Windows' App-Fach:** ein Programm
  oben links, zwei füllen die obere Reihe, drei nehmen unten links dazu, vier
  füllen die Karte. Ab fünf bleiben drei groß und der Rest wird als **kleines
  2×2-Kluster** ins vierte Feld gesetzt (sieben also: zwei oben, eins unten
  links, vier klein unten rechts). Die Symbole sind über die ganze Karte
  verteilt (Mittenabstand 55, wie im Referenzbild gemessen).
* **Kacheln mit Luft:** Beschriftung 11 px, `WordWrap` statt `Wrap` (ein langes
  Wort wird abgeschnitten, nicht mitten durchgebrochen) und je 9 Einheiten
  Rand — die Kacheln kleben nicht mehr aneinander.
* **Farben genau wie das Referenzbild**: die Shell-Flächen sind im Dark Mode
  **deckend und neutral** — `#242424` Panel, `#1c1c1c` Bänder/Taskleiste,
  `#2c2c2c` Menüs, Suchfeld `#202020`. Vorher waren sie leicht blaustichig
  (0.16 statt 0.14 Blau) und das Suchfeld heller als das Panel.
* **Fußzeile wie im Vorbild**: Konto links (heller Kreis mit dunkler Person,
  wie Windows' Standardbild); rechts drei Symbole aus **Segoe Fluent Icons** —
  Ordner (öffnet Vela Files), Zahnrad (Vela-Einstellungen) und Netz (das
  Energie-Menü: Energiesparmodus, Abmelden, Neu starten, Herunterfahren). Das
  Energie-Menü **schließt wieder**, sobald irgendwo daneben geklickt wird.
* Die frühere feste Überschrift „Alle Apps"/„Results" ist weg; Tastaturführung
  und Rechtsklick-Menüs der Kacheln bleiben.

### Hilfswerkzeuge, die keine Apps sind

`shell/src/appmodel.cpp` lässt jetzt die reinen Werkzeuge weg, die eine
Toolkit- oder Systeminstallation mitbringt und die niemand von Hand startet —
wie Windows seine eigenen versteckt. Ausgeblendet werden: **Qt Assistant, Qt
Widgets Designer, Qt Linguist, Qt D-Bus Viewer, Qt V4L2 test/video capture
utility, Hardware Locality lstopo** und **Vela Report** (auch unter einem
anderen Dateinamen, z. B. `qt6-designer`). Die Liste steht als `isHelperApp()`
in einer Zeile und ist leicht zu erweitern; aus einer `.desktop`-Datei auf dem
Desktop lassen sie sich weiterhin starten.

### `common/controls/Theme.qml` (Dark Mode deckend und neutral)

Die Panels zeigten im Dark Mode das Wallpaper durch (Acryl mit 0,62–0,78
Deckkraft) — auf dem Bildschirm also orange statt grau. Die **Referenzbilder
sind flächige Grautöne** (`#242424` Panel, `#1c1c1c` Taskleiste/Fußzeile,
`#2c2c2c` Menüs). Der Dark Mode ist deshalb **deckend und farbneutral** und
trifft diese Töne genau; vorher war zusätzlich ein leichter Blaustich drin
(0.16 statt 0.14 Blau). Im **Light Mode bleibt es bei Acryl**, wie gewünscht.
Betrifft Taskleiste, Start-, Schnellmenü, Benachrichtigungen und die
Rechtsklickmenüs der Shell.

## Bauen und einspielen

```bash
# Quelle holen (nur v0.1.1, die installierte Version):
git clone https://github.com/vela-desktop/vela.git vela
cd vela && git checkout v0.1.1

# Diesen Patch anwenden:
git apply ~/Dokumente/Standardprojekt/vela-shell-taskleiste.patch
#   (zusammen mit vela-settings-einstellungen.patch: daraus kommt
#    settings/assets/fonts/SegoeFluentIcons.ttf, das die Shell für die
#    Menü-Symbole einbettet – ohne die zweite Datei bricht das Konfigurieren ab)

# Nur die Shell bauen (Compositor/Tools/Report aus):
cmake -G Ninja -B build \
  -DVELA_BUILD_COMPOSITOR=OFF -DVELA_BUILD_TOOLS=OFF \
  -DVELA_BUILD_REPORT=OFF -DVELA_BUILD_POLKIT=OFF \
  -DVELA_BUILD_SHELL=ON -DCMAKE_BUILD_TYPE=Release
ninja -C build vela-shell

# Einspielen (atomar, sonst „Text file busy“), danach startet der
# Supervisor des Compositors die Shell von selbst neu:
sudo cp build/shell/vela-shell /usr/bin/.vela-shell.new
sudo chmod 755 /usr/bin/.vela-shell.new
sudo mv -f /usr/bin/.vela-shell.new /usr/bin/vela-shell
pkill -x vela-shell
```

Die Shell ist ein eigener Prozess; `vela-compositor -s /usr/bin/vela-shell`
startet sie sofort neu, ein Ab-/Anmelden ist nicht nötig.

Die vorher installierte Shell liegt als Sicherung in
`.backup/vela-shell.vorher.bak` (und zusätzlich als Paket-Original in
`/var/backups/vela-0.1.1-orig/vela-shell`).

## Nebenbei geändert (direkt in der Live-Konfiguration, nicht im Quellcode)

Nichts. Die übrigen Taskleisten-Einstellungen (Ausrichtung, Pins, Uhr)
bleiben wie in `~/.config/Vela/vela-shell.conf`.

## Sprache: Deutsch dazu

Dieser Patch enthält auch den gemeinsamen Sprachteil des Desktops
(`shell/src/language.h`): Vela versteht jetzt neben Englisch und Italienisch
auch **Deutsch** (`language=de` in `~/.config/vela/vela.conf`, oder wenn das
System deutsch ist), und die Shell hat ihren eigenen Katalog
`shell/i18n/vela-shell_de.ts`. Die deutschen Kataloge der Apps liegen im
anderen Patch (`vela-settings-einstellungen.patch`); zum Bauen beide anwenden.
Details stehen in `AENDERUNGEN-Einstellungen.md`.
