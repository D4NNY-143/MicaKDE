// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_SNAPSHOT_H
#define MICA_SNAPSHOT_H

// A window's look "frozen": copies of its buffers, still valid when the app
// changes them or quits. The close, minimize and maximize animations move and
// scale the snapshot, not the real window (which is made of nested surfaces
// and can't be scaled).

#include <stdbool.h>
#include <wayland-server-core.h>
#include <wlr/util/box.h>

struct mica_node;
struct mica_server;
struct mica_tree;
struct mica_view;

struct mica_snapshot;


// ------------------------------------------------------------ animations --

enum mica_snapshot_kind {
    MICA_SNAPSHOT_CLOSE, // shrinks and fades
    MICA_SNAPSHOT_MINIMIZE, // flies to its taskbar button
    MICA_SNAPSHOT_RESTORE, // the same flight, reversed
    MICA_SNAPSHOT_MORPH, // morphs into the new frame (mica_snapshot_morph)
};

// Running animations live in mica_server.snapshot_animations.
void mica_snapshots_init(struct mica_server *server);
void mica_snapshots_finish(struct mica_server *server); // ends them all, at shutdown

// Starts an animation of the window (cancelling the previous one). false if it
// doesn't start (window without a size).
bool mica_snapshot_animate(struct mica_server *server, struct mica_view *view, enum mica_snapshot_kind kind);
// Maximize and restore: the current content morphs into `to` (global frame)
// and fades while the real window appears there. Its corners go from the
// window's to `to_radius`, the ones it will have there.
bool mica_snapshot_morph(struct mica_server *server, struct mica_view *view, struct wlr_box to, double to_radius);
void mica_snapshot_cancel(struct mica_server *server, struct mica_view *view);
// The animations at `now_ms` (the frame's time), destroyed at `wall_ms`; true
// while some remain.
bool mica_snapshots_tick(struct mica_server *server, double now_ms, double wall_ms);

#endif
