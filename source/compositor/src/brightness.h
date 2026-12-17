// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_BRIGHTNESS_H
#define MICA_BRIGHTNESS_H

// The brightness of every output (docs/brightness.md §6, §7): the compositor
// owns the model (brightness_model.h) and starts one mica-brightness per
// output, which touches the hardware. Lives in mica_server.brightness.
//
// MICA_BRIGHTNESS names another helper command, or "0" for none. Without it,
// helpers start only in the real (DRM) session, for DRM outputs: nested or
// headless the monitors belong to someone else. MICA_BRIGHTNESS_FAKE=<file>
// (fake monitors, brightness/src/fake.h) starts them anywhere, for every
// output, without touching any hardware. brightness=no in mica.conf starts
// none.

#include <stdbool.h>

struct mica_buffer;
struct mica_output;
struct mica_server;

// After the backend started: the outputs it announced get their helpers.
void mica_brightness_start(struct mica_server *server);
// At shutdown: the helpers are told to go, nothing waits for them.
void mica_brightness_destroy(struct mica_server *server);
// mica.conf changed.
void mica_brightness_load_settings(struct mica_server *server);

void mica_brightness_output_added(struct mica_output *output);
void mica_brightness_output_removed(struct mica_output *output);

// The `brightness` answer, and what `watch brightness` receives:
// {"outputs":[...]}, one entry per output that has a helper (§7.2).
void mica_brightness_json(struct mica_server *server, struct mica_buffer *json);

// From the command socket. False when the output has no brightness to set
// now, or the value is not 0 to 1.
bool mica_brightness_set(struct mica_server *server, const char *output, double value);
void mica_brightness_probe(struct mica_server *server, const char *output);
// Whether any connection shows a slider (live sync, §5.5).
void mica_brightness_live(struct mica_server *server, bool on);

#endif
