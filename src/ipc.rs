//! Hyprland command socket client. One short connection per request, no process forks.

use crate::json::{self, Json};
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(2);

pub struct Hypr {
    dir: PathBuf,
}

impl Hypr {
    pub fn from_env() -> io::Result<Self> {
        let get = |k: &str| std::env::var(k).map_err(|_| io::Error::new(io::ErrorKind::NotFound, format!("{k} is not set")));
        Ok(Self::at(PathBuf::from(get("XDG_RUNTIME_DIR")?).join("hypr").join(get("HYPRLAND_INSTANCE_SIGNATURE")?)))
    }

    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn request(&self, payload: &str) -> io::Result<String> {
        let mut s = UnixStream::connect(self.dir.join(".socket.sock"))?;
        s.set_read_timeout(Some(TIMEOUT))?;
        s.set_write_timeout(Some(TIMEOUT))?;
        s.write_all(payload.as_bytes())?;
        let mut out = Vec::new();
        s.read_to_end(&mut out)?;
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    /// Read-only query: "clients", "monitors", "activewindow", "cursorpos".
    pub fn json(&self, what: &str) -> io::Result<Json> {
        let text = self.request(&format!("j/{what}"))?;
        json::parse(&text).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, format!("bad reply to {what}")))
    }

    /// All expressions in one request, so Hyprland starts their animations in the same frame.
    pub fn batch(&self, exprs: &[String]) -> io::Result<()> {
        if exprs.is_empty() {
            return Ok(());
        }
        let mut payload = String::from("[[BATCH]]");
        for (i, e) in exprs.iter().enumerate() {
            if i > 0 {
                payload.push(';');
            }
            payload.push_str("/dispatch ");
            payload.push_str(e);
        }
        let reply = self.request(&payload)?;
        check_batch(exprs, &reply)
    }

    pub fn events(&self) -> io::Result<UnixStream> {
        UnixStream::connect(self.dir.join(".socket2.sock"))
    }
}

const ZOOM_CALL: &str = "hl.plugin.canvas.zoom";
const WARP_CALL: &str = "hl.plugin.canvas.warp";

fn check_batch(exprs: &[String], reply: &str) -> io::Result<()> {
    let mut replies = reply.trim().split("\n\n\n");
    for expr in exprs {
        let result = replies.next().unwrap_or("").trim();
        if result == "ok" { continue; }
        let reason = result.to_ascii_lowercase();
        if expr.contains(ZOOM_CALL) && reason.contains("attempt to index") {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "zoom: plugin canvas not loaded"));
        }
        if expr.contains(WARP_CALL) && reason.contains("attempt to index") {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "warp: plugin canvas not loaded"));
        }
        return Err(io::Error::other(result.lines().next().unwrap_or("missing dispatch reply").to_string()));
    }
    Ok(())
}

/// Window addresses come from Hyprland, but they end up inside a Lua expression: keep them to hex.
fn safe(addr: &str) -> &str {
    if addr.starts_with("0x") && addr[2..].bytes().all(|b| b.is_ascii_hexdigit()) { addr } else { "0x0" }
}

pub fn move_expr(addr: &str, x: i32, y: i32) -> String {
    format!(r#"hl.dsp.window.move({{ window = "address:{}", x = {x}, y = {y}, relative = false }})"#, safe(addr))
}

/// Immediate batch warp through the plugin (skips Hyprland spring animation during continuous drag/glide).
pub fn warp_expr(moves: &[(String, i32, i32)]) -> String {
    let mut s = format!("function() {WARP_CALL}(");
    for (i, (addr, x, y)) in moves.iter().enumerate() {
        if i > 0 { s.push(','); }
        s.push_str(&format!(r#""{}",{x},{y}"#, safe(addr)));
    }
    s.push_str(") end");
    s
}

/// Plugin functions live under hl.plugin; /dispatch only accepts a dispatcher or a Lua function.
pub fn zoom_expr(factor: f64, cx: i32, cy: i32) -> String {
    format!("function() {ZOOM_CALL}({factor}, {cx}, {cy}) end")
}

/// Immediate zoom step (no plugin-side easing) used when the daemon animates zoom + pan in lockstep.
pub fn zoom_instant_expr(factor: f64, cx: i32, cy: i32) -> String {
    format!("function() {ZOOM_CALL}({factor}, {cx}, {cy}, true) end")
}

/// Tells the plugin whether to emit `drag-end` on the next physical mouse button release.
pub fn drag_watch_expr(on: bool) -> String {
    format!("function() hl.plugin.canvas.drag_watch({on}) end")
}

/// Pushes configurable zoom animation and touchpad parameters into the C++ plugin.
pub fn plugin_config_expr(zoom_ms: u32, tp_speed: f64, tp_zoom: f64, tp_invert: bool, tp_pinch: bool, tp_fingers: i32) -> String {
    let zoom_sens = 0.008 * tp_zoom;
    format!("function() hl.plugin.canvas.config({zoom_ms}, {tp_speed}, {zoom_sens}, {tp_invert}, {tp_pinch}, {tp_fingers}) end")
}

pub fn focus_expr(addr: &str) -> String {
    format!(r#"hl.dsp.focus({{ window = "address:{}" }})"#, safe(addr))
}

pub fn focus_direction_expr(dir: &str) -> String {
    format!(r#"hl.dsp.focus({{ direction = "{dir}" }})"#)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_failure_is_attributed_to_its_own_batch_entry() {
        let batch = [move_expr("0x1", 0, 0), zoom_expr(1.0, 100, 100)];
        assert_eq!(check_batch(&batch, "ok\n\n\nattempt to index a nil value (field 'canvas')").unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(check_batch(&batch, "attempt to index a nil value\n\n\nok").unwrap_err().to_string(), "attempt to index a nil value");
        assert!(check_batch(&batch, "ok").is_err());
    }

    #[test]
    fn expressions_never_carry_non_hex_addresses() {
        assert!(move_expr("0xabc", 1, -2).contains(r#"address:0xabc", x = 1, y = -2"#));
        assert!(focus_expr("0x1\"}); os.exit()--").contains("address:0x0"));
    }
}
