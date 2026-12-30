# Quickshell overlay examples for hypr-canvas

Drop-in standalone components that watch `$XDG_RUNTIME_DIR/hypr-canvas.state` with zero polling:

- [`CanvasDots.qml`](CanvasDots.qml): two-layer parallax backdrop grid (`dots`, `crosses`, or `lines`) that scales cleanly as you zoom.
- [`CanvasMap.qml`](CanvasMap.qml): clickable minimap that fades in while moving and jumps the camera where you click.
- [`CanvasGuides.qml`](CanvasGuides.qml): input-transparent alignment guides shown while dragging a window near its neighbours.

## Usage in `shell.qml`

```qml
import QtQuick
import Quickshell

ShellRoot {
  CanvasDots {}
  CanvasMap {}
  CanvasGuides {}
}
```
