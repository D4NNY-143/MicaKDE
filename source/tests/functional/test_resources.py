# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

"""Sustained rendering and post-hang evidence, with a real GPU and 1024 FDs.

The NVIDIA report exhausted descriptors after seconds of rendering. Exercise
both synchronization paths beyond that limit and check actual /proc growth.
"""

import os
import json
import re
import resource
import signal
import socket
import tempfile
import time
import unittest

from harness import BUILD, Session, tool


def descriptor_counts(pid):
    links = []
    for fd in os.scandir(f"/proc/{pid}/fd"):
        try:
            links.append(os.readlink(fd.path))
        except FileNotFoundError:
            pass
    return len(links), sum("sync_file" in link for link in links)


def limit_with_room_for(pid, count):
    """The RLIMIT_NOFILE that leaves the process room for count more
    descriptors: one above its count-th lowest free number, since a new
    descriptor takes the lowest free one and a gap may sit below the last."""
    used = {int(name) for name in os.listdir(f"/proc/{pid}/fd")}
    number = -1
    for _ in range(count):
        number += 1
        while number in used:
            number += 1
    return number + 1


class DescriptorExhaustion(unittest.TestCase):
    """Authentication and event sources fail locally (allocation policy 2b).

    Real RLIMIT_NOFILE pressure covers authentication and output timers; a
    library shim isolates watch registration after authentication succeeds.
    """

    def test_command_authentication_fails_closed_without_descriptors(self):
        with Session() as mica:
            pid = mica.process.pid
            mica.state()
            soft, hard = resource.prlimit(pid, resource.RLIMIT_NOFILE)
            try:
                # accept() consumes the last descriptor. Authentication then
                # cannot get the peer's pidfd, so it must refuse the peer.
                resource.prlimit(pid, resource.RLIMIT_NOFILE, (limit_with_room_for(pid, 1), hard))
                with socket.socket(socket.AF_UNIX) as connection:
                    connection.settimeout(5)
                    connection.connect(mica.socket_path)
                    self.assertEqual(connection.recv(1), b"")
                mica.wait_for_log("Command socket: refused a unverifiable peer")
            finally:
                resource.prlimit(pid, resource.RLIMIT_NOFILE, (soft, hard))
            mica.state()  # The refused connection did not break the socket.

    def test_command_watch_failure_is_local(self):
        # Authentication needs more transient FDs than the watch does. A
        # process-wide limit therefore cannot isolate watch registration.
        # Fail that library call only after the real peer check has passed.
        shim = os.path.join(BUILD, "compositor", "libmica-libc-fail-preload.so")
        self.assertTrue(os.path.exists(shim), "build the mica-libc-fail-preload target")
        with tempfile.TemporaryDirectory(prefix="mica-command-watch-") as directory:
            directory_fd = os.open(directory, os.O_RDONLY | os.O_DIRECTORY)
            try:
                with Session(env={"LD_PRELOAD": shim, "MICA_TEST_FAIL_DIR": str(directory_fd)},
                             pass_fds=(directory_fd,)) as mica:
                    trigger = os.path.join(directory, "command-watch")
                    with open(trigger, "w") as file:
                        file.write(mica.socket_path + "\n")
                    with socket.socket(socket.AF_UNIX) as connection:
                        connection.settimeout(5)
                        connection.connect(mica.socket_path)
                        self.assertEqual(connection.recv(1), b"")
                    mica.wait_for_log("Can't watch a command connection")
                    os.unlink(trigger)
                    mica.state()  # A later connection can register normally.
            finally:
                os.close(directory_fd)

    def test_output_timers_fail_locally(self):
        with Session() as mica:
            pid = mica.process.pid
            soft, hard = resource.prlimit(pid, resource.RLIMIT_NOFILE)
            try:
                with socket.socket(socket.AF_UNIX) as connection:
                    connection.settimeout(5)
                    connection.connect(mica.socket_path)
                    # Establish authentication and the event watch while
                    # descriptors are available. A state reply proves both.
                    connection.sendall(b"state\n")
                    response = b""
                    while not response.endswith(b"\n"):
                        chunk = connection.recv(65536)
                        self.assertTrue(chunk, "command socket closed before authentication completed")
                        response += chunk
                    self.assertTrue(json.loads(response)["outputs"])
                    # Existing socket I/O needs no new FD. Only the output's
                    # buffer/timer creation now encounters real EMFILE.
                    resource.prlimit(pid, resource.RLIMIT_NOFILE, (0, hard))
                    connection.sendall(b"test-output add 640x480\n")
                    mica.wait_for_log("HEADLESS-2: no virtual vblank, frames follow the backend")
                    mica.wait_for_log("test-output: connected HEADLESS-2")
            finally:
                resource.prlimit(pid, resource.RLIMIT_NOFILE, (soft, hard))
            # Its buffers could not be made under the same limit either, so it
            # starts off. Switched on now, it draws without its timers: each
            # redraw (SIGUSR1 redraws everything) presents a frame, following
            # the backend's frame events, and the compositor keeps answering.
            def frames(state):
                return next(o for o in state["outputs"] if o["name"] == "HEADLESS-2")["frames"]
            mica.randr("--output", "HEADLESS-2", "--on")
            before = frames(mica.wait_for(
                lambda s: any(o["name"] == "HEADLESS-2" and o["enabled"] for o in s["outputs"]),
                what="the output without its timers on"))
            os.kill(pid, signal.SIGUSR1)
            mica.wait_for(lambda s: frames(s) > before,
                          what="frames on the output without its timers")


class RetainedResources(unittest.TestCase):
    def test_supervisor_keeps_sampling_a_frozen_compositor(self):
        with Session(supervise=True) as mica:
            line = mica.wait_for_log("mica-supervise: resources ")
            pid = int(re.search(r"pid=(\d+)", line)[1])
            os.kill(pid, signal.SIGSTOP)
            try:
                before = mica.log_text().count("mica-supervise: resources ")
                mica.wait_for(lambda _: mica.log_text().count("mica-supervise: resources ") > before,
                              timeout=5, read_state=False, what="resources while compositor is stopped")
            finally:
                os.kill(pid, signal.SIGCONT)
            mica.state() # the compositor responds after resuming

    def exercise_rendering(self, mode):
        with Session(supervise=True, nofile=1024, size="800x600@120",
                     env={"MICA_SYNC_FILE": mode}) as mica:
            line = mica.wait_for_log("mica-supervise: resources ")
            pid = int(re.search(r"pid=(\d+)", line)[1])
            mica.open_window(command=[tool("mica-slowgpu"), "1", "--implicit"], timeout=15)
            if mode == "0":
                self.assertIn("CPU synchronization", mica.log_text())
                self.assertNotIn("Explicit sync with apps (linux-drm-syncobj-v1) enabled", mica.log_text())
            start = mica.state().output["frames"]
            mica.wait_for(lambda s: s.output["frames"] >= start + 120, timeout=10, what="renderer warm-up")
            baseline = descriptor_counts(pid)
            start = mica.state().output["frames"]
            deadline = time.monotonic() + 35
            samples = []
            while time.monotonic() < deadline:
                state = mica.state()
                samples.append(descriptor_counts(pid))
                self.assertLessEqual(samples[-1][0], baseline[0] + 64,
                                     f"FD growth while rendering: baseline={baseline}, samples={samples}")
                if state.output["frames"] >= start + 1200:
                    break
                time.sleep(0.25)
            else:
                self.fail("compositor did not render 1200 additional frames in 35 seconds")
            self.assertLessEqual(samples[-1][1], baseline[1] + 16, f"sync_file growth: {samples}")
            self.assertNotIn("Too many open files", mica.log_text())

    def test_gpu_sync_has_bounded_descriptors_over_1200_frames(self):
        self.exercise_rendering("1")

    def test_cpu_sync_has_bounded_descriptors_over_1200_frames(self):
        self.exercise_rendering("0")


if __name__ == "__main__":
    unittest.main()
