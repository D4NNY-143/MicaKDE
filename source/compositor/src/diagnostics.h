// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_DIAGNOSTICS_H
#define MICA_DIAGNOSTICS_H

#include <stdbool.h>
#include <sys/types.h>

struct mica_process_resources {
    unsigned fds, sync_file, dmabuf, eventfd, sockets;
    unsigned long long nofile, rss_kib;
};

// Read-only, best-effort /proc snapshot. File names and socket peers are not
// retained. Called by the supervisor, independently of the compositor loop.
bool mica_process_resources(pid_t pid, struct mica_process_resources *out);

#endif
