// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtTest
import Mica.Controls
import "../qml"

// The window of the running actions (FileOperations.qml): it comes at once, it
// goes when the last card goes, and — the point of these tests — it can always
// be dismissed: a click on a finished card, on the title bar, or on a cross.
// A window that can't be clicked away is a stuck window.
Item {
    id: root
    width: 900
    height: 700

    FileOperations { id: window }

    TestCase {
        name: "FileOperations"
        when: windowShown

        function init() {
            Transfers.clear()
            window.closeWindow()
            wait(120) // the mouse events of the test before have all arrived
        }
        function job(id, finished, error) {
            return { owner: finished ? "" : ":1.20", id: id, title: "Copying videos",
                     done: finished ? 100 : 20, total: 100, current: "clip.mkv",
                     finished: finished, error: error || "", source: "/home/user/models",
                     destination: "/mnt/hdd/models", count: 5, move: false,
                     paused: false, speed: finished ? 0 : 1048576, eta: finished ? -1 : 30 }
        }
        // Clicking through the list, not the delegate: the list lays out
        // again when the footer comes and goes, while its own geometry stays
        // still. The first card starts at its top left.
        function clickCard(x, y) {
            const list = findChild(window, "fileOperationsList")
            verify(list !== null, "the window has a list of cards")
            tryVerify(() => list.count > 0 && list.contentHeight > 0, 5000)
            mouseClick(list, x, y)
            wait(120)
        }
        readonly property int pauseX: 448 - 24 - 45
        readonly property int cancelX: 448 - 24 - 15

        // The complaint this covers: a failed action stayed on screen.
        function test_a_failure_goes_on_a_click_on_its_card() {
            Transfers.add(job(7, true, "The destination folder does not exist."))
            tryVerify(() => window.visible, 5000)
            compare(findChild(window, "fileOperationsList").count, 1)
            // Nothing to expand in a failure: the bar is not offered.
            verify(!window.anyDetails, "a failed action has no details")
            clickCard(140, 40) // on the card, away from its cross
            tryVerify(() => !window.visible, 5000)
            compare(Transfers.commands.length, 1)
            verify(Transfers.commands[0].startsWith("dismiss"), Transfers.commands[0])
        }

        function test_the_title_bar_closes_it() {
            Transfers.add(job(8, true, "Out of space"))
            tryVerify(() => window.visible, 5000)
            mouseClick(window, window.room + 120, window.room + 16)
            wait(120)
            tryVerify(() => !window.visible, 5000)
            compare(Transfers.commands.length, 0)
        }

        function test_a_running_job_pauses_and_expands() {
            Transfers.add(job(9, false, ""))
            tryVerify(() => window.visible, 5000)
            verify(window.anyDetails, "a running transfer has details")
            clickCard(pauseX, 46)
            tryVerify(() => Transfers.commands.length === 1, 5000)
            verify(Transfers.commands[0].startsWith("pause"), Transfers.commands[0])
            // The cross next to it gives up.
            clickCard(cancelX, 46)
            tryVerify(() => Transfers.commands.length === 2, 5000)
            verify(Transfers.commands[1].startsWith("cancel"), Transfers.commands[1])
            // "More details" below the card shows the graph.
            window.details = true
            tryVerify(() => window.details && window.anyDetails, 5000)
        }

        // The card goes with the last job, by itself.
        function test_the_last_card_closes_the_window() {
            Transfers.add(job(10, false, ""))
            tryVerify(() => window.visible, 5000)
            Transfers.clear()
            tryVerify(() => !window.visible, 5000)
        }

        // Closed by the user: it does not come back for the cards it showed —
        // but the next transfer must never be swallowed by that.
        function test_a_new_transfer_still_opens_it() {
            Transfers.add(job(11, false, ""))
            tryVerify(() => window.visible, 5000)
            window.closeWindow()
            tryVerify(() => !window.visible, 5000)
            wait(300)
            verify(!window.visible, "nothing new: it stays closed")
            Transfers.add(job(12, false, ""))
            tryVerify(() => window.visible, 5000)
        }
    }
}
