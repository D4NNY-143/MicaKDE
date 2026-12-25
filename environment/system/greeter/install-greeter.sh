#!/usr/bin/env bash
# Installs the built-in Mica greeter with greetd.
#
# Run this after building and installing Mica (./build.sh), from a terminal in
# the running session. It replaces Plasma Login Manager / SDDM as the display
# manager but does not start greetd: reboot to use it.
#
# Autologin: without an option, the installer reads Plasma Login Manager's
# autologin configuration and reproduces it with greetd's [initial_session].
set -euo pipefail

SRC="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
WALLPAPER="$SRC/../../wallpapers/fish-oled-dark-4r.jpg"
PLM_CONFIG="/etc/plasmalogin.conf"
PLM_CONFIG_DIR="/etc/plasmalogin.conf.d"

info() { printf '\033[1;34m==>\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m!!\033[0m %s\n' "$*" >&2; }
die() {
  warn "$*"
  exit 1
}

usage() {
  cat <<'EOF'
Usage: sudo install-greeter.sh [--autologin USER | --no-autologin]

Installs greetd and the built-in Mica greeter.

Without an option, the Plasma Login Manager autologin configuration is read
from /etc/plasmalogin.conf and /etc/plasmalogin.conf.d/*.conf and reproduced
with greetd's [initial_session]. Use --autologin USER to choose the user, or
--no-autologin to always show the greeter.

  --autologin USER   start /usr/bin/mica-session as USER at boot
  --no-autologin     do not autologin; show the Mica greeter
  -h, --help         show this help
EOF
}

trim() {
  local value=$1
  value="${value#"${value%%[![:space:]]*}"}"
  value="${value%"${value##*[![:space:]]}"}"
  printf '%s' "$value"
}

toml_escape() {
  local value=$1
  value=${value//\\/\\\\}
  value=${value//\"/\\\"}
  printf '%s' "$value"
}

autologin_mode="" # "user" or "off"; empty means detect from Plasma Login Manager
autologin_user=""

while (($#)); do
  case $1 in
  --autologin)
    (($# >= 2)) || die "--autologin needs a user name"
    [[ $2 != -* ]] || die "--autologin needs a user name"
    [[ $autologin_mode != off ]] || die "--autologin and --no-autologin are mutually exclusive"
    autologin_mode=user
    autologin_user=$2
    shift 2
    ;;
  --autologin=*)
    [[ $autologin_mode != off ]] || die "--autologin and --no-autologin are mutually exclusive"
    autologin_mode=user
    autologin_user=${1#*=}
    shift
    ;;
  --no-autologin)
    [[ $autologin_mode != user ]] || die "--autologin and --no-autologin are mutually exclusive"
    autologin_mode=off
    autologin_user=""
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

if [[ ${EUID:-$(id -u)} -ne 0 ]]; then
  die "Run this with sudo: sudo $0"
fi

if ! command -v pacman >/dev/null 2>&1; then
  die "pacman not found - this script is meant for Arch/CachyOS."
fi

for file in "$SRC/greetd-config.toml" "$SRC/mica-greeter-session" "$SRC/mica-greeter-run" "$WALLPAPER"; do
  [[ -e $file ]] || die "Missing $file"
done

missing=()
for path in /usr/bin/mica-greeter /usr/bin/mica-compositor /usr/bin/mica-session; do
  [[ -x $path ]] || missing+=("$path")
done
if (( ${#missing[@]} > 0 )); then
  die "Mica is not installed (missing: ${missing[*]}). Run ./build.sh from the repository root first."
fi

# The last User= value in the [Autologin] group wins, as with Plasma Login
# Manager's main configuration and its sorted drop-ins. An empty value or
# "none" means no autologin.
plm_last_user=""
plm_last_file=""

detect_plm_autologin() {
  local file section line value
  local -a files=()

  if [[ -f $PLM_CONFIG ]]; then
    files+=("$PLM_CONFIG")
  fi
  if [[ -d $PLM_CONFIG_DIR ]]; then
    for file in "$PLM_CONFIG_DIR"/*.conf; do
      [[ -f $file ]] && files+=("$file")
    done
  fi
  if (( ${#files[@]} == 0 )); then
    return 0
  fi

  for file in "${files[@]}"; do
    section=""
    while IFS= read -r line || [[ -n $line ]]; do
      line=${line%$'\r'}
      line=$(trim "$line")
      [[ -n $line ]] || continue
      case $line in
      \#* | \;*) continue ;;
      esac

      if [[ $line == \[*\] ]]; then
        section=${line:1:${#line}-2}
        section=$(trim "$section")
        continue
      fi

      if [[ $section == Autologin && $line =~ ^User[[:space:]]*=(.*)$ ]]; then
        value=$(trim "${BASH_REMATCH[1]}")
        if [[ ${#value} -ge 2 ]]; then
          if [[ $value == \"*\" && $value == *\" ]]; then
            value=${value:1:${#value}-2}
          elif [[ $value == \'*\' && $value == *\' ]]; then
            value=${value:1:${#value}-2}
          fi
        fi
        plm_last_user=$value
        plm_last_file=$file
      fi
    done <"$file"
  done
}

validate_autologin_user() {
  local user=$1

  if [[ -z $user || ${user,,} == none ]]; then
    die "Invalid autologin user: '$user'"
  fi
  case $user in
  *[[:space:]]* | *[[:cntrl:]]*) die "Invalid autologin user (whitespace or control character): '$user'" ;;
  esac
  if ! getent passwd "$user" >/dev/null 2>&1; then
    die "Autologin user '$user' does not exist. Use --autologin USER or --no-autologin."
  fi
  if [[ $(id -u "$user") -eq 0 ]]; then
    die "Refusing autologin as root. Use a normal user or --no-autologin."
  fi
}

detect_plm_autologin

final_user=""
if [[ $autologin_mode == user ]]; then
  final_user=$(trim "$autologin_user")
  validate_autologin_user "$final_user"
  info "Autologin user from --autologin: $final_user"
  if [[ -n $plm_last_user && ${plm_last_user,,} != none ]]; then
    info "Ignoring Plasma Login Manager autologin for '$plm_last_user' from $plm_last_file"
  fi
elif [[ $autologin_mode == off ]]; then
  info "Autologin disabled by --no-autologin"
  if [[ -n $plm_last_user && ${plm_last_user,,} != none ]]; then
    info "Ignoring Plasma Login Manager autologin for '$plm_last_user' from $plm_last_file"
  fi
elif [[ -n $plm_last_user && ${plm_last_user,,} != none ]]; then
  final_user=$plm_last_user
  validate_autologin_user "$final_user"
  info "Plasma Login Manager autologin detected in $plm_last_file: $final_user"
elif [[ -n $plm_last_file ]]; then
  info "Plasma Login Manager autologin is not enabled (User=${plm_last_user:-empty} in $plm_last_file)"
else
  info "No Plasma Login Manager autologin configuration found"
fi

info "Installing greetd"
pacman -S --needed --noconfirm greetd

if ! getent group greeter >/dev/null 2>&1; then
  groupadd --system greeter
fi

if ! getent passwd greeter >/dev/null 2>&1; then
  info "Creating the 'greeter' system user"
  useradd --system --gid greeter \
    --home-dir /var/lib/greetd \
    --shell /usr/sbin/nologin \
    --groups video \
    greeter
fi

# The compositor needs the GPU. logind usually grants the device nodes; the
# video group is the fallback for setups without a logind session.
if ! id -nG greeter | tr ' ' '\n' | grep -qx video; then
  info "Adding the 'greeter' user to the video group"
  usermod -aG video greeter
fi

# The greeter's home. Keep it even if a package already created the user.
install -d -m 0700 /var/lib/greetd
chown greeter:greeter /var/lib/greetd

# Build the installed configuration from the single template. Autologin only
# appends a complete [initial_session] table; the installed file never contains
# a placeholder.
config_tmp="$(mktemp "${TMPDIR:-/tmp}/mica-greetd-config.XXXXXX")"
trap 'rm -f "$config_tmp"' EXIT
cp -- "$SRC/greetd-config.toml" "$config_tmp"
if [[ -n $final_user ]]; then
  {
    printf '\n[initial_session]\n'
    printf 'command = "/usr/bin/mica-session"\n'
    printf 'user = "%s"\n' "$(toml_escape "$final_user")"
  } >>"$config_tmp"
fi

backup=""
if [[ -f /etc/greetd/config.toml ]]; then
  backup="/etc/greetd/config.toml.bak.$(date +%Y%m%d-%H%M%S)"
  while [[ -e $backup ]]; do
    backup="${backup}.1"
  done
  cp -a /etc/greetd/config.toml "$backup"
  info "Backed up /etc/greetd/config.toml to $backup"
fi

info "Installing the greetd configuration"
install -Dm644 "$config_tmp" /etc/greetd/config.toml
rm -f "$config_tmp"
trap - EXIT

info "Installing the greeter session scripts"
install -Dm755 "$SRC/mica-greeter-session" /usr/lib/mica/mica-greeter-session
install -Dm755 "$SRC/mica-greeter-run" /usr/lib/mica/mica-greeter-run

info "Installing the greeter wallpaper"
install -Dm644 "$WALLPAPER" /usr/share/mica/greeter-wallpaper.jpg

for unit in plasmalogin.service sddm.service; do
  if systemctl cat "$unit" >/dev/null 2>&1; then
    info "Disabling $unit"
    systemctl disable "$unit" >/dev/null 2>&1 || warn "Could not disable $unit"
  fi
done

info "Enabling greetd.service (it starts on the next boot)"
systemctl enable greetd.service >/dev/null

# Apps such as Discord, Chrome and VS Code keep their sign-ins in the Secret
# Service. At the greeter the password is typed, so PAM can unlock the login
# keyring once; autologin bypasses this (see the keyring README).
keyring_installer="$SRC/../keyring/install-keyring-pam.sh"
if [[ -x $keyring_installer ]]; then
  info "Unlocking the login keyring at login"
  "$keyring_installer" --pam-service greetd ||
    warn "The keyring PAM setup failed; run it by hand: sudo environment/system/keyring/install-keyring-pam.sh"
else
  warn "Keyring installer not found: sudo environment/system/keyring/install-keyring-pam.sh"
fi

echo
if [[ -n $final_user ]]; then
  info "Installed mode: autologin for '$final_user'"
  info "  /etc/greetd/config.toml has [initial_session]; /usr/bin/mica-session starts at boot and the greeter is skipped."
  info "  After an explicit logout the greeter appears; greetd's initial_session runs only at boot."
else
  info "Installed mode: greeter (no autologin)"
  info "  /etc/greetd/config.toml has no [initial_session]; the Mica greeter starts at boot."
fi
info "Reboot to use it."

cat <<'EOF'

Fallback if the Mica login does not appear:
  1. Switch to a free TTY: Ctrl+Alt+F2 (try F3, F4, ... for a login prompt).
  2. Log in and disable greetd:
       sudo systemctl disable --now greetd.service
  3. Start one of the previous display managers, a plain console or a getty:
       # pick one:
       sudo systemctl enable --now plasmalogin.service   # Plasma Login Manager
       sudo systemctl enable --now sddm.service          # only if installed
       sudo systemctl start getty@tty1.service           # plain console

  If no TTY offers a login prompt, boot with systemd.unit=multi-user.target
  appended to the kernel command line.

  Logs: sudo journalctl -u greetd

Removal:
  sudo systemctl disable --now greetd.service
  sudo rm -f /usr/lib/mica/mica-greeter-session /usr/lib/mica/mica-greeter-run
  sudo rm -f /usr/share/mica/greeter-wallpaper.jpg
  sudo pacman -Rns greetd
  # The greeter user and /var/lib/greetd can stay; only greetd uses them.
  # Restore a previous configuration from /etc/greetd/config.toml.bak.* and
  # re-enable your previous display manager.
EOF

if [[ -n $backup ]]; then
  printf '\nPrevious configuration: %s\n' "$backup"
fi
