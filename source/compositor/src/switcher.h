// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_SWITCHER_H
#define MICA_SWITCHER_H

// Alt+Tab: the compositor decides the order (most recent first, current
// desktop only, like Windows) and the selection; the shell draws the panel
// with the previews ("switcher-show N id1 id2...", "switcher-select N",
// "switcher-hide"). The choice goes on while Alt is held; releasing it
// switches to the chosen window, Esc cancels.

#include <stdbool.h>

struct mica_server;
struct mica_view;

struct mica_switcher {
    bool active;
    struct mica_view **views; // most recently used first
    int count;
    int capacity;
    int selected;
};

struct mica_switcher *mica_switcher_create(void);
void mica_switcher_destroy(struct mica_switcher *switcher);

// One step forward (+1) or back; the first one opens the panel.
void mica_switcher_step(struct mica_server *server, int direction);
// Closes the panel; activate: switches to the chosen window.
void mica_switcher_finish(struct mica_server *server, bool activate);
bool mica_switcher_active(const struct mica_server *server);
// A click on a preview (from the shell).
void mica_switcher_pick(struct mica_server *server, int index);
// A window that goes away during Alt+Tab closes the switcher.
void mica_switcher_forget(struct mica_server *server, struct mica_view *view);

#endif
