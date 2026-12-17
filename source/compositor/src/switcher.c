// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "switcher.h"

#include "alloc/alloc.h"
#include "buffer.h"
#include "focus.h"
#include "server.h"
#include "shell.h"
#include "util.h"
#include "view.h"
#include "workspace.h"

#include <stdlib.h>
#include <string.h>
#include <wlr/types/wlr_ext_foreign_toplevel_list_v1.h>

struct mica_switcher *mica_switcher_create(void)
{
    return MICA_NEW(struct mica_switcher);
}

void mica_switcher_destroy(struct mica_switcher *switcher)
{
    if (switcher) {
        free(switcher->views);
        free(switcher);
    }
}

bool mica_switcher_active(const struct mica_server *server)
{
    return server->switcher->active;
}

// "switcher-show N id1 id2..." or "switcher-select N": the shell finds the
// windows by identifier (ext-foreign-toplevel-list).
static void announce(struct mica_server *server, const char *command)
{
    struct mica_switcher *switcher = server->switcher;
    struct mica_buffer line = { 0 };
    mica_buffer_appendf(&line, "switcher-%s %d", command, switcher->selected);
    if (strcmp(command, "show") == 0) {
        for (int i = 0; i < switcher->count; ++i) {
            mica_buffer_appendf(&line, " %s", switcher->views[i]->ext_handle->identifier);
        }
    }
    mica_shell_send(server, mica_buffer_text(&line));
    mica_buffer_finish(&line);
}

void mica_switcher_step(struct mica_server *server, int direction)
{
    struct mica_switcher *switcher = server->switcher;
    if (switcher->active) {
        switcher->selected = (switcher->selected + switcher->count + direction) % switcher->count;
        announce(server, "select");
        return;
    }
    // All windows, most recent first; minimized ones are already at the end of
    // the list and are restored if chosen. Only the current desktop, like
    // Windows.
    switcher->count = 0;
    struct mica_view *view;
    wl_list_for_each (view, &server->views, link) {
        if (view->mapped && view->ext_handle && mica_view_on_current_workspace(view) && !mica_view_stays_below(view)) {
            switcher->views = mica_grow(switcher->views, &switcher->capacity, switcher->count + 1,
                sizeof(*switcher->views));
            switcher->views[switcher->count++] = view;
        }
    }
    if (switcher->count == 0) {
        return;
    }
    switcher->active = true;
    // Start from the window used before the active one (or the most recent, if
    // none is active).
    bool front_active = mica_views_focused(server) == switcher->views[0];
    if (direction > 0) {
        switcher->selected = front_active ? 1 % switcher->count : 0;
    } else {
        switcher->selected = switcher->count - 1;
    }
    announce(server, "show");
}

void mica_switcher_finish(struct mica_server *server, bool activate)
{
    struct mica_switcher *switcher = server->switcher;
    if (!switcher->active) {
        return;
    }
    switcher->active = false;
    struct mica_view *chosen
        = activate && switcher->selected < switcher->count ? switcher->views[switcher->selected] : NULL;
    switcher->count = 0;
    mica_shell_send(server, "switcher-hide");
    if (chosen) {
        mica_focus_view(server, chosen);
    }
}

void mica_switcher_pick(struct mica_server *server, int index)
{
    struct mica_switcher *switcher = server->switcher;
    if (switcher->active && index >= 0 && index < switcher->count) {
        switcher->selected = index;
        mica_switcher_finish(server, true);
    }
}

void mica_switcher_forget(struct mica_server *server, struct mica_view *view)
{
    struct mica_switcher *switcher = server->switcher;
    for (int i = 0; i < switcher->count; ++i) {
        if (switcher->views[i] == view) {
            mica_switcher_finish(server, false);
            return;
        }
    }
}
