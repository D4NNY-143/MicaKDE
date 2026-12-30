# Mica Desktop — Windows 11 look (a fork of Vela Desktop)

All the changes for the **shell (taskbar, Start menu, desktop), Settings, the
file manager, the lock screen, the file dialogs** (portal provider) and the
**greeter**, as shown in the reference images. This repository contains
the **source to build**, the dependencies and ready-made patches.

> **Updated 25.12.2026:** `source/` is the complete, buildable source tree,
> rebased on **Vela 0.2.1**. `./build.sh` builds and installs **everything**:
> compositor, shell, Settings, Files, lock screen, the built-in greeter
> (`mica-greeter`), the `mica-portal` provider with its D-Bus activation, the
> portal selection (`mica-portals.conf`), the application entries and the
> system-wide associations (folders, trash, archives).

## Contents

| File / directory | What it is |
|---|---|
| `source/` | the complete source tree **with all customizations** (renamed from Vela to Mica, based on Vela 0.2.1) — builds as-is |
| `mica-rename.patch` | the Vela → Mica rename across the whole tree, applied first |
| `mica-shell-taskbar.patch` | the shell changes (taskbar, Start menu, app model, language logic) |
| `mica-settings.patch` | the Settings changes, plus Files, lock screen, built-in greeter, portal, session and packaging |
| `CHANGES-settings.md` | what changed in the Qt/QML Settings app (replaced, see next row) |
| `CHANGES-settings-gpui.md` | the Rust/GPUI Settings app that now replaces the Qt/QML app (vendored under `source/settings/arke/`) |
| `CHANGES-taskbar.md` | what changed in the taskbar, Start menu and desktop |
| `CHANGES-file-manager.md` | what changed in the file manager, the file dialogs of other apps (portal) and the desktop grid |
| `CHANGES-greeter.md` | the built-in Mica greeter (`mica-greeter`): greetd and the Mica compositor, no SDDM, no theme |
| `CHANGES-languages.md` | the five languages (English, French, Spanish, German, Italian) and the rule that English stays English |
| `CHANGES-name-and-fork.md` | the Vela → Mica rename and the fork notice in Settings |
| `CHANGES-keyring.md` | password storage (Secret Service) for Discord, Chrome, VS Code: Settings page, session backend, PAM unlock |
| `DEPENDENCIES.md` | **all** dependencies (build, runtime, features) with versions |
| `build.sh` | build and install script |
| `references/` | the project's **reference images**: taskbar/menus and window decoration (`references/`), and the desktop target (`references/desktop-target/`: file manager main window, multi-selection and folder picker, plus the `MicaDesktop-*` menu and Settings images) |
| `tools/fixde.py` | fills the German catalogues (`*_de.ts`) with the reviewed translations after `ninja …_lupdate` |
| `environment/` | the installable Mica environment (theme, shell, taskbar, GTK/KDE settings, default apps, wallpaper) with `install.sh` and its own README — no personal data, paths as placeholders |
| `environment/system/greeter/` | greetd configuration and wrappers for the built-in Mica greeter (`mica-greeter`); no SDDM, no KWin, no Plasma Login Manager |
| `environment/system/keyring/` | password storage: PAM unlock for GNOME Keyring (Discord, Chrome, VS Code) |

## Quick build

```bash
cd "~/Documents/mica-desktop"
./build.sh          # builds Settings, Shell, Files, lock screen and the greeter
```

Or by hand, see `build.sh` and `DEPENDENCIES.md`.

**Verified path on another machine** (and the benchmark for "is everything
included"): a fresh Vela **v0.2.1** checkout, apply **all three patches**, then
build and install. The result is **Mica Desktop** (renamed, see
`CHANGES-name-and-fork.md`):

```bash
git clone --depth 1 --branch v0.2.1 https://github.com/vela-desktop/vela vela
cd vela
git apply "~/Documents/mica-desktop/mica-rename.patch"
git apply "~/Documents/mica-desktop/mica-shell-taskbar.patch"
git apply "~/Documents/mica-desktop/mica-settings.patch"
cmake -G Ninja -B build -S . -DCMAKE_INSTALL_PREFIX=/usr -DCMAKE_INSTALL_LIBEXECDIR=lib/mica \
      -DMICA_BUILD_COMPOSITOR=OFF -DMICA_BUILD_TOOLS=OFF -DMICA_BUILD_REPORT=OFF \
      -DMICA_BUILD_POLKIT=OFF -DMICA_BUILD_SHELL=ON -DCMAKE_BUILD_TYPE=Release
ninja -C build mica-shell mica-settings mica-files mica-lock mica-portal
sudo cmake --install build

# The three session files belong to the session directory that only gets
# configured with -DMICA_BUILD_COMPOSITOR=ON — in this build (without the
# compositor) they have to be copied individually (build.sh does this):
sudo cp session/mica-portals.conf      /usr/share/xdg-desktop-portal/
sudo cp session/mimeapps.list          /usr/share/applications/mimeapps.list
sudo cp session/mica-session-env       /usr/lib/mica/mica-session-env

# Then log out and back in once (the session environment sets
# GTK_USE_PORTAL=1), and add our file manager lines to an existing
# /etc/xdg/mimeapps.list (build.sh does this automatically, see below).
```

The patches also contain the **top-level `CMakeLists.txt`** — without it the
new portal service `mica-portal` is missing from the build.

## Set up from the source again

```bash
git clone https://github.com/vela-desktop/vela.git vela
cd vela && git checkout v0.2.1
git apply "~/Documents/mica-desktop/mica-rename.patch"
git apply "~/Documents/mica-desktop/mica-shell-taskbar.patch"
git apply "~/Documents/mica-desktop/mica-settings.patch"
```

## What is included (short version)

* **Settings** in German, Italian and Spanish, with "System" language mode:
  search field at the top as a pill, Windows 11 structure, Microsoft's original
  icons.
* **Privacy and security** as a tile overview "Security at a glance", including
  **ClamAV** (on-access protection + manual scan), **UFW** (on/off, rules),
  **AdGuard Home** (native through the API, DNS server selection), **accounts**,
  **gaming** (MangoHud + Proton), **Ethernet** (offloads, rings, MTU,
  Wake-on-LAN, EEE), system apps hidden in "Apps".
* **Taskbar**: flyout for the tray icons, larger network/volume icons from the
  reference image, date with dots, larger clock.
* **Quick settings (Win+A)**: real switches only (Wi-Fi, Bluetooth, mute
  microphone, power as a three-way switch, night light, do not disturb, keep
  awake), two-line labels, the reference's separators and the output icon on
  the volume slider.
* **File manager**: reference window (colors `#191919`/`#1a1a1a`/`#212121`,
  title is only the folder name), no home page, **This PC** as default,
  `/home/USER` pinned, desktop hidden in the sidebar, German menus ("New",
  "View", "Recycle Bin"), progress **windows** instead of notifications,
  folder picking for other apps through the portal provider.
* **Desktop grid**: 75 × 75 px cells like Windows 11 (icons 96/48/32).
* **Desktop context menu**: Windows 11's own icons (Segoe Fluent Icons) and
  the system's localized terms (Display settings, Personalize, Show more options…).
* **Start menu**: the new single-page Windows 11 layout (25H2/26H2) as in the
  reference image — search, expandable "Pinned", "All" with three views
  (**Category** with section cards, **Grid**, and a single-column scrollable
  **List**) and the footer with account, folders, Settings and power menu.
  Dimensions and colors from the reference image (672 × 680 px, 8 columns in
  the grid). Pure toolkit tools (Qt Assistant/Designer/Linguist/D-Bus/V4L2,
  lstopo, Mica Report) are hidden.
* **Dark mode opaque and neutral**: the shell surfaces are opaque in dark mode
  and match the reference images' grays (light mode stays acrylic).
* **Password storage (keyring)**: GNOME Keyring or KWallet, started by the
  session and chosen in **System → Password storage**; apps such as Discord,
  Chrome and VS Code keep their sign-ins (see `CHANGES-keyring.md`).

## Environment

`environment/` holds the installable desktop configuration: theme, shell,
taskbar, file manager view, GTK/KDE settings, default apps, wallpaper and the
four fixed desktop apps — **Task Manager** (Plasma System Monitor), **VLC**,
**Fotos** and **Kate** — plus their configuration. See
`environment/README.md` for installation, `environment/system/greeter/` for
the greetd greeter and `environment/system/services/` for ClamAV, UFW and
AdGuard Home.
