// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_DECORATION_H
#define MICA_DECORATION_H

// The title bar Mica draws for windows without one of their own
// (docs/renderer.md §9): Windows 11 sizes (32 high, 46×32 buttons), app icon
// and title in KDE's font, glyphs drawn at the exact physical size, Mica
// colors with the wallpaper tint.
//
// The bar doesn't know the window: its owner tells it how the window is at
// every update, and it redraws only what changed.

#include <stdbool.h>
#include <wlr/util/box.h>

struct mica_server;
struct mica_tree;

#define MICA_DECORATION_HEIGHT 32 // logical
#define MICA_DECORATION_BUTTON_WIDTH 46
#define MICA_DECORATION_ICON_SIZE 16
#define MICA_DECORATION_ICON_X 12

enum mica_decoration_part {
    MICA_DECORATION_NONE,
    MICA_DECORATION_ICON,
    MICA_DECORATION_TITLE,
    MICA_DECORATION_MINIMIZE,
    MICA_DECORATION_MAXIMIZE,
    MICA_DECORATION_CLOSE,
};

// The window as it is now.
struct mica_decoration_state {
    struct wlr_box geometry; // the frame including the bar, relative to the window's tree
    float scale; // of the output it's on
    const char *title;
    const char *app_id;
    bool active;
    bool maximized;
    bool fullscreen; // fullscreen hides the bar
};

struct mica_decoration;

// The bar is a tree under `parent` (the window's).
struct mica_decoration *mica_decoration_create(struct mica_server *server, struct mica_tree *parent,
    const struct mica_decoration_state *state);
void mica_decoration_destroy(struct mica_decoration *decoration);

void mica_decoration_update(struct mica_decoration *decoration, const struct mica_decoration_state *state);
// The title again with a new font ("reload-font"), the icon again with a new
// icon theme ("reload-icons"): the bar laid out as for a new title or app.
void mica_decoration_refresh_text(struct mica_decoration *decoration, const struct mica_decoration_state *state);
void mica_decoration_refresh_icon(struct mica_decoration *decoration, const struct mica_decoration_state *state);

// What lies at a global point of the bar.
enum mica_decoration_part mica_decoration_part_at(const struct mica_decoration *decoration, double lx, double ly);
// The button under the mouse lights up (Close in red).
void mica_decoration_set_hover(struct mica_decoration *decoration, enum mica_decoration_part part);
// The buttons' hover fades at the frame's time (docs/visual-coherence.md
// §6.2); whether any is still running.
bool mica_decoration_tick(struct mica_decoration *decoration, double now_ms, double wall_ms);
// The Maximize button in global coordinates (snap layouts open below it).
struct wlr_box mica_decoration_maximize_box(const struct mica_decoration *decoration);

#endif
