// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_A11Y_H
#define MICA_A11Y_H

// Accessibility and screen color, like Windows 11:
//
// - Night light: warmer colors in the evening, by hand (quick settings) or
//   scheduled, between two times or from sunset to sunrise (sun times come
//   from the time zone's coordinates, without network).
// - Color filters: grayscale and corrections for color blindness.
// - Magnifier: Win+plus zooms the cursor's output around it, Win+minus zooms
//   out, Win+Esc closes; the zoomed area follows the cursor at its edges.
// - Sticky keys: Shift, Ctrl, Alt and Win pressed and released apply to the
//   next key; pressed twice they stay until pressed again.
//
// The renderer applies night light and filters to everything it draws (a
// color matrix, docs/renderer.md §7); the magnifier is the scene drawn at a
// larger scale. The choices are in mica.conf; the shell turns them on from
// quick settings and receives the state ("accessibility <json>").

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <xkbcommon/xkbcommon.h>

#include "motion.h"

struct mica_output;
struct mica_server;
struct wl_event_source;
struct wlr_keyboard;

struct mica_a11y {
    struct mica_server *server;

    bool night_light; // on, by hand or by the schedule
    int night_kelvin; // the color temperature when fully on
    bool night_nvidia_fix; // opt-in Vulkan rendering, bypass hardware gamma
    char schedule[16]; // "no", "sunset" (from sunset to sunrise), "hours"
    int night_from; // minutes after midnight
    int night_to;
    char zone[256]; // refreshed on reload and by the schedule timer
    bool has_coordinates;
    double latitude, longitude;
    char schedule_key[64]; // the schedule read last time
    int scheduled; // what the schedule said last time (-1: unknown)
    // The gradual change between off (0) and on (1).
    double night_level;
    double level_from;
    struct mica_tween level_tween;
    bool level_animating;
    bool loaded; // mica.conf read once: what it says at startup is shown at once

    bool color_filter;
    char color_filter_kind[32]; // grayscale, deuteranopia, protanopia, tritanopia
    bool color_filter_shortcut; // Win+Ctrl+C

    bool magnifier;
    int zoom_step; // percent per Win+plus
    double zoom_target;
    double zoom; // the shown one (animated)
    double zoom_from;
    struct mica_tween zoom_tween;
    bool zoom_animating;
    struct mica_output *zoom_output; // the zoomed output (the cursor's)
    double view_x; // the zoomed area's corner, in the layout
    double view_y;
    // Where the cursor is drawn on the zoomed output, from its corner. While
    // the zoom animates the view is derived from it, never from the previous
    // frame's view, so where it ends depends on the zoom alone.
    double anchor_x;
    double anchor_y;

    bool sticky_keys;
    uint32_t latched; // modifiers pressed and released: they apply to the next key
    uint32_t locked; // pressed twice: they stay until pressed again
    uint32_t candidate; // the modifier pressed now, until something else comes

    struct wl_event_source *timer; // the schedule, every minute
};

struct mica_a11y *mica_a11y_create(struct mica_server *server);
void mica_a11y_destroy(struct mica_a11y *a11y);

// Rereads mica.conf (at startup and on "reload-config").
void mica_a11y_load(struct mica_a11y *a11y);

// save: also in mica.conf (not when the schedule decides).
void mica_a11y_set_night_light(struct mica_a11y *a11y, bool on, bool save);
void mica_a11y_set_color_filter(struct mica_a11y *a11y, bool on, bool save);
void mica_a11y_set_sticky_keys(struct mica_a11y *a11y, bool on, bool save);
void mica_a11y_set_magnifier(struct mica_a11y *a11y, bool on);
void mica_a11y_zoom(struct mica_a11y *a11y, int direction); // +1 Win+plus, -1 Win+minus
// Sends the quick settings' state to the shell (also caffeine, which is in
// lock.c).
void mica_a11y_announce(struct mica_a11y *a11y);

// The zoomed area follows the cursor (after each movement).
void mica_a11y_update_magnifier(struct mica_a11y *a11y);
// Animations (night light fading, magnifier opening) at `now_ms` (the frame's
// time), ended at `wall_ms`: false when nothing is left to animate.
bool mica_a11y_tick(struct mica_a11y *a11y, double now_ms, double wall_ms);
void mica_a11y_output_destroyed(struct mica_a11y *a11y, struct mica_output *output);

// Sticky keys: every key goes through here before the shortcuts. true if Win
// has just been latched for the next key (it doesn't open Start).
bool mica_a11y_sticky_key(struct mica_a11y *a11y, struct wlr_keyboard *keyboard, const xkb_keysym_t *syms,
    int count, bool pressed);

// The state for the shell: {"nightLight":true,...}. false if it doesn't fit in
// `size`.
bool mica_a11y_json(const struct mica_a11y *a11y, char *out, size_t size);

#endif
