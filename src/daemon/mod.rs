//! Camera state and Hyprland IPC orchestration.

mod commands;
mod motion;

use crate::align::Guide;
use crate::canvas::Canvas;
use crate::config::{AnimMode, Config};
use crate::ipc::{move_expr, plugin_config_expr, warp_expr, zoom_expr, zoom_instant_expr, Hypr};
use crate::model::{parse_clients, parse_view, Client, Rect, View};
use crate::state;
pub use crate::server::run;
use crate::zoom::Zoom;
use motion::{CamAnim, Drag, Glide};
use std::io;
use std::time::{Duration, Instant};

pub(super) const PUBLISH_INTERVAL: Duration = Duration::from_millis(16);
pub(super) const SNAP_DELAY: Duration = Duration::from_millis(30);

pub struct Daemon {
    hypr: Hypr,
    canvas: Canvas,
    cfg: Config,
    drag: Option<Drag>,
    glide: Option<Glide>,
    cam_anim: Option<CamAnim>,
    pending_snap: Option<(View, String, Instant)>,
    guides: Vec<Guide>,
    can_warp: bool,
    last_publish: Instant,
    applied_zoom: Option<(i64, (i32, i32), f64)>,
}

pub(super) fn other(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Other, msg.to_string())
}

impl Daemon {
    pub fn new(hypr: Hypr, cfg: Config) -> Self {
        Self {
            hypr,
            canvas: Canvas::default(),
            cfg,
            drag: None,
            glide: None,
            cam_anim: None,
            pending_snap: None,
            guides: Vec::new(),
            can_warp: true,
            last_publish: Instant::now() - PUBLISH_INTERVAL,
            applied_zoom: None,
        }
    }

    pub fn sync_plugin_config(&mut self) {
        let expr = plugin_config_expr(
            self.cfg.zoom_ms,
            self.cfg.touchpad_speed,
            self.cfg.touchpad_zoom,
            self.cfg.touchpad_invert,
            self.cfg.touchpad_pinch,
            self.cfg.touchpad_swipe_fingers,
        );
        let _ = self.hypr.batch(&[expr]);
    }

    pub fn animating(&self) -> bool {
        self.drag.is_some() || self.glide.is_some() || self.cam_anim.is_some() || self.pending_snap.is_some()
    }

    pub(super) fn refresh(&mut self) -> io::Result<View> {
        let view = parse_view(&self.hypr.json("monitors")?).ok_or_else(|| other("no monitor"))?;
        self.canvas.sync(&parse_clients(&self.hypr.json("clients")?));
        Ok(view)
    }

    pub(super) fn active(&self) -> io::Result<Option<Client>> {
        Ok(Client::from_json(&self.hypr.json("activewindow")?))
    }

    pub(super) fn cursor(&self) -> io::Result<(i32, i32)> {
        let j = self.hypr.json("cursorpos")?;
        let n = |k: &str| j.get(k).and_then(|v| v.int()).map(|v| v as i32);
        n("x").zip(n("y")).ok_or_else(|| other("bad cursorpos"))
    }

    pub(super) fn place_smooth(&mut self, view: &View, off: (i32, i32), extra: Vec<String>, keep: Option<&str>) -> io::Result<()> {
        let instant = self.cfg.anim_mode == AnimMode::Instant;
        self.place(view, off, extra, keep, None, instant, true)
    }

    /// Moves the camera (and optionally zoom) using the configured smooth curve or instant mode.
    pub(super) fn move_camera(
        &mut self,
        view: &View,
        to_off: (i32, i32),
        to_zoom: Option<Zoom>,
        extra: Vec<String>,
        duration_ms: u32,
    ) -> io::Result<()> {
        let cur_off = self.canvas.offset(view.ws);
        let cur_z = self.canvas.zoom(view.ws);
        let target_z = to_zoom.unwrap_or(cur_z);
        if self.cfg.anim_mode == AnimMode::Instant || duration_ms == 0 {
            self.cam_anim = None;
            return self.place(view, to_off, extra, None, to_zoom, true, true);
        }
        if !self.can_warp || (cur_off == to_off && (cur_z.0 - target_z.0).abs() <= f64::EPSILON) {
            self.cam_anim = None;
            return self.place(view, to_off, extra, None, to_zoom, false, true);
        }
        if !extra.is_empty() {
            let _ = self.hypr.batch(&extra);
        }
        let mut anim = CamAnim {
            view: *view,
            z_from: cur_z.0,
            z_to: target_z.0,
            off_from: (cur_off.0 as f64, cur_off.1 as f64),
            off_to: (to_off.0 as f64, to_off.1 as f64),
            anchor: None,
            duration_ms: duration_ms as f64,
            start: Instant::now() - Duration::from_millis(12),
        };
        if self.step_cam_anim(&mut anim)? {
            self.cam_anim = Some(anim);
        } else {
            self.cam_anim = None;
        }
        Ok(())
    }

    pub(super) fn place(
        &mut self,
        view: &View,
        off: (i32, i32),
        extra: Vec<String>,
        keep: Option<&str>,
        requested: Option<Zoom>,
        immediate: bool,
        force_publish: bool,
    ) -> io::Result<()> {
        self.apply(view, off, extra, keep, requested, immediate)?;
        if force_publish || self.last_publish.elapsed() >= PUBLISH_INTERVAL {
            state::publish(&self.snapshot(view));
            self.last_publish = Instant::now();
        }
        Ok(())
    }

    pub(super) fn snapshot(&self, view: &View) -> String {
        let zoom = self.canvas.zoom(view.ws);
        let off = self.canvas.offset(view.ws);
        let seen = zoom.viewport(view.rect, view.center);
        let mut windows = self.canvas.windows_on(view.ws);
        windows.sort_by(|a, b| a.0.cmp(&b.0));
        state::json(view.ws, zoom.0, off, Rect::new(seen.x + off.0, seen.y + off.1, seen.w, seen.h), &windows, &self.guides)
    }

    fn apply(
        &mut self,
        view: &View,
        off: (i32, i32),
        extra: Vec<String>,
        keep: Option<&str>,
        requested: Option<Zoom>,
        immediate: bool,
    ) -> io::Result<()> {
        let zoom = requested.unwrap_or_else(|| self.canvas.zoom(view.ws));
        let state = (view.ws, view.center, zoom.0);
        let viewport = zoom.viewport(view.rect, view.center);
        let moves = self.canvas.pan_to(view.ws, off, &viewport, zoom.distance(self.cfg.margin), keep);
        let needs_zoom = requested.is_some() || self.applied_zoom.is_some_and(|old| old != state);

        let build_exprs = |use_warp: bool| -> Vec<String> {
            let mut exprs: Vec<String> = if use_warp && !moves.is_empty() {
                let pairs: Vec<(String, i32, i32)> = moves.iter().map(|m| (m.addr.clone(), m.x, m.y)).collect();
                vec![warp_expr(&pairs)]
            } else {
                moves.iter().map(|m| move_expr(&m.addr, m.x, m.y)).collect()
            };
            exprs.extend(extra.clone());
            if needs_zoom {
                let expr = if immediate {
                    zoom_instant_expr(zoom.0, view.center.0, view.center.1)
                } else {
                    zoom_expr(zoom.0, view.center.0, view.center.1)
                };
                exprs.push(expr);
            }
            exprs
        };

        let use_warp = immediate && self.can_warp && !moves.is_empty();
        let result = self.hypr.batch(&build_exprs(use_warp));
        if result.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::Unsupported) {
            if use_warp {
                self.can_warp = false;
                if !needs_zoom {
                    return self.hypr.batch(&build_exprs(false));
                }
            }
            if needs_zoom {
                self.canvas.clear_zoom();
                self.applied_zoom = None;
                if requested.is_none() { return Ok(()); }
            }
        }
        result?;
        if needs_zoom {
            self.canvas.set_zoom(view.ws, zoom);
            self.applied_zoom = Some(state);
        }
        Ok(())
    }

    /// Hyprland event socket line, e.g. `activewindowv2>>55d0c0f0`.
    pub fn on_event(&mut self, line: &str) -> io::Result<()> {
        if self.applied_zoom.is_some() && (line.starts_with("workspacev2>>") || line.starts_with("focusedmon>>")) {
            self.drag = None;
            self.glide = None;
            self.cam_anim = None;
            self.pending_snap = None;
            self.guides.clear();
            let v = self.refresh()?;
            return self.place_smooth(&v, self.canvas.offset(v.ws), vec![], None);
        }
        let Some(addr) = line.strip_prefix("activewindowv2>>").filter(|a| !a.is_empty()) else { return Ok(()) };
        if !self.cfg.follow || self.drag.is_some() || self.cam_anim.is_some() {
            return Ok(());
        }
        let addr = format!("0x{addr}");
        let v = self.refresh()?;
        let Some(screen) = self.canvas.screen_rect(&addr) else { return Ok(()) };
        let viewport = self.canvas.zoom(v.ws).viewport(v.rect, v.center);
        // Follow whenever the visible portion drops below `follow_threshold`%.
        if screen.overlap_area(&viewport) * 100 >= screen.area() * self.cfg.follow_threshold {
            return Ok(());
        }
        self.glide = None;
        if let Some(to) = self.canvas.offset_to_center(&addr, &v.rect) {
            self.canvas.remember(v.ws);
            self.move_camera(&v, to, None, vec![], self.cfg.camera_ms)?;
        }
        Ok(())
    }
}
