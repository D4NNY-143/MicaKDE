// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_INTERACT_H
#define MICA_INTERACT_H

// The pointer on windows, like Windows 11: pointer focus and the implicit
// grab, moving and resizing (from Mica's bar, from the invisible borders
// around windows, with Super + drag, or when the app asks), the title bar
// buttons and double click; and keyboard "Move"/"Size" (arrows, by one unit
// with Ctrl; Enter confirms, Esc cancels; the mouse moves too).
//
// The grabbed window and the mode live in mica_server (grabbed, cursor_mode);
// the rest here.

#include <stdbool.h>
#include <stdint.h>
#include <wlr/util/box.h>

struct mica_server;
struct mica_view;
struct wlr_pointer_button_event;

struct mica_interaction {
    // The grabbed point, relative to the window origin (move) or to the moving
    // edge (resize).
    double grab_x;
    double grab_y;
    struct wlr_box grab_box; // the frame when resizing started
    uint32_t resize_edges;
    bool modifier_grab; // the press didn't reach the app: neither does the release
    // Mica's title bar under the mouse, and the last clicks on title and icon
    // (for double clicks).
    struct mica_view *hovered_decoration;
    // The cursor Mica set itself (the resize arrows, the default one); NULL
    // while an app has the pointer and chooses it.
    const char *cursor;
    // Where in the surface under it the pointer was last sent to be.
    double pointer_sx, pointer_sy;
    struct {
        struct mica_view *view;
        uint32_t time_msec;
    } last_title_click, last_icon_click;
    // The title pressed: the drag starts only if the mouse really moves.
    struct {
        struct mica_view *view;
        double x;
        double y;
    } pending_title_drag;
    // Keyboard "Move"/"Size".
    struct {
        struct mica_view *view;
        int mode; // enum mica_cursor_mode
        bool edge_chosen; // resizing: the first arrow key chooses the edge
        double tree_x; // as it was, for Esc
        double tree_y;
        struct wlr_box geometry;
    } keyboard;
};

struct mica_interaction *mica_interaction_create(void);
void mica_interaction_destroy(struct mica_interaction *interaction);

// The cursor moved (or what's under it changed).
void mica_interact_motion(struct mica_server *server, uint32_t time_msec);
// The scene changed under a pointer at rest: if what is under it is now
// something else, as if it had moved.
void mica_interact_rebase(struct mica_server *server);
void mica_interact_button(struct mica_server *server, struct wlr_pointer_button_event *event);
// Starts moving or resizing (`edges`: WLR_EDGE_*). Requests from apps count
// only from the window under the pointer (from_modifier: false).
void mica_interact_begin(struct mica_server *server, struct mica_view *view, int mode, uint32_t edges,
    bool from_modifier);

// Keyboard "Move"/"Size" (mode: enum mica_cursor_mode).
void mica_interact_begin_keyboard(struct mica_server *server, struct mica_view *view, int mode);
// While it runs, keys are its own (true) and presses move the window.
bool mica_interact_keyboard(struct mica_server *server, const uint32_t *syms, int count, uint32_t modifiers,
    bool pressed);
// Ends a keyboard Move/Size as Esc would (the window goes back): the polkit
// dialog takes the keyboard, and its keys must reach it.
void mica_interact_cancel_keyboard(struct mica_server *server);
// Discard any desktop interaction before handing input to a session locker.
void mica_interact_cancel_for_lock(struct mica_server *server);
// Refresh the lock-surface pointer focus without synthesizing mouse movement.
void mica_interact_retarget_lock_pointer(struct mica_server *server);

// The window goes away: forget it.
void mica_interact_forget(struct mica_server *server, struct mica_view *view);

#endif
