# Mica shell: taskbar (Windows 11 / MicaDesktop look)

These changes adapt the right side of the Mica taskbar to the two reference
images in `references/` (`MicaDesktop-Taskbar-Right.jpg`,
`MicaDesktop-Taskbar-middle.jpg`).

Affected program: **mica-shell** (Mica's Qt Quick shell), not Mission Center.
Base: Vela **v0.2.1** (`git tag v0.2.1`).

## What was the problem

* The flyout menu was missing on the right (the Windows chevron for hidden tray
  icons).
* The tray icons (Discord …) and the coffee cup sat out in the open on the bar
  and looked small and restless.
* The network and volume icons were drawn smaller than in the reference.
* The date read `14/11/2026`; the reference shows `13.05.2026`.

## What is different now

File `shell/qml/Taskbar.qml`:

* The app icons of the notification area (the former inline `tray` row) are
  gone from the bar. In their place, to the left of the system icons, sits a
  **chevron** (`^`) — visible only when there are tray icons at all.
* The chevron opens the new **tray overflow menu** above the bar; a click on
  the menu or beside it closes it again (hover timer as with the taskbar
  previews).
* The system icon group (network, volume, battery) is drawn at **18** units
  instead of 16, with the tighter spacing of the reference.
* The network and volume icons are now **the icons from the reference image
  itself**: `shell/assets/network-wired.svg` (monitor with Ethernet cable) and
  `shell/assets/audio-volume.svg` (speaker with waves). They were extracted
  from `MicaDesktop-Taskbar-Right.jpg` and redrawn as vectors with potrace
  (no scripts involved; the result lives in `shell/assets/`), so they stay
  sharp at any size — no upscaling of a 16-px raster as with theme icons.
  Through `qt_add_resources` (target `taskbar-icons`, prefix `/mica`) they are
  part of the shell; they load as `qrc:/mica/assets/…`.
  For the cases the reference does not show, the theme icon remains: a
  **Wi-Fi** connection and a **muted** output.
* The notification bell (for "Do not disturb") is larger: 22 instead of 14
  units, and 24 instead of 18 in the round badge. It still comes from the icon
  theme (24 px, natively sharp); the reference shows no bell.
* The coffee cup is now visible only while Caffeine is **on**.
* The date reads `dd.MM.yyyy` (dots instead of slashes).
* The file transfer indicator now hangs to the left of the microphone
  indicator (previously to the left of the removed `tray`).

File `shell/qml/TrayOverflow.qml` (new):

* The overflow menu itself: a small panel above the bar with the tray icons.
  Left click activates the app, right click opens its own menu, middle click
  works as on the bar, and the mouse wheel is passed through.

File `shell/qml/Menus.qml`:

* `trayOverflow`, `trayOverflowHovered`, `trayOverflowButtonHovered` — the
  menu's state, like `Menus.preview` for the window previews.

File `shell/src/main.cpp`:

* The new panel entry `{ "TrayOverflow", "mica-tray-overflow", … }` (layer
  top, bottom left, laid over the taskbar).

File `shell/CMakeLists.txt`:

* `qml/TrayOverflow.qml` added to `MICA_QML_FILES`.

The complete change is next to it as a patch:
**`mica-shell-taskbar.patch`**.

## Quick Settings and right-click menu

Two more reference images in `references/desktop-target/`
(`MicaDesktop-QuickMenu.jpg`, `MicaDesktop-RightClickMenu.jpg`) define the
Quick Settings menu (Win+A or a click on the system icons) and the desktop's
right-click menu.

### Quick Settings (`shell/qml/QuickSettings.qml`)

* **Only real switches, no placeholders.** The tiles are now:
  **Wi-Fi** (only on devices with Wi-Fi hardware), **Bluetooth**,
  **Microphone** (muted), **Power**, **Night light**, **Do not disturb**
  (Windows' "Focus", `Notifications.doNotDisturb`) and **Keep awake** (the
  compositor's Caffeine, `Access.caffeine`). The reference's tiles without a
  function — the former network info tile, "Airplane mode", "Accessibility"
  and "Live captions" — are gone.
* **The Power tile is a three-way switch** instead of a mere energy-saving
  toggle: each click cycles through **Power saving**, **Balanced** and
  **Maximum performance** (the profiles of power-profiles-daemon, in the order
  the system reports them, `Status.powerProfiles`). The tile, icon and label
  show where it currently stands; it lights up in the accent color as soon as
  a profile other than "Balanced" is selected.
* **Tile labels** wrap onto **two lines** ("Airplane mode" in the reference);
  the tile grows with them, and the row follows — instead of the fixed
  82 units.
* **The reference's lines**: one above the volume area and one above the
  footer (the latter with its own, slightly darker background).
* **The arrow on the volume slider** now carries the reference's output icon
  (slider knob above, speaker with waves below), with the chevron beside it.
  The icon is newly redrawn as a vector: `shell/assets/audio-output.svg`
  (a resource in the shell, like the taskbar icons).
* German texts corrected: "Energy///Saver" → **Energiesparmodus**,
  "Airplane mode" → **Flugzeugmodus**, plus the submenu lines that had been
  English until then (Wi-Fi, Bluetooth, Display, Volume, Back, Mute, …).

### Right-click menu (`shell/qml/MenuPanel.qml`, `shell/qml/Wallpaper.qml`)

* **Windows 11's own icons.** The reference shows the system's icons, not the
  icon theme's. That is why **Segoe Fluent Icons** (Microsoft's typeface, the
  same TTF as in Settings) is now embedded in the shell
  (`shell/CMakeLists.txt`, `shell/src/main.cpp`), and `MenuPanel.qml`
  understands `glyph` (the character) on an entry, plus `glyphBadge` /
  `glyphBadgeColor` (the small badge at the bottom right, such as the blue gear
  of the display settings). Without `glyph`, everything stays as before (theme
  icon as with an `icon`).
* The **desktop menu** (`desktopEntries()` in `Wallpaper.qml`) uses the
  reference's characters:

  | Entry | Character |
  |---|---|
  | View | `\uE80A` (four squares) |
  | Sort by | `\uE8CB` (up/down arrow) |
  | Refresh | `\uE72C` (circular arrow) |
  | New | `\uECC8` (plus in a circle, **in the accent color**) |
  | Display settings | `\uE7F4` + badge `\uE713` (monitor + gear, accent) |
  | Personalize | `\uE771` (brush) |
  | Open in Terminal | `\uE756` (command prompt) |
  | Show more options | `\uE8A7` (window with arrow) |

  The "(Shift+F10)" shortcut on the last entry is gone — the reference shows
  none (the key still works).
* German texts aligned with Windows 11's terms:
  "Anzeigen" → **Anzeigeeinstellungen**, "Personalisieren" → **Anpassen**,
  "Im Terminal öffnen" → **In Terminal öffnen**,
  "Mehr Optionen anzeigen" → **Weitere Optionen anzeigen**.

### Bluetooth

The reference shows a Bluetooth tile; the machine has the adapter (hci0), but
the BlueZ service was missing. Installed and enabled permanently:

```bash
sudo pacman -S bluez
sudo systemctl enable --now bluetooth.service
```

Only then does `mica-bluetooth` report "available", and the Bluetooth (and
formerly also airplane mode) tile appears.

## Start menu (Windows 11 25H2 / 26H2)

The reference image `MicaDesktop-Startmenu.jpg` shows the **new** Start menu
(the single-page layout from KB5067036): search, "Pinned", "All" below it, and
the footer with account and power switch. It is a 1:1 crop from a 1440p
screenshot, so the measurements are real pixels — everything is aligned to
them.

### `shell/src/appmodel.cpp` / `.h` (new data)

This overview needs categories, and Mica now reads them from the `.desktop`
files (`Categories=`):

* `Entry::categories` — the entry's freedesktop categories.
* `categoryKey()` — maps them to **Windows' own sections** (`productivity`,
  `utilities`, `social`, `entertainment`, `music`, `creativity`, `games`,
  `education`, `other`). A fixed order decides, so that Steam
  (`Network;FileTransfer;Game`), for example, lands under **Games** and not
  under Social.
* `visibleApps()` — the currently visible apps as a simple array, so all three
  views can show the same list.
* `categoryGroups()` — the apps by category, **the fullest first** (Windows
  shows the most-used at the top), with "Other" always last.

The category names deliberately live in QML (`qsTr`), because that is where
the translation catalogs are; in German they read Produktivität,
Dienstprogramme & Tools, Soziales, Unterhaltung, Musik, Kreativität, Spiele,
Bildung, Weitere.

### `shell/qml/StartMenu.qml`

* **One continuous, scrollable sheet** instead of separate pages: the search at
  the top (with the magnifier in the accent color and the text "Search apps,
  settings and documents"), "Pinned" and "All" below it. Above the search
  **and** below the sheet there is a **slightly darker band** each (`#1c1c1c`
  against `#242424`), as in the reference; the search field inside it is
  `#202020`.
* **"Pinned"** shows two rows; with more, "Show all" / "Show less" appears to
  the right of the title (Windows 25H2) — **no chevron**, because nothing
  folds there in Windows. **Without pins the section disappears along with its
  heading**, and "All" moves to the top.
* **The "All" view has three views** (a choice flyout at "View:"):
  * **Category** — the sections as cards: a field with up to four app icons,
    the name below. A click lets the **tile grow into a large surface in the
    foreground**, exactly as in Windows (measured on a screenshot of the
    original): 54 % of the menu width, centered, the category name large and
    centered at the top, with the apps as tiles in a grid below (four per row,
    scrollable). The menu stays visible behind it; a click beside it or Esc
    closes the surface.
  * **Grid** — alphabetical, 8 icons per row.
  * **List** — a **single-column, scrollable list** of icon and name.
* **Structure of the app surface:** a `ListView` with one row per grid row —
  four category cards, eight grid tiles or one list row. The opened category lies
  above it as its own surface (with a shadow).
* **Measurements as in the reference, at the size at which it is viewed** (the
  1440p crop is shown at 81 % in Gwenview): panel **706 × 728** (5 % above the
  image, so the tiles have room to breathe), outer corner radius **12**, inner
  margin **44** (card row and footer equally far in, as in the image), top band
  48, footer 49, 8 columns for Pinned/Grid, category cell 146 with card 130
  (icon 30), category title **12** px (measured: the image shows 63 px width
  for "Pinned"), "View: …" 13 px.
* **The icons of a category card follow Windows' app compartment:** one
  program at the top left, two fill the top row, three add the bottom left,
  four fill the card. From five on, three stay large and the rest go as a
  **small 2×2 cluster** into the fourth field (seven, then: two at the top,
  one at the bottom left, four small at the bottom right). The icons are
  distributed over the whole card (center distance 55, as measured in the
  reference).
* **Tiles with breathing room:** label 11 px, `WordWrap` instead of `Wrap` (a
  long word is cut off, not broken in the middle) and 9 units of margin each —
  the tiles no longer stick together.
* **Colors exactly as in the reference:** in dark mode the shell surfaces are
  **opaque and neutral** — `#242424` panel, `#1c1c1c` bands/taskbar, `#2c2c2c`
  menus, search field `#202020`. Before, they had a slight blue cast (0.16
  instead of 0.14 blue) and the search field was lighter than the panel.
* **Footer as in the reference:** account on the left (a lighter circle with a
  dark person, like Windows' default picture); on the right three **Segoe
  Fluent Icons** — folder (opens Mica Files), gear (Mica Settings) and network
  (the power menu: Power saving, Sign out, Restart, Shut down). The power menu
  **closes again** as soon as anything beside it is clicked.
* The heading above the app area reads **"All apps"** (or **"Results"** while
  searching) next to the view switch; keyboard navigation and the tiles'
  context menus remain.

### Helper tools that are not apps

`shell/src/appmodel.cpp` now leaves out the pure tools that come with a
toolkit or system installation and that nobody starts by hand — just as
Windows hides its own. Hidden are: **Qt Assistant, Qt Widgets Designer, Qt
Linguist, Qt D-Bus Viewer, Qt V4L2 test/video capture utility, Hardware
Locality lstopo** and **Mica Report** (also under another file name, such as
`qt6-designer`). The list is in `isHelperApp()` on one line and is easy to
extend; they can still be started from a `.desktop` file on the desktop.

### `common/controls/Theme.qml` (dark mode opaque and neutral)

In dark mode the panels let the wallpaper show through (acrylic at 0.62–0.78
opacity) — on screen, orange instead of gray. The **reference images are flat
grays** (`#242424` panel, `#1c1c1c` taskbar/footer, `#2c2c2c` menus). Dark
mode is therefore **opaque and color-neutral** and matches these tones exactly;
before, it also had a slight blue cast (0.16 instead of 0.14 blue). In **light
mode it stays acrylic**, as requested. Affects the taskbar, Start, Quick
Settings, notifications and the shell's context menus.

## Building and installing

```bash
# Fetch the source (v0.2.1 only, the base these patches apply to):
git clone https://github.com/vela-desktop/vela.git vela
cd vela && git checkout v0.2.1

# Apply the rename patch first, then this one:
git apply ~/Dokumente/mica-desktop/mica-rename.patch
git apply ~/Dokumente/mica-desktop/mica-shell-taskbar.patch
#   (together with mica-settings.patch: that is where
#    settings/assets/fonts/SegoeFluentIcons.ttf comes from, which the shell
#    embeds for the menu icons — without the second file configuration fails)

# Build only the shell (no compositor/tools/report):
cmake -G Ninja -B build \
  -DMICA_BUILD_COMPOSITOR=OFF -DMICA_BUILD_TOOLS=OFF \
  -DMICA_BUILD_REPORT=OFF -DMICA_BUILD_POLKIT=OFF \
  -DMICA_BUILD_SHELL=ON -DCMAKE_BUILD_TYPE=Release
ninja -C build mica-shell

# Install (atomically, otherwise "Text file busy"); afterwards the
# compositor's supervisor restarts the shell by itself:
sudo cp build/shell/mica-shell /usr/bin/.mica-shell.new
sudo chmod 755 /usr/bin/.mica-shell.new
sudo mv -f /usr/bin/.mica-shell.new /usr/bin/mica-shell
pkill -x mica-shell
```

The shell is its own process; `mica-compositor -s /usr/bin/mica-shell`
restarts it immediately, so no logout/login is needed.

The previously installed shell is backed up in
`.backup/mica-shell.before.bak` (and also as the package original in
`/var/backups/vela-0.2.0-orig/vela-shell`).

## Also changed (directly in the live configuration, not in the source)

Nothing. The remaining taskbar settings (alignment, pins, clock) stay as in
`~/.config/Mica/mica-shell.conf`.

## Language: German added

This patch also contains the desktop's shared language part
(`shell/src/language.h`): Mica now understands **German** alongside English
and Italian (`language=de` in `~/.config/mica/mica.conf`, or when the system
is German), and the shell has its own catalog
`shell/i18n/mica-shell_de.ts`. The apps' German catalogs are in the other
patch (`mica-settings.patch`); apply both to build. Details are in
`CHANGES-settings.md`.

## Referenz-Durchgang (25.12.2026): Desktop, Taskleiste, Startmenü

Die Shell folgt jetzt den Maßen der Referenzbilder in
`~/Dokumente/windowsUI` (Windows 11, 2560 × 1440, 100 %):

- **Taskleiste:** 48 px hoch, `#1C1C1C`, 1-px-Oberkante `#404040`, Marke
  24 px, Button-Raster 44 px (ohne Lücke), aktiver Balken `#40BDFF`.
- **Startmenü:** 832 × 864 px, Panel `#242424`, Such-/Fußband `#1C1C1C`,
  Kategoriekarten 154 × 154 px (vier je Reihe, 30 px Abstand), ohne
  angeheftete Sektion — die Kategorien sind der erste Inhalt, wie in der
  Referenz.
- **Desktop:** 22 × 13 Raster, Zelle 116 × 70 px, Zeilenabstand 98 px,
  Ursprung (0, 5), 48-px-Icons, 12-px-Beschriftung; Einzelauswahl
  `#232323`, Mehrfachauswahl `#464646`, Auswahlrahmen `#0078D4`.
- **Win+X:** klassisches, eckiges Menü ohne Icons (kompakte Zeilen).
- **Kontextmenüs:** neutrales `#2B2B2B` statt Wallpaper-Tönung, feste
  Zeile „Umbenennen rückgängig machen“ (ohne Verlauf ausgegraut),
  Windows-blaue Glyphen `#4CC2FF`; „Weitere Optionen anzeigen“ öffnet das
  klassische, eckige Menü.

**Keine Apps im Code.** Taskleisten- und Start-Verknüpfungen kommen aus
`taskbar/pinned` bzw. `start/pinned` in `mica-shell.conf`, die
Desktop-Symbole aus `~/Schreibtisch`, die Start-Kategorien aus den
`Categories` der `.desktop`-Dateien. Die früheren Listen
(`defaultStartPins`, `pinnedIds` in `Taskbar.qml`) sind entfernt.

Einmalig stellt `desktop/gridVersion=2` das alte 75-px-Raster auf das
Referenzraster um und ordnet die Symbole neu an (links zwei Spalten, der
Rest am rechten Rand). Danach bleiben eigene Positionen erhalten.

Technisch außerdem: `Styles.qml` ist jetzt als Singleton im
QML-Modul registriert (`shell/CMakeLists.txt`), und die Shell baut die
0.2.1-`appearance.*`/`iconprovider.h` (tonal, iconRevision, Theme-Dateien)
statt der alten 0.2.0-Fassung — das war die Ursache für die leeren
Taskleisten-Kacheln nach dem 0.2.1-Rebase.
