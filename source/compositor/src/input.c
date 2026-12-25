// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "input.h"

#include "alloc/alloc.h"
#include "listen.h"
#include "workspace.h"
#include "view.h"
#include "switcher.h"
#include "lock.h"
#include "interact.h"
#include "config.h"
#include "cursor_config.h"
#include "kde_config.h"
#include "keyboard.h"
#include "output.h"
#include "nested.h"
#include "output_manager.h"
#include "scene/scene.h"
#include "scene/surface.h"
#include "server.h"
#include "shell.h"
#include "custom.h"
#include "super_numbers.h"
#include "util.h"

#include <math.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>
#include <wlr/config.h>
#include <wlr/backend/wayland.h>
#include <wlr/types/wlr_cursor.h>
#include <wlr/types/wlr_cursor_shape_v1.h>
#include <wlr/types/wlr_data_device.h>
#include <wlr/types/wlr_keyboard.h>
#include <wlr/types/wlr_keyboard_shortcuts_inhibit_v1.h>
#include <wlr/types/wlr_output_layout.h>
#include <wlr/types/wlr_pointer.h>
#include <wlr/types/wlr_pointer_constraints_v1.h>
#include <wlr/types/wlr_pointer_gestures_v1.h>
#include <wlr/types/wlr_primary_selection.h>
#include <wlr/types/wlr_relative_pointer_v1.h>
#include <wlr/types/wlr_seat.h>
#include <wlr/types/wlr_virtual_keyboard_v1.h>
#include <wlr/types/wlr_virtual_pointer_v1.h>
#include <wlr/types/wlr_xcursor_manager.h>
#include <wlr/util/log.h>
#include <wlr/util/region.h>
#include <xkbcommon/xkbcommon.h>

#if WLR_HAS_LIBINPUT_BACKEND
#include <libinput.h>
#include <wlr/backend/libinput.h>
#include <wlr/types/wlr_switch.h>
#ifdef MICA_HAVE_LOGIND
#include <systemd/sd-bus.h>
#endif
#endif

// How far to move (touchpad units) for a gesture to count.
#define SWIPE_THRESHOLD 90.0
// "Switch app": one step per this much movement.
#define APP_STEP 140.0

// The pointer as chosen in Settings (or in KDE), from kcminputrc
// (cursor_config.h), kept in `chosen`. XCURSOR_* are the session's: Mica
// never changes them in its own environment, so they stay the fallbacks.
static struct wlr_xcursor_manager *configured_cursor_manager(struct mica_cursor_config *chosen)
{
    char **files = NULL;
    const int count = mica_kde_config_files(
        &files, "kcminputrc", getenv("XDG_CONFIG_HOME"), getenv("HOME"), getenv("XDG_CONFIG_DIRS"));
    mica_cursor_config_resolve(
        chosen, (const char *const *)files, count, getenv("XCURSOR_THEME"), getenv("XCURSOR_SIZE"));
    mica_kde_files_free(files, count);
    const char *theme = chosen->theme[0] ? chosen->theme : NULL;
    const uint32_t size = (uint32_t)chosen->size;
    wlr_log(WLR_INFO, "Cursor: %s at %u", theme ? theme : "default", size);
    return MICA_MUST(wlr_xcursor_manager_create(theme, size));
}

// A mouse or a touchpad.
struct mica_pointer {
    struct wl_list link; // mica_input.pointers
    struct mica_input *input;
    struct wlr_input_device *device;
    bool touchpad;
    struct wl_listener destroy;
};

// A live constraint: when it goes away it must not stay the active one.
struct mica_constraint {
    struct mica_input *input;
    struct wlr_pointer_constraint_v1 *wlr;
    struct wl_listener destroy;
};

// -------------------------------------------------------------- settings --

static enum mica_swipe_action swipe_action(const char *name)
{
    if (strcmp(name, "app") == 0) {
        return MICA_SWIPE_APP;
    }
    if (strcmp(name, "desktop") == 0) {
        return MICA_SWIPE_DESKTOP;
    }
    return strcmp(name, "no") == 0 ? MICA_SWIPE_NONE : MICA_SWIPE_OTHER;
}

#if WLR_HAS_LIBINPUT_BACKEND
// Like the Windows pointer: 1-20, 10 in the middle; libinput goes from -1 to
// 1.
static double speed_setting(const struct mica_config *settings, const char *key)
{
    int value = mica_clamp(atoi(mica_config_get(settings, key, "10")), 1, 20);
    return (value - 10) / 10.0;
}

static bool mouse_present(const struct mica_input *input)
{
    const struct mica_pointer *pointer;
    wl_list_for_each (pointer, &input->pointers, link) {
        if (!pointer->touchpad && wlr_input_device_is_libinput(pointer->device)) {
            return true;
        }
    }
    return false;
}
#endif

static void configure_pointer(struct mica_pointer *pointer, const struct mica_config *settings)
{
#if WLR_HAS_LIBINPUT_BACKEND
    if (!wlr_input_device_is_libinput(pointer->device)) {
        return; // such as the nested backend: the pointer belongs to the host system
    }
    struct libinput_device *handle = wlr_libinput_get_device_handle(pointer->device);

    // The primary button (for the touchpad too, like Windows).
    if (libinput_device_config_left_handed_is_available(handle)) {
        libinput_device_config_left_handed_set(handle,
            strcmp(mica_config_get(settings, "mouse-primary-button", ""), "right") == 0);
    }
    if (!pointer->touchpad) {
        if (libinput_device_config_accel_is_available(handle)) {
            libinput_device_config_accel_set_speed(handle, speed_setting(settings, "mouse-speed"));
            libinput_device_config_accel_set_profile(handle, mica_config_flag(settings, "mouse-precision", true)
                    ? LIBINPUT_CONFIG_ACCEL_PROFILE_ADAPTIVE
                    : LIBINPUT_CONFIG_ACCEL_PROFILE_FLAT);
        }
        return;
    }

    // Touchpad: off, or off only while there is also a mouse.
    bool enabled = mica_config_flag(settings, "touchpad", true);
    bool with_mouse = mica_config_flag(settings, "touchpad-with-mouse", true);
    libinput_device_config_send_events_set_mode(handle,
        !enabled || (!with_mouse && mouse_present(pointer->input)) ? LIBINPUT_CONFIG_SEND_EVENTS_DISABLED
                                                                   : LIBINPUT_CONFIG_SEND_EVENTS_ENABLED);
    if (libinput_device_config_accel_is_available(handle)) {
        libinput_device_config_accel_set_speed(handle, speed_setting(settings, "touchpad-speed"));
    }
    bool tap = mica_config_flag(settings, "touchpad-tap", true);
    libinput_device_config_tap_set_enabled(handle, tap ? LIBINPUT_CONFIG_TAP_ENABLED : LIBINPUT_CONFIG_TAP_DISABLED);
    libinput_device_config_tap_set_drag_enabled(handle,
        tap ? LIBINPUT_CONFIG_DRAG_ENABLED : LIBINPUT_CONFIG_DRAG_DISABLED);
    // Two fingers: right button, three: middle (like Windows).
    libinput_device_config_tap_set_button_map(handle, LIBINPUT_CONFIG_TAP_MAP_LRM);
    if (libinput_device_config_dwt_is_available(handle)) {
        libinput_device_config_dwt_set_enabled(handle, LIBINPUT_CONFIG_DWT_ENABLED);
    }
    if (libinput_device_config_scroll_has_natural_scroll(handle)) {
        // "Down motion scrolls up", like Windows.
        bool natural = mica_config_flag(settings, "touchpad-natural-scroll", true);
        const char *env = getenv("MICA_NATURAL_SCROLL");
        if (env && *env) {
            natural = strcmp(env, "0") != 0;
        }
        libinput_device_config_scroll_set_natural_scroll_enabled(handle, natural);
    }
    // Touchpad buttons: a two-finger click is the right button (clickfinger),
    // where the touchpad has no painted zones.
    if (libinput_device_config_click_get_methods(handle) & LIBINPUT_CONFIG_CLICK_METHOD_CLICKFINGER) {
        libinput_device_config_click_set_method(handle, LIBINPUT_CONFIG_CLICK_METHOD_CLICKFINGER);
    }
    wlr_log(WLR_INFO, "Touchpad configured: %s%s", libinput_device_get_name(handle),
        libinput_device_config_send_events_get_mode(handle) == LIBINPUT_CONFIG_SEND_EVENTS_DISABLED ? " (off)" : "");
#else
    (void)pointer;
    (void)settings;
#endif
}

// Mouse and touchpad from mica.conf, to all devices.
static void load_pointer_settings(struct mica_input *input)
{
    struct mica_config settings;
    mica_config_read(&settings);
    input->wheel_factor = mica_clamp(atoi(mica_config_get(&settings, "mouse-scroll-lines", "3")), 1, 20) / 3.0;
    input->three_fingers = swipe_action(mica_config_get(&settings, "touchpad-three-fingers", "app"));
    input->four_fingers = swipe_action(mica_config_get(&settings, "touchpad-four-fingers", "desktop"));
    struct mica_pointer *pointer;
    wl_list_for_each (pointer, &input->pointers, link) {
        configure_pointer(pointer, &settings);
    }
    mica_config_finish(&settings);
}

static void load_super_numbers(struct mica_input *input, const struct mica_config *settings)
{
    const char *mode = mica_config_get(settings, "super-number-keys", "apps");
    input->super_numbers = mica_super_numbers_parse(mode);
    mica_input_hide_super_hints(input);
}

// shortcuts.conf's combinations; a line that doesn't parse is skipped, with
// a warning (docs/keyboard.md §9.4). Without the file, or one that can't be
// opened (the shell couldn't read it either), there are none; a read that
// fails halfway keeps the ones loaded before.
static void load_custom_shortcuts(struct mica_input *input)
{
    char path[4096];
    bool missing = !mica_custom_path(path, sizeof(path));
    FILE *file = missing ? NULL : mica_config_open(path, &missing);
    if (!file) {
        if (!missing) {
            wlr_log(WLR_ERROR, "Custom shortcuts: %s can't be read", path);
        }
        free(input->custom);
        input->custom = NULL;
        input->custom_count = 0;
        input->custom_capacity = 0;
        return;
    }
    struct mica_custom_shortcut *custom = NULL;
    size_t count = 0;
    size_t capacity_items = 0;
    char *line = NULL;
    size_t capacity = 0;
    ssize_t length = 0;
    int number = 0;
    int read = 0;
    while ((read = mica_read_line(file, &line, &capacity, &length)) > 0) {
        ++number;
        while (length > 0 && line[length - 1] == '\n') {
            line[--length] = '\0';
        }
        if (length == 0 || line[0] == '#') {
            continue;
        }
        struct mica_custom_line parsed;
        struct mica_custom_shortcut shortcut;
        if (!mica_custom_line_parse(line, (size_t)length, &parsed)
            || !mica_combo_format(&parsed.combo, shortcut.text, sizeof(shortcut.text))) {
            wlr_log(WLR_ERROR, "Custom shortcuts: line %d of %s skipped", number, path);
            continue;
        }
        if (count >= MICA_CUSTOM_MAX) {
            wlr_log(WLR_ERROR, "Custom shortcuts: more than %d, the others are ignored", MICA_CUSTOM_MAX);
            break;
        }
        shortcut.combo = parsed.combo;
        custom = mica_grow(custom, &capacity_items, count + 1, sizeof(*custom));
        custom[count++] = shortcut;
    }
    free(line);
    fclose(file);
    if (read < 0) {
        wlr_log(WLR_ERROR, "Custom shortcuts: reading %s failed, the previous ones stay", path);
        free(custom);
        return;
    }
    free(input->custom);
    input->custom = custom;
    input->custom_count = count;
    input->custom_capacity = capacity_items;
}

// Num Lock at startup, the Caps Lock display and Win alone (docs/keyboard.md
// §7, §8.3, §10).
static void load_keyboard_choices(struct mica_input *input, const struct mica_config *settings)
{
    const enum mica_numlock mode = mica_numlock_parse(mica_config_get(settings, "numlock", "off"));
    if (input->numlock != mode) {
        input->numlock = mode;
        input->numlock_unsaved = mode == MICA_NUMLOCK_LAST && input->locks_known;
        mica_keyboard_save_numlock(input);
    }
    input->caps_lock_osd = mica_config_flag(settings, "caps-lock-osd", true);
    input->super_opens_start = mica_config_flag(settings, "super-opens-start", true);
}

void mica_input_hide_super_hints(struct mica_input *input)
{
    if (input->super_timer) {
        wl_event_source_timer_update(input->super_timer, 0);
    }
    if (input->super_hints_visible) {
        mica_shell_send(input->server, "super-hints-hidden");
        input->super_hints_visible = false;
    }
}

void mica_input_reload(struct mica_input *input)
{
    struct mica_config settings;
    mica_config_read(&settings);
    struct mica_keyboard *keyboard;
    wl_list_for_each (keyboard, &input->keyboards, link) {
        mica_keyboard_apply_settings(keyboard, &settings);
    }
    load_super_numbers(input, &settings);
    load_keyboard_choices(input, &settings);
    load_custom_shortcuts(input);
    mica_config_finish(&settings);
    struct wlr_seat *seat = input->server->seat;
    if (seat->keyboard_state.keyboard) {
        wlr_seat_set_keyboard(seat, seat->keyboard_state.keyboard); // the new layout to the apps
    }
    load_pointer_settings(input);
}

bool mica_input_has_touchpad(const struct mica_input *input)
{
    const struct mica_pointer *pointer;
    wl_list_for_each (pointer, &input->pointers, link) {
        if (pointer->touchpad) {
            return true;
        }
    }
    return false;
}

// ---------------------------------------------------------------- devices --

static void pointer_destroy(struct mica_pointer *pointer)
{
    wl_list_remove(&pointer->link);
    wl_list_remove(&pointer->destroy.link);
    free(pointer);
}

static void handle_pointer_destroy(struct wl_listener *listener, void *data)
{
    struct mica_pointer *pointer = wl_container_of(listener, pointer, destroy);
    struct mica_input *input = pointer->input;
    pointer_destroy(pointer);
    load_pointer_settings(input); // one mouse less: the touchpad may turn back on
}

static void add_pointer(struct mica_input *input, struct wlr_input_device *device)
{
    struct mica_pointer *pointer = MICA_NEW(struct mica_pointer);
    pointer->input = input;
    pointer->device = device;
#if WLR_HAS_LIBINPUT_BACKEND
    if (wlr_input_device_is_libinput(device)) {
        pointer->touchpad = libinput_device_config_tap_get_finger_count(wlr_libinput_get_device_handle(device)) > 0;
    }
#endif
    mica_listen(&device->events.destroy, &pointer->destroy, handle_pointer_destroy);
    wl_list_insert(input->pointers.prev, &pointer->link);
    load_pointer_settings(input);
}

#if WLR_HAS_LIBINPUT_BACKEND
struct mica_lid_switch {
    struct mica_server *server;
    struct wl_list link;
    struct wl_listener toggle, destroy;
};

static void lid_switch_destroy(struct mica_lid_switch *lid)
{
    wl_list_remove(&lid->toggle.link);
    wl_list_remove(&lid->destroy.link);
    wl_list_remove(&lid->link);
    free(lid);
}

static void handle_lid_switch_destroy(struct wl_listener *listener, void *data)
{
    struct mica_lid_switch *lid = wl_container_of(listener, lid, destroy);
    lid_switch_destroy(lid);
}

static void set_lid_closed(struct mica_server *server, bool closed)
{
    bool opened = server->lid_closed && !closed;
    server->lid_closed = closed;
    mica_output_manager_schedule_lid_update(server);
    if (opened) {
        mica_lock_note_activity(server->lock);
    }
}

static void lid_switch_toggle(struct wl_listener *listener, void *data)
{
    struct mica_lid_switch *lid = wl_container_of(listener, lid, toggle);
    const struct wlr_switch_toggle_event *event = data;
    if (event->switch_type == WLR_SWITCH_TYPE_LID) {
        // logind handles suspend and signals the shell to lock before sleeping.
        set_lid_closed(lid->server, event->switch_state == WLR_SWITCH_STATE_ON);
    }
}

static void add_lid_switch(struct mica_input *input, struct wlr_input_device *device)
{
    struct mica_server *server = input->server;
    if (!server->session || !wlr_input_device_is_libinput(device)
        || libinput_device_switch_has_switch(wlr_libinput_get_device_handle(device), LIBINPUT_SWITCH_LID) <= 0) {
        return;
    }
    struct mica_lid_switch *lid = MICA_NEW(struct mica_lid_switch);
    lid->server = server;
    wl_list_insert(&input->lid_switches, &lid->link);
    mica_listen(&wlr_switch_from_input_device(device)->events.toggle, &lid->toggle, lid_switch_toggle);
    mica_listen(&device->events.destroy, &lid->destroy, handle_lid_switch_destroy);

#ifdef MICA_HAVE_LOGIND
    // Read the current level at startup and when libinput reopens the seat.
    // Subsequent changes arrive as switch events, independently of logind.
    sd_bus *bus = NULL;
    if (sd_bus_open_system(&bus) >= 0) {
        int closed = 0;
        sd_bus_set_method_call_timeout(bus, 200000);
        if (sd_bus_get_property_trivial(bus, "org.freedesktop.login1", "/org/freedesktop/login1",
                "org.freedesktop.login1.Manager", "LidClosed", NULL, 'b', &closed)
            >= 0) {
            set_lid_closed(server, closed);
        }
        sd_bus_unref(bus);
    }
#endif
}
#endif

static void add_device(struct mica_input *input, struct wlr_input_device *device)
{
    struct mica_server *server = input->server;
    switch (device->type) {
    case WLR_INPUT_DEVICE_KEYBOARD:
        mica_keyboard_create(input, wlr_keyboard_from_input_device(device));
        break;
    case WLR_INPUT_DEVICE_POINTER:
        add_pointer(input, device);
        wlr_cursor_attach_input_device(server->cursor, device);
        break;
#if WLR_HAS_LIBINPUT_BACKEND
    case WLR_INPUT_DEVICE_SWITCH: add_lid_switch(input, device); break;
#endif
    default:
        break;
    }
    uint32_t caps = WL_SEAT_CAPABILITY_POINTER;
    if (!wl_list_empty(&input->keyboards)) {
        caps |= WL_SEAT_CAPABILITY_KEYBOARD;
    }
    wlr_seat_set_capabilities(server->seat, caps);
}

static void handle_new_input(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, new_input);
    add_device(input, data);
}

static void handle_new_virtual_pointer(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, new_virtual_pointer);
    struct wlr_virtual_pointer_v1_new_pointer_event *event = data;
    add_device(input, &event->new_pointer->pointer.base);
}

static void handle_new_virtual_keyboard(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, new_virtual_keyboard);
    struct wlr_virtual_keyboard_v1 *keyboard = data;
    add_device(input, &keyboard->keyboard.base);
}

// --------------------------------------------------- pointer constraints --

static void handle_constraint_destroy(struct wl_listener *listener, void *data)
{
    struct mica_constraint *constraint = wl_container_of(listener, constraint, destroy);
    if (constraint->input->active_constraint == constraint->wlr) {
        constraint->input->active_constraint = NULL;
        // The app let go of the pointer, maybe with a window opened over it
        // meanwhile: it goes to what is under it (mica_interact_rebase()).
        mica_scene_changed(constraint->input->server->scene);
    }
    wl_list_remove(&constraint->destroy.link);
    free(constraint);
}

static void handle_new_constraint(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, new_constraint);
    struct wlr_pointer_constraint_v1 *wlr = data;
    struct mica_constraint *constraint = MICA_NEW(struct mica_constraint);
    constraint->input = input;
    constraint->wlr = wlr;
    mica_listen(&wlr->events.destroy, &constraint->destroy, handle_constraint_destroy);
    // The pointer is already on the surface: it applies at once.
    if (input->server->seat->pointer_state.focused_surface == wlr->surface) {
        mica_input_constrain(input, wlr->surface);
    }
}

void mica_input_constrain(struct mica_input *input, struct wlr_surface *surface)
{
    struct wlr_seat *seat = input->server->seat;
    struct wlr_cursor *cursor = input->server->cursor;
    struct wlr_pointer_constraint_v1 *constraint
        = surface ? wlr_pointer_constraints_v1_constraint_for_surface(input->pointer_constraints, surface, seat) : NULL;
    if (constraint == input->active_constraint) {
        return;
    }
    struct wlr_pointer_constraint_v1 *previous = input->active_constraint;
    if (previous) {
        // Unlocked: the cursor shows again where the app says it left it.
        if (previous->type == WLR_POINTER_CONSTRAINT_V1_LOCKED && previous->current.cursor_hint.enabled
            && seat->pointer_state.focused_surface == previous->surface) {
            double density = mica_surface_density(previous->surface);
            double origin_x = cursor->x - seat->pointer_state.sx / density;
            double origin_y = cursor->y - seat->pointer_state.sy / density;
            wlr_cursor_warp(cursor, NULL, origin_x + previous->current.cursor_hint.x / density,
                origin_y + previous->current.cursor_hint.y / density);
        }
        input->active_constraint = NULL;
        wlr_pointer_constraint_v1_send_deactivated(previous); // can destroy it
    }
    if (constraint) {
        input->active_constraint = constraint;
        wlr_pointer_constraint_v1_send_activated(constraint);
    }
}

void mica_input_release_constraint(struct mica_input *input, struct wlr_surface *surface)
{
    struct wlr_pointer_constraint_v1 *constraint = input->active_constraint;
    if (constraint && surface && wlr_surface_get_root_surface(constraint->surface) == surface) {
        mica_input_constrain(input, NULL);
    }
}

// Relative mouse motion: false if the pointer is locked; if confined, the
// motion stops at the region's edge.
static bool constrain_motion(struct mica_input *input, double *dx, double *dy)
{
    struct wlr_seat *seat = input->server->seat;
    struct wlr_pointer_constraint_v1 *constraint = input->active_constraint;
    if (!constraint || input->server->cursor_mode != MICA_CURSOR_PASSTHROUGH
        || seat->pointer_state.focused_surface != constraint->surface) {
        return true;
    }
    if (constraint->type == WLR_POINTER_CONSTRAINT_V1_LOCKED) {
        return false;
    }
    // Surface coordinates.
    double density = mica_surface_density(constraint->surface);
    double sx = seat->pointer_state.sx;
    double sy = seat->pointer_state.sy;
    double x = sx + *dx * density;
    double y = sy + *dy * density;
    if (wlr_region_confine(&constraint->region, sx, sy, sx + *dx * density, sy + *dy * density, &x, &y)) {
        *dx = (x - sx) / density;
        *dy = (y - sy) / density;
    }
    return true;
}

static void handle_new_inhibitor(struct wl_listener *listener, void *data)
{
    // Always granted: apps the user runs fullscreen ask for it (virtual
    // machines, remote desktop). It applies only while they are focused.
    wlr_keyboard_shortcuts_inhibitor_v1_activate(data);
}

bool mica_input_shortcuts_inhibited(const struct mica_input *input)
{
    struct wlr_surface *focused = input->server->seat->keyboard_state.focused_surface;
    if (!focused || !input->shortcuts_inhibit) {
        return false;
    }
    struct wlr_keyboard_shortcuts_inhibitor_v1 *inhibitor;
    wl_list_for_each (inhibitor, &input->shortcuts_inhibit->inhibitors, link) {
        if (inhibitor->surface == focused && inhibitor->active) {
            return true;
        }
    }
    return false;
}

// --------------------------------------------------------------- pointer --

static void handle_motion(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, motion);
    struct mica_server *server = input->server;
    struct wlr_pointer_motion_event *event = data;
    mica_lock_note_activity(server->lock);
    // Raw motion goes to games even if the cursor doesn't move. The
    // accelerated motion is in the focused surface's coordinates, like
    // wl_pointer's: X11 pixels for an X11 window.
    struct wlr_surface *focused = server->seat->pointer_state.focused_surface;
    double density = focused ? mica_surface_density(focused) : 1.0;
    wlr_relative_pointer_manager_v1_send_relative_motion(input->relative_pointers, server->seat,
        (uint64_t)event->time_msec * 1000, event->delta_x * density, event->delta_y * density, event->unaccel_dx,
        event->unaccel_dy);
    double dx = event->delta_x;
    double dy = event->delta_y;
    if (!constrain_motion(input, &dx, &dy)) {
        return; // pointer locked by the app
    }
    wlr_cursor_move(server->cursor, &event->pointer->base, dx, dy);
    mica_interact_motion(server, event->time_msec);
}

static void handle_motion_absolute(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, motion_absolute);
    struct mica_server *server = input->server;
    struct wlr_pointer_motion_absolute_event *event = data;
    mica_lock_note_activity(server->lock);
    double x = event->x;
    double y = event->y;
    // Nested: the backend divides by the buffer pixels, which with a host at a
    // fractional scale are more than the window's units.
    if (wlr_input_device_is_wl(&event->pointer->base)) {
        struct mica_output *out = mica_output_named(server, event->pointer->output_name);
        if (out && out->nested) {
            x *= mica_nested_pointer_scale_x(out->nested);
            y *= mica_nested_pointer_scale_y(out->nested);
        }
    }
    // Absolute motion too (tablets, nested Mica) respects a pointer locked or
    // confined by the app.
    double lx = 0.0;
    double ly = 0.0;
    wlr_cursor_absolute_to_layout_coords(server->cursor, &event->pointer->base, x, y, &lx, &ly);
    double dx = lx - server->cursor->x;
    double dy = ly - server->cursor->y;
    if (!constrain_motion(input, &dx, &dy)) {
        return;
    }
    wlr_cursor_move(server->cursor, &event->pointer->base, dx, dy);
    mica_interact_motion(server, event->time_msec);
}

static void handle_button(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, button);
    mica_interact_button(input->server, data);
}

static void handle_axis(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, axis);
    struct wlr_pointer_axis_event *event = data;
    mica_lock_note_activity(input->server->lock);
    // The mouse wheel: how many lines per notch (Settings > Mouse).
    double lines = event->source == WL_POINTER_AXIS_SOURCE_WHEEL ? input->wheel_factor : 1.0;
    wlr_seat_pointer_notify_axis(input->server->seat, event->time_msec, event->orientation, event->delta * lines,
        (int32_t)lround(event->delta_discrete * lines), event->source, event->relative_direction);
}

static void handle_frame(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, frame);
    wlr_seat_pointer_notify_frame(input->server->seat);
}

// --------------------------------------------------------------- gestures --

static void handle_swipe_begin(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, swipe_begin);
    struct mica_server *server = input->server;
    struct wlr_pointer_swipe_begin_event *event = data;
    mica_lock_note_activity(server->lock);
    memset(&input->swipe, 0, sizeof(input->swipe));
    input->swipe.action = event->fingers == 3 ? input->three_fingers
        : event->fingers == 4                 ? input->four_fingers
                                              : MICA_SWIPE_NONE;
    input->swipe.ours = input->swipe.action != MICA_SWIPE_NONE && !server->locked
        && !mica_input_shortcuts_inhibited(input);
    if (!input->swipe.ours) {
        wlr_pointer_gestures_v1_send_swipe_begin(input->gestures, server->seat, event->time_msec, event->fingers);
    }
}

static void handle_swipe_update(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, swipe_update);
    struct wlr_pointer_swipe_update_event *event = data;
    if (!input->swipe.ours) {
        wlr_pointer_gestures_v1_send_swipe_update(input->gestures, input->server->seat, event->time_msec, event->dx,
            event->dy);
        return;
    }
    input->swipe.dx += event->dx;
    input->swipe.dy += event->dy;
    // "Switch app": the Alt+Tab panel follows the fingers.
    if (input->swipe.action == MICA_SWIPE_APP && fabs(input->swipe.dx) > fabs(input->swipe.dy)) {
        int steps = (int)(input->swipe.dx / APP_STEP);
        while (input->swipe.steps != steps) {
            int direction = steps > input->swipe.steps ? 1 : -1;
            mica_switcher_step(input->server, direction);
            input->swipe.steps += direction;
        }
    }
}

static void handle_swipe_end(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, swipe_end);
    struct mica_server *server = input->server;
    struct wlr_pointer_swipe_end_event *event = data;
    if (!input->swipe.ours) {
        wlr_pointer_gestures_v1_send_swipe_end(input->gestures, server->seat, event->time_msec, event->cancelled);
        return;
    }
    if (mica_switcher_active(server)) {
        mica_switcher_finish(server, !event->cancelled);
        return;
    }
    if (event->cancelled) {
        return;
    }
    double dx = input->swipe.dx;
    double dy = input->swipe.dy;
    bool vertical = fabs(dy) > fabs(dx);
    if (vertical && dy < -SWIPE_THRESHOLD) {
        mica_shell_send(server, "task-view"); // up
    } else if (vertical && dy > SWIPE_THRESHOLD) {
        mica_shell_send(server, "show-desktop"); // down
    } else if (!vertical && input->swipe.action == MICA_SWIPE_DESKTOP && fabs(dx) > SWIPE_THRESHOLD) {
        // Fingers moving left bring the desktop on the right, like Windows.
        mica_workspaces_switch(server, server->workspaces->current + (dx < 0 ? 1 : -1), true);
    }
}

// Pinch (zoom in apps) and hold: always to the apps.
static void handle_pinch_begin(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, pinch_begin);
    struct wlr_pointer_pinch_begin_event *event = data;
    mica_lock_note_activity(input->server->lock);
    wlr_pointer_gestures_v1_send_pinch_begin(input->gestures, input->server->seat, event->time_msec, event->fingers);
}

static void handle_pinch_update(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, pinch_update);
    struct wlr_pointer_pinch_update_event *event = data;
    wlr_pointer_gestures_v1_send_pinch_update(input->gestures, input->server->seat, event->time_msec, event->dx,
        event->dy, event->scale, event->rotation);
}

static void handle_pinch_end(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, pinch_end);
    struct wlr_pointer_pinch_end_event *event = data;
    wlr_pointer_gestures_v1_send_pinch_end(input->gestures, input->server->seat, event->time_msec, event->cancelled);
}

static void handle_hold_begin(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, hold_begin);
    struct wlr_pointer_hold_begin_event *event = data;
    wlr_pointer_gestures_v1_send_hold_begin(input->gestures, input->server->seat, event->time_msec, event->fingers);
}

static void handle_hold_end(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, hold_end);
    struct wlr_pointer_hold_end_event *event = data;
    wlr_pointer_gestures_v1_send_hold_end(input->gestures, input->server->seat, event->time_msec, event->cancelled);
}

// ------------------------------------------------ seat: cursor, clipboard --

static void handle_request_set_cursor(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, request_set_cursor);
    struct wlr_seat_pointer_request_set_cursor_event *event = data;
    if (input->server->seat->pointer_state.focused_client == event->seat_client) {
        // No surface: the app hides the pointer.
        mica_input_set_cursor_surface(input->server, event->surface, event->hotspot_x, event->hotspot_y);
    }
}

// Recent Qt/GTK apps ask for the cursor shape by name instead of drawing it
// themselves: faster and consistent with the theme.
static void handle_request_set_shape(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, request_set_shape);
    struct wlr_cursor_shape_manager_v1_request_set_shape_event *event = data;
    struct mica_server *server = input->server;
    if (event->seat_client == server->seat->pointer_state.focused_client) {
        mica_input_set_cursor_name(server, wlr_cursor_shape_v1_name(event->shape));
    }
}

static void handle_request_set_selection(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, request_set_selection);
    struct wlr_seat_request_set_selection_event *event = data;
    wlr_seat_set_selection(input->server->seat, event->source, event->serial);
}

static void handle_request_set_primary_selection(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, request_set_primary_selection);
    struct wlr_seat_request_set_primary_selection_event *event = data;
    wlr_seat_set_primary_selection(input->server->seat, event->source, event->serial);
}

// Dragging between apps: accepted only from whoever really holds the button on
// its own surface (the click's serial).
static void handle_request_start_drag(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, request_start_drag);
    struct wlr_seat_request_start_drag_event *event = data;
    struct wlr_seat *seat = input->server->seat;
    // Reject delayed client requests once the session is locked, even if
    // their pre-lock pointer serial is still considered valid by wlroots.
    if (!input->server->locked
        && wlr_seat_validate_pointer_grab_serial(seat, event->origin, event->serial)) {
        wlr_seat_start_pointer_drag(seat, event->drag, event->serial);
    } else if (event->drag->source) {
        wlr_data_source_destroy(event->drag->source);
    }
}

static void drag_icon_destroy(struct mica_drag_icon *icon)
{
    if (!icon) {
        return;
    }
    wl_list_remove(&icon->commit.link);
    wl_list_remove(&icon->destroy.link);
    mica_node_destroy(&icon->tree->node);
    icon->input->drag_icon = NULL;
    free(icon);
}

void mica_input_keyboard_enter(struct mica_input *input, struct wlr_surface *surface)
{
    struct wlr_seat *seat = input->server->seat;
    struct wlr_keyboard *keyboard = wlr_seat_get_keyboard(seat);
    if (keyboard) {
        // The number keys Super took (keyboard.c) stay out: their release is
        // the compositor's too, the app would keep them pressed.
        uint16_t handled = 0;
        struct mica_keyboard *own;
        wl_list_for_each(own, &input->keyboards, link)
        {
            if (own->wlr == keyboard) {
                handled = own->handled_numbers;
            }
        }
        uint32_t keycodes[WLR_KEYBOARD_KEYS_CAP];
        const size_t count = mica_super_numbers_filter(keyboard->keycodes, keyboard->num_keycodes, handled, keycodes);
        wlr_seat_keyboard_notify_enter(seat, surface, keycodes, count, &keyboard->modifiers);
    } else {
        wlr_seat_keyboard_notify_enter(seat, surface, NULL, 0, NULL);
    }
}

void mica_input_update_drag_icon(struct mica_input *input)
{
    struct mica_drag_icon *icon = input->drag_icon;
    if (icon) {
        struct wlr_cursor *cursor = input->server->cursor;
        mica_node_set_position(&icon->tree->node, cursor->x + icon->dx, cursor->y + icon->dy);
    }
}

static void handle_drag_icon_commit(struct wl_listener *listener, void *data)
{
    struct mica_drag_icon *icon = wl_container_of(listener, icon, commit);
    icon->dx += icon->surface->current.dx;
    icon->dy += icon->surface->current.dy;
    mica_input_update_drag_icon(icon->input);
}

static void handle_drag_icon_destroy(struct wl_listener *listener, void *data)
{
    struct mica_drag_icon *icon = wl_container_of(listener, icon, destroy);
    drag_icon_destroy(icon);
}

static void handle_start_drag(struct wl_listener *listener, void *data)
{
    struct mica_input *input = wl_container_of(listener, input, start_drag);
    struct wlr_drag *drag = data;
    // From here the drag drives the pointer.
    memset(&input->implicit_grab, 0, sizeof(input->implicit_grab));
    if (!drag->icon) {
        return;
    }
    drag_icon_destroy(input->drag_icon); // one drag at a time
    struct wlr_surface *surface = drag->icon->surface;
    struct mica_drag_icon *icon = MICA_NEW(struct mica_drag_icon);
    icon->input = input;
    icon->surface = surface;
    icon->tree = mica_tree_create(input->server->layers.drag);
    icon->node = mica_surface_node_create(icon->tree, surface);
    mica_listen(&surface->events.commit, &icon->commit, handle_drag_icon_commit);
    mica_listen(&drag->icon->events.destroy, &icon->destroy, handle_drag_icon_destroy);
    input->drag_icon = icon;
    mica_input_update_drag_icon(input);
}

// --------------------------------------------------------------- pasting --

// The key that types "v" in the current layout (0: none).
static xkb_keycode_t key_for_v(struct xkb_keymap *keymap)
{
    for (xkb_keycode_t code = xkb_keymap_min_keycode(keymap); code <= xkb_keymap_max_keycode(keymap); ++code) {
        const xkb_keysym_t *syms = NULL;
        int n = xkb_keymap_key_get_syms_by_level(keymap, code, 0, 0, &syms);
        for (int i = 0; i < n; ++i) {
            if (syms[i] == XKB_KEY_v) {
                return code;
            }
        }
    }
    return 0;
}

// Terminals paste with Ctrl+Shift+V.
static bool is_terminal(const char *app)
{
    const char *names[] = { "konsole", "terminal", "kitty", "alacritty", "foot", "wezterm", "ghostty" };
    for (size_t i = 0; i < sizeof(names) / sizeof(names[0]); ++i) {
        if (strstr(app, names[i])) {
            return true;
        }
    }
    return false;
}

static int handle_paste_timer(void *data)
{
    struct mica_input *input = data;
    struct mica_server *server = input->server;
    struct wlr_keyboard *keyboard = wlr_seat_get_keyboard(server->seat);
    if (!keyboard && !wl_list_empty(&input->keyboards)) {
        struct mica_keyboard *first = wl_container_of(input->keyboards.next, first, link);
        keyboard = first->wlr;
        wlr_seat_set_keyboard(server->seat, keyboard);
    }
    // The active window's app ("" if it has no app id: there is one, but it's
    // not a terminal).
    struct mica_view *focused = mica_views_focused(server);
    const char *app = focused ? mica_view_app_id(focused) : NULL;
    if (!keyboard || !keyboard->keymap || !app || server->locked) {
        return 0;
    }
    struct xkb_keymap *keymap = keyboard->keymap;
    xkb_keycode_t v = key_for_v(keymap);
    if (!v) {
        return 0;
    }
    uint32_t mods = 1u << xkb_keymap_mod_get_index(keymap, XKB_MOD_NAME_CTRL);
    if (is_terminal(app)) {
        mods |= 1u << xkb_keymap_mod_get_index(keymap, XKB_MOD_NAME_SHIFT);
    }
    uint32_t ms = (uint32_t)(mica_now_ns() / MICA_NS_PER_MS);
    struct wlr_keyboard_modifiers pressed = keyboard->modifiers;
    pressed.depressed |= mods;
    wlr_seat_keyboard_notify_modifiers(server->seat, &pressed);
    wlr_seat_keyboard_notify_key(server->seat, ms, v - 8, WL_KEYBOARD_KEY_STATE_PRESSED);
    wlr_seat_keyboard_notify_key(server->seat, ms, v - 8, WL_KEYBOARD_KEY_STATE_RELEASED);
    wlr_seat_keyboard_notify_modifiers(server->seat, &keyboard->modifiers);
    return 0;
}

void mica_input_paste(struct mica_input *input)
{
    // A moment later: the shell panel closes and the keyboard goes back to the
    // app, then Ctrl+V.
    if (!input->paste_timer) {
        input->paste_timer = wl_event_loop_add_timer(input->server->loop, handle_paste_timer, input);
        if (!input->paste_timer) {
            wlr_log_errno(WLR_ERROR, "Paste: no timer, the text stays on the clipboard");
            return;
        }
    }
    wl_event_source_timer_update(input->paste_timer, 120);
}

// -------------------------------------------------------------- creation --

struct mica_input *mica_input_create(struct mica_server *server)
{
    struct mica_input *input = MICA_NEW(struct mica_input);
    input->server = server;
    wl_list_init(&input->pointers);
    wl_list_init(&input->lid_switches);
    wl_list_init(&input->keyboards);
    input->wheel_factor = 1.0;
    input->three_fingers = MICA_SWIPE_APP;
    input->four_fingers = MICA_SWIPE_DESKTOP;
    struct wl_display *display = server->display;

    server->cursor = MICA_MUST(wlr_cursor_create());
    wlr_cursor_attach_output_layout(server->cursor, server->output_layout);
    server->cursor_manager = configured_cursor_manager(&input->cursor);

    // Games and apps that want the mouse to themselves.
    input->relative_pointers = MICA_MUST(wlr_relative_pointer_manager_v1_create(display));
    input->pointer_constraints = MICA_MUST(wlr_pointer_constraints_v1_create(display));
    mica_listen(&input->pointer_constraints->events.new_constraint, &input->new_constraint, handle_new_constraint);
    input->shortcuts_inhibit = MICA_MUST(wlr_keyboard_shortcuts_inhibit_v1_create(display));
    mica_listen(&input->shortcuts_inhibit->events.new_inhibitor, &input->new_inhibitor, handle_new_inhibitor);

    struct wlr_cursor *cursor = server->cursor;
    mica_listen(&cursor->events.motion, &input->motion, handle_motion);
    mica_listen(&cursor->events.motion_absolute, &input->motion_absolute, handle_motion_absolute);
    mica_listen(&cursor->events.button, &input->button, handle_button);
    mica_listen(&cursor->events.axis, &input->axis, handle_axis);
    input->gestures = MICA_MUST(wlr_pointer_gestures_v1_create(display));
    mica_listen(&cursor->events.swipe_begin, &input->swipe_begin, handle_swipe_begin);
    mica_listen(&cursor->events.swipe_update, &input->swipe_update, handle_swipe_update);
    mica_listen(&cursor->events.swipe_end, &input->swipe_end, handle_swipe_end);
    mica_listen(&cursor->events.pinch_begin, &input->pinch_begin, handle_pinch_begin);
    mica_listen(&cursor->events.pinch_update, &input->pinch_update, handle_pinch_update);
    mica_listen(&cursor->events.pinch_end, &input->pinch_end, handle_pinch_end);
    mica_listen(&cursor->events.hold_begin, &input->hold_begin, handle_hold_begin);
    mica_listen(&cursor->events.hold_end, &input->hold_end, handle_hold_end);
    mica_listen(&cursor->events.frame, &input->frame, handle_frame);

    mica_listen(&server->backend->events.new_input, &input->new_input, handle_new_input);
    struct wlr_seat *seat = MICA_MUST(wlr_seat_create(display, "seat0"));
    server->seat = seat;
    // The cursor is always there, so the seat has a pointer from the start,
    // as add_device keeps it: a client that binds wl_pointer only when the
    // first device appears can miss that device's first button press.
    wlr_seat_set_capabilities(seat, WL_SEAT_CAPABILITY_POINTER);
    mica_listen(&seat->events.request_set_cursor, &input->request_set_cursor, handle_request_set_cursor);
    mica_listen(&seat->events.request_set_selection, &input->request_set_selection, handle_request_set_selection);
    mica_listen(&seat->events.request_set_primary_selection, &input->request_set_primary_selection,
        handle_request_set_primary_selection);
    mica_listen(&seat->events.request_start_drag, &input->request_start_drag, handle_request_start_drag);
    mica_listen(&seat->events.start_drag, &input->start_drag, handle_start_drag);
    struct wlr_cursor_shape_manager_v1 *shapes = MICA_MUST(wlr_cursor_shape_manager_v1_create(display, 1));
    mica_listen(&shapes->events.request_set_shape, &input->request_set_shape, handle_request_set_shape);

    wl_list_init(&input->new_virtual_pointer.link);
    wl_list_init(&input->new_virtual_keyboard.link);
    if (mica_env_int("MICA_DEBUG_INPUT", 0) != 0) {
        wlr_log(WLR_INFO, "MICA_DEBUG_INPUT: virtual pointer and keyboard enabled");
        struct wlr_virtual_pointer_manager_v1 *pointers = MICA_MUST(wlr_virtual_pointer_manager_v1_create(display));
        mica_listen(&pointers->events.new_virtual_pointer, &input->new_virtual_pointer, handle_new_virtual_pointer);
        struct wlr_virtual_keyboard_manager_v1 *keyboards = MICA_MUST(wlr_virtual_keyboard_manager_v1_create(display));
        mica_listen(&keyboards->events.new_virtual_keyboard, &input->new_virtual_keyboard, handle_new_virtual_keyboard);
    }
    struct mica_config settings;
    mica_config_read(&settings);
    load_super_numbers(input, &settings);
    load_keyboard_choices(input, &settings);
    load_custom_shortcuts(input);
    mica_config_finish(&settings);
    return input;
}

void mica_input_destroy(struct mica_input *input)
{
    if (!input) {
        return;
    }
    free(input->custom);
    input->custom = NULL;
    input->custom_count = 0;
    // wlroots checks that no listener stays attached to the objects it
    // destroys: keyboards and mice are detached here, before the backend.
    struct mica_keyboard *keyboard, *next_keyboard;
    wl_list_for_each_safe (keyboard, next_keyboard, &input->keyboards, link) {
        mica_keyboard_destroy(keyboard);
    }
    struct mica_pointer *pointer, *next_pointer;
    wl_list_for_each_safe (pointer, next_pointer, &input->pointers, link) {
        pointer_destroy(pointer);
    }
#if WLR_HAS_LIBINPUT_BACKEND
    struct wl_list *switches = &input->lid_switches;
    struct wl_list *next;
    for (struct wl_list *link = switches->next; link != switches; link = next) {
        next = link->next;
        struct mica_lid_switch *lid = wl_container_of(link, lid, link);
        lid_switch_destroy(lid);
    }
#endif
    drag_icon_destroy(input->drag_icon);
    if (input->super_timer) {
        wl_event_source_remove(input->super_timer);
    }
    if (input->paste_timer) {
        wl_event_source_remove(input->paste_timer);
    }
    // A Num Lock change still waiting to be kept: kept now (logout,
    // Alt+Shift+Esc, SIGTERM).
    mica_keyboard_save_numlock(input);
    if (input->numlock_timer) {
        wl_event_source_remove(input->numlock_timer);
    }
    struct wl_listener *listeners[] = {
        &input->new_input,
        &input->new_virtual_pointer,
        &input->new_virtual_keyboard,
        &input->new_constraint,
        &input->new_inhibitor,
        &input->request_set_shape,
        &input->request_set_cursor,
        &input->request_set_selection,
        &input->request_set_primary_selection,
        &input->request_start_drag,
        &input->start_drag,
        &input->motion,
        &input->motion_absolute,
        &input->button,
        &input->axis,
        &input->frame,
        &input->swipe_begin,
        &input->swipe_update,
        &input->swipe_end,
        &input->pinch_begin,
        &input->pinch_update,
        &input->pinch_end,
        &input->hold_begin,
        &input->hold_end,
    };
    for (size_t i = 0; i < sizeof(listeners) / sizeof(listeners[0]); ++i) {
        wl_list_remove(&listeners[i]->link);
    }
    free(input);
}

void mica_input_set_cursor_name(struct mica_server *server, const char *name)
{
    server->input->cursor_name = name;
    wlr_cursor_set_xcursor(server->cursor, server->cursor_manager, name);
}

void mica_input_set_cursor_surface(struct mica_server *server, struct wlr_surface *surface, int32_t x, int32_t y)
{
    server->input->cursor_name = NULL;
    wlr_cursor_set_surface(server->cursor, surface, x, y);
}

void mica_input_reload_cursor(struct mica_input *input)
{
    struct mica_server *server = input->server;
    struct wlr_xcursor_manager *old = server->cursor_manager;
    server->cursor_manager = configured_cursor_manager(&input->cursor);
    // wlr_cursor holds a manager (and its images, an animated cursor's timer)
    // only while it shows one of its cursors: that cursor again, from the new
    // theme, before the old one goes. An app's surface, or a hidden pointer,
    // holds none and stays as it is.
    if (input->cursor_name) {
        wlr_cursor_set_xcursor(server->cursor, server->cursor_manager, input->cursor_name);
    }
    mica_xwayland_reload_cursor(server); // X11 windows' default cursor, X11 apps' theme and size
    wlr_xcursor_manager_destroy(old);
}

const struct mica_cursor_config *mica_input_cursor(const struct mica_input *input)
{
    return &input->cursor;
}
