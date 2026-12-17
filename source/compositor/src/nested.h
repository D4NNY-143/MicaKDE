// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_NESTED_H
#define MICA_NESTED_H

// Mica in a window inside another session (such as KDE), for testing.
// The wlroots nested backend can't do two things, so we do them by talking
// to the host compositor directly:
//
// - Sharpness: a host at a fractional scale (KDE at 125%) would enlarge our
//   window and blur it. We ask for its scale (fractional-scale-v1) and draw
//   a buffer as large as its physical pixels, declaring the logical size
//   with viewporter.
// - Shortcuts: we ask the host not to grab Super, Alt+Tab and the like while
//   Mica's window has the keyboard (keyboard-shortcuts-inhibit).
//
// Owned by its mica_output.

struct mica_nested;
struct mica_output;

struct mica_nested *mica_nested_create(struct mica_output *output);
void mica_nested_destroy(struct mica_nested *nested);

// The host asks for a new window size (in its units).
void mica_nested_resize(struct mica_nested *nested, int width, int height);

// Pixels of our buffer per unit of the host window: the nested backend reports
// the pointer in buffer pixels.
double mica_nested_pointer_scale_x(const struct mica_nested *nested);
double mica_nested_pointer_scale_y(const struct mica_nested *nested);

#endif
