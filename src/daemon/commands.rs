//! Command dispatch and alignment/layout actions for `Daemon`.

use super::motion::{CamAnim, Drag, Glide};
use super::{other, Daemon, SNAP_DELAY};
use crate::align::{self, Axis, Guide, Tidy};
use crate::config::{AnimMode, Config};
use crate::control::{Cmd, DragMode};
use crate::ipc::{drag_watch_expr, focus_direction_expr, focus_expr};
use crate::model::{Rect, View};
use crate::nav::find_target;
use crate::state;
use crate::zoom::{Action, Zoom};
use std::io;
use std::time::{Duration, Instant};

impl Daemon {
    pub(super) fn snap_with_guides(&self, v: &View, addr: &str, by: (i32, i32), dist: i32) -> ((i32, i32), Vec<Guide>) {
        let Some(me) = self.canvas.canvas_rect(addr) else { return ((0, 0), vec![]) };
        let moved = Rect::new(me.x + by.0, me.y + by.1, me.w, me.h);
        let others: Vec<Rect> = self.canvas.windows_on(v.ws).into_iter().filter(|(a, _)| a != addr).map(|(_, r)| r).collect();
        align::snap_with_guides(&moved, &others, dist.max(1), self.cfg.gap, self.cfg.grid)
    }

    fn visible_windows(&self, v: &View) -> (Rect, Vec<(String, Rect)>) {
        let zoom = self.canvas.zoom(v.ws);
        let off = self.canvas.offset(v.ws);
        let seen = zoom.viewport(v.rect, v.center);
        let seen = Rect::new(seen.x + off.0, seen.y + off.1, seen.w, seen.h);
        let mut shown: Vec<(String, Rect)> = self.canvas.windows_on(v.ws).into_iter().filter(|(_, r)| r.intersects(&seen)).collect();
        shown.sort_by(|a, b| a.0.cmp(&b.0));
        (seen, shown)
    }

    fn tidy(&mut self, v: &View, mode: Tidy) -> io::Result<String> {
        let (seen, shown) = self.visible_windows(v);
        if shown.len() < 2 { return Ok("none".into()); }
        let rects: Vec<Rect> = shown.iter().map(|(_, r)| *r).collect();
        let raw = align::tidy(&rects, mode, self.cfg.gap);
        let min_x = raw.iter().map(|(x, _)| *x).min().unwrap_or(0);
        let min_y = raw.iter().map(|(_, y)| *y).min().unwrap_or(0);
        let shift_x = (seen.x + self.cfg.gap - min_x).max(0);
        let shift_y = (seen.y + self.cfg.gap - min_y).max(0);
        for ((addr, r), (x, y)) in shown.iter().zip(raw) {
            self.canvas.shift_window(addr, x + shift_x - r.x, y + shift_y - r.y);
        }
        self.place_smooth(v, self.canvas.offset(v.ws), vec![], None)?;
        Ok("ok".into())
    }

    fn distribute(&mut self, v: &View, axis: Axis) -> io::Result<String> {
        let (_, shown) = self.visible_windows(v);
        if shown.len() < 3 { return Ok("none".into()); }
        let rects: Vec<Rect> = shown.iter().map(|(_, r)| *r).collect();
        for ((addr, r), (x, y)) in shown.iter().zip(align::distribute(&rects, axis)) {
            self.canvas.shift_window(addr, x - r.x, y - r.y);
        }
        self.place_smooth(v, self.canvas.offset(v.ws), vec![], None)?;
        Ok("ok".into())
    }

    fn fit(&mut self, v: &View) -> io::Result<String> {
        let rects: Vec<Rect> = self.canvas.windows_on(v.ws).into_iter().map(|(_, r)| r).collect();
        let Some((off, factor)) = align::fit_camera(&rects, v.rect, self.cfg.fit_pad, self.cfg.zoom_min, self.cfg.zoom_max) else {
            return Ok("none".into());
        };
        self.canvas.remember(v.ws);
        self.move_camera(v, off, Some(Zoom(factor)), vec![], self.cfg.camera_ms)?;
        Ok("ok".into())
    }

    fn handle_zoom(&mut self, v: View, action: Action) -> io::Result<String> {
        self.glide = None;
        let cur_z = self.canvas.zoom(v.ws);
        let target_base = self.cam_anim.as_ref().map(|a| Zoom(a.z_to)).unwrap_or(cur_z);
        let new = target_base.changed(action, &self.cfg);
        let is_step = matches!(action, Action::In | Action::Out);
        if is_step && self.cfg.zoom_cursor && self.can_warp && (new.0 - cur_z.0).abs() > f64::EPSILON {
            let cur_off = self.canvas.offset(v.ws);
            let anchor = self
                .cursor()
                .map(|(cx, cy)| ((cx - v.center.0) as f64, (cy - v.center.1) as f64))
                .unwrap_or((0.0, 0.0));
            if self.cfg.anim_mode == AnimMode::Instant || self.cfg.zoom_ms == 0 {
                let k = 1.0 / cur_z.0 - 1.0 / new.0;
                let off = (cur_off.0 + (anchor.0 * k).round() as i32, cur_off.1 + (anchor.1 * k).round() as i32);
                self.cam_anim = None;
                self.place(&v, off, vec![], None, Some(new), true, true)?;
                return Ok("ok".into());
            }
            let mut anim = CamAnim {
                view: v,
                z_from: cur_z.0,
                z_to: new.0,
                off_from: (cur_off.0 as f64, cur_off.1 as f64),
                off_to: (cur_off.0 as f64, cur_off.1 as f64),
                anchor: Some(anchor),
                duration_ms: self.cfg.zoom_ms as f64,
                start: Instant::now() - Duration::from_millis(12),
            };
            self.cam_anim = if self.step_cam_anim(&mut anim)? { Some(anim) } else { None };
            return Ok("ok".into());
        }
        self.cam_anim = None;
        let instant = self.cfg.anim_mode == AnimMode::Instant || self.cfg.zoom_ms == 0;
        self.place(&v, self.canvas.offset(v.ws), vec![], None, Some(new), instant, true)?;
        Ok("ok".into())
    }

    pub fn handle(&mut self, cmd: Cmd) -> io::Result<String> {
        if !matches!(cmd, Cmd::DragEnd | Cmd::PanSmooth(_, _) | Cmd::Zoom(_) | Cmd::ZoomBy(_) | Cmd::State | Cmd::Status | Cmd::Version | Cmd::Reload) {
            self.glide = None;
            self.cam_anim = None;
            self.pending_snap = None;
            self.guides.clear();
        }
        let view = match cmd {
            Cmd::DragEnd | Cmd::Quit | Cmd::Reload | Cmd::Version => None,
            Cmd::Zoom(Action::In | Action::Out) if self.cam_anim.is_some() => Some(self.cam_anim.as_ref().unwrap().view),
            _ => Some(self.refresh()?),
        };
        let ok = || Ok("ok".to_string());
        match (cmd, view) {
            (Cmd::Reload, _) => {
                self.cfg = Config::load();
                self.can_warp = true;
                self.sync_plugin_config();
                ok()
            }
            (Cmd::Zoom(action), Some(v)) => self.handle_zoom(v, action),
            (Cmd::ZoomBy(ratio), Some(v)) => {
                self.glide = None;
                self.cam_anim = None;
                let old = self.canvas.zoom(v.ws);
                let new = Zoom((old.0 * ratio).clamp(self.cfg.zoom_min, self.cfg.zoom_max));
                let mut off = self.canvas.offset(v.ws);
                if self.cfg.zoom_cursor && (new.0 - old.0).abs() > f64::EPSILON {
                    if let Ok((cx, cy)) = self.cursor() {
                        let k = 1.0 / old.0 - 1.0 / new.0;
                        off.0 += ((cx - v.center.0) as f64 * k).round() as i32;
                        off.1 += ((cy - v.center.1) as f64 * k).round() as i32;
                    }
                }
                self.place(&v, off, vec![], None, Some(new), true, false)?;
                ok()
            }
            (Cmd::Pan(dir, px), Some(v)) => {
                let (vx, vy) = dir.vector();
                let step = self.canvas.zoom(v.ws).distance(px.unwrap_or(self.cfg.step));
                let off = self.canvas.offset(v.ws);
                self.canvas.remember(v.ws);
                self.place_smooth(&v, (off.0 + vx * step, off.1 + vy * step), vec![], None)?;
                ok()
            }
            (Cmd::PanSmooth(dx, dy), Some(v)) => {
                self.cam_anim = None;
                let z = self.canvas.zoom(v.ws).0;
                let (sx, sy) = (dx as f64 / z, dy as f64 / z);
                let off = self.canvas.offset(v.ws);
                if self.cfg.anim_mode == AnimMode::Instant {
                    self.place(&v, (off.0 + sx.round() as i32, off.1 + sy.round() as i32), vec![], None, None, true, false)?;
                    return ok();
                }
                let (ix, iy) = ((sx * 0.45).round() as i32, (sy * 0.45).round() as i32);
                self.place(&v, (off.0 + ix, off.1 + iy), vec![], None, None, true, false)?;
                let rem = (sx * 0.22, sy * 0.22);
                if let Some(g) = self.glide.as_mut() {
                    g.view = v;
                    g.vel = ((g.vel.0 + rem.0).clamp(-160.0, 160.0), (g.vel.1 + rem.1).clamp(-160.0, 160.0));
                } else {
                    self.glide = Some(Glide { view: v, vel: rem, acc: (0.0, 0.0) });
                }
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
                self.move_camera(&v, to, None, vec![focus_expr(&target)], self.cfg.camera_ms)?;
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
                    let ((sx, sy), _) = self.snap_with_guides(&v, &win.addr, (dx, dy), self.cfg.snap);
                    if dx != 0 { dx += sx; }
                    if dy != 0 { dy += sy; }
                }
                let r = Rect::new(win.rect.x + dx, win.rect.y + dy, win.rect.w, win.rect.h);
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
                self.place_smooth(&v, to, vec![], None)?;
                ok()
            }
            (Cmd::Snap, Some(v)) => {
                let Some(win) = self.active()?.filter(|c| c.floating && !c.fullscreen) else { return Ok("none".into()) };
                let dist = (self.cfg.snap * 4).max(96);
                let ((dx, dy), _) = self.snap_with_guides(&v, &win.addr, (0, 0), dist);
                if (dx, dy) == (0, 0) { return Ok("none".into()); }
                self.canvas.shift_window(&win.addr, dx, dy);
                self.canvas.priority = Some(win.addr);
                self.place_smooth(&v, self.canvas.offset(v.ws), vec![], None)?;
                ok()
            }
            (Cmd::Tidy(mode), Some(v)) => self.tidy(&v, mode),
            (Cmd::Distribute(axis), Some(v)) => self.distribute(&v, axis),
            (Cmd::Fit, Some(v)) => self.fit(&v),
            (Cmd::Center, Some(v)) => {
                let Some(win) = self.active()? else { return Ok("none".into()) };
                let to = self.canvas.offset_to_center(&win.addr, &v.rect).ok_or_else(|| other("not a floating window"))?;
                self.canvas.remember(v.ws);
                self.move_camera(&v, to, None, vec![], self.cfg.camera_ms)?;
                ok()
            }
            (Cmd::Home, Some(v)) => {
                self.canvas.remember(v.ws);
                self.move_camera(&v, (0, 0), None, vec![], self.cfg.camera_ms)?;
                ok()
            }
            (Cmd::Back, Some(v)) => {
                let Some(to) = self.canvas.back(v.ws) else { return Ok("none".into()) };
                self.move_camera(&v, to, None, vec![], self.cfg.camera_ms)?;
                ok()
            }
            (Cmd::Camera(x, y), Some(v)) => {
                self.canvas.remember(v.ws);
                self.move_camera(&v, (x, y), None, vec![], self.cfg.camera_ms)?;
                ok()
            }
            (Cmd::DragStart(mode), Some(v)) => {
                let dragged = match mode {
                    DragMode::Edge => Some(self.active()?.ok_or_else(|| other("no active window"))?.addr),
                    DragMode::Pan => None,
                };
                self.glide = None;
                self.cam_anim = None;
                self.pending_snap = None;
                self.guides.clear();
                self.canvas.remember(v.ws);
                if self.can_warp {
                    let _ = self.hypr.batch(&[drag_watch_expr(true)]);
                }
                self.drag = Some(Drag { mode, last: self.cursor()?, view: v, dragged, acc: (0.0, 0.0), vel: (0.0, 0.0), last_motion: Instant::now() });
                ok()
            }
            (Cmd::DragEnd, _) => {
                if self.can_warp {
                    let _ = self.hypr.batch(&[drag_watch_expr(false)]);
                }
                if let Some(d) = self.drag.take() {
                    self.guides.clear();
                    match d.mode {
                        DragMode::Pan => {
                            let speed = d.vel.0.hypot(d.vel.1);
                            if self.cfg.inertia > 0.0 && speed > 1.5 && d.last_motion.elapsed() < Duration::from_millis(80) {
                                self.glide = Some(Glide { view: d.view, vel: d.vel, acc: (0.0, 0.0) });
                            } else {
                                state::publish(&self.snapshot(&d.view));
                            }
                        }
                        DragMode::Edge => {
                            if self.cfg.auto_snap && (self.cfg.snap > 0 || self.cfg.grid > 0) {
                                if let Some(addr) = d.dragged {
                                    self.pending_snap = Some((d.view, addr, Instant::now() + SNAP_DELAY));
                                }
                            }
                            state::publish(&self.snapshot(&d.view));
                        }
                    }
                }
                ok()
            }
            (Cmd::Version, _) => Ok(env!("CARGO_PKG_VERSION").to_string()),
            (Cmd::State, Some(v)) => Ok(self.snapshot(&v)),
            (Cmd::Status, Some(v)) => {
                let o = self.canvas.offset(v.ws);
                Ok(format!(
                    "version={} workspace={} offset={},{} windows={} zoom={}",
                    env!("CARGO_PKG_VERSION"),
                    v.ws,
                    o.0,
                    o.1,
                    self.canvas.windows_on(v.ws).len(),
                    self.canvas.zoom(v.ws).0
                ))
            }
            _ => Ok("bye".into()),
        }
    }
}
