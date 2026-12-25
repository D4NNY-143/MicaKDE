#!/usr/bin/env bash
# Mica Desktop Environment — installer
# Copies the configuration to ~/.config and backs up existing files first.
set -euo pipefail

SRC="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
CONFIG="${XDG_CONFIG_HOME:-$HOME/.config}"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
WALLPAPER="$DATA/wallpapers/mica/fish-oled-dark-4r.jpg"
STAMP="$(date +%Y%m%d-%H%M%S)"
BACKUP="$CONFIG/mica-desktop-backup-$STAMP"

info() { printf '\033[1;34m==>\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m!!\033[0m %s\n' "$*"; }

xdg_dir() {
  local key="$1" fallback="$2" out
  if command -v xdg-user-dir >/dev/null 2>&1; then
    out="$(xdg-user-dir "$key" 2>/dev/null || true)"
    if [[ -n "$out" && "$out" != "$HOME" ]]; then
      printf '%s\n' "$out"
      return
    fi
  fi
  printf '%s\n' "$HOME/$fallback"
}

DOWNLOAD="$(xdg_dir DOWNLOAD Downloads)"
DOCUMENTS="$(xdg_dir DOCUMENTS Documents)"
PICTURES="$(xdg_dir PICTURES Pictures)"
MUSIC="$(xdg_dir MUSIC Music)"
VIDEOS="$(xdg_dir VIDEOS Videos)"

install_config() {
  local src="$1" dest="$2" mode="${3:-644}"
  local rel="${dest#"$HOME"/}"

  if [[ -e "$dest" ]]; then
    mkdir -p "$BACKUP/$(dirname "$rel")"
    cp -a "$dest" "$BACKUP/$rel"
  fi
  mkdir -p "$(dirname "$dest")"
  sed -e "s|@HOME@|$HOME|g" \
      -e "s|@DOWNLOAD@|$DOWNLOAD|g" \
      -e "s|@DOCUMENTS@|$DOCUMENTS|g" \
      -e "s|@PICTURES@|$PICTURES|g" \
      -e "s|@MUSIC@|$MUSIC|g" \
      -e "s|@VIDEOS@|$VIDEOS|g" \
      "$src" > "$dest"
  chmod "$mode" "$dest"
  printf '  %s\n' "$rel"
}

if ! command -v mica-settings >/dev/null 2>&1; then
  warn "Mica Desktop was not found — the files are installed anyway."
fi

info "Installing Mica configuration"
install_config "$SRC/config/mica/mica.conf"                    "$CONFIG/mica/mica.conf" 600
install_config "$SRC/config/mica/gaming.conf"                  "$CONFIG/mica/gaming.conf" 600
install_config "$SRC/config/mica/themes/app-color.conf"        "$CONFIG/mica/themes/app-color.conf" 600
install_config "$SRC/config/Mica/mica-shell.conf"              "$CONFIG/Mica/mica-shell.conf" 600
install_config "$SRC/config/Mica/mica-files.conf"              "$CONFIG/Mica/mica-files.conf" 600

info "Installing desktop settings"
install_config "$SRC/config/gtk-3.0/settings.ini"              "$CONFIG/gtk-3.0/settings.ini"
install_config "$SRC/config/gtk-4.0/settings.ini"              "$CONFIG/gtk-4.0/settings.ini"
install_config "$SRC/config/kdeglobals"                        "$CONFIG/kdeglobals" 600
install_config "$SRC/config/katerc"                            "$CONFIG/katerc" 600
install_config "$SRC/config/konsolerc"                         "$CONFIG/konsolerc" 600
install_config "$SRC/config/mimeapps.list"                     "$CONFIG/mimeapps.list"
install_config "$SRC/config/fotosrc"                           "$CONFIG/fotosrc" 600
install_config "$SRC/config/vlc/vlcrc"                         "$CONFIG/vlc/vlcrc" 600
install_config "$SRC/config/autostart/wl-clip-persist.desktop" "$CONFIG/autostart/wl-clip-persist.desktop"

# Fotos may not be installed everywhere: fall back to Gwenview for images and
# for the Start menu pin.
if ! command -v fotos >/dev/null 2>&1 && command -v gwenview >/dev/null 2>&1; then
  sed -i 's/org\.kde\.fotos\.desktop/org.kde.gwenview.desktop/g' \
      "$CONFIG/mimeapps.list" "$CONFIG/Mica/mica-shell.conf"
  warn "Fotos is not installed; image associations and the pin use Gwenview."
fi

info "Installing gaming configuration"
install_config "$SRC/config/MangoHud/MangoHud.conf"            "$CONFIG/MangoHud/MangoHud.conf"

if [[ -f "$SRC/wallpapers/fish-oled-dark-4r.jpg" ]]; then
  info "Installing wallpaper"
  mkdir -p "$(dirname "$WALLPAPER")"
  install -m644 "$SRC/wallpapers/fish-oled-dark-4r.jpg" "$WALLPAPER"
  printf '  %s\n' "${WALLPAPER#"$HOME"/}"
fi

if ! command -v wl-clip-persist >/dev/null 2>&1; then
  warn "wl-clip-persist is missing (the autostart entry would point nowhere): pacman -S wl-clip-persist"
fi

for app in plasma-systemmonitor vlc kate; do
  command -v "$app" >/dev/null 2>&1 || warn "$app is missing (desktop app): pacman -S $app"
done
command -v fotos >/dev/null 2>&1 || command -v gwenview >/dev/null 2>&1 \
  || warn "No image viewer found (Fotos or Gwenview)."

if ! command -v gnome-keyring-daemon >/dev/null 2>&1; then
  warn "gnome-keyring is missing (password storage for Discord, Chrome, VS Code, ...)."
  warn "Install it with: pacman -S gnome-keyring"
fi
if ! grep -q pam_gnome_keyring /etc/pam.d/* /usr/lib/pam.d/* 2>/dev/null; then
  warn "The login keyring is not unlocked by PAM yet."
  warn "After setting up the login manager: sudo system/keyring/install-keyring-pam.sh"
fi
if grep -Rqs '^User=' /etc/plasmalogin.conf /etc/plasmalogin.conf.d 2>/dev/null ||
   grep -qs '^\[initial_session\]' /etc/greetd/config.toml 2>/dev/null; then
  info "Autologin detected: for the keyring without a password prompt run"
  info "  environment/system/keyring/setup-passwordless.sh   (as your user, inside Mica)"
fi

echo
info "Done. Backed-up files are in: ${BACKUP#"$HOME"/}"
info "Set up monitors in Mica Settings (outputs.conf is created automatically)."
