// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// Accounts, like Windows 11's: your own account (name, password) and the other
// people on this PC. The changes go through AccountsService (Accounts), whose
// privileged calls ask polkit, which Mica's own agent draws.
Page {
    id: page

    // What to tell the user after a change.
    property string notice: ""
    Connections {
        target: Accounts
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
        title: qsTr("Your account")
        Card {
            glyph: "\uE77B" // Contact
            title: Accounts.realName !== "" ? Accounts.realName
                : Accounts.loginName !== "" ? Accounts.loginName : qsTr("Account")
            description: Accounts.administrator ? qsTr("Administrator · %1").arg(Accounts.loginName)
                                                : qsTr("Standard user · %1").arg(Accounts.loginName)
        }
        Card {
            glyph: "\uE8AC" // Rename
            title: qsTr("Change your account name")
            description: qsTr("The name shown on the sign-in screen and in Settings")
            trailing: Button {
                text: qsTr("Change")
                onClicked: {
                    nameField.text = Accounts.realName
                    nameDialog.open()
                }
            }
        }
        Card {
            glyph: "\uE72E" // Lock
            title: qsTr("Change your password")
            description: qsTr("A new password for %1").arg(Accounts.loginName)
            trailing: Button {
                text: qsTr("Change")
                onClicked: {
                    passwordField.text = ""
                    confirmField.text = ""
                    passwordDialog.open()
                }
            }
        }
    }

    CardGroup {
        title: qsTr("Other users")
        Repeater {
            model: Accounts.others
            delegate: Card {
                required property var modelData
                glyph: "\uE77B"
                title: modelData.realName !== "" ? modelData.realName : modelData.loginName
                description: modelData.administrator ? qsTr("Administrator · %1").arg(modelData.loginName)
                                                     : qsTr("Standard user · %1").arg(modelData.loginName)
            }
        }
        Card {
            glyph: "\uE710" // Add
            title: qsTr("Add someone else to this PC")
            description: qsTr("Create a local account for another person")
            clickable: true
            onClicked: {
                userField.text = ""
                fullField.text = ""
                newPasswordField.text = ""
                adminSwitch.checked = false
                addDialog.open()
            }
        }
    }

    // --- the dialogs ---
    Dialog {
        id: nameDialog
        title: qsTr("Change your account name")
        buttons: [{ text: qsTr("Cancel"), value: "cancel" },
                  { text: qsTr("Change"), accent: true, value: "ok" }]
        onChosen: value => { if (value === "ok") Accounts.setRealName(nameField.text) }
        TextBox {
            id: nameField
            width: parent.width
            placeholderText: qsTr("Your name")
        }
    }

    Dialog {
        id: passwordDialog
        title: qsTr("Change your password")
        buttons: [{ text: qsTr("Cancel"), value: "cancel" },
                  { text: qsTr("Change"), accent: true, value: "ok" }]
        onChosen: value => {
            if (value !== "ok") return
            if (passwordField.text.length === 0 || passwordField.text !== confirmField.text) {
                page.notice = qsTr("The two passwords must match")
                return
            }
            Accounts.setPassword(passwordField.text)
        }
        Column {
            width: parent.width
            spacing: 8
            TextBox { id: passwordField; width: parent.width; password: true; placeholderText: qsTr("New password") }
            TextBox { id: confirmField; width: parent.width; password: true; placeholderText: qsTr("Confirm the password") }
        }
    }

    Dialog {
        id: addDialog
        title: qsTr("Add someone else to this PC")
        dialogWidth: 480
        buttons: [{ text: qsTr("Cancel"), value: "cancel" },
                  { text: qsTr("Add"), accent: true, value: "ok" }]
        onChosen: value => {
            if (value !== "ok") return
            Accounts.createUser(userField.text, fullField.text, newPasswordField.text, adminSwitch.checked)
        }
        Column {
            width: parent.width
            spacing: 8
            TextBox { id: userField; width: parent.width; placeholderText: qsTr("Username (for signing in)") }
            TextBox { id: fullField; width: parent.width; placeholderText: qsTr("Full name") }
            TextBox { id: newPasswordField; width: parent.width; password: true; placeholderText: qsTr("Password") }
            Row {
                spacing: 10
                Switch { id: adminSwitch }
                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("Make this user an administrator")
                    color: Theme.text
                    font.pixelSize: Theme.fontBody
                }
            }
        }
    }
}
