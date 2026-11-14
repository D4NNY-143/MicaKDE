# Umbenennung: Vela → Mica, und der Fork-Hinweis

Das Projekt heißt jetzt **Mica**. Alles, was „Vela“/„vela“ hieß, wurde im
**Projekt** umbenannt — bewusst **nicht** in der gerade laufenden Installation
(`/usr/bin/vela-settings` bleibt unangetastet, wie gewünscht). Nach einem
Neubau entsteht also ein Mica-Desktop.

## Was umbenannt wurde

* **Programme/Binärdateien:** `mica-shell`, `mica-compositor`, `mica-settings`,
  `mica-files`, `mica-lock`, `mica-portal`, `mica-polkit-prompt`,
  `mica-report`, `mica-session`, `mica-bluetooth-ui` …
* **CMake:** Projekt `mica`, Ziele und Bibliotheken `libmica-*`, Optionen
  `MICA_BUILD_*`
* **QML-Module:** `Mica.Controls`, `Mica.Shell`, `Mica.Settings`,
  `Mica.Files`, `Mica.Bluetooth.*`
* **Konfiguration:** `~/.config/mica/mica.conf` (vorher `vela/vela.conf`)
* **D-Bus/Portal:** `org.mica.*`, `org.freedesktop.impl.portal.desktop.mica`,
  `mica.portal`
* **Sitzung:** Sitzungsdatei `mica.desktop`, Dienst `mica-session`,
  `DesktopNames=Mica;`
* **Umgebung:** Variablen `MICA_*` (vorher `VELA_*`)
* **Übersetzungen:** `mica-settings_de.ts` … und die eingebetteten Ressourcen
  `:/i18n/mica-settings_*.qm`
* **Dateien/Ordner:** z. B. `images/mica_icon.svg`,
  `protocols/mica-output-preview-v1.xml`, `tools/mica-*.c` usw.

Umfang: **687 Dateien** inhaltlich geändert, **58 Pfade** umbenannt (mechanisch,
konsistent — der Baum baut durch).

## Sichtbare Namen (schlicht)

| Programm | Anzeigename |
|---|---|
| Sitzung / Desktop | **Mica-Desktop** |
| Dateimanager (`mica-files`) | **Dateimanager** (`Name[de]`) |
| Einstellungen (`mica-settings`) | **Einstellungen** (`Name[de]`) |
| Compositor (`mica-compositor`) | **Mica-Compositor** |
| Datei-Dialoge (`mica-portal`) | **Mica-Portal** |
| Diagnosebericht | **Mica Report** |

## Fork-Hinweis

Auf **System › Über** steht unter den Systemangaben:

> **Ein Fork von Vela-Desktop**

Quelltext (englisch): `A fork of Vela Desktop` — übersetzt in allen vier
Sprachpaketen (`AENDERUNGEN-Sprachen.md`).

## Nebenbefund: Spiele-/Update-Seite auf Englisch umgestellt

Beim Abgleich der Kataloge mit dem Code fiel auf, dass die Quelltexte der
**Spiele- und Update-Seite auf Deutsch** statt Englisch standen (mein Fehler aus
der Proton-Arbeit). Sie sind jetzt **englisch** (`gaming.*`, `GamingPage.qml`,
`updates.*`, `UpdatesPage.qml`), und die vier Sprachpakete enthalten die
passenden Übersetzungen — Deutsch wieder mit **richtigen Umlauten**
(„für“, „ältere“, „läuft“). Alle vier Einstellungs-Kataloge sind **vollständig**
(1068 Texte, 0 offen).

## Patches

Neu dazu: **`vela-mica-umbenennung.patch`** (die Umbenennung außerhalb der
beiden bisherigen Bereiche — `.github`, `docs`, `tools`, `compositor`,
`images`, `protocols`, `report`, `brightness`, `capture`, `tests` …).
Reihenfolge beim Anwenden auf einen frischen v0.1.1-Baum:

```bash
git apply vela-shell-taskleiste.patch
git apply vela-settings-einstellungen.patch
git apply vela-mica-umbenennung.patch
```

Geprüft: alle drei lassen sich sauber anwenden und ergeben **genau** den
Arbeitsstand (`diff -rq` leer).

## Eingespielt (laufende Installation)

Auf Wunsch ist Mica jetzt **aktiv** (14.11.2026):

* Voller Bau (Compositor, Shell, Einstellungen, Dateien, Sperrbildschirm,
  Portal, Polkit) und `cmake --install` → alle `mica-*` liegen in `/usr`.
* Sitzung `/usr/share/wayland-sessions/mica.desktop` (`Name=Mica-Desktop`,
  `Exec=/usr/bin/mica-session`); die alte `vela.desktop` ist weg.
* Greeter: `/etc/plasmalogin.conf` steht auf `mica.desktop`
  (`PreselectedSession` und `[Autologin] Session`); Sicherung
  `/etc/plasmalogin.conf.bak-vor-mica`.
* Benutzerkonfiguration umgezogen: `~/.config/vela/vela.conf` →
  `~/.config/mica/mica.conf`.
* Das **`vela`-Paket wurde entfernt** (`pacman -R vela`), ebenso die manuellen
  Reste (`/usr/lib/vela`, alter Portal-Dienst, `vela.portal`).
* Anmeldeverwalter: Patch `plasma-login-manager-mica-session.patch` („Mica
  first“) — greift nach dem Neubau des Greeters.

**Zum Aktivwerden einmal ab- und wieder anmelden.** Bis dahin läuft die alte
Sitzung im Arbeitsspeicher weiter.
