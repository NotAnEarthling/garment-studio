//! Wind als Vorschau: Luft strömt mit wechselnden Böen und zieht den Stoff über einen
//! Luftwiderstand mit (Beschleunigung proportional zur Geschwindigkeit des Stoffs
//! gegenüber der Luft). Dieselbe Formel steht in `xpbd.wgsl`.

use glam::Vec3;

/// Kehrwert der Zeit, in der freier Stoff die Luftgeschwindigkeit annimmt (1/s). Bei 5 m/s
/// drückt der Wind ruhenden Stoff mit etwa 0,3 g; mehr (vorher 2,5, also 1,3 g) zerknittert
/// ein anliegendes Shirt, weil der Widerstand auch längs der Stoffbahn zieht.
pub const WIND_DRAG: f32 = 0.6;

/// Wind: mittlere Geschwindigkeit (m/s) und Böigkeit (0 = gleichmäßig, 1 = stark böig).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wind {
    pub velocity: [f32; 3],
    pub gust: f32,
}

impl Wind {
    pub fn is_calm(&self) -> bool {
        self.velocity == [0.0; 3] && self.gust <= 0.0
    }

    /// Wind aus einer Richtung (Grad um die Hochachse, 0 = von vorn, also in −z der
    /// Figur entgegen) mit `speed` m/s.
    pub fn from_direction(deg: f32, speed: f32, gust: f32) -> Self {
        let a = deg.to_radians();
        Self {
            velocity: [-a.sin() * speed, 0.0, -a.cos() * speed],
            gust: gust.clamp(0.0, 1.0),
        }
    }
}

impl Wind {
    /// Fahrtwind beim Gehen mit `speed` m/s nach vorn (+z): die Luft strömt der Figur
    /// entgegen. Böen wirken auf die Summe.
    pub fn with_headwind(mut self, speed: f32) -> Self {
        self.velocity[2] -= speed;
        self
    }
}

/// Luftgeschwindigkeit am Ort `p` zur Zeit `t`.
pub fn wind_at(w: &Wind, p: Vec3, t: f32) -> Vec3 {
    let v = Vec3::from(w.velocity);
    let g = w.gust;
    let gust = 1.0
        + g * (0.6 * (1.3 * t + 2.1 * p.x + 1.7 * p.z).sin()
            + 0.4 * (2.9 * t - 3.1 * p.y + 1.1 * p.x).sin());
    let swirl = Vec3::new(
        (3.7 * t + 4.1 * p.y + 2.3 * p.z).sin(),
        0.5 * (2.3 * t + 3.3 * p.x).sin(),
        (3.1 * t + 2.7 * p.x + 3.9 * p.y).sin(),
    );
    v * gust + swirl * (g * v.length().max(0.5) * 0.12)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wind_von_vorn_blaest_nach_hinten() {
        let w = Wind::from_direction(0.0, 4.0, 0.0);
        let v = wind_at(&w, Vec3::new(0.1, 1.2, 0.0), 0.7);
        assert!((v - Vec3::new(0.0, 0.0, -4.0)).length() < 1e-5);
        assert!(Wind::default().is_calm());
        // Böen ändern die Stärke über die Zeit
        let b = Wind::from_direction(90.0, 4.0, 1.0);
        let s: Vec<f32> = (0..20)
            .map(|k| wind_at(&b, Vec3::ZERO, k as f32 * 0.3).length())
            .collect();
        let (lo, hi) = s
            .iter()
            .fold((f32::MAX, 0.0f32), |(a, b), &x| (a.min(x), b.max(x)));
        assert!(hi - lo > 1.0, "{lo} … {hi}");
    }
}
