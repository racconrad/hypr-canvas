use crate::config::Config;
use crate::control::{self, Cmd};
use crate::daemon::Daemon;
use crate::ipc::Hypr;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_millis(12);

struct SocketGuard(std::path::PathBuf);

impl Drop for SocketGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn serve_one(daemon: &mut Daemon, listener: &std::os::unix::net::UnixListener) -> bool {
    let Ok((mut stream, _)) = listener.accept() else { return true };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let mut line = String::new();
    let _ = stream.read_to_string(&mut line);
    let (reply, keep_running) = match control::parse(&line) {
        Ok(Cmd::Quit) => ("bye".to_string(), false),
        Ok(cmd) => (daemon.handle(cmd).unwrap_or_else(|e| {
            if e.kind() == io::ErrorKind::Unsupported { e.to_string() } else { format!("error: {e}") }
        }), true),
        Err(e) => (format!("error: {e}"), true),
    };
    let _ = stream.write_all(reply.as_bytes());
    keep_running
}

fn poll(fds: &mut [libc::pollfd], timeout_ms: i32) -> io::Result<()> {
    loop {
        // SAFETY: `fds` is a valid slice of pollfd for the whole call.
        let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout_ms) };
        if n >= 0 {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

pub fn run() -> io::Result<()> {
    let hypr = Hypr::from_env()?;
    let path = control::socket_path();
    let listener = control::listen(&path)?;
    let _guard = SocketGuard(path);
    let mut events = hypr.events()?;
    let mut daemon = Daemon::new(hypr, Config::load());
    daemon.sync_plugin_config();
    let (mut pending, mut chunk) = (String::new(), [0u8; 4096]);
    let mut last_tick = Instant::now();
    let mut last_error = String::new();
    let mut report = |e: io::Error| {
        let msg = e.to_string();
        if msg != last_error {
            eprintln!("hypr-canvas: {msg}");
            last_error = msg;
        }
    };

    loop {
        let wait = if daemon.animating() { FRAME.saturating_sub(last_tick.elapsed()).as_millis() as i32 } else { -1 };
        let mut fds = [
            libc::pollfd { fd: events.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: listener.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        poll(&mut fds, wait)?;

        if fds[0].revents != 0 {
            match events.read(&mut chunk) {
                Ok(0) | Err(_) => return Ok(()), // Hyprland went away
                Ok(n) => pending.push_str(&String::from_utf8_lossy(&chunk[..n])),
            }
            while let Some(end) = pending.find('\n') {
                if let Err(e) = daemon.on_event(&pending[..end]) {
                    report(e);
                }
                pending.drain(..=end);
            }
            if pending.len() > 65536 {
                pending.clear();
            }
        }
        if fds[1].revents & libc::POLLIN != 0 && !serve_one(&mut daemon, &listener) {
            return Ok(());
        }
        if daemon.animating() && last_tick.elapsed() >= FRAME {
            last_tick = Instant::now();
            if let Err(e) = daemon.tick() {
                report(e);
            }
        }
    }
}
