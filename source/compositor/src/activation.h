// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_ACTIVATION_H
#define MICA_ACTIVATION_H

struct mica_server;
struct mica_view;

// App-initiated activation is separate from explicit taskbar/click/Alt+Tab
// focus. Wayland needs a token issued to the foreground surface; legacy X11
// requests cannot move a background app into the foreground.
void mica_activation_init(struct mica_server *server);
void mica_activation_finish(struct mica_server *server);
void mica_activation_request_x11(struct mica_view *view);

#endif
