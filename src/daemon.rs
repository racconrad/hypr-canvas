//! Camera state and command, event, and gesture handling.

use crate::align::{self, Tidy};
use crate::canvas::Canvas;
use crate::config::Config;
use crate::control::{Cmd, DragMode};
use crate::ipc::{focus_direction_expr, focus_expr, move_expr, zoom_expr, Hypr};
use crate::model::{parse_clients, parse_view, Client, Rect, View};
use crate::nav::find_target;
use crate::state;
pub use crate::server::run;
use crate::zoom::Zoom;
use std::io;
use std::time::{Duration, Instant};

const DRAG_IDLE_LIMIT: Duration = Duration::from_secs(10);

struct Drag {
    mode: DragMode,
    last: (i32, i32),
    view: View,
    dragged: Option<String>,
    acc: (f64, f64),
    last_motion: Instant,
}

pub struct Daemon {
    hypr: Hypr,
    canvas: Canvas,
    cfg: Config,
    drag: Option<Drag>,
    applied_zoom: Option<(i64, (i32, i32), f64)>,
}

fn other(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Other, msg.to_string())
}

impl Daemon {
    pub fn new(hypr: Hypr, cfg: Config) -> Self {
        Self { hypr, canvas: Canvas::default(), cfg, drag: None, applied_zoom: None }
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    fn refresh(&mut self) -> io::Result<View> {
        let view = parse_view(&self.hypr.json("monitors")?).ok_or_else(|| other("no monitor"))?;
        self.canvas.sync(&parse_clients(&self.hypr.json("clients")?));
        Ok(view)
    }

    fn active(&self) -> io::Result<Option<Client>> {
        Ok(Client::from_json(&self.hypr.json("activewindow")?))
    }

    fn cursor(&self) -> io::Result<(i32, i32)> {
        let j = self.hypr.json("cursorpos")?;
        let n = |k: &str| j.get(k).and_then(|v| v.int()).map(|v| v as i32);
        n("x").zip(n("y")).ok_or_else(|| other("bad cursorpos"))
    }

    /// Puts the camera at `off` and sends every resulting window move, plus `extra`, as one batch.
    fn glide(&mut self, view: &View, off: (i32, i32), extra: Vec<String>, keep: Option<&str>) -> io::Result<()> {
        self.place(view, off, extra, keep, None)
    }

    fn place(&mut self, view: &View, off: (i32, i32), extra: Vec<String>, keep: Option<&str>, requested: Option<Zoom>) -> io::Result<()> {
        self.apply(view, off, extra, keep, requested)?;
        state::publish(&self.snapshot(view));
        Ok(())
    }

    fn snapshot(&self, view: &View) -> String {
        let zoom = self.canvas.zoom(view.ws);
        let off = self.canvas.offset(view.ws);
        let seen = zoom.viewport(view.rect, view.center);
        let mut windows = self.canvas.windows_on(view.ws);
        windows.sort_by(|a, b| a.0.cmp(&b.0));
        state::json(view.ws, zoom.0, off, Rect::new(seen.x + off.0, seen.y + off.1, seen.w, seen.h), &windows)
    }

    fn apply(&mut self, view: &View, off: (i32, i32), extra: Vec<String>, keep: Option<&str>, requested: Option<Zoom>) -> io::Result<()> {
        let zoom = requested.unwrap_or_else(|| self.canvas.zoom(view.ws));
        let state = (view.ws, view.center, zoom.0);
        let viewport = zoom.viewport(view.rect, view.center);
        let mut exprs: Vec<String> = self
            .canvas
            .pan_to(view.ws, off, &viewport, zoom.distance(self.cfg.margin), keep)
            .iter()
            .map(|m| move_expr(&m.addr, m.x, m.y))
            .collect();
        exprs.extend(extra);
        if requested.is_some() || self.applied_zoom.is_some_and(|old| old != state) {
            exprs.push(zoom_expr(zoom.0, view.center.0, view.center.1));
            let result = self.hypr.batch(&exprs);
            if result.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::Unsupported) {
                self.canvas.clear_zoom();
                self.applied_zoom = None;
                if requested.is_none() { return Ok(()); }
            }
            result?;
            self.canvas.set_zoom(view.ws, zoom);
            self.applied_zoom = Some(state);
            Ok(())
        } else {
            self.hypr.batch(&exprs)
        }
    }

    /// How far a window about to move by `by` must additionally shift to line up with its neighbours.
    fn snap_shift(&self, v: &View, addr: &str, by: (i32, i32)) -> (i32, i32) {
        let Some(me) = self.canvas.canvas_rect(addr) else { return (0, 0) };
        let moved = Rect::new(me.x + by.0, me.y + by.1, me.w, me.h);
        let others: Vec<Rect> = self.canvas.windows_on(v.ws).into_iter().filter(|(a, _)| a != addr).map(|(_, r)| r).collect();
        align::snap(&moved, &others, self.cfg.snap.max(1), self.cfg.gap, self.cfg.grid)
    }

    /// Lays out the windows on screen as a row, column or grid, keeping the group's top-left corner.
    fn tidy(&mut self, v: &View, mode: Tidy) -> io::Result<String> {
        let zoom = self.canvas.zoom(v.ws);
        let off = self.canvas.offset(v.ws);
        let seen = zoom.viewport(v.rect, v.center);
        let seen = Rect::new(seen.x + off.0, seen.y + off.1, seen.w, seen.h);
        let mut shown: Vec<(String, Rect)> = self.canvas.windows_on(v.ws).into_iter().filter(|(_, r)| r.intersects(&seen)).collect();
        shown.sort_by(|a, b| a.0.cmp(&b.0));
        if shown.len() < 2 { return Ok("none".into()); }
        let rects: Vec<Rect> = shown.iter().map(|(_, r)| *r).collect();
        for ((addr, r), (x, y)) in shown.iter().zip(align::tidy(&rects, mode, self.cfg.gap)) {
            self.canvas.shift_window(addr, x - r.x, y - r.y);
        }
        self.glide(v, off, vec![], None)?;
        Ok("ok".into())
    }

    pub fn handle(&mut self, cmd: Cmd) -> io::Result<String> {
        let view = match cmd {
            Cmd::DragEnd | Cmd::Quit => None,
            _ => Some(self.refresh()?),
        };
        let ok = || Ok("ok".to_string());
        match (cmd, view) {
            (Cmd::Zoom(action), Some(v)) => {
                let zoom = self.canvas.zoom(v.ws).changed(action, &self.cfg);
                self.place(&v, self.canvas.offset(v.ws), vec![], None, Some(zoom))?;
                ok()
            }
            (Cmd::Pan(dir, px), Some(v)) => {
                let (vx, vy) = dir.vector();
                let step = self.canvas.zoom(v.ws).distance(px.unwrap_or(self.cfg.step));
                let off = self.canvas.offset(v.ws);
                self.canvas.remember(v.ws);
                self.glide(&v, (off.0 + vx * step, off.1 + vy * step), vec![], None)?;
                ok()
            }
            (Cmd::Look(dir), Some(v)) => {
                if self.canvas.is_empty(v.ws) {
                    self.hypr.batch(&[focus_direction_expr(dir.name())])?;
                    return ok();
                }
                let active = self.active()?.map(|c| c.addr);
                let off = self.canvas.offset(v.ws);
                let (cx, cy) = v.rect.center();
                let from = active
                    .as_deref()
                    .and_then(|a| self.canvas.canvas_rect(a))
                    .unwrap_or(Rect::new(cx + off.0, cy + off.1, 1, 1));
                let cands: Vec<_> = self.canvas.windows_on(v.ws).into_iter().filter(|(a, _)| Some(a) != active.as_ref()).collect();
                let Some(target) = find_target(&cands, &from, dir).map(str::to_string) else { return Ok("none".into()) };
                let to = self.canvas.offset_to_center(&target, &v.rect).ok_or_else(|| other("window vanished"))?;
                self.canvas.remember(v.ws);
                self.glide(&v, to, vec![focus_expr(&target)], None)?;
                ok()
            }
            (Cmd::Move(dir), Some(v)) => {
                let Some(win) = self.active()?.filter(|c| c.floating && !c.fullscreen) else { return Ok("none".into()) };
                let (vx, vy) = dir.vector();
                let zoom = self.canvas.zoom(v.ws);
                let bounds = zoom.viewport(v.rect, v.center);
                let step = zoom.distance(self.cfg.step);
                let (mut dx, mut dy) = (vx * step, vy * step);
                if self.cfg.snap > 0 || self.cfg.grid > 0 {
                    let (sx, sy) = self.snap_shift(&v, &win.addr, (dx, dy));
                    // Snapping only refines the axis being moved; the other one stays where it is.
                    if dx != 0 { dx += sx; }
                    if dy != 0 { dy += sy; }
                }
                let r = Rect::new(win.rect.x + dx, win.rect.y + dy, win.rect.w, win.rect.h);
                // Past the screen edge the window stays put and the rest of the canvas moves instead.
                let over = |lo: i32, hi: i32, vlo: i32, vhi: i32, d: i32| match d.signum() {
                    1 => (hi - vhi).max(0),
                    -1 => (lo - vlo).min(0),
                    _ => 0,
                };
                let off = self.canvas.offset(v.ws);
                let to = (
                    off.0 + over(r.x, r.right(), bounds.x, bounds.right(), dx),
                    off.1 + over(r.y, r.bottom(), bounds.y, bounds.bottom(), dy),
                );
                self.canvas.shift_window(&win.addr, dx, dy);
                self.canvas.priority = Some(win.addr);
                self.glide(&v, to, vec![], None)?;
                ok()
            }
            (Cmd::Snap, Some(v)) => {
                let Some(win) = self.active()?.filter(|c| c.floating && !c.fullscreen) else { return Ok("none".into()) };
                let (dx, dy) = self.snap_shift(&v, &win.addr, (0, 0));
                if (dx, dy) == (0, 0) { return Ok("none".into()); }
                self.canvas.shift_window(&win.addr, dx, dy);
                self.canvas.priority = Some(win.addr);
                self.glide(&v, self.canvas.offset(v.ws), vec![], None)?;
                ok()
            }
            (Cmd::Tidy(mode), Some(v)) => self.tidy(&v, mode),
            (Cmd::Center, Some(v)) => {
                let Some(win) = self.active()? else { return Ok("none".into()) };
                let to = self.canvas.offset_to_center(&win.addr, &v.rect).ok_or_else(|| other("not a floating window"))?;
                self.canvas.remember(v.ws);
                self.glide(&v, to, vec![], None)?;
                ok()
            }
            (Cmd::Home, Some(v)) => {
                self.canvas.remember(v.ws);
                self.glide(&v, (0, 0), vec![], None)?;
                ok()
            }
            (Cmd::Back, Some(v)) => {
                let Some(to) = self.canvas.back(v.ws) else { return Ok("none".into()) };
                self.glide(&v, to, vec![], None)?;
                ok()
            }
            (Cmd::Camera(x, y), Some(v)) => {
                self.canvas.remember(v.ws);
                self.glide(&v, (x, y), vec![], None)?;
                ok()
            }
            (Cmd::DragStart(mode), Some(v)) => {
                let dragged = match mode {
                    DragMode::Edge => Some(self.active()?.ok_or_else(|| other("no active window"))?.addr),
                    DragMode::Pan => None,
                };
                self.canvas.remember(v.ws);
                self.drag = Some(Drag { mode, last: self.cursor()?, view: v, dragged, acc: (0.0, 0.0), last_motion: Instant::now() });
                ok()
            }
            (Cmd::DragEnd, _) => {
                self.drag = None;
                ok()
            }
            (Cmd::State, Some(v)) => Ok(self.snapshot(&v)),
            (Cmd::Status, Some(v)) => {
                let o = self.canvas.offset(v.ws);
                Ok(format!("workspace={} offset={},{} windows={} zoom={}", v.ws, o.0, o.1, self.canvas.windows_on(v.ws).len(), self.canvas.zoom(v.ws).0))
            }
            _ => Ok("bye".into()),
        }
    }

    /// Hyprland event socket line, e.g. `activewindowv2>>55d0c0f0`.
    pub fn on_event(&mut self, line: &str) -> io::Result<()> {
        if self.applied_zoom.is_some() && (line.starts_with("workspacev2>>") || line.starts_with("focusedmon>>")) {
            self.drag = None;
            let v = self.refresh()?;
            return self.glide(&v, self.canvas.offset(v.ws), vec![], None);
        }
        let Some(addr) = line.strip_prefix("activewindowv2>>").filter(|a| !a.is_empty()) else { return Ok(()) };
        if !self.cfg.follow || self.drag.is_some() {
            return Ok(());
        }
        let addr = format!("0x{addr}");
        let v = self.refresh()?;
        let Some(screen) = self.canvas.screen_rect(&addr) else { return Ok(()) };
        if screen.overlap_area(&self.canvas.zoom(v.ws).viewport(v.rect, v.center)) * 2 >= screen.area() {
            return Ok(());
        }
        if let Some(to) = self.canvas.offset_to_center(&addr, &v.rect) {
            self.canvas.remember(v.ws);
            self.glide(&v, to, vec![], None)?;
        }
        Ok(())
    }

    /// One drag frame. A failure ends the drag so a broken socket cannot spam errors at 60 Hz.
    pub fn tick(&mut self) -> io::Result<()> {
        let Some(mut d) = self.drag.take() else { return Ok(()) };
        if self.step_drag(&mut d)? {
            self.drag = Some(d);
        }
        Ok(())
    }

    fn step_drag(&mut self, d: &mut Drag) -> io::Result<bool> {
        let now = self.cursor()?;
        let (dx, dy) = (now.0 - d.last.0, now.1 - d.last.1);
        d.last = now;
        if dx == 0 && dy == 0 {
            return Ok(d.last_motion.elapsed() < DRAG_IDLE_LIMIT);
        }
        d.last_motion = Instant::now();
        let off = self.canvas.offset(d.view.ws);
        match d.mode {
            DragMode::Pan => {
                let k = self.cfg.speed / self.canvas.zoom(d.view.ws).0 * if self.cfg.invert { -1.0 } else { 1.0 };
                d.acc = (d.acc.0 + dx as f64 * k, d.acc.1 + dy as f64 * k);
                let (ix, iy) = (d.acc.0.round() as i32, d.acc.1.round() as i32);
                d.acc = (d.acc.0 - ix as f64, d.acc.1 - iy as f64);
                if ix != 0 || iy != 0 {
                    self.glide(&d.view, (off.0 - ix, off.1 - iy), vec![], None)?;
                }
            }
            DragMode::Edge => {
                let addr = d.dragged.clone().unwrap_or_default();
                let Some(win) = self.active()?.filter(|c| c.addr == addr) else { return Ok(false) };
                let zoom = self.canvas.zoom(d.view.ws);
                let (r, v, m) = (win.rect, zoom.viewport(d.view.rect, d.view.center), zoom.distance(self.cfg.edge));
                let push = |lo: i32, hi: i32, vlo: i32, vhi: i32, delta: i32| {
                    if (delta > 0 && hi >= vhi - m) || (delta < 0 && lo <= vlo + m) { delta } else { 0 }
                };
                let (px, py) = (push(r.x, r.right(), v.x, v.right(), dx), push(r.y, r.bottom(), v.y, v.bottom(), dy));
                if px != 0 || py != 0 {
                    self.canvas.observe(&addr, (r.x, r.y));
                    self.glide(&d.view, (off.0 + zoom.distance(px), off.1 + zoom.distance(py)), vec![], Some(&addr))?;
                }
            }
        }
        Ok(true)
    }
}
