// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

// mica-bluetooth: the only process of Mica that talks to BlueZ
// (docs/bluetooth.md §6). The compositor starts it and restarts it if it
// crashes; it serves org.mica.Bluetooth to Settings, the shell and
// mica-audio.
//
// Exit codes: 0 on SIGTERM, 1 on an error, 2 when another instance already
// owns org.mica.Bluetooth (the compositor doesn't restart it then).
//
// The test build (mica-bluetooth-testing, never installed) trusts the
// tests' UI executable instead of Mica's, and reads MICA_RFKILL and
// MICA_SYSFS in place of /dev/rfkill and /sys.

#include "daemon.h"

#include "alloc/alloc.h"
#include "config.h"
#include "log.h"

#include <errno.h>
#include <limits.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

// Mica's UI (§7.3): the installed mica-shell and mica-settings, and, for a
// daemon run from its build directory, the ones built next to it.
static const char *const *ui_executables(void)
{
#ifdef MICA_BLUETOOTH_TESTING
    // And the executable a test runs in when that isn't its own: Valgrind's
    // tool (tests/bluetooth/trust.h).
    static const char *testing[] = { MICA_BT_TEST_UI, MICA_BT_TEST_CLIENT, MICA_BT_TEST_SHELL, NULL, NULL };
    const char *trusted = secure_getenv("MICA_BT_TRUSTED_EXE");
    if (trusted && *trusted == '/') {
        testing[3] = trusted;
    }
    return testing;
#else
    static const char *const installed[] = { MICA_BT_SHELL, MICA_BT_SETTINGS, NULL };
#ifdef MICA_BT_BUILD_SELF
    static const char *const built[] = { MICA_BT_SHELL, MICA_BT_SETTINGS, MICA_BT_BUILD_SHELL, MICA_BT_BUILD_SETTINGS,
        NULL };
    char self[PATH_MAX];
    ssize_t length = readlink("/proc/self/exe", self, sizeof(self) - 1);
    if (length > 0) {
        self[length] = '\0';
        if (strcmp(self, MICA_BT_BUILD_SELF) == 0) {
            return built;
        }
    }
#endif
    return installed;
#endif
}

static const char *test_path(const char *variable, const char *fallback)
{
#ifdef MICA_BLUETOOTH_TESTING
    const char *path = secure_getenv(variable);
    if (path && *path) {
        return path;
    }
#endif
    return fallback;
}

// A search lease's time limit (§6.6): 3 minutes; the tests' is shorter.
static uint64_t search_limit_us(void)
{
#ifdef MICA_BLUETOOTH_TESTING
    const char *ms = secure_getenv("MICA_BT_SEARCH_LIMIT_MS");
    if (ms && *ms) {
        return strtoull(ms, NULL, 10) * 1000ULL;
    }
#endif
    return 180 * 1000000ULL;
}

static uint64_t search_restart_window_us(void)
{
#ifdef MICA_BLUETOOTH_TESTING
    const char *ms = secure_getenv("MICA_BT_RESTART_WINDOW_MS");
    if (ms && *ms) {
        return strtoull(ms, NULL, 10) * 1000ULL;
    }
#endif
    return 60 * 1000000ULL;
}

static int on_signal(sd_event_source *source, const struct signalfd_siginfo *info, void *data)
{
    struct mica_bt_daemon *d = data;
    // A pairing in progress stops on the device too.
    if (d->pairing) {
        mica_bt_operation_cancel(d, d->pairing, NULL);
    }
    return sd_event_exit(sd_event_source_get_event(source), 0);
}

// Retry /dev/rfkill registration after startup errors. While it remains
// unavailable, periodic refreshes still track platform switch changes.
static void try_rfkill_watch(struct mica_bt_daemon *d);

static int on_rfkill_retry(sd_event_source *source, uint64_t usec, void *data)
{
    struct mica_bt_daemon *d = data;
    d->rfkill_retry = sd_event_source_disable_unref(d->rfkill_retry);
    try_rfkill_watch(d);
    return 0;
}

static void try_rfkill_watch(struct mica_bt_daemon *d)
{
    int r = mica_bt_rfkill_watch(d);
    mica_bt_platform_refresh(d);
    if (r >= 0) {
        return;
    }
    mica_bt_log("rfkill watch: %s (retrying)", strerror(-r));
    if (!d->rfkill_retry) {
        r = sd_event_add_time_relative(d->event, &d->rfkill_retry, CLOCK_MONOTONIC,
            5000000ULL, 0, on_rfkill_retry, d);
        if (r < 0) {
            mica_bt_log("rfkill retry timer: %s", strerror(-r));
        }
    }
}

int main(void)
{
    static struct mica_bt_daemon d;
    d.sysfs = test_path("MICA_SYSFS", "/sys");
    d.rfkill = test_path("MICA_RFKILL", "/dev/rfkill");
    d.ui = ui_executables();
    d.search.limit_us = search_limit_us();
    d.search.restart_window_us = search_restart_window_us();

    struct mica_config settings;
    mica_config_read(&settings);
    const char *chosen = mica_config_get(&settings, "bluetooth-adapter", "");
    d.chosen = *chosen ? mica_strdup(chosen) : NULL;
    mica_config_finish(&settings);

    sigset_t mask;
    sigemptyset(&mask);
    sigaddset(&mask, SIGTERM);
    sigaddset(&mask, SIGINT);
    sigprocmask(SIG_BLOCK, &mask, NULL);
    signal(SIGPIPE, SIG_IGN);

    int r = sd_event_default(&d.event);
    if (r >= 0) {
        r = sd_event_add_signal(d.event, NULL, SIGTERM, on_signal, &d);
    }
    if (r >= 0) {
        r = sd_event_add_signal(d.event, NULL, SIGINT, on_signal, &d);
    }
    if (r < 0) {
        mica_bt_log("event loop: %s", strerror(-r));
        return 1;
    }
    r = sd_bus_open_system(&d.system);
    if (r >= 0) {
        r = sd_bus_attach_event(d.system, d.event, 0);
    }
    if (r < 0) {
        mica_bt_log("system bus: %s", strerror(-r));
        return 1;
    }
    r = sd_bus_open_user(&d.session);
    if (r >= 0) {
        r = sd_bus_attach_event(d.session, d.event, 0);
    }
    if (r < 0) {
        mica_bt_log("session bus: %s", strerror(-r));
        return 1;
    }
    r = mica_bt_service_start(&d);
    if (r == -EEXIST || r == -EALREADY) {
        mica_bt_log("another instance owns " MICA_BT_NAME);
        return 2;
    }
    if (r < 0) {
        mica_bt_log(MICA_BT_NAME ": %s", strerror(-r));
        return 1;
    }
    if ((r = mica_bt_agent_start(&d)) < 0) {
        mica_bt_log("agent: %s", strerror(-r));
        return 1;
    }
    mica_bt_session_start(&d);
    if ((r = mica_bt_bluez_start(&d)) < 0) {
        mica_bt_log("following BlueZ: %s", strerror(-r));
        return 1;
    }
    try_rfkill_watch(&d);
    mica_bt_flush(&d);

    r = sd_event_loop(d.event);
    // CancelPairing and the replies go out before leaving.
    sd_bus_flush(d.system);
    sd_bus_flush(d.session);
    mica_bt_clear(&d);
    mica_bt_search_free(&d);
    mica_bt_agent_free(&d);
    mica_bt_model_free(&d);
    sd_bus_slot_unref(d.session_call);
    sd_event_source_disable_unref(d.session_retry);
    sd_event_source_disable_unref(d.managed_retry);
    free(d.login_session);
    sd_event_source_disable_unref(d.flush);
    sd_event_source_disable_unref(d.rfkill_watch);
    sd_event_source_disable_unref(d.rfkill_retry);
    sd_bus_flush_close_unref(d.system);
    sd_bus_flush_close_unref(d.session);
    sd_event_unref(d.event);
    return r < 0 ? 1 : 0;
}
