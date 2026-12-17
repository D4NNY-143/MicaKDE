// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// System > Nearby sharing, like Windows 11's: who can find this PC and where
// what it receives goes.
Page {
    CardGroup {
        Card {
            glyph: "\uE72D" // Share
            title: qsTr("Nearby sharing")
            description: qsTr("Share with the devices around you over the local network")
            trailing: Switch {
                checked: false
            }
        }
        Card {
            glyph: "\uE8B7" // Folder
            title: qsTr("Save the files I receive to")
            description: qsTr("Downloads")
        }
    }
}
