// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_CAPTURE_WATCH_H
#define MICA_CAPTURE_WATCH_H

// Who is capturing the screen or a window (docs/screen-sharing.md §3, §4):
// the clients other than the shell that keep an ext-image-copy-capture
// session open for 1 s, or ask for wlr-screencopy frames of one output again
// and again. "watch capture" on the command socket follows it, one JSON line
// with the whole state after every change; screenshots never show up.
// MICA_CAPTURE_UNREPORTED=1 in the compositor's environment reports nothing
// (recordings of Mica itself, §4.3).

struct mica_buffer;
struct mica_server;
struct wlr_ext_image_copy_capture_manager_v1;
struct wlr_screencopy_manager_v1;

struct mica_capture_watch *mica_capture_watch_create(struct mica_server *server,
    struct wlr_ext_image_copy_capture_manager_v1 *copy_capture, struct wlr_screencopy_manager_v1 *screencopy);
// After the clients are gone: wlroots wants no listener left on its globals.
void mica_capture_watch_destroy(struct mica_capture_watch *watch);

// Something a report names changed (a window's title or app id, an output):
// everything is looked at again now.
void mica_capture_watch_refresh(struct mica_capture_watch *watch);

// "test-shell <pid>": the functional tests start the real shell as a client
// of their own, not as the startup command; this process is the shell all
// the same. Only when every backend is headless.
void mica_capture_watch_test_shell(struct mica_capture_watch *watch, const char *pid);

// The topic's line: {"clients":[...]} (§4.1).
void mica_capture_json(struct mica_server *server, struct mica_buffer *json);

#endif
