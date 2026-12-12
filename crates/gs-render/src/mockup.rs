//! Bildausgabe für den schnellen Entwurf: feste Ansichten, Kamera passend um das
//! Kleidungsstück, Bildgrößen bis 4K.

use crate::OrbitCamera;
use glam::Vec3;

/// Feste Ansichten: Name und Drehung um die Hochachse (Bogenmaß).
pub const VIEWS: [(&str, f32); 4] = [
    ("vorn", 0.0),
    ("schraeg", 0.6),
    ("seite", std::f32::consts::FRAC_PI_2),
    ("hinten", std::f32::consts::PI),
];

/// Bildgrößen für die Ausgabe (Name, Breite, Höhe).
pub const SIZES: [(&str, u32, u32); 5] = [
    ("Full HD 1920 × 1080", 1920, 1080),
    ("4K 3840 × 2160", 3840, 2160),
    ("4K hoch 2160 × 3840", 2160, 3840),
    ("Quadrat 2048 × 2048", 2048, 2048),
    ("Quadrat 4096 × 4096", 4096, 4096),
];

/// Kamera, die alle Punkte mit Rand `margin` (Anteil, z. B. 0,12) ins Bild nimmt.
pub fn frame_camera(
    points: impl IntoIterator<Item = Vec3>,
    yaw: f32,
    pitch: f32,
    aspect: f32,
    margin: f32,
) -> OrbitCamera {
    let base = OrbitCamera::default();
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    let mut any = false;
    for p in points {
        if p.is_finite() {
            min = min.min(p);
            max = max.max(p);
            any = true;
        }
    }
    if !any {
        return OrbitCamera { yaw, pitch, ..base };
    }
    let center = (min + max) * 0.5;
    // Kugel um die Hülle, damit jede Drehung passt
    let radius = ((max - min) * 0.5).length().max(0.05);
    let half_v = base.fov_y * 0.5;
    let half_h = (half_v.tan() * aspect.max(0.1)).atan();
    let half = half_v.min(half_h);
    // Abstand, bei dem die Kugel den engeren Bildwinkel genau füllt; Rand dazu
    let distance = radius / half.sin() * (1.0 + margin.max(0.0)) * 0.82;
    OrbitCamera {
        target: center,
        yaw,
        pitch,
        distance,
        ..base
    }
}

/// Kamera für eine Drehung um das Kleidungsstück: `k` von `n` Bildern.
pub fn turntable(base: &OrbitCamera, k: usize, n: usize) -> OrbitCamera {
    OrbitCamera {
        yaw: base.yaw + std::f32::consts::TAU * k as f32 / n.max(1) as f32,
        ..*base
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breites_bild_rueckt_naeher() {
        let pts = [Vec3::new(-0.3, 0.8, -0.15), Vec3::new(0.3, 1.5, 0.15)];
        let tall = frame_camera(pts, 0.0, 0.0, 0.5, 0.1);
        let wide = frame_camera(pts, 0.0, 0.0, 16.0 / 9.0, 0.1);
        assert!(wide.distance < tall.distance);
        assert!((wide.target - Vec3::new(0.0, 1.15, 0.0)).length() < 1e-5);
    }
}
