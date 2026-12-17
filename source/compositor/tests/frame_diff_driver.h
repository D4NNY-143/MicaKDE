// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later
#ifndef MICA_FRAME_DIFF_DRIVER_H
#define MICA_FRAME_DIFF_DRIVER_H

#include "scene/frame.h"

void mica_test_diff(struct mica_output_frame *frame);
unsigned mica_test_forgotten(void);
struct wlr_surface *mica_test_surface(void);

#endif
