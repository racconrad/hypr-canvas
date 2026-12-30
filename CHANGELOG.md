# Changelog

All notable changes to `hypr-canvas` are documented here.

## [1.2.0] - 2026-12-30

### Added
- **Continuous drag & glide motion**: `hl.plugin.canvas.warp(addr, x, y, ...)` in the C++ plugin moves floating windows 1:1 without restarting Hyprland's spring animation on every frame.
- **Inertia & continuous edge auto-scroll**: releasing a canvas pan coasts smoothly to a stop (`inertia`), and holding a dragged window against a monitor edge keeps pushing the canvas (`edge_speed`).
- **Native touchpad support in `hypr-canvas.so`** via Hyprland's `EventBus` (zero process forks):
  - 4-finger swipe (or `Super` + 3-finger swipe): continuous 2-axis pan with inertia.
  - `Super + Alt` + 2-finger scroll: continuous 2-axis pan.
  - `Super` + pinch (2 or 3 fingers): 1:1 continuous zoom towards the cursor (`zoom-by`).
  - `Super + Ctrl` + 2-finger vertical scroll: continuous zoom towards the cursor.
- **Lockstep cursor-centered zoom & customizable transitions**: `anim_mode` (`smooth` | `instant`), `anim_curve` (`quint` | `cubic` | `smooth`), `zoom_ms`, `camera_ms`, and `zoom_cursor`.
- **Advanced alignment & auto-arrange**:
  - `auto_snap` on window drag release (deferred 30 ms so Hyprland finishes `dragEnd()` cleanly).
  - `tidy pack` (compact shelf-packing without gaps or overlaps).
  - `distribute h|v` (evenly space visible windows along an axis).
  - `fit` (frame all workspace windows with automatic camera offset and zoom).
  - Live alignment smart guides exported in `hypr-canvas.state` (`guides` array).
- **CLI & runtime ergonomics**:
  - `hypr-canvas -v` / `-V` / `--version` (prints both CLI and running daemon version).
  - `hypr-canvas version` and `version=` field in `hypr-canvas status`.
  - `hypr-canvas reload` to reload `~/.config/hypr-canvas/config` live.
  - `hypr-canvas pan-smooth <dx> <dy>` for smooth scroll/touchpad panning.
- **Full live configurability**:
  - `hl.plugin.canvas.config(...)` syncs `zoom_ms` and all touchpad parameters (`touchpad_speed`, `touchpad_zoom`, `touchpad_invert`, `touchpad_pinch`, `touchpad_swipe_fingers`) from `~/.config/hypr-canvas/config` on startup and `hypr-canvas reload`.
  - Configurable `follow_threshold` (% visible before hover-follow triggers) and `fit_pad` (px padding on `fit`).
- **Real Hyprland recording & standalone Quickshell examples**: `assets/demo.gif`, `assets/preview.svg`, and drop-in `examples/quickshell/` overlays (`CanvasDots.qml`, `CanvasMap.qml`, `CanvasGuides.qml`) with all colors and margins exposed as properties.

### Changed
- Split `src/daemon.rs` into modular `src/daemon/{mod,commands,motion}.rs` and `plugin/main.cpp` into `plugin/{state.hpp,main.cpp,render.cpp,input.cpp}`.
- Widened explicit `snap` search radius (`max(snap * 4, 96)` px), enabled cross-row/column edge alignment, and clamped `tidy` output inside the visible viewport.
- Improved window hover auto-follow (`follow`) to trigger whenever more than 15% of a focused window lies outside the viewport.

### Fixed
- Eliminated stuck window/canvas drags when releasing mouse buttons while holding `Super` or releasing modifiers out of order (`drag_watch` physical button release listener in `hypr-canvas.so`).
- Fixed sideways jump during cursor-centered zoom by synchronizing `warp` and `zoom(..., true)` frame-by-frame.

## [1.1.0] - 2026-12-16

### Added
- `snap`, `tidy row|column|grid`, `camera <x> <y>`, and `state` JSON snapshot published to `$XDG_RUNTIME_DIR/hypr-canvas.state`.
- Per-workspace zoom plugin (`hypr-canvas.so`) with pointer hit-testing and damage scaling.
