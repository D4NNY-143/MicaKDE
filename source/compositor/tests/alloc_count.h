// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_TESTS_ALLOC_COUNT_H
#define MICA_TESTS_ALLOC_COUNT_H

// A count of the calls to Mica's allocation helpers (common/alloc), for the
// frame-path tests (docs/memory-allocation-policy.md, "Frame path"). It is
// linked only into test binaries, with
//   -Wl,--wrap=mica_alloc_at -Wl,--wrap=mica_grow_size_at
//   -Wl,--wrap=mica_grow_int_at -Wl,--wrap=mica_strdup_at
//   -Wl,--wrap=mica_strndup_at -Wl,--wrap=mica_asprintf_at
// so every call from Mica's own objects passes through it.
//
// An allocation is a call that obtains a block: mica_alloc, the string
// copies, mica_asprintf, and a mica_grow that grows the array. A mica_grow
// that finds room is only a comparison; it is counted apart, as a check.
//
// With MICA_TEST_ALLOC_LOG_FD=<n> in the environment, n being a descriptor
// the test opened for appending and the process inherited, each allocation
// also appends one line to it, "<kind> <file>:<line> <count>x<size>", with
// write(2), so a test can read which sites allocated over a window of time.

#include <stdint.h>

struct mica_alloc_count {
    uint64_t allocations; // blocks obtained
    uint64_t checks; // mica_grow calls that found room
};

struct mica_alloc_count mica_alloc_count_get(void);

#endif
