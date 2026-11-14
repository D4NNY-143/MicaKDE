// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

// mica_updates_start (updates.c): MICA_UPDATE_DAEMON's command or "0", and
// without it the installed daemon, only in the real session.
#include "server.h"
#include "updates.h"

#undef NDEBUG // CI uses RelWithDebInfo: assertions must remain active.
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static bool installed = true;
static int starts;
static char started[256];

bool mica_find_program(const char *name, const char *build_dir, char *command, size_t size)
{
    assert(strcmp(build_dir, "updates") == 0);
    snprintf(command, size, "/usr/lib/mica/%s", name);
    return installed;
}

bool mica_child_start(struct mica_child *child, struct wl_event_loop *loop, const char *command)
{
    ++starts;
    snprintf(started, sizeof(started), "%s", command);
    return true;
}

static void start(struct mica_server *server, const char *expected)
{
    starts = 0;
    started[0] = '\0';
    mica_updates_start(server);
    assert(starts == (expected ? 1 : 0));
    assert(!expected || strcmp(started, expected) == 0);
}

int main(void)
{
    static struct mica_server server;

    // Nested or headless: none, unless asked for.
    unsetenv("MICA_UPDATE_DAEMON");
    start(&server, NULL);
    setenv("MICA_UPDATE_DAEMON", "/opt/mica/daemon --verbose", 1);
    start(&server, "/opt/mica/daemon --verbose");

    // The real session: the installed one, if there is one.
    server.session = (struct wlr_session *)&server;
    setenv("MICA_UPDATE_DAEMON", "", 1);
    start(&server, "/usr/lib/mica/mica-update-daemon");
    installed = false;
    start(&server, NULL);
    setenv("MICA_UPDATE_DAEMON", "0", 1);
    installed = true;
    start(&server, NULL);
    return 0;
}
