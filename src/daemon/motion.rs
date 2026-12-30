//! Per-frame motion loops: drag tracking, edge auto-scroll, camera/zoom easing, and inertia glide.

use super::{Daemon, PUBLISH_INTERVAL};
use crate::align;
use crate::control::DragMode;
use crate::model::{Rect, View};
use crate::state;
use crate::zoom::Zoom;
use std::io;
use std::time::{Duration, Instant};

const DRAG_IDLE_LIMIT: Duration = Duration::from_secs(10);

pub(super) struct Drag {
    pub mode: DragMode,
    pub last: (i32, i32),
    pub view: View,
    pub dragged: Option<String>,
    pub acc: (f64, f64),
    pub vel: (f64, f64),
    pub last_motion: Instant,
}

pub(super) struct Glide {
    pub view: View,
    pub vel: (f64, f64),
    pub acc: (f64, f64),
}

pub(super) struct CamAnim {
    pub view: View,
    pub z_from: f64,
    pub z_to: f64,
    pub off_from: (f64, f64),
    pub off_to: (f64, f64),
    pub anchor: Option<(f64, f64)>,
    pub duration_ms: f64,
    pub start: Instant,
}

impl Daemon {
    /// One animation frame (deferred auto-snap, drag, camera/zoom transition, or inertia glide).
    pub fn tick(&mut self) -> io::Result<()> {
        if let Some((view, addr, due)) = self.pending_snap.take() {
            if Instant::now() >= due {
                if let Ok(v) = self.refresh() {
                    let ((dx, dy), _) = self.snap_with_guides(&v, &addr, (0, 0), self.cfg.snap);
                    if (dx, dy) != (0, 0) {
                        self.canvas.shift_window(&addr, dx, dy);
                        self.canvas.priority = Some(addr);
                        let _ = self.place_smooth(&v, self.canvas.offset(v.ws), vec![], None);
                    }
                }
            } else {
                self.pending_snap = Some((view, addr, due));
            }
        }
        if let Some(mut d) = self.drag.take() {
            if self.step_drag(&mut d)? {
                self.drag = Some(d);
            } else {
                self.guides.clear();
            }
            return Ok(());
        }
        if let Some(mut a) = self.cam_anim.take() {
            if self.step_cam_anim(&mut a)? {
                self.cam_anim = Some(a);
            }
            return Ok(());
        }
        if let Some(mut g) = self.glide.take() {
            if self.step_glide(&mut g)? {
                self.glide = Some(g);
            } else {
                state::publish(&self.snapshot(&g.view));
            }
        }
        Ok(())
    }

    pub(super) fn step_cam_anim(&mut self, a: &mut CamAnim) -> io::Result<bool> {
        let raw_t = (a.start.elapsed().as_secs_f64() * 1000.0 / a.duration_ms.max(1.0)).clamp(0.0, 1.0);
        let t = self.cfg.anim_curve.apply(raw_t);
        let z = a.z_from + (a.z_to - a.z_from) * t;
        let off = if let Some(anchor) = a.anchor {
            let k = 1.0 / a.z_from - 1.0 / z;
            (
                (a.off_from.0 + anchor.0 * k).round() as i32,
                (a.off_from.1 + anchor.1 * k).round() as i32,
            )
        } else {
            (
                (a.off_from.0 + (a.off_to.0 - a.off_from.0) * t).round() as i32,
                (a.off_from.1 + (a.off_to.1 - a.off_from.1) * t).round() as i32,
            )
        };
        let finished = raw_t >= 1.0;
        let zoom_req = if (a.z_to - a.z_from).abs() > f64::EPSILON { Some(Zoom(z)) } else { None };
        self.place(&a.view, off, vec![], None, zoom_req, true, finished)?;
        Ok(!finished)
    }

    fn step_glide(&mut self, g: &mut Glide) -> io::Result<bool> {
        let decay = if self.cfg.inertia > 0.0 { self.cfg.inertia } else { 0.80 };
        g.acc.0 += g.vel.0;
        g.acc.1 += g.vel.1;
        let (ix, iy) = (g.acc.0.round() as i32, g.acc.1.round() as i32);
        g.acc = (g.acc.0 - ix as f64, g.acc.1 - iy as f64);
        if ix != 0 || iy != 0 {
            let off = self.canvas.offset(g.view.ws);
            self.place(&g.view, (off.0 + ix, off.1 + iy), vec![], None, None, true, false)?;
        }
        g.vel = (g.vel.0 * decay, g.vel.1 * decay);
        Ok(g.vel.0.hypot(g.vel.1) >= 0.6)
    }

    fn step_drag(&mut self, d: &mut Drag) -> io::Result<bool> {
        let now = self.cursor()?;
        let (dx, dy) = (now.0 - d.last.0, now.1 - d.last.1);
        d.last = now;
        let off = self.canvas.offset(d.view.ws);
        match d.mode {
            DragMode::Pan => {
                if dx == 0 && dy == 0 {
                    d.vel = (d.vel.0 * 0.5, d.vel.1 * 0.5);
                    return Ok(d.last_motion.elapsed() < DRAG_IDLE_LIMIT);
                }
                d.last_motion = Instant::now();
                let k = self.cfg.speed / self.canvas.zoom(d.view.ws).0 * if self.cfg.invert { -1.0 } else { 1.0 };
                let (vx, vy) = (-dx as f64 * k, -dy as f64 * k);
                d.vel = (d.vel.0 * 0.45 + vx * 0.55, d.vel.1 * 0.45 + vy * 0.55);
                d.acc = (d.acc.0 + vx, d.acc.1 + vy);
                let (ix, iy) = (d.acc.0.round() as i32, d.acc.1.round() as i32);
                d.acc = (d.acc.0 - ix as f64, d.acc.1 - iy as f64);
                if ix != 0 || iy != 0 {
                    self.place(&d.view, (off.0 + ix, off.1 + iy), vec![], None, None, true, false)?;
                }
            }
            DragMode::Edge => {
                let addr = d.dragged.clone().unwrap_or_default();
                let Some(win) = self.active()?.filter(|c| c.addr == addr) else { return Ok(false) };
                let zoom = self.canvas.zoom(d.view.ws);
                let (r, v, m) = (win.rect, zoom.viewport(d.view.rect, d.view.center), zoom.distance(self.cfg.edge));
                let push_axis = |lo: i32, hi: i32, vlo: i32, vhi: i32, delta: i32| -> i32 {
                    if hi >= vhi - m {
                        if delta > 0 { delta } else { self.cfg.edge_speed }
                    } else if lo <= vlo + m {
                        if delta < 0 { delta } else { -self.cfg.edge_speed }
                    } else {
                        0
                    }
                };
                let (px, py) = (push_axis(r.x, r.right(), v.x, v.right(), dx), push_axis(r.y, r.bottom(), v.y, v.bottom(), dy));
                if dx != 0 || dy != 0 || px != 0 || py != 0 {
                    d.last_motion = Instant::now();
                } else if d.last_motion.elapsed() >= DRAG_IDLE_LIMIT {
                    return Ok(false);
                }
                self.canvas.observe(&addr, (r.x, r.y));
                let canvas_win = Rect::new(r.x + off.0, r.y + off.1, r.w, r.h);
                if self.cfg.snap > 0 {
                    let others: Vec<Rect> = self.canvas.windows_on(d.view.ws).into_iter().filter(|(a, _)| a != &addr).map(|(_, rr)| rr).collect();
                    self.guides = align::snap_with_guides(&canvas_win, &others, self.cfg.snap, self.cfg.gap, 0).1;
                } else {
                    self.guides.clear();
                }
                if px != 0 || py != 0 {
                    self.place(&d.view, (off.0 + zoom.distance(px), off.1 + zoom.distance(py)), vec![], Some(&addr), None, true, false)?;
                } else if self.last_publish.elapsed() >= PUBLISH_INTERVAL {
                    state::publish(&self.snapshot(&d.view));
                    self.last_publish = Instant::now();
                }
            }
        }
        Ok(true)
    }
}
