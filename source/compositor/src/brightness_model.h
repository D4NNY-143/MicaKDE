// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_BRIGHTNESS_MODEL_H
#define MICA_BRIGHTNESS_MODEL_H

// One output's brightness as the compositor owns it (docs/brightness.md
// §7.1): what its mica-brightness says, what clients asked for, and what they
// are shown. Pure: brightness.c feeds it the helper's lines and the clients'
// requests, and sends on what it returns.

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

struct mica_buffer;

enum mica_brightness_state {
    MICA_BRIGHTNESS_PROBING,
    MICA_BRIGHTNESS_READY,
    MICA_BRIGHTNESS_UNSUPPORTED,
    MICA_BRIGHTNESS_NO_ANSWER,
    MICA_BRIGHTNESS_NO_ACCESS,
    MICA_BRIGHTNESS_NO_BUS,
    MICA_BRIGHTNESS_NOT_RESPONDING,
};

struct mica_brightness_model {
    enum mica_brightness_state state; // the helper's
    bool off; // the compositor turned the output off (shown as "off")
    uint64_t seq; // of the latest target; grows for the output's whole life
    uint32_t target; // the latest value asked for
    uint32_t confirmed; // the latest value read from the monitor
    uint32_t max;
    bool known; // `confirmed` and `max` were read
    bool pending; // `target` not yet confirmed
    bool refused; // the latest target was refused; cleared by the next change
};

// What a line from the helper was.
enum mica_brightness_line {
    MICA_BRIGHTNESS_LINE_INVALID,
    MICA_BRIGHTNESS_LINE_UNCHANGED, // valid, nothing a client sees changed
    MICA_BRIGHTNESS_LINE_CHANGED,
    MICA_BRIGHTNESS_LINE_BUSY, // a transaction started (the watchdog, §6)
    MICA_BRIGHTNESS_LINE_IDLE, // ... and ended
};

void mica_brightness_model_init(struct mica_brightness_model *model);

// A new helper process: probing again, nothing pending. `seq` keeps growing,
// so nothing the old process said can be taken for an answer.
void mica_brightness_model_restart(struct mica_brightness_model *model);

// The helper is gone or hung (watchdog, crashes): not-responding.
bool mica_brightness_model_fail(struct mica_brightness_model *model);

// A line from the helper, without its newline (§5.6).
enum mica_brightness_line mica_brightness_model_line(struct mica_brightness_model *model, const char *line);

// A client asks for `value`, 0 to 1. Returns true when something changed;
// then `line` holds the line for the helper ("set <seq> <raw>\n"), or is empty
// when only the shown state changed. False: not settable now (not ready, off),
// or the value is out of range.
bool mica_brightness_model_set(struct mica_brightness_model *model, double value, char *line, size_t size);

// Whether a slider can move it.
bool mica_brightness_model_ready(const struct mica_brightness_model *model);

// The state clients see: the helper's, or "off".
const char *mica_brightness_model_state_name(const struct mica_brightness_model *model);

// One output for the `brightness` answer: {"name":"DP-3","description":...,
// "mechanism":"ddc","state":...,"value":0.8,"pending":false,"refused":false,
// "max":100,"seq":3}. `description` is the monitor's, as Settings shows it.
// `value` is the target while pending, the confirmed value otherwise (§7.1),
// null until the monitor answered.
void mica_brightness_model_json(const struct mica_brightness_model *model, const char *name,
    const char *description, const char *mechanism, struct mica_buffer *json);

#endif
