// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_OUTPUT_MANAGER_H
#define MICA_OUTPUT_MANAGER_H

// wlr-output-management: layout, mode, scale and rotation of the outputs from
// outside programs (Settings > Display, wlr-randr, kanshi, wdisplays). Every
// change is reported to them; choices are remembered in outputs.conf (only
// after confirmation for protected previews, and only in the real session).
// Plus the "test-output" command, which plugs and
// unplugs headless outputs.

#include <stdbool.h>

struct mica_server;
struct wlr_output_configuration_v1;

void mica_output_manager_init(struct mica_server *server);
void mica_output_manager_finish(struct mica_server *server);

// The current output configuration, to the programs.
void mica_output_manager_update(struct mica_server *server);
// Re-evaluate the built-in panel when lid state or external display availability changes.
void mica_output_manager_schedule_lid_update(struct mica_server *server);
// Recompute the active arrangement once the backend finishes this hotplug batch.
void mica_output_manager_hotplug(struct mica_server *server);

// Snapshots retain output lifetime listeners, so unplugged heads disappear.
struct wlr_output_configuration_v1 *mica_output_manager_snapshot(struct mica_server *server);
bool mica_output_manager_restore(struct mica_server *server, const struct wlr_output_configuration_v1 *before);
// True when saved, or when persistence is intentionally disabled (non-DRM session).
bool mica_output_manager_save(struct mica_server *server, const struct wlr_output_configuration_v1 *preferences);

// "add 1920x1080" or "remove HEADLESS-2": only with the headless backend.
void mica_test_output_command(struct mica_server *server, const char *arguments);

#endif
