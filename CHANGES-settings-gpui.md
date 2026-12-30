# Mica Settings: Rust/GPUI app replaces the Qt/QML app

The Settings application under `source/settings/` is now the Rust/GPUI app
`mica-settings-gpui` (installed as `mica-settings`). The previous Qt Quick
implementation (`source/settings/qml/`, `source/settings/src/`,
`source/settings/i18n/`, `source/settings/tests/`) was removed.

## What changed

* **New app**: the GPUI Settings app from
  `/home/d4nny_143/Projekte/Mika Einstellungen/neue app/settings-gpui` is now
  `source/settings/`. Its binary keeps the installed name `mica-settings`
  (desktop file `mica-settings.desktop`, `Exec=mica-settings`); its Wayland
  app id remains `mica-settings-gpui`, which the hybrid server-side
  decoration in the compositor recognizes.
* **Vendored dependencies**: the needed Arke 0.14.2 workspace crates
  (`arke-ui`, `arke-core`, `arke-formats`) and the patched GPUI/third-party
  crates are under `source/settings/arke/` (AGPL-3.0-only; see its `LICENSE`,
  `NOTICE` and `THIRD_PARTY_*` files). `source/settings/Cargo.toml` is a
  standalone manifest pointing at these vendored paths, locked by
  `source/settings/Cargo.lock`.
* **Build**: `source/settings/CMakeLists.txt` drives `cargo build --locked`
  (release profile unless `CMAKE_BUILD_TYPE=Debug`) and copies the binary to
  `build/settings/mica-settings` for the shell and tests, installing it as
  `mica-settings`. `build.sh` needs Rust/Cargo 1.100 or newer.
* **Page arguments**: `mica-settings --page <id>` accepts the page ids the old
  app used (the shell's links, `mica-session-env`'s `credential-setup` and
  desktop scripts pass them) and opens that page. `--page=<id>` works too.
* **Shell integration**: the shell's Bluetooth prompt check accepts both
  app ids (`mica-settings` and `mica-settings-gpui`).
* **Checks**: `settingscatalog` no longer checks old QML files; the
  `context-menu-keys` script skips the removed QML page; `qml-motion` no
  longer scans `settings/qml`; functional shell tests expect the new app id.
* **Packaging/docs**: Arch (`makedepends`), Fedora (`BuildRequires`), Ubuntu
  build dependencies and `DEPENDENCIES.md` list Rust/Cargo.

## Known limits of the replacement

* The new app is an independent GPUI application, not the Qt app: several
  pages are layout-only or read-only and say so in the UI, and many backend
  actions of the old app (AdGuard/Gaming/ClamAV/UFW write actions, package
  installation, audio/display writes, etc.) are not yet connected.
* Single-instance forwarding of `--page` to an already running window is not
  implemented; each invocation opens its own window.
* The old `settingscatalog` entries still carry the former QML file names;
  they are kept for the shell's Start search and translations.
