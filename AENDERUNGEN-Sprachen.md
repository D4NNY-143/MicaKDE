# Sprachen: Englisch, Französisch, Spanisch, Deutsch, Italienisch

Vela ist jetzt in **fünf Sprachen** übersetzt. Englisch ist die Sprache im
Quellcode (`qsTr`/`tr`), die anderen vier liegen als Qt-Übersetzungen daneben
und werden in die Programme eingebaut.

## Was sich geändert hat

* **Französisch** und **Spanisch** sind **neu** — für alle Programme.
* **Italienisch** war unvollständig (u. a. 293 offene Texte in den Einstellungen,
  66 in der Shell) und ist jetzt **vollständig**.
* **Deutsch** war vollständig; es wurde an die gemeinsame Begriffsregel
  angeglichen.
* Die **Sprachauswahl** (Einstellungen › Zeit und Sprache › **Vela language**)
  kennt jetzt alle vier Sprachen neben „Wie das System“.

## Wo die Kataloge liegen

Je Programm ein Katalog je Sprache (`<programm>_<sprache>.ts`, kompiliert zu
`<programm>_<sprache>.qm` und in das Programm eingebettet):

| Programm | Katalog(e) | Nachrichten |
|---|---|---|
| `vela-settings` | `settings/i18n/vela-settings_{de,fr,es,it}.ts` | 1047 |
| `vela-shell` | `shell/i18n/vela-shell_{de,fr,es,it}.ts` | 464 |
| `vela-files` | `explorer/i18n/vela-files_{de,fr,es,it}.ts` | 277 |
| `vela-lock` | `lock/i18n/vela-lock_{de,fr,es,it}.ts` | 3 |
| `vela-polkit-prompt` | `polkit/i18n/vela-polkit-prompt_{de,fr,es,it}.ts` | 14 |

Damit: **1805 Texte je Sprache**, 4 Sprachen = 7220 Übersetzungen.

## Die Regel: englisch bleibt englisch

Absichtlich englische Begriffe werden **in keiner Sprache** übersetzt. Die Liste
steht an zwei Stellen bereit — beim Erstellen (`KEEP`) und beim Zusammenfügen —
und umfasst:

* **Windows-Features:** `Sticky keys`, `Toggle keys`, `Filter keys`,
  `Mouse keys`, `Snap`, `Snap left`, `Snap right`, `Task view`, `Night light`,
  `Widgets`
* **Eigennamen:** `Vela`, `Proton`, `Proton-CachyOS (Latest)`,
  `Proton-CachyOS 10.0 (Sunset)`, `MangoHud`, `AdGuard Home`, `AdGuard DNS`,
  `Steam`, `Cloudflare`, `Quad9`
* **Kürzel/Technik:** `MTU`, `IPv4`, `IPv6`, `DNS`, `MAC`, `PIN`, `USB`, `EDID`

Deutsch und Italienisch wurden auf diese Regel gebracht — z. B. ist aus
„Einrastfunktion“ jetzt **Sticky keys** und aus „Nachtlicht“ **Night light**
geworden.

**Achtung, zwei Bedeutungen von `&`** (das war eine Fehlerquelle):

* **`&` in einem Wort** ist ein Merkbuchstabe (Menü-Kürzel), z. B. `&Copy`,
  `Re&name`. Er bleibt erhalten — Velas Menüs blenden ihn aus
  (`shell/qml/MenuPanel.qml`).
* **`&` zwischen zwei Wörtern** (mit Leerzeichen) heißt **„und“** — z. B.
  `Bluetooth & devices`, `Time & language`. Das ist eine normale Beschriftung,
  dort darf **kein `&`** stehen. Diese 13 Texte sind fest übersetzt:
  „Bluetooth und Geräte“, „Zeit und Sprache“, „Netzwerk und Internet“,
  „Datenschutz und Sicherheit“, „Datum und Uhrzeit“, „Leistung und Akku“,
  „Skalierung und Layout“, „Helligkeit und Farbe“,
  „App- und Browsersteuerung“, „Geräteleistung und -integrität“,
  „Firewall und Netzwerkschutz“, „Viren- und Bedrohungsschutz“,
  „Dienstprogramme und Tools“ — und entsprechend auf Französisch (`et`),
  Spanisch (`y`) und Italienisch (`e`).

## Wie es funktioniert

* Auswahl über `language=` in `~/.config/vela/vela.conf`: `de`, `fr`, `es`,
  `it`, `en` — oder leer („wie das System“).
* `shell/src/language.h` lädt `:/i18n/<programm>_<sprache>.qm`, setzt die
  Standard-Locale (Datums-, Monats- und Tagesnamen folgen) und lädt bei
  Änderung neu, ohne Neustart. Alle fünf Programme nutzen diesen Weg.
* Die Auswahl steht in
  `settings/qml/pages/TimeLanguagePage.qml`
  (`["", "de", "en", "es", "fr", "it"]`), Anzeige nach Sprachnamen wie auf
  Windows.
* In `CMakeLists.txt` jedes Programms sind die vier Kataloge in `TS_FILES`
  eingetragen (`qt_add_translations`), ebenso die Ziele `…_lupdate` und
  `…_lrelease`.

## Erstellt mit einem Schwarm von KI-Subagenten

Übersetzt wurde **von KI-Subagenten selbst**, nicht über einen
Übersetzungsdienst. Elf Agenten teilten sich die Arbeit auf (je Sprache und
Programm eigene Dateien); gearbeitet wurde über eine Zwischendatei
(`{„source“, „translation“}` je Zeile), die danach in die `.ts`-Dateien
eingesetzt wurde. Pluralformen wurden von Hand festgelegt.

**Ehrlicher Hinweis:** Die kurzen Oberflächentexte sind geprüft, die langen
Beschreibungstexte stammen aus der KI-Übersetzung und sollten bei Gelegenheit
von Muttersprachlern durchgesehen werden. Rechtschreib- oder Tonfehler sind
möglich; die Struktur (Platzhalter, Merkbuchstaben, englische Begriffe) ist
geprüft.

## Prüfung

`lrelease` meldet für jeden Katalog **0 unfertige** Übersetzungen; die
Programme bauen mit allen vier Sprachen, und jede Sprache ist in jedem Programm
als Ressource eingebettet (`:/i18n/<programm>_<sprache>.qm`).

Die Sprachpakete sind geprüft (`lrelease`: 0 unfertig), und die Programme bauen
mit allen vier Sprachen. Bildschirmaufnahmen der laufenden Oberfläche wurden
bewusst **nicht** beigelegt — sie zeigten Benutzername und Rechnerdaten.

## Weitere Sprache hinzufügen

1. Neue Kataloge `..._<sprache>.ts` anlegen (Struktur aus einer vorhandenen
   Datei; `language`-Kopf setzen).
2. In `CMakeLists.txt` in `TS_FILES` eintragen.
3. In `shell/src/language.h` den Sprachcode in `configured()`, `effective()` und
   der Locale-Zuordnung ergänzen.
4. In `TimeLanguagePage.qml` Modell und Code-Liste erweitern.
