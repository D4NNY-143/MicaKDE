# Mica configuration

Most user-facing settings should be changed through **Mica Settings**. This document describes the files and environment variables behind those controls, plus development/debug overrides that are intentionally kept out of the main README.

## Persistent compositor settings

The compositor stores non-display settings in:

```text
~/.config/mica/mica.conf
```

or, when `XDG_CONFIG_HOME` is set:

```text
$XDG_CONFIG_HOME/mica/mica.conf
```

The format is intentionally simple:

```ini
# comments begin with #
key=value
```

Mica Settings preserves unrelated lines when it updates a key and asks the compositor to reload the file. Boolean values are `yes` or `no` (`1` and `true` work too).

### `mica.conf` keys

| Key | Default | Meaning |
|---|---|---|
| `language` | system | Interface language: `it`, `en`, or empty to follow the system (Italian if the system is Italian, English otherwise). |
| `screen-off` | `10` | Minutes of inactivity before the idle action. `0` disables it. |
| `lock-on-idle` | `yes` | Lock before turning displays off. |
| `polkit-agent` | `yes` | Start Mica's polkit agent (the User Account Control dialog) in the real session. `no` leaves the job to another agent. |
| `bluetooth-adapter` | empty | The address of the Bluetooth adapter to use when there are two or more ([Bluetooth](bluetooth.md#62-the-model)), written by Settings > Bluetooth & devices > Advanced. Empty, or an adapter that isn't there: the first one. |
| `brightness` | `yes` | Drive the monitors' own brightness ([brightness](brightness.md)) in the real session. `no` starts no `mica-brightness` and shows no brightness slider. |
| `update-check` | `yes` | Check for Mica updates in the background and notify when one is available ([updates](updates.md#62-checking)), never on a metered connection. Written by Settings > System > Updates. |
| `keyboard-layout` | system/default | Comma-separated XKB layouts, for example `it,us`. |
| `keyboard-variant` | empty | Comma-separated XKB variants matching `keyboard-layout`. |
| `keyboard-options` | empty | XKB options. |
| `keyboard-repeat-delay` | `400` | Key-repeat delay in milliseconds. |
| `keyboard-repeat-rate` | `30` | Key repeats per second. |
| `night-light` | `no` | Enable Night light. |
| `night-light-temperature` | `4200` | Night light's color temperature in kelvin, 1700–6500 in steps of 100 (6500 is the screen's normal white). Without it, the older `night-light-strength` (0–100: 6500 to 1700 K) is read. |
| `night-light-nvidia-fix` | `no` | Experimental NVIDIA workaround: apply Night light in Vulkan instead of the monitor's DRM gamma LUT (may disable direct scanout). |
| `night-light-schedule` | `no` | Night-light schedule: `no`, `sunset` or `hours`. |
| `night-light-from` | `21:00` | Manual Night-light start time. |
| `night-light-to` | `07:00` | Manual Night-light end time. |
| `color-filters` | `no` | Enable the color filter. |
| `color-filter` | `grayscale` | `grayscale`, `deuteranopia`, `protanopia` or `tritanopia`. |
| `color-filters-shortcut` | `no` | Allow Super+Ctrl+C to toggle color filters. |
| `magnifier-step` | `100` | Magnifier step in percent. |
| `sticky-keys` | `no` | Sticky modifier keys. |
| `animation-effects` | `yes` | Windows and the shell's panels move as they open, close and change. `no`: nothing moves (no rise, slide, scale, flight to the taskbar or magnifier zoom) and what fades takes at most 120 ms ([visual coherence](visual-coherence.md#65-animation-effects-one-switch-d11)). Settings > Accessibility > Visual effects. |
| `animation-duration` | `100` | How long animations take, in percent of Mica's durations: 50–300 (Settings' slider, in steps of 25). With `animation-effects=no` fades stay at 120 ms. |
| `tearing` | `yes` | Allow fullscreen apps that explicitly request tearing. |
| `direct-scanout` | `auto` | `auto` (`yes` is a compatibility alias): a fullscreen app's buffer goes straight to the screen when the output allows it. `no`: always composite; use it if a game shows a black screen or garbage with the hardware cursor active. Disabling scanout also disables asynchronous tearing (`tearing=yes` only takes effect on the scanout path), and may increase game latency. Applied by `reload-config`; `MICA_SCANOUT=0` takes precedence. Settings > Display > Gaming. |
| `variable-refresh` | `games` | VRR policy: `no`, `games` or `always`. |
| `mouse-speed` | `10` | Pointer speed, 1–20. |
| `mouse-precision` | `yes` | Pointer acceleration / enhanced precision. |
| `mouse-primary-button` | `left` | Primary mouse button: `left` or `right`. |
| `mouse-scroll-lines` | `3` | Scroll lines per wheel notch. |
| `touchpad` | `yes` | Enable touchpad input. |
| `touchpad-with-mouse` | `yes` | Keep the touchpad enabled when a mouse is connected. |
| `touchpad-speed` | `10` | Touchpad pointer speed, 1–20. |
| `touchpad-tap` | `yes` | Tap to click. |
| `touchpad-natural-scroll` | `yes` | Natural scrolling. |
| `touchpad-three-fingers` | `app` | Three-finger gesture mode: `app`, `desktop` or `no`. |
| `touchpad-four-fingers` | `desktop` | Four-finger gesture mode. |

The Settings app is the preferred way to edit these values because it applies validation and reloads the compositor at the correct time.

## Display configuration

Persistent display layout is stored separately in:

```text
~/.config/mica/outputs.conf
```

Each physical display gets its own section identified from make, model and serial when available:

```ini
[Vendor Model Serial]
enabled=yes
mode=2560x1440@180.000
scale=1.25
rotation=normal
position=0,0
```

Supported rotation names are `normal`, `90`, `180`, `270`, `flipped`, `flipped-90`, `flipped-180` and `flipped-270`.

Files written before October 2026 used Italian names (`schermi.conf`, and Italian keys and values in `mica.conf`). Mica still reads them and rewrites them with the English names.

Normally this file should be managed through **Settings → Displays** rather than edited by hand.

Settings > System > Display lets you mark any enabled monitor as the main
display. The connector name is stored under `display/primaryOutput` in
`~/.config/Mica/mica-shell.conf`. The shell uses the selected screen for
notification popups, main taskbar/desktop icons and keyboard-invoked panels.
If unavailable, it falls back temporarily without erasing the preference,
then restores it when the monitor reconnects. The Settings button can also
pin the current Qt default as an explicit preference.

Mica keeps the *relative* monitor arrangement while shifting its global layout
so the upper-left corner of the enabled display group is always at (0,0).
For example, a 1920×1080 monitor physically **above** a 2048×1152 primary
will appear as (0,0) and (0,1080) respectively. This avoids exposing
negative monitor coordinates to XWayland/Wine while leaving the perceived
screen arrangement unchanged. Existing saved configurations with negative
positions are normalized when loaded; new positions are saved normalized.
Windows on a translated output move with it, including during Settings
preview/revert.

Settings talks directly to `wlr-output-management`; no external display utility
is required. Changes are previewed for 15 seconds. Mica's compositor keeps the
previous configuration and restores it when the deadline expires, Settings
exits or crashes, or the user chooses **Revert**. The countdown does not depend
on Settings remaining responsive. Only **Keep changes** attempts to write the new settings
to `outputs.conf`.

The preview uses `protocols/mica-output-preview-v1.xml`, bound on the same
Wayland connection as the output configuration. While a preview is pending,
competing display changes are rejected. If monitors are unplugged, restoration
covers the surviving original outputs and leaves newly connected outputs alone.
If a confirmed change cannot be saved, the active display configuration is
kept, but Settings warns that it may be lost after a restart. A failed apply
whose rollback also fails is reported distinctly.
Settings declines to apply changes on compositors that lack the preview extension.
Ordinary output-management clients retain their immediate-apply behavior when
no preview is pending. Backend failures are reported; restoration cannot guarantee
recovery from a hardware failure that also rejects the previous configuration.

## Runtime environment variables

These are useful for one-off overrides, nested sessions, experiments and troubleshooting.

### Display and input

| Variable | Effect |
|---|---|
| `MICA_SCALE` | Force output scale. A single value applies to all outputs (`1.25`); per-output values can be supplied as `DP-1=1.5,HDMI-A-1=1`. Without it, Mica chooses a scale from each monitor's DPI. |
| `MICA_OUTPUT_SIZE` | Resolution/refresh for nested or headless outputs, for example `1920x1080@144`. |
| `MICA_NATURAL_SCROLL=0` | Force classic touchpad scrolling; this override wins over the stored natural-scrolling setting. |
| `XKB_DEFAULT_LAYOUT` | Initial keyboard layout, for example `it`. |
| `MICA_TERMINAL` | Terminal launched by Super+Enter. Default: `konsole`. |

### Presentation, VRR and power

| Variable | Effect |
|---|---|
| `MICA_VRR=1` | Force VRR always on where supported. |
| `MICA_VRR=0` | Force VRR off. |
| `MICA_TEARING=0` | Disable tearing even for applications that request it. |
| `MICA_SCANOUT=0` | Disable direct scanout. Useful for A/B comparisons and debugging. |
| `MICA_READY_WAIT=0` | Apply app commits immediately even if the app's GPU has not finished drawing the buffer, so frames wait for it. Only for comparison: by default commits wait for their fences and the screen never waits for an app. |
| `MICA_LATCH=0` | Disable late latching and render when the backend frame event arrives. |
| `MICA_LATCH_MARGIN` | Minimum late-latching safety margin in milliseconds. Default: `1`; the frame clock can grow the effective margin after late frames. |
| `MICA_REALTIME=0` | Disable realtime scheduling for the compositor main thread. |
| `MICA_SCREEN_OFF` | Override idle timeout in minutes (fractions allowed). Default is 10 if no stored setting exists; `0` disables idle screen-off. Set, it also enables the idle timeout nested and headless (tests). |
| `MICA_LOCK_ON_IDLE=0` | Turn displays off on idle without locking first. |
| `MICA_LOCK` | Use another locker instead of `mica-lock`, for example `swaylock`. |
| `MICA_POLKIT_AGENT` | Start this polkit agent instead of `mica-polkit-agent`; `0` starts none. Without it, Mica's agent starts only in a real (DRM) session, never nested or headless. |
| `MICA_POLKIT_PROMPT` | For `mica-polkit-agent`: the dialog to run instead of `mica-polkit-prompt`. |
| `MICA_BLUETOOTH` | Start this Bluetooth daemon instead of `mica-bluetooth` ([Bluetooth](bluetooth.md#61-start-and-lifetime)); `0` starts none. Without it, the daemon starts only in a real (DRM) session, never nested or headless. |
| `MICA_UPDATE_DAEMON` | Start this update daemon instead of `mica-update-daemon` ([Updates](updates.md#6-mica-update-daemon)); `0` starts none. Without it, the daemon starts only in a real (DRM) session, never nested or headless. |
| `MICA_RFKILL`, `MICA_SYSFS` | For tests: a fake `/dev/rfkill` and `/sys` for turning Bluetooth on. The shell reads `MICA_RFKILL` and `MICA_SYSFS`; of the daemons, only the test build `mica-bluetooth-testing` does, never the installed one. |
| `MICA_BRIGHTNESS` | Start this helper instead of `mica-brightness` for each output (it gets `ddc <connector>` and the socket in `MICA_BRIGHTNESS_FD`); `0` starts none. Without it, helpers start only in a real (DRM) session. Either way, only DRM outputs get one. |
| `MICA_BRIGHTNESS_FAKE` | A file of fake monitors ([brightness](brightness.md#12-tests)) for `mica-brightness`: helpers then start in any session and for every output, headless included, and never touch the hardware. For tests: only builds with `MICA_BUILD_TOOLS=ON` read it; the packages' `mica-brightness` ignores it. |
| `MICA_BRIGHTNESS_SYSFS` | With `MICA_BRIGHTNESS_FAKE` only: a fake sysfs tree where the compositor looks for backlights and `mica-brightness` reads and writes them, straight into its files (never through logind). For tests, in builds with `MICA_BUILD_TOOLS=ON` only, like `MICA_BRIGHTNESS_FAKE`. |

### Appearance and shell integration

| Variable | Effect |
|---|---|
| `MICA_WALLPAPER` | Override the wallpaper image. SVG, PNG, JPEG and other supported formats can be used. |
| `MICA_ICON_THEME` | Fallback icon theme when Qt cannot resolve one. Default: `breeze-dark`. |

## Development and renderer diagnostics

These variables are for diagnosis rather than normal user configuration.

| Variable | Effect |
|---|---|
| `MICA_STATS=1` | Print per-output FPS, frame cost, draw-to-light latency and missed vblanks every two seconds. |
| `MICA_VULKAN_VALIDATION=1` | Enable Vulkan validation layers. |
| `MICA_DEBUG=1` | Enable verbose wlroots logging. |
| `MICA_DEBUG_SCANOUT=1` | Log why a fullscreen surface is not eligible for direct scanout. |
| `MICA_DEBUG_DAMAGE=1` | Force full-output damage every frame, bypassing normal damage reduction for diagnosis. |
| `MICA_DEBUG_ANIMATION=1` | Log, per output and frame, the presentation and wall times and each running animation's progress and geometry (position, scale, opacity), and a line when an animation retires (`tests/functional/test_animation.py` reads it). |
| `MICA_DEBUG_SYNC=1` | Make the CPU wait for the GPU on every renderer submission; useful when isolating synchronization problems. |
| `MICA_DEBUG_LINEAR=1` | Force linear render buffers instead of normal tiled/modifier allocation; useful for allocator/modifier diagnosis. |
| `MICA_DEBUG_INPUT=1` | Enable the virtual keyboard/pointer protocol used by `mica-input`. Off by default for security. |
| `MICA_FILES_TIMING=1` | Make `mica-files` print startup timing data; used by `scripts/measure.sh`. |
| `MICA_SCREEN_DUMP_OUTPUT` | Select which output `mica-screen-dump` captures by zero-based index. |

## Internal variables

The supervisor, session launcher and test harness also use internal variables such as `MICA_WAYLAND_SOCKET_FD`, `MICA_WAYLAND_DISPLAY`, `MICA_BRIGHTNESS_FD`, `MICA_START_LOCKED`, `MICA_RESTARTED`, `MICA_BUILD` and `MICA_TEST_MARK`.

They are implementation details, are not intended as stable user configuration, and may change without notice.

## Examples

Run Mica nested at 1440p/180 Hz with 125% scale:

```sh
MICA_OUTPUT_SIZE=2560x1440@180 MICA_SCALE=1.25 sh scripts/run-nested.sh
```

Compare composited fullscreen rendering against direct scanout:

```sh
MICA_SCANOUT=0 MICA_DEBUG_SCANOUT=1 sh scripts/run-nested.sh
```

Run with Vulkan validation and renderer statistics:

```sh
MICA_VULKAN_VALIDATION=1 MICA_STATS=1 sh scripts/run-nested.sh
```

Force full damage while diagnosing rendering artifacts:

```sh
MICA_DEBUG_DAMAGE=1 sh scripts/run-nested.sh
```
