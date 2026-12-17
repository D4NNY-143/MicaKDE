// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "workspace.h"

#include "alloc/alloc.h"
#include "focus.h"
#include "buffer.h"
#include "config.h"
#include "desktop_conf.h"
#include "motion.h"
#include "output.h"
#include "scene/scene.h"
#include "server.h"
#include "shell.h"
#include "snap.h"
#include "util.h"
#include "view.h"

#include <limits.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#include <wlr/types/wlr_ext_foreign_toplevel_list_v1.h>
#include <wlr/types/wlr_output.h>
#include <wlr/util/log.h>

static void finish_switch(struct mica_server *server);

static void push_string(char ***items, int *count, int *capacity, const char *text)
{
    *items = mica_grow(*items, capacity, *count + 1, sizeof(**items));
    (*items)[(*count)++] = mica_strdup(text);
}

static void free_strings(char **items, int count)
{
    for (int i = 0; i < count; ++i) {
        free(items[i]);
    }
    free(items);
}

static void add_desktop(void *data, const char *name)
{
    struct mica_workspaces *ws = data;
    push_string(&ws->names, &ws->count, &ws->capacity, name);
}

static void add_sticky_app(void *data, const char *app_id)
{
    struct mica_workspaces *ws = data;
    push_string(&ws->sticky_apps, &ws->sticky_count, &ws->sticky_capacity, app_id);
}

struct mica_workspaces *mica_workspaces_create(struct mica_server *server)
{
    struct mica_workspaces *ws = MICA_NEW(struct mica_workspaces);
    ws->server = server;
    ws->next_map_serial = 1;
    // desktop=<name> for each desktop (empty: "Desktop N");
    // sticky-app=<app_id>.
    char path[PATH_MAX];
    const struct mica_desktop_conf_reader reader = { add_desktop, add_sticky_app, ws };
    ws->unreadable = mica_config_path("desktop.conf", path, sizeof(path)) && !mica_desktop_conf_read(path, &reader);
    if (ws->unreadable) {
        wlr_log(WLR_ERROR, "desktop.conf could not be read; desktop changes will not be saved this session");
    }
    if (ws->count == 0) {
        push_string(&ws->names, &ws->count, &ws->capacity, "");
    }
    return ws;
}

void mica_workspaces_destroy(struct mica_workspaces *ws)
{
    if (!ws) {
        return;
    }
    free_strings(ws->names, ws->count);
    free_strings(ws->sticky_apps, ws->sticky_count);
    free(ws->outgoing);
    free(ws);
}

static void save(const struct mica_workspaces *ws)
{
    char directory[PATH_MAX];
    char path[PATH_MAX];
    char temporary[PATH_MAX + 8];
    if (ws->unreadable) {
        return; // the file holds more than we could read: leave it
    }
    if (!mica_config_path(NULL, directory, sizeof(directory)) || !mica_config_path("desktop.conf", path, sizeof(path))
        || !mica_format(temporary, sizeof(temporary), "%s.XXXXXX", path)) {
        return;
    }
    mkdir(directory, 0700);
    int fd = mkstemp(temporary); // unique, exclusively created with mode 0600
    if (fd < 0) {
        return;
    }
    FILE *out = fdopen(fd, "w");
    if (!out) {
        close(fd);
        unlink(temporary);
        return;
    }
    bool ok = fputs("# Mica's virtual desktops, in order (empty: \"Desktop N\")\n", out) >= 0;
    for (int i = 0; i < ws->count; ++i) {
        ok = fprintf(out, "desktop=%s\n", ws->names[i]) >= 0 && ok;
    }
    for (int i = 0; i < ws->sticky_count; ++i) {
        ok = fprintf(out, "sticky-app=%s\n", ws->sticky_apps[i]) >= 0 && ok;
    }
    ok = fclose(out) == 0 && ok;
    if (!ok || rename(temporary, path) != 0) {
        unlink(temporary);
    }
}

// The name to show ("Desktop N" if it has none).
static void workspace_name(const struct mica_workspaces *ws, int index, char *out, size_t size)
{
    if (index < 0 || index >= ws->count) {
        snprintf(out, size, "%s", "");
    } else if (!ws->names[index][0]) {
        snprintf(out, size, "Desktop %d", index + 1);
    } else {
        snprintf(out, size, "%s", ws->names[index]);
    }
}

bool mica_view_on_current_workspace(const struct mica_view *view)
{
    return view->sticky || view->workspace == view->server->workspaces->current;
}

// ----------------------------------------------------------- the shell --

static const char *view_id(const struct mica_view *view)
{
    return view->ext_handle ? view->ext_handle->identifier : NULL;
}

void mica_workspaces_json(struct mica_server *server, struct mica_buffer *out)
{
    // {"current":0,"names":["Desktop 1"],"windows":{"<ext id>":0 (-1:
    // all)},"stickyApps":[...]}
    const struct mica_workspaces *ws = server->workspaces;
    mica_buffer_appendf(out, "{\"current\":%d,\"names\":[", ws->current);
    for (int i = 0; i < ws->count; ++i) {
        char name[256];
        workspace_name(ws, i, name, sizeof(name));
        mica_buffer_append(out, i ? "," : "");
        mica_buffer_append_json(out, name);
    }
    mica_buffer_append(out, "],\"windows\":{");
    bool first = true;
    struct mica_view *view;
    wl_list_for_each (view, &server->views, link) {
        if (!view->mapped || !view_id(view)) {
            continue;
        }
        mica_buffer_append(out, first ? "" : ",");
        mica_buffer_append_json(out, view_id(view));
        mica_buffer_appendf(out, ":%d", view->sticky ? -1 : view->workspace);
        first = false;
    }
    mica_buffer_append(out, "},\"outputs\":{");
    first = true;
    wl_list_for_each(view, &server->views, link)
    {
        if (!view->mapped || !view_id(view)) {
            continue;
        }
        struct mica_output *output = mica_view_output(view);
        if (output) {
            mica_buffer_append(out, first ? "" : ",");
            mica_buffer_append_json(out, view_id(view));
            mica_buffer_append(out, ":");
            mica_buffer_append_json(out, output->wlr->name);
            first = false;
        }
    }
    mica_buffer_append(out, "},\"attention\":[");
    first = true;
    wl_list_for_each(view, &server->views, link)
    {
        if (view->mapped && view->attention && view_id(view)) {
            mica_buffer_append(out, first ? "" : ",");
            mica_buffer_append_json(out, view_id(view));
            first = false;
        }
    }
    mica_buffer_append(out, "],\"stickyApps\":[");
    for (int i = 0; i < ws->sticky_count; ++i) {
        mica_buffer_append(out, i ? "," : "");
        mica_buffer_append_json(out, ws->sticky_apps[i]);
    }
    // The snap groups:
    // [{"output":name,"windows":[{"id":...,"tile":[x0,y0,x1,y1]}]}], in the
    // order their windows appear.
    mica_buffer_append(out, "],\"snapGroups\":[");
    bool first_group = true;
    struct mica_view *leader;
    wl_list_for_each (leader, &server->views, link) {
        uint32_t group = leader->snap_group;
        bool seen = group == 0;
        struct mica_view *earlier;
        wl_list_for_each (earlier, &server->views, link) {
            if (earlier == leader) {
                break;
            }
            seen = seen || earlier->snap_group == group;
        }
        if (seen) {
            continue;
        }
        struct mica_buffer members = { 0 };
        struct mica_output *output = NULL;
        struct mica_view *member;
        wl_list_for_each (member, &server->views, link) {
            if (member->snap_group != group || !member->mapped || !view_id(member)) {
                continue;
            }
            output = output ? output : mica_view_output(member);
            mica_buffer_append(&members, members.length ? ",{\"id\":" : "{\"id\":");
            mica_buffer_append_json(&members, view_id(member));
            struct mica_snap s = member->snap;
            mica_buffer_appendf(&members, ",\"tile\":[%d,%d,%d,%d]}", s.x0, s.y0, s.x1, s.y1);
        }
        if (members.length) {
            mica_buffer_append(out, first_group ? "{\"output\":" : ",{\"output\":");
            mica_buffer_append_json(out, output ? output->wlr->name : "");
            mica_buffer_appendf(out, ",\"windows\":[%s]}", mica_buffer_text(&members));
            first_group = false;
        }
        mica_buffer_finish(&members);
    }
    mica_buffer_append(out, "]}");
}

void mica_workspaces_announce(struct mica_server *server)
{
    if (!server->workspaces) {
        return;
    }
    // What the shell gets is what mica_view_update_taskbar_output() compares
    // with: a later return to the old output is a change too. Only this
    // broadcast reaches the shell; a query's reply goes to whoever asked.
    struct mica_view *view;
    wl_list_for_each(view, &server->views, link)
    {
        if (view->mapped && view_id(view)) {
            view->taskbar_output = mica_view_output(view);
        }
    }
    struct mica_buffer line = { 0 };
    mica_buffer_append(&line, "workspaces ");
    mica_workspaces_json(server, &line);
    mica_shell_send(server, mica_buffer_text(&line));
    mica_buffer_finish(&line);
}

// ---------------------------------------------------------------- windows --

static bool is_sticky_app(const struct mica_workspaces *ws, const char *app_id)
{
    for (int i = 0; i < ws->sticky_count; ++i) {
        if (strcmp(ws->sticky_apps[i], app_id) == 0) {
            return true;
        }
    }
    return false;
}

void mica_workspaces_view_mapped(struct mica_server *server, struct mica_view *view)
{
    struct mica_workspaces *ws = server->workspaces;
    view->map_serial = ws->next_map_serial++;
    view->workspace = ws->current;
    view->sticky = is_sticky_app(ws, mica_view_app_id(view));
}

void mica_workspaces_forget(struct mica_server *server, struct mica_view *view)
{
    struct mica_workspaces *ws = server->workspaces;
    int kept = 0;
    for (int i = 0; i < ws->outgoing_count; ++i) {
        if (ws->outgoing[i] != view) {
            ws->outgoing[kept++] = ws->outgoing[i];
        }
    }
    ws->outgoing_count = kept;
}

static bool is_outgoing(const struct mica_workspaces *ws, const struct mica_view *view)
{
    for (int i = 0; i < ws->outgoing_count; ++i) {
        if (ws->outgoing[i] == view) {
            return true;
        }
    }
    return false;
}

// ---------------------------------------------------------------- switch --

void mica_workspaces_switch(struct mica_server *server, int index, bool refocus_after)
{
    struct mica_workspaces *ws = server->workspaces;
    if (index < 0 || index >= ws->count || index == ws->current || server->locked) {
        return;
    }
    finish_switch(server); // a switch still in progress ends at once
    int previous = ws->current;
    ws->current = index;
    ws->direction = index > previous ? 1 : -1;

    // The outgoing ones, bottom to top: into layers.windows_out, in the same
    // order.
    struct mica_node *node, *next;
    wl_list_for_each_safe (node, next, &server->layers.windows->children, link) {
        struct mica_owner *owner = node->data;
        if (!owner || owner->kind != MICA_OWNER_VIEW) {
            continue;
        }
        struct mica_view *view = (struct mica_view *)owner;
        if (view->sticky || view->workspace != previous || !view->mapped || view->minimized) {
            continue;
        }
        mica_node_reparent(&view->tree->node, server->layers.windows_out);
        ws->outgoing = mica_grow(ws->outgoing, &ws->outgoing_capacity, ws->outgoing_count + 1, sizeof(*ws->outgoing));
        ws->outgoing[ws->outgoing_count++] = view;
    }
    // All the others: on if they belong to the new desktop. Fullscreen ones
    // are in another layer and change without sliding.
    struct mica_view *view;
    wl_list_for_each (view, &server->views, link) {
        if (view->mapped && !view->minimized && !is_outgoing(ws, view)) {
            mica_node_set_enabled(&view->tree->node, mica_view_on_current_workspace(view));
        }
    }
    if (server->cursor_mode != MICA_CURSOR_PASSTHROUGH && server->grabbed
        && !mica_view_on_current_workspace(server->grabbed)) {
        mica_snap_end_zone(server, false);
        server->grabbed = NULL;
        server->cursor_mode = MICA_CURSOR_PASSTHROUGH;
    }

    mica_tween_start(&ws->tween, "desktop", mica_motion_ms(MICA_WORKSPACE_SWITCH_MS), NULL);
    mica_node_set_position(&server->layers.windows_out->node, 0, 0);
    mica_node_set_opacity(&server->layers.windows_out->node, 1.0f);
    mica_node_set_opacity(&server->layers.windows->node, 0.0f);
    mica_server_schedule_frames(server);

    // The new desktop may expose a different foreground fullscreen even if
    // this switch deliberately defers keyboard focus.
    mica_fullscreen_restack(server);
    if (refocus_after) {
        struct mica_view *focused = mica_views_focused(server);
        if (!focused || !mica_view_on_current_workspace(focused)) {
            mica_focus_refocus(server);
        }
    }
    wlr_log(WLR_INFO, "Desktop %d of %d", index + 1, ws->count);
    mica_workspaces_announce(server);
}

bool mica_workspaces_tick(struct mica_server *server, double now_ms, double wall_ms)
{
    struct mica_workspaces *ws = server->workspaces;
    if (ws->direction == 0) {
        return false;
    }
    double x = mica_tween_progress(&ws->tween, now_ms);
    double t = mica_curve_eval(&mica_decelerate, x);
    int narrowest = 0;
    struct mica_output *output;
    wl_list_for_each (output, &server->outputs, link) {
        int width = 0;
        int height = 0;
        wlr_output_effective_resolution(output->wlr, &width, &height);
        narrowest = narrowest == 0 ? width : mica_min(narrowest, width);
    }
    // Without animation effects the desktops cross-fade where they are.
    double distance = mica_motion_effects() ? narrowest * MICA_WORKSPACE_SLIDE_FRACTION * ws->direction : 0.0;
    struct mica_layers *layers = &server->layers;
    mica_node_set_position(&layers->windows_out->node, -distance * t, 0);
    mica_node_set_opacity(&layers->windows_out->node, (float)(1.0 - t));
    // The new ones turn opaque at once: fading together they would show
    // through each other.
    mica_node_set_position(&layers->windows->node, distance * (1.0 - t), 0);
    mica_node_set_opacity(&layers->windows->node, (float)fmin(1.0, x * 4.0));
    if (mica_motion_logger) {
        // The two desktops' offsets, the one being left and the new one.
        wlr_log(WLR_INFO, "animation: desktop #%u geometry %.3f %.3f 1 1 opacity %.3f", ws->tween.serial,
            -distance * t, distance * (1.0 - t), 1.0 - t);
    }
    if (mica_tween_retired(&ws->tween, wall_ms)) {
        finish_switch(server);
        return false;
    }
    return true;
}

static void finish_switch(struct mica_server *server)
{
    struct mica_workspaces *ws = server->workspaces;
    if (ws->direction == 0) {
        return;
    }
    ws->direction = 0;
    struct mica_layers *layers = &server->layers;
    // The outgoing ones go back to their layer, off, below the others and in
    // their order.
    for (int i = ws->outgoing_count - 1; i >= 0; --i) {
        struct mica_view *view = ws->outgoing[i];
        mica_node_reparent(&view->tree->node, layers->windows);
        struct wl_list *children = &layers->windows->children;
        if (wl_list_length(children) > 1) {
            struct mica_node *first = wl_container_of(children->next, first, link);
            if (first == &view->tree->node) {
                first = wl_container_of(first->link.next, first, link);
            }
            mica_node_place_below(&view->tree->node, first);
        }
        mica_node_set_enabled(&view->tree->node, mica_view_on_current_workspace(view) && !view->minimized);
    }
    ws->outgoing_count = 0;
    mica_node_set_position(&layers->windows_out->node, 0, 0);
    mica_node_set_opacity(&layers->windows_out->node, 1.0f);
    mica_node_set_position(&layers->windows->node, 0, 0);
    mica_node_set_opacity(&layers->windows->node, 1.0f);
    mica_fullscreen_restack(server);
    mica_scene_changed(server->scene);
}

// -------------------------------------------------------------- desktop list --

int mica_workspaces_add(struct mica_server *server)
{
    struct mica_workspaces *ws = server->workspaces;
    push_string(&ws->names, &ws->count, &ws->capacity, "");
    save(ws);
    mica_workspaces_announce(server);
    return ws->count - 1;
}

void mica_workspaces_remove(struct mica_server *server, int index)
{
    struct mica_workspaces *ws = server->workspaces;
    if (index < 0 || index >= ws->count || ws->count <= 1) {
        return;
    }
    finish_switch(server);
    // Like Windows: the windows move to the desktop on the left (or on the
    // right, if it was the first).
    int target = index > 0 ? index - 1 : 0; // after removal, the first becomes 0
    bool was_current = index == ws->current;
    if (was_current) {
        mica_workspaces_switch(server, index > 0 ? index - 1 : 1, false);
        finish_switch(server);
    }
    free(ws->names[index]);
    memmove(&ws->names[index], &ws->names[index + 1], (size_t)(ws->count - index - 1) * sizeof(*ws->names));
    --ws->count;
    struct mica_view *view;
    wl_list_for_each (view, &server->views, link) {
        if (view->workspace == index) {
            view->workspace = target;
        } else if (view->workspace > index) {
            --view->workspace;
        }
    }
    if (ws->current > index) {
        --ws->current;
    }
    // The windows that arrived on the current desktop turn on.
    wl_list_for_each (view, &server->views, link) {
        if (view->mapped && !view->minimized) {
            mica_node_set_enabled(&view->tree->node, mica_view_on_current_workspace(view));
        }
    }
    if (was_current) {
        mica_focus_refocus(server);
    }
    save(ws);
    mica_workspaces_announce(server);
}

void mica_workspaces_rename(struct mica_server *server, int index, const char *name)
{
    struct mica_workspaces *ws = server->workspaces;
    if (index < 0 || index >= ws->count) {
        return;
    }
    char *clean = MICA_NEW_N(char, mica_size_add(strlen(name), 1));
    size_t n = 0;
    for (const char *c = name; *c; ++c) {
        if (*c != '\n' && *c != '\r') {
            clean[n++] = *c;
        }
    }
    clean[n] = '\0';
    // The default name isn't saved, so it follows the numbering.
    char fallback[32];
    snprintf(fallback, sizeof(fallback), "Desktop %d", index + 1);
    if (strcmp(clean, fallback) == 0) {
        clean[0] = '\0';
    }
    free(ws->names[index]);
    ws->names[index] = clean;
    save(ws);
    mica_workspaces_announce(server);
}

// Where desktop `i` ends up when the one at `from` moves to `to`.
static int moved_index(int i, int from, int to)
{
    if (i == from) {
        return to;
    }
    if (from < to && i > from && i <= to) {
        return i - 1;
    }
    if (from > to && i >= to && i < from) {
        return i + 1;
    }
    return i;
}

void mica_workspaces_move(struct mica_server *server, int from, int to)
{
    struct mica_workspaces *ws = server->workspaces;
    if (from < 0 || to < 0 || from >= ws->count || to >= ws->count || from == to) {
        return;
    }
    finish_switch(server);
    // Default names follow the position; chosen ones follow the desktop.
    char *name = ws->names[from];
    if (from < to) {
        memmove(&ws->names[from], &ws->names[from + 1], (size_t)(to - from) * sizeof(*ws->names));
    } else {
        memmove(&ws->names[to + 1], &ws->names[to], (size_t)(from - to) * sizeof(*ws->names));
    }
    ws->names[to] = name;
    struct mica_view *view;
    wl_list_for_each (view, &server->views, link) {
        view->workspace = moved_index(view->workspace, from, to);
    }
    ws->current = moved_index(ws->current, from, to);
    save(ws);
    mica_workspaces_announce(server);
}

void mica_workspaces_move_view(struct mica_server *server, struct mica_view *view, int index)
{
    struct mica_workspaces *ws = server->workspaces;
    if (!view || index < 0 || index >= ws->count) {
        return;
    }
    view->sticky = false;
    view->workspace = index;
    mica_view_leave_snap_group(view); // the group stays on the other desktop
    bool was_focused = mica_views_focused(server) == view;
    if (view->mapped && !view->minimized) {
        mica_node_set_enabled(&view->tree->node, mica_view_on_current_workspace(view));
    }
    if (was_focused && !mica_view_on_current_workspace(view)) {
        mica_view_set_activated(view, false);
        wl_list_remove(&view->link);
        wl_list_insert(server->views.prev, &view->link);
        mica_focus_refocus(server);
    }
    mica_fullscreen_restack(server);
    mica_workspaces_announce(server);
}

void mica_workspaces_set_sticky(struct mica_server *server, struct mica_view *view, bool on)
{
    if (!view || view->sticky == on) {
        return;
    }
    view->sticky = on;
    // Taken off "all desktops", it stays on the current one.
    view->workspace = server->workspaces->current;
    mica_fullscreen_restack(server);
    mica_workspaces_announce(server);
}

void mica_workspaces_set_app_sticky(struct mica_server *server, const char *app_id, bool on)
{
    struct mica_workspaces *ws = server->workspaces;
    if (!app_id || !*app_id) {
        return;
    }
    int kept = 0;
    for (int i = 0; i < ws->sticky_count; ++i) {
        if (strcmp(ws->sticky_apps[i], app_id) == 0) {
            free(ws->sticky_apps[i]);
        } else {
            ws->sticky_apps[kept++] = ws->sticky_apps[i];
        }
    }
    ws->sticky_count = kept;
    if (on) {
        push_string(&ws->sticky_apps, &ws->sticky_count, &ws->sticky_capacity, app_id);
    }
    struct mica_view *view;
    wl_list_for_each (view, &server->views, link) {
        if (strcmp(mica_view_app_id(view), app_id) == 0) {
            view->sticky = on;
            view->workspace = ws->current;
            if (view->mapped && !view->minimized) {
                mica_node_set_enabled(&view->tree->node, true);
            }
        }
    }
    save(ws);
    mica_workspaces_announce(server);
}
