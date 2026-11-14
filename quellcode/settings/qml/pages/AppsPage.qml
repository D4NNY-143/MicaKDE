// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

Page {
    CardGroup {
        LinkCard {
            glyph: "\uF2C7" // AppFolder (Apps & features)
            title: qsTr("Installed apps")
            description: qsTr("Uninstall and search apps")
            onClicked: root.navigate("installed-apps")
        }
        LinkCard {
            glyph: "\uE71D" // AllApps
            title: qsTr("Default apps")
            description: qsTr("The apps that open web pages, mail, music, photos and other files")
            onClicked: root.navigate("default-apps")
        }
    }
}
