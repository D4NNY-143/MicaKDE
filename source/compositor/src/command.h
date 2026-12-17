// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_COMMAND_H
#define MICA_COMMAND_H

// Commands from the shell (and anyone in the session) to the compositor, one
// line each on $XDG_RUNTIME_DIR/mica-<WAYLAND_DISPLAY>.sock: "logout", "lock",
// "night-light toggle", "window <id> maximize"... Some lines are questions
// answered on the same connection: "modifiers", "workspaces", "accessibility",
// "window-rects", "brightness" and "state" (all the visible state, for the
// functional tests). "watch <topic>" keeps the connection open for changes.

#include <stdbool.h>

struct mica_buffer;
struct mica_server;

// Opens the socket (once the display has its name).
void mica_commands_listen(struct mica_server *server);
void mica_commands_stop(struct mica_server *server);

// "watch <topic>" keeps a connection open and sends it the topic's whole
// state as one line, now and after every change: the owner of the topic calls
// this when it changed. Topics: "brightness" (brightness.h), "capture"
// (capture_watch.h), "lock" (lock.h).
void mica_commands_notify(struct mica_server *server, const char *topic);

// Whether the compositor was started for the functional tests
// (MICA_TEST_COMMANDS=1 on the headless backend): test-only hooks apply.
bool mica_commands_test_mode(struct mica_server *server);



#endif
