// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_SCENE_SCENE_H
#define MICA_SCENE_SCENE_H

// Mica's scene (docs/renderer.md §5): what is on screen, bottom to top. It
// takes the place of wlr_scene.
//
// - App surfaces are read live (§5.2): a surface node points only at the
//   root surface; subsurfaces, buffers and synchronized state are read from
//   wlroots when drawing.
// - Our own nodes (trees, rectangles, snapshots) hold only what is ours:
//   position, visibility, opacity.
// - Damage isn't computed on every change: on every frame the output
//   compares what it draws with the previous frame (scene/frame.c). Here
//   every change just asks all outputs for a new frame.
//
// Logical coordinates (double): one unit = one pixel at 100% scale (§3.1).
//
// Who owns what: each node is created and destroyed by its owner (a window,
// a panel, an animation), with mica_*_create and mica_node_destroy.
// Destroying a tree doesn't destroy its children: they are left orphaned
// (out of the scene, not drawn) until their owner destroys them too.

#include <stdbool.h>
#include <stdint.h>
#include <wayland-server-core.h>
#include <wayland-server-protocol.h>
#include <wlr/render/wlr_renderer.h>
#include <wlr/util/box.h>

struct mica_scene;
struct mica_tree;
struct wlr_buffer;
struct wlr_compositor;
struct wlr_linux_dmabuf_v1;
struct wlr_surface;
struct wlr_tearing_control_manager_v1;
struct wlr_texture;
struct wlr_xdg_popup;

enum mica_node_type {
    MICA_NODE_TREE,
    MICA_NODE_SURFACE,
    MICA_NODE_RECT,
    MICA_NODE_BUFFER,
};

struct mica_node {
    enum mica_node_type type;
    struct mica_scene *scene;
    struct mica_tree *parent; // NULL: orphan (or the root)
    struct wl_list link; // among the parent's children, bottom to top
    double x, y; // relative to the parent
    bool enabled;
    float opacity; // multiplied by the ancestors'

    // Who owns it (to know what is under the cursor).
    void *data;
    // Rectangles and images usually let clicks through (previews, snapshots);
    // those of the title bar don't.
    bool hittable;
    // Visible but takes no input, with its children (such as the dragged icon,
    // which sits under the cursor and must not cover the drop target).
    bool ignores_input;
    // The children don't inherit an ancestor's shape clip (popups: a menu can
    // go outside the window).
    bool unclipped;
};

// A tree's shape (docs/renderer.md §8): the children clipped to a rounded
// rectangle, with a shadow below. Logical coordinates, relative to the tree.
struct mica_shape {
    bool enabled;
    double x, y, width, height;
    double radius;
    bool shadow;
    bool active; // the active window has a stronger shadow
};

struct mica_tree {
    struct mica_node node;
    struct wl_list children; // mica_node.link, bottom to top
    struct mica_shape shape;
};

// How an acrylic blur looks (docs/configuration.md, "Theme files"): a theme
// can make the glass more vivid (saturation, Mica's 1.25; 1 to 3), blurrier or
// clearer (strength, a factor of the radius; the radius stays within 0.5 and
// 6) and lighten or drop the gray wash (tint, the acrylic tint's opacity,
// Mica's 0.55; 0 to 1). A negative value keeps Mica's own. glass: a styled
// panel, glass wherever it is at least 4% opaque (a nearly clear taskbar),
// not from half as Mica's other surfaces.
struct mica_blur_look {
    float saturation;
    float strength;
    float tint;
    bool glass;
};

#define MICA_BLUR_LOOK_DEFAULT ((struct mica_blur_look) { -1.0f, -1.0f, -1.0f, false })

// An app surface with its subsurfaces, read live.
struct mica_surface_node {
    struct mica_node node;
    struct wlr_surface *surface;
};

// A solid rectangle (premultiplied sRGB color, as in wlroots).
struct mica_rect_node {
    struct mica_node node;
    double width, height;
    struct wlr_render_color color;
};

// A "frozen" buffer (part of a snapshot, title bar text): it stays valid even
// if the app changes it or quits, because it's locked as long as the node
// exists. The texture must live as long as the buffer.
struct mica_buffer_node {
    struct mica_node node;
    struct wlr_buffer *buffer;
    struct wlr_texture *texture;
    struct wlr_fbox src;
    enum wl_output_transform transform;
    double width, height;
    // Only this part of it is drawn and takes clicks (mica_buffer_node_set_crop).
    bool cropped;
    struct wlr_fbox crop;
};

// The scene: the root, the outputs drawing it and the choices that apply to
// all of them. Only one, the server's.
struct mica_scene {
    struct mica_tree *root;
    struct wl_list frames; // mica_output_frame.link: the active outputs
    // For per-surface dmabuf feedback (§5.3); may be missing.
    struct wlr_linux_dmabuf_v1 *linux_dmabuf;
    // For the explicit sync release points.
    struct wl_event_loop *event_loop;
    // Called once the dispatch in progress is over, after a change: what is
    // under the cursor may be something else (a window opened, closed, went
    // fullscreen, a menu appeared). Once for all the changes of a dispatch.
    void (*rearranged)(void *data);
    void *rearranged_data;
    struct wl_event_source *rearranged_idle;
    // Called when a surface that no output paces (hidden: covered, minimized,
    // on another desktop) waits for a frame callback: it committed with one,
    // or lost its last pacing output with one pending (scene/surface.c).
    // Hidden surfaces get no callbacks; the owner may pace some anyway.
    void (*unpaced)(struct wlr_surface *surface, void *data);
    void *unpaced_data;
    // The acrylic tint of blurs (premultiplied sRGB): Windows 11's dark theme
    // one, or the light one when the shell is light.
    struct wlr_render_color acrylic_tint;
    // The look of acrylic blurs (the shell's "blur-look", from a theme's
    // blur-* keys): the theme's for all of them, then each shell panel's own
    // by layer namespace, from its style. mica_scene_blur_look() resolves it.
    struct mica_blur_look blur_look;
    struct mica_panel_blur_look {
        char scope[48];
        struct mica_blur_look look;
    } panel_looks[8];
    int panel_look_count;
    // The color filters of all outputs: a 3x3 matrix by rows in linear space,
    // if color_filtered. Applied while drawing.
    bool color_filtered;
    float color_filter[9];
    // Night light: how much red, green and blue is left (linear light). On
    // real outputs it goes into the monitor's gamma (outside drawing: no tint
    // in screenshots, direct scanout kept); where that isn't possible, into
    // drawing like the filters. The version changes with the values.
    bool night_active;
    bool night_force_shader; // no gamma LUT: the NVIDIA workaround, or a fade in progress (a11y.c)
    float night_gains[3];
    uint32_t night_version;
    // wp-tearing-control: fullscreen apps that ask to show every frame at
    // once, even mid-screen (games). Granted if allow_tearing (mica.conf
    // "tearing").
    struct wlr_tearing_control_manager_v1 *tearing_control;
    bool allow_tearing;
    // mica.conf "direct-scanout=no": always composite (MICA_SCANOUT=0 wins).
    bool allow_scanout;

    struct wl_listener new_surface;
};

struct mica_scene *mica_scene_create(void);
// The outputs (their frames) and the owners' nodes go first.
void mica_scene_destroy(struct mica_scene *scene);
// The blur look of every acrylic surface (scope NULL or "*") or of the shell
// panel with that layer namespace. False if there is no room for another.
bool mica_scene_set_blur_look(struct mica_scene *scene, const char *scope, struct mica_blur_look look);
// Whether that scope has a look of its own ("*" always does).
bool mica_scene_has_blur_look(const struct mica_scene *scene, const char *scope);
// The look of an acrylic surface with this layer namespace: its panel's own
// if the shell sent one, else the general one; negative fields: Mica's own.
struct mica_blur_look mica_scene_blur_look(const struct mica_scene *scene, const char *scope);

// To call on every change: asks all outputs for a frame.
void mica_scene_changed(struct mica_scene *scene);

// Surfaces about to reach the screen pass through here: the damage of their
// commits goes to the outputs that show them.
void mica_scene_watch(struct mica_scene *scene, struct wlr_compositor *compositor);

// What is at a point of the layout (only what accepts input).
struct mica_hit {
    struct wlr_surface *surface; // NULL: one of our nodes (the title bar)
    double sx, sy;
    void *owner; // the nearest `data` going up the tree
    struct mica_node *node; // the surface or rectangle hit
};
struct mica_hit mica_scene_at(struct mica_scene *scene, double lx, double ly);

struct mica_tree *mica_tree_create(struct mica_tree *parent);
struct mica_surface_node *mica_surface_node_create(struct mica_tree *parent, struct wlr_surface *surface);
struct mica_rect_node *mica_rect_node_create(struct mica_tree *parent, double width, double height,
    const struct wlr_render_color *color);
// `buffer` stays locked as long as the node exists.
struct mica_buffer_node *mica_buffer_node_create(struct mica_tree *parent, struct wlr_buffer *buffer,
    struct wlr_texture *texture, const struct wlr_fbox *src, enum wl_output_transform transform, double width,
    double height);
// Draws only the part of the image inside `crop` (logical, from the node's
// top-left corner; NULL: all of it), and only that part takes clicks. Its
// edges become pixels like every other edge (§3.2), so they fall exactly on
// the pixels of the edges they follow (a title stops at its bar's). Images
// with an untransformed buffer only.
void mica_buffer_node_set_crop(struct mica_buffer_node *buffer, const struct wlr_fbox *crop);
void mica_node_destroy(struct mica_node *node);

void mica_node_set_position(struct mica_node *node, double x, double y);
// Absolute position (logical).
void mica_node_coords(const struct mica_node *node, double *lx, double *ly);
void mica_node_set_enabled(struct mica_node *node, bool enabled);
void mica_node_set_opacity(struct mica_node *node, float opacity);
void mica_node_raise_to_top(struct mica_node *node);
void mica_node_place_above(struct mica_node *node, struct mica_node *sibling);
void mica_node_place_below(struct mica_node *node, struct mica_node *sibling);
void mica_node_reparent(struct mica_node *node, struct mica_tree *parent);
// Which is drawn on top: > 0 `node`, < 0 `other`, 0 when one contains the
// other (or they are in different trees).
int mica_node_order(const struct mica_node *node, const struct mica_node *other);

void mica_tree_set_shape(struct mica_tree *tree, const struct mica_shape *shape);
void mica_rect_node_set_size(struct mica_rect_node *rect, double width, double height);
void mica_rect_node_set_color(struct mica_rect_node *rect, const struct wlr_render_color *color);
void mica_buffer_node_set_size(struct mica_buffer_node *buffer, double width, double height);

// Every surface of a surface tree (root and mapped subsurfaces), in drawing
// order, with the position relative to the root.
typedef void (*mica_surface_iterator)(struct wlr_surface *surface, int x, int y, void *data);
void mica_for_each_surface(struct wlr_surface *root, mica_surface_iterator iterator, void *data);

// A popup's position relative to the parent surface's origin (even when the
// parent is a shell panel).
void mica_popup_position(struct wlr_xdg_popup *popup, double *x, double *y);

#endif
