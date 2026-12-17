#!/usr/bin/env bash
# Richtet die Systemdienste ein, die die Mica-Einstellungen verwenden:
# ClamAV (Echtzeitschutz), UFW, MangoHud/ProtonPlus, wl-clip-persist.
# AdGuard Home wird geprüft, aber nicht automatisch installiert.
#
# Aufruf: sudo ./system/dienste/setup.sh
set -euo pipefail

info() { printf '\033[1;34m==>\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m!!\033[0m %s\n' "$*"; }

if [[ ${EUID:-$(id -u)} -ne 0 ]]; then
  warn "Bitte mit sudo starten: sudo $0"
  exit 1
fi

if ! command -v pacman >/dev/null 2>&1; then
  warn "pacman nicht gefunden – dieses Skript ist für Arch/CachyOS gedacht."
  exit 1
fi

info "Installiere fehlende Pakete"
for pkg in clamav ufw ufw-extras mangohud protonplus wl-clip-persist lib32-mangohud; do
  if pacman -Q "$pkg" >/dev/null 2>&1; then
    continue
  fi
  if pacman -S --needed --noconfirm "$pkg"; then
    printf '  installiert: %s\n' "$pkg"
  else
    warn "Paket $pkg konnte nicht installiert werden (multilib aktiv? in den Repos?)"
  fi
done

if command -v clamd >/dev/null 2>&1; then
  info "ClamAV: Echtzeitschutz einrichten"
  install -d -m 700 /root/quarantine

  for line in \
    "OnAccessIncludePath /home" \
    "OnAccessExcludeUname root" \
    "OnAccessMaxFileSize 20M" \
    "OnAccessExtraScanning yes"; do
    if ! grep -qxF "$line" /etc/clamav/clamd.conf; then
      printf '%s\n' "$line" >> /etc/clamav/clamd.conf
      printf '  ergänzt: %s\n' "$line"
    fi
  done

  systemctl enable clamav-freshclam
  if systemctl start clamav-freshclam; then
    printf '  Signaturen aktualisiert\n'
  else
    warn "freshclam fehlgeschlagen – später erneut versuchen"
  fi
  systemctl enable clamav-daemon clamav-clamonacc
  systemctl restart clamav-daemon clamav-clamonacc
  if systemctl is-active --quiet clamav-clamonacc; then
    printf '  clamav-clamonacc: aktiv\n'
  else
    warn "clamav-clamonacc läuft nicht – systemctl status clamav-clamonacc prüfen"
  fi
fi

if command -v ufw >/dev/null 2>&1; then
  info "UFW"
  if ufw status | grep -q '^Status: active'; then
    printf '  bereits aktiv\n'
  else
    warn "UFW wird aktiviert (eingehend DROP). Remote-Zugänge vorher freigeben!"
    ufw --force enable
  fi
fi

if [[ -x /opt/AdGuardHome/AdGuardHome ]]; then
  info "AdGuard Home gefunden"
  systemctl enable --now AdGuardHome
  printf '  Zugangsdaten in Mica eintragen: Datenschutz und Sicherheit → AdGuard Home\n'
else
  warn "AdGuard Home fehlt (/opt/AdGuardHome). Anleitung: system/dienste/adguard/README.md"
fi

info "Fertig"
