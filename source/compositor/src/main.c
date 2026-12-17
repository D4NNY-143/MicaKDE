// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "server.h"
#include "error_screen.h"
#include "lock_state.h"
#include "supervisor.h"
#include "render/renderer.h"

#include <getopt.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <wlr/util/log.h>

static void print_usage(const char *program)
{
    printf("Usage: %s [--supervise] [-s command]\n"
           "\n"
           "  -s command   runs the command at startup (e.g. the shell: -s mica-shell)\n"
           "               and restarts it if it exits with an error\n"
           "  --supervise  the real session (mica-session): a separate process holds\n"
           "               the Wayland socket and restarts the compositor if it crashes;\n"
           "               Qt and KDE apps reconnect\n"
           "  -h           shows this help\n"
           "\n"
           "Environment variables:\n"
           "  MICA_TERMINAL      terminal for Alt/Super+Enter, unless one is chosen in\n"
           "                     Settings (default: xdg-terminal-exec)\n"
           "  MICA_SCALE         output scale (e.g. 1.25, or DP-1=1.5,HDMI-A-1=1);\n"
           "                     without it, Mica picks one from each output's DPI\n"
           "  MICA_VRR=1|0       variable refresh rate always on, or never\n"
           "  MICA_LATCH=0       draw as soon as the vblank arrives, instead of as late\n"
           "                     as possible before the next one (late latching)\n"
           "  MICA_LATCH_MARGIN  minimum late-latching margin in ms (default 1)\n"
           "  MICA_SCANOUT=0     no direct scanout for full-screen apps\n"
           "  MICA_READY_WAIT=0  apply app commits right away, even if their GPU hasn't\n"
           "                     finished (the frame waits for it: for comparison)\n"
           "  MICA_REALTIME=0    no realtime scheduling for the compositor\n"
           "  MICA_SCREEN_OFF    idle minutes before locking and turning screens off (default 10, 0: never;\n"
           "                     otherwise screen-off= in ~/.config/mica/mica.conf)\n"
           "  MICA_LOCK_ON_IDLE=0  when idle, turn screens off without locking\n"
           "  MICA_LOCK          locker to use instead of mica-lock\n"
           "  MICA_POLKIT_AGENT  polkit agent to start instead of mica-polkit-agent, 0: none\n"
           "                     (by default only in a real session; polkit-agent= in mica.conf)\n"
           "  MICA_BLUETOOTH     Bluetooth daemon to start instead of mica-bluetooth, 0: none\n"
           "                     (by default only in a real session)\n"
           "  MICA_UPDATE_DAEMON update daemon to start instead of mica-update-daemon, 0: none\n"
           "                     (by default only in a real session)\n"
           "  MICA_VULKAN_VALIDATION=1  Vulkan validation layers (for development)\n"
           "  MICA_SKIP_VULKAN_CLEANUP=1  diagnostic: skip explicit Vulkan cleanup on exit\n"
           "  MICA_NATURAL_SCROLL=0  classic touchpad scrolling\n"
           "  MICA_STATS=1       every 2 s, per output: fps, frame cost, latency, missed vblanks\n"
           "  MICA_DEBUG=1       verbose log\n"
           "  XKB_DEFAULT_LAYOUT keyboard layout (e.g. it)\n",
        program);
}

int main(int argc, char *argv[])
{
    for (int i = 1; i < argc; ++i) {
        if (strcmp(argv[i], "--supervise") == 0) {
            return mica_supervise(argc, argv);
        }
    }

    const char *startup = NULL;
    const char *lock_state_text = NULL;
    // Passed only by the supervisor (supervisor.c), never documented for users.
    enum { OPTION_LOCK_STATE = 256 };
    static const struct option long_options[] = {
        { MICA_LOCK_STATE_OPTION, required_argument, NULL, OPTION_LOCK_STATE },
        { NULL, 0, NULL, 0 },
    };
    int option;
    while ((option = getopt_long(argc, argv, "s:h", long_options, NULL)) != -1) {
        switch (option) {
        case 's':
            startup = optarg;
            break;
        case OPTION_LOCK_STATE:
            lock_state_text = optarg;
            break;
        case 'h':
            print_usage(argv[0]);
            return 0;
        default:
            print_usage(argv[0]);
            return 1;
        }
    }

    // wl_event_loop_add_signal() blocks a signal only on the calling thread.
    // Vulkan/DRM may start worker threads *before* the event loop registers
    // its handlers. Block SIGUSR1 (redraw) and SIGINT/SIGTERM (clean exit,
    // server.c) before initializing those libraries, so their threads inherit
    // the mask and process-directed signals reach Wayland's signalfd instead
    // of taking the default action (terminating without a clean exit).
    // Mica's fork/exec helpers clear signal masks in launched applications.
    sigset_t handled_signals;
    sigemptyset(&handled_signals);
    sigaddset(&handled_signals, SIGUSR1);
    sigaddset(&handled_signals, SIGINT);
    sigaddset(&handled_signals, SIGTERM);
    if (sigprocmask(SIG_BLOCK, &handled_signals, NULL) != 0) {
        perror("mica-compositor: cannot block signals");
        return 1;
    }

    // The shared lock state comes first, before anything can be shown or any
    // child started. A supervised compositor that cannot keep it could not
    // record a later lock either: end the session instead of running without.
    struct mica_lock_state *lock_state = NULL;
    if (lock_state_text) {
        lock_state = mica_lock_state_map(mica_lock_state_parse_fd(lock_state_text));
        if (!lock_state) {
            fprintf(stderr, "mica-compositor: the supervisor's lock state is unusable; "
                "ending the session\n");
            return MICA_EXIT_LOCK_UNSAFE;
        }
    }

    // Late latching wakes the compositor at a precise moment before the
    // vblank: the kernel must not round timers (50 µs by default).
    prctl(PR_SET_TIMERSLACK, 1UL, 0UL, 0UL, 0UL);

    const char *debug = getenv("MICA_DEBUG");
    wlr_log_init(debug && *debug ? WLR_DEBUG : WLR_INFO, NULL);

    bool unsupported_gpu = false;
    bool init_device_lost = false;
    struct mica_server *server = mica_server_create(&unsupported_gpu, &init_device_lost);
    if (init_device_lost) {
        return MICA_EXIT_DEVICE_LOST;
    }
    if (unsupported_gpu) {
        return MICA_EXIT_UNSUPPORTED_GPU;
    }
    if (server) {
        server->lock_state = lock_state;
    }
    if (!server || !mica_server_start(server, startup)) {
        return 1;
    }
    mica_server_run(server);
    bool device_lost = mica_vulkan_device_lost(server->vulkan);
    bool terminal_error = mica_vulkan_terminal_failure(server->vulkan);
    mica_server_destroy(server);
    return device_lost ? MICA_EXIT_DEVICE_LOST : (terminal_error ? 1 : 0);
}
