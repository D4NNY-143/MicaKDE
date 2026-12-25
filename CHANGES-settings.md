# Mica Settings: Windows 11 layout (MicaDesktop)

Adapting the **Settings app** (`mica-settings`) to the three reference images
in `references/` (`MicaDesktop-SettingsApp.jpg`,
`MicaDesktop-Settings-Apps.jpg`, `MicaDesktop-Settings-Personal.jpg`).

Base: Vela **v0.2.1**. The changes are next to it as a patch:
**`mica-settings.patch`**.

## What is different

**Search field** (`qml/Main.qml`)

* "Find a setting" now sits **at the top, centered**, as a **pill with rounded
  corners** (radius = half the height), with the magnifier on the left. Before,
  it was on the left below the account.
* Next to it, at the top left, "Settings" stood with a **back arrow**, as in
  Windows 11 (removed later, see Window and color).

**Navigation** (`qml/Main.qml`)

* Order as in the reference: System, Bluetooth & devices, Network & internet,
  Personalization, Apps, **Accounts**, Time & language, **Gaming**,
  Accessibility, **Privacy & security**, **Updates**.
* The rows are 40 px high with 24-px icons.

**The icons are now the originals from Windows 11**

* The navigation's **page icons** are Microsoft's own PNGs, 32 × 32 with alpha,
  from the Settings app (`settings/assets/nav/*.png`; sourced through the
  Windows 11 Settings project `win11react/windows11-settings`, which ships
  exactly these original files). No more tracing from screenshots.
* The **item icons** (Display, Sound, Notifications, Power, Storage, Nearby
  sharing) are glyphs from **Segoe Fluent Icons**
  (`settings/assets/fonts/SegoeFluentIcons.ttf`, embedded as a resource and
  loaded at startup through `QFontDatabase`). `Card.qml` has a new `glyph`
  field for this and draws the glyph as text — sharp at any size.
* Only "Focus" uses Microsoft's **Fluent UI System Icon** "target" as an SVG
  (`settings/assets/focus.svg`), because the rings in the screenshot are not a
  glyph of the installed Segoe version.
* The **account picture** is Microsoft's original
  (`settings/assets/account.png`).

**System page** (`qml/pages/SystemPage.qml`)

* The device block at the top (preview image, name, model, "Rename").
* Below it, exactly the reference's entries: **Display, Sound, Notifications,
  Focus, Power & battery, Storage, Nearby sharing**.
* The update mechanics are **gone** from here (see Updates).

**Accounts** (`qml/pages/AccountsPage.qml` + `src/accounts.{h,cpp}`)

* New. Shows your own account (name, Administrator/Standard) and can manage
  it: **change the name**, **change the password**.
* Under "Other users": **"Add someone else to this PC"** creates a new local
  account (user name, full name, password, administrator switch).
* Implemented through **AccountsService** (`org.freedesktop.Accounts`, D-Bus).
  The privileged calls run with `interactiveAuthorizationAllowed`, so polkit
  asks for the password — in Mica, the desktop's own agent draws that prompt.

**Gaming / Privacy & security**

* `qml/pages/GamingPage.qml` and `qml/pages/PrivacyPage.qml` started as
  deliberately **empty dummy pages**, as requested (title only); the sections
  below describe what they contain now.

**Updates**

* "Windows Update" in System becomes its own section **"Updates"** at the very
  bottom (`qml/pages/UpdatesPage.qml`, already present); the update mechanics
  (status card, "Check for updates") now live there instead of in System.

**Small things**

* `qml/Card.qml`: understands `glyph` (Segoe Fluent glyph) and `icon` sources
  with `qrc:`.
* `src/main.cpp`: `Accounts` as a context property, icon font loaded.
* `CMakeLists.txt`: `accounts.cpp`, the new QML pages and the
  `settings-artwork` resource (icons, account, Focus SVG, font).

## Password storage (keyring)

Vela 0.2.1's credential backend selection is back, adapted to Mica's Settings:
**System → Password storage** chooses **GNOME Keyring** or **KWallet**, shows
whether the Secret Service daemon really runs, and reports `limited`,
`missing`, `conflict`, `unverified` or `failed` in plain language. The session
opens this page on the first login until `secret-backend` is set in
`mica.conf`. Apps such as Discord, Chrome and VS Code keep their sign-ins
there; see `CHANGES-keyring.md` and `environment/system/keyring/`.

## Privacy & security: "Security at a glance" + ClamAV

The page `qml/pages/PrivacyPage.qml` now looks like the reference
`MicaDesktop-Settings-AntiVirus.jpg`: the heading **"Security at a glance"**
(the navigation item is still *Privacy & security*,
`pages.privacy.navTitle`), the explanatory sentence below it and a **grid of
eight tiles** (`qml/SecurityTile.qml`): Microsoft's icon from Segoe Fluent
Icons each, a **green checkmark**, a title and a status line. Below that,
**"Related support"**.

### ClamAV

ClamAV is in the first tile, **Virus & threat protection**
(`qml/pages/VirusPage.qml`, backend `src/antivirus.{h,cpp}`, context property
`Antivirus`):

* **On-access protection** (live check when a file is opened): a switch that
  starts/stops `clamav-daemon` + `clamav-clamonacc` through
  `pkexec systemctl`. The service runs as root and watches `/home`
  (Fanotify/Inotify).
* **Virus definitions**: version and date (from `clamscan --version` and
  `/var/lib/clamav`); **"Check for updates"** calls `pkexec freshclam`.
* **Manual scan**: folder field + "Scan". Runs as the user with
  `clamscan -r --stdout --no-summary`; progress (file counter + current path)
  live, and the summary at the end. Findings go under **"Current threats"**
  (name + path); "Forget the list" clears them. The privileged calls ask
  polkit; in Mica, the desktop's own agent draws that prompt.

Tested: a fresh EICAR test in a folder is detected ("Eicar-Test-Signature"),
scan and progress run, and the tile switches to "No action needed." as soon as
on-access protection is on, the definitions are current and there is no
threat.

### Gaming: MangoHud and Proton

The **Gaming** page (`qml/pages/GamingPage.qml`, backend
`src/gaming.{h,cpp}`, context property `Gaming`):

* **MangoHud**: "Frame rate and hardware overlay" — install/remove through the
  package manager (privileged.h).
* **Proton**: six loadable sources plus Valve's Proton:
  * **Proton-CachyOS** (`CachyOS/proton-cachyos`) — marked **Recommended**,
  * **Proton-GE** (`GloriousEggroll/proton-ge-custom`),
  * **Proton-EM** (`BananaWorks07/Proton`),
  * **Proton-Wineland** (`nanomatters/proton-cachyos`),
  * **DW-Proton** (`dawn-winery/dwproton-mirror`),
  * **Proton-RTSP** (`SpookySkeletons/proton-rtsp`),
  * **Proton (Valve)** — Valve publishes no archive; these builds live in
    Steam's `steamapps/common/Proton*` and are **taken over** from there
    (copied, not moved).
* **One file per source and release**: for every release, the file that
  matches the machine is chosen — **x86-64-v3** on CPUs with AVX2/BMI2,
  otherwise `x86_64`, and `aarch64`/`arm64` on ARM. The name patterns are
  stored per source (`proton-$tag-x86_64` etc.); the file is matched exactly by
  its name without the archive extension, not by a mere suffix.
* **Download**: curl, then a **checksum** (`.sha512sum` or `.sha256sum`, both
  recognized; sha512 or sha256 depending on the file). Only then unpack (the
  archive must contain `compatibilitytool.vdf`) and **then** replace the old
  release.
* **Check for updates** compares the installed builds with the newest release
  of their source; **Remove** deletes a build; **Set as standard** writes
  Steam's global default (`CompatToolMapping` "0" in
  `~/.steam/root/config/config.vdf`), with a backup beside it and a bracket
  check before writing.
* **Choose releases** through the "Releases" dialog (per source, newest first,
  with date, size and release) — the newest release can also be fetched
  directly with "Install latest".
* Version and state come from the builds' `version` files or from Steam's
  config.vdf; "Standard" then appears at the corresponding version.

### Window and color

* The **Home** section is gone (it was duplicated) — Settings opens on
  **System**.
* The window background is now the reference's flat dark gray (`#202020`,
  light `#f3f3f3`) instead of the wallpaper-tinted Mica material; this makes the page
  and cards (`#2b2b2b`) match the screenshots.
* Side icons: navigation bar **20 px**, security page tiles **24 px**.
* The top title "Settings" above the account is removed (it was duplicated in
  the window bar), as is the **back button** (Alt+← still works). The profile
  picture and name therefore sit higher; the list (System, Bluetooth …) stays
  exactly where it was through a fixed margin.
* AdGuard Home: no off switch anymore; it **runs and always starts** (the
  service is quietly enabled with `systemctl enable --now`), plus the
  **DNS servers** card with primary and secondary server
  (`POST /control/dns_config`) and suggestions (AdGuard DNS, Cloudflare, Quad9).

### Firewall (UFW)

The **Firewall & network protection** tile is real
(`qml/pages/FirewallPage.qml`, backend `src/firewall.{h,cpp}`, context
property `Firewall`):

* Status, default policies and the rules are read from UFW's own files
  (`/etc/ufw/ufw.conf`, `/etc/default/ufw`, `/etc/ufw/user.rules`) — anyone may
  read those, so no password is needed to display them.
* **Turning it on/off** and **changing rules** (port, TCP/UDP, allow/deny →
  `ufw allow|deny <port>/<proto>`, "Remove" → `ufw delete …`) need root. That
  runs through `src/privileged.h`: **passwordless sudo** (`sudo -n`, already
  set up here through `/etc/sudoers.d/10-nopasswd`) and, only where sudo asks,
  **pkexec** with the polkit prompt.

### AdGuard Home (own page, native, no WebEngine)

The **AdGuard Home** tile leads to its own page
(`qml/pages/AdGuardPage.qml`, backend `src/adguard.{h,cpp}`, context property
`AdGuard`). No embedded web interface: the page controls AdGuard through its
**HTTP API** at `127.0.0.1:3000` (Basic Auth, fields checked against AdGuard's
`openapi.yaml`).

* **Service**: AdGuard Home is the machine's DNS resolver; it **runs and
  always starts** — the page quietly enables the service on load
  (`systemctl enable --now AdGuardHome.service`, privileged.h). No off switch.
* **DNS servers**: primary and secondary server (`POST /control/dns_config`,
  read from `/control/dns_info`) with the suggestions AdGuard DNS, Cloudflare
  and Quad9.
* **Sign-in**: enter user + password once; they are kept as `adguard-user` /
  `adguard-password` in `~/.config/mica/mica.conf`. "Sign out" deletes them
  again.
* **Protection**: "Block ads and trackers" (AdGuard's protection switch,
  `POST /control/status`), counters from `/control/stats` (DNS queries and
  blocked ones, with percentage).
* **Filter lists** from `/control/filtering/status`: each with a switch
  (`set_url`) and rule count, plus **"Update the filter lists"**
  (`/control/filtering/refresh`).

Tested with the real credentials: the counters (10,426 queries, 173 blocked),
the three lists (AdGuard DNS filter 191,253 rules, AdAway, EasyList) and the
switches are displayed and written.

### Apps: system apps hidden

The **Apps → Installed apps** list now shows only what is really an app: what
the system **requires** stays out. pacman itself decides this
(`shell/src/appmodel.cpp`, new `hideSystem`):

* Packages installed **as a dependency** (`Install Reason: installed as a
  dependency`) and packages that **base or mica** need (`Required By`) — that
  is, Qt tools, KDE/Plasma internals, Konsole, zenity, v4l-utils, hwloc,
  portals and Mica's own programs.
* The mapping uses `pacman -Qo` (which package owns the .desktop file),
  everything once with `LC_ALL=C` so the field names are readable.
* The filter applies **only** in Settings (`Apps.hideSystem = true` when the
  page opens); the Start menu and taskbar still show everything.
* Of 102 .desktop files, 27 apps remain (Firefox, Kate, KWrite, Gwenview,
  Steam, Discord, LM-Studio, Meld, Micro, Vim, btop++, Alacritty, OpenCode,
  ProtonPlus, Volume Control, NVIDIA Settings, CachyOS Tools …).

Also tidied up along the way: machine-translated placeholders that broke
(`%1` became `1`) are fixed — including "27 apps found".

### Network: Wi-Fi only with Wi-Fi hardware

NetworkManager's `WirelessHardwareEnabled` also reports `true` without any
Wi-Fi card — that is why the Wi-Fi section was visible. Now the hardware
itself counts: `shell/src/systemstatus.cpp` queries NetworkManager's device
list (`GetDevices` → `DeviceType`; 2 is Wi-Fi). A stick or card plugged in
later brings the Wi-Fi feature back by itself — in Settings **and** in the
shell's Quick Settings.

In addition, the devices in **Network & internet** now have a fixed order:
**Ethernet first**, then Wi-Fi (`shell/src/network.cpp`).

### Ethernet: configuring the card itself

Under **Network & internet → Ethernet** (expand the card → "More settings")
there is a page of its own (`qml/pages/EthernetPage.qml`, backend
`src/ethernet.{h,cpp}`, context property `Ethernet`) with what Linux can do on
the card and what is **not** already elsewhere (Firewall and AdGuard have
pages of their own):

* **Connection**: speed, duplex, auto-negotiation, link, driver, bus (from
  `ethtool`).
* **Hardware acceleration**: the offloads that can be switched off, as
  switches — RX/TX checksumming, scatter-gather, TCP/generic segmentation
  offload, generic receive offload, RX/TX VLAN offload, TX no-cache copy,
  RX FCS, RX all, RX GRO list, RX UDP GRO forwarding. Those the driver fixes
  (`[fixed]`) are left out; they cannot be changed.
* **Buffers and timing**: **ring buffers** (RX/TX, with the maximum in the
  text) and — where the driver supports it — **interrupt coalescing**
  (rx/tx-usecs).
* **Power and frames**: **Wake-on-LAN**, **Energy-Efficient Ethernet** (EEE)
  and the **MTU**.

Writing uses `ethtool -K/-G/-C/-s/--set-eee` and `ip link set mtu`, that is,
through **passwordless sudo** (`runPrivileged`, otherwise pkexec with a polkit
prompt). Checked on `enp4s0` (1000 Mb/s, duplex full, all offloads on, ring
buffers 256/256, MTU 1500, EEE on, WOL supported/off).

### Dependency and system settings

* `packaging/arch/PKGBUILD`: **`clamav`** is now in `depends` (live
  protection, scans and definitions).
* Live protection needs the on-access lines in `/etc/clamav/clamd.conf`:
  `OnAccessIncludePath /home`, `OnAccessExcludeUname root`,
  `OnAccessMaxFileSize 20M`, `OnAccessExtraScanning yes`; then
  `systemctl enable --now clamav-daemon clamav-clamonacc`.
* The definitions are fetched by `freshclam` (in the test: daily 28183,
  main 63).

## Language: German, English, Italian, like the system

German is now the third language, the same everywhere:

* `shell/src/language.h` (shared by shell, Settings, Files and the lock
  screen) understands **`de`**: the value in `~/.config/mica/mica.conf`
  (`language=de|it|en|fr|es`, empty = like the system), the system language
  (German → German) and the locale (date and number format) follow the choice.
* In *Time & language → Mica language* are **Same as the system / Deutsch /
  English / Español / Français / Italiano**
  (`qml/pages/TimeLanguagePage.qml`).
* German catalogs lie next to the Italian ones and are compiled into
  `:/i18n/<name>_de.qm` at build time:
  `settings/i18n/mica-settings_de.ts` (1087 texts),
  `shell/i18n/mica-shell_de.ts` (457),
  `explorer/i18n/mica-files_de.ts` (277),
  `lock/i18n/mica-lock_de.ts` (3).
* Switching is live: the watcher on `mica.conf` reloads the translation and
  `QQmlEngine::retranslate()` updates the interface without a restart.

Your `~/.config/mica/mica.conf` already has `language=de`, so the interface is
German right after installation.

## Account header

The name next to the profile picture is **16 px semibold** (previously 14),
with a small **"Local account"** below it (`Lokales Konto` in German) — as in
the reference.

## Building and installing

The German catalogs are in **both** patches (the language logic
`language.h` is in the shell patch, the app catalogs in the settings patch):
apply `mica-rename.patch` first, then `mica-shell-taskbar.patch`, then
`mica-settings.patch`.

```bash
git clone https://github.com/vela-desktop/vela.git vela
cd vela && git checkout v0.2.1
git apply ~/Dokumente/mica-desktop/mica-rename.patch
git apply ~/Dokumente/mica-desktop/mica-shell-taskbar.patch
git apply ~/Dokumente/mica-desktop/mica-settings.patch

# ClamAV (on-access protection in the Privacy & security tab):
sudo pacman -S clamav

cmake -G Ninja -B build \
  -DMICA_BUILD_COMPOSITOR=OFF -DMICA_BUILD_TOOLS=OFF \
  -DMICA_BUILD_REPORT=OFF -DMICA_BUILD_POLKIT=OFF \
  -DMICA_BUILD_SHELL=ON -DCMAKE_BUILD_TYPE=Release
ninja -C build mica-shell mica-settings mica-files mica-lock

for pair in "shell/mica-shell:/usr/bin/mica-shell" \
            "settings/mica-settings:/usr/bin/mica-settings" \
            "explorer/mica-files:/usr/bin/mica-files" \
            "lock/mica-lock:/usr/bin/mica-lock"; do
  b=${pair%%:*}; d=${pair##*:}
  sudo cp "build/$b" /usr/bin/.new && sudo chmod 755 /usr/bin/.new && sudo mv -f /usr/bin/.new "$d"
done
pkill -x mica-shell   # the compositor restarts the shell immediately
```

The previously installed programs are backed up in
`.backup/mica-settings.before.bak` and `.backup/mica-shell.before.bak`.

## Where the original images come from

* Page icons: `win11react/windows11-settings`, `public/img/nav/*.webp` —
  Microsoft's own Settings icons (32 × 32, RGBA), here as PNG.
* Account picture: in the same place, `public/img/nav/defAccount.webp`.
* Item glyphs: **Segoe Fluent Icons** (Microsoft).
* Focus: Microsoft **Fluent UI System Icons** (`target`, MIT,
  `microsoft/fluentui-system-icons`).


## Updates: pacman instead of the Mica updater

The separate Mica updater is **not used in this build**: the compositor does
not start `mica-update-daemon` (`MICA_UPDATE_DAEMON=0` in
`session/mica-session.in`), and the shell shows no update notices.

In its place, the Settings app controls **pacman** itself
(`settings/src/updates.{h,cpp}`, page Updates):

* **Check for updates** — `sudo -n pacman -Syy` (refresh the databases, hidden)
  and `pacman -Qu`; below that are the packages found, with old and new
  release (`bash 5.2.037-1 -> 5.2.037-2`).
* **Install updates** — `sudo -n pacman -Syyuu --noconfirm` with **progress in
  percent** and status messages: databases, downloading (per package in %),
  checking, installing (`(3 of 12) installing bash`), hooks (`Hook: …`,
  "Updating UKI", "Building initramfs"), then **clean the package cache**
  (`paccache -rk1` and `-ruk0`).
* Runs **hidden** with root privileges: passwordless `sudo -n` (Mica's
  machines), otherwise `pkexec` — the password dialog comes from Mica's polkit
  agent, and no terminal opens.
* `MICA_UPDATE_FAKE` allows a substitute run (for checks and systems without
  pacman).


## All package managers: pacman, apt, dnf, zypper

The Updates page and the Gaming page **no longer** call pacman directly.
`settings/src/packagemanager.{h,cpp}` detects the system's package manager at
startup and builds every command from it:

| | pacman (Arch) | apt (Debian/Ubuntu) | dnf (Fedora) | zypper (openSUSE) |
|---|---|---|---|---|
| Refresh sources | `-Syy` | `update` | `-q makecache` | `refresh` |
| What is new | `-Qu` | `list --upgradable` | `-q list --upgrades` | `list-updates` |
| Upgrade everything | `-Syyuu --noconfirm` | `-y full-upgrade` | `-y upgrade` | `update` |
| Install | `-S --noconfirm` | `-y install` | `-y install` | `install` |
| Remove | `-Rns --noconfirm` | `-y remove` | `-y remove` | `remove` |
| Cache | `paccache -rk1/-ruk0` | `clean`, `autoremove` | `clean all`, `autoremove` | `clean --all` |

The parsing is specific to each manager: `bash 5.2-1 -> 5.2-2` (pacman),
`bash/jammy-updates 5.1-6ubuntu1.1 [upgradable from: 5.1-6ubuntu1]` (apt),
`bash.x86_64 5.2.26-5.fc42 updates` (dnf), the table rows of zypper.
Progress and status come from the respective output too: pacman
(`(1 of 2) installing bash`, hooks, UKI), apt (`Unpacking`, `Setting up …`,
triggers), dnf (`Upgrading : package 3/12`), zypper (`Installing …`).

The page therefore shows **"Package manager: pacman"** (or apt/dnf/zypper).

**MangoHud** and **Steam** are installed through the same layer
(`gaming.cpp`), with the package names the distribution has:
`mangohud` + `lib32-mangohud` (Arch) / `mangohud:i386` (Debian) /
`mangohud.i686` (Fedora) / `mangohud-32bit` (openSUSE). If **Steam** is
missing, the Gaming page shows a card to install it — without Steam, the
Proton builds are of no use. The Proton builds themselves still come as
tarballs from CachyOS' releases (that is independent of the distribution).

`MICA_PACKAGE_MANAGER=pacman|apt|dnf|zypper` overrides the detection, and
`MICA_UPDATE_FAKE` replaces the commands with a test program.
