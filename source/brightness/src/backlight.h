// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_BRIGHTNESS_BACKLIGHT_H
#define MICA_BRIGHTNESS_BACKLIGHT_H

// A built-in screen's backlight (docs/brightness.md §5.3): read in sysfs
// (readable by anyone), written through logind's SetBrightness for the
// session, so no root is needed.
//
// - Never 0 when the device has more than 20 levels: 0 can turn the panel
//   off; on coarse devices 0 is a level.
// - The OLED guard: after a write at or below 5% of the maximum, an
//   actual_brightness of 0 raises the value by one, up to three times.
//
// On a fake sysfs tree (the tests) the value is written straight into its
// `brightness` file: nothing reaches logind or the hardware.

#include "helper.h"

#include <limits.h>
#include <stdbool.h>
#include <stdint.h>

#define MICA_BACKLIGHT_COARSE 20 // levels up to which 0 is allowed
#define MICA_BACKLIGHT_OLED_RAISES 3

struct mica_backlight {
    char dir[PATH_MAX]; // <sysfs>/class/backlight/<device>
    char device[NAME_MAX + 1];
    struct mica_clock *clock;
    // Sets `value`: 0 or a negative errno (-EACCES: not allowed).
    int (*set)(void *data, const char *device, const char *dir, uint32_t value);
    void *set_data;
};

// Fills `backlight` for `device` under `sysfs`. -EINVAL for a name that
// isn't a plain file name. `set` is logind's unless `fake_tree`.
int mica_backlight_init(struct mica_backlight *backlight, const char *sysfs, const char *device, bool fake_tree,
    struct mica_clock *clock);

enum mica_result mica_backlight_read(struct mica_backlight *backlight, uint32_t *value, uint32_t *max);
enum mica_result mica_backlight_write(struct mica_backlight *backlight, uint32_t value, uint32_t *applied);

struct mica_backend mica_backlight_backend(struct mica_backlight *backlight);

// The two ways to set it.
int mica_backlight_set_logind(void *data, const char *device, const char *dir, uint32_t value);
int mica_backlight_set_file(void *data, const char *device, const char *dir, uint32_t value);

#endif
