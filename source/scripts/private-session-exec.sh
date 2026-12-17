#!/bin/sh
# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# The Python supervisor validates the compositor and optional shell paths.
# Keep the Popen invocation fixed rather than accepting arbitrary CLI options.
set -eu
if [ -n "${MICA_PRIVATE_SHELL:-}" ]; then
    exec "$MICA_PRIVATE_COMPOSITOR" -s "$MICA_PRIVATE_SHELL"
else
    exec "$MICA_PRIVATE_COMPOSITOR"
fi
