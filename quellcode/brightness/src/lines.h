// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_BRIGHTNESS_LINES_H
#define MICA_BRIGHTNESS_LINES_H

// The lines between the compositor and mica-brightness
// (docs/brightness.md §5.6). Pure.
//
// Compositor → helper: set <seq> <raw>, live on|off, power on|off,
// session active|inactive, probe.
// Helper → compositor: state <state> (ready <raw> <max>), value <seq> <raw>,
// refused <seq> <raw>, busy, idle.

#include "scheduler.h"

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define MICA_LINE_MAX 128

enum mica_command_kind {
    MICA_COMMAND_INVALID,
    MICA_COMMAND_SET,
    MICA_COMMAND_LIVE,
    MICA_COMMAND_POWER,
    MICA_COMMAND_SESSION,
    MICA_COMMAND_PROBE,
};

struct mica_command {
    enum mica_command_kind kind;
    uint64_t seq;
    uint32_t value;
    bool on; // live, power, session
};

// One line without its newline.
struct mica_command mica_parse_command(const char *line);

// The line for an event, with its newline; returns its length.
size_t mica_format_event(char *out, size_t size, const struct mica_event *event);

// Splits what arrives on the socket into lines. A line longer than
// MICA_LINE_MAX is dropped whole.
struct mica_line_reader {
    char buffer[MICA_LINE_MAX + 1];
    size_t length;
    bool overlong;
};

void mica_line_reader_feed(struct mica_line_reader *reader, const char *bytes, size_t length,
    void (*line)(void *data, const char *line), void *data);

#endif
