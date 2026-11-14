// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Shapes
import QtQuick.Effects
import Mica.Controls
import "tiles.js" as Tiles

// The Start menu, like Windows 11's (25H2/26H2): one scrollable page with the
// search at the top, the pinned apps, and "Alle" below. The All section shows
// the installed apps grouped into categories, as an alphabetic grid or as an
// alphabetic list; the view switch sits next to its title and the menu
// remembers the choice. A category card unfolds in place into the list of its
// apps, like Windows' category flyout, and folds back on a second click. The
// account and the power button are at the bottom.
//
// The sizes are those of the reference image (a 1440p screenshot) at the size
// it is looked at: 672 wide, 693 high, 8 columns, category cards of 128, a
// darker band behind the search and above the footer.
Window {
    id: root

    visible: false
    // The panel with room for its shadow around it (docs/visual-coherence.md
    // §6.9), cut where the window meets the taskbar, and at the output's edge
    // when the taskbar is aligned left (placeStartMenu sets `atLeft`): the
    // panel rests 12 units from both.
    property bool atLeft: false
    readonly property real room: shadow.reach
    readonly property real roomLeft: atLeft ? 12 : room
    width: roomLeft + 706 + room
    // On short outputs it gets shorter: the search at the top must stay
    // visible, the shadow above it is cut.
    readonly property real panelHeight: Math.min(728, Screen.height - Theme.taskbarHeight - 44)
    height: Math.min(room + panelHeight + 12, Screen.height - Theme.taskbarHeight)
    color: "transparent"
    // Asked of logind only once: can the computer suspend?
    readonly property bool canSuspend: Shell.canSuspend()
    // The band behind the search and the footer: a touch darker than the panel
    // in the reference (which is dark mode only).
    readonly property color bandColor: Theme.light ? Theme.footer : "#1c1c1c"
    // The panel's own corners, a touch rounder than the other panels'.
    readonly property int panelRadius: 12

    // ------------------------------------------------------------ the views --
    // The All section's view, like Windows 11's: the categories, the alphabetic
    // grid, or the alphabetic list. Windows remembers the choice; this does too
    // while the menu lives (its window is never destroyed).
    property string view: "category"
    // The category opened by its card (its index), -1: none. The tile grows
    // into a panel in front of the menu, like Windows; a click beside it (or
    // Esc) closes it again.
    property int openCategory: -1

    readonly property bool searching: search.text.length > 0
    readonly property bool gridIsCategories: view === "category" && !searching
    readonly property bool gridIsList: view === "list" && !searching
    // The columns of the app grid: the categories are four across like Windows,
    // the grid eight, the list is one column of rows (a list, scrollable).
    readonly property int appColumns: gridIsCategories ? 4 : gridIsList ? 1 : 8

    // ------------------------------------------------------------ the apps ---
    // The apps the search shows, in the launcher's order, as a plain array so
    // the three views can all be shown from it.
    readonly property var appItems: {
        search.text // the same as Apps.query, but observable while empty
        Apps.count
        Apps.catalogRevision
        return Apps.visibleApps()
    }
    // The apps grouped into Windows 11's Start categories, the fullest first.
    readonly property var categoryGroups: {
        Apps.count
        Apps.catalogRevision
        return Apps.categoryGroups()
    }

    // The rows the scrolling list shows, one delegate per row: the categories
    // four at a time, the grid eight apps at a time, the list one app per row.
    // A ListView (not a GridView) because an unfolded category makes its row
    // taller than the others.
    function chunk(items, size) {
        const rows = []
        for (let i = 0; i < items.length; i += size) {
            rows.push(items.slice(i, i + size))
        }
        return rows
    }
    readonly property int rowColumns: gridIsCategories ? 4 : appColumns
    readonly property var rows: chunk(gridIsCategories ? categoryGroups : appItems, rowColumns)
    // The apps of the unfolded category, two columns of rows.
    readonly property var openCategoryApps: openCategory >= 0 && openCategory < categoryGroups.length
        ? categoryGroups[openCategory].apps : []

    // The pinned apps, installed, without duplicates (the same app as a package
    // and as a Flatpak).
    readonly property var pinned: {
        // entry(id) is not observable: depend explicitly on catalogue changes.
        Apps.catalogRevision
        const seen = {}
        const out = []
        for (const id of Shell.startPins) {
            const e = Apps.entry(id)
            if (e.name && !seen[e.name]) {
                seen[e.name] = true
                out.push({ id: id, name: e.name, iconName: e.iconName })
            }
        }
        return out
    }
    // Windows' "Angeheftet" shows two rows; "Alle anzeigen" expands it.
    readonly property int pinnedColumns: 8
    readonly property int pinnedLimit: 2 * pinnedColumns
    property bool showAllPins: false
    readonly property var shownPins: showAllPins ? pinned : pinned.slice(0, pinnedLimit)
    readonly property bool pinsExpandable: pinned.length > pinnedLimit

    // Without pins the heading goes away with them, as on Windows.
    readonly property bool showPinned: !searching && pinned.length > 0
    readonly property bool pinsShown: showPinned

    // The keyboard's cell: a pinned one (`pinnedSelection`, its index) or the
    // flat index among the rows' cells (`currentCell`). Shown once a key moves
    // it, or at once among search results.
    property int pinnedSelection: -1
    property int currentCell: 0
    property bool selecting: false
    readonly property bool selectionShown: selecting || searching
    onPinnedChanged: pinnedSelection = Math.min(pinnedSelection, pinned.length - 1)
    onViewChanged: openCategory = -1

    // The keyboard's letters for the All section's view.
    function viewName() {
        return view === "list" ? qsTr("List") : view === "grid" ? qsTr("Grid") : qsTr("Category")
    }
    // The names of Windows 11's Start categories (its local, fixed set).
    function categoryName(key) {
        switch (key) {
        case "productivity": return qsTr("Productivity")
        case "utilities": return qsTr("Utilities & tools")
        case "social": return qsTr("Social")
        case "entertainment": return qsTr("Entertainment")
        case "music": return qsTr("Music")
        case "creativity": return qsTr("Creativity")
        case "games": return qsTr("Games")
        case "education": return qsTr("Education")
        default: return qsTr("Other")
        }
    }

    // The Start menu is above the taskbar, centered or at the left: from its
    // coordinates to the output's, for right-click menus.
    function screenPoint(item, x, y) {
        const p = item.mapToItem(null, x, y)
        return Qt.point((atLeft ? 0 : (Screen.width - root.width) / 2) + p.x,
                        Screen.height - Theme.taskbarHeight - root.height + p.y)
    }

    // The view switch of the All section: a flyout with the three views, the
    // current one checked, like Windows.
    function openViewMenu(item) {
        const choose = name => ({ text: name === "category" ? qsTr("Category") : name === "grid" ? qsTr("Grid") : qsTr("List"),
            checked: root.view === name,
            action: () => {
                root.view = name
                root.resetSelection()
            } })
        const p = screenPoint(item, 0, item.height + 6)
        Menus.open([choose("category"), choose("grid"), choose("list")], p.x, p.y,
            { screen: root.screen ? root.screen.name : Shell.primaryScreen })
    }

    // A category card was clicked: it unfolds in place into the list of its
    // apps (Windows opens the category the same way); a second click folds it
    // back.
    function toggleCategory(index) {
        openCategory = openCategory === index ? -1 : index
    }

    // An app's menu (docs/renderer.md §14.7): recent files and tasks at the
    // top, like the jump list; then the Start entries.
    function appMenu(id, pinnedTile) {
        const entries = []
        const recent = Jumps.recent(id, 5)
        if (recent.length > 0) {
            entries.push({ header: qsTr("Recent") })
            recent.forEach(f => entries.push({ text: f.name.replace(/&/g, "&&"), icon: f.icon, action: () => { Apps.launchWithFile(id, f.url); root.close() } }))
        }
        const actions = Apps.actions(id)
        if (actions.length > 0) {
            entries.push({ header: qsTr("Tasks") })
            actions.forEach(a => entries.push({ text: a.name.replace(/&/g, "&&"), icon: a.icon, action: () => { Apps.launchAction(id, a.id); root.close() } }))
        }
        if (entries.length > 0) {
            entries.push({ separator: true })
        }
        const inStart = Shell.startPins.indexOf(id) >= 0
        const taskbar = Tasks.isPinned(id)
            ? { text: qsTr("Unpin from &taskbar"), icon: "window-unpin", action: () => Tasks.unpin(id) }
            : { text: qsTr("Pin to &taskbar"), icon: "window-pin", action: () => Tasks.pin(id) }
        const desktop = { text: qsTr("Add to &desktop"), icon: "user-desktop", action: () => root.addToDesktop(id) }
        const folder = { text: qsTr("Open file &location"), icon: "document-open-folder", action: () => { System.showInFolder(Apps.desktopFile(id)); root.close() } }
        const uninstall = { text: qsTr("&Uninstall"), icon: "edit-delete", enabled: System.canUninstall(Apps.desktopFile(id)), action: () => { System.uninstall(Apps.desktopFile(id)); root.close() } }
        if (pinnedTile) {
            entries.push(
                { text: qsTr("&Unpin from Start"), icon: "window-unpin", action: () => Shell.unpinFromStart(id) },
                { text: qsTr("Move to &front"), icon: "go-top", enabled: Shell.startPins.indexOf(id) > 0, action: () => Shell.moveStartPinToFront(id) },
                taskbar, desktop, folder, uninstall)
        } else {
            entries.push(
                inStart
                    ? { text: qsTr("&Unpin from Start"), icon: "window-unpin", action: () => Shell.unpinFromStart(id) }
                    : { text: qsTr("&Pin to Start"), icon: "window-pin", action: () => Shell.pinToStart(id) },
                { text: qsTr("&More"), children: [taskbar, desktop, folder] },
                uninstall)
        }
        return entries
    }

    function openAppMenu(item, x, y, id, pinnedTile) {
        const p = screenPoint(item, x, y)
        Menus.open(appMenu(id, pinnedTile), p.x, p.y, { screen: root.screen ? root.screen.name : Shell.primaryScreen })
    }

    // A shortcut to the app's launcher on the desktop. Start closes once it
    // is there; a failure is said here, and Start stays.
    function addToDesktop(id) {
        const launcher = Apps.desktopFile(id)
        const error = launcher === "" ? qsTr("Couldn't find this application's launcher.")
            : FileActions.createShortcut(Desktop.directory, launcher, "")
        if (error !== "") {
            notice.show(error)
            return
        }
        Desktop.refresh()
        close()
    }

    // --- the row delegates ---

    // One category card: up to four app icons on a card, the name below.
    component CategoryCard: Item {
        id: card
        required property var category
        property int cellIndex: -1
        width: list.width / 4
        height: list.cardRowHeight
        readonly property bool current: root.selectionShown && root.pinnedSelection < 0 && cellIndex === root.currentCell
        readonly property var apps: category && category.apps ? category.apps : []
        // Windows' app shelf: one app sits top left, two fill the top row,
        // three add the bottom left, four fill the card. From five on, three
        // stay large and the rest become a small 2x2 cluster in the fourth
        // place (so seven: two on top, one bottom left, four small bottom
        // right).
        readonly property var bigApps: apps.length > 4 ? apps.slice(0, 3) : apps.slice(0, 4)
        readonly property var smallApps: apps.length > 4 ? apps.slice(3, 7) : []

        Rectangle {
            id: box
            // The panel grew by 5%, the card keeps its 130: the gain shows
            // up as the gap between the cards.
            anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 12; rightMargin: 12 }
            height: width
            radius: Theme.radiusCard + 2
            color: cardMouse.pressed ? Theme.cardPressed : cardMouse.containsMouse || card.current ? Theme.cardHover : Theme.card
            border.width: 1
            border.color: card.current ? Theme.stroke : Theme.cardStroke

            Grid {
                anchors.centerIn: parent
                columns: 2
                // The reference spreads the icons over the whole card (a pitch
                // of ~55 at this size); each of the four places is a 30-box.
                spacing: 25
                Repeater {
                    model: 4
                    delegate: Item {
                        id: place
                        required property int index
                        width: 30
                        height: 30
                        // The fourth place holds the small cluster when there
                        // are more than four apps.
                        readonly property bool clustered: index === 3 && card.smallApps.length > 0

                        Icon {
                            anchors.centerIn: parent
                            visible: !place.clustered && place.index < card.bigApps.length
                            name: place.index < card.bigApps.length
                                ? (card.bigApps[place.index].icon || "") : ""
                            size: 30
                            smooth: true
                            mipmap: true
                        }
                        Grid {
                            anchors.centerIn: parent
                            visible: place.clustered
                            columns: 2
                            spacing: 1
                            Repeater {
                                model: place.clustered ? card.smallApps : []
                                delegate: Icon {
                                    required property var modelData
                                    name: modelData.icon
                                    size: 14
                                    smooth: true
                                    mipmap: true
                                }
                            }
                        }
                    }
                }
            }
        }
        Text {
            anchors { left: parent.left; right: parent.right; top: box.bottom; topMargin: 5 }
            text: root.categoryName(card.category && card.category.key ? card.category.key : "")
            color: Theme.text
            font.pixelSize: 11
            font.weight: Font.DemiBold
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
        }
        MouseArea {
            id: cardMouse
            anchors.fill: parent
            hoverEnabled: true
            onClicked: root.toggleCategory(card.cellIndex)
        }
    }

    // A tile of the app grid: icon and name (AppTile).
    component AppCell: AppTile {
        id: tile
        required property var app
        property int cellIndex: -1
        name: app && app.name ? app.name : ""
        iconName: app && app.icon ? app.icon : ""
        comment: ""
        current: root.selectionShown && root.pinnedSelection < 0 && cellIndex === root.currentCell
        onActivated: root.launchAt(cellIndex)
        onContextRequested: (x, y) => root.openAppMenu(tile, x, y, app ? app.id : "", false)
    }

    // A row of the app list: icon and name, one after the other.
    component AppRow: Item {
        id: row
        required property var app
        property int cellIndex: -1
        readonly property bool current: root.selectionShown && root.pinnedSelection < 0 && cellIndex === root.currentCell

        Fill {
            anchors.fill: parent
            anchors.margins: 2
            radius: Theme.radius
            color: rowMouse.pressed ? Theme.subtlePressed : rowMouse.containsMouse || row.current ? Theme.subtleHover : Theme.subtleRest
            border.width: row.current ? 1 : 0
            border.color: Theme.stroke
        }
        Icon {
            id: rowIcon
            x: 10
            anchors.verticalCenter: parent.verticalCenter
            name: row.app && row.app.icon ? row.app.icon : ""
            size: 18
            smooth: true
            mipmap: true
        }
        Text {
            anchors { left: rowIcon.right; leftMargin: 10; right: parent.right; rightMargin: 8; verticalCenter: parent.verticalCenter }
            text: row.app && row.app.name ? row.app.name : ""
            color: Theme.text
            font.pixelSize: 13
            elide: Text.ElideRight
        }
        MouseArea {
            id: rowMouse
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onClicked: mouse => mouse.button === Qt.RightButton
                ? root.openAppMenu(row, mouse.x, mouse.y, row.app ? row.app.id : "", false)
                : root.launchAt(row.cellIndex)
        }
    }

    // An entry of the power menu.
    // `icon.name` from the theme; without one, the symbol drawn inside.
    component PowerEntry: ListItem {
        id: entry
        default property alias glyph: glyphSlot.data
        width: parent ? parent.width : 0
        height: 36

        Icon {
            x: 10
            anchors.verticalCenter: parent.verticalCenter
            name: entry.icon.name
        }
        Item {
            id: glyphSlot
            x: 10
            anchors.verticalCenter: parent.verticalCenter
            width: 16
            height: 16
        }
        Text {
            x: 36
            anchors.verticalCenter: parent.verticalCenter
            text: entry.text
            color: Theme.text
            font.pixelSize: Theme.fontBody
        }
    }

    // A round, subtle button of the footer (folder, settings, power).
    component FooterButton: Button {
        id: footerButton
        width: 30
        height: 30
        padding: 0
        subtle: true
        property string glyph

        contentItem: Text {
            text: footerButton.glyph
            color: Theme.text
            font.family: "Segoe Fluent Icons"
            font.pixelSize: 15
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
        }
    }









    function open() {
        // A second Super can reopen the menu while it is still closing: it
        // turns back from where it is, as it was.
        if (!motion.closing) {
            powerButton.menuOpen = false
            Apps.query = ""
            search.text = ""
            openCategory = -1
            notice.hide()
            resetSelection()
            Menus.placeOnTargetScreen(root) // the output of the taskbar it opens from
        }
        visible = true
        Shell.startMenuOpen = true
        motion.open()
        search.forceActiveFocus()
        Effects.setBlur(root, [motion.visibleArea])
    }

    function close() {
        if (!motion.opened) {
            return
        }
        Shell.startMenuOpen = false
        motion.close()
    }

    // The number of cells the All section holds (one per app or per category).
    function cellCount() {
        return gridIsCategories ? categoryGroups.length : appItems.length
    }

    function launchAt(cell) {
        const items = gridIsCategories ? [] : appItems
        if (cell >= 0 && cell < items.length && Apps.launchId(items[cell].id)) {
            close()
        }
    }

    // ---------------------------------------------------- keyboard selection --

    function resetSelection() {
        pinnedSelection = -1
        selecting = false
        currentCell = 0
        list.positionViewAtBeginning()
    }

    function sections() {
        return pinsShown ? [shownPins.length, cellCount()] : [cellCount()]
    }

    function select(section, index) {
        if (pinsShown && section === 0) {
            pinnedSelection = index
            list.contentY = 0
        } else {
            pinnedSelection = -1
            currentCell = index
            // The row of that cell, whatever the row heights are.
            list.positionViewAtIndex(Math.floor(index / rowColumns), ListView.Contain)
        }
    }

    function move(direction) {
        const counts = sections()
        if (counts.every(n => n === 0)) {
            return
        }
        // The first key shows where the selection is, on the first tile.
        if (!selectionShown) {
            selecting = true
            select(counts.findIndex(n => n > 0), 0)
            return
        }
        const section = pinnedSelection >= 0 ? 0 : counts.length - 1
        const index = pinnedSelection >= 0 ? pinnedSelection : Math.max(0, currentCell)
        selecting = true
        const to = Tiles.next(counts, section, index, direction, root.rowColumns)
        select(to.section, to.index)
    }

    function launchSelection() {
        if (!selectionShown) {
            return
        }
        if (pinnedSelection >= 0) {
            if (Apps.launchId(shownPins[pinnedSelection].id)) {
                close()
            }
        } else if (gridIsCategories) {
            toggleCategory(currentCell)
        } else {
            launchAt(currentCell)
        }
    }

    Connections {
        target: Shell
        function onToggleStartRequested() {
            if (motion.opened) {
                root.close()
            } else {
                root.open()
            }
        }
    }

    // A click on a window or elsewhere: the menu loses focus and closes, like
    // on Windows. A right-click menu opened from here takes the keyboard: the
    // Start menu stays open, and gets it back when the menu closes. Once the
    // menu closes, the keyboard comes back here; if it went elsewhere instead
    // (a new window, a click), this panel closes too.
    Connections {
        target: Menus
        function onIsOpenChanged() {
            if (!Menus.isOpen && root.visible) {
                focusCheck.restart()
            }
        }
    }
    Timer {
        id: focusCheck
        interval: 200
        onTriggered: {
            if (!root.active && root.visible && !Menus.isOpen) {
                root.close()
            }
        }
    }

    onActiveChanged: {
        if (!active && visible && !Menus.isOpen) {
            close()
        }
    }

    ShadowRoom {
        panels: [panel]
        onOutside: root.close()
    }

    // It rises 140 units from behind the taskbar, where the window cuts it,
    // and leaves the same way.
    PanelMotion {
        id: motion
        x: root.roomLeft
        y: root.height - 12 - height
        width: 706
        height: root.panelHeight
        offset: Qt.point(0, 140)
        onClosed: root.visible = false
        onVisibleAreaChanged: Effects.setBlur(root, [visibleArea]) // the travel while it moves, the panel at rest

        Shadow {
            id: shadow
            target: panel
        }

        Rectangle {
            id: panel

            anchors.fill: parent
            radius: root.panelRadius
            color: Theme.surface
            border.width: 1
            border.color: Theme.stroke

            // --- the darker band behind the search (as in the reference) ---
            Rectangle {
                id: searchBand
                z: 0
                anchors { left: parent.left; right: parent.right; top: parent.top }
                height: 48
                color: root.bandColor
                topLeftRadius: panel.radius
                topRightRadius: panel.radius
            }

            // --- search ---
            Rectangle {
                id: searchBox
                anchors { top: parent.top; left: parent.left; right: parent.right; topMargin: 10; leftMargin: 44; rightMargin: 44 }
                height: 28
                radius: height / 2
                // The reference's search field is #202020, a touch lighter
                // than the #1c1c1c band behind it.
                color: Theme.light ? Theme.control : "#202020"
                border.width: search.activeFocus ? 1 : 0
                border.color: Theme.accent

                // The magnifier, Windows 11's own, in the accent color.
                Text {
                    x: 10
                    anchors.verticalCenter: parent.verticalCenter
                    text: "\uE721"
                    color: Theme.accent
                    font.family: "Segoe Fluent Icons"
                    font.pixelSize: 12
                }

                Text {
                    anchors { left: parent.left; leftMargin: 30; right: parent.right; rightMargin: 14; verticalCenter: parent.verticalCenter }
                    visible: search.text.length === 0
                    text: qsTr("Search apps, settings and documents")
                    color: Theme.textSecondary
                    font.pixelSize: 11
                    elide: Text.ElideRight
                }

                MenuTextField {
                    id: search
                    anchors { left: parent.left; right: parent.right; leftMargin: 30; rightMargin: 14; verticalCenter: parent.verticalCenter }
                    mapToScreen: (x, y) => root.screenPoint(search, x, y)

                    onTextChanged: {
                        Apps.query = text
                        root.resetSelection()
                    }

                    // The keyboard stays in the search; the arrows move the
                    // selection, left and right only while there is no text
                    // to move through.
                    Keys.onEscapePressed: root.openCategory >= 0 ? root.openCategory = -1 : root.close()
                    Keys.onReturnPressed: root.launchSelection()
                    Keys.onEnterPressed: root.launchSelection()
                    Keys.onDownPressed: root.move("down")
                    Keys.onUpPressed: root.move("up")
                    Keys.onTabPressed: root.move("right")
                    Keys.onBacktabPressed: root.move("left")
                    Keys.onLeftPressed: event => text.length > 0 ? event.accepted = false : root.move("left")
                    Keys.onRightPressed: event => text.length > 0 ? event.accepted = false : root.move("right")
                }
            }

            // --- the scrollable page: pinned, the All title, then the apps ---
            ListView {
                id: list
                anchors {
                    top: searchBand.bottom; bottom: footer.top
                    left: parent.left; right: parent.right
                    topMargin: 8; leftMargin: 44; rightMargin: 44; bottomMargin: 10
                }
                clip: true
                model: root.rows
                spacing: 0
                boundsBehavior: Flickable.StopAtBounds
                highlightFollowsCurrentItem: false
                // One card of the category grid is as tall as it is wide plus
                // room for its name (the unfolded list adds to its row).
                readonly property real cardRowHeight: Math.floor(width / 4) + 28

                delegate: Item {
                    id: listRow
                    required property var modelData // the items of this row
                    required property int index
                    width: list.width
                    height: root.gridIsCategories
                        ? list.cardRowHeight
                        : root.gridIsList ? single.height : tiles.height

                    // ------- Kategorie: vier Karten, die aufgeklappte darunter -------
                    Grid {
                        id: cards
                        visible: root.gridIsCategories
                        columns: 4
                        width: parent.width
                        Repeater {
                            model: listRow.modelData
                            delegate: CategoryCard {
                                required property var modelData
                                required property int index
                                category: modelData
                                cellIndex: listRow.index * 4 + index
                                width: cards.width / 4
                            }
                        }
                    }
                    // ------- Raster: acht Kacheln je Reihe -------
                    Grid {
                        id: tiles
                        visible: !root.gridIsCategories && !root.gridIsList
                        columns: root.appColumns
                        width: parent.width
                        Repeater {
                            model: listRow.modelData
                            delegate: AppCell {
                                // AppTile brings "index" itself (the Repeater
                                // fills it): declaring it again breaks it.
                                required property var modelData
                                width: tiles.width / root.appColumns
                                height: 68
                                app: modelData
                                cellIndex: listRow.index * root.appColumns + index
                            }
                        }
                    }
                    // ------- Liste: eine App je Reihe -------
                    Item {
                        id: single
                        visible: root.gridIsList
                        width: parent.width
                        height: 36
                        Repeater {
                            model: listRow.modelData
                            delegate: AppRow {
                                required property var modelData
                                required property int index
                                width: single.width
                                height: 36
                                app: modelData
                                cellIndex: listRow.index * root.appColumns + index
                            }
                        }
                    }
                }

                // Above the rows: the pinned apps and the All title.
                header: Item {
                    width: list.width
                    height: headColumn.height

                    Column {
                        id: headColumn
                        width: parent.width

                        // "Angeheftet": its heading folds the section away with
                        // the chevron (Windows 26H2); the tiles fold out below.
                        Item {
                            width: parent.width
                            height: root.showPinned
                                ? pinnedHeader.height + 10 + pinGrid.height + 12
                                : 0
                            visible: root.showPinned

                            Item {
                                id: pinnedHeader
                                x: 0
                                y: 4
                                width: parent.width
                                height: 26

                                Text {
                                    x: 0
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: qsTr("Pinned")
                                    color: Theme.text
                                    font.pixelSize: 12
                                    font.weight: Font.DemiBold
                                }
                                // "Alle anzeigen" / "Weniger anzeigen": the pinned
                                // section shows two rows, like Windows; that is
                                // what folds it away, not a chevron.
                                Item {
                                    visible: root.pinsExpandable
                                    anchors { right: parent.right; rightMargin: 14; verticalCenter: parent.verticalCenter }
                                    width: expandText.width
                                    height: 24
                                    Text {
                                        id: expandText
                                        anchors.verticalCenter: parent.verticalCenter
                                        text: root.showAllPins ? qsTr("Show less") : qsTr("Show all")
                                        color: Theme.textSecondary
                                        font.pixelSize: 11
                                        font.weight: Font.DemiBold
                                    }
                                    MouseArea {
                                        anchors.fill: parent
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: root.showAllPins = !root.showAllPins
                                    }
                                }
                            }
                            Grid {
                                id: pinGrid
                                x: 0
                                y: pinnedHeader.y + pinnedHeader.height + 4
                                columns: root.pinnedColumns

                                Repeater {
                                    id: pinnedTiles
                                    model: root.shownPins

                                    delegate: AppTile {
                                        id: pinnedTile
                                        required property var modelData
                                        width: Math.floor(list.width / root.pinnedColumns)
                                        height: 68
                                        name: modelData && modelData.name ? modelData.name : ""
                                        iconName: modelData && modelData.iconName ? modelData.iconName : ""
                                        comment: ""
                                        current: root.selectionShown && root.pinnedSelection === index
                                        onActivated: {
                                            if (modelData && Apps.launchId(modelData.id)) {
                                                root.close()
                                            }
                                        }
                                        onContextRequested: (x, y) => root.openAppMenu(pinnedTile, x, y, modelData ? modelData.id : "", true)
                                    }
                                }
                            }
                        }

                        // "Alle" and the view switch
                        Item {
                            width: parent.width
                            height: root.searching ? 0 : 42
                            visible: !root.searching

                            Text {
                                x: 0
                                anchors.verticalCenter: parent.verticalCenter
                                text: qsTr("All apps")
                                color: Theme.text
                                font.pixelSize: 12
                                font.weight: Font.DemiBold
                            }
                            // "Ansicht: Kategorie" with the chevron, like Windows.
                            Item {
                                id: viewButton
                                anchors { right: parent.right; verticalCenter: parent.verticalCenter }
                                width: viewRow.width + 14
                                height: 28

                                Fill {
                                    anchors.fill: parent
                                    radius: Theme.radius
                                    color: viewMouse.pressed ? Theme.subtlePressed : viewMouse.containsMouse ? Theme.subtleHover : Theme.subtleRest
                                }
                                Row {
                                    id: viewRow
                                    anchors.centerIn: parent
                                    spacing: 6
                                    Text {
                                        anchors.verticalCenter: parent.verticalCenter
                                        text: qsTr("View:") + " " + root.viewName()
                                        color: Theme.text
                                        font.pixelSize: 13
                                    }
                                    Chevron {
                                        anchors.verticalCenter: parent.verticalCenter
                                        down: true
                                        color: Theme.text
                                    }
                                }
                                MouseArea {
                                    id: viewMouse
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    onClicked: root.openViewMenu(viewButton)
                                }
                            }
                        }

                        // Search results.
                        Item {
                            width: parent.width
                            height: root.searching ? 32 : 0
                            visible: root.searching

                            Text {
                                x: 0
                                anchors.verticalCenter: parent.verticalCenter
                                text: qsTr("Results")
                                color: Theme.text
                                font.pixelSize: 12
                                font.weight: Font.DemiBold
                            }
                        }
                    }
                }

                Text {
                    anchors.centerIn: parent
                    visible: list.count === 0
                    text: qsTr("No apps found")
                    color: Theme.textSecondary
                    font.pixelSize: 12
                }
            }

            // A category card was clicked: its tile grows into a panel in front
            // of the menu, as in Windows — the name on top, the apps as tiles
            // in a grid, the menu still behind it.
            Shadow {
                z: 6
                // Without this the shadow is drawn even while the panel is
                // hidden — a dark bar in the middle of the menu.
                visible: root.openCategory >= 0
                target: categoryPanel
            }
            Rectangle {
                id: categoryPanel
                z: 7
                visible: root.openCategory >= 0
                width: Math.round(panel.width * 0.62)
                height: Math.min(Math.round(panel.height * 0.72),
                                 Math.max(280, 58 + catGrid.contentHeight + 20))
                x: Math.round((panel.width - width) / 2)
                y: Math.round((panel.height - height) / 2)
                radius: root.panelRadius
                color: Theme.light ? Theme.popup : "#2e2e2e"
                border.width: 1
                border.color: Theme.stroke

                Text {
                    id: catTitle
                    anchors { left: parent.left; right: parent.right; top: parent.top; topMargin: 14; leftMargin: 12; rightMargin: 12 }
                    text: root.openCategory >= 0 && root.openCategory < root.categoryGroups.length
                        ? root.categoryName(root.categoryGroups[root.openCategory].key) : ""
                    color: Theme.text
                    font.pixelSize: 18
                    font.weight: Font.DemiBold
                    horizontalAlignment: Text.AlignHCenter
                    elide: Text.ElideRight
                }
                GridView {
                    id: catGrid
                    anchors {
                        left: parent.left; right: parent.right; top: catTitle.bottom; bottom: parent.bottom
                        leftMargin: 10; rightMargin: 10; topMargin: 12; bottomMargin: 10
                    }
                    clip: true
                    model: root.openCategoryApps
                    cellWidth: Math.floor(width / 4)
                    cellHeight: 76
                    boundsBehavior: Flickable.StopAtBounds
                    delegate: AppCell {
                        required property var modelData
                        width: catGrid.cellWidth
                        height: catGrid.cellHeight
                        app: modelData
                        cellIndex: -1
                    }
                }
            }
            // A click beside the panel closes it again (and is used up).
            MouseArea {
                z: 6
                anchors.fill: parent
                visible: root.openCategory >= 0
                acceptedButtons: Qt.AllButtons
                onClicked: root.openCategory = -1
            }

            // What went wrong, said where it was asked for (Add to desktop),
            // for a few seconds.
            Rectangle {
                id: notice
                property string text
                function show(message) {
                    text = message
                    hideTimer.restart()
                }
                function hide() {
                    text = ""
                    hideTimer.stop()
                }
                visible: text !== ""
                z: 3
                anchors { left: parent.left; right: parent.right; bottom: footer.top; leftMargin: 44; rightMargin: 44; bottomMargin: 8 }
                height: noticeText.implicitHeight + 20
                radius: Theme.radius
                color: Theme.popup
                border.width: 1
                border.color: Theme.stroke
                Text {
                    id: noticeText
                    anchors { fill: parent; margins: 10 }
                    text: notice.text
                    color: Theme.text
                    font.pixelSize: 12
                    wrapMode: Text.Wrap
                    verticalAlignment: Text.AlignVCenter
                }
                Timer {
                    id: hideTimer
                    interval: 7000
                    onTriggered: notice.text = ""
                }
            }

            // --- footer: user, and Windows' own buttons ---
            Rectangle {
                id: footer
                z: 5
                anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
                height: 49
                color: root.bandColor
                bottomLeftRadius: panel.radius
                bottomRightRadius: panel.radius

                Rectangle {
                    anchors { left: parent.left; right: parent.right; top: parent.top }
                    height: 1
                    color: Theme.stroke
                }

                Row {
                    anchors { left: parent.left; leftMargin: 44; verticalCenter: parent.verticalCenter }
                    spacing: 10

                    Rectangle {
                        width: 26
                        height: 26
                        radius: 13
                        color: Theme.light ? "#e3e3e3" : "#cfcfcf"
                        Text {
                            anchors.centerIn: parent
                            text: "\uE77B" // Segoe Fluent Icons: the account
                            color: Theme.light ? "#4a4a4a" : "#1c1c1c"
                            font.family: "Segoe Fluent Icons"
                            font.pixelSize: 15
                        }
                    }
                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        text: Shell.userName
                        color: Theme.text
                        font.pixelSize: 13
                    }
                }

                // Windows' footer buttons: the file manager, Settings, power.
                Row {
                    id: footerButtons
                    anchors { right: parent.right; rightMargin: 44; verticalCenter: parent.verticalCenter }
                    spacing: 2

                    FooterButton {
                        glyph: "\uE8B7" // Folder
                        Accessible.name: qsTr("File Explorer")
                        onClicked: System.trigger("files")
                    }
                    FooterButton {
                        glyph: "\uE713" // Settings
                        Accessible.name: qsTr("Settings")
                        onClicked: System.trigger("settings")
                    }
                    // Power, where Windows has it: sleep, sign out (closes
                    // Mica, not the computer), restart, shut down.
                    FooterButton {
                        id: powerButton
                        glyph: "\uE7E8" // PowerButton
                        checked: menuOpen
                        property bool menuOpen: false
                        Accessible.name: qsTr("Power")
                        onClicked: menuOpen = !menuOpen
                    }
                }

                Rectangle {
                    id: powerMenu
                    anchors { right: footerButtons.right; bottom: footerButtons.top; bottomMargin: 8 }
                    width: 200
                    height: powerEntries.implicitHeight + 8
                    radius: Theme.radiusOverlay
                    color: Theme.popup
                    border.width: 1
                    border.color: Theme.stroke
                    opacity: powerButton.menuOpen ? 1 : 0
                    visible: opacity > 0
                    Behavior on opacity { Eased { duration: Theme.fast } }

                    Column {
                        id: powerEntries
                        x: 4
                        y: 4
                        width: parent.width - 8

                        PowerEntry {
                            icon.name: "system-suspend"
                            text: qsTr("Sleep")
                            visible: root.canSuspend
                            onClicked: { root.close(); Shell.suspend() }
                        }
                        PowerEntry {
                            text: qsTr("Sign out")
                            onClicked: Shell.logout()

                            // An open door and an arrow going out.
                            Shape {
                                anchors.fill: parent
                                preferredRendererType: Shape.CurveRenderer
                                ShapePath {
                                    strokeColor: Theme.text
                                    strokeWidth: 1.2
                                    fillColor: "transparent"
                                    capStyle: ShapePath.RoundCap
                                    joinStyle: ShapePath.RoundJoin
                                    startX: 8.5; startY: 2.5
                                    PathLine { x: 3; y: 2.5 }
                                    PathLine { x: 3; y: 13.5 }
                                    PathLine { x: 8.5; y: 13.5 }
                                }
                                ShapePath {
                                    strokeColor: Theme.text
                                    strokeWidth: 1.2
                                    fillColor: "transparent"
                                    capStyle: ShapePath.RoundCap
                                    joinStyle: ShapePath.RoundJoin
                                    startX: 6.5; startY: 8
                                    PathLine { x: 13.5; y: 8 }
                                    PathMove { x: 10.8; y: 5.3 }
                                    PathLine { x: 13.5; y: 8 }
                                    PathLine { x: 10.8; y: 10.7 }
                                }
                            }
                        }
                        PowerEntry {
                            icon.name: "system-reboot"
                            text: qsTr("Restart")
                            onClicked: Shell.reboot()
                        }
                        PowerEntry {
                            icon.name: "system-shutdown"
                            text: qsTr("Shut down")
                            onClicked: Shell.powerOff()
                        }
                    }
                }
            }

            // The power menu closes again on a click anywhere else in the
            // panel: the click is used up, as in Windows.
            MouseArea {
                anchors.fill: parent
                z: 4
                visible: powerButton.menuOpen
                acceptedButtons: Qt.AllButtons
                onClicked: powerButton.menuOpen = false
            }
        }
    }
}
