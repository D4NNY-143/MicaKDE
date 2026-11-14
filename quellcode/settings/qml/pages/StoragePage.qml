// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// System > Storage, like Windows 11's: what takes the space, and the way to
// free it.
Page {
    CardGroup {
        LinkCard {
            glyph: "\uF2C7" // AppFolder (Apps & features)
            title: qsTr("Installed apps")
            description: qsTr("Uninstall apps to free space")
            onClicked: root.navigate("installed-apps")
        }
        Card {
            glyph: "\uE8DA" // OpenLocal? (a folder)
            title: qsTr("Your files")
            description: qsTr("Documents, pictures, music and videos")
        }
        Card {
            glyph: "\uE74D" // Delete
            title: qsTr("Temporary files")
            description: qsTr("Nothing to clean up right now")
        }
    }
}
