// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_SYNC_H
#define MICA_SYNC_H

#include <stdbool.h>

// NVIDIA's proprietary 580 branch defaults to CPU synchronization, pending
// investigation of sync_file exhaustion. Mesa/NVK and other branches retain
// GPU synchronization. "0"/"1" override the policy, never device support.
bool mica_sync_file_enabled(bool supported, bool nvidia, unsigned driver_major, const char *override);
bool mica_sync_ready(int fd);
// Wait through EINTR and close the descriptor on every outcome. Never call
// this after a successful Vulkan import: the driver then owns the descriptor.
bool mica_sync_wait_close(int fd);

#endif
