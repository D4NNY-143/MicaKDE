// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// Network & internet > Ethernet: the card's own settings, what Linux lets you
// change with ethtool and ip. The firewall and the DNS filter have their own
// pages, so nothing of theirs is repeated here.
Page {
    id: page

    property string notice: ""

    Connections {
        target: Ethernet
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
        title: qsTr("Connection")
        Repeater {
            model: Ethernet.linkInfo
            delegate: Card {
                required property var modelData
                required property int index
                title: modelData.label
                description: ""
                minimumHeight: 48
                first: index === 0
                last: index === Ethernet.linkInfo.length - 1
                trailing: Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: modelData.value
                    color: Theme.textSecondary
                    font.pixelSize: Theme.fontBody
                }
            }
        }
    }

    CardGroup {
        title: qsTr("Offloads")
        Repeater {
            model: Ethernet.features
            delegate: Card {
                required property var modelData
                required property int index
                title: modelData.label
                description: modelData.fixed ? qsTr("Fixed by the driver") : ""
                minimumHeight: 48
                first: index === 0
                last: index === Ethernet.features.length - 1
                trailing: Switch {
                    checked: modelData.enabled
                    usable: !modelData.fixed && !Ethernet.busy
                    onToggled: Ethernet.setFeature(modelData.name, checked)
                }
            }
        }
    }

    CardGroup {
        title: qsTr("Buffers and timing")
        visible: Ethernet.ringSupported || Ethernet.coalesceSupported
        Card {
            visible: Ethernet.ringSupported
            glyph: "\uE950" // Component
            title: qsTr("Ring buffers")
            description: qsTr("How many packets the card may hold at once (max %1 / %2)")
                .arg(Ethernet.ringRxMax).arg(Ethernet.ringTxMax)
            contentItem: Row {
                width: parent.width
                spacing: 8
                TextBox {
                    id: ringRxField
                    width: 120
                    text: Ethernet.ringRx
                    inputMethodHints: Qt.ImhDigitsOnly
                    placeholderText: qsTr("RX")
                }
                TextBox {
                    id: ringTxField
                    width: 120
                    text: Ethernet.ringTx
                    inputMethodHints: Qt.ImhDigitsOnly
                    placeholderText: qsTr("TX")
                }
                Button {
                    text: qsTr("Apply")
                    usable: !Ethernet.busy
                    onClicked: Ethernet.setRing(parseInt(ringRxField.text), parseInt(ringTxField.text))
                }
            }
        }
        Card {
            visible: Ethernet.coalesceSupported
            glyph: "\uE916" // Stopwatch
            title: qsTr("Interrupt coalescing")
            description: qsTr("How long the card waits before it asks for the processor, in microseconds")
            contentItem: Row {
                width: parent.width
                spacing: 8
                TextBox {
                    id: coalesceRxField
                    width: 120
                    text: Ethernet.coalesceRx
                    inputMethodHints: Qt.ImhDigitsOnly
                    placeholderText: "RX (µs)"
                }
                TextBox {
                    id: coalesceTxField
                    width: 120
                    text: Ethernet.coalesceTx
                    inputMethodHints: Qt.ImhDigitsOnly
                    placeholderText: "TX (µs)"
                }
                Button {
                    text: qsTr("Apply")
                    usable: !Ethernet.busy
                    onClicked: Ethernet.setCoalesce(parseInt(coalesceRxField.text), parseInt(coalesceTxField.text))
                }
            }
        }
    }

    CardGroup {
        title: qsTr("Power and frames")
        Card {
            visible: Ethernet.wolSupported
            glyph: "\uE7E8" // PowerButton
            title: qsTr("Wake-on-LAN")
            description: qsTr("Let the network start the computer")
            trailing: Switch {
                checked: Ethernet.wol
                usable: !Ethernet.busy
                onToggled: Ethernet.setWol(checked)
            }
        }
        Card {
            visible: Ethernet.eeeSupported
            glyph: "\uE945" // LightningBolt
            title: qsTr("Energy-Efficient Ethernet")
            description: qsTr("Lower power on idle, at a little latency")
            trailing: Switch {
                checked: Ethernet.eee
                usable: !Ethernet.busy
                onToggled: Ethernet.setEee(checked)
            }
        }
        Card {
            glyph: "\uE9D9" // Diagnostic
            title: qsTr("MTU")
            description: qsTr("The largest packet the card sends (1500 is the usual, 9000 jumbo)")
            contentItem: Row {
                width: parent.width
                spacing: 8
                TextBox {
                    id: mtuField
                    width: 120
                    text: Ethernet.mtu
                    inputMethodHints: Qt.ImhDigitsOnly
                }
                Button {
                    text: qsTr("Apply")
                    usable: !Ethernet.busy
                    onClicked: Ethernet.setMtu(parseInt(mtuField.text))
                }
            }
        }
    }
}
