// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_VIEW_H
#define MICA_VIEW_H

// A window: of a Wayland app (xdg-shell) or an X11 one (Xwayland). Everything
// Mica does with windows (animations, snap, taskbar, Alt+Tab) goes through
// here; the few things that depend on the kind are in the "to the app"
// functions (view.c for Wayland, xwayland.c for X11).
//
// Windows are in mica_server.views in order of recent use: the first is the
// active one. A window is born with its surface and dies with it; the list
// holds it only while it's "mapped" (visible to the user).

#include <stdbool.h>
#include <stdint.h>
#include <sys/types.h>
#include <wayland-server-core.h>
#include <wlr/util/box.h>

#include "motion.h"
#include "snap.h"

struct mica_decoration;
struct mica_output;
struct mica_server;
struct mica_surface_node;
struct mica_tree;
struct mica_window_capture;
struct wlr_ext_foreign_toplevel_handle_v1;
struct wlr_ext_image_capture_source_v1;
struct wlr_foreign_toplevel_handle_v1;
struct wlr_surface;
struct wlr_xdg_toplevel;
struct wlr_xdg_toplevel_decoration_v1;
struct wlr_xwayland_surface;

// Who owns a scene tree (its mica_node.data): a window or a shell piece. It's
// the first field of their structs, so the result of mica_scene_at leads back
// to them.
enum mica_owner_kind {
    MICA_OWNER_VIEW,
    MICA_OWNER_LAYER, // struct mica_layer_surface (layer.h)
};

struct mica_owner {
    enum mica_owner_kind kind;
};

// Taskbars that can show a window's button: one per output.
#define MICA_TASKBAR_BUTTONS 8

struct mica_view {
    struct mica_owner owner; // first field: the tree's mica_node.data
    struct wl_list link; // mica_server.views, while mapped
    struct mica_server *server;
    struct wlr_xdg_toplevel *xdg; // one of the two
    struct wlr_xwayland_surface *x11;
    // The tree's origin: the surface's (not the geometry's, which can have a
    // shadow margin).
    struct mica_tree *tree;
    struct mica_surface_node *surface_node;

    bool mapped;
    // Its process is a system prompt program, unsandboxed (set at map,
    // mica_view_is_system_prompt): the name alone gives no special place.
    bool prompt_program;
    bool attention;
    bool x11_urgent;
    struct mica_output *taskbar_output;
    bool activated; // the active window (keyboard)
    bool maximized;
    bool fullscreen;
    bool minimized;
    // When Mica last restored it in fullscreen (CLOCK_MONOTONIC ns, 0: not
    // since its last restore): an X11 client's minimize request just after
    // is its stale state (xwayland.c).
    int64_t restored_fullscreen_ns;
    struct mica_snap snap; // where it is, if snapped (snap.h)
    // Snap group, like Windows 11: the windows arranged together with Snap
    // Assist; the taskbar shows them and brings them forward together. 0:
    // none. A window leaves by being moved away (or closed).
    uint32_t snap_group;
    // Virtual desktops (workspace.c): the window's, or all.
    int workspace;
    bool sticky;
    uint64_t map_serial; // opening order, for the taskbar
    struct wlr_box restore; // position and size before maximizing or snapping
    // The output it was moved away from because it was unplugged (empty: none)
    // and where it was there: when the output comes back, so does the window.
    char home_output[64];
    int home_x;
    int home_y;
    // Its taskbar buttons: one per taskbar (one per output), each in that
    // taskbar's surface coordinates (mica_view_minimize_target).
    struct {
        struct wlr_surface *surface;
        struct wlr_box box;
    } taskbar_buttons[MICA_TASKBAR_BUTTONS];

    // How the taskbar sees and commands this window (foreign-toplevel). It
    // exists only while the window is mapped, on any desktop.
    struct wlr_foreign_toplevel_handle_v1 *handle;
    // The same window in the ext-foreign-toplevel-list protocol: it has a
    // unique identifier and is used to capture its image (Alt+Tab). It exists
    // while the window is mapped.
    struct wlr_ext_foreign_toplevel_handle_v1 *ext_handle;
    // To capture its image (Alt+Tab previews): our renderer draws it alone.
    struct mica_window_capture *capture;
    // Mica's title bar (decoration.h), if the window uses it, and the app's
    // xdg-decoration request.
    struct mica_decoration *decoration;
    struct wlr_xdg_toplevel_decoration_v1 *xdg_decoration;

    // Open animation.
    bool animating;
    bool close_animated; // close snapshot already taken
    struct mica_tween open_tween;
    int open_frames;
    double target_x;
    double target_y;

    // X11: logical size asked of the app (0: its own), last geometry sent and
    // the one the app asked for before appearing (these two in root pixels).
    double x11_width;
    double x11_height;
    struct wlr_box x11_sent;
    struct wlr_box x11_initial;
    double x11_initial_density; // that of the output it opened on, for x11_initial
    // X11 pixels per logical unit: the scale of its output, where the root
    // is in pixels (x11_root.h, docs/renderer.md §3.9).
    double x11_density;
    // Wine's private X11 style reports window mode changes that some games
    // do not mirror to _NET_WM_STATE_FULLSCREEN (e.g. fullscreen popup -> captioned).
    uint32_t x11_wine_style;
    unsigned int x11_wine_style_cookie;
    bool x11_wine_style_known;
    bool x11_wine_style_pending;
    bool x11_wine_style_dirty;
    // Only a fullscreen exit initiated by a Wine style change arms re-entry.
    bool x11_wine_restore_fullscreen;
    // The _NET_WM_STATE the app set before mapping, read at its MapRequest.
    unsigned int x11_initial_state_cookie;
    bool x11_initial_state_pending;
    bool x11_start_fullscreen;
    bool x11_start_maximized;

    struct wl_listener map_request; // X11
    struct wl_listener map;
    struct wl_listener unmap;
    struct wl_listener commit;
    struct wl_listener client_commit;
    struct wl_listener destroy;
    struct wl_listener request_move;
    struct wl_listener request_resize;
    struct wl_listener request_maximize;
    struct wl_listener request_fullscreen;
    struct wl_listener request_minimize;
    struct wl_listener request_window_menu;
    struct wl_listener set_title;
    struct wl_listener set_app_id;
    struct wl_listener set_parent;
    struct wl_listener new_popup;
    struct wl_listener decoration_mode;
    struct wl_listener decoration_destroy;
    // X11 only.
    struct wl_listener associate;
    struct wl_listener dissociate;
    struct wl_listener request_configure;
    struct wl_listener request_activate;
    struct wl_listener set_hints;
    struct wl_listener set_decorations;
    struct wl_listener set_override_redirect;
    struct wl_listener request_below;
    struct wl_listener request_skip_taskbar;
    // The taskbar's requests through the handle.
    struct wl_listener handle_activate;
    struct wl_listener handle_close;
    struct wl_listener handle_maximize;
    struct wl_listener handle_minimize;
    struct wl_listener handle_fullscreen;
    struct wl_listener handle_rectangle;
};

// The Wayland window protocols (xdg-shell, xdg-decoration, foreign-toplevel,
// xdg-activation) and the mica_server.views list.
void mica_views_init(struct mica_server *server);
void mica_views_finish(struct mica_server *server);
// Revoke existing window capture sources before hiding the desktop on lock.
void mica_views_revoke_capture_on_lock(struct mica_server *server);

// The active window (the one with the keyboard), or NULL.
struct mica_view *mica_views_focused(struct mica_server *server);
// A visible system dialog waiting for an answer, or NULL.
struct mica_view *mica_views_system_prompt(struct mica_server *server);

// -------------------------------------------------------------- geometry --

// The visible part, relative to the surface origin (Wayland apps can draw a
// shadow margin around it), Mica's bar included.
struct wlr_box mica_view_geometry(const struct mica_view *view);
// The window's visible frame (Mica's bar included), in global logical
// coordinates.
struct wlr_box mica_view_frame_box(struct mica_view *view);
// The output under the window's center, or the cursor's.
struct mica_output *mica_view_output(struct mica_view *view);
void mica_view_update_taskbar_output(struct mica_view *view);
void mica_view_set_attention(struct mica_view *view, bool on);
// Where it "goes" when minimized: its taskbar button.
struct wlr_box mica_view_minimize_target(struct mica_view *view);
// Where it returns when leaving maximized or fullscreen.
struct wlr_box mica_view_restore_box(struct mica_view *view);
// Height of Mica's title bar (logical), 0 if the window has none or is
// fullscreen.
int mica_view_title_bar_height(const struct mica_view *view);

// ---------------------------------------------------------------- states --

// animate: false when the window leaves maximized because it's being dragged
// (it already follows the cursor).
void mica_view_set_maximized(struct mica_view *view, bool on, bool animate);
// Like Windows 11: the window's current image morphs into the frame `to` it is
// about to take (maximize, snap and back), with corners if that frame has
// them. Call it before changing the window's state.
void mica_view_morph(struct mica_view *view, struct wlr_box to, bool corners);
void mica_view_set_fullscreen(struct mica_view *view, bool on);
// Like Windows: the window disappears, goes to the end of the Alt+Tab order
// and the keyboard moves to the next one.
void mica_view_set_minimized(struct mica_view *view, bool on);
// End of the restore animation: the real window shows again.
void mica_view_finish_restore(struct mica_view *view);
void mica_view_set_activated(struct mica_view *view, bool on); // for the app and for the taskbar
// Maximized, snapped or fullscreen: realigns it to its output.
void mica_view_keep_in_place(struct mica_view *view);
void mica_view_finish_open_animation(struct mica_view *view);
// The open animations at `now_ms` (the frame's time), retired at `wall_ms`:
// true while some remain.
bool mica_views_tick(struct mica_server *server, double now_ms, double wall_ms);
// Rounded corners and shadow (docs/renderer.md §8), like Windows 11: not when
// maximized, fullscreen or snapped, nor for apps that draw their own shadow
// and borders (margins outside the geometry, such as GTK).
void mica_view_update_shape(struct mica_view *view);
// Creates or removes Mica's bar as the window asks, or realigns it to the
// window.
void mica_view_update_decoration(struct mica_view *view);
void mica_view_refresh_decoration(struct mica_view *view);
// Off for windows that skip the taskbar (_NET_WM_STATE_SKIP_TASKBAR).
void mica_view_show_in_taskbar(struct mica_view *view, bool on);

// ------------------------------------------------------------ to the app --

struct wlr_surface *mica_view_surface(const struct mica_view *view); // NULL until X11 is associated
bool mica_view_configurable(const struct mica_view *view); // can already receive sizes and states
const char *mica_view_title(const struct mica_view *view); // never NULL
const char *mica_view_app_id(const struct mica_view *view); // never NULL (X11: the class)
// A system dialog waiting for an answer (keyring, administrator password,
// GnuPG PIN): it stays above normal windows.
bool mica_view_is_system_prompt(const struct mica_view *view);
// An X11 window that asked to stay below the others (_NET_WM_STATE_BELOW, such
// as the black backdrop Wine puts under a fullscreen game).
bool mica_view_stays_below(const struct mica_view *view);
// It goes back to the bottom of its layer, if it stays below.
void mica_view_keep_below(struct mica_view *view);
// Keep mapped XDG/XWayland transient descendants above a focused parent.
void mica_views_raise_transients(struct mica_view *view);
// Whether a mapped XDG/X11 transient belongs to an ancestor, even across layers.
bool mica_view_is_transient_of(struct mica_view *view, struct mica_view *ancestor);
// Reconcile transient scene layers after fullscreen visual stacking changes.
void mica_views_sync_transient_layers(struct mica_server *server);
bool mica_view_resizable(const struct mica_view *view); // not if min = max
pid_t mica_view_pid(const struct mica_view *view); // the process (for "End task")
// Size of the whole frame (bar included); 0x0: the app chooses.
void mica_view_configure_size(struct mica_view *view, int width, int height);
void mica_view_send_maximized(struct mica_view *view, bool on);
void mica_view_send_tiled(struct mica_view *view, uint32_t edges);
void mica_view_close(struct mica_view *view);
// X11: apps must know where the window is on screen (to place their own
// menus). Called on every frame.
void mica_view_sync_x11(struct mica_view *view);

// ------------------------------------------------------- outputs and scene --

// An output's usable area changed: the maximized and snapped windows on it are
// rearranged.
void mica_views_usable_changed(struct mica_server *server, struct mica_output *output);
// A visible fullscreen app on that output (VRR "games").
bool mica_views_fullscreen_on(struct mica_server *server, struct mica_output *output);
// Outputs plugged and unplugged: the windows of an output that goes away move
// to another, and come back when it does. "later": after everything has
// settled (an output that goes away leaves the layout before being destroyed),
// on the next loop iteration.
void mica_views_check_outputs_later(struct mica_server *server);
void mica_views_check_outputs(struct mica_server *server);

// --------------------------------------------- for view.c and xwayland.c --

// The common life cycle: map, unmap, commit (view.c).
void mica_view_init(struct mica_view *view, struct mica_server *server);
void mica_view_mapped(struct mica_view *view);
void mica_view_unmapped(struct mica_view *view);
void mica_view_committed(struct mica_view *view);
void mica_view_destroy(struct mica_view *view);
void mica_view_title_changed(struct mica_view *view);
void mica_views_refresh_decoration_text(struct mica_server *server);
void mica_views_refresh_decoration_icons(struct mica_server *server);
void mica_view_app_id_changed(struct mica_view *view);
void mica_view_parent_changed(struct mica_view *view);
// X11 apps (xwayland.c).
void mica_xwayland_init(struct mica_server *server);
void mica_xwayland_finish(struct mica_server *server);
void mica_xwayland_sync(struct mica_server *server); // on every frame: X11 apps know where they are
void mica_xwayland_reload_cursor(struct mica_server *server);

#endif
