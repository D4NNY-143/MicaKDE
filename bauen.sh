#!/bin/bash
# Mica Desktop: baut den ganzen Baum und spielt ihn ein.
#
# Gebaut und installiert wird alles: Compositor, Shell (Mica-Desktop),
# Einstellungen, Dateien, Sperrbildschirm, der Datei-Dialog-Anbieter
# (mica-portal), der Polkit-Agent und der Diagnosebericht. Das Einspielen
# läuft über die Installationsregeln des Projekts (CMake), damit keine Datei
# vergessen wird — die Sitzung (mica.desktop), die Portale und die Dienste
# inklusive.
#
# Der Baum ist ein Fork von Vela-Desktop und komplett auf „Mica“ umbenannt
# (siehe AENDERUNGEN-Name-und-Fork.md).
set -e

ORDNER="$(cd "$(dirname "$0")" && pwd)"
QUELLE="${SRC:-$ORDNER/quellcode}"
BAU="${BUILD:-/tmp/mica-build}"
STUFE="${STAGE:-/tmp/mica-install}"

echo "== Konfigurieren =="
cmake -G Ninja -B "$BAU" -S "$QUELLE" \
    -DCMAKE_INSTALL_PREFIX=/usr -DCMAKE_INSTALL_LIBEXECDIR=lib/mica \
    -DMICA_BUILD_COMPOSITOR=ON -DMICA_BUILD_TOOLS=OFF \
    -DMICA_BUILD_REPORT=ON -DMICA_BUILD_POLKIT=ON \
    -DMICA_BUILD_SHELL=ON -DCMAKE_BUILD_TYPE=Release

echo "== Bauen =="
ninja -C "$BAU"

echo "== Installation vorbereiten (nach $STUFE) =="
rm -rf "$STUFE"
DESTDIR="$STUFE" cmake --install "$BAU" > /dev/null

echo "== Einspielen =="
# Die laufenden Programme zuerst, atomar (sonst „Text file busy“); die Shell
# startet der Compositor von selbst neu.
for B in mica-shell mica-settings mica-files mica-lock; do
    [ -f "$STUFE/usr/bin/$B" ] || { echo "   FEHLT: $B" >&2; exit 1; }
    sudo install -m755 "$STUFE/usr/bin/$B" "/usr/bin/.$B.neu"
    sudo mv -f "/usr/bin/.$B.neu" "/usr/bin/$B"
    echo "   /usr/bin/$B"
done

# Alles Übrige (Programme in /usr/lib/mica, Sitzung, Portale, Dienste,
# Desktop-Einträge, systemd-/udev-Regeln, PAM): aus dem Stufenverzeichnis,
# ohne die schon ersetzten laufenden Programme.
sudo rsync -a --chown=root:root \
    --exclude 'usr/bin/mica-shell' --exclude 'usr/bin/mica-settings' \
    --exclude 'usr/bin/mica-files' --exclude 'usr/bin/mica-lock' \
    "$STUFE"/ / \
    | sed 's/^/   /'

sudo update-desktop-database /usr/share/applications 2>/dev/null || true
sudo udevadm control --reload 2>/dev/null || true

echo "== Anmeldung auf Mica umstellen =="
if [ -f /etc/plasmalogin.conf ] && grep -q 'vela\.desktop' /etc/plasmalogin.conf; then
    sudo cp -n /etc/plasmalogin.conf /etc/plasmalogin.conf.bak-vor-mica
    sudo sed -i 's/vela\.desktop/mica.desktop/g' /etc/plasmalogin.conf
    echo "   /etc/plasmalogin.conf auf mica.desktop gesetzt"
fi
# Alte Sitzungsdatei stilllegen, damit der Greeter nur Mica anbietet.
if [ -f /usr/share/wayland-sessions/vela.desktop ]; then
    sudo mv -f /usr/share/wayland-sessions/vela.desktop \
        /usr/share/wayland-sessions/vela.desktop.disabled
    echo "   vela.desktop stillgelegt"
fi

echo "== Benutzerkonfiguration umziehen =="
if [ -f "$HOME/.config/vela/vela.conf" ] && [ ! -f "$HOME/.config/mica/mica.conf" ]; then
    mkdir -p "$HOME/.config/mica"
    cp -a "$HOME/.config/vela/vela.conf" "$HOME/.config/mica/mica.conf"
    echo "   ~/.config/vela/vela.conf -> ~/.config/mica/mica.conf"
fi

echo "Fertig. Zum Aktivwerden einmal ab- und wieder anmelden."
