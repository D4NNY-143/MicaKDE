# Login manager: Mica session first and by default

The display manager after boot is the **Plasma Login Manager**
(`plasma-login-manager`, `plasmalogin.service`) — the new KDE greeter that
replaces SDDM on this machine. In its source, the session order was **fixed to
KDE**; a small change pins **Mica** to the top instead and makes it the
fallback.

* Source: **`master`** branch of `invent.kde.org/plasma/plasma-login-manager`
* Commit: **`091e60301fd1802104a3ee41ed5ca6f0a6cd0875`** (project version
  `6.8.80`)
* Installed (Arch package): **`plasma-login-manager 6.8.2-1`**
* Patch: **`plasma-login-manager-mica-session.patch`** (next to this file)

## The chain after boot

```
systemd → display-manager.service (alias)
        → plasmalogin.service
        → greeter (KWin Wayland + Plasma Greeter: plasma-login.service)
        → chosen session → /usr/share/wayland-sessions/mica.desktop
        → /usr/bin/mica-session → mica-compositor + mica-shell
```

## What was fixed to KDE

1. **Order** — `src/frontend/settings/models/sessionmodel.cpp` (lines 157–165
   in the original): literally **"Plasma first"**. Sessions whose file name
   begins with `plasma` were sorted to the top.
2. **Fallback** — `src/frontend/greeter/qml/GreeterState.qml` (lines 50–62):
   the initially chosen session is `PreselectedSession` → otherwise the last
   logged-in one → **otherwise index 0**. And index 0 was, because of (1),
   **Plasma**.

Without a default of its own, one therefore ended up on KDE.

## The change

In `sessionmodel.cpp`, "Plasma first" becomes **"Mica first"**: sessions with
the file name `mica*` lead the list. Mica is therefore also the **fallback**
(index 0) — exactly the desired "first and default". Other sessions remain
selectable.

The patch touches only this one place:

```diff
      std::sort(m_sessions.begin(), m_sessions.end(), [](const Session &a, const Session &b) {
-        // Plasma first
-        const bool aIsPlasma = QFileInfo(a.path).fileName().startsWith(QStringLiteral("plasma"));
-        const bool bIsPlasma = QFileInfo(b.path).fileName().startsWith(QStringLiteral("plasma"));
-        if (aIsPlasma && !bIsPlasma) {
+        // Mica first: it is this desktop's own session, so it leads the list and is
+        // what the greeter falls back to when nothing is preselected (index 0).
+        const bool aIsMica = QFileInfo(a.path).fileName().startsWith(QStringLiteral("mica"));
+        const bool bIsMica = QFileInfo(b.path).fileName().startsWith(QStringLiteral("mica"));
+        if (aIsMica && !bIsMica) {
             return true;
-        } else if (!aIsPlasma && bIsPlasma) {
+        } else if (!aIsMica && bIsMica) {
             return false;
         }
```

## What the system needs for this

That is not a source change, but it belongs to the matter — and is already the
case here:

* Session file `/usr/share/wayland-sessions/mica.desktop` with
  `Exec=/usr/bin/mica-session` and `TryExec=/usr/bin/mica-compositor`.
* `/etc/plasmalogin.conf`:

  ```ini
  [Greeter]
  PreselectedSession=mica.desktop

  [Autologin]
  User=USER
  Session=mica.desktop
  Relogin=true
  ```

* The KDE session is disabled: `/usr/share/wayland-sessions/plasma.desktop`
  was renamed to `plasma.desktop.disabled` — so Mica is the only Wayland
  session in the list.

`PreselectedSession=mica.desktop` also sets Mica when another session was
previously logged in; the source change provides the ordering and the fallback
when this configuration is missing.

## Applying and building

```bash
git clone --depth 1 https://invent.kde.org/plasma/plasma-login-manager
cd plasma-login-manager
git apply "~/Dokumente/mica-desktop/plasma-login-manager-mica-session.patch"
cmake -B build -S . -DCMAKE_BUILD_TYPE=Release
cmake --build build
sudo cmake --install build
sudo systemctl restart plasmalogin.service
```

Note: the build needs the **KDE development packages** (among others
`extra-cmake-modules`, `plasma-workspace`/`kworkspace6`, `layer-shell-qt`,
`kwin`). Only the runtime packages are installed on this machine, so the patch
was **not** verified by a build — it merely renames two local variables, which
is why the risk is minimal. The patch applied cleanly against a fresh `master`
checkout (`git apply --check` ok).

## Not touched

The greeter itself still runs as a Plasma session (KWin Wayland + Plasma
Greeter) — that is the **login interface**, not the user's session. Only
**which session** is offered and comes first was changed. Replacing the login
interface too would mean writing a custom greeter; that is not meant here.
