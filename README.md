# hypr-canvas

An infinite 2D canvas for Hyprland. A lightweight Rust daemon manages a virtual camera over your
floating windows via Hyprland's IPC socket, and an optional C++ plugin adds real zoom, spring-free
continuous dragging, and native touchpad gestures.

![hypr-canvas demo](assets/demo.gif)

> [!NOTE]
> **Like niri's scrolling layout, but in both axes.** Instead of a 1D strip, `hypr-canvas` gives
> Hyprland an endless 2D plane where floating windows keep their own size and position, with
> live alignment guides, auto-arrange, and a clickable minimap.

## Highlights

- **Zero idle CPU**: single-threaded `poll(2)` loop (~400 KB binary, ~2.5 MB RAM).
- **No forks, no `evdev` group**: talks directly to Hyprland's IPC sockets.
- **Continuous 1:1 motion**: `hl.plugin.canvas.warp` moves windows during drags/glides without restarting Hyprland's spring animations.
- **Native touchpad support**: 4-finger pan, `Super + Alt` 2-finger pan, `Super + pinch` 1:1 zoom, and `Super + Ctrl` 2-finger zoom built into `hypr-canvas.so` (all configurable).
- **Everything configurable**: transition mode (`smooth` / `instant`), easing curve, zoom/camera durations, inertia, edge auto-scroll, snap distance, gap, hover-follow threshold, and touchpad sensitivity — live-reloadable with `hypr-canvas reload`.
- **Widget-ready state**: every camera move writes a single-line JSON snapshot (`$XDG_RUNTIME_DIR/hypr-canvas.state`) for bars, minimaps, dot grids, and alignment guides.

---

## Quickstart (30 seconds)

### 1. Requirements
- Hyprland 0.55+ with Lua config (`hyprland.lua`)
- Rust (`cargo`) for the daemon
- For zoom, continuous warp, and touchpad gestures: `g++`, `make`, and Hyprland headers (`pkg-config hyprland`), or `hyprpm`

### 2. Install daemon & plugin

```bash
git clone https://github.com/racconrad/hypr-canvas && cd hypr-canvas
make install            # installs ~/.local/bin/hypr-canvas
```

Install the plugin via `hyprpm` (recommended — auto-rebuilds on Hyprland updates):

```bash
hyprpm add https://github.com/racconrad/hypr-canvas
hyprpm enable hypr-canvas
```

Or build and load it manually:

```bash
make install-plugin     # installs ~/.local/lib/hypr-canvas/hypr-canvas.so
hyprctl plugin load ~/.local/lib/hypr-canvas/hypr-canvas.so
```

### 3. Minimal `hyprland.lua`

```lua
local bin = "~/.local/bin/hypr-canvas"
local mod = "SUPER"
local function canvas(args) return hl.dsp.exec_cmd(bin .. " " .. args) end

hl.on("hyprland.start", function()
    hl.exec_cmd(bin .. " daemon")
    hl.exec_cmd("hyprpm reload -n")
end)

-- Canvas only manages floating windows
hl.window_rule({ name = "float-canvas", match = { class = ".*" }, float = true })

-- Core navigation & framing
hl.bind(mod .. " + C",         canvas("center"))
hl.bind(mod .. " + R",         canvas("home"))
hl.bind(mod .. " + BackSpace", canvas("back"))
hl.bind(mod .. " + SHIFT + F", canvas("fit"))

-- Focus, pan, and move with arrow keys
for _, dir in ipairs({ "left", "right", "up", "down" }) do
    hl.bind(mod .. " + " .. dir,                canvas("look " .. dir))
    hl.bind(mod .. " + CTRL + " .. dir,         canvas("pan " .. dir),  { repeating = true })
    hl.bind(mod .. " + ALT + SHIFT + " .. dir,  canvas("move " .. dir), { repeating = true })
end

-- Alignment & auto-arrange
hl.bind(mod .. " + CTRL + A",  canvas("snap"))
hl.bind(mod .. " + ALT + R",   canvas("tidy row"))
hl.bind(mod .. " + CTRL + C",  canvas("tidy column"))
hl.bind(mod .. " + CTRL + G",  canvas("tidy grid"))
hl.bind(mod .. " + CTRL + D",  canvas("tidy pack"))
hl.bind(mod .. " + CTRL + H",  canvas("distribute h"))
hl.bind(mod .. " + CTRL + V",  canvas("distribute v"))

-- Mouse pan (middle drag or Super+Alt+left drag) & window drag with edge auto-scroll
hl.bind(mod .. " + mouse:274",       canvas("drag-start pan"),  { non_consuming = true })
hl.bind(mod .. " + mouse:274",       canvas("drag-end"),        { release = true, non_consuming = true })
hl.bind(mod .. " + ALT + mouse:272", canvas("drag-start pan"),  { non_consuming = true })
hl.bind(mod .. " + ALT + mouse:272", canvas("drag-end"),        { release = true, non_consuming = true })
hl.bind(mod .. " + mouse:272",       canvas("drag-start edge"), { non_consuming = true })

-- Zoom (towards cursor by default)
hl.bind(mod .. " + equal",             canvas("zoom in"))
hl.bind(mod .. " + minus",             canvas("zoom out"))
hl.bind(mod .. " + ALT + 0",           canvas("zoom reset"))
hl.bind(mod .. " + CTRL + mouse_up",   canvas("zoom in"))
hl.bind(mod .. " + CTRL + mouse_down", canvas("zoom out"))
```

### 4. Verify it works

```bash
hypr-canvas -v        # hypr-canvas 1.2.0 (daemon: 1.2.0)
hypr-canvas status    # version=1.2.0 workspace=1 offset=0,0 windows=3 zoom=1
```

See [`examples/hyprland.lua`](examples/hyprland.lua) for a full setup including smooth scroll panning.

---

## Mouse & Touchpad Controls

| Input | Action |
|---|---|
| **`Super + Middle drag`** or **`Super + Alt + Left drag`** | Continuous 1:1 canvas pan with inertia |
| **`Super + Left drag`** (on a window) | Move window + continuous edge auto-scroll + live smart guides + auto-snap on release |
| **`Super + Alt + Scroll`** | Smooth 2-axis pan (wheel or 2-finger touchpad) |
| **`Super + Ctrl + Scroll`** | Zoom towards the cursor (wheel or 2-finger touchpad) |
| **4-finger swipe** (or **`Super` + 3-finger swipe**) | Continuous 2-axis touchpad pan with inertia (built into `hypr-canvas.so`) |
| **`Super` + pinch** (2 or 3 fingers) | 1:1 continuous touchpad zoom towards the cursor (built into `hypr-canvas.so`) |

Plain 2-finger scrolling/pinching stays with your apps, and plain 3-finger horizontal swipes keep switching workspaces.

---

## Configuration Guide

Create `~/.config/hypr-canvas/config` (`key = value`, all keys optional). Apply edits live without restarting the daemon:

```bash
hypr-canvas reload
```

### Full reference

```ini
# Navigation & hover-follow
step = 400                 # px for keyboard pan and window move
margin = 240               # px off-screen ring kept synced during a pan
follow = true              # center camera when a mostly off-screen window gets focus
follow_threshold = 85      # % of window area visible before hover-follow triggers (1..100)
fit_pad = 48               # px padding around windows when running `fit` (0..300)

# Transitions & zoom
anim_mode = smooth         # smooth | instant
anim_curve = quint         # quint | cubic | smooth
zoom_ms = 280              # zoom transition duration in ms (0 = instant)
camera_ms = 280            # camera transition duration in ms (0 = instant)
zoom_cursor = true         # zoom towards cursor instead of monitor center
zoom_step = 1.25           # multiplier for zoom in/out (> 1.0)
zoom_min = 0.25            # minimum zoom factor
zoom_max = 2.0             # maximum zoom factor

# Mouse drag & edge auto-scroll
edge = 16                  # px from screen edge where a dragged window pushes the canvas
edge_speed = 18            # px/frame of continuous edge auto-scroll (0 = off)
speed = 1.4                # cursor-to-canvas ratio of desktop drag (0.1..6.0)
inertia = 0.86             # per-frame glide retention after releasing pan (0.0 = off, max 0.96)
invert = false             # flip desktop drag direction

# Native touchpad (pushed live into hypr-canvas.so on start and reload)
touchpad_speed = 2.2       # pan sensitivity (0.2..8.0)
touchpad_zoom = 1.0        # 2-finger vertical zoom sensitivity (0.2..4.0)
touchpad_invert = false    # flip touchpad pan direction
touchpad_pinch = true      # enable Super+pinch 1:1 zoom
touchpad_swipe_fingers = 4 # finger count for plain canvas pan swipe (0 = off, 3 or 4)

# Alignment & auto-arrange
auto_snap = true           # snap dragged window to neighbours/grid on mouse release
snap = 24                  # magnetic snap threshold in px (0 = off)
gap = 12                   # px kept between windows when snapping and tidying
grid = 0                   # px of fallback grid for snapping (0 = none)
```

Ready-to-use presets live in [`examples/config`](examples/config).

---

## Command Reference

| Command | Description |
|---|---|
| `-v`, `--version`, `version` | Print CLI and running daemon version |
| `daemon` | Start the background daemon |
| `reload` | Reload `~/.config/hypr-canvas/config` and push plugin settings live |
| `look <dir>` | Focus nearest floating window in `<dir>` and center on it (wraps around) |
| `pan <dir> [px]` / `pan-smooth <dx> <dy>` | Step pan or smooth continuous pan with glide |
| `move <dir>` | Move focused window; pushes canvas past screen edges |
| `center` / `home` / `back` / `fit` | Center active window, return to `(0,0)`, previous camera, or frame all windows |
| `camera <x> <y>` | Jump camera to an absolute canvas offset |
| `snap` | Align focused window to nearby neighbours (or grid) |
| `tidy row\|column\|grid\|pack` | Arrange visible windows as row, column, grid, or compact shelf pack |
| `distribute h\|v` | Evenly space visible windows horizontally or vertically |
| `zoom in\|out\|set <f>\|reset` / `zoom-by <ratio>` | Step, absolute, reset, or continuous ratio zoom |
| `drag-start pan\|edge` / `drag-end` | Start/stop desktop pan drag or window edge-scroll drag |
| `status` / `state` / `quit` | One-line status, JSON snapshot, or stop the daemon |

---

## Widgets, Bars & Integrations

![hypr-canvas overlays preview](assets/preview.svg)

Every camera or guide update writes a single-line JSON file to **`$XDG_RUNTIME_DIR/hypr-canvas.state`**:

```json
{
  "ws": 1,
  "zoom": 0.8,
  "offset": [120, -40],
  "viewport": { "x": 22, "y": -175, "w": 2298, "h": 1350 },
  "windows": [{ "addr": "0x55a1", "x": 160, "y": 96, "w": 900, "h": 600 }],
  "guides": [{ "axis": "v", "pos": 160, "start": 96, "end": 696 }]
}
```

Watch that file (`inotify` / `FileView`) instead of polling `hypr-canvas`.

### 1. Quickshell overlays (drop-in examples)
Standalone, zero-dependency QML widgets live in [`examples/quickshell/`](examples/quickshell/README.md):
- [`CanvasDots.qml`](examples/quickshell/CanvasDots.qml): two-layer parallax backdrop (`dots`, `crosses`, or `lines`) that adapts to zoom.
- [`CanvasMap.qml`](examples/quickshell/CanvasMap.qml): clickable minimap that fades in while moving and jumps the camera where you click.
- [`CanvasGuides.qml`](examples/quickshell/CanvasGuides.qml): input-transparent live alignment guides shown while dragging windows.

### 2. Waybar custom module example

```jsonc
"custom/canvas": {
  "exec": "hypr-canvas state | jq -rc '{text: ((.zoom * 100 | round | tostring) + \"%\"), tooltip: (\"offset: \" + (.offset | join(\",\")) + \" | windows: \" + (.windows | length | tostring))}'",
  "return-type": "json",
  "interval": 2,
  "on-click": "hypr-canvas fit",
  "on-click-right": "hypr-canvas home && hypr-canvas zoom reset",
  "on-scroll-up": "hypr-canvas zoom in",
  "on-scroll-down": "hypr-canvas zoom out"
}
```

### 3. Shell script / launcher snippets

```bash
# Jump to origin and reset zoom
hypr-canvas home && hypr-canvas zoom reset

# Tidy visible windows into a compact pack, then frame them all
hypr-canvas tidy pack && hypr-canvas fit

# Save and restore a camera bookmark in a script
read -r x y < <(jq -r '"\(.offset[0]) \(.offset[1])"' "$XDG_RUNTIME_DIR/hypr-canvas.state")
hypr-canvas camera "$x" "$y"
```

---

## Updating Hyprland

The C++ plugin matches the exact Hyprland build hash. After a Hyprland update, log out and back in, then run:

```bash
hyprpm update           # or: make plugin install-plugin
```

---

## Contributing

Contributions, bug reports, and ideas are welcome!

### Project layout
- `src/daemon/` — daemon core (`mod.rs`), command handlers (`commands.rs`), and per-frame motion loops (`motion.rs`)
- `src/` — pure logic modules (`align.rs`, `canvas.rs`, `config.rs`, `control.rs`, `ipc.rs`, `nav.rs`, `state.rs`, `zoom.rs`)
- `plugin/` — Hyprland C++ plugin (`main.cpp`, `render.cpp`, `input.cpp`, `state.hpp`)
- `examples/` — Hyprland Lua config, daemon config presets, and Quickshell overlays

### Local workflow
```bash
make check              # run all Rust unit + IPC integration tests
make build              # build release daemon
make plugin             # build hypr-canvas.so against installed Hyprland headers
```

1. Keep pure logic (`align`, `canvas`, `config`, `zoom`) testable without a running compositor and add unit tests for new behavior.
2. Follow [Conventional Commits](https://www.conventionalcommits.org/) (`feat(daemon): ...`, `fix(plugin): ...`, `docs: ...`).
3. Open a Pull Request describing what changed and how you tested it.

See [CHANGELOG.md](CHANGELOG.md) for release history.

## License

MIT
