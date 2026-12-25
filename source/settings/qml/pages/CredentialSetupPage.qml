// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// System > Password storage: the Secret Service backend that apps such as
// Discord, Chrome and VS Code keep their sign-ins in. Mica's session starts
// the chosen daemon (session/credential-compat); the choice applies at the
// next login.
Page {
    id: page

    readonly property string status: Prefs.credentialStatus
    readonly property string statusText: {
        switch (page.status) {
        case "ok":
            return qsTr("The password store is running.")
        case "limited":
            return qsTr("KWallet is running, but apps that need the Secret Service (Discord, Chrome, VS Code) cannot reach it. Choose GNOME Keyring or install ksecretd.")
        case "missing":
            return qsTr("The chosen password store is not installed.")
        case "conflict":
            return qsTr("Another password store is already running. Log out and back in to use the chosen one.")
        case "unverified":
            return qsTr("Whether the password store is running could not be checked.")
        case "failed":
            return qsTr("The password store could not be started. The session log has the details.")
        default:
            return qsTr("The password store starts at the next login.")
        }
    }

    CardGroup {
        Card {
            glyph: "\uE8D7"
            title: qsTr("GNOME Keyring")
            description: Prefs.isSecretBackendInstalled("gnome")
                ? qsTr("Works with Discord, Chrome, VS Code and other apps. Unlocked with the login password.")
                : qsTr("Not installed. Install gnome-keyring to use it.")
            trailing: RadioButton {
                text: ""
                usable: Prefs.isSecretBackendInstalled("gnome")
                checked: Prefs.secretBackend === "gnome"
                onToggled: if (checked) Prefs.secretBackend = "gnome"
            }
        }
        Card {
            glyph: "\uE8D7"
            title: qsTr("KWallet")
            description: Prefs.isSecretBackendInstalled("kwallet")
                ? qsTr("KDE's password store. Apps that only know the Secret Service need ksecretd.")
                : qsTr("Not installed. Install kwallet to use it.")
            trailing: RadioButton {
                text: ""
                usable: Prefs.isSecretBackendInstalled("kwallet")
                checked: Prefs.secretBackend === "kwallet"
                onToggled: if (checked) Prefs.secretBackend = "kwallet"
            }
        }
        Card {
            glyph: "\uE946"
            title: qsTr("Status")
            description: page.statusText
        }
    }

    Text {
        width: parent.width
        topPadding: 12
        text: qsTr("The choice applies at the next login. Apps keep the passwords already stored; nothing is moved between the two stores.")
        textFormat: Text.PlainText
        color: Theme.textSecondary
        font.pixelSize: Theme.fontCaption
        wrapMode: Text.Wrap
    }
}
