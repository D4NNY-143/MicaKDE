// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_FOCUS_H
#define MICA_FOCUS_H

// The keyboard: which window or shell piece gets it. Like Windows, the focused
// window rises to the top (of the scene and of the Alt+Tab list), lights up
// for the app and for the taskbar, and gives the keyboard away only to a panel
// that asks for it (Start menu, quick settings). System dialogs waiting for an
// answer stay above normal windows.
//
// The state is in mica_server: focused_layer and previous_layer.

#include <stdbool.h>

struct mica_layer_surface;
struct mica_output;
struct mica_server;
struct mica_view;

// The display the user is working on: the focused window's, else the focused
// panel's, else the one under the pointer.
struct mica_output *mica_active_output(struct mica_server *server);

void mica_focus_view(struct mica_server *server, struct mica_view *view);
// Reconcile each monitor's foreground fullscreen with windows and shell panels.
void mica_fullscreen_restack(struct mica_server *server);
// Reveal the taskbar immediately after a valid Super tap, before Start maps.
void mica_fullscreen_preview_start(struct mica_server *server);
// A window that appears or whose activation request was approved:
// if a system dialog is waiting, it stays below it and doesn't take its
// keyboard.
void mica_focus_new_view(struct mica_server *server, struct mica_view *view);
void mica_focus_layer(struct mica_server *server, struct mica_layer_surface *layer);
// The keyboard goes back to whoever should have it: the modal system dialog,
// the previous panel, or the most recent window on the current desktop (after
// unlocking, a close...).
void mica_focus_refocus(struct mica_server *server);
// The modal system dialog (polkit, docs/polkit-agent.md §7): a mapped
// "overlay" surface with exclusive keyboard interactivity, the most recent
// one. While it is there, keyboard and shortcuts are its own. NULL: none.
struct mica_layer_surface *mica_focus_modal_layer(struct mica_server *server);

// The window is gone (already out of the list): whoever remembered it (drag,
// Alt+Tab, clicks, snap layouts) forgets it; if it had the keyboard, the
// keyboard moves on.
void mica_focus_forget_view(struct mica_server *server, struct mica_view *view, bool was_focused);
void mica_focus_layer_unmapped(struct mica_server *server, struct mica_layer_surface *layer);
void mica_focus_forget_layer(struct mica_server *server, struct mica_layer_surface *layer);

#endif
