#!/bin/bash
# Mica Desktop: builds the whole tree and installs it.
#
# Everything is built and installed: compositor, shell (Mica Desktop),
# Settings, Files, lock screen, the built-in greeter (mica-greeter), the file
# dialog provider (mica-portal), the polkit agent and the diagnostic report.
# Installation runs through the project's CMake install rules, so no file is
# forgotten — the session (mica.desktop), the portals and the services
# included.
#
# The tree is a fork of Vela Desktop and fully renamed to "Mica"
# (see CHANGES-name-and-fork.md).
set -e

ROOT="$(cd "$(dirname "$0")" && pwd)"
SOURCE="${SRC:-$ROOT/source}"
BUILD="${BUILD:-/tmp/mica-build}"
STAGE="${STAGE:-/tmp/mica-install}"

echo "== Configure =="
cmake -G Ninja -B "$BUILD" -S "$SOURCE" \
    -DCMAKE_INSTALL_PREFIX=/usr -DCMAKE_INSTALL_LIBEXECDIR=lib/mica \
    -DMICA_BUILD_COMPOSITOR=ON -DMICA_BUILD_TOOLS=OFF \
    -DMICA_BUILD_REPORT=ON -DMICA_BUILD_POLKIT=ON \
    -DMICA_BUILD_SHELL=ON -DCMAKE_BUILD_TYPE=Release

echo "== Build =="
ninja -C "$BUILD"

echo "== Stage installation (to $STAGE) =="
rm -rf "$STAGE"
DESTDIR="$STAGE" cmake --install "$BUILD" > /dev/null

echo "== Install =="
# The running programs first, atomically (otherwise "Text file busy"); the
# compositor restarts the shell by itself.
for B in mica-shell mica-settings mica-files mica-lock; do
    [ -f "$STAGE/usr/bin/$B" ] || { echo "   MISSING: $B" >&2; exit 1; }
    sudo install -m755 "$STAGE/usr/bin/$B" "/usr/bin/.$B.new"
    sudo mv -f "/usr/bin/.$B.new" "/usr/bin/$B"
    echo "   /usr/bin/$B"
done

# The greeter is part of the build (target mica-greeter) but is not running
# while build.sh runs, so it is installed with the files below.
[ -f "$STAGE/usr/bin/mica-greeter" ] || { echo "   MISSING: mica-greeter" >&2; exit 1; }
echo "   /usr/bin/mica-greeter"

# Everything else (programs in /usr/lib/mica, session, portals, services,
# desktop entries, systemd/udev rules, PAM): from the staging directory,
# without the running programs already replaced.
sudo rsync -a --chown=root:root \
    --exclude 'usr/bin/mica-shell' --exclude 'usr/bin/mica-settings' \
    --exclude 'usr/bin/mica-files' --exclude 'usr/bin/mica-lock' \
    "$STAGE"/ / \
    | sed 's/^/   /'

sudo update-desktop-database /usr/share/applications 2>/dev/null || true
sudo udevadm control --reload 2>/dev/null || true

echo "== Migrate user configuration =="
if [ -f "$HOME/.config/vela/vela.conf" ] && [ ! -f "$HOME/.config/mica/mica.conf" ]; then
    mkdir -p "$HOME/.config/mica"
    cp -a "$HOME/.config/vela/vela.conf" "$HOME/.config/mica/mica.conf"
    echo "   ~/.config/vela/vela.conf -> ~/.config/mica/mica.conf"
fi

echo "Done. Log out and back in once for the changes to take effect."
echo "For the login screen (greetd + built-in Mica greeter), run:"
echo "  sudo environment/system/greeter/install-greeter.sh"
