// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_ALLOC_H
#define MICA_ALLOC_H

// The host allocation helpers (docs/memory-allocation-policy.md, "Policy").
// They never return NULL: a failed allocation, or a size whose arithmetic
// overflows, writes one line to stderr and aborts, and the process's
// supervisor restarts it. Every block comes back zeroed.
//
// External sizes must be checked against their documented bound where they
// enter, before they reach these helpers: an abort that another party can
// trigger at will would end the user's session.
//
// The public names are macros that pass the caller's location, so the line
// in mica.log names the call site, not this file.

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

#define MICA_ALLOC_NORETURN __attribute__((noreturn))
// The helpers never return NULL; saying so lets compilers and the static
// analyzers follow a caller without inventing a NULL path.
#define MICA_ALLOC_NONNULL __attribute__((returns_nonnull))

// Internal entry points. Every failure reaches mica_oom with these file/line.
MICA_ALLOC_NONNULL void *mica_alloc_at(size_t count, size_t size, const char *file, int line);
MICA_ALLOC_NONNULL void *mica_grow_size_at(
    void *items, size_t *capacity, size_t needed, size_t size, const char *file, int line);
// `needed` is wider than the int capacity on purpose: a caller's size_t or
// int64_t count arrives intact and is range-checked here, not truncated by an
// implicit conversion at the call.
MICA_ALLOC_NONNULL void *mica_grow_int_at(
    void *items, int *capacity, long long needed, size_t size, const char *file, int line);
MICA_ALLOC_NONNULL char *mica_strdup_at(const char *s, const char *file, int line);
MICA_ALLOC_NONNULL char *mica_strndup_at(const char *s, size_t n, const char *file, int line);
MICA_ALLOC_NONNULL char *mica_asprintf_at(const char *file, int line, const char *fmt, ...)
    __attribute__((format(printf, 3, 4)));
size_t mica_size_add_at(size_t a, size_t b, const char *file, int line);
size_t mica_size_mul_at(size_t a, size_t b, const char *file, int line);

// The failure paths. They write with write(2) from a stack buffer (no stdio,
// no heap) and then call abort().
// "mica: out of memory (<count> x <size> bytes) at <file>:<line>; rss <n> MiB; available <n> MiB"
MICA_ALLOC_NORETURN void mica_oom(size_t count, size_t size, const char *file, int line);
// A programming error, such as a negative count: "mica: allocation misuse (<what>) at <file>:<line>".
MICA_ALLOC_NORETURN void mica_alloc_misuse(const char *what, const char *file, int line);
// A library call that can only fail for lack of memory returned NULL:
// "mica: out of memory (<expression>) at <file>:<line>; rss <n> MiB; available <n> MiB".
MICA_ALLOC_NORETURN void mica_must_failed(const char *expression, const char *file, int line);
// A C++ operator new failed in `process` (the new handler of new_handler.h):
// "mica: out of memory (operator new) in <process>; rss <n> MiB; available <n> MiB".
MICA_ALLOC_NORETURN void mica_new_failed(const char *process);
// `value`, or mica_must_failed when it is NULL.
MICA_ALLOC_NONNULL const void *mica_must_at(const void *value, const char *expression, const char *file, int line);

// Public API.
#define mica_alloc(count, size) mica_alloc_at((count), (size), __FILE__, __LINE__)
#define MICA_NEW(type) ((type *)mica_alloc(1, sizeof(type)))
#define MICA_NEW_N(type, n) ((type *)mica_alloc((size_t)(n), sizeof(type)))
#ifndef __cplusplus
// An array with room for at least `needed` elements of `size` bytes: when it
// is missing or too small, the capacity doubles (starting from 8 elements) and
// the new tail is zeroed. One name for both capacity types: size_t for byte
// buffers, int for the element arrays. Usage:
//   list = mica_grow(list, &capacity, count + 1, sizeof(*list));
#define mica_grow(items, capacity, needed, size)                                   \
    _Generic((capacity), size_t *: mica_grow_size_at, int *: mica_grow_int_at)(   \
        (items), (capacity), (needed), (size), __FILE__, __LINE__)
#endif
#define mica_strdup(s) mica_strdup_at((s), __FILE__, __LINE__)
#define mica_strndup(s, n) mica_strndup_at((s), (n), __FILE__, __LINE__)
#define mica_asprintf(...) mica_asprintf_at(__FILE__, __LINE__, __VA_ARGS__)
#define mica_size_add(a, b) mica_size_add_at((a), (b), __FILE__, __LINE__)
#define mica_size_mul(a, b) mica_size_mul_at((a), (b), __FILE__, __LINE__)
#ifndef __cplusplus
// The result of a library call that fails only for lack of memory, such as
// wl_event_loop_add_idle or wl_resource_create, never NULL: a NULL result
// aborts like a failed helper. Only for the calls listed as OOM-only in
// common/alloc/library-results.md; any other failure is handled where it
// happens. The expression is evaluated once and keeps its pointer type.
#define MICA_MUST(expr)                                                                \
    ((__typeof__(expr))mica_must_at((expr), #expr, __FILE__, __LINE__))
#endif

#ifdef __cplusplus
}
#endif

#endif
