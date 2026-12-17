# Services and dependencies

Mica's Settings integrate system services that are not part of the theme files.
This page lists what belongs to them, what is shipped here and what every
machine has to set up itself.

| Service | Package / source | Configuration | Automatic? |
| --- | --- | --- | --- |
| ClamAV | `clamav` (pacman) | `/etc/clamav/clamd.conf` (on-access), `freshclam.conf` | yes, via `setup.sh` |
| UFW | `ufw`, `ufw-extras` (pacman) | `/etc/ufw/ufw.conf`, `/etc/default/ufw` | yes, via `setup.sh` |
| AdGuard Home | manual, `/opt/AdGuardHome` | `/opt/AdGuardHome/AdGuardHome.yaml`, API on 127.0.0.1:3000 | no — see `adguard/README.md` |
| MangoHud | `mangohud`, `lib32-mangohud` | `~/.config/MangoHud/MangoHud.conf` | yes, via `install.sh` |
| ProtonPlus | `protonplus` | – | package only, no configuration |
| Clipboard | `wl-clip-persist` | autostart entry | yes, via `install.sh` |
| Task Manager | `plasma-systemmonitor` | – | package only |
| Video player | `vlc` | `~/.config/vlc/vlcrc` | yes, via `install.sh` |
| Image viewer | `fotos` (manual) or `gwenview` | `~/.config/fotosrc` | Fotos manual; Gwenview via `setup.sh` |
| Text editor | `kate` | `~/.config/katerc` | yes, via `install.sh` |

The full list of explicitly installed packages is in
`../packages-explicit.txt`. **AdGuard Home is deliberately absent** because it
is not a pacman package.

## ClamAV (on-access protection)

`clamav/clamd-onaccess.conf` contains the extension for `/etc/clamav/clamd.conf`:
scan `/home`, 20 MB per file, extra scanning modes. It belongs to these
services:

```sh
sudo systemctl enable --now clamav-daemon clamav-freshclam clamav-clamonacc
```

`clamav-clamonacc` needs the quarantine directory from its unit file.
Without `/root/quarantine` the service does not start ("Failed to get realpath
of /root/quarantine"). `setup.sh` creates it:

```sh
sudo mkdir -p /root/quarantine && sudo chmod 700 /root/quarantine
sudo systemctl restart clamav-clamonacc
```

Mica's *Security → Virus protection* page reads the service state and the age
of the signatures; `freshclam` updates them.

## UFW

`ufw/ufw.conf` matches the system file with `ENABLED=yes`. The defaults from
`/etc/default/ufw` (incoming `DROP`, outgoing `ACCEPT`, IPv6 on) stay
unchanged. No custom rules are included — Mica's firewall page manages them
through `ufw` and `pkexec`.

Enable it:

```sh
sudo ufw --force enable
sudo ufw status verbose
```

## MangoHud and gaming

`install.sh` copies `config/MangoHud/MangoHud.conf` to
`~/.config/MangoHud/`. This is the overlay from the taskbar/gaming setup:
7 columns, GPU/VRAM/CPU/RAM/engine/FPS, colors and a 24 px font.
`config/mica/gaming.conf` (DXVK, MangoHud, Proton NVAPI) is installed too.
`protonplus` is listed as a package only.

## Desktop apps

The four fixed desktop apps are installed by `setup.sh` where available:

- **Task Manager:** `plasma-systemmonitor`
- **Video player:** `vlc`
- **Image viewer:** `gwenview` (fallback; Fotos itself is a manual installation)
- **Text editor:** `kate`

They are pinned in the Start menu (`config/Mica/mica-shell.conf`), and the
default-app entries (`config/mimeapps.list`) point images at Fotos and video at
VLC.

## Everything at once

```sh
cd environment
./install.sh                     # user configuration (no sudo)
sudo ./system/services/setup.sh  # packages, ClamAV, UFW, AdGuard check
```

`setup.sh` is optional and idempotent: it installs only missing packages, adds
the on-access lines only when they are missing and enables UFW only when it is
still off. AdGuard Home is not installed automatically (network access and
taking over DNS is a deliberate decision).
