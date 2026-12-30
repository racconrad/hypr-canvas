pragma ComponentBehavior: Bound
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

// Standalone input-transparent smart alignment guides for hypr-canvas.
// Draws live edge/center guides whenever hypr-canvas publishes `guides` during a window drag.
PanelWindow {
  id: root

  property color guideColor: "#7c8aff"
  property var guides: []
  property var offset: [0, 0]
  property real zoom: 1

  function apply(text) {
    let s;
    try { s = JSON.parse(text); } catch (_) { return; }
    offset = s.offset ?? [0, 0];
    zoom = s.zoom ?? 1;
    guides = Array.isArray(s.guides) ? s.guides : [];
  }

  function mapX(wx) { const cx = width / 2; return (wx - offset[0] - cx) * zoom + cx; }
  function mapY(wy) { const cy = height / 2; return (wy - offset[1] - cy) * zoom + cy; }

  FileView {
    path: Quickshell.env("XDG_RUNTIME_DIR") + "/hypr-canvas.state"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.apply(text())
  }

  visible: guides.length > 0
  anchors { top: true; bottom: true; left: true; right: true }
  color: "transparent"
  exclusionMode: ExclusionMode.Ignore
  WlrLayershell.layer: WlrLayer.Overlay
  WlrLayershell.namespace: "hypr-canvas-guides"
  WlrLayershell.keyboardFocus: WlrKeyboardFocus.None
  mask: Region {}

  Repeater {
    model: root.guides
    Item {
      required property var modelData
      readonly property bool vertical: modelData.axis === "v"
      readonly property real p: vertical ? root.mapX(modelData.pos) : root.mapY(modelData.pos)
      readonly property real a: vertical ? root.mapY(modelData.start) : root.mapX(modelData.start)
      readonly property real b: vertical ? root.mapY(modelData.end) : root.mapX(modelData.end)
      x: vertical ? Math.round(p) - 1 : Math.round(a)
      y: vertical ? Math.round(a) : Math.round(p) - 1
      width: vertical ? 2 : Math.max(2, Math.round(b - a))
      height: vertical ? Math.max(2, Math.round(b - a)) : 2

      Rectangle {
        anchors.fill: parent
        color: root.guideColor
        opacity: 0.85
        radius: 1
      }
    }
  }
}
