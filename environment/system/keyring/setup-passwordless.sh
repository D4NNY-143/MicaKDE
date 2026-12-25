#!/usr/bin/env bash
# Passwordless password store for autologin (GNOME Keyring).
#
# With autologin there is no login password for PAM to unlock the keyring
# with. This script therefore creates an *unencrypted* login keyring (empty
# keyring password) and makes Mica's session start GNOME Keyring in login mode
# with that empty password. Discord, Chrome, VS Code and other apps then keep
# their sign-ins without ever asking for a password.
#
# SECURITY: the keyring file is stored unencrypted. Anyone who can read your
# home directory can read every secret in it. That is the price of autologin
# without a password prompt. Use `install-keyring-pam.sh` instead if the
# account password should protect the keyring.
#
# Run it as your normal user (not with sudo), inside the Mica session:
#   environment/system/keyring/setup-passwordless.sh
#
# Undo: remove
#   ~/.config/systemd/user/mica-gnome-keyring-compat.service.d/autologin.conf
# unmask gnome-keyring-daemon.socket and gnome-keyring-daemon.service, remove
# /etc/pam.d/plasmalogin (and plasmalogin-autologin) so the vendor files in
# /usr/lib/pam.d apply again, and delete ~/.local/share/keyrings/login.keyring
# (that deletes the saved secrets).
set -euo pipefail

info() { printf '\033[1;34m==>\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m!!\033[0m %s\n' "$*" >&2; }
die() {
  warn "$*"
  exit 1
}

if [[ ${EUID:-$(id -u)} -eq 0 ]]; then
  die "Run this as your user, without sudo: environment/system/keyring/setup-passwordless.sh"
fi

command -v systemctl >/dev/null 2>&1 || die "systemd (systemctl) not found."
command -v pacman >/dev/null 2>&1 || die "pacman not found - this script is meant for Arch/CachyOS."

if ! command -v gnome-keyring-daemon >/dev/null 2>&1; then
  info "Installing gnome-keyring"
  sudo pacman -S --needed --noconfirm gnome-keyring
fi

unit_dir="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/mica-gnome-keyring-compat.service.d"
config="${XDG_CONFIG_HOME:-$HOME/.config}/mica/mica.conf"
keyrings="${XDG_DATA_HOME:-$HOME/.local/share}/keyrings"

if [[ -f $keyrings/login.keyring ]]; then
  warn "A login keyring already exists ($keyrings/login.keyring)."
  warn "This script does not change its password. If it is encrypted, remove it"
  warn "(deletes its saved secrets) or set an empty password with seahorse first."
fi

info "Selecting GNOME Keyring in mica.conf"
mkdir -p "$(dirname "$config")"
touch "$config"
if grep -q '^secret-backend=' "$config"; then
  tmp="$(mktemp)"
  sed 's/^secret-backend=.*/secret-backend=gnome/' "$config" >"$tmp"
  mv "$tmp" "$config"
else
  printf 'secret-backend=gnome\n' >>"$config"
fi
chmod 600 "$config" 2>/dev/null || true

info "Adding the passwordless GNOME Keyring unit"
mkdir -p "$unit_dir"
cat >"$unit_dir/autologin.conf" <<'EOF'
# Passwordless login keyring (autologin): GNOME Keyring is initialized with an
# empty login password, so the keyring is unencrypted and needs no prompt.
# Remove this file to go back to PAM-unlocked, encrypted storage.
[Service]
ExecStart=
ExecStart=/usr/bin/gnome-keyring-daemon --login --foreground --components=secrets
StandardInput=data
StandardInputData=Cg==
EOF

info "Disabling the distribution's own keyring activation"
systemctl --user mask --now gnome-keyring-daemon.socket gnome-keyring-daemon.service >/dev/null 2>&1 || true

# PAM must not start a locked keyring daemon of its own: Mica's unit is the one
# that knows the empty password. Copy the login manager's PAM service to
# /etc/pam.d and comment the keyring lines there (the vendor file stays
# untouched).
info "Keeping PAM out of the keyring (backup in /etc/pam.d)"
for service in plasmalogin plasmalogin-autologin greetd sddm gdm; do
  vendor="/usr/lib/pam.d/$service"
  etc="/etc/pam.d/$service"
  source_file=""
  if [[ -f $etc ]]; then
    source_file=$etc
  elif [[ -f $vendor ]]; then
    source_file=$vendor
  else
    continue
  fi
  if ! grep -Eq 'pam_(gnome_keyring|kwallet5)\.so' "$source_file"; then
    continue
  fi
  tmp="$(mktemp)"
  sed -E 's@^([[:space:]]*-?(auth|session|password)[[:space:]]+.*pam_(gnome_keyring|kwallet5)\.so.*)$@# \1@' \
    "$source_file" >"$tmp"
  if [[ -f $etc ]]; then
    backup="$etc.mica-backup.$(date +%Y%m%d-%H%M%S)"
    sudo cp -a "$etc" "$backup"
    info "  $etc -> $backup"
  fi
  sudo install -Dm644 "$tmp" "$etc"
  rm -f "$tmp"
  info "  $etc: keyring lines commented"
done

systemctl --user daemon-reload
systemctl --user restart mica-gnome-keyring-compat.service
for _ in $(seq 1 50); do
  systemctl --user is-active --quiet mica-gnome-keyring-compat.service && break
  sleep 0.1
done

if command -v secret-tool >/dev/null 2>&1; then
  info "Testing the keyring (no prompt, no password)"
  key="mica-self-test-$RANDOM$RANDOM"
  if printf 'ok' | timeout 10 secret-tool store --label="Mica keyring self-test" test "$key" 2>/dev/null; then
    value="$(timeout 5 secret-tool lookup test "$key" 2>/dev/null || true)"
    timeout 5 secret-tool clear test "$key" >/dev/null 2>&1 || true
    [[ $value == ok ]] || die "The keyring did not return the test value. Log out and back in once, then rerun this script."
    info "The keyring stores and returns secrets without a prompt"
  else
    warn "The keyring test timed out or failed. Log out and back in once, then rerun this script."
  fi
fi

cat <<'EOF'

Done. Mica now uses GNOME Keyring with an empty login password: no prompt at
login and no prompt in Discord, Chrome or VS Code.

SECURITY: ~/.local/share/keyrings/login.keyring is stored unencrypted. Anyone
who can read your home directory can read every secret stored there. This is
only appropriate because autologin already lets anyone at the machine log in.

Log out and back in once so the session starts the keyring this way.
EOF
