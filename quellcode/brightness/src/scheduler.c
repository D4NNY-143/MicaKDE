// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "scheduler.h"

#include <string.h>

// "Long before anything": far enough in the past that adding an interval
// can't overflow.
#define LONG_AGO (INT64_MIN / 4)

// A `no-answer` probe is tried again 2, 10 and 30 s after the first (§5.5).
static const int64_t probe_retry_ms[] = { 2000, 8000, 20000 };
#define PROBE_RETRIES ((int)(sizeof(probe_retry_ms) / sizeof(probe_retry_ms[0])))

const char *mica_state_name(enum mica_state state)
{
    switch (state) {
    case MICA_STATE_PROBING:
        return "probing";
    case MICA_STATE_READY:
        return "ready";
    case MICA_STATE_UNSUPPORTED:
        return "unsupported";
    case MICA_STATE_NO_ANSWER:
        return "no-answer";
    case MICA_STATE_NO_ACCESS:
        return "no-access";
    case MICA_STATE_NO_BUS:
        return "no-bus";
    case MICA_STATE_NOT_RESPONDING:
        break;
    }
    return "not-responding";
}

static int64_t max64(int64_t a, int64_t b)
{
    return a > b ? a : b;
}

static int64_t min64(int64_t a, int64_t b)
{
    return a < b ? a : b;
}

// Ready, or ready once and not answering now: brightness can be written.
static bool usable(const struct mica_scheduler *scheduler)
{
    return scheduler->state == MICA_STATE_READY || scheduler->state == MICA_STATE_NOT_RESPONDING;
}

static void emit(struct mica_scheduler *scheduler, enum mica_event_kind kind, uint64_t seq, uint32_t value)
{
    struct mica_event event = {
        .kind = kind,
        .state = scheduler->state,
        .seq = seq,
        .value = value,
        .max = scheduler->max,
    };
    scheduler->emit(scheduler->emit_data, &event);
}

static void enter(struct mica_scheduler *scheduler, enum mica_state state)
{
    if (scheduler->state == state) {
        return;
    }
    scheduler->state = state;
    emit(scheduler, MICA_EVENT_STATE, 0, scheduler->confirmed);
}

// A state without brightness: the target and the reads are dropped.
static void leave(struct mica_scheduler *scheduler, enum mica_state state)
{
    scheduler->pending = false;
    scheduler->probe_due = false;
    scheduler->wake_at = MICA_NEVER;
    scheduler->known = false;
    enter(scheduler, state);
}

static void wake(struct mica_scheduler *scheduler, int64_t now)
{
    scheduler->wake_at = now + MICA_WAKE_MS;
    scheduler->grace_until = now + MICA_WAKE_GRACE_MS;
}

void mica_scheduler_init(struct mica_scheduler *scheduler, int64_t now, int64_t boot,
    void (*emit)(void *data, const struct mica_event *event), void *data)
{
    memset(scheduler, 0, sizeof(*scheduler));
    scheduler->emit = emit;
    scheduler->emit_data = data;
    scheduler->write_interval = MICA_WRITE_INTERVAL_MS;
    scheduler->readback_delay = MICA_READBACK_MS;
    scheduler->state = MICA_STATE_PROBING;
    scheduler->last_write = LONG_AGO;
    scheduler->last_read = LONG_AGO;
    scheduler->write_after = LONG_AGO;
    scheduler->power = true;
    scheduler->session = true;
    scheduler->wake_at = MICA_NEVER;
    scheduler->grace_until = LONG_AGO;
    scheduler->probe_due = true;
    scheduler->probe_at = now;
    scheduler->boot_offset = boot - now;
}

void mica_scheduler_clock(struct mica_scheduler *scheduler, int64_t now, int64_t boot)
{
    int64_t offset = boot - now;
    if (offset - scheduler->boot_offset >= MICA_SUSPEND_MS) {
        wake(scheduler, now);
    }
    scheduler->boot_offset = offset;
}

void mica_scheduler_set(struct mica_scheduler *scheduler, uint64_t seq, uint32_t value, int64_t now)
{
    if (seq <= scheduler->last_seq) {
        return; // an old or repeated target
    }
    scheduler->last_seq = seq;
    if (!usable(scheduler)) {
        return;
    }
    uint32_t target = value < scheduler->max ? value : scheduler->max;
    if (scheduler->pending && target == scheduler->target) {
        scheduler->seq = seq;
        return;
    }
    if (!scheduler->pending && scheduler->known && !scheduler->dirty && target == scheduler->confirmed) {
        emit(scheduler, MICA_EVENT_VALUE, seq, target); // already there
        return;
    }
    scheduler->pending = true;
    scheduler->seq = seq;
    scheduler->target = target;
    scheduler->written = false;
    scheduler->rewrites = 0;
    scheduler->since = now;
    scheduler->answered = false;
}

void mica_scheduler_live(struct mica_scheduler *scheduler, bool on)
{
    scheduler->live = on;
}

void mica_scheduler_power(struct mica_scheduler *scheduler, bool on, int64_t now)
{
    if (on && !scheduler->power) {
        wake(scheduler, now);
    }
    scheduler->power = on;
}

void mica_scheduler_session(struct mica_scheduler *scheduler, bool active, int64_t now)
{
    if (active && !scheduler->session) {
        wake(scheduler, now);
    }
    scheduler->session = active;
}

void mica_scheduler_probe(struct mica_scheduler *scheduler, int64_t now)
{
    scheduler->probe_due = true;
    scheduler->probe_at = now;
    scheduler->probe_retries = 0;
}

static struct mica_action wait_until(int64_t at)
{
    return (struct mica_action) { .kind = MICA_ACTION_WAIT, .at = at };
}

static struct mica_action start(struct mica_scheduler *scheduler, struct mica_action action)
{
    scheduler->busy = true;
    scheduler->doing = action;
    return action;
}

static struct mica_action read_now(struct mica_scheduler *scheduler, enum mica_read_kind kind)
{
    return start(scheduler, (struct mica_action) { .kind = MICA_ACTION_READ, .read = kind });
}

// The budget ran out (§5.4): refused if the monitor answered, otherwise it
// isn't responding.
static void give_up(struct mica_scheduler *scheduler)
{
    scheduler->pending = false;
    if (scheduler->answered) {
        emit(scheduler, MICA_EVENT_REFUSED, scheduler->seq, scheduler->confirmed);
    } else {
        enter(scheduler, MICA_STATE_NOT_RESPONDING);
    }
}

struct mica_action mica_scheduler_next(struct mica_scheduler *scheduler, int64_t now)
{
    if (scheduler->busy || !scheduler->power || !scheduler->session) {
        return wait_until(MICA_NEVER);
    }
    if (scheduler->wake_at != MICA_NEVER) {
        return now >= scheduler->wake_at ? read_now(scheduler, MICA_READ_WAKE) : wait_until(scheduler->wake_at);
    }
    if (!usable(scheduler)) {
        if (!scheduler->probe_due) {
            return wait_until(MICA_NEVER);
        }
        return now >= scheduler->probe_at ? read_now(scheduler, MICA_READ_PROBE) : wait_until(scheduler->probe_at);
    }
    if (scheduler->pending) {
        int64_t end = scheduler->since + MICA_BUDGET_MS;
        if (now >= end) {
            give_up(scheduler);
            return mica_scheduler_next(scheduler, now);
        }
        if (!scheduler->written) {
            if (now < scheduler->write_after) {
                return wait_until(min64(scheduler->write_after, end));
            }
            return start(scheduler, (struct mica_action) { .kind = MICA_ACTION_WRITE, .value = scheduler->target });
        }
        if (now < scheduler->readback_at) {
            return wait_until(min64(scheduler->readback_at, end));
        }
        return read_now(scheduler, MICA_READ_BACK);
    }
    if (scheduler->probe_due) {
        return now >= scheduler->probe_at ? read_now(scheduler, MICA_READ_PROBE) : wait_until(scheduler->probe_at);
    }
    if (scheduler->live) {
        int64_t at = max64(scheduler->last_read, scheduler->last_write) + MICA_LIVE_MS;
        return now >= at ? read_now(scheduler, MICA_READ_LIVE) : wait_until(at);
    }
    return wait_until(MICA_NEVER);
}

static void good_read(struct mica_scheduler *scheduler, enum mica_read_kind kind, uint32_t value, uint32_t max,
    int64_t now)
{
    scheduler->failed_reads = 0;
    if (scheduler->wake_at != MICA_NEVER || now < scheduler->grace_until) {
        // Awake: a target waiting since the wake-up gets its whole budget.
        scheduler->since = max64(scheduler->since, now);
    }
    scheduler->wake_at = MICA_NEVER;
    scheduler->grace_until = LONG_AGO;
    if (kind == MICA_READ_PROBE) {
        scheduler->probe_due = false;
        scheduler->probe_retries = 0;
    }
    bool was_ready = scheduler->state == MICA_STATE_READY;
    bool changed = !scheduler->known || value != scheduler->confirmed;
    bool new_max = max != scheduler->max;
    scheduler->confirmed = value;
    scheduler->known = true;
    scheduler->dirty = false;
    scheduler->max = max;
    if (!was_ready) {
        enter(scheduler, MICA_STATE_READY); // carries the value
    } else if (new_max) {
        emit(scheduler, MICA_EVENT_STATE, 0, value);
    }
    if (scheduler->pending) {
        if (scheduler->target > max) {
            scheduler->target = max;
        }
        if (!scheduler->written) {
            return; // a wake-up read before the first write: write as planned
        }
        scheduler->answered = true;
        if (value == scheduler->target) {
            scheduler->pending = false;
            emit(scheduler, MICA_EVENT_VALUE, scheduler->seq, value);
        } else if (kind != MICA_READ_BACK) {
            scheduler->written = false; // the write was lost while asleep: not a rewrite
        } else if (scheduler->rewrites < MICA_REWRITES) {
            ++scheduler->rewrites;
            scheduler->written = false;
        } else {
            scheduler->pending = false;
            emit(scheduler, MICA_EVENT_REFUSED, scheduler->seq, value);
        }
        return;
    }
    if (was_ready && changed && !new_max) {
        emit(scheduler, MICA_EVENT_VALUE, scheduler->last_seq, value);
    }
}

void mica_scheduler_read_done(struct mica_scheduler *scheduler, enum mica_result result, uint32_t value,
    uint32_t max, int64_t now)
{
    enum mica_read_kind kind = scheduler->doing.read;
    scheduler->busy = false;
    scheduler->last_read = now;
    switch (result) {
    case MICA_RESULT_OK:
        good_read(scheduler, kind, value, max, now);
        return;
    case MICA_RESULT_UNSUPPORTED:
        scheduler->failed_reads = 0;
        leave(scheduler, MICA_STATE_UNSUPPORTED);
        return;
    case MICA_RESULT_NO_ACCESS:
        leave(scheduler, MICA_STATE_NO_ACCESS);
        return;
    case MICA_RESULT_NO_BUS:
        leave(scheduler, MICA_STATE_NO_BUS);
        return;
    case MICA_RESULT_BUSY:
        // Another program has the bus: not a failure, try again later.
        if (kind == MICA_READ_WAKE) {
            scheduler->wake_at = now + MICA_BUSY_RETRY_MS;
        } else if (kind == MICA_READ_PROBE) {
            scheduler->probe_at = now + MICA_BUSY_RETRY_MS;
        } else if (kind == MICA_READ_BACK) {
            scheduler->readback_at = now + MICA_BUSY_RETRY_MS;
        }
        return;
    case MICA_RESULT_NO_ANSWER:
        break;
    }
    if (now < scheduler->grace_until) {
        // Waking up (the computer may have slept during this very read): not
        // a failure, and the wake-up read comes first.
        if (kind == MICA_READ_WAKE) {
            scheduler->wake_at = now + MICA_WAKE_MS;
        } else if (kind == MICA_READ_BACK) {
            scheduler->readback_at = now + scheduler->readback_delay;
        }
        return;
    }
    if (kind == MICA_READ_WAKE) {
        scheduler->wake_at = MICA_NEVER;
    }
    if (!usable(scheduler)) {
        enter(scheduler, MICA_STATE_NO_ANSWER);
        if (kind == MICA_READ_PROBE && scheduler->probe_retries < PROBE_RETRIES) {
            scheduler->probe_at = now + probe_retry_ms[scheduler->probe_retries++];
        } else if (kind == MICA_READ_PROBE) {
            scheduler->probe_due = false; // until something changes (§5.5)
        }
        return;
    }
    if (kind == MICA_READ_BACK) {
        scheduler->readback_at = now + scheduler->readback_delay;
    } else if (kind == MICA_READ_PROBE) {
        scheduler->probe_due = false;
    }
    if (++scheduler->failed_reads >= MICA_FAILED_READS && scheduler->state == MICA_STATE_READY) {
        scheduler->pending = false;
        enter(scheduler, MICA_STATE_NOT_RESPONDING);
    }
}

void mica_scheduler_write_done(struct mica_scheduler *scheduler, enum mica_result result, uint32_t applied,
    int64_t now)
{
    uint32_t value = scheduler->doing.value;
    scheduler->busy = false;
    switch (result) {
    case MICA_RESULT_OK:
        scheduler->last_write = now;
        scheduler->write_after = now + scheduler->write_interval;
        scheduler->dirty = true;
        if (scheduler->pending && value == scheduler->target) {
            scheduler->target = applied;
            scheduler->written = true;
            scheduler->readback_at = now + scheduler->readback_delay;
        }
        return;
    case MICA_RESULT_NO_ANSWER:
        // Nobody acknowledged: try again after the interval, within the
        // budget.
        scheduler->last_write = now;
        scheduler->write_after = now + scheduler->write_interval;
        scheduler->dirty = true;
        scheduler->written = false;
        return;
    case MICA_RESULT_BUSY:
        scheduler->write_after = now + MICA_BUSY_RETRY_MS;
        return;
    case MICA_RESULT_NO_ACCESS:
        leave(scheduler, MICA_STATE_NO_ACCESS);
        return;
    case MICA_RESULT_NO_BUS:
        leave(scheduler, MICA_STATE_NO_BUS);
        return;
    case MICA_RESULT_UNSUPPORTED:
        break;
    }
    leave(scheduler, MICA_STATE_UNSUPPORTED);
}
