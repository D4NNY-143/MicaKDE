// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// Spiele: MangoHud (Bildrate und Hardware-Einblendung) und Proton, die
// Windows-Schicht, mit der Steam Spiele startet. Die Proton-Builds kommen aus
// mehreren Quellen — Proton-CachyOS, Proton-GE, Proton-EM, Proton-Wineland,
// DW-Proton und Proton-RTSP, dazu Valves Proton aus Steam —, mit ihren
// Versions zur Auswahl, einer Suche nach Aktualisierungen und den
// Startoptionen.
Page {
    id: page

    property string notice: ""
    property string noticeKind: "info"
    property string versionsSource: ""
    property bool showOptions: false

    Connections {
        target: Gaming
        function onFailed(message) {
            page.notice = message
            page.noticeKind = "error"
        }
        function onFinished(message) {
            page.notice = message
            page.noticeKind = "info"
        }
        function onCopied() {
            page.notice = qsTr("The launch options are on the clipboard")
            page.noticeKind = "info"
        }
    }

    // Der Stand oben: was gerade läuft, oder was schiefging.
    Card {
        objectName: "notice"
        visible: page.notice !== "" || Gaming.busy
        glyph: Gaming.busy ? "\uE895" : page.noticeKind === "error" ? "\uE783" : "\uE73E"
        title: Gaming.busy ? qsTr("Running…") : page.noticeKind === "error" ? qsTr("That did not work") : qsTr("Done")
        description: Gaming.busy ? Gaming.progress : page.notice
        first: true
        last: false
    }

    // ------------------------------------------------------------------ MangoHud --
    CardGroup {
        title: qsTr("MangoHud")

        Card {
            objectName: "mangohud"
            glyph: "\uE9D9"
            title: qsTr("Frame rate and hardware overlay")
            description: Gaming.mangoHud
                ? qsTr("Installed. Put “mangohud %command%” into a game's launch options.")
                : qsTr("Shows frame rate, load and temperatures in the game.")
            first: true
            last: true
            trailing: Button {
                text: Gaming.mangoHud ? qsTr("Remove") : qsTr("Install")
                usable: !Gaming.busy
                onClicked: Gaming.mangoHud ? Gaming.removeMangoHud() : Gaming.installMangoHud()
            }
        }
    }

    // --------------------------------------------------------------------- Steam --
    CardGroup {
        title: qsTr("Steam")
        visible: !Gaming.steam

        Card {
            objectName: "steam"
            glyph: "\uE710"
            title: qsTr("Steam is missing")
            description: qsTr("Without Steam the Proton builds are of no use. It is installed with the system's package manager.")
            first: true
            last: true
            trailing: Button {
                text: qsTr("Install")
                usable: !Gaming.busy
                onClicked: Gaming.installSteam()
            }
        }
    }

    // -------------------------------------------------------------------- Proton --
    CardGroup {
        title: qsTr("Proton")

        // Eine Karte je Quelle: Proton-CachyOS, Proton-GE, Proton-EM,
        // Proton-Wineland, DW-Proton, Proton-RTSP und Valves Proton aus Steam.
        Repeater {
            model: Gaming.sources
            delegate: Card {
                required property var modelData
                objectName: "source-" + modelData.id
                first: index === 0
                last: index === Gaming.sources.length - 1 && Gaming.tools.length === 0
                    && (modelData.id !== "valve" || Gaming.steamBuilds.length === 0)
                glyph: modelData.downloadable ? "\uE896" : "\uE7FC"
                title: modelData.name + (modelData.recommended ? "   ·   " + qsTr("Recommended") : "")
                description: modelData.description

                trailing: Row {
                    spacing: 8
                    Button {
                        visible: modelData.downloadable
                        text: qsTr("Versions")
                        subtle: true
                        usable: !Gaming.busy
                        onClicked: {
                            page.versionsSource = modelData.id
                            Gaming.loadVersions(modelData.id)
                            versionsDialog.open()
                        }
                    }
                    Button {
                        visible: modelData.downloadable
                        text: qsTr("Install the newest")
                        accent: true
                        usable: !Gaming.busy
                        onClicked: Gaming.installNewest(modelData.id)
                    }
                }

                contentItem: Column {
                    width: parent.width
                    spacing: 6
                    // Valve stellt kein Archiv bereit: seine Builds liegen bei Steam.
                    Repeater {
                        model: modelData.downloadable ? [] : Gaming.steamBuilds
                        delegate: Row {
                            required property var modelData
                            width: parent.width
                            spacing: 12
                            Text {
                                width: parent.width - takeButton.width - 12
                                text: modelData.name + (modelData.version !== "" ? "  ·  " + modelData.version : "")
                                color: Theme.text
                                font.pixelSize: Theme.fontBody
                                elide: Text.ElideRight
                            }
                            Button {
                                id: takeButton
                                text: qsTr("Take over")
                                usable: !Gaming.busy
                                onClicked: Gaming.adoptSteamBuild(modelData.dir)
                            }
                        }
                    }
                }
            }
        }
    }

    // Was installed ist.
    CardGroup {
        title: qsTr("Installed builds")
        visible: Gaming.tools.length > 0

        Card {
            objectName: "check"
            glyph: "\uE895"
            title: qsTr("Look for updates")
            description: qsTr("Compares the installed builds with the newest versions from their source.")
            first: true
            last: false
            trailing: Button {
                text: Gaming.checking ? qsTr("Looking…") : qsTr("Search")
                usable: !Gaming.busy && !Gaming.checking
                onClicked: Gaming.checkUpdates()
            }
        }

        Repeater {
            model: Gaming.tools
            delegate: Card {
                required property var modelData
                objectName: "tool-" + modelData.dir
                first: false
                last: index === Gaming.tools.length - 1
                glyph: modelData.isDefault ? "\uE735" : "\uE7FC"
                title: modelData.name + (modelData.isDefault ? "  ·  " + qsTr("Default") : "")
                description: (modelData.version !== "" ? modelData.version : qsTr("no version given"))
                    + (modelData.update ? "   ·   " + qsTr("Update available: %1").arg(modelData.latest) : "")
                trailing: Row {
                    spacing: 8
                    Button {
                        visible: modelData.update && modelData.source !== ""
                        text: qsTr("Refresh")
                        accent: true
                        usable: !Gaming.busy
                        onClicked: Gaming.installNewest(modelData.source)
                    }
                    Button {
                        visible: !modelData.isDefault
                        text: qsTr("Make default")
                        usable: !Gaming.busy
                        onClicked: Gaming.setDefault(modelData.dir)
                    }
                    Button {
                        text: qsTr("Remove")
                        usable: !Gaming.busy
                        onClicked: Gaming.removeTool(modelData.dir)
                    }
                }
            }
        }
    }

    // --------------------------------------------------------------- Startoptionen --
    CardGroup {
        title: qsTr("Launch options for Steam")

        Card {
            objectName: "options"
            glyph: "\uE713"
            title: qsTr("Switches for Proton and DXVK")
            description: qsTr("What is switched on is joined into one line that belongs in Steam under “Launch Options”.")
            first: true
            last: true
            trailing: Button {
                text: qsTr("Copy")
                accent: true
                onClicked: Gaming.copyLaunchOptions()
            }
            contentItem: Column {
                width: parent.width
                spacing: 4

                Repeater {
                    model: Gaming.options
                    delegate: Row {
                        required property var modelData
                        width: parent.width
                        spacing: 12
                        Text {
                            width: parent.width - switchItem.width - 12
                            text: modelData.label
                            color: Theme.text
                            font.pixelSize: Theme.fontBody
                            wrapMode: Text.Wrap
                        }
                        Switch {
                            id: switchItem
                            showLabel: false
                            checked: modelData.on
                            onToggled: Gaming.setOption(modelData.id, checked)
                        }
                    }
                }
                Text {
                    width: parent.width
                    text: Gaming.launchOptions
                    color: Theme.textSecondary
                    font.pixelSize: Theme.fontCaption
                    font.family: "monospace"
                    wrapMode: Text.Wrap
                }
            }
        }
    }

    // Der Dialog mit den Versions einer Quelle.
    Dialog {
        id: versionsDialog
        title: qsTr("Versions")
        text: Gaming.versionsOf !== ""
            ? qsTr("%n version(s) found", "", Gaming.versions.length)
            : ""
        dialogWidth: 560
        buttons: [{ text: qsTr("Close"), value: "close" }]
        content: Column {
            width: parent.width
            spacing: 0
            Repeater {
                model: Gaming.versions
                delegate: Row {
                    required property var modelData
                    width: parent.width
                    height: 40
                    spacing: 12
                    Text {
                        width: parent.width - dateItem.width - installItem.width - 24
                        anchors.verticalCenter: parent.verticalCenter
                        text: modelData.tag + "  ·  " + modelData.variant
                            + (modelData.installed ? "  ·  " + qsTr("installed") : "")
                        color: modelData.installed ? Theme.textSecondary : Theme.text
                        font.pixelSize: Theme.fontBody
                        elide: Text.ElideRight
                    }
                    Text {
                        id: dateItem
                        anchors.verticalCenter: parent.verticalCenter
                        text: modelData.date + "  ·  " + Math.round(modelData.size / 1048576) + " MB"
                        color: Theme.textTertiary
                        font.pixelSize: Theme.fontCaption
                    }
                    Button {
                        id: installItem
                        anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Install")
                        accent: !modelData.installed
                        usable: !Gaming.busy
                        onClicked: {
                            versionsDialog.close()
                            Gaming.installVersion(page.versionsSource, modelData.tag)
                        }
                    }
                }
            }
        }
    }
}
