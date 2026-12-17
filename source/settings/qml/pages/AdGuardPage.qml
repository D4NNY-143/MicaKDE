// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// Privacy & security > AdGuard Home: the machine's DNS resolver, with its own
// controls and no web view.
//
// AdGuard filters every lookup on this computer, so it is not something to
// switch off by accident: it runs and comes back with the system (the backend
// turns it on and keeps it on). What is chosen here is where it forwards to
// (the DNS servers), its protection switch, its filter lists and its counters,
// all through AdGuard's API. The panel's login is entered once and kept in
// mica.conf.
Page {
    id: page

    property string notice: ""

    Connections {
        target: AdGuard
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

    // Not signed in yet: the panel's login, once.
    CardGroup {
        title: qsTr("AdGuard Home account")
        visible: AdGuard.available && !AdGuard.signedIn
        Card {
            glyph: "\uE77B" // Contact
            title: qsTr("Sign in to the panel")
            description: qsTr("The user and password AdGuard Home asks for. They are kept in mica.conf.")
            contentItem: Column {
                width: parent.width
                spacing: 8
                TextBox {
                    id: userField
                    width: parent.width
                    text: AdGuard.user
                    placeholderText: qsTr("User")
                }
                TextBox {
                    id: passwordField
                    width: parent.width
                    password: true
                    placeholderText: qsTr("Password")
                }
                Button {
                    text: qsTr("Sign in")
                    usable: userField.text.trim() !== "" && !AdGuard.busy
                    onClicked: AdGuard.signIn(userField.text, passwordField.text)
                }
            }
        }
    }

    CardGroup {
        visible: AdGuard.available
        Card {
            glyph: "\uEA18" // Shield
            title: qsTr("AdGuard Home")
            description: qsTr("The DNS resolver of this computer. It runs and comes back with the system on its own.")
            trailing: Text {
                anchors.verticalCenter: parent.verticalCenter
                text: AdGuard.running ? qsTr("Running") : qsTr("Starting…")
                color: AdGuard.running ? Theme.textSecondary : Theme.accentFill
                font.pixelSize: Theme.fontBody
            }
        }
    }

    // Where AdGuard forwards to.
    CardGroup {
        title: qsTr("DNS servers")
        visible: AdGuard.signedIn
        Card {
            glyph: "\uE774" // Globe
            title: qsTr("Primary and secondary DNS")
            description: qsTr("Where every lookup goes first. Two are recommended, the second is used when the first does not answer.")
            contentItem: Column {
                width: parent.width
                spacing: 8
                TextBox {
                    id: primaryField
                    width: parent.width
                    text: AdGuard.primaryDns
                    placeholderText: qsTr("Primary DNS server")
                }
                TextBox {
                    id: secondaryField
                    width: parent.width
                    text: AdGuard.secondaryDns
                    placeholderText: qsTr("Secondary DNS server")
                }
                Row {
                    spacing: 8
                    Button {
                        text: qsTr("Save")
                        usable: primaryField.text.trim() !== ""
                        onClicked: AdGuard.setDns(primaryField.text, secondaryField.text)
                    }
                    Button {
                        text: qsTr("AdGuard DNS")
                        onClicked: {
                            primaryField.text = "quic://dns.adguard-dns.com"
                            secondaryField.text = "quic://dns.adguard-dns.com"
                            AdGuard.setDns(primaryField.text, secondaryField.text)
                        }
                    }
                    Button {
                        text: qsTr("Cloudflare")
                        onClicked: {
                            primaryField.text = "tls://1.1.1.1"
                            secondaryField.text = "tls://1.0.0.1"
                            AdGuard.setDns(primaryField.text, secondaryField.text)
                        }
                    }
                    Button {
                        text: qsTr("Quad9")
                        onClicked: {
                            primaryField.text = "tls://dns.quad9.net"
                            secondaryField.text = ""
                            AdGuard.setDns(primaryField.text, secondaryField.text)
                        }
                    }
                }
            }
        }
    }

    CardGroup {
        title: qsTr("Protection")
        visible: AdGuard.signedIn
        Card {
            glyph: "\uE72E" // Lock
            title: qsTr("Block ads and trackers")
            description: AdGuard.protection ? qsTr("On") : qsTr("Off")
            trailing: Switch {
                checked: AdGuard.protection
                onToggled: AdGuard.setProtection(checked)
            }
        }
        Card {
            glyph: "\uE9D9" // Diagnostic
            title: qsTr("%1 DNS queries").arg(AdGuard.queries)
            description: qsTr("%1 of them were blocked (%2 %)")
                .arg(AdGuard.blocked)
                .arg(AdGuard.queries > 0 ? Math.round(1000 * AdGuard.blocked / AdGuard.queries) / 10 : 0)
            minimumHeight: 48
        }
    }

    CardGroup {
        title: qsTr("Filter lists")
        visible: AdGuard.signedIn
        Repeater {
            model: AdGuard.filters
            delegate: Card {
                required property var modelData
                required property int index
                glyph: "\uE8A5" // Document
                title: modelData.name
                description: qsTr("%n rules", "", modelData.rules)
                first: index === 0
                last: false
                trailing: Switch {
                    checked: modelData.enabled
                    onToggled: AdGuard.setFilterEnabled(modelData.id, checked)
                }
            }
        }
        Card {
            glyph: "\uE895" // Sync
            title: qsTr("Update the filter lists")
            description: qsTr("Ask the lists' addresses for their newest rules")
            first: AdGuard.filters.length === 0
            last: true
            minimumHeight: 48
            clickable: true
            onClicked: AdGuard.updateFilters()
        }
    }

    CardGroup {
        title: qsTr("Related")
        visible: AdGuard.signedIn
        Card {
            glyph: "\uE77B" // Contact
            title: qsTr("Sign out")
            description: qsTr("Forget the user and password kept in mica.conf")
            minimumHeight: 48
            clickable: true
            onClicked: AdGuard.signOut()
        }
    }
}
