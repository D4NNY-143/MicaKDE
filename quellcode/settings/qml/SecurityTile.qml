// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// A "Security at a glance" tile, like Windows 11's: Microsoft's own icon with
// a green check on it (Segoe Fluent Icons), the title and the line below.
// `state`: "ok" draws the green check, "warning" a plain icon.
Fill {
    id: tile
    property string glyph
    property string state: "ok"
    property string title
    property string description
    property bool clickable: false
    signal clicked()

    height: 140
    radius: Theme.radiusCard
    color: mouse.pressed && clickable ? Theme.cardPressed : mouse.containsMouse && clickable ? Theme.cardHover : Theme.card
    border.width: 1
    border.color: Theme.cardStroke

    Text {
        id: icon
        x: 20
        y: 16
        width: 34
        height: 36
        text: tile.glyph
        color: Theme.accentFill
        font.family: "Segoe Fluent Icons"
        font.pixelSize: 24
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
    }
    // The green check over the icon's lower right, like Windows Security's.
    Rectangle {
        visible: tile.state === "ok"
        x: icon.x + 18
        y: icon.y + 20
        width: 16
        height: 16
        radius: 8
        color: "#107c10"
        Text {
            anchors.centerIn: parent
            text: "\uE73E" // CheckMark
            color: "white"
            font.family: "Segoe Fluent Icons"
            font.pixelSize: 12
        }
    }
    Column {
        anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 20; rightMargin: 16; topMargin: 68 }
        spacing: 4
        Text {
            width: parent.width
            text: tile.title
            color: Theme.text
            font.pixelSize: Theme.fontBody
            font.weight: Font.DemiBold
            wrapMode: Text.Wrap
        }
        Text {
            width: parent.width
            text: tile.description
            color: Theme.textSecondary
            font.pixelSize: Theme.fontCaption
            wrapMode: Text.Wrap
            maximumLineCount: 3
            elide: Text.ElideRight
        }
    }
    MouseArea {
        id: mouse
        anchors.fill: parent
        hoverEnabled: tile.clickable
        enabled: tile.clickable
        cursorShape: tile.clickable ? Qt.PointingHandCursor : Qt.ArrowCursor
        onClicked: tile.clicked()
    }
}
