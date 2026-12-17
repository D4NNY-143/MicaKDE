// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// Themes' Reset: Mica Official and no styles, the mode and the accent left
// as they are. Undo, for a few seconds, puts the theme and every style back
// at once (UndoBar), in one write of mica.conf.
Card {
    id: card
    // Mica Official's name, as its file gives it.
    readonly property string micaName: { Prefs.themesRevision; return Prefs.displayName("", "mica") || "Mica Official" }

    icon: "edit-undo"
    title: qsTr("Reset")
    description: qsTr("%1 and no styles. Light or dark mode and the accent stay").arg(micaName)
    trailing: Button {
        objectName: "reset"
        text: qsTr("Reset")
        usable: Prefs.visualTheme !== "mica" || Object.values(Prefs.surfaceStyles).some(s => s !== "")
        onClicked: {
            const theme = Prefs.visualTheme
            const styles = Object.assign({}, Prefs.surfaceStyles)
            Prefs.resetThemes()
            if (Prefs.visualTheme !== "mica" || Object.values(Prefs.surfaceStyles).some(s => s !== "")) {
                return
            }
            root.offerUndo(qsTr("%1 is in use, with no styles").arg(card.micaName),
                () => Prefs.setThemeAndStyles(theme, styles))
        }
    }
}
