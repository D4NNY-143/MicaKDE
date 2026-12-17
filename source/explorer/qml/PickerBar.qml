// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// The bottom of the picker ("Select a folder", FileOperations' counterpart on
// Explorer's side): what would be chosen — the folder the user selected, or
// the one that is open — and the two buttons, like Windows 11's. The sizes
// and the lighter band are measured on the reference image of Windows'
// "Ordner auswählen" (a 72-high band, the name field above the buttons).
Rectangle {
    id: root
    // The TabPage showing the folder.
    property var tab

    readonly property bool fileMode: Pick.mode === "file"
    // "Save as": the field is the *name* to write (editable, pre-filled), the
    // folder is the one being browsed.
    readonly property bool saveMode: Pick.mode === "save"
    // What a click on "Select folder" answers: the selected item when there is
    // exactly one and it may be chosen, otherwise the open folder (a folder
    // picker never answers with nothing).
    readonly property var selection: tab && tab.model && tab.isFolder ? tab.model.selectedPaths() : []
    readonly property string chosen: {
        if (!tab || !tab.isFolder) {
            return ""
        }
        if (root.saveMode) {
            const clean = name.text.trim()
            return clean === "" || clean.includes("/") ? "" : tab.location + "/" + clean
        }
        if (!tab.model) {
            return ""
        }
        const paths = root.selection
        if (root.fileMode) {
            return paths.length === 1 ? paths[0] : ""
        }
        if (paths.length === 1 && tab.model.isDirAt(tab.model.indexOf(paths[0]))) {
            return paths[0]
        }
        return tab.location
    }
    function accept() {
        if (root.chosen !== "") {
            Pick.accept(root.chosen)
        }
    }

    // Enter chooses, Esc gives up, as in Windows' picker.
    Shortcut { sequence: "Return"; onActivated: root.accept() }
    Shortcut { sequence: "Escape"; onActivated: Pick.cancel() }

    height: 80
    // Windows' picker footer is one step away from the window's body: lighter
    // in dark mode (#383838 over #242424), darker in light mode.
    color: Theme.light ? "#f3f3f3" : "#383838"
    border.width: 1
    border.color: Theme.divider

    Text {
        id: label
        x: 16
        y: 16
        text: Pick.fieldLabel
        color: Theme.text
        font.pixelSize: Theme.fontBody
    }
    TextBox {
        id: name
        anchors { left: label.right; leftMargin: 12; right: parent.right; rightMargin: 16; top: parent.top; topMargin: 12 }
        height: 28
        // Saving asks for a name: the field is editable then, and typing
        // replaces the suggested one. Otherwise it shows the whole path (the
        // field is the widest thing here: it scrolls rather than elides).
        readOnly: !root.saveMode
        text: root.saveMode ? Pick.suggestedName : root.chosen
        activeFocusOnTab: root.saveMode
        // A click takes the whole path, ready to copy — or to replace.
        onPressed: name.selectAll()
    }
    Row {
        anchors { right: parent.right; rightMargin: 16; top: name.bottom; topMargin: 10 }
        spacing: 8
        Button {
            objectName: "pickerAccept"
            text: Pick.acceptLabel
            usable: root.chosen !== ""
            onClicked: root.accept()
        }
        Button {
            objectName: "pickerCancel"
            text: qsTr("Cancel")
            onClicked: Pick.cancel()
        }
    }
}
