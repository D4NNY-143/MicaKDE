// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_BUFFER_H
#define MICA_BUFFER_H

// Growing text (messages to the shell, the state JSON): the memory doubles
// when needed. Start from { 0 } and end with mica_buffer_finish.

#include <stdbool.h>
#include <stddef.h>

struct mica_buffer {
    char *data; // always '\0'-terminated after the first append
    size_t length;
    size_t capacity;
};

void mica_buffer_finish(struct mica_buffer *buffer);
void mica_buffer_append(struct mica_buffer *buffer, const char *text);
void mica_buffer_appendf(struct mica_buffer *buffer, const char *format, ...) __attribute__((format(printf, 2, 3)));
// A quoted JSON string, escaped (NULL: "").
void mica_buffer_append_json(struct mica_buffer *buffer, const char *text);
// The text, even when empty ("" and never NULL).
const char *mica_buffer_text(const struct mica_buffer *buffer);

#endif
