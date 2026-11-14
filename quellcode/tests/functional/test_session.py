# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

"""The session: lock and unlock, outputs turned off and on, and the
supervisor restarting the compositor after a crash (locked too)."""

import os
import select
import signal
import socket
import subprocess
import struct
import tempfile
import time
import unittest

from harness import TIME_SCALE, Session, tool


def child_compositor(supervisor_pid):
    """Il compositor avviato dal supervisore (suo figlio)."""
    for pid in os.listdir("/proc"):
        if not pid.isdigit():
            continue
        try:
            with open(f"/proc/{pid}/stat") as stat:
                fields = stat.read().rsplit(")", 1)[1].split()
            with open(f"/proc/{pid}/comm") as comm:
                name = comm.read().strip()
        except OSError:
            continue
        if int(fields[1]) == supervisor_pid and name == "mica-compositor":
            return int(pid)
    return None


class Lock(unittest.TestCase):
    def test_lock_hides_windows_and_unlock_restores_focus(self):
        with Session(lock_hold_ms=1500) as mica:
            window = mica.open_window()
            mica.wait_for(lambda s: s["focused"] == window)
            mica.command("lock")
            state = mica.wait_for(lambda s: s["locked"], what="locked")
            self.assertIsNone(state["focused"]) # no window has the keyboard
            state = mica.wait_for(lambda s: not s["locked"], timeout=6, what="unlocked")
            mica.wait_for(lambda s: s["focused"] == window, what="focus goes back to the window")

    def test_screen_dump_during_lock_does_not_reveal_windows(self):
        """Output capture must display only the lock surface."""
        with Session(lock_hold_ms=5000) as mica:
            mica.open_window()
            mica.command("lock")
            mica.wait_for(lambda s: s["locked"], what="session locked")
            # The test locker paints #102040; wait until it is fully locked.
            mica.wait_for_log("mica-testlock: locked")
            image = mica.pixels()
            self.assertEqual(image.at(image.width // 2, image.height // 2), (16, 32, 64))

    def test_hidden_window_resize_border_does_not_steal_lock_pointer(self):
        """Mouse motion at an invisible desktop resize border must reach the locker.

        Before the fix, resize_border_at() still walks disabled window children,
        chooses an east/west resize cursor, clears pointer focus and returns.
        This is why the lock screen can display a resize arrow over empty space.
        """
        with Session(lock_hold_ms=8000, env={"MICA_TESTLOCK_LOG_POINTER": "1"}) as mica:
            window = mica.open_window(400, 300, decorated=True)
            frame = mica.state().window(window)
            x = frame["x"] + frame["w"] + 4
            y = frame["y"] + frame["h"] // 2
            # Start outside the invisible resize band so that the second
            # move crosses into it only after the lock surface has mapped.
            mica.input("move", x + 60, y)
            mica.command("lock")
            mica.wait_for(lambda s: s["locked"], what="locked")
            mica.wait_for_log("mica-testlock: locked")
            # Ensure the opaque lock surface has actually committed.
            mica.wait_for(lambda _: mica.pixels().at(10, 10) == (16, 32, 64),
                          what="mapped lock surface", read_state=False)
            mica.input("move", x, y)
            mica.wait_for_log(f"mica-testlock: pointer-motion {x} {y}", timeout=3)
            self.assertTrue(mica.state()["locked"], "pointer movement must not unlock")


    def test_stationary_pointer_click_reaches_new_lock_surface(self):
        """Pointer focus is assigned when the lock surface maps, without motion."""
        with Session(lock_hold_ms=6000, env={"MICA_TESTLOCK_LOG_POINTER": "1"}) as mica:
            mica.input("move", 350, 260)
            mica.command("lock")
            mica.wait_for_log("mica-testlock: locked")
            mica.wait_for(lambda _: mica.pixels().at(10, 10) == (16, 32, 64),
                          what="mapped lock surface", read_state=False)
            # Do not move the mouse after locking: a missing map-time retarget
            # cannot be hidden by the normal pointer-motion event path.
            mica.input("click")
            mica.wait_for_log("mica-testlock: pointer-button 272 1", timeout=3)
            mica.wait_for_log("mica-testlock: pointer-button 272 0", timeout=3)
            self.assertTrue(mica.state()["locked"])

    def test_keyboard_move_size_is_cancelled_before_lock(self):
        """Keyboard Move/Size must not steal the locker's password keystrokes."""
        for mode in ("move", "resize"):
            with self.subTest(mode=mode):
                with Session(lock_hold_ms=10000, env={"MICA_TESTLOCK_LOG_KEYBOARD": "1"}) as mica:
                    window = mica.open_window(400, 300, decorated=True)
                    mica.wait_for(lambda s: s["focused"] == window)
                    original = mica.state().window(window)
                    mica.command(f"window active {mode}")
                    # The headless backend has no physical keyboard. mica-input
                    # normally disconnects after each gesture, so the seat has
                    # no keyboard when the locker maps. Keep one virtual device
                    # connected throughout the lock, as a real keyboard would.
                    # The checkpoint roundtrip proves that it was registered.
                    keyboard = subprocess.Popen(
                        [tool("mica-input"), "checkpoint"], env=mica.client_env,
                        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                        stderr=subprocess.PIPE, text=True)
                    try:
                        ready, _, _ = select.select([keyboard.stdout], [], [], 5 * TIME_SCALE)
                        self.assertTrue(ready, "virtual keyboard did not register")
                        self.assertEqual(keyboard.stdout.readline().strip(), "READY")
                        mica.command("lock")
                        mica.wait_for_log("mica-testlock: locked")
                        # Check actual wl_keyboard focus before delivering a key.
                        mica.wait_for_log("mica-testlock: keyboard-enter", timeout=5)
                        mica.input("key", "Right")
                        # Linux input-event-codes: KEY_RIGHT = 106.
                        mica.wait_for_log("mica-testlock: keyboard-key 106 1", timeout=3)
                        self.assertTrue(mica.state()["locked"])
                        frame = mica.state().window(window)
                        self.assertEqual(tuple(frame[k] for k in ("x", "y", "w", "h")),
                                         tuple(original[k] for k in ("x", "y", "w", "h")))
                    finally:
                        if keyboard.poll() is None:
                            keyboard.terminate()
                        keyboard.communicate(timeout=5)

    def test_lock_pointer_retargets_after_output_layout_change(self):
        """A cursor relocated to a surviving output must be able to click without moving."""
        with Session(lock_hold_ms=8000, env={"MICA_TESTLOCK_LOG_POINTER": "1"}) as mica:
            mica.command("test-output add 640x480")
            mica.wait_for(lambda s: len(s["outputs"]) == 2, what="two headless outputs")
            mica.randr("--output", "HEADLESS-2", "--pos", "1920,0")
            mica.input("move", 2000, 100)
            mica.command("lock")
            mica.wait_for_log("mica-testlock: locked")
            mica.command("test-output remove HEADLESS-2")
            mica.wait_for(lambda s: len(s["outputs"]) == 1, what="second output removed")
            # A fresh click, not a motion event, must reach the remaining locker.
            mica.input("click")
            mica.wait_for_log("mica-testlock: pointer-button 272 1", timeout=3)
            self.assertTrue(mica.state()["locked"])

    def test_missing_locker_never_exposes_desktop(self):
        # A failed launcher must hide windows and revoke keyboard focus even
        # when no ext-session-lock client has connected.
        with Session(env={"MICA_LOCK": "/nonexistent/mica-test-lock-missing"}) as mica:
            window = mica.open_window()
            mica.wait_for(lambda s: s["focused"] == window)
            mica.command("lock")
            state = mica.wait_for(lambda s: s["locked"], what="locked without locker")
            self.assertIsNone(state["focused"])
            image = mica.pixels()
            self.assertEqual(image.at(image.width // 2, image.height // 2), (0, 0, 0))
            self.assertIn("Locking the screen", mica.log_text())

    def test_locker_exits_without_registering_stays_locked(self):
        with Session(env={"MICA_LOCK": "exit 1"}) as mica:
            mica.open_window()
            mica.command("lock")
            mica.wait_for(lambda s: s["locked"])
            time.sleep(0.3)
            self.assertTrue(mica.state()["locked"])
            self.assertIsNone(mica.state()["focused"])

    def test_repeated_requests_do_not_launch_duplicate_lockers(self):
        with tempfile.TemporaryDirectory(prefix="mica-lock-retries-") as directory:
            attempts = os.path.join(directory, "attempts")
            with Session(env={"MICA_LOCK": f"echo launch >> '{attempts}'; exit 1"}) as mica:
                mica.command("lock")
                mica.wait_for(lambda _: os.path.exists(attempts), read_state=False, what="first launcher")
                for _ in range(4):
                    mica.command("lock")
                time.sleep(0.4)
                with open(attempts) as record:
                    self.assertEqual(len(record.readlines()), 1, "duplicate lockers were launched")
                def attempted_twice(_):
                    if not os.path.exists(attempts):
                        return False
                    with open(attempts) as record:
                        return len(record.readlines()) >= 2
                mica.wait_for(attempted_twice, read_state=False, timeout=9, what="automatic retry")
                self.assertTrue(mica.state()["locked"])

    def test_nonregistering_live_locker_is_stopped_before_retry(self):
        # A locker that stays alive without ext-session-lock registration must
        # be terminated before launching its replacement.
        with tempfile.TemporaryDirectory(prefix="mica-lock-live-") as directory:
            attempts = os.path.join(directory, "attempts")
            launcher = f"echo $$ >> '{attempts}'; exec sleep 30"
            with Session(env={"MICA_LOCK": launcher}) as mica:
                mica.command("lock")
                def pids():
                    if not os.path.exists(attempts):
                        return []
                    with open(attempts) as record:
                        return [int(line.strip()) for line in record if line.strip()]
                mica.wait_for(lambda _: len(pids()) >= 1, read_state=False, what="first live launcher")
                first_pid = pids()[0]
                mica.wait_for(lambda _: len(pids()) >= 2, read_state=False,
                              timeout=9, what="replacement live launcher")
                self.assertNotEqual(first_pid, pids()[1])
                with self.assertRaises(ProcessLookupError):
                    os.kill(first_pid, 0)
                self.assertTrue(mica.state()["locked"])
                self.assertIsNone(mica.state()["focused"])

    def test_nonregistering_locker_recovers_when_available(self):
        with tempfile.TemporaryDirectory(prefix="mica-lock-recovery-") as directory:
            ready = os.path.join(directory, "ready")
            attempts = os.path.join(directory, "attempts")
            # Wait for the first failed attempt BEFORE making the test locker
            # available, so the test cannot pass without a genuine retry.
            launcher = (f"echo launch >> '{attempts}'; "
                        f"if [ -e '{ready}' ]; then exec '{tool('mica-testlock')}' 2000; else exit 1; fi")
            with Session(env={"MICA_LOCK": launcher}) as mica:
                mica.command("lock")
                mica.wait_for(lambda _: os.path.exists(attempts), read_state=False,
                              what="first failed locker launch")
                with open(ready, "w"):
                    pass
                mica.wait_for_log("mica-testlock: locked", timeout=14)
                mica.wait_for(lambda s: not s["locked"], timeout=9, what="locker unlocks")
                # The original 5-second watchdog must have been disarmed,
                # otherwise it could re-lock the already unlocked desktop.
                time.sleep(5.5)
                self.assertFalse(mica.state()["locked"])
                self.assertEqual(mica.log_text().count("Locking the screen:"), 2,
                                 "the retry timer should stop on registration")

    def test_failed_locker_uses_five_fast_attempts_then_cools_down(self):
        with tempfile.TemporaryDirectory(prefix="mica-lock-throttle-") as directory:
            attempts = os.path.join(directory, "attempts")
            with Session(env={"MICA_LOCK": f"echo launch >> '{attempts}'; exit 1"}) as mica:
                mica.command("lock")
                def launch_count():
                    if not os.path.exists(attempts):
                        return 0
                    with open(attempts) as record:
                        return len(record.readlines())
                mica.wait_for(lambda _: launch_count() == 5, read_state=False,
                              timeout=30, what="five unsuccessful locker launches")
                time.sleep(5.5)
                self.assertEqual(launch_count(), 5, "cooldown must suppress the sixth fast launch")
                self.assertTrue(mica.state()["locked"])
                self.assertIsNone(mica.state()["focused"])

    def test_registered_locker_crash_is_retried(self):
        with tempfile.TemporaryDirectory(prefix="mica-lock-crash-") as directory:
            pid_path = os.path.join(directory, "locker.pid")
            launcher = f"echo $$ > '{pid_path}'; exec '{tool('mica-testlock')}' 20000"
            with Session(env={"MICA_LOCK": launcher}) as mica:
                mica.command("lock")
                mica.wait_for_log("mica-testlock: locked")
                with open(pid_path) as record:
                    first_pid = int(record.read().strip())
                os.kill(first_pid, signal.SIGKILL)
                def relaunched(_):
                    try:
                        with open(pid_path) as record:
                            return int(record.read().strip()) != first_pid
                    except (OSError, ValueError):
                        return False
                mica.wait_for(relaunched, read_state=False, timeout=9,
                              what="new locker after previous registered locker crashed")
                self.assertTrue(mica.state()["locked"])
                self.assertGreaterEqual(mica.log_text().count("Locking the screen:"), 2)

    def test_volume_keys_work_while_locked(self):
        with Session(lock_hold_ms=3000) as mica:
            shell = mica.fake_shell()
            mica.command("lock")
            mica.wait_for(lambda s: s["locked"])
            mica.keys("XF86AudioRaiseVolume", "XF86AudioPlay")
            shell.wait_for("media play-pause")
            self.assertEqual(shell.received("volume"), ["volume up"])

    def test_screens_off_and_on_while_locked(self):
        with Session(lock_hold_ms=4000) as mica:
            window = mica.open_window()
            mica.command("lock")
            mica.wait_for(lambda s: s["locked"])
            mica.command("test-power off")
            mica.wait_for(lambda s: not s.output["powered"], what="screen off")
            mica.command("test-power on")
            mica.wait_for(lambda s: s.output["powered"], what="screen back on")
            mica.wait_for(lambda s: not s["locked"], timeout=8, what="unlocked")
            self.assertTrue(mica.state().has(window))


class VulkanShutdown(unittest.TestCase):
    """Headless shutdown smoke tests; physical DRM/KMS regression tests are separate."""

    @staticmethod
    def shutdown_env():
        # Opt-in on the dedicated GPU runners; generic CI may lack the layer.
        return {"MICA_VULKAN_VALIDATION": "1"} if os.environ.get("MICA_SHUTDOWN_VALIDATE") == "1" else {}

    def assert_cleanup_complete(self, mica):
        self.assertEqual(mica.process.wait(timeout=20), 0)
        log = mica.log_text()
        self.assertIn("Shutdown: releasing Vulkan renderer, allocator and device", log)
        self.assertEqual(log.count("Shutdown: Vulkan resource cleanup complete"), 1, log[-3000:])
        self.assertNotIn("Shutdown: skipping Vulkan resource cleanup", log)
        return log

    def test_normal_logout_releases_gpu_resources(self):
        with Session(env=self.shutdown_env()) as mica:
            mica.open_window()
            os.kill(mica.process.pid, signal.SIGTERM)
            self.assert_cleanup_complete(mica)

    def test_supervised_logout_does_not_restart(self):
        # SIGTERM goes to the compositor child, not to its supervisor: this
        # exercises the normal "Sign out" path and its zero-exit detection.
        with Session(supervise=True, env=self.shutdown_env()) as mica:
            mica.open_window()
            pid = child_compositor(mica.process.pid)
            self.assertIsNotNone(pid, "the supervised compositor must be running")
            os.kill(pid, signal.SIGTERM)
            log = self.assert_cleanup_complete(mica)
            self.assertNotIn("mica-supervise: restarting it", log)
            self.assertNotIn("mica-supervise: the compositor crashed", log)
            self.assertEqual(log.count("Mica running on WAYLAND_DISPLAY="), 1, log[-3000:])

    def test_repeated_normal_logout(self):
        # Keep generic CI short; dedicated hardware CI runs thirty iterations
        # with Vulkan validation enabled, with a window alive at shutdown.
        cycles = int(os.environ.get("MICA_SHUTDOWN_STRESS_CYCLES", "3"))
        self.assertGreaterEqual(cycles, 1)
        self.assertLessEqual(cycles, 50)
        for cycle in range(cycles):
            with self.subTest(cycle=cycle + 1):
                with Session(env=self.shutdown_env()) as mica:
                    mica.open_window()
                    os.kill(mica.process.pid, signal.SIGTERM)
                    self.assert_cleanup_complete(mica)

    def test_shutdown_after_locked_output_power_cycle(self):
        # Headless power state changes are not real DRM/KMS power cycling.
        with Session(lock_hold_ms=2000, env=self.shutdown_env()) as mica:
            mica.open_window()
            mica.command("lock")
            mica.wait_for(lambda s: s["locked"])
            mica.command("test-power off")
            mica.wait_for(lambda s: not s.output["powered"], what="screen off")
            mica.command("test-power on")
            mica.wait_for(lambda s: s.output["powered"], what="screen on")
            mica.wait_for(lambda s: not s["locked"], timeout=8, what="unlocked")
            os.kill(mica.process.pid, signal.SIGTERM)
            self.assert_cleanup_complete(mica)

    def test_shutdown_while_locked_after_output_power_cycle(self):
        # Different lifetime path: shutdown while lock surfaces are still live.
        with Session(lock_hold_ms=15000, env=self.shutdown_env()) as mica:
            mica.open_window()
            mica.command("lock")
            mica.wait_for(lambda s: s["locked"])
            mica.command("test-power off")
            mica.wait_for(lambda s: not s.output["powered"], what="screen off")
            mica.command("test-power on")
            mica.wait_for(lambda s: s.output["powered"], what="screen on")
            self.assertTrue(mica.state()["locked"])
            os.kill(mica.process.pid, signal.SIGTERM)
            self.assert_cleanup_complete(mica)

    def test_diagnostic_cleanup_opt_out(self):
        with Session(env={"MICA_SKIP_VULKAN_CLEANUP": "1"}) as mica:
            os.kill(mica.process.pid, signal.SIGTERM)
            self.assertEqual(mica.process.wait(timeout=15), 0)
            log = mica.log_text()
            self.assertIn("Shutdown: skipping Vulkan resource cleanup", log)
            self.assertNotIn("Shutdown: Vulkan resource cleanup complete", log)


class Caffeine(unittest.TestCase):
    """Caffeine (quick settings): inactivity turns nothing off until it's
    turned off again, or its minutes run out (lock.c)."""

    def test_caffeine_holds_off_inactivity(self):
        # 3 seconds of inactivity; headless it needs MICA_SCREEN_OFF.
        with Session(env={"MICA_SCREEN_OFF": "0.05", "MICA_LOCK_ON_IDLE": "no"}) as mica:
            self.assertFalse(mica.query("accessibility")["caffeine"])
            mica.command("caffeine on")
            mica.wait_for(lambda s: mica.query("accessibility")["caffeine"], read_state=False, what="caffeine on")
            self.assertEqual(mica.query("accessibility")["caffeineSecs"], -1)
            mica.wait_for(lambda s: s.output["powered"], what="screen on")
            time.sleep(4.5)
            self.assertTrue(mica.state().output["powered"])
            mica.command("caffeine toggle")
            mica.wait_for(lambda s: not s.output["powered"], timeout=6, what="screen off without caffeine")
            self.assertFalse(mica.query("accessibility")["caffeine"])

    def test_caffeine_turns_itself_off(self):
        # 0.04 minutes are about 2.4 seconds; the screen (3 seconds of
        # inactivity) must still be on just after, and off once time is up.
        with Session(env={"MICA_SCREEN_OFF": "0.05", "MICA_LOCK_ON_IDLE": "no"}) as mica:
            mica.command("caffeine on 0.04")
            mica.wait_for(lambda s: mica.query("accessibility")["caffeine"], read_state=False, what="timed caffeine on")
            self.assertGreater(mica.query("accessibility")["caffeineSecs"], 0)
            mica.wait_for(lambda s: not mica.query("accessibility")["caffeine"], read_state=False, timeout=10,
                          what="caffeine off by itself")
            mica.wait_for(lambda s: not s.output["powered"], timeout=6, what="screen off after time is up")

    def test_caffeine_prevents_automatic_lock(self):
        # Test lock-on-idle itself, not just monitor power (the other tests
        # explicitly disable idle locking).
        with Session(env={"MICA_SCREEN_OFF": "0.05"}, lock_hold_ms=4000) as mica:
            mica.command("caffeine on")
            mica.wait_for(lambda _: mica.query("accessibility")["caffeine"],
                          read_state=False, what="caffeine enabled")
            time.sleep(3.5)
            self.assertFalse(mica.state()["locked"])
            mica.command("caffeine off")
            mica.wait_for(lambda s: s["locked"], timeout=7, what="automatic lock after caffeine")

    def test_caffeine_presets_and_invalid_durations(self):
        with Session() as mica:
            mica.command("caffeine on 30")
            mica.wait_for(lambda _: mica.query("accessibility")["caffeineDurationSecs"] == 1800,
                          read_state=False, what="30 minute duration")
            for value in ("bogus", "-1", "0", "1e309", "1441", "30junk"):
                mica.command("caffeine on " + value)
                # The command socket is asynchronous; checking after a small
                # delay ensures the bad command was handled.
                time.sleep(0.05)
                status = mica.query("accessibility")
                self.assertTrue(status["caffeine"])
                self.assertEqual(status["caffeineDurationSecs"], 1800)
            mica.command("caffeine on 60")
            mica.wait_for(lambda _: mica.query("accessibility")["caffeineDurationSecs"] == 3600,
                          read_state=False, what="renewed 60 minute duration")
            mica.command("caffeine on")
            mica.wait_for(lambda _: mica.query("accessibility")["caffeineSecs"] == -1,
                          read_state=False, what="indefinite caffeine")
            self.assertEqual(mica.query("accessibility")["caffeineDurationSecs"], 0)
            mica.command("caffeine off")
            mica.wait_for(lambda _: not mica.query("accessibility")["caffeine"],
                          read_state=False, what="caffeine disabled")

    def test_caffeine_confirmed_commands_report_authoritative_state(self):
        with Session() as mica:
            enabled = mica.query("caffeine-set on 30")
            self.assertTrue(enabled["ok"])
            self.assertTrue(enabled["state"]["caffeine"])
            self.assertEqual(enabled["state"]["caffeineDurationSecs"], 1800)

            # A rejected request must report failure and the existing state.
            invalid = mica.query("caffeine-set on bogus")
            self.assertFalse(invalid["ok"])
            self.assertTrue(invalid["state"]["caffeine"])

            disabled = mica.query("caffeine-set off")
            self.assertTrue(disabled["ok"])
            self.assertFalse(disabled["state"]["caffeine"])
            self.assertEqual(disabled["state"]["caffeineSecs"], 0)

    def test_caffeine_submillisecond_timer_is_not_stuck(self):
        # Fractional durations must expire even if the millisecond timer
        # fires before the CLOCK_MONOTONIC deadline.
        with Session() as mica:
            mica.command("caffeine on 0.000025")  # 1.5 ms
            mica.wait_for_log("Caffeine time is up", timeout=5)
            self.assertFalse(mica.query("accessibility")["caffeine"])


class Shell(unittest.TestCase):
    """The startup command (the shell): relaunched when it fails, but not
    when it exits cleanly nor when it keeps failing right after starting
    (shell.c)."""

    def runs(self, script):
        with tempfile.NamedTemporaryFile(prefix="mica-shell-runs-", delete=False) as counter:
            count = counter.name
        with Session(startup=f"sh -c 'echo run >> {count}; {script}'") as mica:
            time.sleep(2.5)
            log = mica.log_text()
        runs = len(open(count).read().split()) if os.path.exists(count) else 0
        if os.path.exists(count):
            os.unlink(count)
        return runs, log

    def test_shell_that_keeps_crashing_is_given_up(self):
        runs, log = self.runs("exit 3")
        self.assertEqual(runs, 3)
        self.assertIn("exited (code 3): restarting it", log)
        self.assertIn("keeps exiting (code 3): not restarting it", log)

    def test_shell_that_exits_cleanly_is_not_restarted(self):
        runs, log = self.runs("exit 0")
        self.assertEqual(runs, 1)
        self.assertNotIn("restarting it", log)


class CommandSocket(unittest.TestCase):
    def test_client_that_hangs_up_before_the_reply_does_not_kill_the_session(self):
        # A large reply ("state" with windows) to clients that reset the
        # connection at once: writing to them must not raise SIGPIPE.
        with Session() as mica:
            for _ in range(20):
                mica.open_window(200, 150)
            for _ in range(50):
                with socket.socket(socket.AF_UNIX) as client:
                    client.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
                    client.connect(mica.socket_path)
                    client.sendall(b"state\n")
            self.assertEqual(len(mica.state().windows), 20)


class Supervisor(unittest.TestCase):
    def test_redraw_signal_keeps_supervised_session_alive(self):
        # pkill -x matches /proc/<pid>/comm, not argv. Never run pkill in
        # tests: it could signal a real desktop running outside this session.
        with Session(supervise=True) as mica:
            supervisor_pid = mica.process.pid
            mica.wait_for(lambda _: child_compositor(supervisor_pid) is not None,
                          read_state=False, what="supervised compositor")
            compositor_pid = child_compositor(supervisor_pid)
            with open(f"/proc/{supervisor_pid}/comm") as name:
                self.assertEqual(name.read().strip(), "mica-supervise")
            with open(f"/proc/{compositor_pid}/comm") as name:
                self.assertEqual(name.read().strip(), "mica-compositor")

            # The main thread AND GPU worker threads must block SIGUSR1 and
            # SIGINT/SIGTERM: Wayland's signalfd can only receive a
            # process-directed signal reliably when another thread cannot
            # handle it instead.
            redraw_bit = 1 << (signal.SIGUSR1 - 1)
            exit_bits = (1 << (signal.SIGINT - 1)) | (1 << (signal.SIGTERM - 1))
            for tid in os.listdir(f"/proc/{compositor_pid}/task"):
                try:
                    with open(f"/proc/{compositor_pid}/task/{tid}/status") as status:
                        line = next(line for line in status if line.startswith("SigBlk:"))
                except (FileNotFoundError, ProcessLookupError):
                    continue  # A worker thread can exit while inspecting.
                self.assertNotEqual(int(line.split()[1], 16) & redraw_bit, 0,
                                    f"SIGUSR1 unblocked by compositor thread {tid}")
                self.assertEqual(int(line.split()[1], 16) & exit_bits, exit_bits,
                                 f"SIGINT/SIGTERM unblocked by compositor thread {tid}")

            # An accidental direct signal to the supervisor must not log out.
            os.kill(supervisor_pid, signal.SIGUSR1)
            time.sleep(0.2)
            self.assertIsNone(mica.process.poll())
            self.assertEqual(child_compositor(supervisor_pid), compositor_pid)

            # Targeting the real compositor must only request a redraw.
            os.kill(compositor_pid, signal.SIGUSR1)
            time.sleep(0.2)
            mica.state()
            self.assertIsNone(mica.process.poll())
            self.assertEqual(child_compositor(supervisor_pid), compositor_pid)
            self.assertNotIn("the compositor crashed", mica.log_text())

    def test_termination_signals_exit_cleanly(self):
        # Both signals must reach Wayland's signalfd and shut down the
        # compositor without being mistaken for a crash by the supervisor.
        for signum in (signal.SIGINT, signal.SIGTERM):
            with self.subTest(signal=signal.Signals(signum).name):
                with Session(supervise=True) as mica:
                    compositor_pid = child_compositor(mica.process.pid)
                    self.assertIsNotNone(compositor_pid)
                    os.kill(compositor_pid, signum)
                    self.assertEqual(mica.process.wait(timeout=15), 0)
                    log = mica.log_text()
                    self.assertNotIn("the compositor crashed", log)
                    self.assertNotIn("restarting it", log)

    def test_restart_after_crash(self):
        with Session(supervise=True) as mica:
            first = child_compositor(mica.process.pid)
            self.assertIsNotNone(first)
            os.kill(first, signal.SIGSEGV)
            mica.wait_for_log("restarted after a crash")
            second = mica.wait_for(lambda s: child_compositor(mica.process.pid) not in (None, first),
                                   read_state=False, what="a new compositor")
            mica.wait_for(lambda s: s["outputs"], what="the new compositor responds")

    def test_unwritable_lock_marker_ends_session_without_restart(self):
        # Replacing a non-empty directory with the marker must fail.
        # This exercises the real marker code without fault-injection hooks.
        with Session(supervise=True, expected_exit=77) as mica:
            runtime = os.environ.get("XDG_RUNTIME_DIR", "/tmp")
            marker = os.path.join(runtime, f"mica-locked-{mica.display}")
            os.mkdir(marker, 0o700)
            try:
                mica.command("lock")
                self.assertEqual(mica.process.wait(timeout=12), 77)
                log = mica.log_text()
                self.assertIn("secure lock state could not be persisted", log)
                self.assertIn("blackout committed on all active outputs", log)
                self.assertNotIn("restarting it", log)
            finally:
                os.rmdir(marker)

    def test_crash_while_locked_restarts_locked(self):
        # The test lock program stays 3 s, then unlocks by itself.
        with Session(supervise=True, lock_hold_ms=3000) as mica:
            mica.command("lock")
            mica.wait_for(lambda s: s["locked"])
            os.kill(child_compositor(mica.process.pid), signal.SIGSEGV)
            mica.wait_for_log("restarting locked")
            # Restarted locked (the desktop never revealed), then the unlock.
            time.sleep(0.5)
            mica.wait_for(lambda s: s["locked"], what="restarted locked")
            mica.wait_for(lambda s: not s["locked"], timeout=8, what="unlocked by the new locker")

    def test_gives_up_after_three_quick_crashes(self):
        with Session(supervise=True, expected_exit=1) as mica:
            for _ in range(3):
                mica.wait_for(lambda s: child_compositor(mica.process.pid), read_state=False, what="the compositor")
                child = child_compositor(mica.process.pid)
                os.kill(child, signal.SIGSEGV)
                deadline = time.monotonic() + 5
                while child_compositor(mica.process.pid) == child and time.monotonic() < deadline:
                    time.sleep(0.05)
            mica.process.wait(10)
            self.assertEqual(mica.process.returncode, 1)
            self.assertIn("giving up", mica.log_text())
            runtime = os.environ.get("XDG_RUNTIME_DIR", "/tmp")
            self.assertFalse(os.path.exists(os.path.join(runtime, mica.display))) # Wayland socket removed


if __name__ == "__main__":
    unittest.main()
