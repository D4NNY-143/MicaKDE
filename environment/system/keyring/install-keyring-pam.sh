#!/usr/bin/env bash
# Unlocks Mica's password store at login (GNOME Keyring).
#
# Mica's session starts the Secret Service daemon chosen with `secret-backend`
# in ~/.config/mica/mica.conf (`gnome` or `kwallet`). Apps such as Discord,
# Chrome and VS Code keep their sign-ins there. This script installs
# gnome-keyring (if needed) and makes sure the login manager unlocks the login
# keyring with the password typed at login, so those apps don't ask for the
# password a second time.
#
# Run it once with sudo:
#   sudo environment/system/keyring/install-keyring-pam.sh
#
# Autologin note: greetd's [initial_session] and Plasma Login's autologin skip
# the password, so there is nothing to unlock the keyring with. Use the normal
# password login if apps should find their stored sign-ins unlocked.
set -euo pipefail

SERVICE="auto"
MODULE="pam_gnome_keyring.so"
AUTH_LINE='auth       optional     pam_gnome_keyring.so'
SESSION_LINE='session    optional     pam_gnome_keyring.so auto_start'

info() { printf '\033[1;34m==>\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m!!\033[0m %s\n' "$*" >&2; }
die() {
  warn "$*"
  exit 1
}

usage() {
  cat <<'EOF'
Usage: sudo install-keyring-pam.sh [--pam-service NAME]

Installs gnome-keyring and makes sure the login manager unlocks the login
keyring at login through PAM.

  --pam-service NAME   PAM service to use (default: the running display
                       manager; greetd, sddm, plasmalogin, gdm)
  -h, --help           show this help
EOF
}

while (($#)); do
  case $1 in
  --pam-service)
    (($# >= 2)) || die "--pam-service needs a name"
    SERVICE=$2
    shift 2
    ;;
  --pam-service=*)
    SERVICE=${1#*=}
    shift
    ;;
  -h | --help)
    usage
    exit 0
    ;;
  *)
    die "Unknown argument: $1 (try --help)"
    ;;
  esac
done

[[ ${EUID:-$(id -u)} -eq 0 ]] || die "Run this with sudo: sudo $0"
command -v pacman >/dev/null 2>&1 || die "pacman not found - this script is meant for Arch/CachyOS."

if ! command -v gnome-keyring-daemon >/dev/null 2>&1; then
  info "Installing gnome-keyring"
  pacman -S --needed --noconfirm gnome-keyring
fi

module=""
for candidate in /usr/lib/security/$MODULE /lib/security/$MODULE /usr/lib64/security/$MODULE; do
  if [[ -f $candidate ]]; then
    module=$candidate
    break
  fi
done
[[ -n $module ]] || die "$MODULE is missing even though gnome-keyring is installed."

if [[ $SERVICE == auto ]]; then
  unit="$(systemctl show -p Id --value display-manager 2>/dev/null || true)"
  case $unit in
  greetd.service) SERVICE=greetd ;;
  sddm.service) SERVICE=sddm ;;
  plasmalogin.service) SERVICE=plasmalogin ;;
  gdm.service) SERVICE=gdm ;;
  *)
    # The project's own greeter is greetd; keep it as the fallback.
    SERVICE=greetd
    ;;
  esac
  info "Login manager: ${unit:-unknown} (PAM service: $SERVICE)"
fi

# PAM looks in /etc/pam.d first, then in the distributor's directory. Plasma
# Login ships its service in /usr/lib/pam.d; it already unlocks GNOME Keyring
# and KWallet when their modules are installed.
etc_file="/etc/pam.d/$SERVICE"
vendor_file="/usr/lib/pam.d/$SERVICE"
already=""
for file in "$etc_file" "$vendor_file"; do
  if [[ -f $file ]] && grep -Eq "^[[:space:]]*-?[[:space:]]*(auth|session)[[:space:]]+.*${MODULE}" "$file"; then
    already=$file
    break
  fi
done

if [[ -n $already ]]; then
  info "$SERVICE already unlocks the login keyring ($already)"
  changed=0
else
  if [[ ! -f $etc_file && -f $vendor_file ]]; then
    info "Copying $vendor_file to $etc_file for local changes"
    install -Dm644 "$vendor_file" "$etc_file"
  fi
  [[ -f $etc_file ]] ||
    die "No PAM service '$SERVICE' ($etc_file or $vendor_file). Pass --pam-service with the login manager's name."

  backup="$etc_file.mica-backup.$(date +%Y%m%d-%H%M%S)"
  cp -a "$etc_file" "$backup"
  info "Backed up $etc_file to $backup"

  changed=0
  add_line() {
    local line=$1 type=${1%%[[:space:]]*}
    if ! grep -Eq "^[[:space:]]*${type}[[:space:]]+.*${MODULE}" "$etc_file"; then
      if [[ $changed -eq 0 ]]; then
        printf '\n# Mica: unlock the login keyring with the password typed at login.\n' >>"$etc_file"
      fi
      printf '%s\n' "$line" >>"$etc_file"
      changed=1
    fi
  }
  add_line "$AUTH_LINE"
  add_line "$SESSION_LINE"
  if [[ $changed -eq 0 ]]; then
    info "$etc_file already unlocks the login keyring"
  else
    info "Added the GNOME Keyring lines to $etc_file"
  fi
fi

cat <<'EOF'

Done. Log out and back in once.

Check after login:
  busctl --user status org.freedesktop.secrets
  cat "$XDG_RUNTIME_DIR/mica-credential-compat.status"

Discord, Chrome and VS Code then keep their sign-ins in the keyring. If an
app still asks every time, make sure Mica's Settings > System > Password
storage shows "The password store is running."
EOF
