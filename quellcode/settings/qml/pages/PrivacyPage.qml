// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// Privacy & security, like Windows 11's: "Security at a glance", the grid of
// the protections and what each one is doing. The first tile, Virus & threat
// protection, is ClamAV (VirusPage.qml).
Page {
    Text {
        width: parent.width
        text: qsTr("Check the security and integrity status of your device here and take the actions you need.")
        color: Theme.textSecondary
        font.pixelSize: Theme.fontBody
        wrapMode: Text.Wrap
        bottomPadding: 8
    }

    Grid {
        id: grid
        width: parent.width
        columns: 3
        spacing: 12
        readonly property real cellWidth: (width - (columns - 1) * spacing) / columns

        Repeater {
            model: [
                {
                    glyph: "\uEA18", // Shield
                    title: qsTr("Virus & threat protection"),
                    description: Antivirus.protectedNow ? qsTr("No action needed.")
                        : !Antivirus.available ? qsTr("ClamAV is not installed.")
                        : !Antivirus.realtime ? qsTr("On-access protection is off.")
                        : Antivirus.definitionsOld ? qsTr("The definitions are old.")
                        : qsTr("Threats were found."),
                    state: Antivirus.protectedNow ? "ok" : "warning",
                    page: "virus"
                },
                { glyph: "\uE77B", title: qsTr("Account protection"), description: qsTr("No action needed.") },
                {
                    glyph: "\uE701", // Wifi (the shield with the waves)
                    title: qsTr("Firewall & network protection"),
                    description: !Firewall.available ? qsTr("UFW is not installed.")
                        : Firewall.enabled ? qsTr("No action needed.")
                        : qsTr("The firewall is off."),
                    state: Firewall.available && Firewall.enabled ? "ok" : "warning",
                    page: "firewall"
                },
                { glyph: "\uE8A7", title: qsTr("App & browser control"), description: qsTr("No action needed.") },
                { glyph: "\uE977", title: qsTr("Device security"), description: qsTr("Manage the hardware security features") },
                { glyph: "\uE95E", title: qsTr("Device performance & health"), description: qsTr("No action needed.") },
                { glyph: "\uE716", title: qsTr("Family options"), description: qsTr("Manage how your family uses the devices.") },
                { glyph: "\uE81C", title: qsTr("Protection history"), description: qsTr("See the latest protections") },
                {
                    glyph: "\uEA18", // Shield
                    title: qsTr("AdGuard Home"),
                    description: !AdGuard.available ? qsTr("AdGuard Home is not installed.")
                        : !AdGuard.running ? qsTr("AdGuard Home is stopped.")
                        : !AdGuard.protection ? qsTr("The ad filter is paused.")
                        : qsTr("No action needed."),
                    state: AdGuard.available && AdGuard.running && AdGuard.protection ? "ok" : "warning",
                    page: "adguard"
                }
            ]
            delegate: SecurityTile {
                required property var modelData
                width: grid.cellWidth
                glyph: modelData.glyph
                title: modelData.title
                description: modelData.description
                state: modelData.state !== undefined ? modelData.state : "ok"
                clickable: modelData.page !== undefined
                onClicked: root.navigate(modelData.page)
            }
        }
    }

    CardGroup {
        title: qsTr("Related support")
        Card {
            glyph: "\uE897" // Help
            title: qsTr("Help with Mica security")
            description: qsTr("ClamAV's manual, on-access protection and what to do with a threat")
            chevron: true
        }
    }
}
