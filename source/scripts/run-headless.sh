#!/bin/sh
# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# Starts Mica without a window (the wlroots "headless" backend): nothing
# appears on screen, but apps open and everything can be watched and driven
# with the tools in tools/ (mica-screen-dump, mica-windows, mica-input). For automated
# tests, even while you use the computer.
#
# Usage: scripts/run-headless.sh [build-directory] The log says which
# WAYLAND_DISPLAY it runs on; close with Ctrl+C or SIGTERM.

set -eu

BUILD_DIR="${1:-build}"
COMPOSITOR="$BUILD_DIR/compositor/mica-compositor"
SHELL_BIN="$BUILD_DIR/shell/mica-shell"

if [ ! -x "$COMPOSITOR" ]; then
    echo "$COMPOSITOR not found: build first (see README)." >&2
    exit 1
fi

export WLR_BACKENDS=headless
export WLR_LIBINPUT_NO_DEVICES=1
export MICA_OUTPUT_SIZE="${MICA_OUTPUT_SIZE:-1920x1080}"
# Virtual mouse and keyboard for mica-input.
export MICA_DEBUG_INPUT=1
# Apps started from here must not try to reconnect elsewhere.
unset QT_WAYLAND_RECONNECT WAYLAND_DISPLAY WAYLAND_SOCKET DISPLAY

. "$(dirname "$0")/private-session.sh"

if [ -x "$SHELL_BIN" ]; then
    SHELL_PATH="$(cd "$(dirname "$SHELL_BIN")" && pwd)/$(basename "$SHELL_BIN")"
    mica_run_private_session "$COMPOSITOR" -s "$SHELL_PATH"
else
    mica_run_private_session "$COMPOSITOR"
fi
