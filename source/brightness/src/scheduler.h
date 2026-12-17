// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_BRIGHTNESS_SCHEDULER_H
#define MICA_BRIGHTNESS_SCHEDULER_H

// When mica-brightness touches its monitor, and what it tells the
// compositor (docs/brightness.md §5.4, §5.5). Pure: the caller gives the
// time, asks what to do next, does it (one transaction, transfer.h) and
// reports the result. Times in milliseconds on the monotonic clock.
//
// - A new target replaces the old one; writes are at least
//   `write_interval` apart; once no new target came for
//   `readback_delay` after the last write, a read back confirms it or writes
//   it again, MICA_REWRITES times within MICA_BUDGET_MS, then `refused`.
// - Live sync reads once every MICA_LIVE_MS, never while a target is
//   pending nor right after a write.
// - Power on, session active and a system suspend (the boot clock gaining on
//   the monotonic one) are wake-ups: nothing for MICA_WAKE_MS, then a read,
//   with failures not counted for MICA_WAKE_GRACE_MS.

#include "transfer.h"

#include <stdbool.h>
#include <stdint.h>

#define MICA_NEVER INT64_MAX

enum mica_state {
    MICA_STATE_PROBING,
    MICA_STATE_READY,
    MICA_STATE_UNSUPPORTED,
    MICA_STATE_NO_ANSWER,
    MICA_STATE_NO_ACCESS,
    MICA_STATE_NO_BUS,
    MICA_STATE_NOT_RESPONDING,
};

const char *mica_state_name(enum mica_state state);

enum mica_action_kind {
    MICA_ACTION_WAIT, // nothing until `at` (MICA_NEVER: until a line comes)
    MICA_ACTION_READ,
    MICA_ACTION_WRITE, // `value`
};

enum mica_read_kind {
    MICA_READ_PROBE,
    MICA_READ_BACK,
    MICA_READ_LIVE,
    MICA_READ_WAKE,
};

struct mica_action {
    enum mica_action_kind kind;
    enum mica_read_kind read;
    uint32_t value;
    int64_t at;
};

// What the compositor is told (the lines of §5.6).
enum mica_event_kind {
    MICA_EVENT_STATE, // `state`; READY carries `value` and `max`
    MICA_EVENT_VALUE, // `value` confirmed, for target `seq`
    MICA_EVENT_REFUSED, // the target `seq` was refused: the monitor kept `value`
};

struct mica_event {
    enum mica_event_kind kind;
    enum mica_state state;
    uint64_t seq;
    uint32_t value;
    uint32_t max;
};

struct mica_scheduler {
    void (*emit)(void *data, const struct mica_event *event);
    void *emit_data;

    // MICA_WRITE_INTERVAL_MS and MICA_READBACK_MS for DDC/CI; a backlight
    // has its own (tuning.h).
    int64_t write_interval;
    int64_t readback_delay;

    enum mica_state state;
    uint32_t max;
    bool known; // `confirmed` was read at least once
    uint32_t confirmed; // the value last read from the monitor
    bool dirty; // written since that read
    uint64_t last_seq; // the newest seq received

    // The target (§5.4).
    bool pending;
    uint64_t seq;
    uint32_t target;
    bool written; // written, waiting for the read back
    int rewrites;
    int64_t since; // the budget's start
    bool answered; // a read back answered during this target
    int64_t write_after;
    int64_t readback_at;

    int64_t last_write; // the end of the last write
    int64_t last_read; // the end of the last read
    int failed_reads;

    bool live;
    bool power;
    bool session;
    int64_t wake_at; // MICA_NEVER: no wake-up read due
    int64_t grace_until;

    bool probe_due;
    int64_t probe_at;
    int probe_retries;

    int64_t boot_offset; // boot clock - monotonic clock

    bool busy; // between next() returning a transaction and its done()
    struct mica_action doing;
};

void mica_scheduler_init(struct mica_scheduler *scheduler, int64_t now, int64_t boot,
    void (*emit)(void *data, const struct mica_event *event), void *data);

// Before anything else, with both clocks: notices a suspend.
void mica_scheduler_clock(struct mica_scheduler *scheduler, int64_t now, int64_t boot);

// The compositor's lines. `seq` grows with every target, from 1.
void mica_scheduler_set(struct mica_scheduler *scheduler, uint64_t seq, uint32_t value, int64_t now);
void mica_scheduler_live(struct mica_scheduler *scheduler, bool on);
void mica_scheduler_power(struct mica_scheduler *scheduler, bool on, int64_t now);
void mica_scheduler_session(struct mica_scheduler *scheduler, bool active, int64_t now);
void mica_scheduler_probe(struct mica_scheduler *scheduler, int64_t now);

// What to do now. A READ or WRITE must be done, then reported.
struct mica_action mica_scheduler_next(struct mica_scheduler *scheduler, int64_t now);
void mica_scheduler_read_done(struct mica_scheduler *scheduler, enum mica_result result, uint32_t value,
    uint32_t max, int64_t now);
// `applied`: what the device was given, when it isn't the value asked for (a
// backlight's minimum, its OLED guard); the read back then expects it.
void mica_scheduler_write_done(struct mica_scheduler *scheduler, enum mica_result result, uint32_t applied,
    int64_t now);

#endif
