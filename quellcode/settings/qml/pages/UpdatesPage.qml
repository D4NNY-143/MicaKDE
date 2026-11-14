// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls
import Mica.Updates

// System > Updates, auf dem Paketmanager des Systems (pacman, apt, dnf,
// zypper): Mica hat keinen eigenen Aktualisierungsdienst mehr. "Nach Updates
// suchen" aktualisiert die Paketquellen und listet, was aktualisiert würde; "Install updates" macht das
// Systemupdate samt Hooks und bereinigt am Ende den Paket-Cache. Beides läuft
// versteckt mit root-Rechten.
Page {
    // Der Zustand und der Knopf, darunter was genau aktualisiert wird.
    Card {
        id: card
        objectName: "status"

        readonly property bool hatUpdates: Updates.count > 0
        readonly property bool laeuft: Updates.busy

        function zustand() {
            if (Updates.activity === "checking") {
                return qsTr("Looking for updates…")
            }
            if (Updates.activity === "install") {
                return qsTr("Update running")
            }
            if (Updates.error !== "") {
                return qsTr("That did not work")
            }
            if (hatUpdates) {
                return qsTr("%n update(s) available", "", Updates.count)
            }
            if (Updates.checked) {
                return qsTr("Everything is up to date")
            }
            return qsTr("Not looked yet")
        }
        function wann() {
            if (Updates.activity === "checking" || Updates.activity === "install") {
                return Updates.statusText
            }
            if (!Updates.checked) {
                return qsTr("Looks in the package sources for what can be updated.")
            }
            const zeit = Updates.lastCheck.toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
            const tag = new Date(Updates.lastCheck.getFullYear(), Updates.lastCheck.getMonth(), Updates.lastCheck.getDate())
            const heute = new Date()
            heute.setHours(0, 0, 0, 0)
            const tage = Math.round((heute.getTime() - tag.getTime()) / 86400000)
            if (tage === 0) {
                return qsTr("Last looked: today, %1").arg(zeit)
            }
            if (tage === 1) {
                return qsTr("Last looked: yesterday, %1").arg(zeit)
            }
            return qsTr("Last looked: %1, %2")
                .arg(Updates.lastCheck.toLocaleDateString(Qt.locale(), Locale.ShortFormat)).arg(zeit)
        }

        icon: laeuft ? "system-software-update"
            : Updates.error !== "" ? "dialog-warning"
            : hatUpdates ? "update-high"
            : Updates.checked ? "update-none"
            : "system-software-update"
        title: zustand()
        description: wann()
        minimumHeight: 80

        trailing: Button {
            objectName: "action"
            text: card.hatUpdates && !card.laeuft ? qsTr("Install updates") : qsTr("Look for updates")
            accent: card.hatUpdates && !card.laeuft
            usable: !card.laeuft
            onClicked: card.hatUpdates && !card.laeuft ? Updates.install() : Updates.check()
        }

        contentItem: Column {
            width: parent.width
            spacing: 10

            Text {
                objectName: "manager"
                width: parent.width
                visible: !card.laeuft
                text: qsTr("Package manager: %1").arg(Updates.manager)
                textFormat: Text.PlainText
                color: Theme.textTertiary
                font.pixelSize: Theme.fontCaption
            }

            // Fortschritt: Balken, Prozent, Status.
            Column {
                width: parent.width
                spacing: 6
                visible: card.laeuft

                Rectangle {
                    objectName: "bar"
                    width: parent.width
                    height: 6
                    radius: 3
                    color: Theme.control

                    Rectangle {
                        objectName: "fill"
                        width: parent.width * Math.max(0, Math.min(100, Updates.progress)) / 100
                        height: parent.height
                        radius: parent.radius
                        color: Theme.accent

                        Behavior on width {
                            NumberAnimation {
                                duration: 150
                            }
                        }
                    }
                }
                Text {
                    objectName: "progress"
                    width: parent.width
                    text: Updates.statusText + "  ·  " + Updates.progress + " %"
                    textFormat: Text.PlainText
                    color: Theme.textSecondary
                    font.pixelSize: Theme.fontBody
                    wrapMode: Text.Wrap
                }
            }

            // Was schiefging.
            Text {
                objectName: "error"
                visible: !card.laeuft && text !== ""
                width: parent.width
                text: Updates.error
                textFormat: Text.PlainText
                color: Theme.critical
                font.pixelSize: Theme.fontBody
                wrapMode: Text.Wrap
            }

            // Nach einem Update der eigenen Programme.
            Text {
                objectName: "relogin"
                visible: Updates.needsRelogin
                width: parent.width
                text: qsTr("Sign out and back in to finish; until then the previous version keeps running.")
                textFormat: Text.PlainText
                color: Theme.caution
                font.pixelSize: Theme.fontBody
                wrapMode: Text.Wrap
            }

            // Was genau aktualisiert wird.
            Column {
                objectName: "list"
                width: parent.width
                spacing: 0
                visible: !card.laeuft && Updates.count > 0

                Text {
                    width: parent.width
                    height: 30
                    verticalAlignment: Text.AlignVCenter
                    text: qsTr("%n package(s) will be updated:", "", Updates.count)
                    textFormat: Text.PlainText
                    color: Theme.textSecondary
                    font.pixelSize: Theme.fontBody
                }
                Repeater {
                    model: Updates.updates
                    delegate: Item {
                        required property var modelData
                        width: parent.width
                        height: 32

                        Text {
                            anchors.left: parent.left
                            anchors.verticalCenter: parent.verticalCenter
                            anchors.right: version.left
                            anchors.rightMargin: 12
                            text: modelData.name
                            textFormat: Text.PlainText
                            elide: Text.ElideRight
                            color: Theme.text
                            font.pixelSize: Theme.fontBody
                        }
                        Text {
                            id: version
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            text: modelData.from + "  →  " + modelData.to
                            textFormat: Text.PlainText
                            color: Theme.textTertiary
                            font.pixelSize: Theme.fontCaption
                        }
                        Rectangle {
                            anchors.bottom: parent.bottom
                            width: parent.width
                            height: 1
                            color: Theme.divider
                        }
                    }
                }
            }
        }
    }
}
