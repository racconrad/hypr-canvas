pragma ComponentBehavior: Bound
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Hyprland
import Quickshell.Wayland

// Standalone interactive minimap for hypr-canvas.
// Appears while the camera moves, fades out after 1.6s, and lets you click anywhere to jump there.
PanelWindow {
  id: root

  property int mapW: 184
  property int mapH: 96
  property int pad: 10
  property bool alwaysShow: false
  property color bgColor: "#161b22"
  property color accentColor: "#7c8aff"
  property color windowColor: "#30363d"
  property color windowBorderColor: "#484f58"
  property color textColor: "#8b949e"
  property color viewportColor: "#38bdf8"
  property color borderColor: "#30363d"
  property int hideDelayMs: 1600
  property int marginBottom: 18
  property int marginRight: 18

  property var windows: []
  property var viewport: ({ x: 0, y: 0, w: 1, h: 1 })
  property real zoom: 1
  property var offset: [0, 0]
  property bool shown: false

  readonly property bool up: alwaysShow || shown
  readonly property var home: ({ x: 0, y: 0, w: viewport.w * zoom, h: viewport.h * zoom })
  readonly property string active: Hyprland.activeToplevel ? "0x" + Hyprland.activeToplevel.address : ""

  readonly property var bounds: {
    let x1 = Math.min(home.x, viewport.x), y1 = Math.min(home.y, viewport.y);
    let x2 = Math.max(home.x + home.w, viewport.x + viewport.w);
    let y2 = Math.max(home.y + home.h, viewport.y + viewport.h);
    for (const w of windows) {
      x1 = Math.min(x1, w.x); y1 = Math.min(y1, w.y);
      x2 = Math.max(x2, w.x + w.w); y2 = Math.max(y2, w.y + w.h);
    }
    return { x: x1, y: y1, w: Math.max(1, x2 - x1), h: Math.max(1, y2 - y1) };
  }
  readonly property real scaleK: Math.min((mapW - 2 * pad) / bounds.w, (mapH - 2 * pad) / bounds.h)
  readonly property real originX: (mapW - bounds.w * scaleK) / 2 - bounds.x * scaleK
  readonly property real originY: (mapH - bounds.h * scaleK) / 2 - bounds.y * scaleK

  function apply(text) {
    let s;
    try { s = JSON.parse(text); } catch (_) { return; }
    windows = s.windows ?? [];
    viewport = s.viewport ?? ({ x: 0, y: 0, w: 1, h: 1 });
    zoom = s.zoom ?? 1;
    offset = s.offset ?? [0, 0];
    shown = true;
    if (!alwaysShow) hideTimer.restart();
  }

  FileView {
    path: Quickshell.env("XDG_RUNTIME_DIR") + "/hypr-canvas.state"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.apply(text())
  }

  Timer { id: hideTimer; interval: root.hideDelayMs; onTriggered: if (hover.hovered) restart(); else root.shown = false }

  visible: up || card.opacity > 0
  anchors { bottom: true; right: true }
  margins { bottom: root.marginBottom; right: root.marginRight }
  implicitWidth: mapW
  implicitHeight: mapH
  color: "transparent"
  exclusionMode: ExclusionMode.Ignore
  WlrLayershell.layer: WlrLayer.Overlay
  WlrLayershell.namespace: "hypr-canvas-map"
  WlrLayershell.keyboardFocus: WlrKeyboardFocus.None
  mask: Region { item: card }

  Rectangle {
    id: card
    anchors.fill: parent
    radius: 12
    color: root.bgColor
    border.width: 1.5
    border.color: root.borderColor
    opacity: root.up ? 0.95 : 0
    clip: true

    HoverHandler { id: hover }
    TapHandler {
      cursorShape: Qt.PointingHandCursor
      onTapped: point => {
        const cx = (point.position.x - root.originX) / root.scaleK;
        const cy = (point.position.y - root.originY) / root.scaleK;
        const x = Math.round(root.offset[0] + cx - (root.viewport.x + root.viewport.w / 2));
        const y = Math.round(root.offset[1] + cy - (root.viewport.y + root.viewport.h / 2));
        Quickshell.execDetached([Quickshell.env("HOME") + "/.local/bin/hypr-canvas", "camera", String(x), String(y)]);
      }
    }

    Behavior on opacity { NumberAnimation { duration: 180 } }

    Repeater {
      model: root.windows
      Rectangle {
        required property var modelData
        x: root.originX + modelData.x * root.scaleK
        y: root.originY + modelData.y * root.scaleK
        width: Math.max(2, modelData.w * root.scaleK)
        height: Math.max(2, modelData.h * root.scaleK)
        radius: 2
        color: modelData.addr === root.active ? root.accentColor : root.windowColor
        border.width: 1
        border.color: root.windowBorderColor
      }
    }

    Rectangle {
      x: root.originX + root.viewport.x * root.scaleK
      y: root.originY + root.viewport.y * root.scaleK
      width: root.viewport.w * root.scaleK
      height: root.viewport.h * root.scaleK
      color: Qt.rgba(root.viewportColor.r, root.viewportColor.g, root.viewportColor.b, 0.14)
      border.width: 1.8
      border.color: root.viewportColor
      radius: 3
      Behavior on x { NumberAnimation { duration: 70 } }
      Behavior on y { NumberAnimation { duration: 70 } }
    }

    Text {
      anchors { left: parent.left; bottom: parent.bottom; margins: 6 }
      text: Math.round(root.zoom * 100) + "%"
      font.family: "monospace"
      font.pixelSize: 10
      color: root.textColor
    }
  }
}
