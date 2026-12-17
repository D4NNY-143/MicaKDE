#!/usr/bin/env bash
# Installs the Mica greeter: SDDM with the Mica compositor (no KWin, no
# Plasma Login Manager) and the Mica theme.
#
# Run after building and installing Mica (build.sh), and from a TTY or the
# running session. It does not start SDDM; reboot to use the new greeter.
set -euo pipefail

SRC="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
WALLPAPER="$SRC/../../wallpapers/fish-oled-dark-4r.jpg"

info() { printf '\033[1;34m==>\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m!!\033[0m %s\n' "$*"; }

if [[ ${EUID:-$(id -u)} -ne 0 ]]; then
  warn "Run this with sudo: sudo $0"
  exit 1
fi

if ! command -v pacman >/dev/null 2>&1; then
  warn "pacman not found — this script is meant for Arch/CachyOS."
  exit 1
fi

if ! command -v mica-compositor >/dev/null 2>&1 || ! command -v mica-session >/dev/null 2>&1; then
  warn "Mica is not installed yet. Run ./build.sh first."
  exit 1
fi

if [[ ! -f /usr/share/wayland-sessions/mica.desktop ]]; then
  warn "/usr/share/wayland-sessions/mica.desktop is missing. Run ./build.sh first."
  exit 1
fi

info "Installing SDDM and layer-shell-qt"
pacman -S --needed --noconfirm sddm layer-shell-qt

info "Installing greeter compositor and configuration"
install -Dm755 "$SRC/mica-greeter" /usr/lib/mica/mica-greeter
install -Dm644 "$SRC/sddm.conf.d/10-mica-wayland.conf" /etc/sddm.conf.d/10-mica-wayland.conf

info "Installing Mica theme"
install -d /usr/share/sddm/themes/mica
install -m644 "$SRC/theme/metadata.desktop" "$SRC/theme/theme.conf" "$SRC/theme/Main.qml" /usr/share/sddm/themes/mica/
install -m644 "$WALLPAPER" /usr/share/sddm/themes/mica/background.jpg

info "Installing the Mica session where SDDM looks for it"
install -Dm644 /usr/share/wayland-sessions/mica.desktop /usr/local/share/wayland-sessions/mica.desktop

info "Switching the display manager to SDDM"
systemctl disable --now plasmalogin.service 2>/dev/null || true
systemctl enable sddm.service

echo
info "Done. Preview: sddm-greeter-qt6 --test-mode --theme /usr/share/sddm/themes/mica"
info "Reboot to log in through the Mica greeter. Plasma Login Manager and KWin are no longer used."
warn "Plasma Login Manager can be removed safely: sudo pacman -Rns plasma-login-manager"
warn "Review before removing KWin/Plasma: sudo pacman -Rns --print kwin plasma-workspace"
