// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_LAYER_H
#define MICA_LAYER_H

// Shell pieces (wlr-layer-shell): taskbar, Start menu, wallpaper,
// notifications. Each sits in the scene layer it asks for; those that want the
// keyboard and sit in the "top" layer rise above fullscreen (like Windows: the
// Start menu opens above a game too, which instead covers the taskbar).

#include <stdbool.h>
#include <stdint.h>
#include <wayland-server-core.h>
#include <wlr/util/box.h>

#include "view.h"

struct mica_output;
struct mica_server;
struct mica_surface_node;
struct mica_tree;
struct wlr_layer_surface_v1;

struct mica_layer_surface {
    struct mica_owner owner; // first field: the tree's mica_node.data
    struct wl_list link; // mica_server.layer_surfaces
    struct mica_server *server;
    struct wlr_layer_surface_v1 *wlr;
    struct mica_tree *tree;
    struct mica_surface_node *surface_node;
    uint32_t layer; // zwlr_layer_shell_v1_layer: the layer the tree is in
    bool mapped;
    // Mapped by its initial commit: a commit the client made for an earlier
    // role, held back and applied after this one was created. Not configured
    // until the client's queued commits are applied (layer.c).
    bool held_initial;

    struct wl_listener map;
    struct wl_listener unmap;
    struct wl_listener commit;
    struct wl_listener destroy;
    struct wl_listener new_popup;
};

// The protocol and the server's list of surfaces.
void mica_layers_init(struct mica_server *server);

struct mica_output *mica_layer_surface_output(const struct mica_layer_surface *layer);
bool mica_layer_surface_wants_keyboard(const struct mica_layer_surface *layer);

// Lays out an output's surfaces by anchors and margins (first those reserving
// space, then the others, top to bottom: sway's order) and takes the reserved
// space out of `usable`.
void mica_layers_configure(struct mica_server *server, struct mica_output *output, const struct wlr_box *full,
    struct wlr_box *usable);

// The output goes away: its surfaces are closed.
void mica_layers_close_output(struct mica_server *server, struct mica_output *output);

#endif
