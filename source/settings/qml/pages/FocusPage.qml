// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// System > Focus, like Windows 11's: the focus session, which silences
// notifications, and the way to the notifications' own page.
Page {
    CardGroup {
        Card {
            glyph: "\uE708" // QuietHours
            title: qsTr("Do not disturb")
            description: qsTr("Silence notifications while a focus session runs")
            trailing: Switch {
                checked: Prefs.doNotDisturb
                onToggled: Prefs.doNotDisturb = checked
            }
        }
        LinkCard {
            glyph: "\uEA8F" // Alert (the bell)
            title: qsTr("Notifications")
            description: qsTr("Alerts from apps and the system")
            onClicked: root.navigate("notifications")
        }
        LinkCard {
            glyph: "\uE7B5" // SetlockScreen
            title: qsTr("Notifications on the lock screen")
            description: qsTr("Choose what shows while the screen is locked")
            onClicked: root.navigate("notifications")
        }
    }
}
