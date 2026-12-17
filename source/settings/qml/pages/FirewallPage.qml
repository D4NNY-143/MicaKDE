// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// Privacy & security > Firewall & network protection: UFW.
//
// Whether the firewall runs and what it allows comes from UFW's own files,
// which anyone can read, so the page shows the real state without a password.
// Turning it on or off, adding a rule and removing one do need root: those go
// through the backend's privileged call (passwordless sudo where it is set up,
// polkit otherwise).
Page {
    id: page

    property string notice: ""
    property int protocol: 0 // 0: TCP, 1: UDP

    Connections {
        target: Firewall
        function onFinished(message) { page.notice = message }
        function onFailed(message) { page.notice = qsTr("That didn't work: %1").arg(message) }
    }

    Text {
        visible: page.notice !== ""
        width: parent.width
        text: page.notice
        color: Theme.textSecondary
        font.pixelSize: Theme.fontCaption
        wrapMode: Text.Wrap
    }

    CardGroup {
        Card {
            glyph: "\uE701" // Wifi (the shield with the waves)
            title: qsTr("Firewall")
            description: !Firewall.available ? qsTr("UFW is not installed")
                : Firewall.enabled ? qsTr("On. Incoming connections are checked.")
                : qsTr("Off. Turn it on to check incoming connections.")
            trailing: Switch {
                checked: Firewall.enabled
                usable: Firewall.available && !Firewall.busy
                onToggled: Firewall.setEnabled(checked)
            }
        }
    }

    CardGroup {
        title: qsTr("Default policies")
        Card {
            glyph: "\uE896" // Download
            title: qsTr("Incoming connections")
            description: Firewall.incoming === "drop" ? qsTr("Blocked unless a rule allows them")
                : Firewall.incoming === "reject" ? qsTr("Refused unless a rule allows them")
                : qsTr("Allowed unless a rule blocks them")
        }
        Card {
            glyph: "\uE898" // Upload
            title: qsTr("Outgoing connections")
            description: Firewall.outgoing === "accept" ? qsTr("Allowed")
                : Firewall.outgoing === "drop" ? qsTr("Blocked unless a rule allows them")
                : qsTr("Refused unless a rule allows them")
        }
    }

    CardGroup {
        title: qsTr("Firewall rules")
        Repeater {
            model: Firewall.rules
            delegate: Card {
                required property var modelData
                required property int index
                glyph: modelData.action === "allow" ? "\uE8FE" : "\uE72E" // Lock / a plug
                title: (modelData.action === "allow" ? qsTr("Allow") : qsTr("Deny"))
                    + " " + modelData.port + "/" + modelData.proto
                description: qsTr("From %1 · %2").arg(modelData.from)
                    .arg(modelData.direction === "in" ? qsTr("incoming") : qsTr("outgoing"))
                first: index === 0
                last: false
                trailing: Button {
                    text: qsTr("Remove")
                    usable: !Firewall.busy
                    onClicked: Firewall.removeRule(modelData.port, modelData.proto, modelData.action === "allow")
                }
            }
        }
        // A new rule: the port, the protocol and the verdict.
        Card {
            glyph: "\uE710" // Add
            title: qsTr("Add a rule")
            description: qsTr("Which connections the firewall should let through")
            first: Firewall.rules.length === 0
            last: true
            contentItem: Row {
                width: parent.width
                spacing: 8
                TextBox {
                    id: portField
                    width: 120
                    placeholderText: qsTr("Port")
                    inputMethodHints: Qt.ImhDigitsOnly
                }
                Choice {
                    id: protocolChoice
                    width: 120
                    model: ["TCP", "UDP"]
                    currentIndex: page.protocol
                    onChosen: index => page.protocol = index
                }
                Button {
                    text: qsTr("Allow")
                    usable: portField.text.trim() !== "" && !Firewall.busy
                    onClicked: {
                        Firewall.addRule(portField.text, page.protocol === 0 ? "tcp" : "udp", true)
                        portField.text = ""
                    }
                }
                Button {
                    text: qsTr("Deny")
                    usable: portField.text.trim() !== "" && !Firewall.busy
                    onClicked: {
                        Firewall.addRule(portField.text, page.protocol === 0 ? "tcp" : "udp", false)
                        portField.text = ""
                    }
                }
            }
        }
    }
}
