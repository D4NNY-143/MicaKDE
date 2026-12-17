// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_UPDATES_H
#define MICA_UPDATES_H

// mica-update-daemon (docs/updates.md §6): the compositor starts it as a
// supervised child, so it lives as long as the session and finds the
// compositor among its parents. Lives in mica_server.updates.
//
// MICA_UPDATE_DAEMON names another command, or "0" for none. Without it, the
// daemon starts only in the real (DRM) session: nested or headless, it
// must not check for updates in the user's name.

struct mica_server;

void mica_updates_start(struct mica_server *server);

#endif
