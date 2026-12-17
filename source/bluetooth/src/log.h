// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_BT_LOG_H
#define MICA_BT_LOG_H

// The daemon's log, on stderr (the compositor's log, or the journal).

#include <stdio.h>

#define mica_bt_log(...)                                                                                               \
    do {                                                                                                               \
        fprintf(stderr, "mica-bluetooth: " __VA_ARGS__);                                                               \
        fputc('\n', stderr);                                                                                           \
    } while (0)

#endif
