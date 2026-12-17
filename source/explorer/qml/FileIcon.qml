// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// A file's icon: the thumbnail if there is one (images, videos, PDFs),
// otherwise the type's icon. They load without stalling the view. Shortcuts
// get the arrow at the bottom left, like in Windows.
Item {
    id: icon
    property string path
    property string iconName
    property bool thumbnail: false
    property var modified
    property int size: 16
    property bool cut: false
    property bool link: false

    width: size
    height: size
    opacity: cut ? 0.5 : 1

    Image {
        id: themed
        anchors.fill: parent
        visible: !thumb.visible
        source: "image://fileicon/" + encodeURIComponent(icon.iconName)
        sourceSize: Qt.size(icon.size, icon.size)
        asynchronous: icon.size > 32
        smooth: true
    }
    Image {
        id: thumb
        anchors.fill: parent
        visible: status === Image.Ready
        // At every size, the small ones too: Windows shows a picture's, a
        // video's and a PDF's own look in the list and the small icons, not a
        // document's. Whoever can make it, makes it once (and saves it to the
        // freedesktop cache); the type's icon stays underneath otherwise.
        source: icon.thumbnail
            ? "image://filethumb/" + encodeURIComponent(icon.path) + "/" + (icon.modified ? icon.modified.getTime() : 0) : ""
        sourceSize: Qt.size(icon.size, icon.size)
        fillMode: Image.PreserveAspectFit
        asynchronous: true
        cache: false
    }
    // The shortcut arrow.
    Image {
        visible: icon.link
        anchors { left: parent.left; bottom: parent.bottom }
        width: Math.max(10, Math.round(icon.size * 0.4))
        height: width
        source: Theme.icons + "emblem-symbolic-link"
        sourceSize: Qt.size(width, height)
    }
}
