import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

// Standalone parallax dot/cross/line grid backdrop for hypr-canvas.
// Watches $XDG_RUNTIME_DIR/hypr-canvas.state and moves at two depths so panning and zooming read as space.
PanelWindow {
  id: root

  // Customize appearance here: "dots", "crosses", or "lines".
  property string style: "dots"
  property int cell: 64
  property real weight: 2
  property color markColor: "#94a3b8"
  property real strength: 0.9

  property real camX: 0
  property real camY: 0
  property real zoom: 1

  // Spacing doubles as zoom halves so on-screen spacing stays between 75% and 150% of `cell`.
  readonly property real level: Math.ceil(Math.log(cell * 0.75 / (cell * root.zoom)) / Math.LN2)
  readonly property real gridScale: root.zoom * Math.pow(2, root.level)

  function apply(text) {
    let s;
    try { s = JSON.parse(text); } catch (_) { return; }
    camX = s.offset[0];
    camY = s.offset[1];
    zoom = s.zoom;
  }

  FileView {
    path: Quickshell.env("XDG_RUNTIME_DIR") + "/hypr-canvas.state"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.apply(text())
  }

  Behavior on camX { NumberAnimation { duration: 90; easing.type: Easing.OutCubic } }
  Behavior on camY { NumberAnimation { duration: 90; easing.type: Easing.OutCubic } }
  Behavior on zoom { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }

  anchors { top: true; bottom: true; left: true; right: true }
  color: "transparent"
  exclusionMode: ExclusionMode.Ignore
  WlrLayershell.layer: WlrLayer.Bottom
  WlrLayershell.namespace: "hypr-canvas-dots"
  WlrLayershell.keyboardFocus: WlrKeyboardFocus.None
  mask: Region {}

  component Grid: Image {
    property real depth: 0.5
    property real radius: 1.5
    property real alpha: 0.3
    property real phase: 0

    readonly property string rgb: "rgb(" + Math.round(root.markColor.r * 255) + "," + Math.round(root.markColor.g * 255) + "," + Math.round(root.markColor.b * 255) + ")"
    readonly property string mark: {
      const c = root.cell / 2, w = radius * root.weight, arm = root.cell / 8;
      if (root.style === "lines")
        return "<path d='M0 " + c + "H" + root.cell + "M" + c + " 0V" + root.cell + "' stroke='" + rgb + "' stroke-width='" + w / 2 + "'/>";
      if (root.style === "crosses")
        return "<path d='M" + (c - arm) + " " + c + "H" + (c + arm) + "M" + c + " " + (c - arm) + "V" + (c + arm) + "' stroke='" + rgb + "' stroke-width='" + w / 2 + "' stroke-linecap='round'/>";
      return "<circle cx='" + c + "' cy='" + c + "' r='" + radius * root.weight / 2 + "' fill='" + rgb + "'/>";
    }

    source: "data:image/svg+xml;utf8," + encodeURIComponent("<svg xmlns='http://www.w3.org/2000/svg' width='" + root.cell + "' height='" + root.cell + "' opacity='" + alpha * root.strength + "'>" + mark + "</svg>")
    sourceSize: Qt.size(root.cell, root.cell)
    fillMode: Image.Tile
    smooth: true
    transformOrigin: Item.TopLeft
    scale: root.gridScale
    width: Math.ceil((root.width + 192) / 0.75 / root.cell) * root.cell
    height: Math.ceil((root.height + 192) / 0.75 / root.cell) * root.cell

    readonly property real step: root.cell * root.gridScale
    function wrap(shift) { return -(((shift % step) + step) % step) - step; }
    x: wrap(root.camX * depth * root.zoom + phase * step)
    y: wrap(root.camY * depth * root.zoom + phase * step)
  }

  Grid { depth: 0.3; radius: 1.2; alpha: 0.22; phase: 0.5 }
  Grid { depth: 0.65; radius: 2.0; alpha: 0.38 }
}
