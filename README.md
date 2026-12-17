# hypr-canvas

An infinite canvas for Hyprland. A small Rust daemon keeps a camera over your floating windows and
moves them through Hyprland's own IPC socket. An optional C++ plugin adds real zoom.

> [!NOTE]
> **Like niri's scrolling layout, but in two directions.** niri lays windows out on an endless
> horizontal strip. hypr-canvas gives Hyprland an endless plane: pan and zoom across it on both
> axes, with free-floating windows that keep their own size and position.

- One thread, one `poll(2)`. With no gesture active it only wakes for a Hyprland event or a command.
- No `hyprctl` forks, no `input` group, no evdev. The cursor is read over IPC only while you drag.
- Each camera move is a single `[[BATCH]]` request, so Hyprland animates all windows together.
- Windows that stay off screen are not touched, so cost follows what is visible.
- About 400 KB binary and 2.5 MB resident.
- Zoom is optional. Without the plugin everything else keeps working.

## Requirements

- Hyprland 0.55 or newer with the Lua config (`hyprland.lua`).
- Rust (`cargo`) to build the daemon.
- For zoom: `g++`, `make` and the Hyprland headers (`pkg-config hyprland`), or `hyprpm`.

## Install

### Daemon

    git clone https://github.com/racconrad/hypr-canvas hypr-canvas && cd hypr-canvas
    make install            # installs to ~/.local/bin/hypr-canvas (PREFIX=/usr/local to change)

### Zoom plugin (recommended: hyprpm)

`hyprpm` builds the plugin against your installed Hyprland and rebuilds it when Hyprland updates, so
you do not have to recompile by hand.

    hyprpm add https://github.com/racconrad/hypr-canvas
    hyprpm enable hypr-canvas
    hyprpm update           # run after every Hyprland update

Keep `hyprpm reload -n` in your autostart so enabled plugins load at login.

Without `hyprpm`, build and load it yourself:

    make install-plugin     # installs to ~/.local/lib/hypr-canvas/hypr-canvas.so
    hyprctl plugin load ~/.local/lib/hypr-canvas/hypr-canvas.so

## Hyprland config

`~/.config/hypr/hyprland.lua` (or any file it requires):

```lua
hl.on("hyprland.start", function()
    hl.exec_cmd("~/.local/bin/hypr-canvas daemon")
    hl.exec_cmd("hyprpm reload -n")        -- loads the zoom plugin
end)

local mod = "SUPER"
local function canvas(args) return hl.dsp.exec_cmd("~/.local/bin/hypr-canvas " .. args) end

hl.bind(mod .. " + C",         canvas("center"))
hl.bind(mod .. " + R",         canvas("home"))
hl.bind(mod .. " + BackSpace", canvas("back"))

for _, dir in ipairs({ "left", "right", "up", "down" }) do
    hl.bind(mod .. " + " .. dir,         canvas("look " .. dir))
    hl.bind(mod .. " + ALT + " .. dir,   canvas("pan " .. dir),  { repeating = true })
    hl.bind(mod .. " + SHIFT + " .. dir, canvas("move " .. dir), { repeating = true })
end

-- Zoom (needs the plugin)
hl.bind(mod .. " + equal", canvas("zoom in"))
hl.bind(mod .. " + minus", canvas("zoom out"))
hl.bind(mod .. " + 0",     canvas("zoom reset"))

-- Drag the empty desktop (Super+Alt+left button) or push the canvas with a dragged window (Super+left button).
hl.bind(mod .. " + ALT + mouse:272", canvas("drag-start pan"),  { non_consuming = true })
hl.bind(mod .. " + ALT + mouse:272", canvas("drag-end"),        { release = true, non_consuming = true })
hl.bind(mod .. " + mouse:272",       canvas("drag-start edge"), { non_consuming = true })
hl.bind(mod .. " + mouse:272",       canvas("drag-end"),        { release = true, non_consuming = true })
```

The canvas only moves floating windows, so make them float with a window rule (see the Hyprland
Lua config docs for the exact syntax of your version).

## Usage

    hypr-canvas daemon            # start (from autostart)
    hypr-canvas pan right 200     # move the camera 200 px to the right
    hypr-canvas look left         # focus the nearest window to the left and center on it
    hypr-canvas zoom out          # see more of the canvas
    hypr-canvas zoom set 0.5      # absolute zoom
    hypr-canvas status            # workspace, camera offset, window count and zoom

| Command | Does |
|---|---|
| `look <dir>` | focus the nearest floating window that way and center on it; wraps to the far side |
| `pan <dir> [px]` | move the camera |
| `move <dir>` | move the focused window; at the screen edge the canvas moves instead |
| `center`, `home`, `back` | center the focused window, return to the origin, previous camera position |
| `drag-start pan\|edge`, `drag-end` | desktop drag, or edge push while dragging a window (bind to mouse buttons) |
| `zoom in`, `zoom out` | multiply or divide the current workspace's zoom by `zoom_step` |
| `zoom set <factor>`, `zoom reset` | set an absolute zoom or return to 1x, within the configured limits |
| `snap` | line the focused window up with its neighbours (or the grid) |
| `tidy row\|column\|grid` | lay out the windows on screen as a row, a column or a grid, `gap` apart |
| `camera <x> <y>` | put the camera at an absolute offset (what `state` reports) |
| `status`, `state`, `quit` | one-line summary; JSON snapshot (camera, zoom, viewport and window rectangles in canvas coordinates); stop the daemon |

Focusing a window that is mostly off screen (launcher, notification, `look`) centers the camera on it.
Only floating, non-fullscreen windows take part. Each workspace has its own camera and zoom.

## Examples

Ready-to-copy files live in [`examples/`](examples/):

- [`examples/hyprland.lua`](examples/hyprland.lua): full Hyprland setup with autostart, float rule, navigation, zoom, mouse and scroll binds.
- [`examples/config`](examples/config): the daemon config with presets for a laptop, a large monitor and zoom-heavy use.

Other things you can do with the commands:

    # Print the state, for a status bar or a script
    hypr-canvas status
    # workspace=2 offset=-800,0 windows=5 zoom=0.8

    # Jump around from a script or a launcher
    hypr-canvas home && hypr-canvas zoom set 0.5

    # Stop the daemon
    hypr-canvas quit

## Config

`~/.config/hypr-canvas/config`, `key = value`:

    step = 400        # px for pan and move
    margin = 240      # windows within this distance of the screen stay in sync during a pan
    follow = true     # center on windows focused off screen
    edge = 10         # px from the screen edge where a dragged window pushes the canvas
    speed = 1.6       # cursor to canvas ratio of the desktop drag
    invert = false
    zoom_step = 1.25  # multiplier for zoom in/out; must be greater than 1
    zoom_min = 0.25   # minimum zoom factor
    zoom_max = 2.0    # maximum zoom factor
    snap = 16         # px within which a moved window lines up with a neighbour; 0 = off
    gap = 12          # px kept between windows when snapping and tidying
    grid = 0          # px of a fallback grid for snapping; 0 = none

Pan and move steps and the sync margin are measured in screen pixels, so they feel the same at any zoom.

## How zoom works

The daemon keeps window positions in unscaled canvas space. The plugin scales the render of floating
windows around the screen center and maps the pointer back, so clicks land on the right window.
Hyprland 0.57 evaluates `/dispatch` as Lua, so the plugin exposes `hl.plugin.canvas.zoom(factor, cx, cy)`
and `hl.plugin.canvas.version()`, and the daemon calls them in the same `[[BATCH]]` as the window moves.

## Updating Hyprland

The plugin is tied to the exact Hyprland build and its library versions, and refuses to load otherwise.
After a Hyprland update:

    hyprpm update           # or: make plugin install-plugin

If you updated Hyprland without logging out, the running compositor is older than the installed headers.
Log out and back in first. The error looks like `Hyprland version hash mismatch`.

If the plugin is not loaded, `hypr-canvas zoom ...` reports `zoom: plugin canvas not loaded` and
everything else keeps working.

## Troubleshooting

| Symptom | Fix |
|---|---|
| `zoom: plugin canvas not loaded` | load the plugin: `hyprctl plugin list`, then `hyprpm reload -n` |
| `version hash mismatch` on load | log out and in, then `hyprpm update` |
| Windows do not move | they must be floating; add a float window rule |
| Layout looks shifted after a restart | the daemon takes the current layout as the new origin; run `home` |

## Limits

The desktop drag stops at the screen edge because the cursor does. Restarting the daemon takes the
current layout as the new origin. Zoom scales the render only: apps keep their real size.
The plugin is new and has only been built, not yet exercised in a live session.

## Development

    make check              # cargo test
    make build              # release daemon
    make plugin             # plugin against the installed Hyprland headers

## License

MIT

Every camera change also writes the `state` JSON to `$XDG_RUNTIME_DIR/hypr-canvas.state`, so a bar or overlay can watch that file instead of polling.
