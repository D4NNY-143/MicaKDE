// Mica greeter theme for SDDM.
// Pure Qt Quick: wallpaper, clock, user selection and password.
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Window

Item {
    id: root
    width: Screen.width
    height: Screen.height

    property string timeText: Qt.formatDateTime(new Date(), "HH:mm")
    property string dateText: Qt.formatDateTime(new Date(), "dddd, d MMMM")

    function login() {
        if (password.text.length === 0)
            return
        errorText.text = ""
        sddm.login(userBox.currentIndex, password.text, sessionModel.lastIndex)
    }

    Image {
        anchors.fill: parent
        source: "background.jpg"
        fillMode: Image.PreserveAspectCrop
    }

    Rectangle {
        anchors.fill: parent
        color: Qt.rgba(0, 0, 0, 0.45)
    }

    Column {
        anchors.left: parent.left
        anchors.top: parent.top
        anchors.margins: 80
        spacing: 6

        Text {
            text: root.timeText
            color: "white"
            font.pixelSize: 88
            font.weight: Font.Light
        }
        Text {
            text: root.dateText
            color: Qt.rgba(1, 1, 1, 0.85)
            font.pixelSize: 22
        }
    }

    Rectangle {
        id: card
        anchors.centerIn: parent
        width: 420
        height: content.implicitHeight + 56
        radius: 12
        color: Qt.rgba(0.11, 0.11, 0.11, 0.94)
        border.color: Qt.rgba(1, 1, 1, 0.12)

        ColumnLayout {
            id: content
            anchors.fill: parent
            anchors.margins: 28
            spacing: 14

            Rectangle {
                Layout.alignment: Qt.AlignHCenter
                Layout.preferredWidth: 64
                Layout.preferredHeight: 64
                radius: 32
                color: "#0078d4"
                Text {
                    anchors.centerIn: parent
                    text: userBox.currentText.length > 0 ? userBox.currentText.charAt(0).toUpperCase() : "?"
                    color: "white"
                    font.pixelSize: 30
                    font.weight: Font.DemiBold
                }
            }

            ComboBox {
                id: userBox
                Layout.fillWidth: true
                model: userModel
                textRole: "name"
                font.pixelSize: 16
                onActivated: (index) => userModel.lastIndex = index
            }

            TextField {
                id: password
                Layout.fillWidth: true
                Layout.preferredHeight: 44
                placeholderText: qsTr("Password")
                placeholderTextColor: "#9a9a9a"
                color: "white"
                font.pixelSize: 16
                echoMode: TextInput.Password
                leftPadding: 12
                background: Rectangle {
                    color: "#2b2b2b"
                    radius: 6
                    border.color: password.activeFocus ? "#0078d4" : "#3a3a3a"
                }
                onAccepted: root.login()
            }

            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: 44
                radius: 6
                color: signIn.pressed ? "#0067b8" : "#0078d4"

                Text {
                    anchors.centerIn: parent
                    text: qsTr("Sign in")
                    color: "white"
                    font.pixelSize: 16
                    font.weight: Font.DemiBold
                }
                MouseArea {
                    id: signIn
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.login()
                }
            }

            Text {
                id: errorText
                Layout.fillWidth: true
                color: "#ff6b6b"
                font.pixelSize: 13
                wrapMode: Text.Wrap
                text: ""
            }
        }
    }

    Timer {
        interval: 1000
        running: true
        repeat: true
        onTriggered: {
            root.timeText = Qt.formatDateTime(new Date(), "HH:mm")
            root.dateText = Qt.formatDateTime(new Date(), "dddd, d MMMM")
        }
    }

    Connections {
        target: sddm
        function onLoginFailed() {
            errorText.text = qsTr("Wrong user name or password")
            password.text = ""
            password.forceActiveFocus()
        }
    }

    Component.onCompleted: {
        userBox.currentIndex = userModel.lastIndex
        password.forceActiveFocus()
    }
}
