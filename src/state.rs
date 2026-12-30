//! One-line JSON snapshot of the camera. `state` prints it and camera changes write it to a file,
//! so a bar or overlay can follow the canvas by watching the file instead of polling the daemon.

use crate::align::{Axis, Guide};
use crate::model::Rect;
use std::path::PathBuf;

/// `viewport`, `windows` and `guides` are in canvas coordinates; `zoom` is 1.0 without the plugin.
pub fn json(
    ws: i64,
    zoom: f64,
    offset: (i32, i32),
    viewport: Rect,
    windows: &[(String, Rect)],
    guides: &[Guide],
) -> String {
    let rect = |r: &Rect| format!("\"x\":{},\"y\":{},\"w\":{},\"h\":{}", r.x, r.y, r.w, r.h);
    let list: Vec<String> = windows.iter().map(|(a, r)| format!("{{\"addr\":\"{a}\",{}}}", rect(r))).collect();
    let guide_list: Vec<String> = guides
        .iter()
        .map(|g| {
            let axis = match g.axis { Axis::Horizontal => "h", Axis::Vertical => "v" };
            format!("{{\"axis\":\"{axis}\",\"pos\":{},\"start\":{},\"end\":{}}}", g.pos, g.start, g.end)
        })
        .collect();
    format!(
        "{{\"ws\":{ws},\"zoom\":{zoom},\"offset\":[{},{}],\"viewport\":{{{}}},\"windows\":[{}],\"guides\":[{}]}}",
        offset.0, offset.1, rect(&viewport), list.join(","), guide_list.join(",")
    )
}

pub fn path() -> PathBuf {
    PathBuf::from(std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into())).join("hypr-canvas.state")
}

/// Best effort: a missing runtime dir must never break a camera move.
pub fn publish(text: &str) {
    let _ = std::fs::write(path(), text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    #[test]
    fn snapshot_is_valid_json_with_every_field() {
        let wins = vec![("0xa".to_string(), Rect::new(10, -20, 400, 300))];
        let guides = vec![Guide { axis: Axis::Vertical, pos: 10, start: -20, end: 280 }];
        let j = parse(&json(2, 0.64, (503, 334), Rect::new(-100, 0, 3000, 1700), &wins, &guides)).expect("valid json");
        assert_eq!(j.get("ws").and_then(|v| v.int()), Some(2));
        assert_eq!(j.get("viewport").and_then(|v| v.get("w")).and_then(|v| v.int()), Some(3000));
        let w = &j.get("windows").unwrap().arr()[0];
        assert_eq!((w.get("addr").and_then(|v| v.str()), w.get("y").and_then(|v| v.int())), (Some("0xa"), Some(-20)));
        assert_eq!(j.get("guides").unwrap().arr().len(), 1);
    }

    #[test]
    fn no_windows_is_an_empty_array() {
        assert!(json(1, 1.0, (0, 0), Rect::new(0, 0, 1, 1), &[], &[]).ends_with("\"guides\":[]}"));
    }
}
