//! Körperzylinder für die Anordnungspunkte: Ringe an Brust, Taille und Hüfte
//! sowie Achsen und Radien von Ober- und Unterarm, Oberschenkel und Unterschenkel.
//!
//! Alles wird nur aus `AvatarData::positions`, `indices` und `landmarks`
//! abgeleitet (Blick in +z, linke Körperseite bei +x), damit es für die
//! eingebaute Puppe ebenso wie für importierte Figuren gilt.

use crate::{AvatarData, Landmarks};
use glam::Vec3;

/// Waagrechter Schnitt durch den Rumpf.
#[derive(Clone, Copy, Debug)]
pub struct BodyRing {
    pub y: f32,
    /// Mitte in x und z
    pub center: [f32; 2],
    /// halbe Breite (x) und halbe Tiefe (z)
    pub radius: [f32; 2],
}

/// Gliedmaßenabschnitt als Kapsel von `top` nach `bottom`.
#[derive(Clone, Copy, Debug)]
pub struct Limb {
    pub top: Vec3,
    pub bottom: Vec3,
    pub radius: f32,
    /// Waagerechter Versatz der Querschnittsmitte in halber Länge gegenüber der
    /// Achse (m): Die Wade liegt hinter der Linie Knie–Knöchel.
    pub bulge: Vec3,
}

impl Limb {
    /// Einheitsvektor von unten nach oben.
    pub fn up(&self) -> Vec3 {
        (self.top - self.bottom).normalize_or(Vec3::Y)
    }
}

/// Alle Körperbezüge; Felder mit `[links, rechts]`.
#[derive(Clone, Copy, Debug)]
pub struct BodyFrames {
    pub landmarks: Landmarks,
    pub chest: BodyRing,
    pub waist: BodyRing,
    pub hip: BodyRing,
    /// Schritthöhe (m)
    pub crotch_y: f32,
    pub upper_arm: [Limb; 2],
    pub forearm: [Limb; 2],
    pub thigh: [Limb; 2],
    pub shin: [Limb; 2],
}

/// Richtung des Unterarms: Mitte der Hautpunkte in einer Kugelschale um den
/// Ellbogen, die nach außen vom Rumpf weg und grob in Richtung Oberarm liegen.
/// In der A-Pose ist der Ellbogen leicht gebeugt; die bloße Verlängerung des
/// Oberarms liefe neben dem Unterarm vorbei. Ohne passende Punkte bleibt es bei
/// der Verlängerung.
fn forearm_dir(av: &AvatarData, a: crate::Arm) -> Vec3 {
    let up = (a.elbow - a.shoulder).normalize_or(-Vec3::Y);
    let side = (a.elbow.x - a.shoulder.x).signum();
    let (mut sum, mut n) = (Vec3::ZERO, 0usize);
    for &p in &av.positions {
        let d = p - a.elbow;
        let r = d.length();
        if !(0.14..0.22).contains(&r) || (p.x - a.elbow.x) * side < -0.02 {
            continue;
        }
        if d.dot(up) > 0.6 * r {
            sum += p;
            n += 1;
        }
    }
    if n < 8 {
        return up;
    }
    let dir = (sum / n as f32 - a.elbow).normalize_or(up);
    // nur eine Beugung bis 45° glauben
    if dir.dot(up) < std::f32::consts::FRAC_1_SQRT_2 {
        up
    } else {
        dir
    }
}

/// Schnittpunkte (x, z) der Dreieckskanten mit der Ebene y = `y`.
fn slice(av: &AvatarData, y: f32) -> Vec<[f32; 2]> {
    let p = &av.positions;
    let mut out = Vec::new();
    for t in av.indices.as_chunks::<3>().0 {
        for k in 0..3 {
            let (a, b) = (p[t[k] as usize], p[t[(k + 1) % 3] as usize]);
            if (a.y - y) * (b.y - y) < 0.0 {
                let s = (y - a.y) / (b.y - a.y);
                out.push([a.x + (b.x - a.x) * s, a.z + (b.z - a.z) * s]);
            }
        }
    }
    out
}

fn ring_of(points: &[[f32; 2]], y: f32, fallback: BodyRing) -> BodyRing {
    if points.len() < 3 {
        return BodyRing { y, ..fallback };
    }
    let (mut lo, mut hi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
    for q in points {
        for k in 0..2 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    BodyRing {
        y,
        center: [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0],
        radius: [(hi[0] - lo[0]) / 2.0, (hi[1] - lo[1]) / 2.0],
    }
}

/// Mittlerer Abstand der Figurpunkte zur Achse a..b (nur Punkte im mittleren
/// Bereich der Achse und näher als `cap`).
fn limb_radius(av: &AvatarData, a: Vec3, b: Vec3, cap: f32, fallback: f32) -> f32 {
    let ab = b - a;
    let len2 = ab.length_squared().max(1e-9);
    let mut d: Vec<f32> = av
        .positions
        .iter()
        .filter_map(|p| {
            let t = (*p - a).dot(ab) / len2;
            if !(0.25..=0.75).contains(&t) {
                return None;
            }
            let r = (*p - (a + ab * t)).length();
            (r < cap).then_some(r)
        })
        .collect();
    if d.len() < 4 {
        return fallback;
    }
    d.sort_by(f32::total_cmp);
    // oberes Viertel: die Hülle, nicht innere Punkte
    d[d.len() * 3 / 4]
}

/// Leitet die Körperzylinder aus der Figur ab.
pub fn body_frames(av: &AvatarData) -> BodyFrames {
    let lm = av.landmarks;
    let (mut min_y, mut max_y) = (f32::INFINITY, f32::NEG_INFINITY);
    for p in &av.positions {
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    if !min_y.is_finite() {
        (min_y, max_y) = (0.0, 1.75);
    }
    let h = (max_y - min_y).max(0.1);
    let [cx, cz] = lm.torso_center;
    // Rumpfbreite ohne Arme: bis knapp vor die Schultergelenke
    let half_width = (lm.arm_left.shoulder.x - cx)
        .abs()
        .min((lm.arm_right.shoulder.x - cx).abs())
        .max(0.05 * h)
        * 1.05;
    let torso = |y: f32| -> Vec<[f32; 2]> {
        slice(av, y)
            .into_iter()
            .filter(|q| (q[0] - cx).abs() < half_width)
            .collect()
    };

    // Schritt: unterste Höhe, ab der der Rumpfschnitt die Mittelachse wieder kreuzt
    let crosses_middle = |y: f32| {
        let s = torso(y);
        s.iter().any(|q| (q[0] - cx).abs() < 0.01 * h)
    };
    let mut crotch_y = min_y + 0.47 * h;
    let (start, end) = (min_y + 0.3 * h, min_y + 0.6 * h);
    if !crosses_middle(start) {
        let mut y = start;
        while y < end {
            if crosses_middle(y) {
                crotch_y = y;
                break;
            }
            y += 0.0025 * h;
        }
    }

    let fallback = BodyRing {
        y: 0.0,
        center: [cx, cz],
        radius: [lm.torso_radius, lm.torso_radius * 0.75],
    };
    let span = lm.shoulder_y - crotch_y;
    let ring = |f: f32| {
        let y = crotch_y + f * span;
        ring_of(&torso(y), y, fallback)
    };
    let chest = ring(0.72);
    let waist = ring(0.42);
    let hip = ring(0.16);

    // Arme: Schulter und Ellbogen aus den Bezugspunkten, Handgelenk in Verlängerung
    let arms = [lm.arm_left, lm.arm_right];
    let upper_arm = arms.map(|a| Limb {
        top: a.shoulder,
        bottom: a.elbow,
        radius: limb_radius(av, a.shoulder, a.elbow, lm.arm_radius * 1.5, lm.arm_radius),
        bulge: Vec3::ZERO,
    });
    let forearm = arms.map(|a| {
        let wrist = a.elbow + forearm_dir(av, a) * 0.15 * h;
        Limb {
            top: a.elbow,
            bottom: wrist,
            radius: limb_radius(av, a.elbow, wrist, lm.arm_radius * 1.5, lm.arm_radius * 0.8),
            bulge: Vec3::ZERO,
        }
    });

    // Beine: Mitte je Seite in Schnitten unterhalb des Schritts
    let leg_center = |y: f32, left: bool| -> Vec3 {
        let pts: Vec<[f32; 2]> = slice(av, y)
            .into_iter()
            .filter(|q| {
                let dx = q[0] - cx;
                (if left { dx > 0.0 } else { dx < 0.0 }) && dx.abs() < hip.radius[0] * 1.3
            })
            .collect();
        if pts.is_empty() {
            let s = if left { 1.0 } else { -1.0 };
            return Vec3::new(cx + s * hip.radius[0] * 0.5, y, cz);
        }
        let r = ring_of(&pts, y, fallback);
        Vec3::new(r.center[0], y, r.center[1])
    };
    let knee_y = min_y + 0.6 * (crotch_y - min_y);
    let ankle_y = min_y + 0.08 * (crotch_y - min_y);
    let legs = [true, false].map(|left| {
        let top = leg_center(crotch_y - 0.02 * h, left);
        let knee = leg_center(knee_y, left);
        let ankle = leg_center(ankle_y, left);
        let top = Vec3::new(top.x, hip.y, top.z);
        let r_fallback = hip.radius[0] * 0.5;
        let bulge = |a: Vec3, b: Vec3| {
            let m = (a + b) * 0.5;
            let c = leg_center(m.y, left);
            Vec3::new(c.x - m.x, 0.0, c.z - m.z)
        };
        (
            Limb {
                top,
                bottom: knee,
                radius: limb_radius(av, top, knee, r_fallback * 1.6, r_fallback),
                bulge: bulge(top, knee),
            },
            Limb {
                top: knee,
                bottom: ankle,
                radius: limb_radius(av, knee, ankle, r_fallback * 1.3, r_fallback * 0.7),
                bulge: bulge(knee, ankle),
            },
        )
    });

    BodyFrames {
        landmarks: lm,
        chest,
        waist,
        hip,
        crotch_y,
        upper_arm,
        forearm,
        thigh: legs.map(|l| l.0),
        shin: legs.map(|l| l.1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_mannequin;

    #[test]
    fn puppe_hat_plausible_koerperzylinder() {
        let b = body_frames(&build_mannequin());
        println!("{b:#?}");
        // Schritt zwischen Knie und Hüftgelenk der Puppe (0,88 m)
        assert!(b.crotch_y > 0.7 && b.crotch_y < 0.9, "{}", b.crotch_y);
        assert!(b.hip.y < b.waist.y && b.waist.y < b.chest.y);
        for r in [b.chest, b.waist, b.hip] {
            assert!(r.radius[0] > 0.08 && r.radius[0] < 0.25, "{r:?}");
            assert!(r.radius[1] > 0.05 && r.radius[1] < 0.2, "{r:?}");
            assert!(r.center[0].abs() < 0.01);
        }
        assert!(b.thigh[0].top.x > 0.03 && b.thigh[1].top.x < -0.03);
        for l in b
            .thigh
            .iter()
            .chain(&b.shin)
            .chain(&b.upper_arm)
            .chain(&b.forearm)
        {
            assert!(l.radius > 0.02 && l.radius < 0.12, "{l:?}");
            assert!(l.top.y > l.bottom.y, "{l:?}");
        }
        assert!(b.thigh[0].radius > b.shin[0].radius);
    }
}
