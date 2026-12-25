// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// The Start button's mark: the four panes of the reference desktop (Windows
// 11), 24 units, a 2-unit gap, a cyan-to-blue gradient in each pane. It is
// drawn here rather than loaded from an icon theme so that it looks the same
// whatever icons are installed.
Item {
    id: root
    width: 24
    height: 24

    readonly property real pane: 11
    readonly property real gap: 2

    component Pane: Rectangle {
        width: root.pane
        height: root.pane
        radius: 1
    }

    // Top left
    Pane {
        x: 0
        y: 0
        gradient: Gradient {
            orientation: Gradient.Horizontal
            GradientStop { position: 0; color: "#7ceeff" }
            GradientStop { position: 1; color: "#4fcbff" }
        }
    }
    // Top right
    Pane {
        x: root.pane + root.gap
        y: 0
        gradient: Gradient {
            orientation: Gradient.Horizontal
            GradientStop { position: 0; color: "#5bd8ff" }
            GradientStop { position: 1; color: "#33b3f2" }
        }
    }
    // Bottom left
    Pane {
        x: 0
        y: root.pane + root.gap
        gradient: Gradient {
            orientation: Gradient.Horizontal
            GradientStop { position: 0; color: "#38bcff" }
            GradientStop { position: 1; color: "#169bef" }
        }
    }
    // Bottom right
    Pane {
        x: root.pane + root.gap
        y: root.pane + root.gap
        gradient: Gradient {
            orientation: Gradient.Horizontal
            GradientStop { position: 0; color: "#21a6f5" }
            GradientStop { position: 1; color: "#0b86dc" }
        }
    }
}
