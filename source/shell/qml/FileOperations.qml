// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import Mica.Controls

// The progress of a long file operation, in a window of its own — "3 actions
// in progress", like Windows 11 — and never a notification. The shell
// aggregates every Mica Files process's jobs (Transfers, over D-Bus), so one
// window shows them all: what is being copied and where, how far it is, pause
// and close. "More details" adds the speed graph, the item being copied, the
// time left and what remains. The window opens by itself once an operation
// has been running for `delay` — a quick copy doesn't interrupt — and closes
// when the last card leaves. The sizes and colors are measured on the
// reference images of Windows 11's window (small window 448 wide, 32-high
// caption, 24 padding, a 15-high bar, an 80-high graph).
Window {
    id: root
    visible: false
    // The panel with room for its shadow around it (docs/visual-coherence.md
    // §6.9).
    readonly property real room: shadow.reach
    width: room + panel.width + room
    height: room + panel.height + room
    color: "transparent"

    readonly property int panelWidth: 448
    readonly property int captionHeight: 32
    readonly property int footerHeight: 44
    readonly property int padding: 24
    readonly property int barHeight: 15
    readonly property int graphHeight: 80
    // The graph keeps one sample every 500 ms, as far back as it has room:
    // the speed over the last minute.
    readonly property int sampleInterval: 500
    readonly property int historyLength: 120
    // On the reference: #575757 over #2c2c2c, the bar's and the graph's edge.
    readonly property color edge: Theme.light ? Qt.rgba(0, 0, 0, 0.2) : Qt.rgba(1, 1, 1, 0.2)

    // "More details" is the window's, not a card's: Windows expands every
    // operation at once. A failed action has nothing to expand (no speed, no
    // time left), so a window of failures alone doesn't offer it.
    property bool details: false
    readonly property bool anyDetails: (Transfers.jobs || []).some(job => (job.error || "") === "")
    // What was on screen when the user closed the window ("owner:id"): it
    // doesn't come back for those cards, but a transfer that starts
    // afterwards shows it again — closing it must never swallow the next
    // operation.
    property var dismissed: []

    // --- what the window says ---
    readonly property int jobCount: jobList.count
    readonly property var runningJobs: (Transfers.jobs || []).filter(job => !job.finished)
    readonly property int percent: {
        const jobs = root.runningJobs
        if (jobs.length !== 1 || jobs[0].total <= 0) return -1
        return Math.round(100 * jobs[0].done / jobs[0].total)
    }
    readonly property string windowTitle: {
        if (root.jobCount === 1 && root.percent >= 0) {
            return qsTr("%1% complete").arg(root.percent)
        }
        return qsTr("%n action(s) in progress", "", Math.max(1, root.jobCount))
    }
    // The caption button's hover: Windows darkens the minimize and maximize
    // buttons and reddens close.
    function captionHover(button, close) {
        if (!button.containsMouse) return close ? Qt.rgba(0, 0, 0, 0) : Qt.rgba(1, 1, 1, 0)
        return close ? Theme.critical : (Theme.light ? Qt.rgba(0, 0, 0, 0.06) : Qt.rgba(1, 1, 1, 0.06))
    }
    // Readable sizes and times; the same wording as the taskbar's menu, with
    // the decimal separator of the user's language ("1,0 GB").
    function number(value, decimals) {
        return value.toLocaleString(Qt.locale(), 'f', decimals)
    }
    function readableSize(bytes) {
        if (bytes >= 1073741824) return number(bytes / 1073741824, 1) + " GB"
        if (bytes >= 1048576) return number(bytes / 1048576, 1) + " MB"
        if (bytes >= 1024) return number(bytes / 1024, 1) + " KB"
        return Math.round(bytes) + " B"
    }
    function readableEta(seconds) {
        if (seconds < 0) return qsTr("Unknown")
        if (seconds < 60) return qsTr("About %n second(s)", "", Math.ceil(seconds))
        if (seconds < 3600) return qsTr("About %n minute(s)", "", Math.ceil(seconds / 60))
        return qsTr("About %n hour(s)", "", Math.ceil(seconds / 3600))
    }
    function escapeHtml(text) {
        return String(text).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
    }
    function link(text) {
        return "<font color=\"" + Theme.link + "\">" + escapeHtml(text) + "</font>"
    }
    // Windows names the two folders, not their whole path ("models", "HDD").
    function folderName(location) {
        const parts = String(location).split("/")
        const name = parts[parts.length - 1]
        return name === "" ? String(location) : name
    }

    // --- opening and closing ---
    // As soon as a transfer starts (the file operation's window is not a
    // notification: nothing is delayed, and it is gone the moment the last
    // card leaves).
    function jobKey(job) { return job.owner + ":" + job.id }
    function settle() {
        const jobs = Transfers.jobs || []
        if (jobs.length === 0) {
            // Everything is done and the cards have left: the next transfer
            // starts fresh.
            root.dismissed = []
            root.details = false
            if (root.visible) motion.close()
            return
        }
        if (root.visible) {
            return
        }
        // Open again as soon as there is a card the user hasn't closed.
        if (jobs.some(job => root.dismissed.indexOf(root.jobKey(job)) < 0)) {
            open()
        }
    }
    function open() {
        Shell.placeOnScreen(root, Shell.primaryScreen)
        visible = true
        motion.open()
        panel.forceActiveFocus()
    }
    // Not `hide()`: that is QWindow's, and a declaration of the same name
    // would leave the cards unmarked (the window could come back by itself).
    function closeWindow() {
        dismissed = (Transfers.jobs || []).map(job => jobKey(job))
        motion.close()
    }

    Connections {
        target: Transfers
        function onChanged() { root.settle() }
    }
    // The jobs already there when the shell starts (a transfer that was
    // running): they are the ones to show, at once.
    Component.onCompleted: settle()

    PanelMotion {
        id: motion
        x: root.room
        y: root.room
        width: panel.width
        height: panel.height
        // Directly, at once: appearing when a transfer starts and leaving when
        // the last card goes, with no entrance and no exit.
        instantEnter: true
        instantExit: true
        onClosed: root.visible = false

        Shadow {
            id: shadow
            target: panel
            depth: Theme.shadow.dialog
        }

        Rectangle {
            id: panel
            width: root.panelWidth
            height: root.captionHeight + jobList.height
                + (root.anyDetails ? root.footerHeight + 1 : 0)
            radius: Theme.radiusOverlay
            color: Theme.dialog
            border.width: 1
            border.color: Theme.dialogStroke
            clip: true

            Keys.onEscapePressed: root.closeWindow()

            // A click on free space takes the keyboard, so Esc (close) and
            // Enter work afterwards. The caption and a finished card close
            // the window; they are drawn above and win the click.
            MouseArea {
                anchors.fill: parent
                onClicked: panel.forceActiveFocus()
            }

            // ------------------------------------------------ the caption --
            Rectangle {
                id: caption
                anchors { left: parent.left; right: parent.right; top: parent.top }
                height: root.captionHeight
                color: Theme.dialogFooter
                topLeftRadius: panel.radius
                topRightRadius: panel.radius

                // Anywhere on the title bar closes it, like a notification:
                // the three buttons above win their own clicks.
                MouseArea {
                    anchors.fill: parent
                    onClicked: root.closeWindow()
                }

                // The round progress ring, as on Windows.
                Canvas {
                    id: ring
                    x: 8
                    anchors.verticalCenter: parent.verticalCenter
                    width: 16
                    height: 16
                    property real fraction: root.percent >= 0 ? root.percent / 100 : 0
                    onFractionChanged: requestPaint()
                    onPaint: {
                        const ctx = getContext("2d")
                        const c = width / 2
                        const r = c - 1
                        ctx.reset()
                        ctx.lineWidth = 1.5
                        ctx.lineCap = "round"
                        ctx.strokeStyle = Qt.rgba(1, 1, 1, Theme.light ? 0.25 : 0.3)
                        ctx.beginPath()
                        ctx.arc(c, c, r, 0, 2 * Math.PI)
                        ctx.stroke()
                        if (fraction > 0) {
                            ctx.strokeStyle = Theme.accentFill
                            ctx.beginPath()
                            ctx.arc(c, c, r, -Math.PI / 2, -Math.PI / 2 + 2 * Math.PI * fraction)
                            ctx.stroke()
                        }
                    }
                }
                Text {
                    anchors {
                        left: ring.right; right: buttons.left; leftMargin: 8; rightMargin: 8
                        verticalCenter: parent.verticalCenter
                    }
                    text: root.windowTitle
                    color: Theme.text
                    font.pixelSize: 15
                    elide: Text.ElideMiddle
                }

                // Minimize, maximize (Mica's panels are one size: it stays
                // out, as on Windows), close.
                Row {
                    id: buttons
                    anchors { right: parent.right; top: parent.top }
                    height: parent.height
                    Repeater {
                        model: [
                            { kind: "minimize", tip: qsTr("Minimize"), close: false },
                            { kind: "maximize", tip: qsTr("Maximize"), close: false },
                            { kind: "close", tip: qsTr("Close"), close: true }
                        ]
                        delegate: Rectangle {
                            required property var modelData
                            width: 46
                            height: parent.height
                            topRightRadius: modelData.close ? panel.radius : 0
                            color: root.captionHover(captionMouse, modelData.close)
                            opacity: modelData.kind === "maximize" ? 0.4 : 1

                            MouseArea {
                                id: captionMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                enabled: modelData.kind !== "maximize"
                                onClicked: root.closeWindow()
                            }
                            // The glyphs, at Windows' sizes: a 10-unit line, a
                            // 10-unit square, an 11-unit cross.
                            Rectangle {
                                anchors.centerIn: parent
                                visible: modelData.kind === "minimize"
                                width: 10
                                height: 1
                                color: Theme.text
                            }
                            Rectangle {
                                anchors.centerIn: parent
                                visible: modelData.kind === "maximize"
                                width: 10
                                height: 10
                                radius: 1.5
                                color: "transparent"
                                border.width: 1
                                border.color: Theme.text
                            }
                            Item {
                                anchors.centerIn: parent
                                visible: modelData.kind === "close"
                                width: 12
                                height: 12
                                Rectangle {
                                    anchors.centerIn: parent
                                    width: 12
                                    height: 1.3
                                    color: captionMouse.containsMouse ? "#ffffff" : Theme.text
                                    rotation: 45
                                }
                                Rectangle {
                                    anchors.centerIn: parent
                                    width: 12
                                    height: 1.3
                                    color: captionMouse.containsMouse ? "#ffffff" : Theme.text
                                    rotation: -45
                                }
                            }
                        }
                    }
                }
            }

            // --------------------------------------------------- the jobs --
            ListView {
                id: jobList
                objectName: "fileOperationsList"
                anchors { left: parent.left; right: parent.right; top: caption.bottom }
                height: Math.min(maxHeight, contentHeight)
                readonly property real maxHeight: Math.max(96,
                    (root.screen ? root.screen.height : 800) - Theme.taskbarHeight
                        - 2 * root.room - root.captionHeight - root.footerHeight - 24)
                clip: true
                interactive: contentHeight > height
                boundsBehavior: Flickable.StopAtBounds
                model: Transfers.jobModel
                spacing: 0

                delegate: JobCard {
                    id: card
                    width: jobList.width
                }
            }

            // ------------------------------------------------- the footer --
            Rectangle {
                id: footerDivider
                anchors { left: parent.left; right: parent.right; top: jobList.bottom }
                height: 1
                visible: root.anyDetails
                color: Theme.divider
            }
            Rectangle {
                id: footer
                anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
                height: root.footerHeight
                visible: root.anyDetails
                color: "transparent"
                bottomLeftRadius: panel.radius
                bottomRightRadius: panel.radius

                Item {
                    id: detailsToggle
                    anchors { left: parent.left; leftMargin: root.padding; verticalCenter: parent.verticalCenter }
                    width: footerLabel.width + 24
                    height: 20
                    Chevron {
                        x: 2
                        anchors.verticalCenter: parent.verticalCenter
                        down: !root.details
                        color: Theme.text
                    }
                    Text {
                        id: footerLabel
                        x: 22
                        anchors.verticalCenter: parent.verticalCenter
                        text: root.details ? qsTr("Fewer details") : qsTr("More details")
                        color: Theme.text
                        font.pixelSize: 13
                    }
                }
                MouseArea {
                    anchors.fill: parent
                    hoverEnabled: true
                    onClicked: root.details = !root.details
                }
            }
        }
    }

    // --------------------------------------------------------- one card --
    // The heading names the operation ("5 items are being copied from A to
    // B"), the big line how far it is, with pause and close; then the bar —
    // or, with "More details", the speed graph and what is left.
    component JobCard: Item {
        id: card
        required property var modelData
        required property int index

        readonly property var job: modelData
        readonly property bool finished: job.finished === true
        readonly property bool paused: job.paused === true
        readonly property bool failed: (job.error || "") !== ""
        readonly property real fraction: job.total > 0
            ? Math.max(0, Math.min(1, job.done / job.total)) : 0
        readonly property int percent: job.total > 0 ? Math.round(card.fraction * 100) : -1
        readonly property real remaining: Math.max(0, (job.total || 0) - (job.done || 0))
        // The speeds this card has seen, one every `sampleInterval`, oldest
        // first. A delegate survives its job's updates, so the history builds
        // up here — from the transfer's very beginning, whether the graph is
        // on screen or not.
        property var series: []

        height: body.height
        // A hairline between two cards, as on Windows.
        Rectangle {
            anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
            height: 1
            visible: card.index < jobList.count - 1
            color: Theme.divider
        }

        function sample() {
            const next = card.series.slice()
            next.push(card.job.speed || 0)
            while (next.length > root.historyLength) next.shift()
            card.series = next
            plot.requestPaint()
        }

        // A finished action goes on a click anywhere on its card, as a
        // notification would — the whole card is the target, not only the
        // small cross. While it runs, a click just takes the keyboard.
        MouseArea {
            anchors.fill: parent
            onClicked: card.finished
                ? Transfers.dismiss(card.job.owner, card.job.id)
                : panel.forceActiveFocus()
        }

        Column {
            id: body
            x: root.padding
            width: parent.width - 2 * root.padding
            topPadding: 13
            bottomPadding: root.details ? 12 : 12
            spacing: 0

            // The operation's name, with where the items come from and go.
            Text {
                id: heading
                width: parent.width
                height: 17
                textFormat: Text.StyledText
                color: card.failed ? Theme.critical : Theme.text
                font.pixelSize: 15
                elide: Text.ElideRight
                text: card.headline()
            }

            // "94% complete", with pause and close, on the line below it.
            Item {
                id: percentRow
                width: parent.width
                height: 28
                Text {
                    id: percentText
                    anchors { left: parent.left; right: cardButtons.left; rightMargin: 12; top: parent.top }
                    text: card.stateText()
                    color: card.failed ? Theme.critical : Theme.text
                    font.pixelSize: 19
                    font.weight: Font.Medium
                    elide: Text.ElideRight
                }
                Row {
                    id: cardButtons
                    anchors { right: parent.right; verticalCenter: percentText.verticalCenter }
                    spacing: 4
                    // Pause, or pick up again.
                    Rectangle {
                        width: 30
                        height: 30
                        radius: Theme.radius
                        visible: !card.finished
                        color: pauseMouse.containsMouse ? Theme.subtleHover : Theme.subtleRest
                        // Two bars, or a triangle: a small canvas keeps both
                        // the same weight as Windows' glyphs.
                        Canvas {
                            anchors.centerIn: parent
                            width: 12
                            height: 12
                            property bool paused: card.paused
                            onPausedChanged: requestPaint()
                            onPaint: {
                                const ctx = getContext("2d")
                                ctx.reset()
                                ctx.fillStyle = Theme.text
                                if (paused) {
                                    ctx.beginPath()
                                    ctx.moveTo(2, 1)
                                    ctx.lineTo(10, 6)
                                    ctx.lineTo(2, 11)
                                    ctx.closePath()
                                    ctx.fill()
                                } else {
                                    ctx.fillRect(2, 1, 3, 10)
                                    ctx.fillRect(7, 1, 3, 10)
                                }
                            }
                        }
                        MouseArea {
                            id: pauseMouse
                            anchors.fill: parent
                            hoverEnabled: true
                            onClicked: card.paused
                                ? Transfers.resume(card.job.owner, card.job.id)
                                : Transfers.pause(card.job.owner, card.job.id)
                        }
                    }
                    // Close (gave up) or dismiss (kept).
                    Rectangle {
                        width: 30
                        height: 30
                        radius: Theme.radius
                        color: closeMouse.containsMouse ? Theme.subtleHover : Theme.subtleRest
                        Canvas {
                            anchors.centerIn: parent
                            width: 14
                            height: 14
                            onPaint: {
                                const ctx = getContext("2d")
                                ctx.reset()
                                ctx.strokeStyle = Theme.text
                                ctx.lineWidth = 1.5
                                ctx.lineCap = "round"
                                ctx.beginPath()
                                ctx.moveTo(2.5, 2.5); ctx.lineTo(11.5, 11.5)
                                ctx.moveTo(11.5, 2.5); ctx.lineTo(2.5, 11.5)
                                ctx.stroke()
                            }
                        }
                        MouseArea {
                            id: closeMouse
                            anchors.fill: parent
                            hoverEnabled: true
                            onClicked: card.finished
                                ? Transfers.dismiss(card.job.owner, card.job.id)
                                : Transfers.cancel(card.job.owner, card.job.id)
                        }
                    }
                }
            }

            Item { width: 1; height: 4 }

            // Collapsed: the plain bar. Expanded: the speed graph.
            Rectangle {
                id: bar
                width: parent.width
                height: root.barHeight
                // A failed action has nothing to measure: the error says it.
                visible: !root.details && !card.failed
                radius: 3
                color: Theme.control
                border.width: 1
                border.color: root.edge
                clip: true
                Rectangle {
                    width: Math.max(0, parent.width * card.fraction)
                    height: parent.height
                    radius: 3
                    color: card.failed ? Theme.critical : Theme.accentFill
                    Behavior on width { NumberAnimation { duration: Theme.normal } }
                }
            }
            Item {
                width: parent.width
                height: visible ? root.graphHeight + 13 + 3 * 14 : 0
                visible: root.details && !card.failed

                Rectangle {
                    id: graph
                    width: parent.width
                    height: root.graphHeight
                    color: "transparent"
                    border.width: 1
                    border.color: root.edge
                    // The mesh, every 16 units.
                    Repeater {
                        model: Math.max(1, Math.floor(graph.height / 16) - 1)
                        delegate: Rectangle {
                            required property int index
                            x: 0
                            y: (index + 1) * 16
                            width: graph.width
                            height: 1
                            color: Theme.stroke
                        }
                    }
                    Repeater {
                        model: Math.max(1, Math.floor(graph.width / 16) - 1)
                        delegate: Rectangle {
                            required property int index
                            x: (index + 1) * 16
                            y: 0
                            width: 1
                            height: graph.height
                            color: Theme.stroke
                        }
                    }
                    // The transfer's speed as an area across the whole box:
                    // the samples the card has kept, oldest at the left edge
                    // and newest at the right, with a white line along their
                    // top. It never "starts" somewhere inside the box — the
                    // first sample already touches the left edge.
                    Canvas {
                        id: plot
                        anchors.fill: parent
                        onPaint: {
                            const ctx = getContext("2d")
                            const w = width
                            const h = height
                            ctx.reset()
                            const series = card.series
                            if (series.length === 0) {
                                return
                            }
                            let peak = 0
                            for (const value of series) peak = Math.max(peak, value)
                            if (peak <= 0) peak = 1
                            // One sample: a flat line across the box, the
                            // speed known so far.
                            const last = Math.max(1, series.length - 1)
                            const x = i => series.length === 1 ? w : i * w / last
                            const y = i => h - Math.max(1, Math.min(h - 1, (series[i] / peak) * (h - 2)))
                            ctx.beginPath()
                            ctx.moveTo(0, h)
                            for (let i = 0; i < series.length; ++i) {
                                ctx.lineTo(x(i), y(i))
                            }
                            ctx.lineTo(w, h)
                            ctx.closePath()
                            ctx.fillStyle = Theme.accentFill
                            ctx.fill()
                            ctx.beginPath()
                            for (let i = 0; i < series.length; ++i) {
                                i === 0 ? ctx.moveTo(x(i), y(i)) : ctx.lineTo(x(i), y(i))
                            }
                            ctx.strokeStyle = "#ffffff"
                            ctx.lineWidth = 1
                            ctx.stroke()
                        }
                    }
                    Text {
                        anchors { right: parent.right; bottom: parent.bottom; margins: 8 }
                        text: qsTr("Speed: %1").arg((card.job.speed || 0) > 0
                            ? root.readableSize(card.job.speed) + "/s" : qsTr("Calculating…"))
                        color: Theme.textSecondary
                        font.pixelSize: 13
                    }
                }

                // Sampled from the moment the card appears — whether the
                // graph is on screen or not — so "More details" can be opened
                // at any time and still shows the speed from the beginning.
                Timer {
                    interval: root.sampleInterval
                    repeat: true
                    running: !card.finished
                    onTriggered: card.sample()
                }

                Column {
                    anchors { left: parent.left; right: parent.right; top: graph.bottom; topMargin: 13 }
                    spacing: 0
                    Repeater {
                        model: [
                            { label: qsTr("Name:"), value: card.job.current || "" },
                            { label: qsTr("Time left:"), value: root.readableEta(card.job.eta) },
                            { label: qsTr("Remaining:"), value: card.remaining > 0 ? root.readableSize(card.remaining) : "" }
                        ]
                        delegate: Item {
                            required property var modelData
                            width: parent.width
                            height: 14
                            Text {
                                id: detailLabel
                                anchors { left: parent.left; verticalCenter: parent.verticalCenter }
                                text: modelData.label
                                color: Theme.text
                                font.pixelSize: 14
                                font.weight: Font.DemiBold
                            }
                            Text {
                                anchors {
                                    left: detailLabel.right; right: parent.right
                                    leftMargin: 6; verticalCenter: parent.verticalCenter
                                }
                                text: modelData.value
                                color: Theme.text
                                font.pixelSize: 14
                                elide: Text.ElideMiddle
                            }
                        }
                    }
                }
            }
        }

        // "5 items are being copied from A to B", the folders as links, as on
        // Windows. An Explorer that sends no detail (an older build) names the
        // operation itself.
        function headline() {
            const job = card.job
            const count = job.count || 0
            if (!job.source || !job.destination || count < 1) {
                return escapeHtml(job.title || qsTr("File operation"))
            }
            const items = count === 1 ? qsTr("1 item") : qsTr("%1 items").arg(count)
            const singular = count === 1
            const pattern = singular
                ? (job.move ? qsTr("1 item is being moved from %1 to %2")
                            : qsTr("1 item is being copied from %1 to %2"))
                : (job.move ? qsTr("%1 items are being moved from %2 to %3")
                            : qsTr("%1 items are being copied from %2 to %3"))
            return singular
                ? pattern.arg(link(root.folderName(job.source))).arg(link(root.folderName(job.destination)))
                : pattern.arg(escapeHtml(items)).arg(link(root.folderName(job.source)))
                    .arg(link(root.folderName(job.destination)))
        }
        // What the big line says: how far, or what happened.
        function stateText() {
            if (card.failed) {
                return card.job.error
            }
            if (card.finished) {
                return qsTr("Completed")
            }
            if (card.percent < 0) {
                return qsTr("Preparing…")
            }
            const done = qsTr("%1% complete").arg(card.percent)
            return card.paused ? done + " \u00b7 " + qsTr("Paused") : done
        }
    }
}
