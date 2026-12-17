# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

"""Windows as a person uses them: open, snap, maximize, minimize, Alt+Tab,
virtual desktops, close. Every test starts from a new session; states are
read from the compositor ("state" request)."""

import os
import re
import subprocess
import time
import unittest

from harness import Session, tool

LEFT_HALF = [0, 0, 6, 12]
RIGHT_HALF = [6, 0, 12, 12]
TOP_LEFT = [0, 0, 6, 6]


def physical(window, scale):
    """The window's geometry in output pixels."""
    return tuple(round(window[key] * scale) for key in ("x", "y", "w", "h"))


class Windows(unittest.TestCase):
    scale = 1.0

    def setUp(self):
        self.mica = Session(scale=self.scale)
        self.mica.start()

    def tearDown(self):
        self.mica.stop()

    def test_transient_is_visible_above_fullscreen_parent(self):
        # A modal XDG toplevel is a regular window, not an xdg_popup. Without
        # moving it into the fullscreen scene layer it can get keyboard focus
        # while remaining completely hidden behind the parent.
        parent = self.mica.open_window(command=[
            tool("mica-pattern"), "--fullscreen-parent", "--transient-delay", "600", "500", "350"
        ])
        state = self.mica.wait_for(lambda s: len(s.windows) == 2, timeout=6,
                                   what="fullscreen parent and its XDG child")
        child = next(w["id"] for w in state.windows if w["id"] != parent)
        self.assertTrue(state.window(parent)["fullscreen"])
        self.assertEqual(state["focused"], child)
        self.mica.wait_still(child)
        w = self.mica.state().window(child)
        cx, cy = int(w["x"] + w["w"] / 2), int(w["y"] + w["h"] / 2)
        self.assertEqual(self.mica.pixels().at(cx, cy), (170, 51, 204))
        # Clicking an uncovered region of the parent raises/focuses it, but
        # must not cover its still-mapped transient.
        self.mica.input("move", 20, 20, "down", "up")
        self.mica.wait_for(lambda s: s["focused"] == parent, what="parent refocused")
        self.assertEqual(self.mica.pixels().at(cx, cy), (170, 51, 204))

    def test_transient_siblings_keep_stacking_order_after_parent_refocus(self):
        # The last opened sibling is focused and must remain above its older
        # sibling even after the parent is brought to the front again.
        parent = self.mica.open_window(command=[
            tool("mica-pattern"), "--transient-delay", "600",
            "--transient-siblings", "500", "350"
        ])
        state = self.mica.wait_for(lambda s: len(s.windows) == 3, timeout=7,
                                   what="parent with two sibling XDG dialogs")
        top = state["focused"]
        self.assertNotEqual(top, parent)
        self.mica.wait_still(top)
        w = self.mica.state().window(top)
        cx, cy = int(w["x"] + w["w"] / 2), int(w["y"] + w["h"] / 2)
        newest_color = (51, 204, 102)
        self.assertEqual(self.mica.pixels().at(cx, cy), newest_color)

        main = self.mica.state().window(parent)
        # This point is inside the parent but outside the centered dialogs.
        self.mica.input("move", main["x"] + 20, main["y"] + 20, "down", "up")
        self.mica.wait_for(lambda s: s["focused"] == parent, what="parent refocused")
        self.assertEqual(self.mica.pixels().at(cx, cy), newest_color)

    def test_transient_inherits_parent_workspace(self):
        parent = self.mica.open_window(command=[
            tool("mica-pattern"), "--transient-delay", "4000", "360", "260"
        ])
        # A background application opens its transient after the user has
        # switched desktops. The transient belongs with its parent.
        self.mica.keys("super+ctrl+d")
        self.mica.wait_for(lambda s: s["workspace"] == 1, what="new desktop")
        state = self.mica.wait_for(lambda s: len(s.windows) == 2, timeout=9,
                                   what="XDG transient on its parent's workspace")
        child = next(w["id"] for w in state.windows if w["id"] != parent)
        self.assertEqual(state.window(child)["workspace"], state.window(parent)["workspace"])
        self.assertEqual(state.window(child)["workspace"], 0)
        # Focus follows the new dialog back to the parent's desktop.
        self.mica.wait_for(lambda s: s["workspace"] == 0 and s["focused"] == child,
                           what="dialog activated on the parent's desktop")

    def test_open_window_is_focused_and_centered(self):
        window = self.mica.open_window(400, 300)
        state = self.mica.wait_for(lambda s: s["focused"] == window, what="the new window has focus")
        w = state.window(window)
        out = state.output
        self.assertEqual((w["w"], w["h"]), (400, 300))
        # In the center of the output (within one unit).
        self.assertAlmostEqual(w["x"] + w["w"] / 2, out["x"] + out["w"] / 2, delta=1)
        self.assertFalse(w["maximized"] or w["minimized"] or w["fullscreen"])

    def test_snap_left_right_and_quarters(self):
        window = self.mica.open_window()
        out = self.mica.state().output
        self.mica.keys("super+Left")
        state = self.mica.wait_for(lambda s: s.window(window)["snap"] == LEFT_HALF, what="snapped left")
        w = state.window(window)
        self.assertEqual((w["x"], w["y"]), (out["x"], out["y"]))
        self.assertAlmostEqual(w["w"], out["w"] / 2, delta=1)
        self.assertAlmostEqual(w["h"], out["h"], delta=1)
        self.mica.keys("super+Right", "super+Right")
        self.mica.wait_for(lambda s: s.window(window)["snap"] == RIGHT_HALF, what="snapped right")
        # From a half, Win+↑ goes to the top quarter.
        self.mica.keys("super+Left", "super+Left", "super+Up")
        self.mica.wait_for(lambda s: s.window(window)["snap"] == TOP_LEFT, what="top-left quarter")

    def test_maximize_and_restore_keeps_geometry(self):
        window = self.mica.open_window(500, 350)
        before = self.mica.wait_for(lambda s: s["focused"] == window).window(window)
        self.mica.keys("super+Up")
        state = self.mica.wait_for(lambda s: s.window(window)["maximized"], what="maximized")
        w, out = state.window(window), state.output
        self.assertEqual((w["x"], w["y"], w["w"], w["h"]), (out["x"], out["y"], out["w"], out["h"]))
        self.mica.keys("super+Down")
        state = self.mica.wait_for(lambda s: not s.window(window)["maximized"], what="restored")
        after = state.window(window)
        self.assertEqual((after["x"], after["y"], after["w"], after["h"]),
                         (before["x"], before["y"], before["w"], before["h"]))

    def test_minimize_and_alt_tab_restores(self):
        first = self.mica.open_window()
        second = self.mica.open_window()
        self.mica.wait_for(lambda s: s["focused"] == second)
        self.mica.keys("super+Down") # not maximized: it minimizes
        state = self.mica.wait_for(lambda s: s.window(second)["minimized"], what="minimized")
        self.assertEqual(state["focused"], first) # focus moves to the window below
        # Alt+Tab restores minimized windows too, like Windows.
        self.mica.input("keydown", "alt", "key", "tab", "sleep", "100", "keyup", "alt")
        state = self.mica.wait_for(lambda s: s["focused"] == second and not s.window(second)["minimized"],
                                   what="restored with Alt+Tab")

    def test_alt_tab_switches_to_previous_window(self):
        first = self.mica.open_window()
        second = self.mica.open_window()
        self.mica.wait_for(lambda s: s["focused"] == second)
        self.mica.input("keydown", "alt", "key", "tab", "sleep", "100", "keyup", "alt")
        self.mica.wait_for(lambda s: s["focused"] == first, what="Alt+Tab: the previous window")
        self.mica.input("keydown", "alt", "key", "tab", "sleep", "100", "keyup", "alt")
        self.mica.wait_for(lambda s: s["focused"] == second, what="Alt+Tab again: back again")

    def test_number_shortcuts_switch_and_move_in_desktop_mode(self):
        path = self.mica.config_path()
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as conf:
            conf.write("super-number-keys=desktops\n")
        self.mica.command("reload-config")
        window = self.mica.open_window()
        self.mica.command("workspace new")
        self.mica.keys("super+shift+2")
        self.mica.wait_for(lambda s: s.window(window)["workspace"] == 1,
                           what="the focused window moved by Super+Shift+2")
        # On AZERTY the physical 2 key produces é without Shift.
        subprocess.run([tool("mica-input"), "key", "super+eacute"],
                       env=dict(self.mica.client_env, MICA_TEST_XKB_LAYOUT="fr"), check=True)
        self.mica.wait_for(lambda s: s["workspace"] == 1, what="the desktop selected by the physical 2 key")
        self.mica.keys("super+0")
        self.assertEqual(self.mica.state()["workspaces"], 2)
        with open(path, "w") as conf:
            conf.write("super-number-keys=off\n")
        self.mica.command("reload-config")
        self.mica.keys("super+1")
        self.assertEqual(self.mica.state()["workspace"], 1)

    def desktops_mode_with_logged_windows(self):
        """Super+number on desktops, and a window on each of two desktops
        whose client logs its keys (mica-pattern --log-keys): returns the second
        window and its log."""
        path = self.mica.config_path()
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as conf:
            conf.write("super-number-keys=desktops\n")
        self.mica.command("reload-config")
        self.mica.open_window()
        self.mica.command("workspace new switch")
        self.mica.wait_for(lambda s: s["workspace"] == 1, what="desktop 2")
        log = self.mica.next_client_log()
        window = self.mica.open_window(command=[tool("mica-pattern"), "--log-keys", "400", "300"])
        self.mica.command("workspace switch 0")
        self.mica.wait_for(lambda s: s["workspace"] == 0, what="desktop 1")
        return window, log

    @staticmethod
    def client_log(path):
        with open(path, errors="replace") as file:
            return file.read()

    def test_desktop_switch_keeps_the_number_from_the_window_there(self):
        window, log = self.desktops_mode_with_logged_windows()
        with self.mica.input_session() as send:
            send("keydown", "super", "keydown", "2")
            self.mica.wait_for(lambda s: s["workspace"] == 1 and s["focused"] == window,
                               what="desktop 2 and its window focused")
            # Entered with Super alone held (KEY_LEFTMETA, 125): the 2 is
            # the compositor's, its release too.
            enters = re.findall(r"keyboard-enter(.*)", self.client_log(log))
            self.assertEqual([keys.split() for keys in enters[-1:]], [["125"]], enters)
            send("keyup", "2", "keyup", "super")

    def test_number_released_during_keyboard_move_is_let_go(self):
        window, log = self.desktops_mode_with_logged_windows()
        with self.mica.input_session() as send:
            send("keydown", "super", "keydown", "2")
            self.mica.wait_for(lambda s: s["workspace"] == 1 and s["focused"] == window,
                               what="desktop 2 and its window focused")
            send("keyup", "super")
            x = self.mica.state().window(window)["x"]
            self.mica.keyboard_interaction("move")
            # Let go during the Move; its step lands with Return.
            send("keyup", "2", "key", "Right", "key", "Return")
            self.mica.wait_for(lambda s: s.window(window)["x"] == x + 10, what="the window moved by the keyboard")
            time.sleep(0.3)
            mark = len(self.client_log(log))
            # A plain 2 after the Move: both its press and its release reach
            # the window (KEY_2 is 3).
            send("key", "2")
            self.mica.wait_for(lambda _: "mica-pattern: key 3 0" in self.client_log(log)[mark:],
                               read_state=False, what="the release of 2 in the window")
        self.assertIn("mica-pattern: key 3 1", self.client_log(log)[mark:])

    def test_virtual_desktops(self):
        window = self.mica.open_window()
        self.mica.keys("super+ctrl+d") # a new desktop, and we go there
        state = self.mica.wait_for(lambda s: s["workspaces"] == 2 and s["workspace"] == 1, what="desktop 2")
        self.assertEqual(state.window(window)["workspace"], 0) # the window stays on the first
        other = self.mica.open_window()
        self.assertEqual(self.mica.state().window(other)["workspace"], 1)
        self.mica.keys("super+ctrl+Left")
        state = self.mica.wait_for(lambda s: s["workspace"] == 0, what="desktop 1 again")
        self.assertEqual(state["focused"], window)
        # Closing desktop 2: its window moves to the desktop next to it.
        self.mica.command("workspace close 1")
        state = self.mica.wait_for(lambda s: s["workspaces"] == 1, what="a single desktop")
        self.assertEqual(state.window(other)["workspace"], 0)

    def test_system_prompt_keeps_focus_over_new_windows(self):
        # The keyring asks for the password while the app that asked opens its
        # window: the dialog stays in front with the keyboard.
        # Only the installed program gets that place, not any app that takes
        # its name (test_fullscreen_stack.py has the impostor).
        program = self.mica.install_prompt("ksecretd")
        prompt = self.mica.open_window(command=[program, "--app-id", "org.kde.ksecretd", "300", "200"])
        self.mica.wait_for(lambda s: s["focused"] == prompt)
        app = self.mica.open_window()
        state = self.mica.wait_for(lambda s: s.has(app), what="the app's window")
        self.assertEqual(state["focused"], prompt)
        self.assertEqual(state.windows[0]["id"], prompt) # on top
        # Once the dialog closes, the keyboard goes to the app.
        self.mica.keys("alt+F4")
        self.mica.wait_for(lambda s: not s.has(prompt) and s["focused"] == app, what="focus to the app")

    def test_close_with_alt_f4(self):
        window = self.mica.open_window()
        self.mica.wait_for(lambda s: s["focused"] == window)
        self.mica.keys("alt+F4")
        self.mica.wait_for(lambda s: not s.has(window), what="window closed")


    def test_popup_stays_on_screen(self):
        # A menu that would go off the output on the right slides inside
        # (popup.c); one that fits stays where the app wants it.
        magenta = (255, 0, 255)
        for anchor_x, inside in ((1500, False), (40, True)):
            window = self.mica.open_window(300, 200, command=[tool("mica-pattern"), "--popup", f"{anchor_x},50",
                                                               "300", "200"])
            w = self.mica.state().window(window)
            out = self.mica.state().output
            x = w["x"] + anchor_x if inside else out["x"] + out["w"] - 200
            y = w["y"] + 50
            time.sleep(0.4)
            image = self.mica.pixels()
            def at(lx, ly):
                return image.at(round(lx * self.scale), round(ly * self.scale))
            self.assertEqual(at(x + 100, y + 75), magenta, f"popup anchored at {anchor_x}")
            self.assertEqual(at(x + 3, y + 3), magenta)
            self.assertEqual(at(x + 196, y + 146), magenta)
            self.assertNotEqual(at(x - 4, y + 75), magenta)
            self.mica.keys("alt+F4")
            self.mica.wait_for(lambda s: not s.has(window), what="window closed")

class WindowsAt125(Windows):
    """Le stesse prove a scala frazionaria."""
    scale = 1.25

    def test_snapped_halves_cover_exact_pixels(self):
        window = self.mica.open_window()
        out = self.mica.state().output
        width = round(out["w"] * self.scale)
        self.mica.keys("super+Left")
        state = self.mica.wait_for(lambda s: s.window(window)["snap"] == LEFT_HALF)
        x, _, w, _ = physical(state.window(window), self.scale)
        self.assertEqual((x, w), (0, width // 2))


if __name__ == "__main__":
    unittest.main()
