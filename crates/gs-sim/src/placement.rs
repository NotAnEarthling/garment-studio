//! Ausgangslage: jedes Teil wird um den Zylinder seines Anordnungspunkts gebogen.

use glam::{Quat, Vec3};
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
            // Hosenteile reichen über das Bein hinaus bis zur Taille und in den
            // Schritt: elliptischer Zylinder, der vorn und hinten vor Bauch und Gesäß
            // liegt und innen bis zur Körpermitte reicht, ohne ins andere Bein zu ragen
            let hip = body.hip;
            let depth = hip.radius[1] + (l.top.z - hip.center[1]).abs() + 0.02;
            let side = (l.top.x - hip.center[0]).abs();
            let mut f = limb_frame(
                l.top,
                l.up(),
                toward,
                (l.radius + leg_gap).max(depth) + extra,
            );
            f.radius_side = (l.radius + leg_gap).max(side) + extra;
            f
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

/// Unterer Abschnitt einer Gliedmaße für Teile, die über Ellbogen oder Knie
/// hinausreichen (lange Ärmel, Hosenbeine): (Länge des oberen Abschnitts in m,
/// Zylinder des unteren Abschnitts mit Ursprung am Gelenk).
fn lower_limb(
    body: &BodyFrames,
    frame: &SlotFrame,
    slot: PlacementSlot,
) -> Option<(f32, SlotFrame)> {
    use PlacementSlot as S;
    let (joint, lower) = match slot {
        S::ArmLeft | S::ArmRight => {
            let arm = if slot == S::ArmLeft {
                body.landmarks.arm_left
            } else {
                body.landmarks.arm_right
            };
            (arm.elbow, body.forearm[usize::from(slot == S::ArmRight)])
        }
        S::LegLeftFront | S::LegLeftBack | S::LegRightFront | S::LegRightBack => {
            let right = matches!(slot, S::LegRightFront | S::LegRightBack);
            let thigh = body.thigh[usize::from(right)];
            (thigh.bottom, body.shin[usize::from(right)])
        }
        _ => return None,
    };
    // Abstand vom Ursprung des Teils bis zum Gelenk entlang der oberen Achse
    let upper = (frame.center - joint).dot(frame.axis);
    if upper <= 0.01 {
        return None;
    }
    let axis = lower.up();
    // gleiche Seite nach außen wie oben, damit die Teile am Gelenk nicht verdreht sind
    let mut f = limb_frame(joint, axis, frame.normal, frame.radius);
    f.radius_side = frame.radius_side;
    Some((upper, f))
}

/// Teile, die mit Heftstichen auf ein Teil desselben Anordnungspunkts gesetzt
/// sind (aufgesetzte Taschen), liegen auf dessen Zylinder statt auf einem eigenen.
fn tacked_base<'a>(project: &'a Project, piece: &gs_model::Piece) -> Option<&'a gs_model::Piece> {
    project.trims.tacks.iter().find_map(|t| {
        let other = if t.a_piece == piece.id {
            &t.b_piece
        } else if t.b_piece == piece.id {
            &t.a_piece
        } else {
            return None;
        };
        project
            .piece(other)
            .filter(|o| o.placement.slot == piece.placement.slot && o.layer < piece.layer)
    })
}

/// So weit muss ein Teil über Ellbogen oder Knie hinausreichen, damit es dort
/// abknickt (m).
const LONG_LIMB: f32 = 0.08;
/// Halbe Länge des Übergangs zwischen oberem und unterem Zylinder am Gelenk (m).
const JOINT_BLEND: f32 = 0.06;
/// Größter Radius eines langen Ärmels beim Anlegen (m).
const MAX_SLEEVE_RADIUS: f32 = 0.09;

/// Breite eines Teils je Höhe (2D, 10-mm-Streifen): kleinstes und größtes x.
struct RowExtent {
    y0: f64,
    rows: Vec<(f64, f64)>,
}

impl RowExtent {
    fn at(&self, y: f64) -> (f64, f64) {
        let i = (((y - self.y0) / 10.0).floor().max(0.0) as usize).min(self.rows.len() - 1);
        self.rows[i]
    }
}

fn row_extent(mesh: &GarmentMesh, range: std::ops::Range<usize>) -> RowExtent {
    let y0 = range
        .clone()
        .map(|v| mesh.rest2d[v][1])
        .fold(f64::INFINITY, f64::min);
    let y1 = range
        .clone()
        .map(|v| mesh.rest2d[v][1])
        .fold(f64::NEG_INFINITY, f64::max);
    let n = (((y1 - y0) / 10.0).floor() as usize + 1).max(1);
    let mut rows = vec![(f64::INFINITY, f64::NEG_INFINITY); n];
    for v in range {
        let [x, y] = mesh.rest2d[v];
        let i = (((y - y0) / 10.0).floor() as usize).min(n - 1);
        rows[i].0 = rows[i].0.min(x);
        rows[i].1 = rows[i].1.max(x);
    }
    // leere Streifen von unten nach oben auffüllen
    let mut last = (0.0, 0.0);
    for r in &mut rows {
        if r.0 > r.1 {
            *r = last;
        } else {
            last = *r;
        }
    }
    RowExtent { y0, rows }
}

/// Ausgangslage aller Netzpunkte in 3D (m).
pub fn place_garment(project: &Project, mesh: &GarmentMesh, body: &BodyFrames) -> Vec<Vec3> {
    let mut out = vec![Vec3::ZERO; mesh.vertex_count()];
    // Oberkante eines Teils (2D, mm): aus dem Netz, sonst aus der Kontur
    let top_of = |id: &str| {
        mesh.pieces
            .iter()
            .find(|i| i.piece_id == id)
            .map(|i| {
                (i.vertex_start..i.vertex_start + i.vertex_count)
                    .map(|v| mesh.rest2d[v][1])
                    .fold(f64::NEG_INFINITY, f64::max)
            })
            .unwrap_or(f64::NEG_INFINITY)
    };
    let frame_of = |piece: &gs_model::Piece| {
        let mut frame = slot_frame(body, &piece.placement);
        let top_world =
            frame.center.y + ((top_of(&piece.id) + piece.placement.offset[1]) / 1000.0) as f32;
        fit_lower_torso(
            &mut frame,
            body,
            piece.placement.slot,
            top_world,
            piece.placement.distance as f32 / 1000.0,
        );
        frame
    };
    for info in &mesh.pieces {
        let piece = project
            .piece(&info.piece_id)
            .expect("Teil im Netz fehlt im Projekt");
        let mut frame = match tacked_base(project, piece) {
            Some(base) => {
                let mut f = frame_of(base);
                let d = (piece.placement.distance - base.placement.distance) as f32 / 1000.0;
                f.radius += d;
                f.radius_side += d;
                f
            }
            None => frame_of(piece),
        };
        let [ox, oy] = piece.placement.offset;
        // höhere Lagen weiter außen anlegen
        let lift = LAYER_GAP * piece.layer as f32;
        frame.radius += lift;
        frame.radius_side += lift;
        let range = info.vertex_start..info.vertex_start + info.vertex_count;
        let torso = pelvis_frame(project, mesh, body, piece, &frame, lift);
        // Teile, die deutlich über Ellbogen oder Knie hinausreichen, knicken dort mit
        // der Gliedmaße ab; kurze Ärmel bleiben auf dem Oberarmzylinder.
        let bottom = range
            .clone()
            .map(|v| ((mesh.rest2d[v][1] + oy) / 1000.0) as f32)
            .fold(f32::INFINITY, f32::min);
        let lower = lower_limb(body, &frame, piece.placement.slot)
            .filter(|(upper, _)| -bottom - upper > LONG_LIMB);
        // Lange Ärmel: jede Reihe so eng, dass sie sich ganz um den Arm schließt. Auf
        // dem weiten Armzylinder bliebe unten eine Lücke, und die Naht würde beim
        // Schließen quer durch den Unterarm gezogen.
        let rows = (lower.is_some()
            && matches!(
                piece.placement.slot,
                PlacementSlot::ArmLeft | PlacementSlot::ArmRight
            ))
        .then(|| row_extent(mesh, range.clone()));
        // Hosenbeine: unterhalb des Schritts jede Reihe so eng, wie die halbe Weite des
        // Teils um das Bein reicht. Auf dem tiefen Beckenzylinder starteten Vorder- und
        // Hinterhose an Knie und Wade über 20 cm auseinander, und das Zuziehen der
        // Seiten- und Schrittnähte warf den Stoff beim Nähen durcheinander.
        let leg = matches!(
            piece.placement.slot,
            PlacementSlot::LegLeftFront
                | PlacementSlot::LegLeftBack
                | PlacementSlot::LegRightFront
                | PlacementSlot::LegRightBack
        );
        let leg_rows = leg.then(|| {
            let base = tacked_base(project, piece).unwrap_or(piece);
            let bi = mesh.pieces.iter().find(|i| i.piece_id == base.id);
            let rows = bi.map_or_else(
                || row_extent(mesh, range.clone()),
                |i| row_extent(mesh, i.vertex_start..i.vertex_start + i.vertex_count),
            );
            (rows, base.placement.offset)
        });
        let leg_side = usize::from(matches!(
            piece.placement.slot,
            PlacementSlot::LegRightFront | PlacementSlot::LegRightBack
        ));
        // ob größeres 2D-x zur Körpermitte zeigt
        let leg_inward = {
            let r = frame.axis.cross(frame.normal);
            r.dot(Vec3::new(body.hip.center[0], frame.center.y, body.hip.center[1]) - frame.center)
                > 0.0
        };
        // Abstand der Hüftoberfläche vorn bzw. hinten von der Oberschenkelachse: Die
        // Oberschenkel liegen vor der Hüftmitte, vorn ist es also flacher als hinten
        let hip_depth = {
            let t = body.thigh[leg_side].top;
            let n = frame.normal.z.signum();
            (body.hip.center[1] - t.z) * n + body.hip.radius[1] + LEG_ROW_GAP + 0.01 + lift
        };
        let thigh_r = body.thigh[leg_side].radius + LEG_ROW_GAP + lift;
        let shin_r = body.shin[leg_side].radius + LEG_ROW_GAP + lift;
        let side = usize::from(piece.placement.slot == PlacementSlot::ArmRight);
        let arm_r = body.upper_arm[side].radius + 0.01;
        // am Unterarm darf eine Reihe bis auf den Unterarm selbst eng werden
        // (Bündchen am Handgelenk), am Oberarm nicht unter den Oberarm
        let fore_r = body.forearm[side].radius + 0.008;
        for v in range {
            let p = mesh.rest2d[v];
            let a = ((p[1] + oy) / 1000.0) as f32;
            let mut x = p[0] + ox;
            let x0 = x;
            let mut up = frame;
            let mut shift = Vec3::ZERO;
            if let Some(rows) = &rows {
                let (lo, hi) = rows.at(p[1]);
                let below = lower.map_or(0.0, |(upper, _)| {
                    ((JOINT_BLEND - (a + upper)) / (2.0 * JOINT_BLEND)).clamp(0.0, 1.0)
                });
                let min_r = arm_r.min(MAX_SLEEVE_RADIUS) * (1.0 - below) + fore_r * below;
                let r = ((hi - lo) as f32 / 1000.0 / std::f32::consts::TAU * 1.03)
                    .max(min_r)
                    .min(MAX_SLEEVE_RADIUS);
                up.radius = r;
                up.radius_side = r;
                x = p[0] - 0.5 * (lo + hi);
            }
            if let Some((rows, [bx, by])) = &leg_rows {
                let below = lower.map_or(0.0, |(upper, _)| {
                    ((JOINT_BLEND - (a + upper)) / (2.0 * JOINT_BLEND)).clamp(0.0, 1.0)
                });
                let min_r = thigh_r * (1.0 - below) + shin_r * below;
                let row = |y_mm: f64| {
                    let (lo, hi) = rows.at(y_mm - by);
                    (lo + bx, hi + bx)
                };
                // Höhe über dem Schritt ungefähr entlang der Oberschenkelachse
                let y = frame.center.y + a * frame.axis.y;
                let y_ref = body.crotch_y - LEG_ROW_END;
                let (lo, hi) = row(p[1] + oy);
                let (c, r) = if y <= y_ref {
                    let r = ((hi - lo) as f32 / 1000.0 / std::f32::consts::PI).max(min_r);
                    (0.5 * (lo + hi), r)
                } else {
                    // Zum Schritt hin wird das Teil zur Mitte breiter (Schrittzunge):
                    // Mitte der Reihe unter dem Schritt beibehalten, die Außenkante
                    // bleibt auf der Seite, die Schrittzunge läuft innen ums Bein
                    let a_ref = (y_ref - frame.center.y) / frame.axis.y.max(0.1);
                    let (rl, rh) = row(f64::from(a_ref) * 1000.0);
                    let c = 0.5 * (rl + rh);
                    let out_edge = if leg_inward { lo } else { hi };
                    let r = ((out_edge - c).abs() as f32 / 1000.0 / std::f32::consts::FRAC_PI_2)
                        .max(min_r);
                    (c, r)
                };
                shift =
                    body.thigh[leg_side].bulge * (1.0 - below) + body.shin[leg_side].bulge * below;
                // zum Becken hin vorn und hinten so tief wie der Beinzylinder (Gesäß),
                // seitlich eng
                let t = smoothstep(y_ref - LEG_ROW_DEEP, body.crotch_y + PELVIS_START, y);
                up.radius = r + (hip_depth - r).max(0.0) * t;
                up.radius_side = r;
                x -= c;
            }
            out[v] = match lower {
                // Am Gelenk biegt sich der Schlauch auf einem Bogen von der oberen in
                // die untere Richtung; ein harter Knick schöbe den Stoff innen
                // ineinander, und die Lagen blieben teleskopartig verhakt.
                Some((upper, f)) if a < -upper + JOINT_BLEND => {
                    let radial = wrap_point(&up, x, 0.0) - up.center;
                    let s = a + upper;
                    let (u, l, joint) = (up.axis, f.axis, f.center);
                    let t = ((JOINT_BLEND - s) / (2.0 * JOINT_BLEND)).clamp(0.0, 1.0);
                    let c = if s <= -JOINT_BLEND {
                        joint + l * s
                    } else {
                        let p0 = joint + u * JOINT_BLEND;
                        let p2 = joint - l * JOINT_BLEND;
                        p0 * (1.0 - t) * (1.0 - t) + joint * 2.0 * (1.0 - t) * t + p2 * t * t
                    };
                    let turn = Quat::IDENTITY.slerp(Quat::from_rotation_arc(u, l), t);
                    c + turn * radial
                }
                _ => wrap_point(&up, x, p[1] + oy),
            } + shift;
            // Hosenteile oberhalb des Schritts um Gesäß und Taille statt um das Bein
            if let Some((t, x_in, inward)) = &torso {
                let w = smoothstep(
                    body.crotch_y + PELVIS_START,
                    body.crotch_y + PELVIS_START + PELVIS_BLEND,
                    out[v].y,
                );
                if w > 0.0 {
                    // Mittelkante der obersten Reihe auf die Körpermitte; was darunter
                    // weiter zur Mitte reicht (Schritt), bleibt auf der Körpermitte
                    // liegen statt in die andere Hosenhälfte zu ragen
                    let u = if *inward {
                        (x0 - x_in).min(0.0)
                    } else {
                        (x0 - x_in).max(0.0)
                    };
                    let q = wrap_point(t, u, p[1] + oy);
                    out[v] = out[v].lerp(q, w);
                }
            }
        }
    }
    out
}

/// Mindestabstand der Hosenbeine vom Bein (m).
const LEG_ROW_GAP: f32 = 0.008;
/// Höhe unter dem Schritt (m), ab der die Reihenmitte nicht mehr mitwandert:
/// Darüber verbreitert die Schrittzunge das Teil nur zur Körpermitte hin.
const LEG_ROW_END: f32 = 0.03;
/// Unter dieser Strecke unter [`LEG_ROW_END`] beginnt das Hosenbein vorn und
/// hinten zum Becken hin tiefer zu werden (m).
const LEG_ROW_DEEP: f32 = 0.06;
/// Abstand des Beckenzylinders vom Körper (m).
const PELVIS_GAP: f32 = 0.008;
/// Länge des Übergangs vom Bein- in den Beckenzylinder (m).
const PELVIS_BLEND: f32 = 0.08;
/// Beginn des Übergangs über dem Schritt (m); darunter bleibt der Schritt auf
/// dem Beinzylinder.
const PELVIS_START: f32 = 0.05;

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Beckenzylinder für Hosenteile (Anordnungspunkt am Bein), dazu die 2D-x-Lage
/// der Mittelkante (mm; zur Körpermitte zeigendes Ende der obersten 15 mm des
/// Teils, bei angehefteten Teilen des Grundteils) und ob die Körpermitte auf der
/// Seite des größeren 2D-x liegt. Auf dem Beinzylinder erreicht die vordere oder hintere Mitte die
/// Körpermitte nicht; die Mittelnaht müsste beim Nähen eine Lücke zuziehen und
/// staucht dabei den Bund. Auf dem Beckenzylinder liegt die zur Körpermitte
/// zeigende Kante der obersten Reihe direkt auf der Körpermitte.
fn pelvis_frame(
    project: &Project,
    mesh: &GarmentMesh,
    body: &BodyFrames,
    piece: &gs_model::Piece,
    leg: &SlotFrame,
    lift: f32,
) -> Option<(SlotFrame, f64, bool)> {
    use PlacementSlot as S;
    if !matches!(
        piece.placement.slot,
        S::LegLeftFront | S::LegLeftBack | S::LegRightFront | S::LegRightBack
    ) {
        return None;
    }
    let base = tacked_base(project, piece).unwrap_or(piece);
    let info = mesh.pieces.iter().find(|i| i.piece_id == base.id)?;
    let range = info.vertex_start..info.vertex_start + info.vertex_count;
    let top = range
        .clone()
        .map(|v| mesh.rest2d[v][1])
        .fold(f64::NEG_INFINITY, f64::max);
    let hip = body.hip;
    let center = Vec3::new(hip.center[0], leg.center.y, hip.center[1]);
    let r = leg.axis.cross(leg.normal);
    let inward = r.dot(center - leg.center) > 0.0;
    let row = range.filter(|&v| mesh.rest2d[v][1] >= top - 15.0);
    let x_in = if inward {
        row.map(|v| mesh.rest2d[v][0])
            .fold(f64::NEG_INFINITY, f64::max)
    } else {
        row.map(|v| mesh.rest2d[v][0]).fold(f64::INFINITY, f64::min)
    } + base.placement.offset[0];
    let normal = Vec3::new(leg.normal.x, 0.0, leg.normal.z).normalize_or(Vec3::Z);
    // eng um den Körper: mit dem sonst üblichen Abstand ist der Zylinder an der
    // Hüfte rund 14 cm weiter als die Hose, Vorder- und Hinterhose beginnen an der
    // Seite je etwa 10 cm auseinander, und das Zuziehen der Seitennähte wirft den
    // Stoff beim Nähen durcheinander
    let gap = PELVIS_GAP + piece.placement.distance as f32 / 1000.0 + lift;
    let frame = SlotFrame {
        center,
        axis: Vec3::Y,
        normal,
        // Taille und Hüfte haben verschiedene Mitten (Bauch vorn, Gesäß hinten)
        radius: [hip, body.waist]
            .iter()
            .map(|r| (r.center[1] - hip.center[1]).abs() + r.radius[1])
            .fold(0.0, f32::max)
            + gap,
        radius_side: [hip, body.waist]
            .iter()
            .map(|r| (r.center[0] - hip.center[0]).abs() + r.radius[0])
            .fold(0.0, f32::max)
            + gap,
    };
    Some((frame, x_in, inward))
}
