// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "focus.h"

#include "input.h"
#include "interact.h"
#include "layer.h"
#include "output.h"
#include "scene/scene.h"
#include "server.h"
#include "snap.h"
#include "switcher.h"
#include "view.h"
#include "workspace.h"

#include <wlr/types/wlr_compositor.h>
#include <wlr/types/wlr_layer_shell_v1.h>
#include <wlr/types/wlr_seat.h>
#include <wlr/util/box.h>

// A completed Super tap is routed to Qt, but Qt may need another event-loop
// turn to create/commit the Start surface. Expose the passive taskbar in the
// *current* frame instead of waiting for that map. Cancel the preview when a
// real shell layer accepts keyboard focus; never keep the game uncovered when
// the shell is missing or unresponsive.
static int start_preview_timeout(void *data)
{
    struct mica_server *server = data;
    if (server->start_preview) {
        server->start_preview = false;
        mica_fullscreen_restack(server);
    }
    return 0;
}

void mica_fullscreen_preview_start(struct mica_server *server)
{
    if (server->locked || server->focused_layer || mica_focus_modal_layer(server)) {
        return;
    }
    struct mica_view *active = mica_views_focused(server);
    if (!active || !active->fullscreen) {
        return;
    }
    if (active->tree->node.parent != server->layers.fullscreen) {
        // A second Super tap closes Start before it maps: cancel the preview
        // immediately rather than exposing the taskbar until the timeout.
        if (server->start_preview) {
            server->start_preview = false;
            mica_fullscreen_restack(server);
        }
        return;
    }
    if (!server->start_preview_timer) {
        server->start_preview_timer = wl_event_loop_add_timer(server->loop, start_preview_timeout, server);
        if (!server->start_preview_timer) {
            return;
        }
    }
    server->start_preview = true;
    mica_fullscreen_restack(server);
    // Fallback only: a real mapped Start menu takes over before this expires.
    wl_event_source_timer_update(server->start_preview_timer, 500);
}

// Fullscreen is a client/geometry state, not a permanent global Z-order.
// The most recently activated window *intersecting each output* determines
// whether fullscreen owns that output. A window focused on monitor B must not
// unexpectedly expose the taskbar over a game on monitor A.
static bool view_overlaps_output(struct mica_view *view, struct mica_output *output)
{
    struct wlr_box area = mica_output_box(output);
    struct wlr_box frame = mica_view_frame_box(view);
    struct wlr_box overlap;
    return wlr_box_intersection(&overlap, &area, &frame);
}

// A normal window taking foreground over a game must expose the other normal
// windows on that monitor too. Place the background game below the lowest
// regular window, but above Wine BELOW backdrops. Do not do this when Start
// alone opens over an otherwise foreground game: it should still be visible
// behind Start, with only the taskbar additionally exposed.
static void background_game_below_windows(struct mica_server *server, struct mica_view *game,
    struct mica_output *output)
{
    // Children are bottom-to-top. If the game is already below the
    // lowest eligible normal window, do nothing: a no-op reorder invalidates
    // the entire scene on every pointer-motion event during a drag.
    bool game_is_lower = false;
    struct mica_node *node;
    wl_list_for_each (node, &server->layers.windows->children, link) {
        if (node == &game->tree->node) {
            game_is_lower = true;
            continue;
        }
        struct mica_owner *owner = node->data;
        if (!owner || owner->kind != MICA_OWNER_VIEW) {
            continue;
        }
        struct mica_view *other = (struct mica_view *)owner;
        if (other->mapped && !other->minimized && !other->fullscreen && !mica_view_stays_below(other)
            && mica_view_on_current_workspace(other) && view_overlaps_output(other, output)) {
            if (!game_is_lower) {
                mica_node_place_below(&game->tree->node, node);
            }
            break;
        }
    }
}

void mica_fullscreen_restack(struct mica_server *server)
{
    if (server->locked) {
        return;
    }
    struct mica_output *output;
    bool layers_changed = false;
    wl_list_for_each (output, &server->outputs, link) {
        struct mica_view *front = NULL;
        struct mica_view *view;
        wl_list_for_each (view, &server->views, link) {
            if (view->mapped && !view->minimized && mica_view_on_current_workspace(view)
                && view->tree->node.parent != server->layers.windows_out
                && !mica_view_stays_below(view) && view_overlaps_output(view, output)) {
                // Security prompts must remain visually accessible even if a
                // fullscreen app is activated while the prompt is mapped.
                bool is_prompt = mica_view_is_system_prompt(view);
                if (!front || is_prompt) {
                    front = view;
                }
                if (is_prompt) {
                    break;
                }
            }
        }

        // Start, Run, Quick Settings, etc. are TOP keyboard-interactive
        // surfaces. While one is mapped on this output, the passive TOP
        // taskbar should become visible as well.
        struct mica_layer_surface *panel = server->focused_layer;
        bool shell_above = (panel && panel->wlr->surface->mapped
            && mica_layer_surface_output(panel) == output
            && (panel->wlr->current.layer == ZWLR_LAYER_SHELL_V1_LAYER_TOP
                || panel->wlr->current.layer == ZWLR_LAYER_SHELL_V1_LAYER_OVERLAY))
            || (server->start_preview && front && front->fullscreen
                && mica_views_focused(server) == front && mica_view_output(front) == output);

        wl_list_for_each (view, &server->views, link) {
            if (!view->mapped || !view->fullscreen
                || view->tree->node.parent == server->layers.windows_out
                || mica_view_output(view) != output) {
                continue;
            }
            // Wine's BELOW fullscreen backdrops must never be promoted.
            bool foreground = !shell_above && !mica_view_stays_below(view)
                && (front == view || (front && mica_view_is_transient_of(front, view)));
            struct mica_tree *target = foreground ? server->layers.fullscreen : server->layers.windows;
            if (view->tree->node.parent != target) {
                mica_node_reparent(&view->tree->node, target);
                layers_changed = true;
            }
            if (mica_view_stays_below(view)) {
                mica_view_keep_below(view);
            }
        }

        // Only synchronize all transient parents when a fullscreen view
        // actually switches scene layer, not on every drag motion.
        if (layers_changed) {
            mica_views_sync_transient_layers(server);
            layers_changed = false;
        }
        if (front && !front->fullscreen) {
            wl_list_for_each (view, &server->views, link) {
                if (view->mapped && view->fullscreen && !mica_view_stays_below(view)
                    && view->tree->node.parent == server->layers.windows
                    && mica_view_output(view) == output
                    && !mica_view_is_transient_of(front, view)) {
                    background_game_below_windows(server, view, output);
                }
            }
        }
        if (front && front->tree->node.parent == server->layers.windows) {
            mica_node_raise_to_top(&front->tree->node);
            mica_views_raise_transients(front);
        } else if (front && front->tree->node.parent == server->layers.fullscreen) {
            mica_node_raise_to_top(&front->tree->node);
            mica_views_raise_transients(front);
        }
    }
}

void mica_focus_view(struct mica_server *server, struct mica_view *view)
{
    if (!view || !view->mapped || server->locked || mica_view_stays_below(view)) {
        return;
    }
    // Any explicit activation cancels the speculative taskbar reveal.
    server->start_preview = false;
    // A window on another desktop: go to that desktop, like Windows.
    if (!mica_view_on_current_workspace(view)) {
        mica_workspaces_switch(server, view->workspace, false);
    }
    if (view->minimized) {
        mica_view_set_minimized(view, false); // turns it back on and returns here
        return;
    }

    // Bring it forward and to the head of the list in any case. System dialogs
    // stay above (but the keyboard goes where the user clicked).
    mica_node_raise_to_top(&view->tree->node);
    mica_views_raise_transients(view);
    wl_list_remove(&view->link);
    wl_list_insert(&server->views, &view->link);
    mica_fullscreen_restack(server);
    if (!mica_view_is_system_prompt(view)) {
        struct mica_view *prompt = mica_views_system_prompt(server);
        if (prompt) {
            mica_node_raise_to_top(&prompt->tree->node);
        }
    }

    // A panel that asked for exclusive keyboard (such as the polkit dialog)
    // doesn't give it to a window.
    struct mica_layer_surface *layer = server->focused_layer;
    if ((layer && layer->wlr->current.keyboard_interactive == ZWLR_LAYER_SURFACE_V1_KEYBOARD_INTERACTIVITY_EXCLUSIVE)
        || mica_focus_modal_layer(server)) {
        return;
    }
    server->focused_layer = NULL;
    server->previous_layer = NULL;
    // The previously focused TOP panel no longer masks the fullscreen game.
    // The first restack above intentionally still handled modal early returns.
    if (layer) {
        mica_fullscreen_restack(server);
    }

    struct wlr_surface *surface = mica_view_surface(view);
    if (server->seat->keyboard_state.focused_surface == surface) {
        return;
    }
    // The active window is looked up among our live windows: one just closed
    // is already out of the list, and nothing is sent to it.
    struct mica_view *previous = mica_views_focused(server);
    if (previous && previous != view) {
        mica_view_set_activated(previous, false);
    }
    mica_view_set_activated(view, true);
    mica_input_keyboard_enter(server->input, surface);
}

void mica_focus_new_view(struct mica_server *server, struct mica_view *view)
{
    mica_focus_view(server, view);
    if (!mica_view_is_system_prompt(view)) {
        struct mica_view *prompt = mica_views_system_prompt(server);
        if (prompt) {
            mica_focus_view(server, prompt);
        }
    }
}

void mica_focus_layer(struct mica_server *server, struct mica_layer_surface *layer)
{
    // Use the surface's state: the "map" event comes before the commit that
    // updates layer->mapped.
    if (!layer || !layer->wlr->surface->mapped || server->locked) {
        return;
    }
    // A panel opening while the polkit dialog waits doesn't take its
    // keyboard (another "overlay" surface does: it is newer and on top).
    struct mica_layer_surface *modal = mica_focus_modal_layer(server);
    if (modal && modal != layer && layer->wlr->current.layer != ZWLR_LAYER_SHELL_V1_LAYER_OVERLAY) {
        return;
    }
    // The dialog takes the keyboard: a keyboard Move/Size in progress would
    // swallow its keys (the password, Esc).
    if (layer == modal) {
        mica_interact_cancel_keyboard(server);
    }
    // Like Windows: opening the Start menu "dims" the active window.
    struct mica_view *active = mica_views_focused(server);
    if (active) {
        mica_view_set_activated(active, false);
    }
    // A menu opened from a panel (such as the Start menu): once the menu
    // closes, the keyboard goes back to the panel.
    if (server->focused_layer && server->focused_layer != layer) {
        server->previous_layer = server->focused_layer;
    }
    server->focused_layer = layer;
    // The real shell surface is now mapped: its normal layer/focus policy
    // owns the taskbar, with no speculative deadline.
    server->start_preview = false;
    mica_fullscreen_restack(server);
    mica_input_keyboard_enter(server->input, layer->wlr->surface);
}

struct mica_layer_surface *mica_focus_modal_layer(struct mica_server *server)
{
    struct mica_layer_surface *layer;
    wl_list_for_each_reverse (layer, &server->layer_surfaces, link) {
        const struct wlr_layer_surface_v1 *wlr = layer->wlr;
        if (wlr->surface->mapped && !layer->held_initial && wlr->current.layer == ZWLR_LAYER_SHELL_V1_LAYER_OVERLAY
            && wlr->current.keyboard_interactive == ZWLR_LAYER_SURFACE_V1_KEYBOARD_INTERACTIVITY_EXCLUSIVE) {
            return layer;
        }
    }
    return NULL;
}

struct mica_output *mica_active_output(struct mica_server *server)
{
    struct mica_view *view = mica_views_focused(server);
    struct mica_output *output = view ? mica_view_output(view) : NULL;
    if (!output && server->focused_layer) {
        output = mica_layer_surface_output(server->focused_layer);
    }
    // No window and no panel (the desktop, the lock screen): the pointer's.
    return output ? output : mica_output_under_cursor(server);
}

void mica_focus_refocus(struct mica_server *server)
{
    if (server->locked) {
        return; // the keyboard belongs to the lock screen
    }
    // The polkit dialog first, if there is one (after unlocking, or when a
    // panel under it closes).
    struct mica_layer_surface *modal = mica_focus_modal_layer(server);
    if (modal) {
        server->focused_layer = NULL;
        mica_focus_layer(server, modal);
        return;
    }
    server->focused_layer = NULL;
    struct mica_layer_surface *previous = server->previous_layer;
    server->previous_layer = NULL;
    if (previous && previous->wlr->surface->mapped && mica_layer_surface_wants_keyboard(previous)) {
        mica_focus_layer(server, previous);
        return;
    }
    struct mica_view *view;
    wl_list_for_each (view, &server->views, link) {
        if (view->mapped && !view->minimized && mica_view_on_current_workspace(view) && !mica_view_stays_below(view)) {
            mica_focus_view(server, view);
            return;
        }
    }
    mica_fullscreen_restack(server);
    // No window on this desktop: the keyboard goes to nobody.
    struct mica_view *focused = mica_views_focused(server);
    if (focused) {
        mica_view_set_activated(focused, false);
    }
    wlr_seat_keyboard_notify_clear_focus(server->seat);
}

void mica_focus_forget_view(struct mica_server *server, struct mica_view *view, bool was_focused)
{
    mica_snap_forget(server, view);
    mica_interact_forget(server, view);
    // A window that goes away during Alt+Tab closes the switcher.
    mica_switcher_forget(server, view);
    if (server->grabbed == view) {
        mica_snap_end_zone(server, false);
        server->grabbed = NULL;
        server->cursor_mode = MICA_CURSOR_PASSTHROUGH;
    }
    if (was_focused && !server->focused_layer) {
        mica_focus_refocus(server);
    }
    mica_fullscreen_restack(server);
}

void mica_focus_layer_unmapped(struct mica_server *server, struct mica_layer_surface *layer)
{
    if (server->focused_layer == layer) {
        mica_focus_refocus(server);
    }
}

void mica_focus_forget_layer(struct mica_server *server, struct mica_layer_surface *layer)
{
    if (server->previous_layer == layer) {
        server->previous_layer = NULL;
    }
    if (server->focused_layer == layer) {
        mica_focus_refocus(server);
    }
}
