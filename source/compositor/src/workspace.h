// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_WORKSPACE_H
#define MICA_WORKSPACE_H

// Virtual desktops, like Windows 11.
//
// Each window is on one desktop (or all: "Show this window on all desktops");
// only those on the current desktop are visible, the other trees are off. Both
// the wlr-foreign-toplevel handles and the ext-foreign-toplevel list have every
// desktop's windows: the shell knows where each is from the "workspaces"
// message (JSON) the compositor sends it on every change, and its taskbar
// filters them ("Show windows from", docs/taskbar.md §4).
//
// The switch: the windows being left go to layers.windows_out, which slides
// away fading; the new ones (layers.windows) come from the other side. At the
// end the outgoing ones go back to layers.windows, off, in their order.
//
// Desktops and their names are remembered in ~/.config/mica/desktop.conf.

#include "motion.h"

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

struct mica_buffer;
struct mica_server;
struct mica_view;

struct mica_workspaces {
    struct mica_server *server;
    char **names; // one per desktop; "": "Desktop N"
    int count;
    int capacity;
    int current;
    char **sticky_apps; // their windows are on all desktops
    int sticky_count;
    int sticky_capacity;
    uint64_t next_map_serial;
    // desktop.conf exists but could not be read whole: it is never rewritten
    // from what this session holds, which would drop the rest of it.
    bool unreadable;
    // The switch in progress: the outgoing windows (bottom to top) and its
    // direction.
    struct mica_view **outgoing;
    int outgoing_count;
    int outgoing_capacity;
    struct mica_tween tween; // linear: the slide applies the curve, the fade in doesn't
    int direction; // +1: moving right (the new desktop comes in from the right); 0: still
};

// Reads desktop.conf (there is always at least one desktop).
struct mica_workspaces *mica_workspaces_create(struct mica_server *server);
void mica_workspaces_destroy(struct mica_workspaces *workspaces);


// refocus_after: the keyboard goes to a window of the new desktop (not when
// it's already being given to a window there).
void mica_workspaces_switch(struct mica_server *server, int index, bool refocus_after);
int mica_workspaces_add(struct mica_server *server); // the new desktop's index
void mica_workspaces_remove(struct mica_server *server, int index);
void mica_workspaces_rename(struct mica_server *server, int index, const char *name);
void mica_workspaces_move(struct mica_server *server, int from, int to);
void mica_workspaces_move_view(struct mica_server *server, struct mica_view *view, int index);
void mica_workspaces_set_sticky(struct mica_server *server, struct mica_view *view, bool on);
void mica_workspaces_set_app_sticky(struct mica_server *server, const char *app_id, bool on);

// A new window: on the current desktop (or all, if its app is there).
void mica_workspaces_view_mapped(struct mica_server *server, struct mica_view *view);
void mica_workspaces_forget(struct mica_server *server, struct mica_view *view);
bool mica_view_on_current_workspace(const struct mica_view *view);

// The animated switch at `now_ms` (the frame's time); the outgoing windows go
// back to their layer at `wall_ms`. false once it's over.
bool mica_workspaces_tick(struct mica_server *server, double now_ms, double wall_ms);

// The state for the shell: {"current":0,"names":[...],"windows":{...},...}.
void mica_workspaces_json(struct mica_server *server, struct mica_buffer *out);
void mica_workspaces_announce(struct mica_server *server); // to the shell, on every change

#endif
