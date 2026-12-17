// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_SUPERVISOR_H
#define MICA_SUPERVISOR_H

#include <stdbool.h>
#include <stddef.h>

// mica-compositor --supervise ...: holds the Wayland socket and restarts the
// compositor if it crashes. Returns the process exit code.
int mica_supervise(int argc, char **argv);

// mica-session-env (ties the session to systemd): next to the executable
// (build directory) or installed. false if there is none.
bool mica_session_hook_path(char *out, size_t size);

#endif
