// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_RENDER_RENDERER_H
#define MICA_RENDER_RENDERER_H

// Mica's renderer (docs/renderer.md §6-7): everything drawn goes through
// here, on a Vulkan 1.4 device of our own.
//
// To wlroots it presents itself as a wlr_renderer. So what wlroots draws on
// its own uses our pixels and our device too: the hardware cursor, output
// captures (screencopy, ext-image-copy-capture), uploads of app buffers.
// There is no second renderer.
//
// Who owns what:
// - mica_vulkan (device, formats) is created by the server and destroyed
//   last, after the renderer;
// - mica_renderer belongs to wlroots: born with mica_renderer_create, it
//   dies with wlr_renderer_destroy(mica_renderer_wlr(r));
// - a mica_pass is open from mica_renderer_begin_pass to mica_pass_submit,
//   which ends it: the caller must not use it again. The object itself
//   belongs to the renderer, which keeps it for the next drawing;
// - textures are created and destroyed by wlroots (wlr_texture_from_buffer,
//   wlr_texture_destroy); their Vulkan resources go away when the GPU is
//   done with them.

#include <pixman.h>
#include <stdbool.h>
#include <stdint.h>
#include <wayland-server-protocol.h>
#include <wlr/render/wlr_renderer.h>
#include <wlr/util/box.h>

struct mica_vulkan;
struct mica_renderer;
struct mica_pass;
struct wlr_allocator;
struct wlr_buffer;
struct wlr_drm_format_set;
struct wlr_drm_syncobj_timeline;
struct wlr_texture;
struct wl_display;

// ------------------------------------------------------------- device --

// backend_drm_fd: the backend's DRM device (-1 if it has none, such as
// headless): the matching GPU is chosen. NULL on failure; device_lost reports
// VK_ERROR_DEVICE_LOST even when the context was already destroyed.
struct mica_vulkan *mica_vulkan_create(int backend_drm_fd, bool *device_lost);
void mica_vulkan_destroy(struct mica_vulkan *vk);
void mica_vulkan_set_display(struct mica_vulkan *vk, struct wl_display *display);
bool mica_vulkan_device_lost(const struct mica_vulkan *vk);
bool mica_vulkan_terminal_failure(const struct mica_vulkan *vk);
void mica_vulkan_abort(struct mica_vulkan *vk, const char *operation);
// The render node of the same GPU, opened by the device: the allocator and the
// syncobj timelines need it.
int mica_vulkan_render_fd(const struct mica_vulkan *vk);
bool mica_vulkan_exports_buffers(const struct mica_vulkan *vk);
// Venus clients must allocate on the Vulkan device too: OpenGL through Zink.
// Configure the environment inherited by children, preserving user overrides.
bool mica_vulkan_configure_clients(const struct mica_vulkan *vk);

// Vulkan-owned DMA-BUFs avoid importing virgl GBM resources into Venus.
// Destroy before the Vulkan device, with wlr_allocator_destroy().
struct wlr_allocator *mica_vulkan_allocator_create(struct mica_vulkan *vk);

// Allocator of output buffers (docs/renderer.md §7.2): GBM on the render node,
// buffers exported as dmabufs with an explicit modifier, fit for both Vulkan
// drawing and scanout. Destroyed with wlr_allocator_destroy(). Doesn't close
// render_fd.
struct wlr_allocator *mica_gbm_allocator_create(int render_fd);

// Separate allocator for the optional cursor-only swapchain on DRM outputs.
// It never allocates scanout/capture buffers and refuses non-renderable BOs.
struct wlr_allocator *mica_gbm_cursor_allocator_create(int render_fd, struct mica_renderer *renderer);

// Check the *actual* Vulkan DMA-BUF import/color attachment, not only the
// GBM flags. A successful probe caches the target for later render passes.
bool mica_renderer_validate_target(struct mica_renderer *renderer, struct wlr_buffer *buffer);

// ----------------------------------------------------------- renderer --

struct mica_renderer *mica_renderer_create(struct mica_vulkan *vk);
struct wlr_renderer *mica_renderer_wlr(struct mica_renderer *renderer);
int mica_renderer_render_fd(const struct mica_renderer *renderer);

// The dmabuf formats (and modifiers) that can be drawn on, and those that can
// be read as textures.
const struct wlr_drm_format_set *mica_renderer_render_formats(const struct mica_renderer *renderer);
const struct wlr_drm_format_set *mica_renderer_texture_formats(const struct mica_renderer *renderer);

// The renderer's syncobj timeline (linux-drm-syncobj-v1, §7.3): every drawing
// signals a point of it when the GPU has finished. These are the release
// points of app buffers. NULL if the kernel doesn't support it.
struct wlr_drm_syncobj_timeline *mica_renderer_sync_timeline(const struct mica_renderer *renderer);

// The last point of the Vulkan timeline the GPU has finished.
uint64_t mica_renderer_completed(struct mica_renderer *renderer);

// When the GPU started and finished a drawing (§4.3). With calibrated
// timestamps the times are on CLOCK_MONOTONIC (absolute); otherwise only the
// duration counts (end_ns).
struct mica_gpu_timing {
    int64_t start_ns;
    int64_t end_ns;
    bool absolute;
};
// true if the drawing (slot, point) has finished and the measurement is still
// there.
bool mica_renderer_read_timing(struct mica_renderer *renderer, int slot, uint64_t point, struct mica_gpu_timing *out);

// The texture is ours and its format has no alpha (an opaque buffer).
bool mica_texture_is_opaque(struct wlr_texture *texture);
// The texture has something to draw: false only for one of ours whose first
// content is still being uploaded over several frames.
bool mica_texture_shown(struct wlr_texture *texture);
// Changes when a deferred upload switches the texture to its new image: the
// texture's whole area must be drawn again then (0 for others).
uint64_t mica_texture_content(struct wlr_texture *texture);

// Shared-memory uploads (docs/memory-allocation-policy.md, point 6). An
// upload that doesn't fit in the upload staging budget is copied over the
// next frames: mica_renderer_continue_uploads, at the start of every output
// frame, copies the next pieces, oldest upload first.
struct mica_upload_progress {
    int pending; // uploads still waiting for pieces
    int completed; // uploads finished now: their textures show the new image
};
struct mica_upload_progress mica_renderer_continue_uploads(struct mica_renderer *renderer);
struct mica_upload_stats {
    int chunks, chunks_peak; // upload staging chunks allocated, now and at most
    int chunks_max; // the budget, in chunks of the same size
    uint64_t in_place, deferred, replaced, completed, abandoned, pieces;
    uint64_t rejected; // client buffers refused for their size
};
struct mica_upload_stats mica_renderer_upload_stats(const struct mica_renderer *renderer);
// A client buffer refused for its size (a shm buffer above the device's image
// limit, a dmabuf above its format's), kept until the commit that brought it
// asks: mica_renderer_take_extent_rejection says so once, and the caller
// logs it once per client.
struct mica_extent_rejection {
    const struct wlr_buffer *buffer; // only compared, never used
    int width, height;
    uint32_t max_width, max_height;
    bool dmabuf;
};
bool mica_renderer_take_extent_rejection(struct wlr_renderer *renderer, const struct wlr_buffer *buffer,
    struct mica_extent_rejection *out);

// Deferred SHM capture from buffers produced on this renderer's queue. Sources
// must be compositor-owned render targets, never directly scanned-out clients.
// Up to four requests / 128 MiB are retained. NULL means not queued; otherwise
// done runs once on the Wayland loop after full pixels, or failure.
// mica_readback_cancel releases ownership without calling done;
// mica_renderer_cancel_readbacks (lock, teardown) calls each done with false.
// All functions run on that same loop.
struct mica_readback;
struct wl_event_loop;
struct mica_readback *mica_renderer_readback(struct mica_renderer *renderer, struct wl_event_loop *loop,
    struct wlr_buffer *src, struct wlr_buffer *dst, void (*done)(void *, bool), void *data);
void mica_readback_cancel(struct mica_readback *readback);
void mica_renderer_cancel_readbacks(struct mica_renderer *renderer);
struct mica_readback_stats {
    size_t pending, bytes;
    uint64_t completed, cancelled, failed, rejected, submitted;
};
struct mica_readback_stats mica_renderer_readback_stats(const struct mica_renderer *renderer);

// ------------------------------------------------------------- drawing --

// Starts drawing on `buffer` (a dmabuf in one of the drawing formats). NULL if
// it can't.
struct mica_pass *mica_renderer_begin_pass(struct mica_renderer *renderer, struct wlr_buffer *buffer);

struct wlr_render_pass *mica_pass_wlr(struct mica_pass *pass);

struct mica_texture_draw {
    struct wlr_texture *texture; // ours; others are ignored
    struct wlr_fbox src; // in texture pixels; empty: all of it
    struct wlr_box dst; // in target pixels
    enum wl_output_transform transform; // applied to the texture
    float alpha;
    bool linear; // bilinear filter (bicubic when magnifying); false: 1:1 copy
    bool blend;
    const pixman_region32_t *clip; // in target pixels; NULL: none
    // Explicit sync (linux-drm-syncobj-v1): the point to wait for before
    // reading the texture, instead of the dmabuf's implicit fence.
    struct wlr_drm_syncobj_timeline *wait_timeline;
    uint64_t wait_point;
    // Rounded clip (§8.1), in target pixels: radius 0 or an empty rectangle,
    // no clip.
    struct wlr_box shape_rect;
    float shape_radius;
};
void mica_pass_add_texture(struct mica_pass *pass, const struct mica_texture_draw *draw);

// Color as in wlroots: sRGB, premultiplied. shape_rect can be NULL.
void mica_pass_add_rect(struct mica_pass *pass, const struct wlr_box *box, const struct wlr_render_color *color,
    const pixman_region32_t *clip, bool blend, const struct wlr_box *shape_rect, float shape_radius);

// Shadow of a rounded rectangle (§8.2) inside `box`: cast by `caster`, not
// drawn under `window`. Premultiplied sRGB color.
void mica_pass_add_shadow(struct mica_pass *pass, const struct wlr_box *box, const struct wlr_box *caster,
    const struct wlr_box *window, float radius, float sigma, const struct wlr_render_color *color,
    const pixman_region32_t *clip);

// Live blur (§8.3) under a panel: reads what has already been drawn behind
// `region` (target pixels, clip included), blurs it (dual Kawase) and draws it
// dithered. The shape comes from the alpha of `panel`, the surface that goes
// on top (added afterwards, as usual). `strength`: the width of the passes, in
// pixels; `tint`: Mica's acrylic recipe with this tint (premultiplied sRGB),
// or NULL for the plain blur a client asked for. Nothing happens if the target
// can't be read.
// With a tint, `saturation` is the acrylic's (Mica's: 1.25). glass: the
// panel is glass wherever it is at least 4% opaque, not from half.
void mica_pass_add_blur(struct mica_pass *pass, const struct mica_texture_draw *panel,
    const pixman_region32_t *region, float strength, const struct wlr_render_color *tint, float saturation,
    bool glass);

// How far around a zone the blur reads, in pixels.
int mica_blur_reach(float strength);

// The output's color filter (night light, color filters): a 3x3 matrix by
// rows, in linear space, applied to everything drawn. NULL: none.
void mica_pass_set_color_filter(struct mica_pass *pass, const float *matrix);

// Measures the GPU times of this drawing (mica_renderer_read_timing).
void mica_pass_measure(struct mica_pass *pass);

// When the work is done, also signals this point (for wlroots, such as a
// capture with explicit sync).
void mica_pass_signal_on_done(struct mica_pass *pass, struct wlr_drm_syncobj_timeline *timeline, uint64_t point);

// Submits the drawing and ends the pass, whose locks and references are
// dropped even when it fails. In the result: the renderer timeline point, the
// measurement slot (-1: not measured) and the syncobj timeline point signaled
// at the end (0 if none): the release of the app buffers this drawing read.
struct mica_pass_result {
    uint64_t point;
    int timing_slot;
    uint64_t sync_point;
};
bool mica_pass_submit(struct mica_pass *pass, struct mica_pass_result *result);

#endif
