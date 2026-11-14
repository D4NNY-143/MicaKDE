// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_UTIL_H
#define MICA_UTIL_H

// Small helpers with no dependencies, used across the compositor: time in
// nanoseconds and environment variables.

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <time.h>

#define MICA_NS_PER_MS INT64_C(1000000)
#define MICA_NS_PER_SEC INT64_C(1000000000)

int64_t mica_timespec_ns(const struct timespec *t);
// CLOCK_MONOTONIC, in nanoseconds.
int64_t mica_now_ns(void);
struct timespec mica_ns_timespec(int64_t ns);

// The variable is set, not empty and not "0" (MICA_STATS=1).
bool mica_env_flag(const char *name);
// The variable is exactly "0": turns off something that is usually on
// (MICA_SCANOUT=0).
bool mica_env_off(const char *name);
// The variable starts with "1" (the MICA_DEBUG_*=1 diagnostics).
bool mica_env_one(const char *name);
// An integer, or `fallback` if the variable is missing or empty.
int mica_env_int(const char *name, int fallback);

// snprintf that tells whether the text fits: false if it was cut (a cut path
// must not be used).
bool mica_format(char *out, size_t size, const char *format, ...) __attribute__((format(printf, 3, 4)));

// An allocated array with room for at least `needed` elements of `size`
// bytes: when it's too small, the capacity doubles (realloc). Usage:
//   list = mica_grow(list, &capacity, count + 1, sizeof(*list));
void *mica_grow(void *items, int *capacity, int needed, size_t size);

// The desktop names of XDG_CURRENT_DESKTOP separated by ':' as apps expect
// ("Mica;KDE;" becomes "Mica:KDE": Plasma Login copies DesktopNames from the
// .desktop file as it is). false if it doesn't fit in `size`.
bool mica_desktop_names(const char *current, char *out, size_t size);

static inline int mica_min(int a, int b) { return a < b ? a : b; }
static inline int mica_max(int a, int b) { return a > b ? a : b; }
static inline int mica_clamp(int v, int lo, int hi) { return v < lo ? lo : v > hi ? hi : v; }
static inline double mica_clampd(double v, double lo, double hi) { return v < lo ? lo : v > hi ? hi : v; }
static inline float mica_clampf(float v, float lo, float hi) { return v < lo ? lo : v > hi ? hi : v; }

#endif
