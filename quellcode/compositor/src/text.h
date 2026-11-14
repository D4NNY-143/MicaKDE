// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_TEXT_H
#define MICA_TEXT_H

// Text drawn by the compositor (window titles). FreeType for the glyphs,
// HarfBuzz to lay them out, fontconfig to find the font chosen in KDE
// (docs/renderer.md §9.5). Text is always rasterized at the exact physical
// size: never scaled, sharp at every scale.

#include "image.h"

#include <stdbool.h>
#include <stdint.h>

struct mica_text;

// Loads KDE's font. NULL if no usable font exists.
struct mica_text *mica_text_create(void);
void mica_text_destroy(struct mica_text *text);

// KDE's font size, in logical pixels (10 pt = 13.33 px).
double mica_text_pixel_size(const struct mica_text *text);

// One line of text in `color` (0xAARRGGBB), `pixel_size` physical pixels high,
// at most `max_width` wide (otherwise cut with "…"; 0: no limit). The image is
// freed with mica_image_finish.
void mica_text_render(struct mica_text *text, const char *utf8, double pixel_size, uint32_t color, int max_width,
    struct mica_image *out);

#endif
