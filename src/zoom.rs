use crate::config::Config;
use crate::model::Rect;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    In,
    Out,
    Set(f64),
    Reset,
}

#[derive(Clone, Copy)]
pub struct Zoom(pub(crate) f64);

impl Default for Zoom {
    fn default() -> Self {
        Self(1.0)
    }
}

impl Zoom {
    pub fn changed(self, action: Action, cfg: &Config) -> Self {
        let factor = match action {
            Action::In => self.0 * cfg.zoom_step,
            Action::Out => self.0 / cfg.zoom_step,
            Action::Set(s) => s,
            Action::Reset => 1.0,
        };
        Self(factor.clamp(cfg.zoom_min, cfg.zoom_max))
    }

    pub fn distance(self, pixels: i32) -> i32 {
        (pixels as f64 / self.0).round() as i32
    }

    pub fn to_screen(
        self,
        world: (f64, f64),
        camera: (i32, i32),
        center: (i32, i32),
    ) -> (f64, f64) {
        (
            (world.0 - camera.0 as f64) * self.0 + center.0 as f64,
            (world.1 - camera.1 as f64) * self.0 + center.1 as f64,
        )
    }

    pub fn to_world(
        self,
        screen: (f64, f64),
        camera: (i32, i32),
        center: (i32, i32),
    ) -> (f64, f64) {
        (
            (screen.0 - center.0 as f64) / self.0 + camera.0 as f64,
            (screen.1 - center.1 as f64) / self.0 + camera.1 as f64,
        )
    }

    // IPC positions already include camera translation. Undo only the plugin's scale.
    pub fn viewport(self, rect: Rect, center: (i32, i32)) -> Rect {
        let lo = self.to_world((rect.x as f64, rect.y as f64), center, center);
        let hi = self.to_world((rect.right() as f64, rect.bottom() as f64), center, center);
        let (x, y) = (lo.0.floor() as i32, lo.1.floor() as i32);
        Rect::new(
            x,
            y,
            (hi.0.ceil() as i32).saturating_sub(x),
            (hi.1.ceil() as i32).saturating_sub(y),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_about_an_offset_monitor() {
        let center = (2200, -50);
        let camera = (100, 60);
        for s in [0.25, 1.0, 1.25, 2.0] {
            let z = Zoom(s);
            let screen = z.to_screen((116.0, 36.0), camera, center);
            assert_eq!(screen, (2200.0 + 16.0 * s, -50.0 - 24.0 * s));
            assert_eq!(z.to_world(screen, camera, center), (116.0, 36.0));
        }
    }

    #[test]
    fn clamps_commands_and_scales_pixel_distances() {
        let cfg = Config::default();
        let z = Zoom::default().changed(Action::In, &cfg);
        assert_eq!(z.0, 1.25);
        assert_eq!(z.changed(Action::Out, &cfg).0, 1.0);
        assert_eq!(z.changed(Action::Set(5.0), &cfg).0, 2.0);
        assert_eq!(z.changed(Action::Set(0.0), &cfg).0, 0.25);
        assert_eq!(z.changed(Action::Reset, &cfg).0, 1.0);
        assert_eq!((z.distance(400), z.distance(240)), (320, 192));
    }
}
