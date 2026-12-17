// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Controls
import QtQuick.Window

// The built-in Mica greeter, compiled into mica-greeter (no theme files).
// Idle: the wallpaper and the clock only. The login controls appear on the
// first mouse movement, click or key press, and fade out again after a while
// without interaction while the password field is empty.
Window {
    id: root
    visible: true
    visibility: Window.FullScreen
    flags: Qt.Window | Qt.FramelessWindowHint
    color: "#101010"

    property string timeText: Qt.formatDateTime(new Date(), "HH:mm")
    property string dateText: Qt.formatDateTime(new Date(), "dddd d MMMM")
    property bool controlsVisible: false

    readonly property bool multipleUsers: Greeter.users.length > 1
    readonly property int userIndex: {
        for (let i = 0; i < Greeter.users.length; ++i) {
            if (Greeter.users[i].name === Greeter.user)
                return i
        }
        return -1
    }
    readonly property string userRealName: {
        if (userIndex >= 0 && userIndex < Greeter.users.length)
            return Greeter.users[userIndex].realName
        return Greeter.user
    }
    readonly property string statusText: Greeter.message !== ""
        ? Greeter.message : (Greeter.busy ? qsTr("Signing in…") : "")

    function showControls() {
        if (!controlsVisible) {
            controlsVisible = true
            password.forceActiveFocus()
        }
        idleTimer.restart()
    }

    function hideControls() {
        if (!controlsVisible)
            return
        // Clear while still visible: textChanged must not bring the controls
        // back from noteInteraction().
        password.clear()
        controlsVisible = false
        idleTimer.stop()
        keyCatcher.forceActiveFocus()
    }

    function noteInteraction() {
        if (!controlsVisible)
            showControls()
        else
            idleTimer.restart()
    }

    function submit() {
        if (!Greeter.busy)
            Greeter.login(password.text)
    }

    function cycleUser(step) {
        const count = Greeter.users.length
        if (count < 2 || Greeter.busy)
            return
        let index = userIndex
        if (index < 0)
            index = 0
        else
            index = (index + step + count) % count
        Greeter.user = Greeter.users[index].name
    }

    function updateClock() {
        const now = new Date()
        root.timeText = Qt.formatDateTime(now, "HH:mm")
        root.dateText = Qt.formatDateTime(now, "dddd d MMMM")
    }

    Image {
        anchors.fill: parent
        source: "file:///usr/share/mica/greeter-wallpaper.jpg"
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
    }

    Rectangle {
        anchors.fill: parent
        color: Qt.rgba(0, 0, 0, 0.35)
    }

    // Any movement, click or wheel over the wallpaper brings the controls in
    // and postpones their fade-out. The login controls sit above this area.
    MouseArea {
        objectName: "idleMouseArea"
        anchors.fill: parent
        hoverEnabled: true
        onPositionChanged: root.noteInteraction()
        onClicked: root.noteInteraction()
        onWheel: root.noteInteraction()
    }

    // Keys while the controls are hidden. The password field has the focus
    // whenever the controls are visible, so this only sees the first key.
    Item {
        id: keyCatcher
        objectName: "keyCatcher"
        anchors.fill: parent
        Keys.onPressed: function(event) {
            root.showControls()
            if (event.text.length > 0 && event.text.charCodeAt(0) >= 0x20
                    && (event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier)) === 0) {
                password.insert(password.text.length, event.text)
            }
            event.accepted = true
        }
    }

    // The clock and date stay in both states, centered and clear of the
    // controls below.
    Column {
        id: clockBlock
        width: 320
        anchors.horizontalCenter: parent.horizontalCenter
        y: Math.round(root.height * 0.27)
        spacing: 6

        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            text: root.timeText
            color: "white"
            font.pixelSize: 110
            font.weight: Font.Light
        }

        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            text: root.dateText
            color: Qt.rgba(1, 1, 1, 0.88)
            font.pixelSize: 22
        }
    }

    Column {
        id: loginControls
        objectName: "loginControls"
        width: 320
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: clockBlock.bottom
        anchors.topMargin: 40
        spacing: 14
        enabled: root.controlsVisible
        opacity: root.controlsVisible ? 1 : 0
        visible: root.controlsVisible || opacity > 0
        Behavior on opacity {
            NumberAnimation {
                duration: 220
                easing.type: Easing.InOutQuad
            }
        }

        Row {
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: 16

            Text {
                id: previousUser
                visible: root.multipleUsers
                anchors.verticalCenter: parent.verticalCenter
                text: "‹"
                color: previousArea.containsMouse ? "white" : Qt.rgba(1, 1, 1, 0.6)
                font.pixelSize: 24
                MouseArea {
                    id: previousArea
                    anchors.fill: parent
                    anchors.margins: -6
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    enabled: root.multipleUsers && !Greeter.busy
                    onPositionChanged: root.noteInteraction()
                    onClicked: {
                        root.noteInteraction()
                        root.cycleUser(-1)
                    }
                }
            }

            Text {
                anchors.verticalCenter: parent.verticalCenter
                text: root.userRealName
                color: "white"
                font.pixelSize: 18
            }

            Text {
                id: nextUser
                visible: root.multipleUsers
                anchors.verticalCenter: parent.verticalCenter
                text: "›"
                color: nextArea.containsMouse ? "white" : Qt.rgba(1, 1, 1, 0.6)
                font.pixelSize: 24
                MouseArea {
                    id: nextArea
                    anchors.fill: parent
                    anchors.margins: -6
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    enabled: root.multipleUsers && !Greeter.busy
                    onPositionChanged: root.noteInteraction()
                    onClicked: {
                        root.noteInteraction()
                        root.cycleUser(1)
                    }
                }
            }
        }

        Item {
            width: 320
            height: 44
            anchors.horizontalCenter: parent.horizontalCenter

            TextField {
                id: password
                objectName: "passwordField"
                anchors.fill: parent
                placeholderText: qsTr("Password")
                placeholderTextColor: Qt.rgba(1, 1, 1, 0.45)
                color: "white"
                selectionColor: "#0078d4"
                selectedTextColor: "white"
                font.pixelSize: 15
                echoMode: TextInput.Password
                leftPadding: 14
                rightPadding: 48
                enabled: !Greeter.busy
                background: Rectangle {
                    color: Qt.rgba(0.169, 0.169, 0.169, 0.9)
                    radius: 8
                    border.width: password.activeFocus ? 2 : 1
                    border.color: password.activeFocus ? "#0078d4" : Qt.rgba(1, 1, 1, 0.14)
                }
                onAccepted: root.submit()
                onTextChanged: root.noteInteraction()
                onActiveFocusChanged: {
                    if (activeFocus)
                        root.noteInteraction()
                }
                Keys.onPressed: root.noteInteraction()
            }

            // Movement over the field still counts as interaction. Clicks are
            // not accepted here, so editing works as usual.
            MouseArea {
                anchors.fill: parent
                hoverEnabled: true
                acceptedButtons: Qt.NoButton
                cursorShape: Qt.IBeamCursor
                onPositionChanged: root.noteInteraction()
            }

            Item {
                width: 44
                height: parent.height
                anchors.right: parent.right
                opacity: Greeter.busy ? 0.4 : 1

                Text {
                    anchors.centerIn: parent
                    text: "➜"
                    color: submitArea.containsMouse && !Greeter.busy ? "white"
                        : Qt.rgba(1, 1, 1, 0.72)
                    font.pixelSize: 18
                    font.weight: Font.DemiBold
                }

                MouseArea {
                    id: submitArea
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    enabled: !Greeter.busy
                    onPositionChanged: root.noteInteraction()
                    onClicked: {
                        root.noteInteraction()
                        root.submit()
                    }
                }
            }
        }

        Text {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            color: Greeter.failed ? "#ffd2d2" : Qt.rgba(1, 1, 1, 0.85)
            style: Text.Outline
            styleColor: Qt.rgba(0, 0, 0, 0.8)
            font.pixelSize: 14
            text: root.statusText
            visible: text !== ""
        }
    }

    Timer {
        id: idleTimer
        objectName: "idleTimer"
        interval: 30000
        repeat: false
        onTriggered: {
            if (root.controlsVisible && !Greeter.busy && password.text === "")
                root.hideControls()
        }
    }

    Timer {
        interval: 1000
        running: true
        repeat: true
        onTriggered: root.updateClock()
    }

    Connections {
        target: Greeter
        function onSucceeded() {
            root.visible = false
            Qt.quit()
        }
        function onFailedChanged() {
            if (!Greeter.failed)
                return
            password.clear()
            root.noteInteraction()
            // busy becomes false in the same call: take focus back afterwards.
            Qt.callLater(function() {
                if (root.controlsVisible)
                    password.forceActiveFocus()
            })
        }
    }

    Component.onCompleted: {
        keyCatcher.forceActiveFocus()
        root.requestActivate()
    }
}
