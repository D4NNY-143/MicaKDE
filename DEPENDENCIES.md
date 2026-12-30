# Dependencies

As of 14 November 2026, CachyOS/Arch. All versions are those with which the
project was built and tested. Names are Arch packages; on other distributions
they are similar (Fedora/Ubuntu in parentheses where helpful).

## 1. For building

| Package | Version | Used for |
|---|---|---|
| `cmake` | 4.5.0-1.1 | Building (≥ 3.22) |
| `ninja` | 1.13.2-3.1 | Building |
| `gcc` | 16.2.1-… | C17/C++20 |
| `pkgconf` | 3.0.10-1.1 | `pkg-config` |
| `wayland-protocols` | 1.50-1 | Protocols (≥ 1.37) |
| `wayland` | 1.26.0-1.1 | Wayland client |
| `qt6-base` | 6.12.0-5.1 | Qt Core/Gui/Widgets/DBus/Network |
| `qt6-declarative` | 6.12.0-4.1 | Qt Quick/QML |
| `qt6-svg` | 6.12.0-1.1 | SVG (icons, images) |
| `qt6-tools` | 6.12.0-1.1 | `lupdate`/`lrelease` (translations) |
| `qt6-wayland` | 6.12.0-1.1 | Wayland integration |
| `layer-shell-qt` | 6.8.2-1.1 | Panel windows (shell) |
| `rust` / `cargo` | 1.100.0 | Settings (Rust/GPUI); the GPUI/Arke crates are vendored under `source/settings/arke/` |
| `wlroots0.20` | 0.20.2-1.1 | only with `MICA_BUILD_COMPOSITOR=ON` |
| `git` | 2.56.1-1.1 | Fetching sources, `mica-update` |

Building without the compositor and without the test tools:

```bash
cmake -G Ninja -B build \
  -DMICA_BUILD_COMPOSITOR=OFF -DMICA_BUILD_TOOLS=OFF \
  -DMICA_BUILD_REPORT=OFF -DMICA_BUILD_POLKIT=OFF \
  -DMICA_BUILD_SHELL=ON -DCMAKE_BUILD_TYPE=Release
ninja -C build mica-settings mica-shell mica-files mica-lock
```

## 2. Runtime — what the Settings app itself needs

The Settings app in `source/settings/` is the Rust/GPUI application `mica-settings`
(`mica-settings-gpui` as its Wayland app id). It is built with Cargo from the vendored
crates under `source/settings/arke/` (Arke 0.14.2, AGPL-3.0-only) and needs Rust 1.100
at build time. The Qt packages below are no longer needed for Settings; they remain
runtime dependencies of the Qt/QML shell, Files and lock screen.

| Package | Version | Used for |
|---|---|---|
| `qt6-base` | 6.12.0-5.1 | Qt, D-Bus, networking |
| `qt6-declarative` | 6.12.0-4.1 | the interface (QML) |
| `qt6-svg` | 6.12.0-1.1 | icons |
| `qt6-wayland` | 6.12.0-1.1 | Wayland windows |
| `pam` | 1.7.3-1.1 | User accounts (Accounts page); the keyring unlock at login |
| `gnome-keyring` | 1:51.1-1.1 | **Password storage** (Secret Service) for Discord, Chrome, VS Code and other apps; the session starts it when `secret-backend=gnome`. KWallet (`kwallet`) is the alternative |
| `polkit` | 128-1.1 | Permission prompts (pkexec) |
| `hicolor-icon-theme` | 0.18-1 | Icons |
| `breeze-icons` | 6.31.0-1.1 | Icon theme |
| `python` | 3.14.10-2 | Mica's helper scripts |
| `xorg-xwayland` | 24.1.15-1 | X11 programs |
| `curl` | 8.23.0-2.1 | Gaming page: fetch Proton builds and their checksums |
| `tar` | 1.35-5 | Gaming page: unpack the downloaded Proton archives |
| `konsole` | 26.08.3-1.1 | Terminal (uninstall, updates) |
| `xdg-desktop-portal` | 1.22.1-2.1 | File dialogs, screen sharing |
| `xdg-desktop-portal-gtk` | 1.15.3-2.1 | the same, GTK side |
| `xdg-desktop-portal-wlr` | 0.8.4-1.1 | Screen sharing under Wayland |
| `pacman-contrib` | 1.13.1-1.2 | `paccache` for the Updates page's package cache cleanup (without it, the page falls back to `pacman -Sc`) |
| `ffmpeg` (**shared libraries, full codec set**) | 2:9.0.2-3 | File manager, two things: (1) **video thumbnails** — the file manager runs the `ffmpeg` **program** for this (first frame → PNG); (2) the **shared ffmpeg libraries** (`libavcodec.so.63`, `libavformat.so.63`, `libswscale.so.10`, `libswresample.so.7`) for playback in the quick preview. Without ffmpeg, videos keep the file type's icon |
| `qt6-multimedia` + `qt6-multimedia-ffmpeg` | 6.12.0-1.1 | Quick preview: play videos and sounds. `qt6-multimedia-ffmpeg` is the **backend** (`libffmpegmediaplugin.so`) and links the shared ffmpeg libraries — **`qt6-multimedia` does not pull it in**, it must be installed as well |
| `xdg-utils` | 1.2.1-2 | "open in browser" etc. |
| `pipewire` | 1.6.11-1 | Sound |
| `wireplumber` | 0.5.19-1.1 | Sound management |
| `systemd-libs` | 262.2-1 | Logind, host name, users |

The Segoe Fluent Icons for the item icons and the Windows 11 page icons are
**embedded in the app** (`settings/assets/`) — nothing needs to be installed
for them.

## 3. Features — additionally, as needed

| Package | Version | Used for | Without it |
|---|---|---|---|
| `clamav` | 1.5.4-2 | **Virus & threat protection**: on-access protection (`clamav-clamonacc`) and manual scans (`clamscan`), definitions through `freshclam` | the tile says "ClamAV is not installed" |
| `ufw` | 0.36.2-7 | **Firewall & network protection**: on/off and rules | the tile shows "UFW is not installed" |
| `nftables` | 1.1.7-3.1 | the rule engine under UFW | — |
| `networkmanager` | 1.58.1-3 | **Network & internet**: devices, connections, Ethernet settings | the page says "NetworkManager isn't available" |
| `ethtool` | 7.2-1.1 | Ethernet page: offloads, ring buffers, EEE, Wake-on-LAN | the Ethernet page stays empty |
| `iproute2` | 7.3.0-1.1 | Set MTU (`ip link`) | MTU not changeable |
| `AdGuardHome` | 0.107.80 (in `/opt/AdGuardHome`) | **AdGuard Home page**: filters, statistics, DNS servers; is the machine's DNS resolver | tile hidden ("not installed") |
| `steam` | 1.0.0.87-3 | **Gaming**: games, Proton | the Proton list stays empty |
| `protonplus` | 0.6.8-2 | model for the Proton management (not called) | — |
| `mangohud` | 0.8.4-1.1 | Gaming: frame rate/hardware overlay | "Not installed", install button |
| `lib32-mangohud` | 0.8.4-1 | the same for 32-bit games | — |
| `bluez` | 5.88-1.1 | Bluetooth in the shell (the `bluetooth.service` must run) | Bluetooth tiles stay off, `mica-bluetooth` reports "not available" |

### How they get onto the machine

* **Fixed dependencies** (`depends` in `packaging/arch/PKGBUILD`) are pulled by
  `pacman` when the Mica package is installed **by itself** — they include
  `clamav`, `git`, `curl`, `sudo`, `pacman-contrib`, `pipewire`/`wireplumber`,
  `systemd-libs` and the Qt pieces.
* **Optional dependencies** (`optdepends`) are only **suggested** by pacman;
  they are **not** installed automatically. They include `ffmpeg`,
  `qt6-multimedia-ffmpeg`, `mangohud`, `lib32-mangohud`, `ufw`, `nftables`,
  `ethtool`, `iproute2`, `networkmanager`, `bluez`, `kimageformats`, `steam`
  and the other feature packages from § 3. If one is missing, Mica runs
  without that piece, and the page shows "not installed" (virus protection,
  MangoHud, UFW …).
* **The app itself** installs only **MangoHud** and **Proton** through the
  package manager (page *Gaming*) and
  runs the system update on the *Updates* page. Everything else is only
  **detected**, not installed.
* **All the public ones in one go** (Arch/CachyOS):

  ```bash
  sudo pacman -S --needed ffmpeg qt6-multimedia-ffmpeg kimageformats \
      mangohud lib32-mangohud ufw nftables ethtool iproute2 networkmanager bluez steam
  ```

* **AdGuard Home** is not a package from the repositories: it runs as a
  service under `/opt/AdGuardHome` (see § 5).
* **On other distributions** the packages have similar names; install them
  through the respective package manager (`apt`, `dnf`, `zypper`) — the
  *Updates* page uses exactly these.

## 4. Dependency in the package

`packaging/arch/PKGBUILD` now lists **`clamav`** in `depends` — the virus
protection page is part of the shipped scope.

## 5. System settings that go with it

* **UFW** must run: `sudo ufw enable` (`ENABLED=yes` in `/etc/ufw/ufw.conf`).
* **ClamAV on-access protection** needs the following in
  `/etc/clamav/clamd.conf`: `OnAccessIncludePath /home`,
  `OnAccessExcludeUname root`, `OnAccessMaxFileSize 20M`,
  `OnAccessExtraScanning yes`, then
  `sudo systemctl enable --now clamav-daemon clamav-clamonacc`.
  The definitions are fetched by `sudo freshclam`.
* **AdGuard Home** as a service: `AdGuardHome.service`, panel on
  `127.0.0.1:3000`. The page turns it on itself
  (`systemctl enable --now AdGuardHome`). Access is stored as `adguard-user` /
  `adguard-password` in `~/.config/mica/mica.conf`.
* **Bluetooth**: `sudo pacman -S bluez`, then
  `sudo systemctl enable --now bluetooth.service`. Without the service,
  `mica-bluetooth` reports "not available", and the Bluetooth tile in Quick
  Settings is missing (the `hci0` adapter alone is not enough).
* **No password prompt** for Firewall/AdGuard/Proton/MTU: `sudo` without a
  password for the user (here `/etc/sudoers.d/10-nopasswd`). Without that, the
  app asks through **pkexec** and the polkit agent.
* **Greeter**: no KDE login stack. **greetd** starts a `mica-compositor`
  session that runs the built-in `mica-greeter` (Qt Quick; built by `build.sh`
  as target `mica-greeter`). The greeter authenticates over greetd's socket and
  starts `/usr/bin/mica-session`; it runs as the unprivileged `greeter` user.
  No SDDM, no KWin, no Plasma Login Manager, no `layer-shell-qt` for the greeter
  and no theme files. See `environment/system/greeter/` and
  `CHANGES-greeter.md`.

## 6. Tools that only served to create the images/translations

Not needed at runtime: `potrace` (vectorizing icons — discarded),
`python-fonttools` + `python-brotli` (checking the font), `apache`/`htpasswd`
(test user for AdGuard), `rsvg-convert` (checking SVG).
