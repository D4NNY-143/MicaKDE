// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_SCENE_CAPTURE_H
#define MICA_SCENE_CAPTURE_H

// Capturing a window's image (Alt+Tab previews, and later sharing a window):
// our renderer draws it alone, without what lies above or below it, even when
// covered or minimized. Owned by the window, which destroys it with itself.

#include <stdbool.h>
#include <time.h>
#include <wayland-server-protocol.h>

struct wl_event_loop;
struct wlr_buffer;
struct wlr_ext_image_copy_capture_frame_v1;
struct mica_server;
struct mica_node;
struct mica_renderer;
struct mica_scene;
struct mica_view;
struct mica_window_capture;
struct wlr_allocator;
struct wlr_ext_image_capture_source_v1;
struct wlr_output;

// `source`: the window's tree; `view` gives its frame.
struct mica_window_capture *mica_window_capture_create(struct mica_scene *scene, struct mica_node *source,
    struct mica_view *view, struct mica_renderer *renderer, struct wlr_allocator *allocator);
void mica_window_capture_destroy(struct mica_window_capture *capture);

// The source, with sizes and formats kept up to date with the window.
struct wlr_ext_image_capture_source_v1 *mica_window_capture_source(struct mica_window_capture *capture);
// Whether `source` is this window's (no update, unlike the above).
bool mica_window_capture_has_source(const struct mica_window_capture *capture,
    const struct wlr_ext_image_capture_source_v1 *source);

// Mica owns the output source so SHM completion can be deferred. Protocol
// session/frame objects, DMA-BUF copies, and cursor metadata remain wlroots'.
void mica_output_capture_manager_create(struct mica_server *server);
// The output of one of those sources; NULL for any other source.
struct wlr_output *mica_output_capture_source_output(struct wlr_ext_image_capture_source_v1 *source);
void mica_capture_copy_frame(struct wlr_ext_image_capture_source_v1 *source,
    struct wlr_ext_image_copy_capture_frame_v1 *frame, struct wlr_buffer *buffer,
    struct mica_renderer *renderer, struct wl_event_loop *loop,
    enum wl_output_transform transform, const struct timespec *when);

#endif
