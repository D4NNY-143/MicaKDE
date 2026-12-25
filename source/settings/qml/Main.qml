// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Window
import Mica.Controls

// The Settings window, like Windows 11: account, search and sections on the
// left; the page on the right, with its path in the title.
Window {
    id: root
    width: 1100
    height: 760
    minimumWidth: 760
    minimumHeight: 500
    visible: true
    title: qsTr("Settings")
    // The flat window background of the reference: Mica's Mica takes the
    // wallpaper's tint, Windows 11's Settings stays a plain dark grey.
    color: Theme.light ? "#f3f3f3" : "#202020"

    onActiveChanged: {
        Theme.windowActive = active
        if (active) {
            Prefs.reload() // the shell may have changed something (Do not disturb...)
        }
    }

    // --- the pages ---
    readonly property var pages: ({
        "system": { title: qsTr("System"), parent: "", file: "SystemPage.qml", icon: "computer" },
        "display": { title: qsTr("Display"), parent: "system", file: "DisplayPage.qml", icon: "video-display" },
        "sound": { title: qsTr("Sound"), parent: "system", file: "SoundPage.qml", icon: "audio-speakers" },
        "sound-device": { title: qsTr("Properties"), parent: "sound", file: "SoundDevicePage.qml", icon: "audio-card" },
        "volume-mixer": { title: qsTr("Volume mixer"), parent: "sound", file: "VolumeMixerPage.qml", icon: "view-media-equalizer" },
        "notifications": { title: qsTr("Notifications"), parent: "system", file: "NotificationsPage.qml", icon: "preferences-desktop-notification" },
        "focus": { title: qsTr("Focus"), parent: "system", file: "FocusPage.qml", icon: "preferences-desktop-notification" },
        "power": { title: qsTr("Power & battery"), parent: "system", file: "PowerPage.qml", icon: "preferences-system-power-management" },
        "storage": { title: qsTr("Storage"), parent: "system", file: "StoragePage.qml", icon: "drive-harddisk" },
        "nearby": { title: qsTr("Nearby sharing"), parent: "system", file: "NearbySharingPage.qml", icon: "emblem-shared" },
        "about": { title: qsTr("About"), parent: "system", file: "AboutPage.qml", icon: "help-about" },
        "updates": { title: qsTr("Updates"), parent: "", file: "UpdatesPage.qml", icon: "system-software-update" },
        "bluetooth": { title: qsTr("Bluetooth & devices"), parent: "", file: "BluetoothPage.qml", icon: "preferences-system-bluetooth" },
        "network": { title: qsTr("Network & internet"), parent: "", file: "NetworkPage.qml", icon: "preferences-system-network" },
        "personalization": { title: qsTr("Personalization"), parent: "", file: "PersonalizationPage.qml", icon: "preferences-desktop-theme" },
        "background": { title: qsTr("Background"), parent: "personalization", file: "BackgroundPage.qml", icon: "preferences-desktop-wallpaper" },
        "colors": { title: qsTr("Colors"), parent: "personalization", file: "ColorsPage.qml", icon: "preferences-desktop-color" },
        "taskbar": { title: qsTr("Taskbar"), parent: "personalization", file: "TaskbarPage.qml", icon: "preferences-system-windows" },
        "apps": { title: qsTr("Apps"), parent: "", file: "AppsPage.qml", icon: "preferences-desktop-default-applications" },
        "installed-apps": { title: qsTr("Installed apps"), parent: "apps", file: "InstalledAppsPage.qml", icon: "view-list-details" },
        "default-apps": { title: qsTr("Default apps"), parent: "apps", file: "DefaultAppsPage.qml", icon: "preferences-desktop-default-applications" },
        "default-app": { title: qsTr("Apps"), parent: "default-apps", file: "DefaultAppPage.qml", icon: "preferences-desktop-default-applications" },
        "accounts": { title: qsTr("Accounts"), parent: "", file: "AccountsPage.qml", icon: "user-identity" },
        "time-language": { title: qsTr("Time & language"), parent: "", file: "TimeLanguagePage.qml", icon: "preferences-system-time" },
        "datetime": { title: qsTr("Date & time"), parent: "time-language", file: "DateTimePage.qml", icon: "preferences-system-time" },
        "keyboard": { title: qsTr("Keyboard"), parent: "time-language", file: "KeyboardPage.qml", icon: "input-keyboard" },
        "gaming": { title: qsTr("Gaming"), parent: "", file: "GamingPage.qml", icon: "applications-games" },
        "mouse": { title: qsTr("Mouse"), parent: "bluetooth", file: "MousePage.qml", icon: "input-mouse" },
        "touchpad": { title: qsTr("Touchpad"), parent: "bluetooth", file: "TouchpadPage.qml", icon: "input-touchpad" },
        "clipboard": { title: qsTr("Clipboard"), parent: "system", file: "ClipboardPage.qml", icon: "edit-paste" },
        "credential-setup": { title: qsTr("Password storage"), parent: "system", file: "CredentialSetupPage.qml", icon: "dialog-password" },
        "night-light": { title: qsTr("Night light"), parent: "display", file: "NightLightPage.qml", icon: "redshift-status-on" },
        "accessibility": { title: qsTr("Accessibility"), parent: "", file: "AccessibilityPage.qml", icon: "preferences-desktop-accessibility" },
        "privacy": { title: qsTr("Security at a glance"), navTitle: qsTr("Privacy & security"), parent: "", file: "PrivacyPage.qml", icon: "security-high" },
        "virus": { title: qsTr("Virus & threat protection"), parent: "privacy", file: "VirusPage.qml", icon: "security-high" },
        "firewall": { title: qsTr("Firewall & network protection"), parent: "privacy", file: "FirewallPage.qml", icon: "security-high" },
        "adguard": { title: qsTr("AdGuard Home"), parent: "privacy", file: "AdGuardPage.qml", icon: "security-high" },
        "ethernet": { title: qsTr("Ethernet"), parent: "network", file: "EthernetPage.qml", icon: "network-wired" }
    })
    // The navigation, in Windows 11's order (the reference's screenshots).
    readonly property var sections: ["system", "bluetooth", "network", "personalization", "apps",
        "accounts", "time-language", "gaming", "accessibility", "privacy", "updates"]
    // The pages' own artwork: Windows 11's Settings icons, the original files
    // (settings/assets/nav), as the reference asks.
    readonly property var navIcons: ({
        "system": "system", "bluetooth": "bluetooth", "network": "network",
        "personalization": "personalization", "apps": "apps", "accounts": "accounts",
        "time-language": "time-language", "gaming": "gaming",
        "accessibility": "accessibility", "privacy": "privacy", "updates": "updates"
    })
    function navIcon(name) {
        const file = navIcons[name]
        return file !== undefined ? "qrc:/mica/assets/nav/" + file + ".png"
            : "image://fileicon/" + encodeURIComponent(pages[name].icon)
    }
    // The names the shell uses (systemactions.cpp) for the menu entries.
    readonly property var aliases: ({
        "settings": "system", "personalize": "personalization", "taskbar-settings": "taskbar",
        "notification-settings": "notifications", "sound-settings": "sound", "devices": "bluetooth",
        "mobility": "power", "computer": "about", "installed-apps": "installed-apps",
        "bluetooth-settings": "bluetooth", "night-light-settings": "night-light", "accessibility-settings": "accessibility",
        "colors-settings": "colors"
    })

    // The output or input System > Sound > Properties shows: {kind, name}
    // (its node.name), and its device's name, which stays when the device
    // is turned off and its outputs and inputs are gone.
    property var soundDevice: ({ kind: "", name: "", device: "" })
    readonly property string soundDeviceTitle: {
        const list = soundDevice.kind === "output" ? Audio.outputs : soundDevice.kind === "input" ? Audio.inputs : []
        const endpoint = list.find(e => e.name === soundDevice.name)
        if (endpoint !== undefined) {
            return endpoint.description
        }
        const device = Audio.devices.find(d => d.name === soundDevice.device)
        return device !== undefined ? device.description : ""
    }
    // The Ethernet card the Network page opened the settings of.
    property string ethernetDevice: ""
    function showEthernet(device) {
        ethernetDevice = device
        Ethernet.setDevice(device)
        navigate("ethernet")
    }

    function showSoundDevice(kind, name, device) {
        soundDevice = { kind: kind, name: name, device: device }
        navigate("sound-device")
    }

    property string current: "system"
    readonly property string section: {
        let name = current
        while (pages[name] && pages[name].parent !== "") {
            name = pages[name].parent
        }
        return name
    }
    readonly property var crumbs: {
        const list = []
        let name = current
        while (name !== "" && pages[name]) {
            // The app in Default apps has its name in the path.
            const title = name === "default-app" && DefaultApps.selectedName !== "" ? DefaultApps.selectedName
                : name === "sound-device" && soundDeviceTitle !== "" ? soundDeviceTitle
                : pages[name].title
            list.unshift({ name: name, title: title })
            name = pages[name].parent
        }
        // Home isn't a parent in the path, like on Windows.
        return list
    }

    function navigate(name, fromHistory) {
        name = aliases[name] || name
        if (!pages[name]) {
            name = "system"
        }
        if (!fromHistory && (name !== current || history.length === 0)) {
            const h = history.slice(0, historyIndex + 1)
            h.push(name)
            history = h
            historyIndex = h.length - 1
        }
        current = name
        search.text = ""
    }

    // The pages visited, for Back and Forward like Windows 11's Settings:
    // Alt+arrows, the keyboard's Back/Forward keys and the mouse's side
    // buttons (common/navigationbuttons.cpp), whatever has the focus.
    property var history: []
    property int historyIndex: -1
    function back() {
        if (historyIndex > 0) {
            historyIndex--
            navigate(history[historyIndex], true)
        }
    }
    function forward() {
        if (historyIndex < history.length - 1) {
            historyIndex++
            navigate(history[historyIndex], true)
        }
    }
    Shortcut { sequences: [StandardKey.Back]; onActivated: root.back() }
    Shortcut { sequences: [StandardKey.Forward]; onActivated: root.forward() }

    Component.onCompleted: navigate(Router.initialPage)

    Connections {
        target: Router
        function onPageRequested(page) {
            if (page !== "") {
                root.navigate(page)
            }
            if (root.visibility === Window.Minimized) {
                root.showNormal()
            }
            root.requestActivate()
        }
    }

    // --- search: "Find a setting" ---
    readonly property var searchIndex: [
        { page: "display", text: qsTr("Display"), keys: qsTr("resolution scale refresh rate hz orientation monitor multiple displays arrangement") },
        { page: "display", text: qsTr("Change the screen resolution"), keys: qsTr("resolution") },
        { page: "display", text: qsTr("Change the scale"), keys: qsTr("scale size text dpi zoom") },
        { page: "display", text: qsTr("Refresh rate"), keys: qsTr("hz refresh rate frequency") },
        { page: "display", text: qsTr("Change the brightness"), keys: qsTr("brightness backlight dim bright monitor ddc") },
        { page: "sound", text: qsTr("Sound"), keys: qsTr("volume speakers headphones microphone output input sound") },
        { page: "sound", text: qsTr("Choose your output device"), keys: qsTr("output speakers headphones") },
        { page: "sound", text: qsTr("Microphone"), keys: qsTr("input recording level test") },
        { page: "volume-mixer", text: qsTr("Volume mixer"), keys: qsTr("app volume apps sound output input per app mixer reset") },
        { page: "sound", text: qsTr("Sample rate"), keys: qsTr("sample rate hz khz format bit depth quality resampling bit-perfect") },
        { page: "sound", text: qsTr("Restart audio"), keys: qsTr("restart audio sound stuck pipewire wireplumber reset") },
        { page: "notifications", text: qsTr("Notifications"), keys: qsTr("do not disturb alerts") },
        { page: "notifications", text: qsTr("Do not disturb"), keys: qsTr("silent notifications") },
        { page: "power", text: qsTr("Power"), keys: qsTr("screen off sleep idle battery energy saver lock") },
        { page: "power", text: qsTr("Turn off the screen after"), keys: qsTr("idle timeout") },
        { page: "power", text: qsTr("Power mode"), keys: qsTr("profile performance balanced") },
        { page: "about", text: qsTr("About"), keys: qsTr("specifications processor ram memory pc name rename version kernel graphics card") },
        { page: "about", text: qsTr("Rename this PC"), keys: qsTr("device name hostname") },
        { page: "updates", text: qsTr("Updates"), keys: qsTr("update upgrade new version install check release channel beta experimental") },
        { page: "updates", text: qsTr("Check for updates"), keys: qsTr("update check new version") },
        { page: "updates", text: qsTr("Update channel"), keys: qsTr("beta experimental channel branch commit development") },
        { page: "bluetooth", text: qsTr("Bluetooth"), keys: qsTr("devices headphones mouse keyboard pair add") },
        { page: "bluetooth", text: qsTr("Add device"), keys: qsTr("pair bluetooth new") },
        { page: "network", text: qsTr("Network & internet"), keys: qsTr("wifi wi-fi ethernet cable ip dns connection") },
        { page: "network", text: qsTr("Wi-Fi"), keys: qsTr("wireless network password") },
        { page: "personalization", text: qsTr("Personalization"), keys: qsTr("theme appearance") },
        { page: "background", text: qsTr("Background"), keys: qsTr("picture desktop photo wallpaper") },
        { page: "colors", text: qsTr("Colors"), keys: qsTr("accent color theme dark light mode") },
        { page: "colors", text: qsTr("Choose your mode"), keys: qsTr("dark light theme apps mode") },
        { page: "taskbar", text: qsTr("Taskbar"), keys: qsTr("taskbar alignment left center end task") },
        { page: "apps", text: qsTr("Apps"), keys: qsTr("programs applications") },
        { page: "installed-apps", text: qsTr("Installed apps"), keys: qsTr("uninstall remove programs") },
        { page: "default-apps", text: qsTr("Default apps"), keys: qsTr("browser mail player open with default") },
        { page: "default-apps", text: qsTr("Choose the app for a file type"), keys: qsTr("pdf mp3 video music photos images extension file type link mailto archives zip documents") },
        { page: "default-apps", text: qsTr("Default browser"), keys: qsTr("web browser firefox chrome brave internet") },
        { page: "datetime", text: qsTr("Date & time"), keys: qsTr("clock time zone sync ntp") },
        { page: "time-language", text: qsTr("Language"), keys: qsTr("language english german french spanish italian italiano deutsch francais espanol inglese traduccion translation") },
            { page: "keyboard", text: qsTr("Keyboard"), keys: qsTr("layout language input typing key repeat") },
        { page: "mouse", text: qsTr("Mouse"), keys: qsTr("pointer speed primary button left-handed wheel scrolling lines acceleration precision") },
        { page: "touchpad", text: qsTr("Touchpad"), keys: qsTr("tap click gestures fingers scrolling laptop trackpad") },
        { page: "touchpad", text: qsTr("Touchpad gestures"), keys: qsTr("three fingers four fingers switch desktops apps") },
        { page: "clipboard", text: qsTr("Clipboard"), keys: qsTr("clipboard history win+v copy paste") },
        { page: "clipboard", text: qsTr("Snipping Tool"), keys: qsTr("screenshot capture print screen snip") },
        { page: "credential-setup", text: qsTr("Password storage"), keys: qsTr("keyring secret service passwords sign-in discord chrome") },
        { page: "night-light", text: qsTr("Night light"), keys: qsTr("night warm colors blue evening schedule sunset") },
        { page: "display", text: qsTr("Tearing in games"), keys: qsTr("games tearing latency full screen vsync") },
        { page: "display", text: qsTr("Direct scanout"), keys: qsTr("direct scanout black screen glitch game full screen flicker") },
        { page: "accessibility", text: qsTr("Accessibility"), keys: qsTr("low vision color blindness") },
        { page: "accessibility", text: qsTr("Magnifier"), keys: qsTr("zoom magnify magnifier") },
        { page: "accessibility", text: qsTr("Color filters"), keys: qsTr("grayscale color blindness deuteranopia protanopia tritanopia") },
        { page: "accessibility", text: qsTr("Sticky keys"), keys: qsTr("sticky keys shift ctrl alt keyboard") },
        { page: "accessibility", text: qsTr("Animation effects"), keys: qsTr("animations motion reduce movement visual effects") },
        { page: "accessibility", text: qsTr("Animation duration"), keys: qsTr("animations speed slow fast duration") }
    ]
    readonly property var searchResults: {
        const q = search.text.trim().toLowerCase()
        if (q === "") {
            return []
        }
        return searchIndex.filter(e => e.text.toLowerCase().indexOf(q) >= 0 || e.keys.indexOf(q) >= 0).slice(0, 8)
    }

    // --- the top bar: "Settings" with Back, the search pill centered ---
    Item {
        id: topBar
        width: parent.width
        height: 48


        // "Find a setting": a rounded pill, centered.
        TextBox {
            id: search
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.verticalCenter: parent.verticalCenter
            width: Math.max(240, Math.min(440, parent.width - 360))
            height: 32
            leftPadding: 36
            rightPadding: 14
            placeholderText: qsTr("Find a setting")
            background: Fill {
                radius: height / 2
                color: search.activeFocus ? Theme.controlHover : Theme.control
                border.width: 1
                border.color: search.activeFocus ? Theme.accentFill : Theme.controlStroke
            }
            Icon {
                anchors { left: parent.left; leftMargin: 12; verticalCenter: parent.verticalCenter }
                name: "edit-find"
                opacity: 0.85
            }
            Keys.onReturnPressed: {
                if (root.searchResults.length > 0) {
                    root.navigate(root.searchResults[0].page)
                }
            }
            Keys.onEscapePressed: text = ""
        }

        // Search results, below the box.
        Rectangle {
            visible: root.searchResults.length > 0 && search.activeFocus
            anchors { top: search.bottom; topMargin: 6; horizontalCenter: search.horizontalCenter }
            width: search.width
            height: results.height + 8
            radius: Theme.radiusOverlay
            color: Theme.flyout
            border.width: 1
            border.color: Qt.rgba(0, 0, 0, 0.4)
            z: 10
            Column {
                id: results
                x: 4
                y: 4
                width: parent.width - 8
                Repeater {
                    model: root.searchResults
                    delegate: Fill {
                        id: result
                        required property var modelData
                        width: results.width
                        height: 40
                        radius: Theme.radius
                        color: resultMouse.containsMouse ? Theme.subtleHover : Theme.subtleRest
                        Image {
                            x: 10
                            anchors.verticalCenter: parent.verticalCenter
                            width: 18
                            height: 18
                            source: root.navIcon(result.modelData.page)
                            sourceSize: Qt.size(width, height)
                        }
                        Text {
                            x: 40
                            width: parent.width - 48
                            anchors.verticalCenter: parent.verticalCenter
                            text: result.modelData.text
                            color: Theme.text
                            font.pixelSize: Theme.fontBody
                            elide: Text.ElideRight
                        }
                        MouseArea {
                            id: resultMouse
                            anchors.fill: parent
                            hoverEnabled: true
                            onClicked: root.navigate(result.modelData.page)
                        }
                    }
                }
            }
        }
    }

    // --- navigation on the left ---
    Item {
        id: nav
        y: topBar.height
        width: 296
        height: parent.height - topBar.height

        // The account, like Windows 11: picture, name and the account's kind.
        Item {
            id: account
            x: 16
            y: -22
            width: nav.width - 32
            height: 60

            Image {
                id: avatar
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                width: 60
                height: 60
                source: "qrc:/mica/assets/account.png"
                sourceSize: Qt.size(width, height)
            }
            Column {
                anchors { left: avatar.right; leftMargin: 14; verticalCenter: parent.verticalCenter }
                width: account.width - avatar.width - 14
                spacing: 1
                Text {
                    width: parent.width
                    text: Accounts.realName !== "" ? Accounts.realName
                        : Accounts.loginName !== "" ? Accounts.loginName : About.userName
                    color: Theme.text
                    font.pixelSize: 16
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                Text {
                    text: qsTr("Local account")
                    color: Theme.textSecondary
                    font.pixelSize: Theme.fontCaption
                }
            }
            MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: root.navigate("accounts")
            }
        }

        ListView {
            id: sectionList
            // Pinned: the account moved up, the list stays where it was.
            anchors { top: parent.top; topMargin: 92; left: parent.left; right: parent.right; bottom: parent.bottom }
            leftMargin: 8
            rightMargin: 8
            interactive: contentHeight > height
            boundsBehavior: Flickable.StopAtBounds
            model: root.sections
            spacing: 0
            delegate: Fill {
                id: entry
                required property string modelData
                readonly property bool selected: root.section === modelData
                width: sectionList.width - 16
                height: 40
                radius: Theme.radius
                color: entryMouse.pressed ? Theme.subtlePressed : selected || entryMouse.containsMouse ? Theme.subtleHover : Theme.subtleRest

                Rectangle {
                    visible: entry.selected
                    anchors { left: parent.left; verticalCenter: parent.verticalCenter; leftMargin: 1 }
                    width: 3
                    height: entryMouse.pressed ? 10 : 16
                    radius: 1.5
                    color: Theme.accentFill
                }
                Image {
                    x: 16
                    anchors.verticalCenter: parent.verticalCenter
                    width: 20
                    height: 20
                    source: root.navIcon(entry.modelData)
                    sourceSize: Qt.size(width, height)
                }
                Text {
                    x: 52
                    anchors.verticalCenter: parent.verticalCenter
                    text: root.pages[entry.modelData].navTitle !== undefined
                        ? root.pages[entry.modelData].navTitle : root.pages[entry.modelData].title
                    color: Theme.text
                    font.pixelSize: Theme.fontBody
                }
                MouseArea {
                    id: entryMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    onClicked: root.navigate(entry.modelData)
                }
            }
        }
    }

    // --- the page ---
    Item {
        id: content
        anchors { left: nav.right; top: topBar.bottom; bottom: parent.bottom; right: parent.right; leftMargin: 20 }

        PageHeader {
            id: header
            y: 20
            crumbs: root.crumbs
            onNavigate: name => root.navigate(name)
        }

        Loader {
            id: pageLoader
            anchors { top: header.bottom; topMargin: 20; left: parent.left; right: parent.right; bottom: parent.bottom }
            source: Qt.resolvedUrl(root.pages[root.current].file)
            onLoaded: {
                item.opacity = 0
                slide.y = 24 * Theme.motion
                enter.restart()
            }
            transform: Translate { id: slide }
            ParallelAnimation {
                id: enter
                NumberAnimation { target: pageLoader.item; property: "opacity"; to: 1; duration: Theme.normal }
                Eased { target: slide; property: "y"; to: 0; duration: Theme.long }
            }
        }
    }
}
