# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

"""Trust boundaries of a running compositor: the command socket and the
screen lock (docs/security-model.md)."""

import json
import os
import socket
import stat
import subprocess
import time
import unittest

from harness import Session, tool


class CommandSocket(unittest.TestCase):
    def test_socket_is_private_to_the_user(self):
        with Session() as mica:
            info = os.stat(mica.socket_path)
            self.assertTrue(stat.S_ISSOCK(info.st_mode))
            self.assertEqual(stat.S_IMODE(info.st_mode), 0o600)
            self.assertEqual(info.st_uid, os.geteuid())

    def test_test_commands_need_an_explicit_opt_in(self):
        with Session(env={"MICA_TEST_COMMANDS": "0"}) as mica:
            outputs = len(mica.state()["outputs"])
            mica.command("test-output add 1280x720")
            mica.command("test-power off")
            mica.wait_for_log("Refused a test-only command")
            time.sleep(0.2)
            state = mica.state()
            self.assertEqual(len(state["outputs"]), outputs)
            self.assertTrue(all(output["powered"] for output in state["outputs"]))

    def test_test_commands_work_when_enabled(self):
        with Session() as mica:
            outputs = len(mica.state()["outputs"])
            mica.command("test-output add 1280x720")
            mica.wait_for(lambda s: len(s["outputs"]) == outputs + 1, what="the test output")

    def test_connections_are_bounded(self):
        with Session() as mica:
            idle = []
            try:
                for _ in range(32):
                    connection = socket.socket(socket.AF_UNIX)
                    connection.connect(mica.socket_path)
                    idle.append(connection)
                # One more is accepted by the kernel, then closed unanswered.
                with socket.socket(socket.AF_UNIX) as extra:
                    extra.connect(mica.socket_path)  # blocking: waits for backlog room
                    extra.settimeout(5)
                    try:
                        extra.sendall(b"state\n")
                        answer = extra.recv(65536)
                    except (BrokenPipeError, ConnectionResetError):
                        answer = b""  # closed with the line still unread
                    self.assertEqual(answer, b"")
                mica.wait_for_log("connections already open")
            finally:
                for connection in idle:
                    connection.close()
            # Once they are gone, new connections are served again.
            time.sleep(0.3)
            mica.wait_for(lambda s: "outputs" in s, what="a connection after the others closed")


class Lock(unittest.TestCase):
    def test_only_the_launched_locker_can_take_a_mica_lock(self):
        # Locked by Mica, with no locker registered (it exits at once): a
        # client Mica did not launch must not get the lock, or it could
        # unlock the desktop.
        with Session(env={"MICA_LOCK": "exit 1"}) as mica:
            window = mica.open_window()
            mica.wait_for(lambda s: s["focused"] == window)
            mica.command("lock")
            mica.wait_for(lambda s: s["locked"], what="locked without a locker")
            intruder = subprocess.run([tool("mica-testlock"), "100"], env=mica.client_env,
                                      capture_output=True, text=True, timeout=10)
            self.assertIn("the compositor refused the lock", intruder.stderr)
            self.assertNotIn("unlocked", intruder.stderr)
            mica.wait_for_log("refusing a lock from a client Mica did not launch")
            state = mica.state()
            self.assertTrue(state["locked"])
            self.assertIsNone(state["focused"])
            image = mica.pixels()
            self.assertEqual(image.at(image.width // 2, image.height // 2), (0, 0, 0))

    def test_watch_lock_says_when_the_desktop_is_hidden(self):
        # The shell holds logind's sleep delay until this line says hidden
        # (docs/start-menu.md §7.1): only once every output has shown the
        # black backdrop, whether or not the locker is up, one plugged in
        # while locked included.
        with Session(env={"MICA_LOCK": "exit 1"}) as mica:
            mica.open_window()
            with socket.socket(socket.AF_UNIX) as watcher:
                watcher.connect(mica.socket_path)
                watcher.settimeout(5)
                watcher.sendall(b"watch lock\n")
                reader = watcher.makefile("rb")
                self.assertEqual(json.loads(reader.readline()), {"locked": False, "hidden": False})
                mica.command("lock")
                # Locked is said at once, before the outputs turn black.
                self.assertEqual(json.loads(reader.readline()), {"locked": True, "hidden": False})
                self.assertEqual(json.loads(reader.readline()), {"locked": True, "hidden": True})
                image = mica.pixels()
                self.assertEqual(image.at(image.width // 2, image.height // 2), (0, 0, 0))
                # "lock-state" answers with the state now, told apart from
                # the watched lines.
                watcher.sendall(b"lock-state\n")
                self.assertEqual(json.loads(reader.readline()),
                                 {"answer": "lock", "state": {"locked": True, "hidden": True}})
                # An output plugged in while locked: not hidden until it has
                # drawn the black backdrop too. Hidden false, then true again
                # (a headless output draws at once: the watcher may see only
                # the last); without the output waited for, no line at all.
                mica.command("test-output add 1280x720")
                state = json.loads(reader.readline())
                while not state["hidden"]:
                    self.assertTrue(state["locked"])
                    state = json.loads(reader.readline())
                self.assertEqual(state, {"locked": True, "hidden": True})

    def test_unlocked_session_still_accepts_a_client_lock(self):
        # Nothing to bypass while unlocked: a client (swaylock, say) may lock,
        # and only unlocks what it locked itself.
        with Session() as mica:
            locker = subprocess.run([tool("mica-testlock"), "300"], env=mica.client_env,
                                    capture_output=True, text=True, timeout=10)
            self.assertIn("mica-testlock: locked", locker.stderr)
            mica.wait_for(lambda s: not s["locked"], what="unlocked by the same client")


if __name__ == "__main__":
    unittest.main()
