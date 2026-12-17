# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

"""The system appearance chosen in Settings (docs/system-appearance.md), as
the compositor applies it at once: the cursor theme and size (kcminputrc, at
startup and on "reload-cursor") and the icon theme of the title bars ("reload-icons",
kdeglobals). Read on screen."""

import os
import shutil
import struct
import tempfile
import time
import unittest

from harness import Image, Session, tool

BAR = 32
ICON_X = 12  # MICA_DECORATION_ICON_X
ICON_SIZE = 16
TITLE_AFTER_ICON = ICON_X + ICON_SIZE + 8  # decoration.c

RED = (255, 0, 0)
BLUE = (0, 0, 255)
YELLOW = (255, 255, 0)
GREEN = (0, 255, 0)  # mica-pattern --cursor surface


def write_cursor_theme(icons, name, colors, delay=0, sizes=(24, 48)):
    """An Xcursor theme in `icons` with one cursor, "default", square, at each
    nominal size of `sizes`, its hotspot at the top left: one frame per color,
    shown `delay` ms each (an animated cursor when there are more)."""
    cursors = os.path.join(icons, name, "cursors")
    os.makedirs(cursors, exist_ok=True)
    with open(os.path.join(icons, name, "index.theme"), "w") as index:
        index.write(f"[Icon Theme]\nName={name}\n")
    image_type = 0xFFFD0002
    header, chunk = 16, 36
    images = [(size, color) for size in sizes for color in colors]
    data = bytearray(struct.pack("<4sIII", b"Xcur", header, 0x10000, len(images)))
    position = header + 12 * len(images)
    for size, _ in images:
        data += struct.pack("<III", image_type, size, position)
        position += chunk + size * size * 4
    for size, color in images:
        data += struct.pack("<IIIIIIIII", chunk, image_type, size, 1, size, size, 0, 0, delay)
        pixel = struct.pack("<I", 0xFF000000 | color[0] << 16 | color[1] << 8 | color[2])
        data += pixel * (size * size)
    with open(os.path.join(cursors, "default"), "wb") as cursor:
        cursor.write(data)


def dimmed(color, background, opacity=0.6):
    """`color` at `opacity` over `background`, blended as the renderer does:
    in linear light."""
    def linear(c):
        c /= 255
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    def srgb(c):
        c = c * 12.92 if c <= 0.0031308 else 1.055 * c ** (1 / 2.4) - 0.055
        return round(c * 255)
    return tuple(srgb(opacity * linear(c) + (1 - opacity) * linear(b)) for c, b in zip(color, background))


def close(a, b, tolerance=3):
    return all(abs(x - y) <= tolerance for x, y in zip(a, b))


class CursorTheme(unittest.TestCase):
    """reload-cursor: the pointer takes the new theme at once wherever it is,
    an app's own cursor and a hidden one stay as the app asked, and nothing
    of the old theme stays in use (an ASan build turns a use of it into a
    failure)."""

    def session(self, theme="mica-red", env=None, size=None):
        """A session whose kcminputrc chooses `theme` before it starts, with
        the test's cursor themes the only ones it finds (XCURSOR_PATH)."""
        self.base = tempfile.mkdtemp(prefix="mica-cursor-")
        self.addCleanup(shutil.rmtree, self.base, ignore_errors=True)
        config = os.path.join(self.base, "config")
        os.makedirs(config)
        icons = os.path.join(self.base, "icons")
        write_cursor_theme(icons, "mica-red", [RED])
        write_cursor_theme(icons, "mica-blue", [BLUE])
        write_cursor_theme(icons, "mica-blinking", [RED, YELLOW], delay=20)
        self.write_choice(config, theme, size)
        # The cursor as the test chooses it, never the runner's: no inherited
        # XCURSOR_* and no system or Global Theme kcminputrc.
        mica = Session(env={"XDG_CONFIG_HOME": config, "XCURSOR_PATH": icons, "XCURSOR_THEME": "",
                            "XCURSOR_SIZE": "24", "XDG_CONFIG_DIRS": os.path.join(self.base, "system-config"),
                            **(env or {})})
        mica.start()
        self.addCleanup(mica.stop)
        return mica

    @staticmethod
    def write_choice(config, theme, size=None):
        with open(os.path.join(config, "kcminputrc"), "w") as kcminputrc:
            kcminputrc.write(f"[Mouse]\ncursorTheme={theme}\n" + (f"cursorSize={size}\n" if size else ""))

    def choose(self, mica, theme, size=None):
        """What Settings does: kcminputrc written, then "reload-cursor"."""
        self.write_choice(mica.env["XDG_CONFIG_HOME"], theme, size)
        mica.command("reload-cursor")

    def cursor_at(self, mica, x, y, inside=4):
        """The pixel `inside` pixels into the pointer at (x, y), the cursor
        drawn."""
        path = os.path.join(mica.directory, "cursor.png")
        mica.screenshot(path, region=(x + inside, y + inside, 1, 1), cursor=True)
        return Image.read(path).at(0, 0)

    def plain_at(self, mica, x, y, inside=4):
        path = os.path.join(mica.directory, "plain.png")
        mica.screenshot(path, region=(x + inside, y + inside, 1, 1), cursor=False)
        return Image.read(path).at(0, 0)

    def wait_cursor(self, mica, x, y, color, what):
        mica.wait_for(lambda _: close(self.cursor_at(mica, x, y), color), read_state=False, what=what)

    def test_over_the_desktop(self):
        # Written before the compositor first loads it (lazily, on the first
        # pointer image): kcminputrc's theme from the start.
        mica = self.session("mica-red")
        mica.input("move", "300", "300", "sleep", "50", "move", "310", "300")
        self.wait_cursor(mica, 310, 300, RED, "the theme from kcminputrc")
        self.choose(mica, "mica-blue")
        self.wait_cursor(mica, 310, 300, BLUE, "the new theme, without moving")
        mica.input("move", "320", "300")
        self.wait_cursor(mica, 320, 300, BLUE, "the new theme, moving")

    def test_over_a_border_after_an_apps_own_cursor(self):
        # The pointer leaves an app's own cursor for a window border, where
        # the compositor shows a cursor of its own (a resize one: missing from
        # the theme, so its "default"). The new theme replaces that one too,
        # before the old theme goes.
        mica = self.session("mica-red")
        window = mica.open_focused(400, 300, command=[tool("mica-pattern"), "--cursor", "surface", "400", "300"])
        w = mica.state().window(window)
        inside = (w["x"] + 200, w["y"] + 150)
        border = (w["x"] + w["w"] + 3, w["y"] + 150)
        mica.input("move", *map(str, inside), "sleep", "100", "move", str(inside[0] + 5), str(inside[1]))
        self.wait_cursor(mica, inside[0] + 5, inside[1], GREEN, "the app's own cursor")
        mica.input("move", *map(str, border), "sleep", "100", "move", str(border[0] + 1), str(border[1]))
        self.wait_cursor(mica, border[0] + 1, border[1], RED, "the border's cursor")
        self.choose(mica, "mica-blue")
        self.wait_cursor(mica, border[0] + 1, border[1], BLUE, "the border's cursor, new theme")
        # Back inside: the app's cursor; a new theme leaves it alone.
        mica.input("move", *map(str, inside), "sleep", "100", "move", str(inside[0] + 5), str(inside[1]))
        self.wait_cursor(mica, inside[0] + 5, inside[1], GREEN, "the app's own cursor again")
        self.choose(mica, "mica-red")
        time.sleep(0.2)
        self.assertTrue(close(self.cursor_at(mica, inside[0] + 5, inside[1]), GREEN))
        mica.input("move", "100", "100", "sleep", "100", "move", "105", "100")
        self.wait_cursor(mica, 105, 100, RED, "the desktop, in the theme chosen last")

    def test_a_hidden_cursor_stays_hidden(self):
        mica = self.session("mica-red")
        window = mica.open_focused(400, 300, command=[tool("mica-pattern"), "--cursor", "hidden", "400", "300"])
        w = mica.state().window(window)
        x, y = w["x"] + 200, w["y"] + 150
        mica.input("move", str(x), str(y), "sleep", "100", "move", str(x + 5), str(y))
        under = self.plain_at(mica, x + 5, y)
        mica.wait_for(lambda _: self.cursor_at(mica, x + 5, y) == under, read_state=False,
                      what="no cursor over the game")
        self.choose(mica, "mica-blue")
        time.sleep(0.2)
        self.assertEqual(self.cursor_at(mica, x + 5, y), under, "a new theme showed the hidden cursor")

    def test_animated_cursors_and_outputs(self):
        # An animated cursor's timer runs on the old theme's images: replaced
        # while it runs, with outputs coming and going around it.
        mica = self.session("mica-blinking")
        mica.input("move", "300", "300", "sleep", "50", "move", "310", "300")
        self.wait_cursor(mica, 310, 300, RED, "the first frame")
        self.wait_cursor(mica, 310, 300, YELLOW, "the second frame")
        for theme in ("mica-red", "mica-blinking", "mica-blue"):
            self.choose(mica, theme)
            mica.command("test-output add 1280x720")
            time.sleep(0.1)
            mica.command("test-output remove HEADLESS-2")
            time.sleep(0.1)
        self.wait_cursor(mica, 310, 300, BLUE, "the theme chosen last")
        self.assertTrue(mica.state()["outputs"], "the compositor is still there")

    def test_bad_names_are_refused(self):
        # A name that leaves the cursor directories is not loaded: the
        # pointer falls back to XCURSOR_THEME, never to the theme next door.
        mica = self.session("mica-red", env={"XCURSOR_THEME": "mica-blue"})
        write_cursor_theme(self.base, "outside", [YELLOW])
        mica.input("move", "300", "300", "sleep", "50", "move", "310", "300")
        self.wait_cursor(mica, 310, 300, RED, "the theme from kcminputrc")
        for name in ("../outside", ".", ".."):
            self.choose(mica, name)
            self.wait_cursor(mica, 310, 300, BLUE, f"XCURSOR_THEME instead of {name!r}")
            self.choose(mica, "mica-red")
            self.wait_cursor(mica, 310, 300, RED, "the theme from kcminputrc again")

    def test_size(self):
        # 48 from kcminputrc at startup, 24 at once: the pixel 40 in is the
        # cursor's, then no longer.
        mica = self.session("mica-red", size=48)
        mica.input("move", "300", "300", "sleep", "50", "move", "310", "300")
        self.wait_cursor(mica, 310, 300, RED, "the theme from kcminputrc")
        mica.wait_for(lambda _: close(self.cursor_at(mica, 310, 300, inside=40), RED), read_state=False,
                      what="a cursor 48 wide")
        self.choose(mica, "mica-red", 24)
        mica.wait_for(lambda _: not close(self.cursor_at(mica, 310, 300, inside=40), RED, 60), read_state=False,
                      what="a cursor 24 wide")
        self.assertTrue(close(self.cursor_at(mica, 310, 300, inside=20), RED), "still the theme's cursor")
        # Out of range: XCURSOR_SIZE's instead (unset here: 24).
        self.choose(mica, "mica-red", 4096)
        time.sleep(0.2)
        self.assertFalse(close(self.cursor_at(mica, 310, 300, inside=40), RED, 60))
        self.assertTrue(close(self.cursor_at(mica, 310, 300, inside=20), RED))


class IconTheme(unittest.TestCase):
    """reload-icons: every title bar takes the new icon theme's icon, keeps an
    inactive window's dimmer icon, and moves its title when an icon comes or
    goes."""

    @staticmethod
    def write_theme(mica, name, icons):
        """An icon theme in XDG_DATA_HOME with a square SVG per app id."""
        theme = os.path.join(mica.env["XDG_DATA_HOME"], "icons", name)
        apps = os.path.join(theme, "scalable", "apps")
        os.makedirs(apps, exist_ok=True)
        with open(os.path.join(theme, "index.theme"), "w") as index:
            index.write(f"[Icon Theme]\nName={name}\nDirectories=scalable/apps\n\n"
                        "[scalable/apps]\nSize=48\nType=Scalable\n")
        for app_id, color in icons.items():
            with open(os.path.join(apps, f"{app_id}.svg"), "w") as svg:
                svg.write('<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16">'
                          '<rect width="16" height="16" fill="#{:02x}{:02x}{:02x}"/></svg>\n'.format(*color))

    @staticmethod
    def choose(mica, theme):
        os.makedirs(mica.env["XDG_CONFIG_HOME"], exist_ok=True)
        with open(os.path.join(mica.env["XDG_CONFIG_HOME"], "kdeglobals"), "w") as config:
            config.write(f"[Icons]\nTheme={theme}\n")

    @staticmethod
    def bar(mica, w):
        """The middle row of the bar of window `w` (scale 1), from its left
        edge, and the bar's own color."""
        image = mica.pixels()
        column = w["x"] + 200
        top = next(y for y in range(image.height) if image.at(column, y) != (0, 0, 0))
        y = top + BAR // 2
        row = [image.at(w["x"] + x, y) for x in range(0, 200)]
        return row, image.at(column + 60, y)

    def first_drawn(self, row, background, start):
        return next((x for x in range(start, len(row)) if not close(row[x], background, 6)), None)

    def test_icons_follow_the_theme(self):
        with Session() as mica:
            self.write_theme(mica, "mica-red", {"mica.test.themed": RED})
            self.write_theme(mica, "mica-blue", {"mica.test.themed": BLUE, "mica.test.late": BLUE})
            self.choose(mica, "mica-red")
            inactive = mica.open_focused(400, 300, app_id="mica.test.themed", decorated=True)
            # Dragged to the left by its bar: the next window opens beside it.
            w = mica.state().window(inactive)
            x, y = w["x"] + 200, w["y"] + BAR // 2
            mica.input("move", x, y, "sleep", "300", "down", "sleep", "50", "move", x, y + 10, "sleep", "50",
                       "move", 250, y + 10, "sleep", "50", "up")
            mica.wait_for(lambda s: s.window(inactive)["x"] < 100, what="the first window on the left")
            late = mica.open_focused(400, 300, app_id="mica.test.late", decorated=True)
            mica.wait_for(lambda s: s.window(late)["x"] > 500, what="the second window beside it")
            time.sleep(0.3)
            state = mica.state()
            self.assertEqual(state["focused"], late)
            w_inactive, w_late = state.window(inactive), state.window(late)

            row, background = self.bar(mica, w_inactive)
            dimmed_red = row[ICON_X + 8]
            # Inactive: the icon at 60% over the bar.
            expected = dimmed(RED, background)
            self.assertTrue(close(dimmed_red, expected, 6), (dimmed_red, expected))
            row, background = self.bar(mica, w_late)
            # No icon in mica-red: the title from the margin.
            title_before = self.first_drawn(row, background, 9)
            self.assertLess(title_before, ICON_X + 4, row[:40])

            self.choose(mica, "mica-blue")
            mica.command("reload-icons")

            def blue_and_dimmed(_):
                row, background = self.bar(mica, w_inactive)
                return close(row[ICON_X + 8], dimmed(BLUE, background), 6)
            mica.wait_for(blue_and_dimmed, read_state=False, what="the inactive window's icon, blue and dimmed")

            def icon_then_title(_):
                row, background = self.bar(mica, w_late)
                if not close(row[ICON_X + 8], BLUE, 8):
                    return False
                title = self.first_drawn(row, background, ICON_X + ICON_SIZE + 2)
                return title is not None and title >= TITLE_AFTER_ICON - 2
            mica.wait_for(icon_then_title, read_state=False,
                          what="the late window's icon, its title moved after it")


if __name__ == "__main__":
    unittest.main()
