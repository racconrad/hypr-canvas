//! The control socket: the CLI sends one line, the daemon answers with one line.

use crate::align::{Axis, Tidy};
use crate::nav::Dir;
use crate::zoom::Action;
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum DragMode {
    Pan,  // drag the empty desktop: every window follows the cursor
    Edge, // drag a window: at a screen edge the others are pushed the other way
}

#[derive(Debug, PartialEq)]
pub enum Cmd {
    Pan(Dir, Option<i32>),
    PanSmooth(i32, i32),
    Look(Dir),
    Move(Dir),
    Center,
    Snap,
    Tidy(Tidy),
    Distribute(Axis),
    Fit,
    Home,
    Zoom(Action),
    ZoomBy(f64),
    Back,
    Camera(i32, i32),
    DragStart(DragMode),
    DragEnd,
    Reload,
    Version,
    Status,
    State,
    Quit,
}

pub fn parse(line: &str) -> Result<Cmd, String> {
    let mut words = line.split_whitespace();
    let name = words.next().ok_or("empty command")?;
    let arg = words.next();
    let dir = || arg.and_then(Dir::parse).ok_or_else(|| format!("{name} needs left|right|up|down"));
    match name {
        "pan" => Ok(Cmd::Pan(dir()?, words.next().and_then(|p| p.parse().ok()))),
        "pan-smooth" => {
            let n = |w: Option<&str>| w.and_then(|v| v.parse::<i32>().ok());
            n(arg).zip(n(words.next())).map(|(x, y)| Cmd::PanSmooth(x, y)).ok_or_else(|| "pan-smooth needs <dx> <dy>".into())
        }
        "look" => Ok(Cmd::Look(dir()?)),
        "move" => Ok(Cmd::Move(dir()?)),
        "center" => Ok(Cmd::Center),
        "snap" => Ok(Cmd::Snap),
        "tidy" => match arg {
            Some("row") => Ok(Cmd::Tidy(Tidy::Row)),
            Some("column") => Ok(Cmd::Tidy(Tidy::Column)),
            Some("grid") => Ok(Cmd::Tidy(Tidy::Grid)),
            Some("pack") => Ok(Cmd::Tidy(Tidy::Pack)),
            _ => Err("tidy needs row|column|grid|pack".into()),
        },
        "distribute" => match arg {
            Some("h") | Some("horizontal") => Ok(Cmd::Distribute(Axis::Horizontal)),
            Some("v") | Some("vertical") => Ok(Cmd::Distribute(Axis::Vertical)),
            _ => Err("distribute needs h|v".into()),
        },
        "fit" => Ok(Cmd::Fit),
        "zoom" => match (arg, words.next(), words.next()) {
            (Some("in"), None, None) => Ok(Cmd::Zoom(Action::In)),
            (Some("out"), None, None) => Ok(Cmd::Zoom(Action::Out)),
            (Some("reset"), None, None) => Ok(Cmd::Zoom(Action::Reset)),
            (Some("set"), Some(value), None) => value.parse::<f64>().ok().filter(|s| s.is_finite())
                .map(|s| Cmd::Zoom(Action::Set(s))).ok_or_else(|| "zoom set needs a finite factor".into()),
            _ => Err("zoom needs in|out|set <factor>|reset".into()),
        },
        "zoom-by" => arg
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|r| r.is_finite() && *r > 0.1 && *r < 10.0)
            .map(Cmd::ZoomBy)
            .ok_or_else(|| "zoom-by needs a positive ratio".into()),
        "home" => Ok(Cmd::Home),
        "back" => Ok(Cmd::Back),
        "camera" => {
            let n = |w: Option<&str>| w.and_then(|v| v.parse::<i32>().ok());
            n(arg).zip(n(words.next())).map(|(x, y)| Cmd::Camera(x, y)).ok_or_else(|| "camera needs <x> <y>".into())
        }
        "drag-start" => match arg {
            Some("pan") => Ok(Cmd::DragStart(DragMode::Pan)),
            Some("edge") => Ok(Cmd::DragStart(DragMode::Edge)),
            _ => Err("drag-start needs pan|edge".into()),
        },
        "drag-end" => Ok(Cmd::DragEnd),
        "reload" => Ok(Cmd::Reload),
        "version" => Ok(Cmd::Version),
        "status" => Ok(Cmd::Status),
        "state" => Ok(Cmd::State),
        "quit" => Ok(Cmd::Quit),
        other => Err(format!("unknown command '{other}'")),
    }
}

pub fn socket_path() -> PathBuf {
    PathBuf::from(std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into())).join("hypr-canvas.sock")
}

/// Binds the control socket; fails if another daemon already answers on it.
pub fn listen(path: &PathBuf) -> io::Result<UnixListener> {
    if UnixStream::connect(path).is_ok() {
        return Err(io::Error::new(io::ErrorKind::AddrInUse, "hypr-canvas is already running"));
    }
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

pub fn send(line: &str) -> io::Result<String> {
    let mut s = UnixStream::connect(socket_path())?;
    s.set_read_timeout(Some(Duration::from_secs(3)))?;
    s.write_all(line.as_bytes())?;
    s.shutdown(std::net::Shutdown::Write)?;
    let mut reply = String::new();
    s.read_to_string(&mut reply)?;
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_commands() {
        assert_eq!(parse("pan left 120"), Ok(Cmd::Pan(Dir::Left, Some(120))));
        assert_eq!(parse("pan up"), Ok(Cmd::Pan(Dir::Up, None)));
        assert_eq!(parse("look r\n"), Ok(Cmd::Look(Dir::Right)));
        assert_eq!(parse("drag-start edge"), Ok(Cmd::DragStart(DragMode::Edge)));
        assert!(parse("pan sideways").is_err());
        assert!(parse("").is_err());
        assert!(parse("explode").is_err());
        assert_eq!(parse("state"), Ok(Cmd::State));
        assert_eq!(parse("snap"), Ok(Cmd::Snap));
        assert_eq!(parse("tidy grid"), Ok(Cmd::Tidy(Tidy::Grid)));
        assert!(parse("tidy").is_err() && parse("tidy diagonal").is_err());
        assert_eq!(parse("camera -40 300"), Ok(Cmd::Camera(-40, 300)));
        assert!(parse("camera 1").is_err() && parse("camera a b").is_err());
        assert_eq!(parse("zoom set 0.5"), Ok(Cmd::Zoom(Action::Set(0.5))));
        for invalid in ["zoom", "zoom reset extra", "zoom set NaN", "zoom set inf", "zoom set"] {
            assert!(parse(invalid).is_err());
        }
    }
}
