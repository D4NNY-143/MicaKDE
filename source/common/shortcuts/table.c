// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "table.h"

#include <linux/input-event-codes.h>
#include <xkbcommon/xkbcommon.h>

#define CTRL MICA_MOD_CTRL
#define ALT MICA_MOD_ALT
#define SHIFT MICA_MOD_SHIFT
#define SUPER MICA_MOD_SUPER
#define NESTED MICA_WHEN_NESTED

// A letter or another printable key, by its symbol.
#define SYM(stage, mods, sym, when, action, arg) { stage, mods, MICA_KEY_SYM, sym, 1, when, action, arg, false }
// A key by its position.
#define CODE(stage, mods, code, when, action, arg) { stage, mods, MICA_KEY_CODE, code, 1, when, action, arg, false }
#define ALWAYS MICA_STAGE_ALWAYS
#define DIALOG MICA_STAGE_BEFORE_DIALOG
#define NORMAL MICA_STAGE_NORMAL

// The Alt+letter variants exist because, when Mica runs in a window inside
// another desktop, that desktop keeps the Super key for itself. In the real
// session they are left to the apps, which use them to open their menus.
static const struct mica_binding table[] = {
    // Ctrl+Alt+F1…F12: another console. The keyboard already turns the
    // combination into XF86Switch_VT_n.
    { ALWAYS, 0, MICA_KEY_TYPED, XKB_KEY_XF86Switch_VT_1, 12, MICA_WHEN_ANY_MODS, MICA_ACTION_SWITCH_VT, NULL, false },
    // The media and volume keys (and knob), whatever has the focus, even on
    // the lock screen: the shell plays or pauses the active player (MPRIS),
    // changes the volume and mutes the microphone. The app never sees them,
    // or Play/Pause would toggle twice. The volume repeats while held.
    { ALWAYS, 0, MICA_KEY_SYM, XKB_KEY_XF86AudioRaiseVolume, 1, MICA_WHEN_ANY_MODS, MICA_ACTION_SHELL, "volume up",
        true },
    { ALWAYS, 0, MICA_KEY_SYM, XKB_KEY_XF86AudioLowerVolume, 1, MICA_WHEN_ANY_MODS, MICA_ACTION_SHELL, "volume down",
        true },
    SYM(ALWAYS, 0, XKB_KEY_XF86AudioMute, MICA_WHEN_ANY_MODS, MICA_ACTION_SHELL, "volume mute"),
    SYM(ALWAYS, 0, XKB_KEY_XF86AudioMicMute, MICA_WHEN_ANY_MODS, MICA_ACTION_SHELL, "volume mic-mute"),
    SYM(ALWAYS, 0, XKB_KEY_XF86AudioPlay, MICA_WHEN_ANY_MODS, MICA_ACTION_SHELL, "media play-pause"),
    SYM(ALWAYS, 0, XKB_KEY_XF86AudioPause, MICA_WHEN_ANY_MODS, MICA_ACTION_SHELL, "media pause"),
    SYM(ALWAYS, 0, XKB_KEY_XF86AudioStop, MICA_WHEN_ANY_MODS, MICA_ACTION_SHELL, "media stop"),
    SYM(ALWAYS, 0, XKB_KEY_XF86AudioNext, MICA_WHEN_ANY_MODS, MICA_ACTION_SHELL, "media next"),
    SYM(ALWAYS, 0, XKB_KEY_XF86AudioPrev, MICA_WHEN_ANY_MODS, MICA_ACTION_SHELL, "media previous"),

    // Win+L locks the screen; Alt+Shift+Esc quits Mica. Still there while
    // the polkit dialog waits.
    SYM(DIALOG, SUPER, XKB_KEY_l, 0, MICA_ACTION_LOCK, NULL),
    SYM(DIALOG, ALT, XKB_KEY_l, NESTED, MICA_ACTION_LOCK, NULL),
    CODE(DIALOG, ALT | SHIFT, KEY_ESC, 0, MICA_ACTION_QUIT, NULL),

    CODE(NORMAL, SUPER, KEY_ENTER, 0, MICA_ACTION_TERMINAL, NULL),
    CODE(NORMAL, ALT, KEY_ENTER, NESTED, MICA_ACTION_TERMINAL, NULL),
    CODE(NORMAL, ALT, KEY_F4, 0, MICA_ACTION_CLOSE_WINDOW, NULL),
    SYM(NORMAL, ALT, XKB_KEY_q, NESTED, MICA_ACTION_CLOSE_WINDOW, NULL),
    // Alt+Tab, backwards with Shift. The choice goes on while Alt is held;
    // releasing it switches to the chosen window (keyboard.c), Esc cancels.
    CODE(NORMAL, ALT, KEY_TAB, 0, MICA_ACTION_SWITCHER_NEXT, NULL),
    CODE(NORMAL, ALT | SHIFT, KEY_TAB, 0, MICA_ACTION_SWITCHER_PREVIOUS, NULL),
    SYM(NORMAL, ALT, XKB_KEY_j, NESTED, MICA_ACTION_SWITCHER_NEXT, NULL),
    SYM(NORMAL, ALT | SHIFT, XKB_KEY_j, NESTED, MICA_ACTION_SWITCHER_PREVIOUS, NULL),
    CODE(NORMAL, 0, KEY_ESC, MICA_WHEN_SWITCHER | MICA_WHEN_ANY_MODS, MICA_ACTION_SWITCHER_CANCEL, NULL),
    // Virtual desktops: Win+Ctrl+←/→ to switch, Win+Ctrl+D a new one,
    // Win+Ctrl+F4 closes the current one. Nested, not Alt+Ctrl+F4: that is
    // the fourth console.
    CODE(NORMAL, SUPER | CTRL, KEY_LEFT, 0, MICA_ACTION_DESKTOP_PREVIOUS, NULL),
    CODE(NORMAL, SUPER | CTRL, KEY_RIGHT, 0, MICA_ACTION_DESKTOP_NEXT, NULL),
    SYM(NORMAL, SUPER | CTRL, XKB_KEY_d, 0, MICA_ACTION_DESKTOP_NEW, NULL),
    CODE(NORMAL, SUPER | CTRL, KEY_F4, 0, MICA_ACTION_DESKTOP_CLOSE, NULL),
    CODE(NORMAL, ALT | CTRL, KEY_LEFT, NESTED, MICA_ACTION_DESKTOP_PREVIOUS, NULL),
    CODE(NORMAL, ALT | CTRL, KEY_RIGHT, NESTED, MICA_ACTION_DESKTOP_NEXT, NULL),
    SYM(NORMAL, ALT | CTRL, XKB_KEY_d, NESTED, MICA_ACTION_DESKTOP_NEW, NULL),
    // Accessibility: Win+Ctrl+C the color filters (if the shortcut is on in
    // Settings); Win+plus and Win+minus the magnifier, Win+Esc closes it.
    SYM(NORMAL, SUPER | CTRL, XKB_KEY_c, MICA_WHEN_COLOR_FILTER_SHORTCUT, MICA_ACTION_COLOR_FILTERS, NULL),
    SYM(NORMAL, SUPER, XKB_KEY_plus, 0, MICA_ACTION_ZOOM_IN, NULL),
    SYM(NORMAL, SUPER, XKB_KEY_equal, 0, MICA_ACTION_ZOOM_IN, NULL), // the + key of us
    SYM(NORMAL, SUPER | SHIFT, XKB_KEY_equal, 0, MICA_ACTION_ZOOM_IN, NULL), // ...where + takes Shift
    CODE(NORMAL, SUPER, KEY_KPPLUS, 0, MICA_ACTION_ZOOM_IN, NULL),
    SYM(NORMAL, SUPER, XKB_KEY_minus, MICA_WHEN_MAGNIFIER, MICA_ACTION_ZOOM_OUT, NULL),
    CODE(NORMAL, SUPER, KEY_KPMINUS, MICA_WHEN_MAGNIFIER, MICA_ACTION_ZOOM_OUT, NULL),
    CODE(NORMAL, SUPER, KEY_ESC, MICA_WHEN_MAGNIFIER, MICA_ACTION_MAGNIFIER_OFF, NULL),
    // Win+V the clipboard history; Win+Ctrl+V the sound outputs and the
    // mixer, in quick settings; Win+Shift+S and Print the Snipping Tool.
    SYM(NORMAL, SUPER, XKB_KEY_v, 0, MICA_ACTION_SHELL, "clipboard"),
    SYM(NORMAL, SUPER | CTRL, XKB_KEY_v, 0, MICA_ACTION_SHELL, "sound-output"),
    SYM(NORMAL, SUPER | SHIFT, XKB_KEY_s, 0, MICA_ACTION_SHELL, "snip"),
    CODE(NORMAL, 0, KEY_SYSRQ, 0, MICA_ACTION_SHELL, "snip"), // Print
    CODE(NORMAL, SUPER, KEY_TAB, 0, MICA_ACTION_SHELL, "task-view"),
    SYM(NORMAL, ALT, XKB_KEY_w, NESTED, MICA_ACTION_SHELL, "task-view"),
    // Win+arrows: halves, quarters, maximize, minimize (snap.c).
    CODE(NORMAL, SUPER, KEY_LEFT, 0, MICA_ACTION_SNAP_LEFT, NULL),
    CODE(NORMAL, SUPER, KEY_RIGHT, 0, MICA_ACTION_SNAP_RIGHT, NULL),
    CODE(NORMAL, SUPER, KEY_UP, 0, MICA_ACTION_SNAP_UP, NULL),
    CODE(NORMAL, SUPER, KEY_DOWN, 0, MICA_ACTION_SNAP_DOWN, NULL),
    CODE(NORMAL, ALT, KEY_LEFT, NESTED, MICA_ACTION_SNAP_LEFT, NULL),
    CODE(NORMAL, ALT, KEY_RIGHT, NESTED, MICA_ACTION_SNAP_RIGHT, NULL),
    SYM(NORMAL, ALT, XKB_KEY_m, NESTED, MICA_ACTION_MAXIMIZE, NULL),
    // Win+Z: the active window's snap layouts.
    SYM(NORMAL, SUPER, XKB_KEY_z, 0, MICA_ACTION_SNAP_LAYOUTS, NULL),
    SYM(NORMAL, ALT, XKB_KEY_z, NESTED, MICA_ACTION_SNAP_LAYOUTS, NULL),
    SYM(NORMAL, ALT, XKB_KEY_s, NESTED, MICA_ACTION_SHELL, "toggle-start"),
    // Win+X the Start button's menu, Win+D the desktop, Win+A quick
    // settings, Win+N the notification center, Win+I Settings, Win+E Files.
    SYM(NORMAL, SUPER, XKB_KEY_x, 0, MICA_ACTION_SHELL, "winx"),
    SYM(NORMAL, SUPER, XKB_KEY_d, 0, MICA_ACTION_SHELL, "show-desktop"),
    SYM(NORMAL, SUPER, XKB_KEY_a, 0, MICA_ACTION_SHELL, "quick-settings"),
    SYM(NORMAL, SUPER, XKB_KEY_n, 0, MICA_ACTION_SHELL, "notification-center"),
    SYM(NORMAL, SUPER, XKB_KEY_i, 0, MICA_ACTION_SHELL, "settings"),
    SYM(NORMAL, SUPER, XKB_KEY_e, 0, MICA_ACTION_SHELL, "files"),
    SYM(NORMAL, ALT, XKB_KEY_x, NESTED, MICA_ACTION_SHELL, "winx"),
    SYM(NORMAL, ALT, XKB_KEY_d, NESTED, MICA_ACTION_SHELL, "show-desktop"),
    SYM(NORMAL, ALT, XKB_KEY_a, NESTED, MICA_ACTION_SHELL, "quick-settings"),
    SYM(NORMAL, ALT, XKB_KEY_n, NESTED, MICA_ACTION_SHELL, "notification-center"),
    SYM(NORMAL, ALT, XKB_KEY_i, NESTED, MICA_ACTION_SHELL, "settings"),
    SYM(NORMAL, ALT, XKB_KEY_e, NESTED, MICA_ACTION_SHELL, "files"),
    // Alt+Space: the window menu, under its title bar.
    CODE(NORMAL, ALT, KEY_SPACE, 0, MICA_ACTION_WINDOW_MENU, NULL),
    // Win+number (keyboard.c runs them before the table, for their
    // releases): the taskbar's apps, or the desktops (super-number-keys=).
    { NORMAL, SUPER, MICA_KEY_CODE, KEY_1, 10, MICA_WHEN_NUMBERS_APPS, MICA_ACTION_TASKBAR_NUMBER, "activate", false },
    { NORMAL, SUPER | SHIFT, MICA_KEY_CODE, KEY_1, 10, MICA_WHEN_NUMBERS_APPS, MICA_ACTION_TASKBAR_NUMBER, "new",
        false },
    { NORMAL, SUPER | ALT, MICA_KEY_CODE, KEY_1, 10, MICA_WHEN_NUMBERS_APPS, MICA_ACTION_TASKBAR_NUMBER, "jump",
        false },
    { NORMAL, SUPER, MICA_KEY_CODE, KEY_1, 10, MICA_WHEN_NUMBERS_DESKTOPS, MICA_ACTION_TASKBAR_NUMBER, "switch",
        false },
    { NORMAL, SUPER | SHIFT, MICA_KEY_CODE, KEY_1, 10, MICA_WHEN_NUMBERS_DESKTOPS, MICA_ACTION_TASKBAR_NUMBER, "move",
        false },
    // Win+Space: the next layout, by XKB itself when there are several. Its
    // key type looks at Win alone, so Win+Shift+Space switches too.
    CODE(NORMAL, SUPER, KEY_SPACE, MICA_WHEN_ANY_MODS, MICA_ACTION_NEXT_LAYOUT, NULL),
};

const struct mica_binding *mica_bindings_table(size_t *count)
{
    *count = sizeof(table) / sizeof(table[0]);
    return table;
}

static bool applies(const struct mica_binding *row, const struct mica_modes *modes)
{
    return (!(row->when & MICA_WHEN_NESTED) || modes->nested)
        && (!(row->when & MICA_WHEN_COLOR_FILTER_SHORTCUT) || modes->color_filter_shortcut)
        && (!(row->when & MICA_WHEN_MAGNIFIER) || modes->magnifier)
        && (!(row->when & MICA_WHEN_SWITCHER) || modes->switcher)
        && (!(row->when & MICA_WHEN_NUMBERS_APPS) || modes->numbers == MICA_SUPER_NUMBERS_APPS)
        && (!(row->when & MICA_WHEN_NUMBERS_DESKTOPS) || modes->numbers == MICA_SUPER_NUMBERS_DESKTOPS);
}

static bool matches(const struct mica_binding *row, const struct mica_press *press)
{
    if ((row->when & MICA_WHEN_ANY_MODS) ? (press->mods & row->mods) != row->mods : row->mods != press->mods) {
        return false;
    }
    const uint32_t key = row->kind == MICA_KEY_SYM ? press->sym
        : row->kind == MICA_KEY_CODE               ? press->keycode
                                                   : press->typed;
    const uint32_t span = row->span ? row->span : 1;
    return key >= row->key && key - row->key < span;
}

const struct mica_binding *mica_binding_find(
    const struct mica_press *press, const struct mica_modes *modes, enum mica_stage stage)
{
    for (size_t i = 0; i < sizeof(table) / sizeof(table[0]); ++i) {
        if (table[i].stage == stage && applies(&table[i], modes) && matches(&table[i], press)) {
            return &table[i];
        }
    }
    return NULL;
}

const struct mica_binding *mica_binding_taken(const struct mica_press *press, const struct mica_modes *modes)
{
    for (int stage = MICA_STAGE_ALWAYS; stage <= MICA_STAGE_NORMAL; ++stage) {
        const struct mica_binding *row = mica_binding_find(press, modes, (enum mica_stage)stage);
        if (row) {
            return row;
        }
    }
    return NULL;
}
