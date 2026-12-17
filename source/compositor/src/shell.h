// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_SHELL_H
#define MICA_SHELL_H

// The Qt shell: the startup command (the shell) that the compositor launches
// and relaunches when it fails, and the messages it sends it.

struct mica_server;

#include <stdbool.h>

// Launches `command` and relaunches it when it fails (not when it exits
// cleanly, nor when it keeps failing right after starting). The shell lives
// in mica_server.shell (a mica_child, process.h).
void mica_shell_start(struct mica_server *server, const char *command);
// We are shutting down: the shell going away must not be relaunched.
void mica_shell_stop(struct mica_server *server);

// One line of text on the shell's Unix socket
// ($XDG_RUNTIME_DIR/mica-shell-<WAYLAND_DISPLAY>.sock), such as "toggle-start"
// or "accessibility {...}". Never blocks: without a shell the message is
// simply lost. Returns true only when the message reached the socket.
bool mica_shell_send(struct mica_server *server, const char *line);

#endif
