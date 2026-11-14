// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_ICONS_H
#define MICA_ICONS_H

// App icons in the title bar (docs/renderer.md §9.6): from the app's .desktop
// file (Icon=) to KDE's icon theme (freedesktop spec), drawn at the exact
// physical size. SVGs through librsvg, always preferred; PNGs only when
// nothing else exists, scaled down with a quality filter. Without librsvg
// (optional) there are no icons.

#include "image.h"

struct mica_icons;

// KDE's theme and its inheritance chain; .desktop files are read on the first
// request.
struct mica_icons *mica_icons_create(void);
void mica_icons_destroy(struct mica_icons *icons);

// The app's icon (Wayland app_id or X11 class), size x size pixels. Never
// NULL: an empty image (pixels NULL) when none is found. It stays valid, owned
// by `icons`, as long as `icons` exists.
const struct mica_image *mica_icons_app(struct mica_icons *icons, const char *app_id, int size);

#endif
