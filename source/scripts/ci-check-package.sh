#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later
# Run only after installing mica-git in a fresh Arch container.
set -euo pipefail
fail() { printf '::error::%s\n' "$*" >&2; exit 1; }
package="${MICA_PACKAGE_NAME:-mica-git}"
case "$package" in mica|mica-git) ;; *) echo "Invalid package identity" >&2; exit 1 ;; esac
pacman -Q "$package"
pacman -Qk "$package"
pacman -Q xorg-xwayland >/dev/null || fail "Missing Xwayland package"
[[ -x /usr/bin/Xwayland ]] || fail "Missing Xwayland binary"
for program in mica-compositor mica-shell mica-files mica-settings mica-lock mica-session mica-update mica-report; do
    command -v "$program" >/dev/null || fail "Missing executable: $program"
done
for path in \
    /usr/share/wayland-sessions/mica.desktop \
    /usr/share/applications/mica-report.desktop \
    /usr/lib/mica/report/mica_report/cli.py \
    /usr/share/xdg-desktop-portal/mica-portals.conf \
    /usr/share/libalpm/hooks/mica-qt-private-rebuild.hook \
    /usr/lib/systemd/user/mica-session.target \
    /usr/lib/udev/rules.d/70-mica-i2c.rules \
    /usr/lib/modules-load.d/mica-i2c.conf \
    /etc/xdg/xdg-desktop-portal-wlr/Mica \
    /etc/pam.d/mica-lock; do
    test -f "$path" || fail "Missing installed file: $path"
done
grep -Fq 'Exec=/usr/bin/mica-session' /usr/share/wayland-sessions/mica.desktop \
    || fail "Session entry does not launch /usr/bin/mica-session"
mica-report --help >/dev/null || fail "The reporting CLI cannot load its Python modules"
for helper in mica-bluetooth mica-brightness mica-polkit-agent mica-polkit-prompt mica-report-gui \
    mica-update-daemon mica-update-state; do
    test -x "/usr/lib/mica/$helper" || fail "Missing helper: /usr/lib/mica/$helper"
done
# Without sd-bus the helper builds, but can't change a laptop's backlight.
ldd /usr/lib/mica/mica-brightness | grep -Fq libsystemd.so \
    || fail "mica-brightness was built without sd-bus (libsystemd)"
# mica-bluetooth is built only with libsystemd (sd-bus, sd-event).
ldd /usr/lib/mica/mica-bluetooth | grep -Fq libsystemd.so \
    || fail "mica-bluetooth doesn't link libsystemd"
# So is mica-update-daemon (sd-json too); without it Settings > Updates
# says the update service isn't running.
ldd /usr/lib/mica/mica-update-daemon | grep -Fq libsystemd.so \
    || fail "mica-update-daemon doesn't link libsystemd"
for program in mica-compositor mica-shell mica-files mica-settings mica-lock \
    /usr/lib/mica/mica-bluetooth /usr/lib/mica/mica-brightness /usr/lib/mica/mica-polkit-agent /usr/lib/mica/mica-polkit-prompt \
    /usr/lib/mica/mica-report-gui /usr/lib/mica/mica-update-daemon; do
    path=$(command -v "$program")
    if ldd "$path" | grep -q 'not found'; then
        ldd "$path" >&2
        fail "$program has an unresolved runtime library"
    fi
done
# GTK supplies the default generic portals; wlr supplies screen capture.
# xdg-terminal-exec: the terminal Settings > Updates runs mica-update in.
for required in konsole breeze-icons xdg-desktop-portal xdg-desktop-portal-gtk xdg-desktop-portal-wlr xdg-utils \
    xdg-terminal-exec; do
    pacman -Q "$required" >/dev/null || fail "Missing desktop integration: $required"
done
for foreign_de in xdg-desktop-portal-kde plasma-workspace gnome-shell; do
    if pacman -Q "$foreign_de" >/dev/null 2>&1; then
        fail "Standalone install unexpectedly pulled in $foreign_de"
    fi
done
if pacman -Q base-devel >/dev/null 2>&1; then
    fail "base-devel should only be installed when a local build is requested"
fi
[[ -x /usr/lib/mica/mica-qt-rebuild-notice ]] || fail 'Missing Qt rebuild notification helper'
[[ -x /usr/lib/mica/mica-cpu-check ]] || fail 'Missing CPU compatibility preflight helper'
grep -Fxq 'Target = qt6-base' /usr/share/libalpm/hooks/mica-qt-private-rebuild.hook \
    || fail 'Qt upgrade hook must match qt6-base'
grep -Fxq 'Exec = /usr/lib/mica/mica-qt-rebuild-notice' /usr/share/libalpm/hooks/mica-qt-private-rebuild.hook \
    || fail 'Qt upgrade hook must run the installed notification helper'
for executable in git curl sudo flock setsid xdg-open xdg-email; do
    command -v "$executable" >/dev/null || fail "Missing mica-update prerequisite: $executable"
done
if ! grep -Fxq 'default=gtk;kde' /usr/share/xdg-desktop-portal/mica-portals.conf; then
    fail "Mica portal preferences must prefer GTK with an optional KDE fallback"
fi
for interface in ScreenCast Screenshot; do
    if ! grep -Fxq "org.freedesktop.impl.portal.${interface}=wlr" /usr/share/xdg-desktop-portal/mica-portals.conf; then
        fail "Mica portal preferences must keep ${interface} on wlr"
    fi
done
echo "Standalone package smoke check passed; graphical login was not tested."
