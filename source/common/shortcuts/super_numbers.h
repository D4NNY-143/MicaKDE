// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_SUPER_NUMBERS_H
#define MICA_SUPER_NUMBERS_H

// Super with a number key (docs/taskbar.md §7): which taskbar app or virtual
// desktop it is for, and the number keys the compositor keeps from the apps.
// Pure logic, keyboard.c and input.c apply it.

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

enum mica_super_numbers {
    MICA_SUPER_NUMBERS_APPS,
    MICA_SUPER_NUMBERS_DESKTOPS,
    MICA_SUPER_NUMBERS_OFF,
};

enum mica_super_number_action {
    MICA_SUPER_NUMBER_NONE, // not a shortcut: the key goes to the app
    MICA_SUPER_NUMBER_ACTIVATE, // Super: the app's button, as a click
    MICA_SUPER_NUMBER_NEW, // Super+Shift: a new window of the app
    MICA_SUPER_NUMBER_JUMP, // Super+Alt: the app's jump list
    MICA_SUPER_NUMBER_SWITCH, // Super (desktops): to that desktop
    MICA_SUPER_NUMBER_MOVE, // Super+Shift (desktops): the active window there
};

struct mica_super_modifiers {
    bool logo;
    bool ctrl;
    bool alt;
    bool shift;
};

// The super-number-keys value of mica.conf: "apps" when unknown.
enum mica_super_numbers mica_super_numbers_parse(const char *mode);

// The key's index, 0 for 1 up to 9 for 0; -1 for any other key.
int mica_super_number_index(uint32_t keycode);

enum mica_super_number_action mica_super_number_action(enum mica_super_numbers mode, struct mica_super_modifiers mods);

// The shell's word for an app action ("activate", "new", "jump"); NULL for
// the others.
const char *mica_super_number_verb(enum mica_super_number_action action);

// `keycodes` without the number keys in `handled` (bit i: index i), into
// `out` (room for `count`). Returns how many are left.
size_t mica_super_numbers_filter(const uint32_t *keycodes, size_t count, uint16_t handled, uint32_t *out);

#endif
