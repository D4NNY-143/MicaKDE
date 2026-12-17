// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// Privacy & security > Virus & threat protection: ClamAV.
//
// The on-access protection (clamav-clamonacc, which needs its daemon), the
// definitions (freshclam) and a manual scan of a folder (clamscan). The first
// two write under /var and ask polkit for the password; the manual scan reads
// the user's own files and runs as the user.
Page {
    id: page

    property string scanPath: ""
    property string notice: ""

    Connections {
        target: Antivirus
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
            glyph: "\uEA18" // Shield
            title: qsTr("On-access protection")
            description: !Antivirus.available ? qsTr("ClamAV is not installed")
                : Antivirus.realtime ? qsTr("On. Files are checked as they are opened.")
                : qsTr("Off. Turn it on to check files as they are opened.")
            trailing: Switch {
                checked: Antivirus.realtime
                usable: Antivirus.available
                onToggled: Antivirus.setRealtime(checked)
            }
        }
    }

    CardGroup {
        title: qsTr("Virus definitions")
        Card {
            glyph: "\uE895" // Sync
            title: Antivirus.definitionsVersion !== "" ? qsTr("Version %1").arg(Antivirus.definitionsVersion)
                                                       : qsTr("No definitions yet")
            description: Antivirus.definitionsDate !== "" ? qsTr("Last updated %1").arg(Antivirus.definitionsDate)
                                                          : qsTr("ClamAV needs its definitions to recognise a virus")
            trailing: Button {
                text: qsTr("Check for updates")
                usable: Antivirus.available && !Antivirus.working
                onClicked: Antivirus.updateDefinitions()
            }
        }
    }

    CardGroup {
        title: qsTr("Manual scan")
        Card {
            glyph: "\uE721" // Search
            title: qsTr("Scan a folder")
            description: qsTr("ClamAV checks the folder and everything under it")
            contentItem: Column {
                width: parent.width
                spacing: 10
                Row {
                    width: parent.width
                    spacing: 8
                    TextBox {
                        id: pathField
                        width: parent.width - scanButton.width - 8
                        placeholderText: qsTr("The folder to scan (empty: your home)")
                        text: page.scanPath
                    }
                    Button {
                        id: scanButton
                        text: Antivirus.scanning ? qsTr("Cancel") : qsTr("Scan")
                        usable: Antivirus.available
                        onClicked: {
                            if (Antivirus.scanning) {
                                Antivirus.cancel()
                                return
                            }
                            page.scanPath = pathField.text
                            Antivirus.scan(pathField.text)
                        }
                    }
                }
                // While it walks the tree: how far it got and the file it is on.
                Column {
                    visible: Antivirus.scanning || Antivirus.summary !== ""
                    width: parent.width
                    spacing: 6
                    Rectangle {
                        width: parent.width
                        height: 4
                        radius: 2
                        color: Theme.control
                        Rectangle {
                            width: parent.width * (Antivirus.total > 0 ? Math.min(1, Antivirus.scanned / Antivirus.total) : 0)
                            height: parent.height
                            radius: 2
                            color: Theme.accentFill
                        }
                    }
                    Text {
                        width: parent.width
                        text: Antivirus.scanning
                            ? qsTr("%1 of %2 files · %3").arg(Antivirus.scanned)
                                .arg(Antivirus.total > 0 ? Antivirus.total : qsTr("?"))
                                .arg(Antivirus.current)
                            : Antivirus.summary
                        color: Theme.textSecondary
                        font.pixelSize: Theme.fontCaption
                        elide: Text.ElideMiddle
                    }
                }
            }
        }
    }

    CardGroup {
        title: qsTr("Current threats")
        visible: Antivirus.threats.length > 0
        Repeater {
            model: Antivirus.threats
            delegate: Card {
                required property var modelData
                glyph: "\uE7BA" // Warning
                title: modelData.name
                description: modelData.path
            }
        }
        Card {
            glyph: "\uE74D" // Delete
            title: qsTr("Forget the list")
            description: qsTr("The files are not touched; only this list is emptied")
            minimumHeight: 48
            clickable: true
            onClicked: Antivirus.forget()
        }
    }
}
