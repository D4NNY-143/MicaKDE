// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// The hidden icons of the notification area, like Windows 11's chevron flyout:
// a small panel above the taskbar, opened by the tray's chevron
// (Menus.trayOverflow), holding the icons the taskbar no longer shows inline.
// A click activates the app, the right button asks for its menu, the middle
// one for the same as the icon on a taskbar. The mouse leaves the flyout and
// the chevron and it closes after a moment.
Window {
    id: root
    visible: false
    // The panel with room for its shadow around it, cut where the window
    // meets the taskbar (docs/visual-coherence.md §6.9): it rests 8 units
    // above it.
    readonly property real room: shadow.reach
    width: room + panel.width + room
    height: room + panel.height + 8
    color: "transparent"

    readonly property int cellSize: 36

    Connections {
        target: Menus
        function onTrayOverflowChanged() {
            if (Menus.trayOverflow) {
                root.show(Menus.trayOverflow)
            } else {
                root.hide()
            }
        }
        function onTrayOverflowHoveredChanged() { root.checkHover() }
        function onTrayOverflowButtonHoveredChanged() { root.checkHover() }
    }

    // The mouse leaves the flyout and the chevron: it closes after a moment
    // (moving from one to the other doesn't close it).
    Timer {
        id: hideTimer
        interval: 300
        onTriggered: if (!Menus.trayOverflowHovered && !Menus.trayOverflowButtonHovered) Menus.trayOverflow = null
    }
    function checkHover() {
        if (!Menus.trayOverflowHovered && !Menus.trayOverflowButtonHovered) {
            hideTimer.restart()
        } else {
            hideTimer.stop()
        }
    }

    function show(info) {
        // On the taskbar's output, centered on the chevron.
        const screen = Qt.application.screens.find(s => s.name === info.screen)
        if (screen && screen !== root.screen) {
            visible = false
            Shell.placeOnScreen(root, screen.name)
        }
        const screenWidth = screen ? screen.width : Screen.width
        Shell.placeAtLeft(root, Math.round(Math.max(0, Math.min(screenWidth - width, info.center - width / 2))))
        visible = true
        motion.open()
        Effects.setBlur(root, [motion.visibleArea])
    }
    function hide() {
        hideTimer.stop()
        Menus.trayOverflowHovered = false
        motion.close()
    }

    // The panel's left edge on the output: the icons' menus need it to turn a
    // position inside the flyout into one on screen.
    function screenX(item) {
        const info = Menus.trayOverflow
        if (!info) {
            return 0
        }
        const screen = Qt.application.screens.find(s => s.name === info.screen)
        const screenWidth = screen ? screen.width : Screen.width
        const left = Math.round(Math.max(0, Math.min(screenWidth - width, info.center - width / 2))) + root.room
        return Math.round(left + item.mapToItem(null, item.width / 2, 0).x)
    }

    PanelMotion {
        id: motion
        x: root.room
        y: root.room
        width: row.width + 16
        height: root.cellSize + 12
        instantExit: true
        onClosed: root.visible = false

        Shadow {
            id: shadow
            target: panel
            radius: Theme.radius
        }

        Rectangle {
            id: panel
            anchors.fill: parent
            radius: Theme.radius
            color: Theme.popup
            border.width: 1
            border.color: Theme.stroke

            // The mouse on the panel: the flyout stays open.
            HoverHandler {
                onHoveredChanged: {
                    Menus.trayOverflowHovered = hovered
                    root.checkHover()
                }
            }

            Row {
                id: row
                anchors.centerIn: parent
                spacing: 2

                Repeater {
                    model: Tray

                    delegate: Item {
                        id: cell
                        required property int index
                        required property string icon
                        required property string title
                        required property bool attention
                        visible: icon !== ""
                        width: visible ? root.cellSize - 4 : 0
                        height: root.cellSize - 4

                        Fill {
                            anchors.fill: parent
                            radius: Theme.radius
                            color: cellMouse.pressed ? Theme.subtlePressed : cellMouse.containsMouse ? Theme.subtleHover : Theme.subtleRest
                        }
                        Image {
                            anchors.centerIn: parent
                            width: 20
                            height: 20
                            source: cell.icon
                            sourceSize: Qt.size(width, height)
                            smooth: true
                            mipmap: true
                        }
                        // Asks for attention (unread messages): a dot.
                        Rectangle {
                            visible: cell.attention
                            width: 6
                            height: 6
                            radius: 3
                            color: Theme.accent
                            anchors { right: parent.right; top: parent.top; rightMargin: 5; topMargin: 5 }
                        }

                        MouseArea {
                            id: cellMouse
                            anchors.fill: parent
                            hoverEnabled: true
                            acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
                            onClicked: mouse => {
                                const center = root.screenX(cell)
                                Menus.trayOverflow = null
                                if (mouse.button === Qt.RightButton) {
                                    Tray.requestMenu(cell.index, center)
                                } else if (mouse.button === Qt.MiddleButton) {
                                    Tray.secondaryActivate(cell.index)
                                } else {
                                    Tray.activate(cell.index, center)
                                }
                            }
                            onWheel: wheel => Tray.scroll(cell.index, wheel.angleDelta.y)
                        }
                    }
                }
            }
        }
    }
}
