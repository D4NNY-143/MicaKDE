// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_SNAP_H
#define MICA_SNAP_H

// Window snapping, like Windows 11. A snapped window covers a rectangle of the
// usable area in twelfths: halves and quarters by dragging against edges and
// corners (the top maximizes it) and with Win+arrows; halves, thirds and
// quarters from the snap layouts the shell shows under the Maximize button
// (Win+Z).

#include <stdbool.h>
#include <stdint.h>

#include "motion.h"

struct mica_area;
struct mica_output;
struct mica_view;

// A rectangle of the usable area in twelfths; all zero: not snapped.
struct mica_snap {
    int x0;
    int y0;
    int x1;
    int y1;
};

static const struct mica_snap mica_snap_none = { 0, 0, 0, 0 };
static const struct mica_snap mica_snap_left = { 0, 0, 6, 12 };
static const struct mica_snap mica_snap_right = { 6, 0, 12, 12 };
static const struct mica_snap mica_snap_top_left = { 0, 0, 6, 6 };
static const struct mica_snap mica_snap_top_right = { 6, 0, 12, 6 };
static const struct mica_snap mica_snap_bottom_left = { 0, 6, 6, 12 };
static const struct mica_snap mica_snap_bottom_right = { 6, 6, 12, 12 };

static inline bool mica_snap_equal(struct mica_snap a, struct mica_snap b)
{
    return a.x0 == b.x0 && a.y0 == b.y0 && a.x1 == b.x1 && a.y1 == b.y1;
}

static inline bool mica_snap_is_none(struct mica_snap s)
{
    return mica_snap_equal(s, mica_snap_none);
}

static inline bool mica_snap_valid(struct mica_snap s)
{
    return s.x0 >= 0 && s.y0 >= 0 && s.x1 <= 12 && s.y1 <= 12 && s.x1 > s.x0 && s.y1 > s.y0;
}

// A snap's area on the output. The edges are taken in physical pixels:
// neighboring zones touch with no gaps or overlaps at any scale.
struct mica_area mica_snap_area(const struct mica_output *output, struct mica_snap snap);

// Snaps (or unsnaps, with mica_snap_none) the window; `output`: the output, if
// not the one it's on. animate: false when it leaves its snap because it's
// being dragged (it already follows the cursor).
void mica_view_set_snap(struct mica_view *view, struct mica_snap side, struct mica_output *output, bool animate);
// Realigns it to its snap on `output`.
void mica_view_apply_snap(struct mica_view *view, struct mica_output *output);
// Moved elsewhere: it's no longer with its group (a group of one window is no
// longer a group).
void mica_view_leave_snap_group(struct mica_view *view);

// ------------------------------------------------ dragging and the shell --
// While a window is dragged against an edge, a preview shows where it will end
// up; after a snap, the shell's Snap Assist offers the other windows for the
// spaces left free; windows arranged together form a group the taskbar brings
// forward together. Snap layouts open with Win+Z or with the mouse resting on
// the Maximize button.

struct mica_rect_node;
struct mica_server;
struct wl_event_source;

enum mica_snap_zone {
    MICA_SNAP_ZONE_NONE,
    MICA_SNAP_ZONE_TILE, // with `tile`
    MICA_SNAP_ZONE_MAXIMIZE,
};

struct mica_snapping {
    // The preview while dragging: where the window will snap if released now.
    enum mica_snap_zone zone;
    struct mica_snap tile;
    struct mica_output *output;
    // Below the dragged window, or NULL: a rectangle in a tree with rounded
    // corners (radius 8, as Mica's other floating things), no shadow.
    struct mica_tree *preview;
    struct mica_rect_node *rect;
    double target_x, target_y, target_width, target_height; // the target area
    struct mica_tween tween;
    // Snap layouts with the mouse resting on Maximize.
    struct mica_view *layouts_hover;
    struct wl_event_source *layouts_timer;
    uint32_t next_group;
};

struct mica_snapping *mica_snapping_create(void);
void mica_snapping_destroy(struct mica_snapping *snapping);

// Win+arrows, like Windows 11.
void mica_snap_keyboard(struct mica_server *server, struct mica_view *view, uint32_t sym);
// While dragging: the preview according to where the cursor is.
void mica_snap_update_zone(struct mica_server *server);
// The preview lighting up at `now_ms` (true while it animates). Nothing to
// retire: it ends with the drag.
bool mica_snap_tick_preview(struct mica_server *server, double now_ms);
// End of the drag; apply: the window snaps where it points.
void mica_snap_end_zone(struct mica_server *server, bool apply);
// After a snap: Snap Assist offers the other windows in the free spaces.
void mica_snap_offer_assist(struct mica_server *server, struct mica_view *view);
// Snap Assist put `view` next to `origin`: same group.
void mica_snap_join_group(struct mica_server *server, struct mica_view *view, struct mica_view *origin);
// The click on the group in the taskbar: all forward, `view` focused.
void mica_snap_activate_group(struct mica_server *server, struct mica_view *view);
// The window's snap layouts (keyboard: Win+Z).
void mica_snap_show_layouts(struct mica_server *server, struct mica_view *view, bool keyboard);
// The mouse on `view`'s Maximize (NULL: elsewhere).
void mica_snap_hover_maximize(struct mica_server *server, struct mica_view *view);
void mica_snap_forget(struct mica_server *server, struct mica_view *view);

#endif
