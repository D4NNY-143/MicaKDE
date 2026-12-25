// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "server.h"

#include "alloc/alloc.h"
#include "a11y.h"
#include "capture_watch.h"
#include "client_policy.h"
#include "bluetooth.h"
#include "updates.h"
#include "brightness.h"
#include "command.h"
#include "config.h"
#include "error_screen.h"
#include "input.h"
#include "interact.h"
#include "layer.h"
#include "listen.h"
#include "lock.h"
#include "lock_state.h"
#include "motion.h"
#include "output.h"
#include "output_manager.h"
#include "path_security.h"
#include "polkit.h"
#include "render/renderer.h"
#include "scene/effects.h"
#include "scene/frame.h"
#include "scene/scene.h"
#include "session.h"
#include "snap.h"
#include "snapshot.h"
#include "supervisor_child.h"
#include "switcher.h"
#include "text.h"
#include "icons.h"
#include "incident.h"
#include "util.h"
#include "view.h"
#include "workspace.h"

#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <wlr/backend.h>
#include <wlr/backend/multi.h>
#include <wlr/backend/wayland.h>
#include <wlr/config.h>
#include <wlr/render/allocator.h>
#include <wlr/render/wlr_renderer.h>
#include <wlr/types/wlr_compositor.h>
#include <wlr/types/wlr_cursor.h>
#include <wlr/types/wlr_data_control_v1.h>
#include <wlr/types/wlr_data_device.h>
#include <wlr/types/wlr_ext_data_control_v1.h>
#include <wlr/types/wlr_fractional_scale_v1.h>
#include <wlr/types/wlr_linux_dmabuf_v1.h>
#include <wlr/types/wlr_linux_drm_syncobj_v1.h>
#include <wlr/types/wlr_output_layout.h>
#include <wlr/types/wlr_presentation_time.h>
#include <wlr/types/wlr_primary_selection_v1.h>
#include <wlr/types/wlr_screencopy_v1.h>
#include <wlr/types/wlr_single_pixel_buffer_v1.h>
#include <wlr/types/wlr_subcompositor.h>
#include <wlr/types/wlr_tearing_control_v1.h>
#include <wlr/types/wlr_viewporter.h>
#include <wlr/types/wlr_xcursor_manager.h>
#include <wlr/types/wlr_xdg_output_v1.h>
#include <wlr/util/log.h>
#if WLR_HAS_X11_BACKEND
#include <wlr/backend/x11.h>
#endif
#if WLR_HAS_XWAYLAND
#include <wlr/xwayland.h>
#endif

static int handle_terminate(int signal, void *data)
{
    wl_display_terminate(data);
    return 0;
}

// For damage debugging: `kill -USR1` redraws everything from scratch. If the
// image changes, the damage had left stale pixels.
static int handle_redraw_all(int signal, void *data)
{
    struct mica_server *server = data;
    struct mica_output *output;
    wl_list_for_each (output, &server->outputs, link) {
        mica_output_frame_reset_damage(output->frame);
    }
    return 0;
}

static void find_windowed(struct wlr_backend *child, void *data)
{
    bool windowed = wlr_backend_is_wl(child);
#if WLR_HAS_X11_BACKEND
    windowed = windowed || wlr_backend_is_x11(child);
#endif
    if (windowed) {
        *(bool *)data = true;
    }
}

static void handle_new_output(struct wl_listener *listener, void *data)
{
    struct mica_server *server = wl_container_of(listener, server, new_output);
    mica_output_create(server, data);
}

static void rebase_pointer(void *data)
{
    mica_interact_rebase(data);
}

// Every change (output plugged, moved, new mode) is reported to configuration
// programs.
static void handle_layout_change(struct wl_listener *listener, void *data)
{
    struct mica_server *server = wl_container_of(listener, server, layout_change);
    mica_output_manager_update(server);
    mica_lock_update_layout(server->lock);
    mica_views_check_outputs_later(server);
    if (server->lid_closed) {
        mica_output_manager_schedule_lid_update(server);
    }
}

// The frame loop must wake at the right moment even with the CPU busy (a
// build, a game): realtime scheduling, at low priority, for the main thread,
// like KWin. What Mica launches (shell, apps) doesn't inherit it. Needs
// RLIMIT_RTPRIO or CAP_SYS_NICE; MICA_REALTIME=0 turns it off.
// MICA_DEBUG_ANIMATION=1 (motion.h).
static void log_animation(const char *line)
{
    wlr_log(WLR_INFO, "animation: %s", line);
}

static void make_realtime(void)
{
    if (mica_env_off("MICA_REALTIME")) {
        return;
    }
    struct sched_param param = { .sched_priority = mica_min(10, sched_get_priority_max(SCHED_RR)) };
    if (sched_setscheduler(0, SCHED_RR | SCHED_RESET_ON_FORK, &param) == 0) {
        wlr_log(WLR_INFO, "Main thread is realtime (SCHED_RR, priority %d)", param.sched_priority);
    } else {
        wlr_log(WLR_INFO, "No realtime scheduling (%s): frames may be late under load", strerror(errno));
    }
}

// Display, backend, renderer and scene; false if something essential is
// missing (the reason is in the log).
static bool init(struct mica_server *server)
{
    // mica.conf with the English names, if it still has the old Italian ones.
    mica_config_migrate();
    wl_list_init(&server->outputs);
    wl_list_init(&server->new_output.link);
    wl_list_init(&server->layout_change.link);
    mica_child_init(&server->shell, "Shell", SIGKILL, -1);
    // SIGTERM, not SIGKILL: the agent unregisters from polkitd before
    // exiting. Exit code 2: another agent already owns this session.
    mica_child_init(&server->polkit_agent, "Polkit agent", SIGTERM, 2);
    // SIGTERM: the daemon cancels its pairings before exiting. Exit code 2:
    // another instance already owns org.mica.Bluetooth.
    mica_child_init(&server->bluetooth, "Bluetooth", SIGTERM, 2);
    // Exit code 2: another instance already owns org.mica.Updates.
    mica_child_init(&server->updates, "Updates", SIGTERM, 2);
    mica_snapshots_init(server);
    server->interaction = mica_interaction_create();
    server->switcher = mica_switcher_create();
    server->snapping = mica_snapping_create();
    // Mica's accent until the shell sends the user's (Theme.qml's default).
    server->accent = (struct wlr_render_color) { 0x5b / 255.0f, 0x8c / 255.0f, 1.0f, 1.0f };
    server->vrr_mode = 1;
    server->display = wl_display_create();
    server->loop = wl_display_get_event_loop(server->display);
    struct wl_display *display = server->display;
    // Before any global exists: sandboxed clients and Xwayland must never
    // see a privileged one, not even briefly.
    mica_client_policy_init(server);

    // Picks the backend by itself: DRM/KMS from a VT, or a Wayland window when
    // launched inside another session (such as KDE) for testing.
    server->backend = wlr_backend_autocreate(server->loop, &server->session);
    if (!server->backend) {
        wlr_log(WLR_ERROR, "Can't create the backend");
        return false;
    }
    wlr_multi_for_each_backend(server->backend, find_windowed, &server->nested);

    // Mica's renderer (docs/renderer.md): Vulkan 1.4 only, on the device of
    // the GPU driving the outputs. Without it Mica doesn't start and the log
    // says why.
    server->vulkan = mica_vulkan_create(wlr_backend_get_drm_fd(server->backend), &server->init_device_lost);
    if (server->vulkan) {
        mica_vulkan_set_display(server->vulkan, display);
        server->renderer = mica_renderer_create(server->vulkan);
    }
    if (!server->renderer) {
        wlr_log(WLR_ERROR, "Mica needs a GPU with Vulkan 1.4 and dmabuf support: can't draw");
        server->unsupported_gpu = !server->init_device_lost && !mica_vulkan_device_lost(server->vulkan);
        if (server->unsupported_gpu) {
            mica_error_screen_no_vulkan(wlr_backend_get_drm_fd(server->backend));
        }
        return false;
    }
    server->wlr_renderer = mica_renderer_wlr(server->renderer);
    bool vulkan_buffers = mica_vulkan_exports_buffers(server->vulkan);
    server->allocator = vulkan_buffers ? mica_vulkan_allocator_create(server->vulkan)
        : mica_gbm_allocator_create(mica_vulkan_render_fd(server->vulkan));
    if (!server->allocator) {
        wlr_log(WLR_ERROR, "Can't create the buffer allocator (%s)", vulkan_buffers ? "Vulkan" : "GBM");
        return false;
    }
    // Optional optimization: keep the normal allocator even if cursor-only
    // GBM allocations are unavailable. One allocator for all DRM outputs;
    // swapchains themselves are per-output and hotplug-safe.
    // Venus must not fall back to importing virgl GBM cursor buffers either.
    if (!vulkan_buffers) {
        server->cursor_allocator = mica_gbm_cursor_allocator_create(mica_vulkan_render_fd(server->vulkan),
            server->renderer);
    }
    wlr_renderer_init_wl_shm(server->wlr_renderer, display);
    // GPU buffers shared with apps, without copies: the formats are those our
    // device can read.
    struct wlr_linux_dmabuf_v1 *dmabuf = wlr_linux_dmabuf_v1_create_with_renderer(display, 4, server->wlr_renderer);
    // Explicit sync (§7.3): apps say when the buffer is ready and we say when
    // we're done reading it, with kernel timelines instead of the dmabufs'
    // implicit fences. Vulkan (Mesa, NVIDIA) and games use it.
    // WLR_RENDER_NO_EXPLICIT_SYNC=1 turns it off, as in the rest of wlroots.
    if (server->wlr_renderer->features.timeline && !mica_env_flag("WLR_RENDER_NO_EXPLICIT_SYNC")
        && wlr_linux_drm_syncobj_manager_v1_create(display, 1, mica_vulkan_render_fd(server->vulkan))) {
        wlr_log(WLR_INFO, "Explicit sync with apps (linux-drm-syncobj-v1) enabled");
    }

    // Basic protocols almost every modern application expects. With the
    // renderer, wlroots uploads app buffers to our textures on every commit
    // (only the changed part).
    server->compositor = MICA_MUST(wlr_compositor_create(display, 6, server->wlr_renderer));
    mica_ready_init(&server->ready, server->compositor);
    MICA_MUST(wlr_subcompositor_create(display));
    MICA_MUST(wlr_data_device_manager_create(display));
    MICA_MUST(wlr_primary_selection_v1_device_manager_create(display));
    MICA_MUST(wlr_data_control_manager_v1_create(display));
    // The clipboard for those without a window: the shell's clipboard history
    // (Win+V) and the Snipping Tool.
    MICA_MUST(wlr_ext_data_control_manager_v1_create(display, 1));
    MICA_MUST(wlr_viewporter_create(display));
    MICA_MUST(wlr_single_pixel_buffer_manager_v1_create(display));
    MICA_MUST(wlr_fractional_scale_manager_v1_create(display, 1));
    struct wlr_screencopy_manager_v1 *screencopy = MICA_MUST(wlr_screencopy_manager_v1_create(display));
    MICA_MUST(wlr_presentation_create(display, server->backend, 2));

    server->output_layout = MICA_MUST(wlr_output_layout_create(display));
    server->xdg_outputs = MICA_MUST(wlr_xdg_output_manager_v1_create(display, server->output_layout));
    mica_output_manager_init(server);
    mica_listen(&server->output_layout->events.change, &server->layout_change, handle_layout_change);

    server->scene = mica_scene_create();
    mica_scene_watch(server->scene, server->compositor);
    server->scene->linux_dmabuf = dmabuf;
    server->scene->event_loop = server->loop;
    // From the first dispatch on: the input is ready by then.
    server->scene->rearranged = rebase_pointer;
    server->scene->rearranged_data = server;

    // Creation order is stacking order (from the bottom).
    struct mica_tree *root = server->scene->root;
    struct mica_layers *layers = &server->layers;
    layers->background = mica_tree_create(root);
    layers->bottom = mica_tree_create(root);
    layers->windows = mica_tree_create(root);
    layers->top = mica_tree_create(root);
    layers->fullscreen = mica_tree_create(root);
    layers->top_above_fullscreen = mica_tree_create(root);
    layers->x11_popups = mica_tree_create(root);
    layers->overlay = mica_tree_create(root);
    // Above the windows and below the panels: the desktop being left.
    layers->windows_out = mica_tree_create(root);
    mica_node_place_above(&layers->windows_out->node, &layers->windows->node);
    layers->windows_out->node.ignores_input = true;
    layers->drag = mica_tree_create(root);
    layers->drag->node.ignores_input = true;
    layers->lock = mica_tree_create(root);

    mica_listen(&server->backend->events.new_output, &server->new_output, handle_new_output);

    // Windows: xdg-shell, xdg-decoration, foreign-toplevel, capture,
    // activation (view.c).
    mica_views_init(server);
    // Before any client connects: it sees every one (docs/screen-sharing.md).
    server->capture_watch = mica_capture_watch_create(server, server->copy_capture, screencopy);
    // The blur behind panels and apps that ask for it (§8.3).
    mica_background_effects_init(display, server->scene);
    mica_layers_init(server); // the shell pieces (layer.c)
    // Seat, cursor, mice, keyboards, gestures (input.c).
    server->input = mica_input_create(server);

    if (!wl_event_loop_add_signal(server->loop, SIGUSR1, handle_redraw_all, server)) {
        wlr_log_errno(WLR_ERROR, "Cannot register SIGUSR1 handler");
        return false;
    }
    mica_xwayland_init(server); // X11 apps (xwayland.c)
    server->lock = mica_lock_create(server); // lock and inactivity (lock.c)
    // Accessibility and screen color (a11y.c); VRR and tearing.
    server->scene->tearing_control = MICA_MUST(wlr_tearing_control_manager_v1_create(display, 1));
    server->a11y = mica_a11y_create(server);
    mica_output_load_settings(server);
    mica_a11y_load(server->a11y);
    server->workspaces = mica_workspaces_create(server); // virtual desktops (workspace.c)
    if (mica_env_one("MICA_DEBUG_ANIMATION")) {
        mica_motion_logger = log_animation;
    }

    if (!wl_event_loop_add_signal(server->loop, SIGINT, handle_terminate, display)) {
        wlr_log_errno(WLR_ERROR, "Cannot register SIGINT handler");
        return false;
    }
    if (!wl_event_loop_add_signal(server->loop, SIGTERM, handle_terminate, display)) {
        wlr_log_errno(WLR_ERROR, "Cannot register SIGTERM handler");
        return false;
    }
    make_realtime();
    return true;
}

struct mica_server *mica_server_create(bool *unsupported_gpu, bool *device_lost)
{
    if (unsupported_gpu) *unsupported_gpu = false;
    if (device_lost) *device_lost = false;
    struct mica_server *server = MICA_NEW(struct mica_server);
    server->runtime_dir_fd = -1;
    if (!init(server)) {
        // What was already created is left to the process, which is about to
        // end.
        if (unsupported_gpu) *unsupported_gpu = server->unsupported_gpu;
        if (device_lost) *device_lost = server->init_device_lost || mica_vulkan_device_lost(server->vulkan);
        free(server);
        return NULL;
    }
    return server;
}

// Only the compositor inherits the supervisor's descriptors. Restore
// CLOEXEC before launching any session programs.
static int inherited_fd(const char *text)
{
    if (!text || *text < '0' || *text > '9') {
        return -1;
    }
    char *end = NULL;
    errno = 0;
    long fd = strtol(text, &end, 10);
    if (errno || *end || fd > INT_MAX || fcntl((int)fd, F_SETFD, FD_CLOEXEC) != 0) {
        return -1;
    }
    return (int)fd;
}

bool mica_server_start(struct mica_server *server, const char *startup_command)
{
    // In the supervised session the supervisor holds the socket and hands it
    // to every compositor it starts (supervisor.c).
    const char *socket = NULL;
    char given[64] = "";
    const char *socket_fd = getenv("MICA_WAYLAND_SOCKET_FD");
    const char *socket_display = getenv("MICA_WAYLAND_DISPLAY");
    const char *runtime_fd_text = getenv("MICA_RUNTIME_DIR_FD");
    bool supervised = socket_fd && socket_display;
    if (supervised) {
        int runtime = inherited_fd(runtime_fd_text);
        int listener = inherited_fd(socket_fd);
        if (runtime < 0 || !mica_runtime_dir_fd_private(runtime)) {
            wlr_log(WLR_ERROR, "Supervisor did not provide a valid runtime-directory descriptor");
        } else if (!mica_supervisor_can_accept(listener)) {
            wlr_log(WLR_ERROR, "Supervisor did not provide a listening socket");
        } else if (wl_display_add_socket_fd(server->display, listener) == 0) {
            server->runtime_dir_fd = runtime;
            server->wayland_listener_fd = listener;
            snprintf(given, sizeof(given), "%s", socket_display);
            socket = given;
        }
        unsetenv("MICA_RUNTIME_DIR_FD");
        unsetenv("MICA_WAYLAND_SOCKET_FD");
        unsetenv("MICA_WAYLAND_DISPLAY");
    } else {
        unsetenv("MICA_RUNTIME_DIR_FD");
        socket = wl_display_add_socket_auto(server->display);
    }
    if (!socket) {
        wlr_log(WLR_ERROR, "Can't create the Wayland socket");
        return false;
    }
    // This is only set after the inherited socket has actually been accepted.
    // On a direct launch there is no supervisor to run the final stop hook.
    server->supervised = supervised;
    snprintf(server->socket_name, sizeof(server->socket_name), "%s", socket);
    if (!supervised) {
        // A direct launch that crashed before mica_server_destroy() may have
        // left its record on this socket: not this session's failure. The
        // supervisor clears it once for the whole session (incident.h).
        int runtime_fd = mica_runtime_dir_open(getenv("XDG_RUNTIME_DIR"));
        mica_incident_remove_at(runtime_fd, server->socket_name);
        if (runtime_fd >= 0) {
            close(runtime_fd);
        }
    }

    // It was locked when the previous compositor went down: start locked,
    // black screen until mica-lock shows up. With the shared page, only a
    // page saying "unlocked" and a marker that is positively absent start
    // unlocked; an older supervisor still passes MICA_START_LOCKED. Decided
    // and engaged before the backend starts and before any client or output
    // is served: every output is born behind the black backdrop.
    bool unreadable = false;
    bool start_locked = mica_lock_restart_locked(server->lock_state, server->runtime_dir_fd,
        server->socket_name, getenv("MICA_START_LOCKED") != NULL, &unreadable);
    unsetenv("MICA_START_LOCKED");
    if (unreadable) {
        wlr_log(WLR_ERROR, "Lock marker unreadable: treating the screen as locked");
    }
    if (start_locked) {
        mica_lock_engage(server->lock);
    }

    if (!wlr_backend_start(server->backend)) {
        wlr_log(WLR_ERROR, "Can't start the backend");
        return false;
    }

    setenv("WAYLAND_DISPLAY", socket, 1);
    // For Settings, which mustn't offer the nested Alt rows (Alt+E...) as
    // free combinations; never inherited from a Mica this one runs in.
    if (server->nested) {
        setenv("MICA_NESTED", "1", 1);
    } else {
        unsetenv("MICA_NESTED");
    }
    if (!mica_vulkan_configure_clients(server->vulkan)) return false;
    // Only in the real session (from SDDM or a console): nested or headless,
    // Mica stays a guest of the environment it finds.
    if (server->session) {
        mica_session_set_environment();
    }
    // X11 apps launched from here go to our Xwayland, not to the one of the
    // host session (KDE) we may have started from.
#if WLR_HAS_XWAYLAND
    if (server->xwayland) {
        setenv("DISPLAY", server->xwayland->display_name, 1);
    } else {
        unsetenv("DISPLAY");
    }
#else
    unsetenv("DISPLAY");
#endif
    // Qt apps reconnect to the new compositor if this one crashes: only when
    // the supervisor restarts it on the same socket. Without one (nested,
    // headless) it does harm: when Mica closes, Qt apps try to reconnect and
    // crash inside Qt.
    if (supervised) {
        setenv("QT_WAYLAND_RECONNECT", "1", 1);
    } else {
        unsetenv("QT_WAYLAND_RECONNECT");
    }

    mica_commands_listen(server);
    if (server->session) {
        mica_session_run_hook("start", mica_input_cursor(server->input));
    }

    wlr_log(WLR_INFO, "Mica running on WAYLAND_DISPLAY=%s%s", socket,
        getenv("MICA_RESTARTED") ? " (restarted after a crash)" : "");
    unsetenv("MICA_RESTARTED");
    // Engaged before the backend started (above): now that WAYLAND_DISPLAY
    // is set, launch the locker.
    if (server->locked) {
        wlr_log(WLR_INFO, "The screen was locked: restarting locked");
        mica_lock_screen(server->lock);
    }
    if (server->nested) {
        wlr_log(WLR_INFO, "Nested mode: Alt shortcuts enabled");
    }
    if (startup_command && *startup_command) {
        mica_shell_start(server, startup_command);
    }
    mica_polkit_agent_start(server);
    // Initial state first: a restarted compositor must not allow pairing
    // during the brief interval before the Bluetooth child starts.
    mica_bluetooth_start(server);
    mica_updates_start(server);
    mica_brightness_start(server);
    return true;
}

void mica_server_run(struct mica_server *server)
{
    wl_display_run(server->display);
}

void mica_server_destroy(struct mica_server *server)
{
    // On logout refuse new connections before dropping any clients. Otherwise
    // Qt can reconnect to the supervisor's queue and try to recreate surfaces
    // without a compositor. A terminal renderer failure needs that queue for
    // the replacement compositor.
    bool terminal_failure = mica_vulkan_terminal_failure(server->vulkan);
    if (server->supervised && !terminal_failure && shutdown(server->wayland_listener_fd, SHUT_RDWR) != 0) {
        wlr_log_errno(WLR_ERROR, "Can't stop accepting Wayland connections at logout");
    }
    // Windows and outputs going away move nothing under a pointer any more.
    server->scene->rearranged = NULL;
    if (server->start_preview_timer) {
        wl_event_source_remove(server->start_preview_timer);
        server->start_preview_timer = NULL;
    }
    mica_bluetooth_finish();
    // We are shutting down: the shell and the agent going away must not be
    // relaunched.
    mica_shell_stop(server);
    if (!server->supervised && server->socket_name[0]) {
        // A direct launch has no supervisor to clear the session's record
        // of a shell failure (incident.h).
        int runtime_fd = mica_runtime_dir_open(getenv("XDG_RUNTIME_DIR"));
        mica_incident_remove_at(runtime_fd, server->socket_name);
        if (runtime_fd >= 0) {
            close(runtime_fd);
        }
    }
    mica_child_stop(&server->polkit_agent);
    mica_child_stop(&server->bluetooth);
    mica_child_stop(&server->updates);
    mica_brightness_destroy(server);
    mica_commands_stop(server);
    // In supervised sessions, device loss is a restart rather than logout:
    // leave the systemd target/environment active until the supervisor ends
    // the session. Direct launches have no supervisor, so they must stop it
    // even on a terminal renderer failure.
    if (mica_session_should_stop(server->session != NULL, server->supervised, terminal_failure)) {
        mica_session_run_hook("stop", NULL);
    }
    mica_xwayland_finish(server); // X11 windows before the Wayland clients

    // Closing the clients destroys windows and shell surfaces, which remove
    // themselves from our lists.
    wl_display_destroy_clients(server->display);

    // wlroots checks that no listener stays attached to the objects it
    // destroys: all the global ones are detached first.
    mica_output_manager_finish(server);
    wl_list_remove(&server->layout_change.link);
    wl_list_remove(&server->new_output.link);
    wl_list_remove(&server->new_layer_surface.link);
    mica_capture_watch_destroy(server->capture_watch);
    server->capture_watch = NULL;
    mica_views_finish(server);
    mica_workspaces_destroy(server->workspaces);
    server->workspaces = NULL;
    mica_snapshots_finish(server);
    mica_snapping_destroy(server->snapping);
    server->snapping = NULL;
    mica_switcher_destroy(server->switcher);
    server->switcher = NULL;
    mica_interaction_destroy(server->interaction);
    server->interaction = NULL;
    mica_input_destroy(server->input);
    server->input = NULL;
    mica_a11y_destroy(server->a11y);
    server->a11y = NULL;

    wlr_xcursor_manager_destroy(server->cursor_manager);
    wlr_cursor_destroy(server->cursor);
    wlr_backend_destroy(server->backend); // destroys outputs and keyboards
    // After the outputs, which use them: the lock, the layers and the scene
    // (every node destroyed tells its scene).
    mica_lock_destroy(server->lock);
    server->lock = NULL;
    struct mica_layers *l = &server->layers;
    struct mica_tree *trees[] = {
        l->background, l->bottom, l->windows, l->windows_out, l->top, l->fullscreen, l->top_above_fullscreen,
        l->x11_popups, l->overlay, l->drag, l->lock,
    };
    for (size_t i = 0; i < sizeof(trees) / sizeof(trees[0]); ++i) {
        mica_node_destroy(&trees[i]->node);
    }
    *l = (struct mica_layers) { 0 };
    mica_text_destroy(server->text);
    mica_icons_destroy(server->icons);
    mica_scene_destroy(server->scene);
    server->scene = NULL;
    mica_ready_finish(&server->ready);
    // Renderer, allocator and Vulkan device must be released after outputs,
    // scene and buffer listeners are gone. An earlier workaround skipped this
    // on normal exit after a nested amdgpu crash; the dangling buffer-listener
    // cause was since fixed by pairing buffers with wlr_buffer_finish().
    //
    // Keep an emergency hardware-specific opt-out while the driver matrix is
    // validated: no GPU resources are freed manually when that flag is set,
    // and the kernel reclaims them on process exit (the previous behavior).
    // A non-device-loss terminal failure may leave queued work executing.
    // Vulkan object destruction would require proof of GPU completion; let
    // process exit reclaim those resources rather than risking use-after-free.
    // Device-loss destruction is handled separately by the renderer.
    bool uncertain_gpu_work = mica_vulkan_terminal_failure(server->vulkan)
        && !mica_vulkan_device_lost(server->vulkan);
    if (!mica_env_one("MICA_SKIP_VULKAN_CLEANUP") && !uncertain_gpu_work) {
        wlr_log(WLR_INFO, "Shutdown: releasing Vulkan renderer, allocator and device");
        // The renderer notifies its users (wlr_compositor) before teardown.
        wlr_renderer_destroy(server->wlr_renderer);
        wlr_allocator_destroy(server->cursor_allocator);
        wlr_allocator_destroy(server->allocator);
        mica_vulkan_destroy(server->vulkan); // last: everything else uses its device
        wlr_log(WLR_INFO, "Shutdown: Vulkan resource cleanup complete");
    } else {
        wlr_log(WLR_INFO, "WARNING: Shutdown: skipping Vulkan resource cleanup (diagnostic override or unknown GPU completion)");
    }
    wl_display_destroy(server->display);
    if (server->runtime_dir_fd >= 0) {
        close(server->runtime_dir_fd);
        server->runtime_dir_fd = -1;
    }
    free(server);
}

// ------------------------------------------------------- from the outputs --

void mica_server_output_destroyed(struct mica_server *server, struct mica_output *output)
{
    mica_brightness_output_removed(output); // its helper goes too
    // The shell surfaces tied to this output must be closed.
    mica_layers_close_output(server, output);
    // At shutdown the backend destroys the outputs after snapping and
    // accessibility are gone.
    if (server->snapping) {
        mica_snap_end_zone(server, false); // the preview might be on this output
    }
    if (server->a11y) {
        mica_a11y_output_destroyed(server->a11y, output);
    }
    // A lock in progress must no longer wait for black on this output.
    if (server->lock) {
        mica_lock_output_rendered(server->lock, output);
    }
}

void mica_server_output_rendered(struct mica_server *server, struct mica_output *output)
{
    if (server->lock) {
        mica_lock_output_rendered(server->lock, output);
    }
}

void mica_server_animate(struct mica_server *server, int64_t present_ns)
{
    struct mica_view *view;
    wl_list_for_each (view, &server->views, link) {
        mica_view_update_shape(view); // corners and shadow for the current state
    }
    // What this frame shows (docs/renderer.md §4.2), and what can be retired:
    // no frame still to come, on any output, is presented before the wall
    // clock (docs/visual-coherence.md §6.2).
    double now_ms = present_ns / 1e6;
    double wall_ms = mica_now_ns() / 1e6;
    server->ticking = true;
    bool running = mica_a11y_tick(server->a11y, now_ms, wall_ms);
    running |= mica_views_tick(server, now_ms, wall_ms);
    running |= mica_snapshots_tick(server, now_ms, wall_ms);
    running |= mica_snap_tick_preview(server, now_ms);
    running |= mica_workspaces_tick(server, now_ms, wall_ms);
    // Publish the geometry this frame actually shows, including the last
    // opening frame. Once an animation retires there may be no later frame
    // to correct Xwayland's old position.
    mica_xwayland_sync(server);
    if (running) {
        mica_server_schedule_frames(server);
    }
    server->ticking = false;
}
