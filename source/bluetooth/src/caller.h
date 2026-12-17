// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_BT_CALLER_H
#define MICA_BT_CALLER_H

// Who may call org.mica.Bluetooth (docs/bluetooth.md §7.3).
//
// Any unsandboxed process of the user may already pair, connect and remove
// devices through BlueZ with its own agent: those calls need only the same
// user, not sandboxed. What Mica adds is its agent's answers, reserved to
// Mica's own UI, recognised by executable. The check itself is shared with
// the other session daemons (common/caller).

#include "caller/caller.h"

#define MICA_BT_SAME_USER MICA_CALLER_SAME_USER
#define MICA_BT_UNSANDBOXED MICA_CALLER_UNSANDBOXED
#define MICA_BT_MICA_UI MICA_CALLER_MICA_UI

// 0, or a negative errno with `error` set to
// org.mica.Bluetooth.Error.NotAllowed.
static inline int mica_bt_check_caller(sd_bus_message *call, enum mica_caller_trust trust,
    const char *const *allowed, sd_bus_error *error)
{
    return mica_caller_check(call, trust, allowed, "org.mica.Bluetooth.Error.NotAllowed", error);
}

#endif
