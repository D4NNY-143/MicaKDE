# Renaming: Vela → Mica, and the fork notice

The project is now called **Mica**. Everything named "Vela"/"vela" was
renamed in the **project** — deliberately **not** in the installation that was
running at the time (`/usr/bin/vela-settings` stayed untouched, as requested).
After a rebuild, the result is a Mica desktop.

## What was renamed

* **Programs/binaries:** `mica-shell`, `mica-compositor`, `mica-settings`,
  `mica-files`, `mica-lock`, `mica-portal`, `mica-polkit-prompt`,
  `mica-report`, `mica-session`, `mica-bluetooth-ui` …
* **CMake:** project `mica`, targets and libraries `libmica-*`, options
  `MICA_BUILD_*`
* **QML modules:** `Mica.Controls`, `Mica.Shell`, `Mica.Settings`,
  `Mica.Files`, `Mica.Bluetooth.*`
* **Configuration:** `~/.config/mica/mica.conf` (previously `vela/vela.conf`)
* **D-Bus/portal:** `org.mica.*`, `org.freedesktop.impl.portal.desktop.mica`,
  `mica.portal`
* **Session:** session file `mica.desktop`, service `mica-session`,
  `DesktopNames=Mica;`
* **Environment:** variables `MICA_*` (previously `VELA_*`)
* **Translations:** `mica-settings_de.ts` … and the embedded resources
  `:/i18n/mica-settings_*.qm`
* **Files/folders:** e.g. `images/mica_icon.svg`,
  `protocols/mica-output-preview-v1.xml`, `tools/mica-*.c` etc.

Scope: **1081 files** touched, **79 paths** renamed (mechanically and
consistently — the tree builds).

## Visible names (plain)

| Program | Display name |
|---|---|
| Session / desktop | **Mica-Desktop** |
| File manager (`mica-files`) | **File Manager** (`Name[de]`: Dateimanager) |
| Settings (`mica-settings`) | **Settings** (`Name[de]`: Einstellungen) |
| Compositor (`mica-compositor`) | **Mica-Compositor** |
| File dialogs (`mica-portal`) | **Mica-Portal** |
| Diagnostic report | **Mica Report** |

## Fork notice

Under **System › About**, beneath the system details:

> **A fork of Vela Desktop**

Source text (English): `A fork of Vela Desktop` — translated in all four
language packs (`CHANGES-languages.md`); German reads `Ein Fork von
Vela-Desktop`.

## Side note: Gaming and Updates pages switched to English

While reconciling the catalogs with the code, it turned out that the source
texts of the **Gaming and Updates pages were in German** instead of English
(my mistake from the Proton work). They are now **English** (`gaming.*`,
`GamingPage.qml`, `updates.*`, `UpdatesPage.qml`), and the four language packs
contain the matching translations — German again with **proper umlauts**
("für", "ältere", "läuft"). All four Settings catalogs are **complete**
(1068 texts, 0 open).

## Patches

New: **`mica-rename.patch`** (the rename outside the two existing areas —
`.github`, `docs`, `tools`, `compositor`, `images`, `protocols`, `report`,
`brightness`, `capture`, `tests` …). Order when applying to a fresh v0.2.0
tree:

```bash
git apply mica-rename.patch
git apply mica-shell-taskbar.patch
git apply mica-settings.patch
```

Verified: all three apply cleanly and produce **exactly** the working tree
(`diff -rq` empty).

## Installed (running installation)

On request, Mica is now **active** (14.11.2026):

* Full build (compositor, shell, settings, files, lock screen, portal, polkit)
  and `cmake --install` → all `mica-*` are in `/usr`.
* Session `/usr/share/wayland-sessions/mica.desktop` (`Name=Mica-Desktop`,
  `Exec=/usr/bin/mica-session`); the old `vela.desktop` is gone.
* Greeter: `/etc/plasmalogin.conf` points to `mica.desktop`
  (`PreselectedSession` and `[Autologin] Session`); backup
  `/etc/plasmalogin.conf.bak-vor-mica`.
* User configuration moved: `~/.config/vela/vela.conf` →
  `~/.config/mica/mica.conf`.
* The **`vela` package was removed** (`pacman -R vela`), as were the manual
  leftovers (`/usr/lib/vela`, the old portal service, `vela.portal`).
* Login manager: patch `plasma-login-manager-mica-session.patch` ("Mica
  first") — takes effect after the greeter is rebuilt.

**To activate it, log out and back in once.** Until then, the old session
keeps running in memory.
