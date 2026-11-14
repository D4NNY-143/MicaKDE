// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_KEYBOARD_H
#define MICA_KEYBOARD_H

// A keyboard: its layout, key repeat and the path of every key (sticky keys,
// Super alone for Start, shortcuts, then the focused app).
//
// The layout, in order: the XKB_DEFAULT_* variables (field by field), the
// choice made in Mica's Settings (mica.conf), KDE's (~/.config/kxkbrc, if KDE
// manages the keyboard), systemd-localed's (localectl,
// /etc/X11/xorg.conf.d/00-keyboard.conf). A virtual keyboard (automated tests)
// brings its own.

#include <stdbool.h>
#include <stdint.h>
#include <wayland-server-core.h>

struct mica_config;
struct mica_input;
struct wlr_keyboard;

struct mica_keyboard {
    struct wl_list link; // mica_input.keyboards
    struct mica_input *input;
    struct wlr_keyboard *wlr;
    bool restoring; // sticky keys: the modifiers are being put back
    // A shortcut held down that repeats (the volume keys): the app doesn't get
    // the key, so it can't repeat it. With the keyboard's delay and rate.
    struct wl_event_source *repeat;
    uint32_t repeat_keycode; // 0: nothing repeating
    uint32_t repeat_sym;
    uint32_t repeat_mods;

    struct wl_listener modifiers;
    struct wl_listener key;
    struct wl_listener destroy;
};

// The keyboard becomes the seat's.
struct mica_keyboard *mica_keyboard_create(struct mica_input *input, struct wlr_keyboard *wlr);
void mica_keyboard_destroy(struct mica_keyboard *keyboard);

// Layout and key repeat from mica.conf.
void mica_keyboard_apply_settings(struct mica_keyboard *keyboard, const struct mica_config *settings);

#endif
