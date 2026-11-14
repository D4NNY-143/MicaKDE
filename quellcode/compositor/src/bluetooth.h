// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_BLUETOOTH_H
#define MICA_BLUETOOTH_H

#include <stdbool.h>

// mica-bluetooth (docs/bluetooth.md §6.1): the compositor starts it as a
// supervised child, so it is in the compositor's logind session. Lives in
// mica_server.bluetooth.
//
// MICA_BLUETOOTH names another command, or "0" for none. Without it, the
// daemon starts only in the real (DRM) session: nested or headless, it must
// not register an agent for the user's real Bluetooth.

struct mica_server;

void mica_bluetooth_start(struct mica_server *server);
// Keep logind's LockedHint synchronized before Bluetooth pairing may continue.
void mica_bluetooth_report_lock(struct mica_server *server, bool locked);
void mica_bluetooth_finish(void);

#endif
