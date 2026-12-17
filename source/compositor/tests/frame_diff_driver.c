// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

// Exercise the real, private CPU diff without creating a compositor or GPU.
// Function sections let the linker discard the unrelated rendering paths.
#ifndef MICA_FRAME_SOURCE
#define MICA_FRAME_SOURCE "../src/scene/frame.c"
#endif
#include MICA_FRAME_SOURCE
#include "frame_diff_driver.h"

static unsigned forgotten;

void mica_surface_forget(struct wlr_surface *surface, struct wlr_output *output)
{
    (void)surface;
    (void)output;
    ++forgotten;
}

void mica_test_diff(struct mica_output_frame *frame)
{
    diff_with_last(frame);
}

unsigned mica_test_forgotten(void)
{
    return forgotten;
}

struct wlr_surface *mica_test_surface(void)
{
    static struct wlr_surface surface;
    return &surface;
}
