# Vela Files: Dateimanager (Windows-11-/MicaDesktop-Look)

Diese Änderungen passen **Vela Files** (`vela-files`, der Datei-Manager) und
den Datei-Übertragungs-Teil der Shell an die Referenzbilder aus
`~/Downloads/Desktop-ziel` an (`MicaDesktop-FileExplorer-InFolder.jpg`,
`DateiExplorer single.png`, `DateiExplorer single erweitert.png`,
`DateiExplorer Multi.png`, `DateiExplorer Ordner picker.png`).

Betroffene Programme: **vela-files** (Explorer), **vela-shell** (das Fenster
der laufenden Aktionen). Basis: Vela **v0.1.1**.

## Was war das Problem

* Übertragungen meldeten sich als **Mitteilung** („Dateiübertragung
  abgeschlossen / unterbrochen", im Text „… wird nach … verschoben",
  „Abgebrochen"). Windows 11 zeigt stattdessen ein **eigenes Fenster**:
  „3 ausgeführte Aktionen", je Vorgang eine Karte mit Prozent, Pause,
  Schließen und — auf Wunsch — einem Geschwindigkeitsgraphen.
* Der Fortschritt stand zusätzlich als kleines Panel **im Explorer-Fenster**.
* Für andere Apps gab es **kein Ordner-Auswählen** (kein Bildschirm, die
  Vorlage war nur ein Vorbild).
* In der Liste (Details) waren **Fotos, Videos und Anwendungen** nur generische
  Dokument-Symbole; das Referenzbild zeigt dort kleine Vorschauen bzw. das
  Symbol der Anwendung.
* Das Suchfeld rechts zeigte „Suchen<Ordnername>" (die Übersetzung hatte das
  Leerzeichen geschluckt). Windows: `In "<Ordner>" suchen`.

## Was jetzt anders ist

### Das Fenster der laufenden Aktionen (`shell/qml/FileOperations.qml`, neu)

Ein eigenes Shell-Fenster, wie in Windows 11 (Maße am Referenzbild
nachgemessen: 448 breit, 32 hohe Titelzeile, 24 Rand, 15 hohe Leiste, 80 hoher
Graph):

* Es erscheint **sofort** mit dem ersten Vorgang und verschwindet mit dem
  letzten — **ohne Ein- und Ausblendverzögerung** (`PanelMotion` mit
  `instantEnter`/`instantExit`; die neue Eigenschaft `instantEnter` liegt in
  `common/controls/PanelMotion.qml`). Kein 5-Sekunden-Timer.
* **Schließen blockiert nie den nächsten Vorgang:** gemerkt wird, *welche*
  Karten beim Schließen zu sehen waren (`dismissed` ist eine Liste
  „Besitzer:Nummer", kein Ja/Nein). Ein Transfer, der danach beginnt, öffnet
  das Fenster wieder. (Ein einzelner Merker hatte zuvor alle weiteren
  Vorgänge verschluckt, sobald das Fenster einmal zugemacht worden war.)
* Schließen geht großflächig: **jeder Klick auf die Titelzeile**, **jeder Klick
  auf eine fertige (auch gescheiterte) Karte**, die drei Knöpfe und **Esc**
  (ein Klick auf freie Fläche holt vorher den Fokus). Die Funktion heißt
  intern `closeWindow()`, nicht `hide()` — `hide()` ist `QWindow`s eigene
  Methode, und eine gleichnamige QML-Funktion hätte den Merker nicht gesetzt.
* Titelzeile wie in Windows: Fortschrittsring, Titel, Minimieren, Maximieren
  (abgeblendet, Vela-Panels haben eine Größe), Schließen. Beide Knöpfe
  schließen das Fenster; der nächste Vorgang öffnet es wieder.
* Titel: bei **einem** Vorgang `n% abgeschlossen`, sonst
  `n ausgeführte Aktionen`.
* Je Vorgang eine Karte: `5 Elemente werden von <Quelle> nach <Ziel>
  kopiert` (die Ordner als Link-Blau, wie im Vorbild, mit dem **Ordnernamen**
  statt des ganzen Pfades), darunter groß `n% abgeschlossen` mit **Pause** und
  **Schließen**. Beim Anhalten steht `· Angehalten` dabei, der Knopf wird zum
  Abspielen.
* Zugeklappt: die schlichte Leiste (dunkler Track, Akzentfüllung, 1 px Rand,
  wie im Vorbild). Aufgeklappt („Mehr Details"): der **Geschwindigkeitsgraph**
  (Gitternetz, Fläche und weiße Linie, `Geschwindigkeit: 120 MB/s` unten
  rechts) und darunter `Name:`, `Restdauer:` und `Verbleibend:`.
* Der Graph zeigt die Geschwindigkeit **vom Anfang bis zum Ende der
  sichtbaren Zeitspanne über die ganze Breite**: die Stichproben (alle 500 ms,
  bis zu 120) laufen von der linken Kante zur rechten — der Balken beginnt
  also nie erst in der Mitte oder im ersten Viertel. Gesammelt wird ab dem
  ersten Moment der Karte, auch wenn der Graph zu ist, damit „Mehr Details"
  später den ganzen Verlauf zeigt.
* Mehrere Vorgänge stehen als Karten untereinander (scrollbar); fertige
  Vorgänge verschwinden nach kurzer Zeit von selbst, gescheiterte bleiben, bis
  der Benutzer sie schließt.
* Ganz unten ein Band mit `⌄ Mehr Details` / `⌃ Weniger Details` — es klappt
  alle Karten zugleich auf, wie in Windows.

### Keine Mitteilungen mehr für Dateivorgänge

* In `shell/src/main.cpp` ist die Verbindung des Übertragungs-Abschlusses auf
  den Benachrichtigungsdienst **entfernt**. Auch abgebrochene oder
  unterbrochene Übertragungen melden sich nicht mehr als Mitteilung: sie
  stehen im Fenster.
* `notifyTransferStartupFailure()` (`common/filetransferrequest.h`, von
  Explorer und Desktop benutzt) schickt keine `org.freedesktop.Notifications`
  mehr, sondern eine Zeile `file-error {message}` an den Socket der Shell. Die
  Shell (`shell/src/shellcontroller.cpp`) übersetzt die Überschrift selbst
  (`Die Dateiübertragung wurde nicht gestartet`) und hängt die Meldung als
  **gescheiterte Karte** in dasselbe Fenster. Eine gescheiterte Karte zeigt
  keinen Balken — der Fehler sagt alles.
* Ein **unerwartet beendeter Explorer** lässt seine laufenden Vorgänge nicht
  mehr verschwinden: sie werden zu gescheiterten Aktionen der Shell
  (`TransferMonitor::onOwnerChanged`), bleiben sichtbar und lassen sich örtlich
  schließen.

### Eine Karte geht immer weg

* Das **✕ einer Karte nimmt sie weg**: läuft der Vorgang noch, wird er
  **abgebrochen und die Karte geht** (Windows lässt keine „Storniert"-Leiche
  stehen) — der Explorer räumt ein vom Benutzer beendetes Fenster jetzt selbst
  weg (`if (ok || cancelled)` statt nur `if (ok)`, damit ein Fehler weiterhin
  zum Lesen stehen bleibt).
* Auch wenn der **Prozess schon weg** ist, verschwindet die Karte:
  `TransferMonitor::dismiss` nimmt sie sofort aus der Liste und sagt es dem
  Besitzer nur, wenn es ihn noch gibt. Ein Fenster, das sich nicht schließen
  lässt, ist schlimmer als ein Eintrag, der in einem toten Prozess stehen
  bleibt.
* Damit schließt sich das Fenster von selbst, sobald die letzte Karte geht.

### Läuft ein Explorer über ein Update hinweg

Die Shell glaubt nur Meldungen der **installierten** `vela-files` (der Pfad
von `/proc/<pid>/exe` muss passen). Wird das Paket im Betrieb ersetzt, liest
der Verweis `"/usr/bin/vela-files (deleted)"` — ein laufender Dateimanager
hätte dann still keine Fortschritte mehr gemeldet (genau das passierte beim
Testen: ein Transfer lief 6 GB lang ohne Fenster). Jetzt wird **derselbe Pfad
mit „ (deleted)"** ebenfalls anerkannt: der Pfad ist die Identität, und mehr
kann ein Angreifer ohne Schreibrecht in `/usr/bin` damit nicht.

### Ein Absturz beim Tippen (Altfehler aus v0.1.1)

Im Fenster springt Tippen zur nächsten Datei mit dem Namen
(`TabPage.qml` → `FolderModel::find(prefix, from)`). `from` ist
`currentIndex - 1`, also **-2**, wenn nichts markiert ist und das zweite
Zeichen getippt wird. In C++ bleibt ein negativer Rest negativ: `(from + i) % n`
wurde damit von hinten indiziert, **außerhalb der Liste** — zwei Buchstaben in
einem Ordner ohne Markierung und der Dateimanager stürzte ab (Speicherzugriff,
Kernspeicherabbild belegt: `FolderModel::find` → `QString::startsWith`).
`find` normalisiert `from` jetzt zuerst (`((from % n) + n) % n`) und kommt mit
leerer Liste klar; `tst_views.qml` prüft die Fälle -1, -2, 9999 und „nichts
davon". Der Fehler steckt unverändert in v0.1.1 — er ist nicht durch diese
Änderungen entstanden, aber mit ihnen behoben.

### Anhalten, Fortsetzen, Schließen (D-Bus)

* `explorer/src/fileops.cpp`: Der Kopier-Worker hält an (`std::atomic paused`,
  geprüft in `copyOne` und in der 4-MiB-Schleife), die Geräte-Sperren und die
  halbfertige temporäre Datei bleiben dabei stehen. Neue D-Bus-Punkte: `Pause`,
  `Resume`, `Dismiss` (neben `Cancel`).
* Ein neuer Signal `Detail(owner, id, source, destination, count, move, paused)`
  trägt, was sich nicht mit jedem Fortschrittstakt ändert (Quelle, Ziel,
  Anzahl, Verschieben, angehalten) — der 100-ms-Takt bleibt ein Signal.
* `shell/src/transfermonitor.cpp` sammelt die Vorgänge aller Explorer
  (`Detail`, `Pause`/`Resume`/`Dismiss` per Methodenaufruf) und stellt sie
  erstmals auch als **stabiles Item-Modell** bereit (`jobModel`): ein
  Fortschrittstakt ändert eine Zeile, statt die ganze Liste neu zu bauen — nur
  so behalten die Karten (und ihre Graphen) ihre Identität.
* Vom Explorer mitgelieferte Zustände: `paused`, `source`, `destination`,
  `count`, `move`.

### Fotos, Videos und Anwendungen klein anzeigen

* `explorer/src/foldermodel.cpp`: Eine `.desktop`-Datei bekommt **ihr eigenes
  Symbol** (`Icon=` aus der Datei, im Worker-Thread gelesen) und den Typ
  `Anwendung` — wie Windows, das ein Programm zeigt und kein Dokument.
* `explorer/qml/FileIcon.qml`: die **Vorschau** (Miniaturbild) wird jetzt bei
  **jeder** Größe benutzt, also auch im 16-px-Symbol der Liste. Windows zeigt
  dort ebenfalls kleine Vorschaubilder.
* `shell/src/filethumbnails.cpp`: Für Videos macht Vela die Miniatur jetzt
  **selbst** mit **ffmpeg** (ein Bild bei Sekunde 1, sonst das erste Bild,
  skaliert) und legt sie wie bisher im gemeinsamen
  `~/.cache/thumbnails`-Zwischenspeicher ab — Dolphin und Nautilus sehen sie
  also auch. Ohne ffmpeg bleibt es beim Symbol des Dateityps (das Verhalten von
  vorher). Bilder und PDFs wie zuvor.

### Das Suchfeld (`explorer/qml/AddressBar.qml`)

`Search "%1"` → `In "%1" suchen`, mit dem Namen des geöffneten Ordners
(„In "share" suchen"). Vorher stand dort `Suchen` **ohne Leerzeichen** direkt
vor dem Namen.

### Ordner auswählen für andere Apps (`explorer/src/picker.*`, `explorer/qml/PickerBar.qml`, neu)

Wie in Windows ist das Ordner-Auswählen derselbe Explorer in einem eigenen
Betriebsart — aufrufbar von jeder App oder jedem Skript:

```sh
vela-files --pick-folder [wo]   # einen Ordner wählen
vela-files --pick-file   [wo]   # eine Datei wählen
```

* Nur Ordner sind wählbar (`FolderModel::foldersOnly` filtert Dateien schon im
  Modell heraus, so lässt sich in einen Ordner nur doppelklicken); im
  Datei-Modus sind beide da.
* Kein Tab-Streifen (wie in der Vorlage), Titel `Ordner auswählen` /
  `Datei auswählen`.
* Unten das Band wie in der Vorlage (79 hoch, heller als der Fensterkörper):
  `Ordner:` (bzw. `Datei:`) und darunter das Feld mit dem Ordner, der gewählt
  würde — der ausgewählte, sonst der geöffnete —, rechts die Knöpfe
  `Ordner auswählen` und `Abbrechen`. `Enter` bestätigt, `Esc` bricht ab.
* Die Antwort geht als **eine Zeile auf die Standardausgabe**; `Abbrechen`
  endet mit Status 1 und ohne Ausgabe. Das ist Vela's Vorlage für
  Datei-Dialoge: kein Portal, ein Prozess, eine Zeile.

### Der Name: Datei-Manager

Er heißt jetzt überall **Datei-Manager** (englisch `File Manager`, italienisch
`Gestore di file`): im Anwendungseintrag (`explorer/vela-files.desktop`,
`Name` und `GenericName`), im Fenstertitel („Downloads - Datei-Manager", der
Vela-Sitzungsteil kommt vom Fenster selbst), in der Fehlermeldung, die beim
Schließen während einer Übertragung kommt, und in der Meldung des
Fensters der laufenden Aktionen, wenn der Datei-Manager beendet wurde. Nur
Codekommentare, die von Windows' „File Explorer" sprechen, heißen weiter so.

### Das Desktop-Raster: 75 x 75 px pro Zelle (wie Windows 11)

Windows 11 legt seine Desktop-Symbole seit 22H2 in ein Raster von **75 x 75
px** pro Zelle (Registry: `IconSpacing` und `IconVerticalSpacing` = -1125,
geteilt durch 15 Twips pro Pixel), unabhängig von der Symbolgröße; das Symbol
selbst ist 48 px („Mittlere Symbole"). Bei 2560 x 1440 mit der 48-px-Taskleiste
ergibt das 34 Spalten und 18 Zeilen, also 612 Zellen.

Vela Files benutzte 80 x 94 (mittel) und 76 x 78 (klein) — die Symbole wirkten
dadurch klein und das Raster anders als in Windows. Jetzt sind es
**75 x 75** für beide Größen (groß bleibt bei 124 x 142), und die Symbolgrößen
sind schon wie in Windows: 96 / 48 / 32 px (Menü „Große / Mittlere / Kleine
Symbole", Ctrl+Shift+2/3/4). Gemessen am laufenden Desktop: Zeilenabstand
**75 px**. Spalten und Zeilen ergeben sich daraus von selbst (18 Zeilen bei
1440p, also 34 Spalten für 612 Zellen).

### Pixelgenau wie das Referenzbild: Farben und Bänder

Am Referenzbild (`MicaDesktop-FileExplorer-InFolder.jpg`) gemessen und
übernommen — **deckend**, nicht durchscheinend:

| Bereich | Farbe |
|---|---|
| Fensterkörper (die Titelzeile zeichnet der Compositor, Mica) | `#202020` |
| Registerband | `#212121` |
| Befehlsleiste | `#1a1a1a` |
| Dateibereich und Seitenleiste | `#191919` |
| Adress- und Suchfeld | `#383838` (Hover `#3f3f3f`) |
| aktive Registerkarte | `#2c2c2c` |

Vorher standen dort `Theme.layer`, `Theme.control` und die Mica-Fläche, die
den Hintergrund durchscheinen ließen; im Referenzbild ist der Dateibereich ein
sattes, neutrales `#191919`. Rundungen und Ränder waren schon richtig
(Fenster/Registerband 8, Felder 4, 1-px-Rahmen).

### Dieser PC als Standard, „BENUTZER" angepinnt, Schreibtisch und Startseite weg

* Das Fenster öffnet **„Dieser PC"** (vorher „Startseite"), und neue Tabs
  (Ctrl+T, „+") ebenso.
* Die **Startseite** ist aus der Seitenleiste verschwunden.
* **`/home/BENUTZER`** ist standardmäßig **angeheftet** (Schnellzugriff); eine
  bereits gespeicherte Liste wird einmalig ergänzt.
* Der **Schreibtisch** ist aus der Seitenleiste entfernt (Vela zeigt ihn als
  Desktop) — auch aus einer älteren gespeicherten Liste.
* Die **Statuszeile** sagte „2ANTRIEBE"/„9 elemente": die Fragmente der
  Übersetzung waren kaputt (großgeschrieben, klein, ohne Leerzeichen). Jetzt
  „2 Laufwerke", „9 Elemente", „1 Element", „Element ausgewählt",
  „Wird geladen…".

### Fenstertitel und deutsche Menüs (wie im Referenzbild)

* Der Fenstertitel ist jetzt **nur der Ordner** („Downloads") — wie in Windows.
  Vorher stand dort „Downloads - Datei-Manager": Qt hängt den Anwendungsnamen
  an einen abweichenden Titel an, deshalb ist der Anzeigename des
  Datei-Managers leer und der Name kommt weiter aus dem Anwendungseintrag
  (Taskleiste, Fensterliste, Startmenü).
* Der Datei-Manager hatte **englische Reste** in der Oberfläche: „New",
  „Recycle Bin", „Folders", „Delete", „Move", „Compress", „Share", „See more",
  „View", „Quick access" … Sie stammen aus früheren Übersetzungsläufen
  (`fixde.py` füllt nur *unfertige* Einträge, ein per Online-Übersetzung
  englisch gebliebener galt als fertig). Jetzt stehen sie im Wörterbuch `OVER`
  des Skripts: „Neu", „Papierkorb", „Ordner", „Löschen", „Verschieben",
  „Komprimieren", „Freigeben", „Mehr anzeigen", **„Anzeigen"** (wie im
  Referenzbild, vorher „Ansicht"), „Schnellzugriff". Der Datei-Manager hat
  damit **keinen einzigen englischen Rest** mehr (geprüft: kein Eintrag, dessen
  Übersetzung dem Original entspricht).
* Dasselbe für die auffälligsten Texte der Shell: Fenstermenü
  („Minimieren"/„Maximieren"), Desktop-Menü („Ausführen", „An Desktop
  anheften" …), Eigenschaften („Allgemein", „Berechtigungen", „Dateigröße:",
  „MIME-Typ:" …), Zwischenablage, Bluetooth- und Screenshot-Meldungen.
* **Was noch fehlt:** das Referenzbild gruppiert die Liste nach Datum
  („Heute", „Gestern", „Letzte Woche"). Vela Files zeigt die Zeilen ohne
  Gruppierung — das ist der letzte sichtbare Unterschied zum Referenzbild.

### Systemweit: alles Dateisystem-nahe gehört dem Datei-Manager

`session/mimeapps.list` (neu, installiert als `/etc/xdg/mimeapps.list`, die
systemweite Administratordatei — sie wird *nach* der eigenen Datei des
Benutzers gelesen) antwortet für **jeden Benutzer der Maschine** und für
Aufgaben, die ein Dateimanager erledigt:

* `inode/directory`, `x-directory/normal` — jeder Ordner, aus jedem Programm
* `x-scheme-handler/trash` — der Papierkorb
* Archive (`application/zip`, `x-tar`, `x-compressed-tar`, `x-7z-compressed`,
  `x-rar`, `vnd.rar`, `gzip`, `x-bzip2`, `x-xz`, `zstd`, `x-lzma`, `x-lz4`,
  `x-lzip`) — wie in Windows öffnet der Datei-Manager sie als Ordner
* `application/x-desktop`, `application/x-executable`, `application/x-shellscript`

Hmm, und zwar in der **Administratordatei** `/etc/xdg/mimeapps.list`: der
standardmäßige `<desktop>-mimeapps.list`-Weg (wie bei
`vela-portals.conf`) wird von `xdg-mime` hier **nicht** gelesen — getestet mit
`XDG_CURRENT_DESKTOP=Vela` und einem `text/html`-Eintrag, der ignoriert wurde.
Auf einer Maschine, die schon eine `/etc/xdg/mimeapps.list` hat (hier: die
Browser-Standards), werden die Zeilen **hineingemischt**, nichts geht verloren
(`text/html` bleibt bei Firefox, geprüft). `explorer/vela-files.desktop` meldet
dieselben Typen außerdem als `MimeType`, damit der Datei-Manager auch in
„Öffnen mit" auftaucht (mit `update-desktop-database /usr/share/applications`
aufgefrischt).

Belegt: `XDG_CURRENT_DESKTOP=Vela xdg-mime query default …` antwortet für
Ordner, Papierkorb, `application/zip`, `application/x-7z-compressed` und
`x-directory/normal` mit `vela-files.desktop`, für `text/html` weiter mit
`firefox.desktop`; `gio mime application/zip` (was GTK und damit der
Portal-Dienst benutzen) führt den Datei-Manager als Standard- *und* als
registrierte Anwendung.

### Datei-Dialoge anderer Apps: überall derselbe Picker (`portal/`, neu)

Andere Programme fragten das **Portalsystem** nach einem Datei-Dialog, und Velas
`session/vela-portals.conf` schickte das an den **GTK**-Anbieter — daher das
fremde, helle Fenster (Firefox „Ordner wählen", FilmCraft „Importieren").
Jetzt gibt es einen eigenen Anbieter:

* **`portal/src/main.cpp` (neu)**: `vela-portal`, ein winziger Dienst (Qt Core
  + D-Bus) und der Datei-Auswähler-Anbieter der Sitzung. Er nimmt
  `org.freedesktop.impl.portal.FileChooser` (`OpenFile`, `SaveFile`,
  `SaveFiles`, Eigenschaft `version`) auf `/org/freedesktop/portal/desktop` an
  und ruft dafür **denselben Picker** wie auf der Kommandozeile:
  `vela-files --pick-folder/--pick-file/--pick-save …`. Dessen Antwort (eine
  Zeile auf der Standardausgabe) wird zur `file://`-URI; bricht der Benutzer
  ab, antwortet er mit `1` („abgebrochen"). Titel und Beschriftung des Knopfes
  kommen von der App (`--title`, `--label`), der Startordner aus
  `current_folder`/`current_file`.
  Zwei Eigenheiten der Schnittstelle, die Zeit gekostet haben und im Code
  stehen: die Antwort hat **zwei** Rückgabewerte (deshalb `QDBusVirtualObject`
  statt eines Slots), und die `a{sv}`-Optionen kommen als **rohes
  D-Bus-Argument** an, nicht als Map.
* **`portal/vela.portal` (neu)**: die Anmeldung als Anbieter
  (`DBusName=org.freedesktop.impl.portal.desktop.vela`, `UseIn=vela`) — ohne
  sie kennt der Vordienst keinen Anbieter „vela".
* **`portal/org.freedesktop.impl.portal.desktop.vela.service.in` (neu)**: die
  D-Bus-Aktivierung (der Vordienst startet den Dienst bei Bedarf).
* **`session/vela-portals.conf`**: `org.freedesktop.impl.portal.FileChooser=vela`
  (Bildschirmfotos/-aufnahme bleiben bei `wlr`).
* **`session/vela-session-env`** und die Starter von Shell und Explorer setzen
  **`GTK_USE_PORTAL=1`**: GTK-Programme (Firefox, FilmCraft/WebKitGTK) fragen
  dann den Portal-Dienst statt ihren eigenen hellen Dialog zu zeichnen. Apps,
  die Vela startet, erben die Umgebung ihres Starters; der Eintrag in der
  Sitzungsumgebung gilt für neue Anmeldungen.
* **Neu installiert** werden dabei:
  `/usr/lib/vela/vela-portal`, `/usr/share/dbus-1/services/org.freedesktop.impl.portal.desktop.vela.service`,
  `/usr/share/xdg-desktop-portal/portals/vela.portal`.

**Grenzen (bewusst):** Qt/KDE-Programme (Kate, Konsole, Dolphin …) benutzen
weiterhin den KDE-Dialog, nicht den Portal-Weg; dafür müsste die Sitzung
`QT_QPA_PLATFORMTHEME=xdgdesktopportal` setzen, was Qt-Programmen zugleich die
KDE-Symbole nehmen kann. Ein bereits laufendes Programm muss einmal neu
gestartet werden, damit es den Portal-Weg nimmt.

### Kein Fortschritts-Panel mehr im Explorer-Fenster

`explorer/qml/ProgressPanel.qml` und sein QML-Test sind entfallen (ebenso der
Attrappen-`Ops` in `explorer/tests/views_test.cpp`): der Fortschritt lebt
einzig im Fenster der laufenden Aktionen, wie in Windows.

### ffmpeg

Für die Video-Vorschauen wird **ffmpeg** gebraucht. Installiert ist der volle,
geteilte Build (`ffmpeg 2:9.0.2-3`, `ffmpeg`, `ffprobe`, `ffplay`,
`libavcodec.so.63`), jetzt zusätzlich als ausdrücklich installiert markiert
(`pacman -D --asexplicit ffmpeg`), damit ihn nichts als Waise entfernt. Ein
neuerer Build liegt in den Quellen nicht (CachyOS führt keine eigene
v3-Variante); die Bild-, Video- und PDF-Vorschauen hängen nicht davon ab, es
fehlten sonst nur die Videobilder.

## Bauen und einspielen

```sh
# Quelle holen (nur v0.1.1, die installierte Version):
git clone --depth 1 --branch v0.1.1 https://github.com/vela-desktop/vela
cd vela

# Diese Patches anwenden (beide zusammen: common/ und explorer/ verteilen sich
# darauf):
git apply ../vela-shell-taskleiste.patch
git apply ../vela-settings-einstellungen.patch

# Bauen (Compositor/Tools/Report aus):
cmake -G Ninja -B build -DVELA_BUILD_COMPOSITOR=OFF -DVELA_BUILD_TOOLS=OFF \
      -DVELA_BUILD_REPORT=OFF -DVELA_BUILD_POLKIT=OFF -DVELA_BUILD_SHELL=ON \
      -DCMAKE_BUILD_TYPE=Release
ninja -C build vela-shell vela-settings vela-files vela-lock

# Einspielen (atomar, sonst „Text file busy"); die Shell startet danach von
# selbst neu (Supervisor des Compositors):
for p in shell:vela-shell settings:vela-settings explorer:vela-files lock:vela-lock; do
  d=${p%%:*}; b=${p##*:}
  sudo cp "build/$d/$b" /usr/bin/.new && sudo chmod 755 /usr/bin/.new && sudo mv -f /usr/bin/.new "/usr/bin/$b"
done
```

## Sprache: Deutsch dazu

Die deutschen Texte stehen in `shell/i18n/vela-shell_de.ts`,
`explorer/i18n/vela-files_de.ts` (usw.) und werden über
`werkzeuge/fixde.py` gepflegt: erst `ninja -C build vela-shell_lupdate
vela-files_lupdate`, dann `python3 fixde.py`. Neue feste Übersetzungen
(Fenster der Aktionen, Suche, Auswähler, Anwendung) stehen im Wörterbuch
`OVER` dieses Skripts.

## Belegt durch

* Screenshots gegen die Referenzbilder: zugeklappte und aufgeklappte Karte
  (mit Graph und Details), mehrere Vorgänge untereinander, das
  Ordner-Auswählen mit seiner Fußzeile.
* Ein echter Kopiervorgang über `vela-files --vela-transfer copy <Ziel> --
  <Quelle>`: Fenster erscheint **sofort**, der Balken wächst, „Mehr Details"
  zeigt `Geschwindigkeit:`/`Restdauer:`/`Verbleibend:`; nach dem Ende schließt
  es sich von selbst.
* Anhalten/Fortsetzen über D-Bus: die Zieldatei blieb 5 s stehen und wuchs
  nach `Resume` weiter (und `Cancel` beendete sie).
* Ein Ziel, das es nicht gibt: **keine Mitteilung**, sondern die gescheiterte
  Karte im Fenster (`Die Dateiübertragung wurde nicht gestartet` /
  `Der Zielordner ist nicht vorhanden.`).
* Die kleinen Vorschauen: ein Ordner mit zwei Bildern, einem Video und einer
  `.desktop`-Datei zeigt zwei Miniaturbilder, ein Videobild (mit ffmpeg
  erzeugt) und das Kate-Symbol mit dem Typ `Anwendung`; das Suchfeld rechts
  liest `In "klein" suchen`.
* Testreihen (eigener Bau mit `-DVELA_BUILD_TOOLS=ON`):
  `vela-transfer-monitor-test` **14/14**, `vela-files-views-test` **24/24**
  (Qt Quick Test; die acht Fälle des entfallenen Fortschritts-Panels sind mit
  ihm gegangen, dafür der Absturzfall beim Tippen dazu), `vela-files-test`
  (Dateivorgänge, Datenverlust-Fälle) **52/52**, und die Shell-Tests
  (`vela-shell-test`, Qt Quick Test) mit fünf Fällen für das Fenster der
  laufenden Aktionen: eine gescheiterte Karte geht auf einen Klick, die
  Titelzeile schließt, Pause und Abbrechen kommen an, die letzte Karte
  schließt das Fenster, und ein **neuer** Vorgang öffnet es trotz vorherigem
  Schließen wieder. Die Attrappen dafür: `shell/tests/FakeTransfers.qml`. Zum Vergleich: der unveränderte v0.1.1-Checkout besteht die
  Ansichts-Tests mit 31/31 — die Differenz sind genau die entfernten acht
  Fälle des Panels.
