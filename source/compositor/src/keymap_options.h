// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_KEYMAP_OPTIONS_H
#define MICA_KEYMAP_OPTIONS_H

// The XKB options a keyboard gets (docs/keyboard.md §6): Mica's
// keyboard-options when mica.conf has the key, even empty, since Settings
// writes every option there, the system's (systemd-localed) otherwise; with
// several layouts and no layout-switch option, Win+Space switches.

#include <stdbool.h>
#include <stddef.h>

// `layout`: the layouts in use ("it,us"); `system`: localed's options;
// `mica`: mica.conf's keyboard-options, NULL when the key is absent. false
// if `out` (of `size`) is too small, with `out` empty.
bool mica_keymap_options(const char *layout, const char *system, const char *mica, char *out, size_t size);

#endif
