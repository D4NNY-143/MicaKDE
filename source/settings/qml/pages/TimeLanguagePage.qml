// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

Page {
    CardGroup {
        LinkCard {
            icon: "preferences-system-time"
            title: qsTr("Date & time")
            description: qsTr("Time zone, automatic clock settings")
            onClicked: root.navigate("datetime")
        }
        Card {
            icon: "preferences-desktop-locale"
            title: qsTr("Mica language")
            description: qsTr("The language of Mica's menus, windows and settings")
            // Language names stay in their own language, like on Windows.
            trailing: Choice {
                model: [qsTr("Same as the system"), "Deutsch", "English", "Español", "Français", "Italiano"]
                currentIndex: Prefs.language === "de" ? 1 : Prefs.language === "en" ? 2
                    : Prefs.language === "es" ? 3 : Prefs.language === "fr" ? 4
                    : Prefs.language === "it" ? 5 : 0
                onChosen: index => Prefs.language = ["", "de", "en", "es", "fr", "it"][index]
            }
        }
        LinkCard {
            icon: "input-keyboard"
            title: qsTr("Keyboard")
            description: qsTr("Keyboard layouts, key repeat")
            onClicked: root.navigate("keyboard")
        }
    }
}
