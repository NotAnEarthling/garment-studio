//! Ausgangslage: jedes Teil wird um den Zylinder seines Anordnungspunkts gebogen.

use glam::Vec3;
use gs_avatar::BodyFrames;
use gs_mesh::GarmentMesh;
use gs_model::{Placement, PlacementSlot, Project};

#[derive(Clone, Copy, Debug)]
pub struct SlotFrame {
    /// Punkt auf der Zylinderachse, auf den der 2D-Ursprung fällt
    pub center: Vec3,
    /// Achsrichtung (2D-y)
    pub axis: Vec3,
    /// nach außen zeigende Richtung bei u = 0
    pub normal: Vec3,
    /// Halbachse in Richtung `normal` (m)
    pub radius: f32,
    /// Halbachse quer dazu (m); gleich `radius` für einen Kreiszylinder
    pub radius_side: f32,
}

/// Zylinder um eine Gliedmaße; die Normale zeigt so weit wie möglich in `toward`.
fn limb_frame(center: Vec3, axis: Vec3, toward: Vec3, radius: f32) -> SlotFrame {
    let n = toward - axis * toward.dot(axis);
    let normal = if n.length_squared() > 1e-6 {
        n.normalize()
    } else {
        axis.any_orthonormal_vector()
    };
    SlotFrame {
        center,
        axis,
        normal,
        radius,
        radius_side: radius,
    }
}

/// Zylinder des Anordnungspunkts. Der 2D-Ursprung des Teils (plus `offset`)
/// fällt auf `center`, 2D-y läuft entlang `axis`.
pub fn slot_frame(body: &BodyFrames, placement: &Placement) -> SlotFrame {
    let lm = &body.landmarks;
    let extra = placement.distance as f32 / 1000.0;
    // Rumpf: gemeinsamer Zylinder auf Schulterhöhe, Normale je Seite
    let torso = |normal: Vec3| SlotFrame {
        center: Vec3::new(lm.torso_center[0], lm.shoulder_y, lm.torso_center[1]),
        axis: Vec3::Y,
        normal,
        radius: lm.torso_radius + extra,
        radius_side: lm.torso_radius + extra,
    };
    // Abstand der Beinteile zur Hülle, damit sie nicht in der Figur starten
    let leg_gap = 0.03;
    use PlacementSlot as S;
    match placement.slot {
        S::Front => torso(Vec3::Z),
        S::Back => torso(-Vec3::Z),
        // Seiten: unterhalb der Achsel, damit die Teile nicht im Arm starten
        S::SideLeft | S::SideRight => SlotFrame {
            center: Vec3::new(lm.torso_center[0], body.chest.y, lm.torso_center[1]),
            axis: Vec3::Y,
            normal: if placement.slot == S::SideLeft {
                Vec3::X
            } else {
                -Vec3::X
            },
            radius: body.chest.radius[0].max(body.hip.radius[0]) + leg_gap + extra,
            radius_side: body.chest.radius[1].max(body.hip.radius[1]) + leg_gap + extra,
        },
        S::ArmLeft | S::ArmRight => {
            let arm = if placement.slot == S::ArmLeft {
                lm.arm_left
            } else {
                lm.arm_right
            };
            let axis = (arm.shoulder - arm.elbow).normalize();
            limb_frame(arm.shoulder, axis, Vec3::Y, lm.arm_radius + extra)
        }
        S::ForearmLeft | S::ForearmRight => {
            let l = body.forearm[usize::from(placement.slot == S::ForearmRight)];
            limb_frame(l.top, l.up(), Vec3::Y, l.radius + leg_gap + extra)
        }
        S::LegLeftFront | S::LegLeftBack | S::LegRightFront | S::LegRightBack => {
            let right = matches!(placement.slot, S::LegRightFront | S::LegRightBack);
            let front = matches!(placement.slot, S::LegLeftFront | S::LegRightFront);
            let l = body.thigh[usize::from(right)];
            let toward = if front { Vec3::Z } else { -Vec3::Z };
            limb_frame(l.top, l.up(), toward, l.radius + leg_gap + extra)
        }
    }
}

/// Legt einen 2D-Punkt (mm) um den Zylinder des Anordnungspunkts. 2D-x wird
/// als Bogenlänge abgerollt, auch auf einem elliptischen Zylinder.
pub fn wrap_point(f: &SlotFrame, x: f64, y: f64) -> Vec3 {
    let r = f.axis.cross(f.normal);
    let (u, v) = (x as f32 / 1000.0, y as f32 / 1000.0);
    let (a, b) = (f.radius_side, f.radius);
    let phi = if (a - b).abs() < 1e-6 {
        u / b
    } else {
        // Winkel zur Bogenlänge |u| schrittweise suchen
        let target = u.abs();
        let step = 0.002f32;
        let (mut phi, mut len) = (0.0f32, 0.0f32);
        while len < target && phi < 2.0 * std::f32::consts::PI {
            let mid = phi + step / 2.0;
            let ds = (a * mid.cos()).hypot(b * mid.sin()) * step;
            if len + ds >= target {
                phi += step * (target - len) / ds;
                len = target;
            } else {
                phi += step;
                len += ds;
            }
        }
        phi * u.signum()
    };
    f.center + f.axis * v + r * (phi.sin() * a) + f.normal * (phi.cos() * b)
}

/// Rumpfteile, die erst unterhalb der Brust beginnen (Röcke, Hosenbund), werden
/// eng um Taille und Hüfte gelegt statt um den weiten Schulterzylinder.
fn fit_lower_torso(
    frame: &mut SlotFrame,
    body: &BodyFrames,
    slot: PlacementSlot,
    top: f32,
    extra: f32,
) {
    use PlacementSlot as S;
    if !matches!(slot, S::Front | S::Back | S::SideLeft | S::SideRight) || top > body.chest.y {
        return;
    }
    let gap = 0.025 + extra;
    let wide = body.hip.radius[0].max(body.waist.radius[0]) + gap;
    let deep = body.hip.radius[1].max(body.waist.radius[1]) + gap;
    let (n, side) = if matches!(slot, S::Front | S::Back) {
        (deep, wide)
    } else {
        (wide, deep)
    };
    frame.radius = n;
    frame.radius_side = side;
}

/// Zusätzlicher Abstand je Lage beim Anordnen (m).
pub const LAYER_GAP: f32 = 0.012;

/// Ausgangslage aller Netzpunkte in 3D (m).
pub fn place_garment(project: &Project, mesh: &GarmentMesh, body: &BodyFrames) -> Vec<Vec3> {
    let mut out = vec![Vec3::ZERO; mesh.vertex_count()];
    for info in &mesh.pieces {
        let piece = project
            .piece(&info.piece_id)
            .expect("Teil im Netz fehlt im Projekt");
        let mut frame = slot_frame(body, &piece.placement);
        let [ox, oy] = piece.placement.offset;
        let range = info.vertex_start..info.vertex_start + info.vertex_count;
        let top = range
            .clone()
            .map(|v| mesh.rest2d[v][1])
            .fold(f64::NEG_INFINITY, f64::max);
        let top_world = frame.center.y + ((top + oy) / 1000.0) as f32;
        fit_lower_torso(
            &mut frame,
            body,
            piece.placement.slot,
            top_world,
            piece.placement.distance as f32 / 1000.0,
        );
        // höhere Lagen weiter außen anlegen
        let lift = LAYER_GAP * piece.layer as f32;
        frame.radius += lift;
        frame.radius_side += lift;
        for v in range {
            let p = mesh.rest2d[v];
            out[v] = wrap_point(&frame, p[0] + ox, p[1] + oy);
        }
    }
    out
}
