#!/usr/bin/env bash
# Sets up the system services Mica's Settings use:
# ClamAV (on-access protection), UFW, MangoHud/ProtonPlus, wl-clip-persist and
# the fixed desktop apps (Task Manager, VLC, Kate, Gwenview).
# AdGuard Home is checked but not installed automatically.
#
# Usage: sudo ./system/services/setup.sh
set -euo pipefail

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

info "Installing missing packages"
for pkg in clamav ufw ufw-extras mangohud protonplus wl-clip-persist lib32-mangohud \
           plasma-systemmonitor vlc kate gwenview; do
  if pacman -Q "$pkg" >/dev/null 2>&1; then
    continue
  fi
  if pacman -S --needed --noconfirm "$pkg"; then
    printf '  installed: %s\n' "$pkg"
  else
    warn "Package $pkg could not be installed (multilib enabled? in the repositories?)"
  fi
done

if command -v clamd >/dev/null 2>&1; then
  info "ClamAV: setting up on-access protection"
  install -d -m 700 /root/quarantine

  for line in \
    "OnAccessIncludePath /home" \
    "OnAccessExcludeUname root" \
    "OnAccessMaxFileSize 20M" \
    "OnAccessExtraScanning yes"; do
    if ! grep -qxF "$line" /etc/clamav/clamd.conf; then
      printf '%s\n' "$line" >> /etc/clamav/clamd.conf
      printf '  added: %s\n' "$line"
    fi
  done

  systemctl enable clamav-freshclam
  if systemctl start clamav-freshclam; then
    printf '  signatures updated\n'
  else
    warn "freshclam failed — try again later"
  fi
  systemctl enable clamav-daemon clamav-clamonacc
  systemctl restart clamav-daemon clamav-clamonacc
  if systemctl is-active --quiet clamav-clamonacc; then
    printf '  clamav-clamonacc: active\n'
  else
    warn "clamav-clamonacc is not running — check systemctl status clamav-clamonacc"
  fi
fi

if command -v ufw >/dev/null 2>&1; then
  info "UFW"
  if ufw status | grep -q '^Status: active'; then
    printf '  already active\n'
  else
    warn "UFW will be enabled (incoming DROP). Allow remote access first!"
    ufw --force enable
  fi
fi

if [[ -x /opt/AdGuardHome/AdGuardHome ]]; then
  info "AdGuard Home found"
  systemctl enable --now AdGuardHome
  printf '  Enter the credentials in Mica: Privacy & security → AdGuard Home\n'
else
  warn "AdGuard Home is missing (/opt/AdGuardHome). Instructions: system/services/adguard/README.md"
fi

info "Done"
