//! `key = value` file at ~/.config/hypr-canvas/config. Missing file or keys mean defaults.

pub struct Config {
    pub step: i32,        // px of a keyboard pan or window move
    pub margin: i32,      // windows this close to the screen are kept in place during a pan
    pub follow: bool,     // center the camera on a window that gets focus off screen
    pub edge: i32,        // px from the screen edge where a dragged window starts pushing the canvas
    pub speed: f64,       // cursor-to-canvas ratio of the desktop drag
    pub zoom_step: f64,
    pub zoom_min: f64,
    pub zoom_max: f64,
    pub invert: bool,
    pub snap: i32,        // px within which a moved window lines up with a neighbour; 0 turns snapping off
    pub gap: i32,         // px kept between windows when snapping and tidying
    pub grid: i32,        // px of the fallback grid for snapping; 0 for none
}

impl Default for Config {
    fn default() -> Self {
        Self { step: 400, margin: 240, follow: true, edge: 10, speed: 1.6, invert: false, zoom_step: 1.25, zoom_min: 0.25, zoom_max: 2.0, snap: 16, gap: 12, grid: 0 }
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
                "edge" => c.edge = value.parse().unwrap_or(c.edge).max(0),
                "speed" => c.speed = value.parse().unwrap_or(c.speed),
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
                "snap" => c.snap = value.parse().unwrap_or(c.snap).clamp(0, 200),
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
        let c = Config::parse("snap = 999\ngap = -5\ngrid = 40");
        assert_eq!((c.snap, c.gap, c.grid), (200, 0, 40));
        assert_eq!((Config::default().snap, Config::default().gap, Config::default().grid), (16, 12, 0));
    }

    #[test]
    fn parses_known_keys_and_ignores_the_rest() {
        let c = Config::parse("step = 90 # px\nfollow=false\nspeed = nope\nunknown = 1\n# c\n");
        assert_eq!((c.step, c.follow, c.speed), (90, false, 1.6));
    }
}
