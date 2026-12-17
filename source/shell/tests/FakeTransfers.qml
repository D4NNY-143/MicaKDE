// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

// The transfer monitor, as far as the file-operation window uses it: the jobs
// it shows — a ListModel, one row per job, like the real one — and the
// commands it can send. shell_test.cpp registers it as `Transfers`.
QtObject {
    id: fake

    property ListModel jobModel: ListModel {}
    // The same jobs as the window reads them (the real monitor offers both).
    property var jobs: []
    readonly property int activeCount: jobs.filter(job => !job.finished).length
    // What the window asked for: "pause :1.2 3", "dismiss  7", …
    property var commands: []

    // The real monitor's NOTIFY: every property of a job changes with it.
    signal changed()

    function add(job) {
        jobModel.append({ modelData: job })
        jobs = jobs.concat([job])
        changed()
    }
    function clear() {
        jobModel.clear()
        jobs = []
        commands = []
        changed()
    }
    function pause(owner, id) { record("pause", owner, id) }
    function resume(owner, id) { record("resume", owner, id) }
    function cancel(owner, id) { record("cancel", owner, id) }
    // Dismissing takes the row away here too, as the real monitor does once
    // the Explorer answers with Removed.
    function dismiss(owner, id) {
        record("dismiss", owner, id)
        for (let row = 0; row < jobModel.count; ++row) {
            const job = jobModel.get(row).modelData
            if (job.owner === owner && job.id === id) {
                jobModel.remove(row)
                break
            }
        }
        jobs = jobs.filter(job => !(job.owner === owner && job.id === id))
        changed()
    }
    function record(command, owner, id) {
        commands = commands.concat([command + " '" + owner + "' " + id])
    }
}
