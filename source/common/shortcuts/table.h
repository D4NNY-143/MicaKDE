// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_SHORTCUT_TABLE_H
#define MICA_SHORTCUT_TABLE_H

// Mica's own shortcuts as one table (docs/keyboard.md §9.2,
// docs/shortcuts.md): the compositor runs it (compositor/src/bindings.c),
// Settings asks it whether a combination is taken. A row is a combination,
// the modes it needs and its action; the first row that matches wins.

#include "shortcuts.h"
#include "super_numbers.h"

enum mica_action {
    MICA_ACTION_SWITCH_VT, // Ctrl+Alt+F1…F12: arg is unused, the VT is the key's
    MICA_ACTION_SHELL, // a line for the shell (arg)
    MICA_ACTION_LOCK,
    MICA_ACTION_QUIT,
    MICA_ACTION_TERMINAL,
    MICA_ACTION_CLOSE_WINDOW,
    MICA_ACTION_SWITCHER_NEXT,
    MICA_ACTION_SWITCHER_PREVIOUS,
    MICA_ACTION_SWITCHER_CANCEL,
    MICA_ACTION_DESKTOP_PREVIOUS,
    MICA_ACTION_DESKTOP_NEXT,
    MICA_ACTION_DESKTOP_NEW,
    MICA_ACTION_DESKTOP_CLOSE,
    MICA_ACTION_COLOR_FILTERS,
    MICA_ACTION_ZOOM_IN,
    MICA_ACTION_ZOOM_OUT,
    MICA_ACTION_MAGNIFIER_OFF,
    MICA_ACTION_SNAP_LEFT,
    MICA_ACTION_SNAP_RIGHT,
    MICA_ACTION_SNAP_UP, // maximize, or restore
    MICA_ACTION_SNAP_DOWN, // restore, then minimize
    MICA_ACTION_MAXIMIZE, // maximize or restore (nested)
    MICA_ACTION_SNAP_LAYOUTS,
    MICA_ACTION_WINDOW_MENU,
    // Run elsewhere: listed so that Settings knows they are taken.
    MICA_ACTION_TASKBAR_NUMBER, // Win+number (keyboard.c, super_numbers.h)
    MICA_ACTION_NEXT_LAYOUT, // Win+Space: XKB's grp:win_space_toggle
};

// When a row applies.
enum {
    MICA_WHEN_ANY_MODS = 1 << 0, // its modifiers and any others (media keys: none and any)
    MICA_WHEN_NESTED = 1 << 1, // Mica in a window of another desktop
    MICA_WHEN_COLOR_FILTER_SHORTCUT = 1 << 2, // color-filters-shortcut=yes
    MICA_WHEN_MAGNIFIER = 1 << 3, // the magnifier is on
    MICA_WHEN_SWITCHER = 1 << 4, // Alt+Tab is choosing
    MICA_WHEN_NUMBERS_APPS = 1 << 5, // super-number-keys=apps
    MICA_WHEN_NUMBERS_DESKTOPS = 1 << 6, // super-number-keys=desktops
};

// The order the compositor checks them in.
enum mica_stage {
    // Even on the lock screen and while an app inhibits shortcuts.
    MICA_STAGE_ALWAYS,
    // Not while inhibited or locked, but while the polkit dialog waits.
    MICA_STAGE_BEFORE_DIALOG,
    // The rest: not while the polkit dialog waits either.
    MICA_STAGE_NORMAL,
};

struct mica_binding {
    enum mica_stage stage;
    uint8_t mods;
    enum mica_key_kind kind;
    uint32_t key;
    uint8_t span; // keys key … key + span - 1 (the VTs, the digit row); 0 is 1
    uint16_t when;
    enum mica_action action;
    const char *arg;
    bool repeats; // repeats while held (the volume keys)
};

struct mica_modes {
    bool nested;
    bool color_filter_shortcut;
    bool magnifier;
    bool switcher;
    enum mica_super_numbers numbers;
};

// The first row of `stage` that `press` matches in `modes`, or NULL.
const struct mica_binding *mica_binding_find(
    const struct mica_press *press, const struct mica_modes *modes, enum mica_stage stage);

// The first row of any stage, or NULL: whether Mica takes the combination.
const struct mica_binding *mica_binding_taken(const struct mica_press *press, const struct mica_modes *modes);

// The rows, for the tests.
const struct mica_binding *mica_bindings_table(size_t *count);

#endif
