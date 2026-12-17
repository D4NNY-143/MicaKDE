// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "buffer.h"
#include "alloc/alloc.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void reserve(struct mica_buffer *buffer, size_t more)
{
    // Overflow aborts here instead of wrapping to a small size.
    size_t needed = mica_size_add(mica_size_add(buffer->length, more), 1);
    buffer->data = mica_grow(buffer->data, &buffer->capacity, needed, 1);
}

void mica_buffer_finish(struct mica_buffer *buffer)
{
    free(buffer->data);
    *buffer = (struct mica_buffer) { 0 };
}

void mica_buffer_append(struct mica_buffer *buffer, const char *text)
{
    size_t length = strlen(text);
    reserve(buffer, length);
    memcpy(buffer->data + buffer->length, text, length + 1);
    buffer->length += length;
}

void mica_buffer_appendf(struct mica_buffer *buffer, const char *format, ...)
{
    va_list args;
    va_start(args, format);
    int length = vsnprintf(NULL, 0, format, args);
    va_end(args);
    if (length < 0) {
        return;
    }
    reserve(buffer, (size_t)length);
    va_start(args, format);
    vsnprintf(buffer->data + buffer->length, (size_t)length + 1, format, args);
    va_end(args);
    buffer->length += (size_t)length;
}

void mica_buffer_append_json(struct mica_buffer *buffer, const char *text)
{
    mica_buffer_append(buffer, "\"");
    for (const char *c = text ? text : ""; *c; ++c) {
        switch (*c) {
        case '"':
            mica_buffer_append(buffer, "\\\"");
            break;
        case '\\':
            mica_buffer_append(buffer, "\\\\");
            break;
        case '\n':
            mica_buffer_append(buffer, "\\n");
            break;
        case '\t':
            mica_buffer_append(buffer, "\\t");
            break;
        default:
            if ((unsigned char)*c < 0x20) {
                mica_buffer_appendf(buffer, "\\u%04x", *c);
            } else {
                char one[2] = { *c, '\0' };
                mica_buffer_append(buffer, one);
            }
        }
    }
    mica_buffer_append(buffer, "\"");
}

const char *mica_buffer_text(const struct mica_buffer *buffer)
{
    return buffer->data ? buffer->data : "";
}
