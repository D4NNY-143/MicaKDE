// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "snap.h"

#include "alloc/alloc.h"
#include "buffer.h"
#include "decoration.h"
#include "focus.h"
#include "output.h"
#include "scene/scene.h"
#include "shell.h"
#include "server.h"
#include "view.h"
#include "workspace.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <wlr/types/wlr_cursor.h>
#include <wlr/types/wlr_ext_foreign_toplevel_list_v1.h>
#include <wlr/types/wlr_foreign_toplevel_management_v1.h>
#include <wlr/types/wlr_output.h>
#include <wlr/types/wlr_seat.h>
#include <xkbcommon/xkbcommon.h>
#include <wlr/util/edges.h>
#include <wlr/util/log.h>

struct mica_area mica_snap_area(const struct mica_output *output, struct mica_snap snap)
{
    const struct wlr_box area = mica_output_physical_usable(output);
    int x0 = area.x + (int)lround(area.width * snap.x0 / 12.0);
    int y0 = area.y + (int)lround(area.height * snap.y0 / 12.0);
    int x1 = area.x + (int)lround(area.width * snap.x1 / 12.0);
    int y1 = area.y + (int)lround(area.height * snap.y1 / 12.0);
    return mica_output_from_physical(output, (struct wlr_box) { x0, y0, x1 - x0, y1 - y0 });
}

// "Tiled" tells the app to drop shadows and rounded corners on the sides
// touching the output edges.
static uint32_t tiled_edges(struct mica_snap snap)
{
    uint32_t edges = WLR_EDGE_NONE;
    edges |= snap.x0 == 0 ? WLR_EDGE_LEFT : 0;
    edges |= snap.x1 == 12 ? WLR_EDGE_RIGHT : 0;
    edges |= snap.y0 == 0 ? WLR_EDGE_TOP : 0;
    edges |= snap.y1 == 12 ? WLR_EDGE_BOTTOM : 0;
    return edges;
}

void mica_view_apply_snap(struct mica_view *view, struct mica_output *output)
{
    if (!output || mica_snap_is_none(view->snap)) {
        return;
    }
    struct mica_area area = mica_snap_area(output, view->snap);
    mica_view_send_tiled(view, tiled_edges(view->snap));
    struct mica_placement place = mica_output_place(output, area);
    mica_view_configure_size(view, place.width, place.height);
    struct wlr_box geometry = mica_view_geometry(view);
    mica_node_set_position(&view->tree->node, place.x - geometry.x, place.y - geometry.y);
}

void mica_view_set_snap(struct mica_view *view, struct mica_snap side, struct mica_output *output, bool animate)
{
    if (!view->mapped || view->fullscreen || !mica_view_configurable(view)) {
        return;
    }
    mica_view_finish_open_animation(view);
    if (!mica_snap_equal(side, view->snap)) {
        mica_view_leave_snap_group(view); // moved elsewhere: it's no longer with its group
    }
    if (mica_snap_is_none(side)) {
        if (mica_snap_is_none(view->snap)) {
            return;
        }
        struct wlr_box back = mica_view_restore_box(view);
        if (animate && back.width > 0) {
            mica_view_morph(view, back, true);
        }
        view->snap = mica_snap_none;
        mica_view_send_tiled(view, WLR_EDGE_NONE);
        mica_view_configure_size(view, back.width, back.height);
        if (back.width > 0) {
            struct wlr_box geometry = mica_view_geometry(view);
            mica_node_set_position(&view->tree->node, back.x - geometry.x, back.y - geometry.y);
        }
        return;
    }
    if (!mica_snap_valid(side)) {
        return;
    }
    struct mica_output *target = output ? output : mica_view_output(view);
    if (animate && target && !mica_snap_equal(side, view->snap)) {
        struct mica_placement place = mica_output_place(target, mica_snap_area(target, side));
        mica_view_morph(
            view, (struct wlr_box) { (int)lround(place.x), (int)lround(place.y), place.width, place.height }, false);
    }
    // The size to restore is the "free" one, not that of another snap or of
    // the maximized window.
    if (mica_snap_is_none(view->snap) && !view->maximized) {
        view->restore = mica_view_frame_box(view);
    }
    if (view->maximized) {
        view->maximized = false;
        mica_view_send_maximized(view, false);
        if (view->handle) {
            wlr_foreign_toplevel_handle_v1_set_maximized(view->handle, false);
        }
    }
    view->snap = side;
    mica_view_apply_snap(view, target);
}

void mica_view_leave_snap_group(struct mica_view *view)
{
    uint32_t group = view->snap_group;
    view->snap_group = 0;
    if (group == 0) {
        return;
    }
    // A group of one window is no longer a group.
    int rest = 0;
    struct mica_view *other;
    wl_list_for_each (other, &view->server->views, link) {
        rest += other->snap_group == group;
    }
    if (rest < 2) {
        wl_list_for_each (other, &view->server->views, link) {
            if (other->snap_group == group) {
                other->snap_group = 0;
            }
        }
    }
    mica_workspaces_announce(view->server);
}

// ------------------------------------------------------------ Win+arrows --

static bool is_half_column(struct mica_snap s)
{
    return mica_snap_equal(s, mica_snap_left) || mica_snap_equal(s, mica_snap_right);
}

static bool is_quarter(struct mica_snap s)
{
    return mica_snap_equal(s, mica_snap_top_left) || mica_snap_equal(s, mica_snap_top_right)
        || mica_snap_equal(s, mica_snap_bottom_left) || mica_snap_equal(s, mica_snap_bottom_right);
}

// Like Windows 11: Win+←/→ to the half (toward the opposite side it unsnaps);
// from a half, Win+↑/↓ to the top or bottom quarter; from the top quarter
// Win+↑ maximizes, from the bottom one Win+↓ minimizes.
void mica_snap_keyboard(struct mica_server *server, struct mica_view *view, uint32_t sym)
{
    struct mica_snap s = view->snap;
    bool left_column = s.x0 == 0 && s.x1 == 6;
    bool right_column = s.x0 == 6 && s.x1 == 12;
    if (sym == XKB_KEY_Left || sym == XKB_KEY_Right) {
        bool to_left = sym == XKB_KEY_Left;
        if ((to_left && right_column) || (!to_left && left_column)) {
            mica_view_set_snap(view, mica_snap_none, NULL, true);
        } else if (!left_column && !right_column) {
            mica_view_set_snap(view, to_left ? mica_snap_left : mica_snap_right, NULL, true);
            mica_snap_offer_assist(server, view);
        }
        return; // it's already on that side
    }
    if (sym == XKB_KEY_Up) {
        if (is_half_column(s)) {
            mica_view_set_snap(view, (struct mica_snap) { s.x0, 0, s.x1, 6 }, NULL, true);
            mica_snap_offer_assist(server, view);
        } else if (is_quarter(s) && s.y0 == 6) {
            mica_view_set_snap(view, (struct mica_snap) { s.x0, 0, s.x1, 12 }, NULL, true);
        } else {
            mica_view_set_maximized(view, true, true);
        }
        return;
    }
    // Down: first restore, then minimize.
    if (view->maximized) {
        mica_view_set_maximized(view, false, true);
    } else if (is_half_column(s)) {
        mica_view_set_snap(view, (struct mica_snap) { s.x0, 6, s.x1, 12 }, NULL, true);
        mica_snap_offer_assist(server, view);
    } else if (is_quarter(s) && s.y0 == 0) {
        mica_view_set_snap(view, (struct mica_snap) { s.x0, 0, s.x1, 12 }, NULL, true);
    } else if (!mica_snap_is_none(s) && !(is_quarter(s) && s.y0 == 6)) {
        mica_view_set_snap(view, mica_snap_none, NULL, true);
    } else {
        mica_view_set_minimized(view, true);
    }
}

// ----------------------------------------------------------------- preview --

// How close to the edge the cursor must get. In the real session the cursor
// stops at the edge; inside KDE it can leave Mica's window before touching it,
// which is why this isn't zero.
#define EDGE_THRESHOLD 6
// Along an edge, this close to a corner it snaps to the quarter.
#define CORNER_SIZE 96
// The mouse resting on the Maximize button: how long before the layouts open.
#define LAYOUTS_DELAY_MS 450
// The shell's accent (Theme.accent, sent with `theme`), translucent.
#define PREVIEW_ALPHA 0.28f
#define PREVIEW_RADIUS 8.0

struct mica_snapping *mica_snapping_create(void)
{
    struct mica_snapping *snapping = MICA_NEW(struct mica_snapping);
    snapping->tween = (struct mica_tween) { -1.0, 1.0, NULL };
    snapping->next_group = 1;
    return snapping;
}

void mica_snapping_destroy(struct mica_snapping *snapping)
{
    if (!snapping) {
        return;
    }
    if (snapping->preview) {
        mica_node_destroy(&snapping->rect->node);
        mica_node_destroy(&snapping->preview->node);
    }
    if (snapping->layouts_timer) {
        wl_event_source_remove(snapping->layouts_timer);
    }
    free(snapping);
}

// Grows from the center of the area and lights up.
static void apply_preview(const struct mica_server *server, struct mica_snapping *snapping, double p)
{
    double scale = mica_motion_effects() ? 0.9 + 0.1 * p : 1.0;
    double width = snapping->target_width * scale;
    double height = snapping->target_height * scale;
    mica_rect_node_set_size(snapping->rect, width, height);
    mica_node_set_position(&snapping->preview->node, snapping->target_x + (snapping->target_width - width) / 2,
        snapping->target_y + (snapping->target_height - height) / 2);
    const struct mica_shape shape = { .enabled = true, .width = width, .height = height, .radius = PREVIEW_RADIUS };
    mica_tree_set_shape(snapping->preview, &shape);
    float alpha = PREVIEW_ALPHA * (float)p;
    const struct wlr_render_color color = {
        server->accent.r * alpha,
        server->accent.g * alpha,
        server->accent.b * alpha,
        alpha,
    };
    mica_rect_node_set_color(snapping->rect, &color);
    if (mica_motion_logger) {
        wlr_log(WLR_INFO, "animation: snap-preview #%u geometry %.3f %.3f %.4f %.4f opacity %.3f",
            snapping->tween.serial, snapping->target_x + snapping->target_width / 2.0,
            snapping->target_y + snapping->target_height / 2.0, scale, scale, alpha / PREVIEW_ALPHA);
    }
}

bool mica_snap_tick_preview(struct mica_server *server, double now_ms)
{
    struct mica_snapping *snapping = server->snapping;
    if (!snapping->rect) {
        return false;
    }
    apply_preview(server, snapping, mica_tween_progress(&snapping->tween, now_ms));
    return !mica_tween_finished(&snapping->tween, now_ms);
}

static void remove_preview(struct mica_snapping *snapping)
{
    if (snapping->preview) {
        mica_node_destroy(&snapping->rect->node);
        mica_node_destroy(&snapping->preview->node);
        snapping->rect = NULL;
        snapping->preview = NULL;
    }
}

void mica_snap_update_zone(struct mica_server *server)
{
    struct mica_snapping *snapping = server->snapping;
    struct wlr_cursor *cursor = server->cursor;
    struct mica_view *grabbed = server->grabbed;
    struct mica_output *output = mica_output_at(server, cursor->x, cursor->y);
    enum mica_snap_zone zone = MICA_SNAP_ZONE_NONE;
    struct mica_snap tile = mica_snap_none;
    if (output && grabbed && !grabbed->fullscreen) {
        struct wlr_box box = mica_output_box(output);
        bool left = cursor->x <= box.x + EDGE_THRESHOLD;
        bool right = cursor->x >= box.x + box.width - 1 - EDGE_THRESHOLD;
        bool top = cursor->y <= box.y + EDGE_THRESHOLD;
        bool bottom = cursor->y >= box.y + box.height - 1 - EDGE_THRESHOLD;
        bool near_top = cursor->y <= box.y + CORNER_SIZE;
        bool near_bottom = cursor->y >= box.y + box.height - CORNER_SIZE;
        bool near_left = cursor->x <= box.x + CORNER_SIZE;
        bool near_right = cursor->x >= box.x + box.width - CORNER_SIZE;
        // Quarters in the corners, halves on the sides, the top maximizes.
        zone = MICA_SNAP_ZONE_TILE;
        if ((left && near_top) || (top && near_left)) {
            tile = mica_snap_top_left;
        } else if ((right && near_top) || (top && near_right)) {
            tile = mica_snap_top_right;
        } else if ((left && near_bottom) || (bottom && near_left)) {
            tile = mica_snap_bottom_left;
        } else if ((right && near_bottom) || (bottom && near_right)) {
            tile = mica_snap_bottom_right;
        } else if (left || right) {
            tile = left ? mica_snap_left : mica_snap_right;
        } else {
            zone = top ? MICA_SNAP_ZONE_MAXIMIZE : MICA_SNAP_ZONE_NONE;
        }
    }
    if (zone == snapping->zone && mica_snap_equal(tile, snapping->tile) && output == snapping->output) {
        return;
    }
    snapping->zone = zone;
    snapping->tile = tile;
    snapping->output = output;
    if (zone == MICA_SNAP_ZONE_NONE) {
        remove_preview(snapping);
        return;
    }
    struct mica_area target
        = zone == MICA_SNAP_ZONE_MAXIMIZE ? mica_output_usable_area(output) : mica_snap_area(output, tile);
    snapping->target_x = target.x;
    snapping->target_y = target.y;
    snapping->target_width = target.width;
    snapping->target_height = target.height;
    if (!snapping->preview) {
        const struct wlr_render_color none = { 0 };
        snapping->preview = mica_tree_create(grabbed->tree->node.parent);
        snapping->rect = mica_rect_node_create(snapping->preview, 0, 0, &none);
    }
    // Below the dragged window, like Windows.
    mica_node_place_below(&snapping->preview->node, &grabbed->tree->node);
    mica_tween_start(&snapping->tween, "snap-preview", mica_motion_ms(MICA_SNAP_PREVIEW_MS), &mica_decelerate);
    apply_preview(server, snapping, 0.0);
    mica_server_schedule_frames(server);
}

void mica_snap_end_zone(struct mica_server *server, bool apply)
{
    struct mica_snapping *snapping = server->snapping;
    enum mica_snap_zone zone = snapping->zone;
    struct mica_snap tile = snapping->tile;
    struct mica_output *output = snapping->output;
    remove_preview(snapping);
    snapping->zone = MICA_SNAP_ZONE_NONE;
    snapping->tile = mica_snap_none;
    snapping->output = NULL;
    struct mica_view *grabbed = server->grabbed;
    if (!apply || !grabbed || zone == MICA_SNAP_ZONE_NONE) {
        return;
    }
    if (zone == MICA_SNAP_ZONE_MAXIMIZE) {
        mica_view_set_maximized(grabbed, true, true);
    } else {
        mica_view_set_snap(grabbed, tile, output, true);
        mica_snap_offer_assist(server, grabbed);
    }
}

// ------------------------------------------------------- shell: assist --

static const char *view_id(const struct mica_view *view)
{
    return view->ext_handle ? view->ext_handle->identifier : NULL;
}

void mica_snap_offer_assist(struct mica_server *server, struct mica_view *view)
{
    struct mica_output *output = view ? mica_view_output(view) : NULL;
    if (!output || mica_snap_is_none(view->snap) || !view_id(view)) {
        return;
    }
    // {"window":id,"output":name,"tile":[x0,y0,x1,y1],"occupied":[[...]],"candidates":[id...]}
    struct mica_buffer occupied = { 0 };
    struct mica_buffer candidates = { 0 };
    struct mica_view *other;
    wl_list_for_each (other, &server->views, link) {
        if (other == view || !other->mapped || other->minimized || !mica_view_on_current_workspace(other)
            || !view_id(other)) {
            continue;
        }
        if (!mica_snap_is_none(other->snap) && mica_view_output(other) == output) {
            mica_buffer_appendf(&occupied, "%s[%d,%d,%d,%d]", occupied.length ? "," : "", other->snap.x0,
                other->snap.y0, other->snap.x1, other->snap.y1);
        } else if (mica_snap_is_none(other->snap) && !other->fullscreen && mica_view_configurable(other)) {
            mica_buffer_appendf(&candidates, "%s\"%s\"", candidates.length ? "," : "", view_id(other));
        }
    }
    if (candidates.length) { // otherwise no window to offer
        struct mica_buffer line = { 0 };
        struct mica_snap s = view->snap;
        mica_buffer_appendf(&line,
            "snap-assist {\"window\":\"%s\",\"output\":\"%s\",\"tile\":[%d,%d,%d,%d],\"occupied\":[%s],"
            "\"candidates\":[%s]}",
            view_id(view), output->wlr->name, s.x0, s.y0, s.x1, s.y1, mica_buffer_text(&occupied),
            mica_buffer_text(&candidates));
        mica_shell_send(server, mica_buffer_text(&line));
        mica_buffer_finish(&line);
    }
    mica_buffer_finish(&occupied);
    mica_buffer_finish(&candidates);
}

void mica_snap_join_group(struct mica_server *server, struct mica_view *view, struct mica_view *origin)
{
    if (!view || !origin || origin == view || !origin->mapped || mica_snap_is_none(origin->snap)
        || mica_snap_is_none(view->snap) || mica_view_output(origin) != mica_view_output(view)) {
        return;
    }
    if (origin->snap_group == 0) {
        origin->snap_group = server->snapping->next_group++;
    }
    view->snap_group = origin->snap_group;
    mica_workspaces_announce(server);
}

void mica_snap_activate_group(struct mica_server *server, struct mica_view *view)
{
    // The others first, then the chosen one: it stays on top and focused. The
    // list changes while they're brought forward: collect them first.
    uint32_t group = view->snap_group;
    int count = wl_list_length(&server->views);
    struct mica_view **members = MICA_NEW_N(struct mica_view *, (size_t)count + 1);
    int n = 0;
    struct mica_view *other;
    wl_list_for_each (other, &server->views, link) {
        if (group != 0 && other->snap_group == group && other != view) {
            members[n++] = other;
        }
    }
    members[n++] = view;
    for (int i = 0; i < n; ++i) {
        if (members[i]->minimized) {
            mica_view_set_minimized(members[i], false);
        }
        mica_focus_view(server, members[i]);
    }
    free(members);
}

// ------------------------------------------------------ shell: layouts --

void mica_snap_show_layouts(struct mica_server *server, struct mica_view *view, bool keyboard)
{
    struct mica_output *output = view ? mica_view_output(view) : NULL;
    if (!output || !view_id(view) || view->fullscreen || server->locked) {
        return;
    }
    // Below the Maximize button; without Mica's bar, at the top center of the
    // window.
    struct wlr_box frame = mica_view_frame_box(view);
    struct wlr_box anchor = { frame.x + frame.width / 2, frame.y, 0, 0 };
    if (view->decoration) {
        anchor = mica_decoration_maximize_box(view->decoration);
    }
    struct wlr_box screen = mica_output_box(output);
    char line[512];
    snprintf(line, sizeof(line), "snap-layouts %s %s %d %d %s", view_id(view), output->wlr->name,
        anchor.x + anchor.width / 2 - screen.x, anchor.y + anchor.height - screen.y, keyboard ? "1" : "0");
    mica_shell_send(server, line);
}

static int handle_layouts_timer(void *data)
{
    struct mica_server *server = data;
    // Only once: the panel covers the button, and hovering it again starts
    // over.
    struct mica_view *hovered = server->snapping->layouts_hover;
    server->snapping->layouts_hover = NULL;
    if (hovered && hovered->decoration && server->cursor_mode == MICA_CURSOR_PASSTHROUGH
        && server->seat->pointer_state.button_count == 0
        && mica_decoration_part_at(hovered->decoration, server->cursor->x, server->cursor->y)
            == MICA_DECORATION_MAXIMIZE) {
        mica_snap_show_layouts(server, hovered, false);
    }
    return 0;
}

void mica_snap_hover_maximize(struct mica_server *server, struct mica_view *view)
{
    struct mica_snapping *snapping = server->snapping;
    if (view == snapping->layouts_hover) {
        return;
    }
    snapping->layouts_hover = view;
    if (!snapping->layouts_timer) {
        snapping->layouts_timer = wl_event_loop_add_timer(server->loop, handle_layouts_timer, server);
        if (!snapping->layouts_timer) {
            wlr_log_errno(WLR_ERROR, "Snap: no timer, the layouts are not shown");
            return;
        }
    }
    wl_event_source_timer_update(snapping->layouts_timer, view ? LAYOUTS_DELAY_MS : 0);
}

void mica_snap_forget(struct mica_server *server, struct mica_view *view)
{
    if (server->snapping->layouts_hover == view) {
        mica_snap_hover_maximize(server, NULL);
    }
}
