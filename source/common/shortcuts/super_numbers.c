// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "super_numbers.h"

#include <linux/input-event-codes.h>
#include <string.h>

enum mica_super_numbers mica_super_numbers_parse(const char *mode)
{
    if (mode && strcmp(mode, "desktops") == 0) {
        return MICA_SUPER_NUMBERS_DESKTOPS;
    }
    if (mode && strcmp(mode, "off") == 0) {
        return MICA_SUPER_NUMBERS_OFF;
    }
    return MICA_SUPER_NUMBERS_APPS;
}

int mica_super_number_index(uint32_t keycode)
{
    return keycode >= KEY_1 && keycode <= KEY_0 ? (int)(keycode - KEY_1) : -1;
}

enum mica_super_number_action mica_super_number_action(enum mica_super_numbers mode, struct mica_super_modifiers mods)
{
    // Ctrl and Alt+Shift stay the apps' (and Super+Ctrl the desktops').
    if (mode == MICA_SUPER_NUMBERS_OFF || !mods.logo || mods.ctrl || (mods.alt && mods.shift)) {
        return MICA_SUPER_NUMBER_NONE;
    }
    if (mode == MICA_SUPER_NUMBERS_DESKTOPS) {
        return mods.alt ? MICA_SUPER_NUMBER_NONE : mods.shift ? MICA_SUPER_NUMBER_MOVE : MICA_SUPER_NUMBER_SWITCH;
    }
    return mods.shift ? MICA_SUPER_NUMBER_NEW : mods.alt ? MICA_SUPER_NUMBER_JUMP : MICA_SUPER_NUMBER_ACTIVATE;
}

const char *mica_super_number_verb(enum mica_super_number_action action)
{
    switch (action) {
    case MICA_SUPER_NUMBER_ACTIVATE: return "activate";
    case MICA_SUPER_NUMBER_NEW: return "new";
    case MICA_SUPER_NUMBER_JUMP: return "jump";
    default: return NULL;
    }
}

size_t mica_super_numbers_filter(const uint32_t *keycodes, size_t count, uint16_t handled, uint32_t *out)
{
    size_t kept = 0;
    for (size_t i = 0; i < count; ++i) {
        const int index = mica_super_number_index(keycodes[i]);
        if (index < 0 || !(handled & (1u << index))) {
            out[kept++] = keycodes[i];
        }
    }
    return kept;
}
