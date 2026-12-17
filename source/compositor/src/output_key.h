// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_OUTPUT_KEY_H
#define MICA_OUTPUT_KEY_H

#include <stddef.h>

void mica_output_key_format(char *out, size_t size, const char *make,
    const char *model, const char *serial, const char *fallback);

#endif
