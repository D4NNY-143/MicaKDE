// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// System, like Windows 11's: the device at the top, then the items, each with
// the icon Microsoft's app draws (Segoe Fluent Icons, Card's `glyph`).
Page {
    // The device: wallpaper thumbnail, name, Rename.
    Item {
        width: parent.width
        height: 140
        Rectangle {
            id: preview
            width: 186
            height: 116
            radius: Theme.radiusCard
            color: "black"
            clip: true
            Image {
                anchors.fill: parent
                anchors.margins: 4
                source: Prefs.wallpaper.startsWith(":") ? "qrc" + Prefs.wallpaper : "file://" + Prefs.wallpaper
                sourceSize: Qt.size(356, 216)
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
            }
        }
        Column {
            anchors { left: preview.right; leftMargin: 20; verticalCenter: preview.verticalCenter }
            spacing: 2
            Text {
                text: About.hostname
                color: Theme.text
                font.pixelSize: Theme.fontSubtitle
                font.weight: Font.DemiBold
            }
            Text {
                text: About.model
                visible: text !== ""
                color: Theme.textSecondary
                font.pixelSize: Theme.fontBody
            }
            Text {
                text: qsTr("Rename")
                color: Theme.accentFill
                font.pixelSize: Theme.fontBody
                topPadding: 4
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.navigate("about")
                }
            }
        }
    }

    CardGroup {
        LinkCard {
            glyph: "\uE7F4"
            title: qsTr("Display")
            description: qsTr("Monitors, brightness, night light, display profile")
            onClicked: root.navigate("display")
        }
        LinkCard {
            glyph: "\uE767"
            title: qsTr("Sound")
            description: qsTr("Volume levels, output, input, sound devices")
            onClicked: root.navigate("sound")
        }
        LinkCard {
            glyph: "\uEA8F"
            title: qsTr("Notifications")
            description: qsTr("Alerts from apps and the system, do not disturb")
            onClicked: root.navigate("notifications")
        }
        LinkCard {
            icon: "qrc:/mica/assets/focus.svg"
            title: qsTr("Focus")
            description: qsTr("Lessen distractions")
            onClicked: root.navigate("focus")
        }
        LinkCard {
            glyph: "\uE7E8"
            title: qsTr("Power & battery")
            description: Status.batteryPresent ? qsTr("Sleep, battery usage, energy saver") : qsTr("Screen and sleep, power mode")
            onClicked: root.navigate("power")
        }
        LinkCard {
            glyph: "\uEDA2"
            title: qsTr("Storage")
            description: qsTr("Storage space, drives, configuration rules")
            onClicked: root.navigate("storage")
        }
        LinkCard {
            glyph: "\uE8D7"
            title: qsTr("Password storage")
            description: qsTr("Where apps such as Discord keep their sign-ins")
            onClicked: root.navigate("credential-setup")
        }
        LinkCard {
            glyph: "\uE72D"
            title: qsTr("Nearby sharing")
            description: qsTr("Discoverability, received files location")
            onClicked: root.navigate("nearby")
        }
    }
}
