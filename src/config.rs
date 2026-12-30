//! `key = value` file at ~/.config/hypr-canvas/config. Missing file or keys mean defaults.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimMode {
    Smooth,
    Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimCurve {
    Quint,
    Cubic,
    Smooth,
}

impl AnimCurve {
    pub fn apply(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            AnimCurve::Quint => 1.0 - (1.0 - t).powi(5),
            AnimCurve::Cubic => 1.0 - (1.0 - t).powi(3),
            AnimCurve::Smooth => t * t * (3.0 - 2.0 * t),
        }
    }
}

pub struct Config {
    pub step: i32,              // px of a keyboard pan or window move
    pub margin: i32,            // windows this close to the screen are kept in place during a pan
    pub follow: bool,           // center the camera on a window that gets focus off screen
    pub follow_threshold: i64,  // % of window area that must be visible before hover-follow triggers (1..100)
    pub fit_pad: i32,           // px breathing room around windows when running `fit`
    pub edge: i32,              // px from the screen edge where a dragged window starts pushing the canvas
    pub edge_speed: i32,        // px per frame of continuous edge push while holding a window at the edge
    pub speed: f64,             // cursor-to-canvas ratio of the desktop drag
    pub inertia: f64,           // per-frame velocity retention (0.0 disables glide after drag)
    pub touchpad_speed: f64,    // touchpad pan sensitivity multiplier
    pub touchpad_zoom: f64,     // touchpad 2-finger zoom sensitivity multiplier
    pub touchpad_invert: bool,  // invert touchpad pan direction
    pub touchpad_pinch: bool,   // enable Super+pinch continuous zoom
    pub touchpad_swipe_fingers: i32, // finger count for plain canvas pan swipe (0 = off, 3 or 4)
    pub zoom_step: f64,
    pub zoom_min: f64,
    pub zoom_max: f64,
    pub zoom_cursor: bool, // zoom towards the cursor instead of the monitor center
    pub anim_mode: AnimMode,
    pub anim_curve: AnimCurve,
    pub zoom_ms: u32,      // duration of zoom animation in ms (0 = instant)
    pub camera_ms: u32,    // duration of camera transitions in ms (0 = instant)
    pub invert: bool,
    pub snap: i32,         // px within which a moved window lines up with a neighbour; 0 turns snapping off
    pub auto_snap: bool,   // snap a dragged window to neighbours/grid on mouse release
    pub gap: i32,          // px kept between windows when snapping and tidying
    pub grid: i32,         // px of the fallback grid for snapping; 0 for none
}

impl Default for Config {
    fn default() -> Self {
        Self {
            step: 400,
            margin: 240,
            follow: true,
            follow_threshold: 85,
            fit_pad: 48,
            edge: 16,
            edge_speed: 18,
            speed: 1.4,
            inertia: 0.86,
            touchpad_speed: 2.2,
            touchpad_zoom: 1.0,
            touchpad_invert: false,
            touchpad_pinch: true,
            touchpad_swipe_fingers: 4,
            zoom_step: 1.25,
            zoom_min: 0.25,
            zoom_max: 2.0,
            zoom_cursor: true,
            anim_mode: AnimMode::Smooth,
            anim_curve: AnimCurve::Quint,
            zoom_ms: 280,
            camera_ms: 280,
            invert: false,
            snap: 24,
            auto_snap: true,
            gap: 12,
            grid: 0,
        }
    }
}

impl Config {
    pub fn parse(text: &str) -> Config {
        let mut c = Config::default();
        for line in text.lines().map(|l| l.split('#').next().unwrap_or("").trim()) {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "step" => c.step = value.parse().unwrap_or(c.step).max(1),
                "margin" => c.margin = value.parse().unwrap_or(c.margin).max(0),
                "follow" => c.follow = value.parse().unwrap_or(c.follow),
                "follow_threshold" => c.follow_threshold = value.parse().unwrap_or(c.follow_threshold).clamp(1, 100),
                "fit_pad" => c.fit_pad = value.parse().unwrap_or(c.fit_pad).clamp(0, 300),
                "edge" => c.edge = value.parse().unwrap_or(c.edge).max(0),
                "edge_speed" => c.edge_speed = value.parse().unwrap_or(c.edge_speed).clamp(0, 120),
                "speed" => {
                    if let Ok(n) = value.parse::<f64>() {
                        if n.is_finite() && n > 0.0 { c.speed = n.clamp(0.1, 6.0); }
                    }
                }
                "inertia" => {
                    if let Ok(n) = value.parse::<f64>() {
                        if n.is_finite() { c.inertia = n.clamp(0.0, 0.96); }
                    }
                }
                "touchpad_speed" => {
                    if let Ok(n) = value.parse::<f64>() {
                        if n.is_finite() && n > 0.0 { c.touchpad_speed = n.clamp(0.2, 8.0); }
                    }
                }
                "touchpad_zoom" => {
                    if let Ok(n) = value.parse::<f64>() {
                        if n.is_finite() && n > 0.0 { c.touchpad_zoom = n.clamp(0.2, 4.0); }
                    }
                }
                "touchpad_invert" => c.touchpad_invert = value.parse().unwrap_or(c.touchpad_invert),
                "touchpad_pinch" => c.touchpad_pinch = value.parse().unwrap_or(c.touchpad_pinch),
                "touchpad_swipe_fingers" => {
                    if let Ok(n) = value.parse::<i32>() {
                        if n == 0 || n == 3 || n == 4 { c.touchpad_swipe_fingers = n; }
                    }
                }
                "zoom_step" | "zoom_min" | "zoom_max" => {
                    let Ok(n) = value.parse::<f64>() else { continue };
                    if !n.is_finite() || n <= 0.0 { continue; }
                    match key.trim() {
                        "zoom_step" if n > 1.0 => c.zoom_step = n,
                        "zoom_min" => c.zoom_min = n,
                        "zoom_max" => c.zoom_max = n,
                        _ => {}
                    }
                }
                "zoom_cursor" => c.zoom_cursor = value.parse().unwrap_or(c.zoom_cursor),
                "anim_mode" => match value {
                    "instant" => c.anim_mode = AnimMode::Instant,
                    "smooth" => c.anim_mode = AnimMode::Smooth,
                    _ => {}
                },
                "anim_curve" => match value {
                    "quint" => c.anim_curve = AnimCurve::Quint,
                    "cubic" => c.anim_curve = AnimCurve::Cubic,
                    "smooth" => c.anim_curve = AnimCurve::Smooth,
                    _ => {}
                },
                "zoom_ms" => c.zoom_ms = value.parse().unwrap_or(c.zoom_ms).min(800),
                "camera_ms" => c.camera_ms = value.parse().unwrap_or(c.camera_ms).min(800),
                "snap" => c.snap = value.parse().unwrap_or(c.snap).clamp(0, 200),
                "auto_snap" => c.auto_snap = value.parse().unwrap_or(c.auto_snap),
                "gap" => c.gap = value.parse().unwrap_or(c.gap).clamp(0, 200),
                "grid" => c.grid = value.parse().unwrap_or(c.grid).clamp(0, 400),
                "invert" => c.invert = value.parse().unwrap_or(c.invert),
                _ => {}
            }
        }
        if c.zoom_min > c.zoom_max {
            (c.zoom_min, c.zoom_max) = (Self::default().zoom_min, Self::default().zoom_max);
        }
        c
    }

    pub fn load() -> Config {
        let dir = std::env::var("XDG_CONFIG_HOME")
            .unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default()));
        std::fs::read_to_string(format!("{dir}/hypr-canvas/config")).map(|t| Config::parse(&t)).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_settings_ignore_invalid_factors_and_inverted_limits() {
        let c = Config::parse("zoom_step=1.5\nzoom_min=0.125\nzoom_max=8");
        assert_eq!((c.zoom_step, c.zoom_min, c.zoom_max), (1.5, 0.125, 8.0));
        let c = Config::parse("zoom_step=NaN\nzoom_min=5\nzoom_max=0.5");
        assert_eq!((c.zoom_step, c.zoom_min, c.zoom_max), (1.25, 0.25, 2.0));
    }

    #[test]
    fn alignment_settings_are_clamped() {
        let c = Config::parse("snap = 999\ngap = -5\ngrid = 40\nanim_mode = instant\nzoom_ms = 9999");
        assert_eq!((c.snap, c.gap, c.grid, c.anim_mode, c.zoom_ms), (200, 0, 40, AnimMode::Instant, 800));
        assert_eq!((Config::default().snap, Config::default().gap, Config::default().grid), (24, 12, 0));
    }

    #[test]
    fn parses_known_keys_and_ignores_the_rest() {
        let c = Config::parse("step = 90 # px\nfollow=false\nspeed = nope\nunknown = 1\n# c\n");
        assert_eq!((c.step, c.follow, c.speed), (90, false, 1.4));
    }
}
