// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_POPUP_H
#define MICA_POPUP_H

// Context menus, drop-downs, tooltips (xdg-popup) of windows and shell pieces.
// They position themselves relative to their parent; Mica keeps them on their
// owner's output. They live as long as their wlr_xdg_popup.

struct mica_owner;
struct mica_tree;
struct wlr_xdg_popup;

// `parent`: the parent's tree (the window, the panel or another popup);
// `owner`: who owns the root surface.
void mica_popup_create(struct wlr_xdg_popup *popup, struct mica_tree *parent, struct mica_owner *owner);

#endif
