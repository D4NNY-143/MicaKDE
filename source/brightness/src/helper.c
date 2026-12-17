// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "helper.h"

#include <stdint.h>
#include <stdio.h>
#include <string.h>

static void send_event(void *data, const struct mica_event *event)
{
    struct mica_helper *helper = data;
    char line[MICA_LINE_MAX];
    mica_format_event(line, sizeof(line), event);
    helper->send(helper->send_data, line);
}

static int64_t monotonic(struct mica_helper *helper)
{
    return helper->clock->monotonic(helper->clock->data);
}

// Both clocks, so a suspend is noticed before anything else is decided.
static int64_t tick(struct mica_helper *helper)
{
    int64_t now = monotonic(helper);
    mica_scheduler_clock(&helper->scheduler, now, helper->clock->boottime(helper->clock->data));
    return now;
}

void mica_helper_init_backend(struct mica_helper *helper, struct mica_backend backend, int64_t write_interval,
    int64_t readback_delay, struct mica_clock *clock, void (*send)(void *data, const char *line), void *data)
{
    memset(helper, 0, sizeof(*helper));
    helper->backend = backend;
    helper->clock = clock;
    helper->send = send;
    helper->send_data = data;
    mica_scheduler_init(&helper->scheduler, monotonic(helper), clock->boottime(clock->data), send_event, helper);
    helper->scheduler.write_interval = write_interval;
    helper->scheduler.readback_delay = readback_delay;
}

static enum mica_result ddc_read(void *data, uint32_t *value, uint32_t *max)
{
    struct mica_helper *helper = data;
    uint16_t v = 0, m = 0;
    enum mica_result result = mica_ddc_read(&helper->transport, helper->clock, &v, &m, NULL);
    *value = v;
    *max = m;
    return result;
}

static enum mica_result ddc_write(void *data, uint32_t value, uint32_t *applied)
{
    struct mica_helper *helper = data;
    *applied = value;
    return mica_ddc_write(&helper->transport, helper->clock, value > UINT16_MAX ? UINT16_MAX : (uint16_t)value, NULL);
}

void mica_helper_init(struct mica_helper *helper, struct mica_transport transport, struct mica_clock *clock,
    void (*send)(void *data, const char *line), void *data)
{
    struct mica_backend backend = { .read = ddc_read, .write = ddc_write, .data = helper };
    mica_helper_init_backend(helper, backend, MICA_WRITE_INTERVAL_MS, MICA_READBACK_MS, clock, send, data);
    helper->transport = transport;
}

void mica_helper_line(struct mica_helper *helper, const char *line)
{
    struct mica_command command = mica_parse_command(line);
    int64_t now = tick(helper);
    switch (command.kind) {
    case MICA_COMMAND_SET:
        mica_scheduler_set(&helper->scheduler, command.seq, command.value, now);
        break;
    case MICA_COMMAND_LIVE:
        mica_scheduler_live(&helper->scheduler, command.on);
        break;
    case MICA_COMMAND_POWER:
        if (command.on && !helper->scheduler.power && helper->power_on) {
            helper->power_on(helper->power_data);
        }
        mica_scheduler_power(&helper->scheduler, command.on, now);
        break;
    case MICA_COMMAND_SESSION:
        mica_scheduler_session(&helper->scheduler, command.on, now);
        break;
    case MICA_COMMAND_PROBE:
        mica_scheduler_probe(&helper->scheduler, now);
        break;
    case MICA_COMMAND_INVALID:
        fprintf(stderr, "mica-brightness: unknown line \"%s\"\n", line);
        break;
    }
}

static void feed_line(void *data, const char *line)
{
    mica_helper_line(data, line);
}

void mica_helper_feed(struct mica_helper *helper, const char *bytes, size_t length)
{
    mica_line_reader_feed(&helper->reader, bytes, length, feed_line, helper);
}

int64_t mica_helper_run(struct mica_helper *helper)
{
    int64_t now = tick(helper);
    struct mica_action action = mica_scheduler_next(&helper->scheduler, now);
    if (action.kind == MICA_ACTION_WAIT) {
        return action.at;
    }
    // The compositor's watchdog measures from `busy` (§6).
    helper->send(helper->send_data, "busy\n");
    struct mica_backend *backend = &helper->backend;
    if (action.kind == MICA_ACTION_READ) {
        uint32_t value = 0;
        uint32_t max = 0;
        enum mica_result result = backend->read(backend->data, &value, &max);
        helper->send(helper->send_data, "idle\n");
        mica_scheduler_read_done(&helper->scheduler, result, value, max, tick(helper));
    } else {
        uint32_t applied = action.value;
        enum mica_result result = backend->write(backend->data, action.value, &applied);
        helper->send(helper->send_data, "idle\n");
        mica_scheduler_write_done(&helper->scheduler, result, applied, tick(helper));
    }
    return monotonic(helper);
}
