// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_BRIGHTNESS_PROBE_H
#define MICA_BRIGHTNESS_PROBE_H

// mica-brightness --probe and --bench (docs/brightness.md §11, §5.4).
//
// --probe [connector]: each connector (or one), its bus, how the bytes
// travel, and one read with every attempt, its bytes and its latency. It
// only reads: safe to run anywhere, and what goes into a bug report.
//
// --bench <connector>: the measurements behind the timings of tuning.h,
// on a real monitor. It writes, and puts the starting value back at the end.

#include "transfer.h"

#include <stdio.h>

// 0, or 1 when a connector couldn't be probed at all.
int mica_probe(FILE *out, const char *sysfs, const char *fake_path, const char *only);

int mica_bench(FILE *out, struct mica_transport *transport, struct mica_clock *clock);

// One read's attempts, as --probe prints them.
void mica_print_log(FILE *out, const struct mica_transaction_log *log, const char *indent);

#endif
