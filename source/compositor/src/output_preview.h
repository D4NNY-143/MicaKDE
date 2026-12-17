// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later
#ifndef MICA_OUTPUT_PREVIEW_H
#define MICA_OUTPUT_PREVIEW_H

#include <stdbool.h>
struct mica_server;
struct wlr_output_configuration_v1;

void mica_output_preview_init(struct mica_server *server);
void mica_output_preview_hotplug(struct mica_server *server);
void mica_output_preview_finish(struct mica_server *server);
// Reject competing, expired or abandoned protected configurations.
bool mica_output_preview_can_apply(
    struct mica_server *server, struct wlr_output_configuration_v1 *config, const char **implicit_position);
// Takes ownership of both snapshots only when this is a protected apply.
bool mica_output_preview_applied(struct mica_server *server, struct wlr_output_configuration_v1 *config,
    struct wlr_output_configuration_v1 *before, struct wlr_output_configuration_v1 *preferences, bool succeeded,
    bool restored);

#endif
