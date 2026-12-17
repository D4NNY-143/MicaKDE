# Mica Files: file manager (Windows 11 / MicaDesktop look)

These changes adapt **Mica Files** (`mica-files`, the file manager) and the
file transfer part of the shell to the reference images in
`references/desktop-target/` (`MicaDesktop-FileExplorer-InFolder.jpg`,
`DateiExplorer single.png`, `DateiExplorer single erweitert.png`,
`DateiExplorer Multi.png`, `DateiExplorer Ordner picker.png`).

Affected programs: **mica-files** (the file manager) and **mica-shell** (the
window of running actions). Base: Vela **v0.2.0**.

## What was the problem

* Transfers announced themselves as a **notification** ("File transfer
  complete / interrupted", with the text "… is being moved to …",
  "Cancelled"). Windows 11 instead shows a **window of its own**:
  "3 actions in progress", one card per operation with percentage, pause,
  close and — on request — a speed graph.
* Progress also appeared as a small panel **inside the file manager window**.
* Other apps had **no folder picker** (no screen; the template was only a
  model).
* In the details list, **photos, videos and applications** were only generic
  document icons; the reference shows small previews or the application's icon
  there.
* In German, the search field on the right read "Suchen<foldername>" (the
  translation had swallowed the space). Windows: `In "<folder>" suchen`.

## What is different now

### The window of running actions (`shell/qml/FileOperations.qml`, new)

A shell window of its own, as in Windows 11 (measurements taken from the
reference: 448 wide, 32-high title bar, 24 margin, 15-high bar, 80-high
graph):

* It appears **immediately** with the first operation and disappears with the
  last — **without a fade-in or fade-out delay** (`PanelMotion` with
  `instantEnter`/`instantExit`; the new `instantEnter` property is in
  `common/controls/PanelMotion.qml`). No 5-second timer.
* **Closing never blocks the next operation:** the window remembers *which*
  cards were visible when it closed (`dismissed` is a list of
  "owner:number", not a yes/no). A transfer that starts afterwards opens the
  window again. (A single flag had previously swallowed every further
  operation once the window had been closed.)
* Closing works over a large area: **any click on the title bar**, **any click
  on a finished (or failed) card**, the three buttons and **Esc** (a click on
  empty space first takes focus). The function is called `closeWindow()`
  internally, not `hide()` — `hide()` is `QWindow`'s own method, and a QML
  function of the same name would not have set the flag.
* Title bar as in Windows: progress ring, title, minimize, maximize (dimmed,
  Mica panels have a fixed size), close. Either button closes the window; the
  next operation opens it again.
* Title: with **one** operation `n% complete`, otherwise
  `n actions in progress`.
* One card per operation: `5 items are being copied from <source> to
  <destination>` (the folders in link blue, as in the reference, with the
  **folder name** instead of the full path), below it a large `n% complete`
  with **Pause** and **Close**. While paused it shows `· Paused`, and the
  button becomes play.
* Collapsed: the plain bar (dark track, accent fill, 1-px border, as in the
  reference). Expanded ("More details"): the **speed graph** (grid, area and
  white line, `Speed: 120 MB/s` at the bottom right) and below it `Name:`,
  `Time left:` and `Remaining:`.
* The graph shows the speed **from the beginning to the end of the visible
  time span across the full width**: the samples (every 500 ms, up to 120) run
  from the left edge to the right — so the line never starts only in the
  middle or in the first quarter. Collection starts at the card's first
  moment, even while the graph is closed, so that "More details" later shows
  the whole history.
* Several operations sit below one another as cards (scrollable); finished
  operations disappear by themselves after a short time, failed ones stay
  until the user closes them.
* At the very bottom a band with `⌄ More details` / `⌃ Fewer details` — it
  expands all cards at once, as in Windows.

### No more notifications for file operations

* In `shell/src/main.cpp`, the connection from transfer completion to the
  notification service is **removed**. Cancelled or interrupted transfers also
  no longer announce themselves as notifications: they appear in the window.
* `notifyTransferStartupFailure()` (`common/filetransferrequest.h`, used by
  the file manager and the desktop) no longer sends
  `org.freedesktop.Notifications`, but a line `file-error {message}` to the
  shell's socket. The shell (`shell/src/shellcontroller.cpp`) translates the
  headline itself (`File transfer did not start`) and adds the message as a
  **failed card** in the same window. A failed card shows no bar — the error
  says everything.
* An **unexpectedly terminated file manager** no longer makes its running
  operations vanish: they become failed actions of the shell
  (`TransferMonitor::onOwnerChanged`), stay visible and can be closed locally.

### A card always goes away

* **A card's ✕ removes it**: if the operation is still running, it is
  **cancelled and the card goes** (Windows leaves no "cancelled" corpse
  behind) — the file manager now cleans up a window the user closed
  (`if (ok || cancelled)` instead of only `if (ok)`, so an error still stays
  readable).
* Even if the **process is already gone**, the card disappears:
  `TransferMonitor::dismiss` takes it out of the list immediately and only
  tells the owner if it still exists. A window that cannot be closed is worse
  than an entry left behind in a dead process.
* This makes the window close by itself as soon as the last card goes.

### A file manager surviving an update

The shell only trusts reports from the **installed** `mica-files` (the path
from `/proc/<pid>/exe` must match). If the package is replaced while it runs,
the link reads `"/usr/bin/mica-files (deleted)"` — a running file manager
would then silently report no progress at all (exactly what happened during
testing: a transfer ran for 6 GB without a window). Now **the same path with
" (deleted)"** is accepted as well: the path is the identity, and an attacker
without write access in `/usr/bin` cannot do more with it.

### A crash while typing (an old bug from v0.1.1)

In the window, typing jumps to the next file with that name (`TabPage.qml` →
`FolderModel::find(prefix, from)`). `from` is `currentIndex - 1`, that is
**-2** when nothing is selected and the second character is typed. In C++ a
negative remainder stays negative: `(from + i) % n` thus indexed the list from
the end, **outside it** — two letters in a folder with no selection and the
file manager crashed (memory access, proven by a core dump:
`FolderModel::find` → `QString::startsWith`). `find` now normalizes `from`
first (`((from % n) + n) % n`) and copes with an empty list; `tst_views.qml`
checks the cases -1, -2, 9999 and "none of them". The bug is unchanged in the
v0.2.0 base — it did not come from these changes, but is fixed with them.

### Pause, resume, close (D-Bus)

* `explorer/src/fileops.cpp`: the copy worker pauses (`std::atomic paused`,
  checked in `copyOne` and in the 4-MiB loop); the device locks and the
  half-finished temporary file stay in place. New D-Bus points: `Pause`,
  `Resume`, `Dismiss` (next to `Cancel`).
* A new signal `Detail(owner, id, source, destination, count, move, paused)`
  carries what does not change with every progress tick (source, destination,
  count, move, paused) — the 100-ms tick remains a signal.
* `shell/src/transfermonitor.cpp` collects the operations of all file managers
  (`Detail`, `Pause`/`Resume`/`Dismiss` by method call) and for the first time
  provides them as a **stable item model** (`jobModel`): a progress tick
  changes one row instead of rebuilding the whole list — only that way do the
  cards (and their graphs) keep their identity.
* States supplied by the file manager: `paused`, `source`, `destination`,
  `count`, `move`.

### Showing photos, videos and applications small

* `explorer/src/foldermodel.cpp`: a `.desktop` file gets **its own icon**
  (`Icon=` from the file, read in the worker thread) and the type
  `Application` — like Windows, which shows a program and not a document.
* `explorer/qml/FileIcon.qml`: the **preview** (thumbnail) is now used at
  **every** size, including the list's 16-px icon. Windows shows small
  previews there too.
* `shell/src/filethumbnails.cpp`: for videos, Mica now makes the thumbnail
  **itself** with **ffmpeg** (one frame at second 1, otherwise the first
  frame, scaled) and stores it in the shared `~/.cache/thumbnails` cache as
  before — so Dolphin and Nautilus see it too. Without ffmpeg it stays with the
  file type's icon (the previous behavior). Images and PDFs as before.

### The search field (`explorer/qml/AddressBar.qml`)

The German search field: `Search "%1"` → **`In "%1" suchen`** ("Search in
\"%1\""), with the name of the open folder (`In "share" suchen`). Before, it
read `Suchen` **without a space** directly before the name.

### Choosing folders for other apps (`explorer/src/picker.*`, `explorer/qml/PickerBar.qml`, new)

As in Windows, the folder picker is the same file manager in a mode of its
own — callable from any app or script:

```sh
mica-files --pick-folder [where]   # choose a folder
mica-files --pick-file   [where]   # choose a file
```

* Only folders can be chosen (`FolderModel::foldersOnly` filters files out of
  the model already, so a folder can only be opened by double-clicking); in
  file mode both are there.
* No tab strip (as in the template), title `Select a folder` /
  `Select a file`.
* At the bottom the band as in the template (79 high, lighter than the window
  body): `Folder:` (or `File:`) and below it the field with the folder that
  would be chosen — the selected one, otherwise the open one — and on the
  right the buttons `Select folder` and `Cancel`. `Enter` confirms, `Esc`
  cancels.
* The answer goes as **one line to standard output**; `Cancel` exits with
  status 1 and no output. That is Mica's template for file dialogs: no portal,
  one process, one line.

### The name: File Manager

It is now called **File Manager** everywhere (German: `Datei-Manager` in the
interface and `Dateimanager` in the application entry; Italian: `Gestore di
file`): in the application entry
(`explorer/mica-files.desktop`, `Name` and `GenericName`), in the window title
("Downloads - Datei-Manager", the Mica session part comes from the window
itself), in the error message shown when closing during a transfer, and in the
message of the running-actions window when the file manager was terminated.
Only code comments that speak of Windows' "File Explorer" still use that name.

### The desktop grid: 75 x 75 px per cell (like Windows 11)

Since 22H2, Windows 11 places its desktop icons in a grid of **75 x 75 px** per
cell (registry: `IconSpacing` and `IconVerticalSpacing` = -1125, divided by 15
twips per pixel), independent of the icon size; the icon itself is 48 px
("Medium icons"). At 2560 x 1440 with the 48-px taskbar, that gives 34 columns
and 18 rows, i.e. 612 cells.

Mica Files used 80 x 94 (medium) and 76 x 78 (small) — the icons therefore
looked small and the grid different from Windows. Now it is **75 x 75** for
both sizes (large stays at 124 x 142), and the icon sizes are already like
Windows: 96 / 48 / 32 px ("Large / Medium / Small icons" menu,
Ctrl+Shift+2/3/4). Measured on the running desktop: row spacing **75 px**.
Columns and rows follow from that by themselves (18 rows at 1440p, so 34
columns for 612 cells).

### Pixel-perfect like the reference: colors and bands

Measured on the reference (`MicaDesktop-FileExplorer-InFolder.jpg`) and
adopted — **opaque**, not translucent:

| Area | Color |
|---|---|
| Window body (the title bar is drawn by the compositor, Mica) | `#202020` |
| Tab strip | `#212121` |
| Command bar | `#1a1a1a` |
| File area and sidebar | `#191919` |
| Address and search field | `#383838` (hover `#3f3f3f`) |
| Active tab | `#2c2c2c` |

Before, these used `Theme.layer`, `Theme.control` and the Mica surface, which
let the background show through; in the reference the file area is a solid,
neutral `#191919`. Corner radii and borders were already right (window/tab
strip 8, fields 4, 1-px border).

### This PC as default, USER pinned, Desktop and Home removed

* The window opens **"This PC"** (previously "Home"), and so does a new tab
  opened with Ctrl+T.
* **Home** has disappeared from the sidebar.
* **`/home/USER`** is **pinned** by default (Quick access); an already saved
  list is extended once.
* The **Desktop** is removed from the sidebar (Mica shows it as the desktop) —
  also from an older saved list.
* The **status bar** said "2DRIVES"/"9 items": the translation's fragments were
  broken (capitalized, lowercase, no spaces). Now "2 drives", "9 items",
  "1 item", "Item selected", "Loading…".

### Window title and German menus (as in the reference)

* The window title is now **only the folder** ("Downloads") — as in Windows.
  Before, it read "Downloads - Datei-Manager": Qt appends the application name
  to a different title, so the file manager's display name is empty and the
  name still comes from the application entry (taskbar, window list, Start
  menu).
* The file manager had **English leftovers** in the German interface: "New",
  "Recycle Bin", "Folders", "Delete", "Move", "Compress", "Share", "See more",
  "View", "Quick access" … They came from earlier translation runs
  (`fixde.py` only fills *unfinished* entries; one that stayed English through
  an online translation counted as done). They are now in the script's
  `OVER` dictionary: "Neu", "Papierkorb", "Ordner", "Löschen", "Verschieben",
  "Komprimieren", "Freigeben", "Mehr anzeigen", **"Anzeigen"** (as in the
  reference, previously "Ansicht"), "Schnellzugriff". With that, the file
  manager has **not a single English leftover** (checked: no entry whose
  translation matches the original).
* The same for the shell's most visible texts: window menu
  (Minimize/Maximize), desktop menu (Run, Pin to desktop …), Properties
  (General, Permissions, File size:, MIME type: …), clipboard, Bluetooth and
  screenshot messages.
* **What is still missing:** the reference groups the list by date ("Today",
  "Yesterday", "Last week"). Mica Files shows the rows without grouping —
  that is the last visible difference from the reference.

### System-wide: everything filesystem-related belongs to the file manager

`session/mimeapps.list` (new, installed as `/etc/xdg/mimeapps.list`, the
system-wide administrator file — it is read *after* the user's own file)
answers for **every user of the machine** and for tasks a file manager
handles:

* `inode/directory`, `x-directory/normal` — every folder, from every program
* `x-scheme-handler/trash` — the trash
* Archives (`application/zip`, `x-tar`, `x-compressed-tar`, `x-7z-compressed`,
  `x-rar`, `vnd.rar`, `gzip`, `x-bzip2`, `x-xz`, `zstd`, `x-lzma`, `x-lz4`,
  `x-lzip`) — as in Windows, the file manager opens them as folders
* `application/x-desktop`, `application/x-executable`,
  `application/x-shellscript`

Namely in the **administrator file** `/etc/xdg/mimeapps.list`: the standard
`<desktop>-mimeapps.list` path (as with `mica-portals.conf`) is **not** read by
`xdg-mime` here — tested with `XDG_CURRENT_DESKTOP=Mica` and a `text/html`
entry that was ignored. On a machine that already has an
`/etc/xdg/mimeapps.list` (here: the browser defaults), the lines are **mixed
into it**, nothing is lost (`text/html` stays with Firefox, checked).
`explorer/mica-files.desktop` also reports the same types as `MimeType`, so the
file manager shows up in "Open with" too (refreshed with
`update-desktop-database /usr/share/applications`).

Evidence: `XDG_CURRENT_DESKTOP=Mica xdg-mime query default …` answers for
folders, trash, `application/zip`, `application/x-7z-compressed` and
`x-directory/normal` with `mica-files.desktop`, and for `text/html` still with
`firefox.desktop`; `gio mime application/zip` (what GTK and thus the portal
service use) lists the file manager as the default *and* as a registered
application.

### File dialogs of other apps: the same picker everywhere (`portal/`, new)

Other programs asked the **portal system** for a file dialog, and Mica's
`session/mica-portals.conf` sent that to the **GTK** provider — hence the
foreign, light window (Firefox "Choose folder", FilmCraft "Import"). Now there
is a provider of its own:

* **`portal/src/main.cpp` (new)**: `mica-portal`, a tiny service (Qt Core +
  D-Bus) and the session's file chooser provider. It accepts
  `org.freedesktop.impl.portal.FileChooser` (`OpenFile`, `SaveFile`,
  `SaveFiles`, property `version`) on `/org/freedesktop/portal/desktop` and
  calls **the same picker** as on the command line for it:
  `mica-files --pick-folder/--pick-file/--pick-save …`. Its answer (one line
  on standard output) becomes the `file://` URI; if the user cancels, it
  answers `1` ("cancelled"). Title and button label come from the app
  (`--title`, `--label`), the starting folder from
  `current_folder`/`current_file`.
  Two quirks of the interface that cost time and are in the code: the answer
  has **two** return values (hence `QDBusVirtualObject` instead of a slot), and
  the `a{sv}` options arrive as a **raw D-Bus argument**, not as a map.
* **`portal/mica.portal` (new)**: the registration as a provider
  (`DBusName=org.freedesktop.impl.portal.desktop.mica`, `UseIn=mica`) —
  without it, the front service knows no provider "mica".
* **`portal/org.freedesktop.impl.portal.desktop.mica.service.in` (new)**: the
  D-Bus activation (the front service starts the service on demand).
* **`session/mica-portals.conf`**:
  `org.freedesktop.impl.portal.FileChooser=mica` (screenshots/recording stay
  with `wlr`).
* **`session/mica-session-env`** and the shell and file manager launchers set
  **`GTK_USE_PORTAL=1`**: GTK programs (Firefox, FilmCraft/WebKitGTK) then ask
  the portal service instead of drawing their own light dialog. Apps that Mica
  starts inherit their launcher's environment; the entry in the session
  environment applies to new logins.
* **Newly installed** with this: `/usr/lib/mica/mica-portal`,
  `/usr/share/dbus-1/services/org.freedesktop.impl.portal.desktop.mica.service`,
  `/usr/share/xdg-desktop-portal/portals/mica.portal`.

**Limits (deliberate):** Qt/KDE programs (Kate, Konsole, Dolphin …) still use
the KDE dialog, not the portal path; that would require the session to set
`QT_QPA_PLATFORMTHEME=xdgdesktopportal`, which can also take the KDE icons
away from Qt programs. An already running program must be restarted once to
take the portal path.

### No progress panel in the file manager window anymore

`explorer/qml/ProgressPanel.qml` and its QML test are gone (as is the mock
`Ops` in `explorer/tests/views_test.cpp`): progress lives only in the window
of running actions, as in Windows.

### ffmpeg

The video previews need **ffmpeg**. Installed is the full shared build
(`ffmpeg 2:9.0.2-3`, `ffmpeg`, `ffprobe`, `ffplay`, `libavcodec.so.63`), now
additionally marked as explicitly installed (`pacman -D --asexplicit ffmpeg`)
so that nothing removes it as an orphan. No newer build is in the
repositories (CachyOS has no v3 variant of its own); the image, video and PDF
previews do not depend on it — only the video images would be missing
otherwise.

## Building and installing

```sh
# Fetch the source (v0.2.0 only, the base these patches apply to):
git clone --depth 1 --branch v0.2.0 https://github.com/vela-desktop/vela
cd vela

# Apply these patches (all three together: common/ and explorer/ are spread
# across them):
git apply ../mica-rename.patch
git apply ../mica-shell-taskbar.patch
git apply ../mica-settings.patch

# Build (no compositor/tools/report):
cmake -G Ninja -B build -DMICA_BUILD_COMPOSITOR=OFF -DMICA_BUILD_TOOLS=OFF \
      -DMICA_BUILD_REPORT=OFF -DMICA_BUILD_POLKIT=OFF -DMICA_BUILD_SHELL=ON \
      -DCMAKE_BUILD_TYPE=Release
ninja -C build mica-shell mica-settings mica-files mica-lock

# Install (atomically, otherwise "Text file busy"); the shell then restarts
# by itself (the compositor's supervisor):
for p in shell:mica-shell settings:mica-settings explorer:mica-files lock:mica-lock; do
  d=${p%%:*}; b=${p##*:}
  sudo cp "build/$d/$b" /usr/bin/.new && sudo chmod 755 /usr/bin/.new && sudo mv -f /usr/bin/.new "/usr/bin/$b"
done
```

## Language: German added

The German texts live in `shell/i18n/mica-shell_de.ts`,
`explorer/i18n/mica-files_de.ts` (etc.) and are maintained through
`tools/fixde.py`: first `ninja -C build mica-shell_lupdate
mica-files_lupdate`, then `python3 fixde.py`. New fixed translations (actions
window, search, picker, application) are in the script's `OVER` dictionary.

## Proven by

* Screenshots against the reference images: collapsed and expanded card (with
  graph and details), several operations below one another, the folder picker
  with its footer.
* A real copy operation through
  `mica-files --mica-transfer copy <destination> -- <source>`: the window
  appears **immediately**, the bar grows, "More details" shows `Speed:` /
  `Time left:` / `Remaining:`; after the end it closes by itself.
* Pause/resume through D-Bus: the destination file stood still for 5 s and
  grew again after `Resume` (and `Cancel` ended it).
* A destination that does not exist: **no notification**, but the failed card
  in the window (`File transfer did not start` /
  `The destination folder does not exist.`).
* The small previews: a folder with two images, a video and a `.desktop` file
  shows two thumbnails, a video image (created with ffmpeg) and the Kate icon
  with the type `Application`; the search field on the right reads
  `In "klein" suchen` ("Search in \"klein\"").
* Test series (own build with `-DMICA_BUILD_TOOLS=ON`):
  `mica-transfer-monitor-test` **14/14**, `mica-files-views-test` **24/24**
  (Qt Quick Test; the eight cases of the removed progress panel went with it,
  and the typing crash case was added), `mica-files-test` (file operations,
  data-loss cases) **52/52**, and the shell tests (`mica-shell-test`, Qt Quick
  Test) with five cases for the window of running actions: a failed card goes
  on one click, the title bar closes, pause and cancel arrive, the last card
  closes the window, and a **new** operation opens it again despite the
  previous close. The mocks for that: `shell/tests/FakeTransfers.qml`. For
  comparison: the unchanged v0.2.0 checkout passes the view tests with the
  eight panel cases still included.
