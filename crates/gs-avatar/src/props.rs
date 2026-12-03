//! Requisiten als Kollisionskörper für den Stoff: ein Stuhl für die Pose „Sitzen“ und ein
//! Fahrrad für „Radfahren“. Beide werden aus einfachen Grundkörpern (abgerundete Quader,
//! Rohre, Ringe, Sattel) gebaut und auf die Figur abgestimmt, eigene Modelle ohne fremde
//! Daten.
//!
//! Der Stoff stößt am gemeinsamen Abstandsfeld von Figur und Requisit an
//! ([`scene_sdf`]); dünne Teile wie Speichen werden nur gezeichnet.

use crate::human::{ChairFit, Human, RideFit, SeatFit, foot_pitch};
use crate::{Arm, AvatarData, Landmarks, Sdf, SdfGrid, bake_sdf_on};
use glam::{Quat, Vec3};

/// Luft zwischen Körper und Sitzfläche (m), Platz für den Stoff.
pub const SEAT_GAP: f32 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropKind {
    Chair,
    Bicycle,
}

impl PropKind {
    pub fn label(self) -> &'static str {
        match self {
            PropKind::Chair => "Stuhl",
            PropKind::Bicycle => "Fahrrad",
        }
    }
}

/// Requisit: Dreiecksnetz zum Zeichnen und die Dreiecke, an denen der Stoff anstößt.
#[derive(Clone, Debug)]
pub struct Prop {
    pub kind: PropKind,
    pub positions: Vec<Vec3>,
    /// Farbe je Punkt (sRGB, Alpha 0 = schlichtes Material)
    pub colors: Vec<[u8; 4]>,
    /// alle Dreiecke (Darstellung)
    pub indices: Vec<u32>,
    /// geschlossene Teile, an denen der Stoff anstößt
    pub collide: Vec<u32>,
    /// tragende Teile (Sitzfläche, Sattel mit Stütze und Oberrohr): nur sie heben sich beim
    /// Figurwechsel von unten an, der Rest kommt erst in Endlage dazu, damit Beine und Lehne
    /// den herabhängenden Stoff nicht aufspießen
    pub support: Vec<u32>,
}

impl Prop {
    /// Für die Darstellung, um `offset` verschoben (etwa beim Anheben).
    pub fn render_data(&self, offset: Vec3) -> AvatarData {
        let arm = Arm {
            shoulder: Vec3::ZERO,
            elbow: Vec3::ZERO,
        };
        AvatarData {
            name: self.kind.label().into(),
            positions: self.positions.iter().map(|p| *p + offset).collect(),
            indices: self.indices.clone(),
            skin: None,
            landmarks: Landmarks {
                shoulder_y: 0.0,
                torso_center: [0.0, 0.0],
                torso_radius: 0.0,
                arm_left: arm,
                arm_right: arm,
                arm_radius: 0.0,
            },
            colors: Some(self.colors.clone()),
            parts: Vec::new(),
            overlay: None,
        }
    }

    /// Punkte der Kollisionsteile.
    pub fn collision_points(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.collide.iter().map(|&i| self.positions[i as usize])
    }

    /// Abstandsfeld der Kollisionsteile auf `grid`, um `offset` verschoben.
    /// In angehobener Lage (`offset` ≠ 0) nur die tragenden Teile.
    pub fn sdf_on(&self, grid: &SdfGrid, offset: Vec3) -> Sdf {
        let moved: Vec<Vec3> = self.positions.iter().map(|p| *p + offset).collect();
        let tris = if offset == Vec3::ZERO {
            &self.collide
        } else {
            &self.support
        };
        bake_sdf_on(grid, &moved, tris, Sdf::AVATAR_BAND)
    }

    /// Wie weit das Requisit beim Figurwechsel von unten angehoben wird (m), damit es den
    /// Stoff, der schon unter dem Körper hängt, nach oben drückt statt ihn zu durchstoßen.
    pub fn lift(&self) -> f32 {
        match self.kind {
            PropKind::Chair => 0.3,
            PropKind::Bicycle => 0.3,
        }
    }
}

/// Requisit zur Pose der Figur (Stuhl bei „Sitzen“, Fahrrad bei „Radfahren“).
pub fn prop_for(human: &Human) -> Option<Prop> {
    match human.seat? {
        SeatFit::Chair(c) => Some(build_chair(&c, &human.avatar)),
        SeatFit::Bicycle(r) => Some(build_bicycle(&r, &human.avatar)),
    }
}

/// Gitter für Figur und Requisit (auch in angehobener Lage `lifts`).
pub fn scene_grid(avatar: &[Vec3], prop: Option<&Prop>, lifts: &[f32]) -> SdfGrid {
    let mut extra: Vec<Vec3> = Vec::new();
    if let Some(p) = prop {
        let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for q in p.collision_points() {
            lo = lo.min(q);
            hi = hi.max(q);
        }
        if lo.x.is_finite() {
            for l in lifts.iter().chain([&0.0]) {
                extra.push(lo - Vec3::Y * *l);
                extra.push(hi - Vec3::Y * *l);
            }
        }
    }
    SdfGrid::around(&[avatar, &extra], Sdf::AVATAR_CELL, Sdf::AVATAR_MARGIN)
}

/// Gemeinsames Abstandsfeld: das kleinere von Figur und Requisit (um `lift` abgesenkt).
pub fn bake_scene_on(
    grid: &SdfGrid,
    body: &[Vec3],
    indices: &[u32],
    prop: Option<(&Prop, f32)>,
) -> Sdf {
    let mut sdf = bake_sdf_on(grid, body, indices, Sdf::AVATAR_BAND);
    if let Some((p, lift)) = prop {
        let other = p.sdf_on(grid, -Vec3::Y * lift);
        for (a, b) in sdf.data.iter_mut().zip(other.data) {
            *a = a.min(b);
        }
    }
    // Hautzuschlag wie bei `Sdf::for_avatar` (gilt auch für das Requisit)
    sdf.inflated(Sdf::AVATAR_SKIN)
}

/// Abstandsfeld für Figur und Requisit in Endlage.
pub fn scene_sdf(avatar: &AvatarData, prop: Option<&Prop>) -> Sdf {
    match prop {
        None => Sdf::for_avatar(avatar),
        Some(p) => bake_scene_on(
            &scene_grid(&avatar.positions, Some(p), &[]),
            &avatar.positions,
            &avatar.indices,
            Some((p, 0.0)),
        ),
    }
}

// ---------------------------------------------------------------------------------------
// Netzbau

const WOOD: [u8; 4] = [176, 128, 84, 0];
const WOOD_DARK: [u8; 4] = [150, 104, 64, 0];
const FRAME: [u8; 4] = [34, 102, 158, 0];
const TIRE: [u8; 4] = [38, 38, 40, 0];
const METAL: [u8; 4] = [178, 180, 186, 0];
const DARK: [u8; 4] = [58, 58, 62, 0];
const SADDLE: [u8; 4] = [52, 42, 36, 0];

#[derive(Default)]
struct Builder {
    positions: Vec<Vec3>,
    colors: Vec<[u8; 4]>,
    indices: Vec<u32>,
    collide: Vec<u32>,
    support: Vec<u32>,
    /// neue Teile zählen zu den tragenden
    supporting: bool,
}

impl Builder {
    /// Fügt ein Teil an; Dreiecke werden so gedreht, dass ihre Normale von `inside(p)`
    /// (einem Punkt innen nahe `p`) wegzeigt.
    fn add(
        &mut self,
        pos: Vec<Vec3>,
        tris: Vec<[u32; 3]>,
        color: [u8; 4],
        collide: bool,
        inside: impl Fn(Vec3) -> Vec3,
    ) {
        let base = self.positions.len() as u32;
        for t in tris {
            let (a, b, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
            let n = (b - a).cross(c - a);
            let m = (a + b + c) / 3.0;
            let t = if n.dot(m - inside(m)) < 0.0 {
                [t[0], t[2], t[1]]
            } else {
                t
            };
            let t = t.map(|i| i + base);
            self.indices.extend(t);
            if collide {
                self.collide.extend(t);
                if self.supporting {
                    self.support.extend(t);
                }
            }
        }
        self.colors.extend(std::iter::repeat_n(color, pos.len()));
        self.positions.extend(pos);
    }

    /// Gitter `rows × cols` aus Punkten zu Dreiecken (Spalten ringförmig, wenn `wrap`).
    fn grid_tris(rows: usize, cols: usize, wrap: bool) -> Vec<[u32; 3]> {
        let mut t = Vec::new();
        let cmax = if wrap { cols } else { cols - 1 };
        for r in 0..rows - 1 {
            for c in 0..cmax {
                let c1 = (c + 1) % cols;
                let (a, b) = ((r * cols + c) as u32, (r * cols + c1) as u32);
                let (d, e) = (((r + 1) * cols + c) as u32, ((r + 1) * cols + c1) as u32);
                t.push([a, b, e]);
                t.push([a, e, d]);
            }
        }
        t
    }

    /// Abgerundeter Quader (Halbmaße `half`, Kantenradius `r`), gedreht um `rot`.
    fn rounded_box(
        &mut self,
        center: Vec3,
        half: Vec3,
        r: f32,
        rot: Quat,
        color: [u8; 4],
        collide: bool,
    ) {
        let n = 9;
        let ts: Vec<f32> = (0..n)
            .map(|i| (std::f32::consts::FRAC_PI_2 * (2.0 * i as f32 / (n - 1) as f32 - 1.0)).sin())
            .collect();
        let core = (half - Vec3::splat(r)).max(Vec3::ZERO);
        for axis in 0..3 {
            for sign in [-1.0f32, 1.0] {
                let mut pos = Vec::with_capacity(n * n);
                for &u in &ts {
                    for &v in &ts {
                        let mut q = Vec3::ZERO;
                        q[axis] = sign;
                        q[(axis + 1) % 3] = u;
                        q[(axis + 2) % 3] = v;
                        let p = q * half;
                        let inner = p.clamp(-core, core);
                        let d = (p - inner).normalize_or(q);
                        pos.push(center + rot * (inner + d * r));
                    }
                }
                let tris = Self::grid_tris(n, n, false);
                self.add(pos, tris, color, collide, |_| center);
            }
        }
    }

    /// Rohr von `a` nach `b` mit Deckeln.
    fn tube(&mut self, a: Vec3, b: Vec3, radius: f32, color: [u8; 4], collide: bool) {
        let seg = if radius < 0.004 { 6 } else { 20 };
        let axis = (b - a).normalize_or(Vec3::Y);
        let (u, v) = axis.any_orthonormal_pair();
        let ring = |c: Vec3| -> Vec<Vec3> {
            (0..seg)
                .map(|i| {
                    let t = std::f32::consts::TAU * i as f32 / seg as f32;
                    c + (u * t.cos() + v * t.sin()) * radius
                })
                .collect()
        };
        let mut side = ring(a);
        side.extend(ring(b));
        let near_axis = move |p: Vec3| {
            let t = (p - a).dot(axis).clamp(0.0, (b - a).length());
            a + axis * t
        };
        self.add(
            side,
            Self::grid_tris(2, seg, true),
            color,
            collide,
            near_axis,
        );
        for (c, dir) in [(a, -axis), (b, axis)] {
            let mut cap = ring(c);
            cap.push(c);
            let tris = (0..seg as u32)
                .map(|i| [seg as u32, i, (i + 1) % seg as u32])
                .collect();
            self.add(cap, tris, color, collide, move |_| c - dir);
        }
    }

    /// Ring (Reifen, Felge) um `center` in der Ebene senkrecht zu `axis`.
    fn torus(
        &mut self,
        center: Vec3,
        axis: Vec3,
        major: f32,
        minor: f32,
        color: [u8; 4],
        collide: bool,
    ) {
        let (nm, nn) = (72, 12);
        let (u, v) = axis.any_orthonormal_pair();
        let mut pos = Vec::with_capacity(nm * nn);
        for i in 0..nm {
            let t = std::f32::consts::TAU * i as f32 / nm as f32;
            let radial = u * t.cos() + v * t.sin();
            for j in 0..nn {
                let s = std::f32::consts::TAU * j as f32 / nn as f32;
                pos.push(center + radial * (major + minor * s.cos()) + axis * (minor * s.sin()));
            }
        }
        let mut tris = Self::grid_tris(nm, nn, true);
        // letzte Reihe mit der ersten verbinden
        for j in 0..nn {
            let j1 = (j + 1) % nn;
            let (a, b) = (((nm - 1) * nn + j) as u32, ((nm - 1) * nn + j1) as u32);
            tris.push([a, b, j1 as u32]);
            tris.push([a, j1 as u32, j as u32]);
        }
        self.add(pos, tris, color, collide, move |p| {
            let d = p - center;
            let r = (d - axis * d.dot(axis)).normalize_or(u);
            center + r * major
        });
    }

    fn finish(self, kind: PropKind) -> Prop {
        Prop {
            kind,
            positions: self.positions,
            colors: self.colors,
            indices: self.indices,
            collide: self.collide,
            support: self.support,
        }
    }
}

/// Körperpunkte ohne Augen (die liegen bei den Menschenfiguren am Ende).
fn body_points(avatar: &AvatarData) -> &[Vec3] {
    match avatar.parts.first() {
        Some(p) if avatar.parts.len() > 1 => {
            let end = avatar.indices
                [p.first_index as usize..(p.first_index + p.index_count) as usize]
                .iter()
                .copied()
                .max()
                .map_or(avatar.positions.len(), |m| m as usize + 1);
            &avatar.positions[..end]
        }
        _ => &avatar.positions,
    }
}

/// Punkte, deren stärkster Knochen einer der `names` ist (alle, wenn ohne Skelett).
fn points_of(avatar: &AvatarData, names: &[&str]) -> Vec<Vec3> {
    let body = body_points(avatar);
    let Some(skin) = &avatar.skin else {
        return body.to_vec();
    };
    let wanted: Vec<bool> = skin
        .bones
        .iter()
        .map(|b| names.iter().any(|n| b.name.starts_with(n)))
        .collect();
    body.iter()
        .enumerate()
        .filter(|(i, _)| {
            let (j, w) = (skin.joints[*i], skin.weights[*i]);
            let k = (0..4).max_by(|a, b| w[*a].total_cmp(&w[*b])).unwrap_or(0);
            wanted[j[k] as usize]
        })
        .map(|(_, p)| *p)
        .collect()
}

const SEAT_BONES: [&str; 4] = ["pelvis", "thigh", "spine", "Root"];

/// Stuhl unter der sitzenden Figur: Sitzfläche knapp unter Gesäß und Oberschenkeln,
/// Lehne mit etwas Abstand hinter dem Rücken.
pub fn build_chair(fit: &ChairFit, avatar: &AvatarData) -> Prop {
    // ohne Hände und Arme (die liegen auf den Knien)
    let body = &points_of(avatar, &SEAT_BONES);
    let cx = fit.hip.x;
    let near = |p: &&Vec3, w: f32| (p.x - cx).abs() < w;
    // Gesäß hinten
    let back = body
        .iter()
        .filter(|p| near(p, 0.2) && p.y > fit.hip.y - 0.15 && p.y < fit.hip.y + 0.1)
        .map(|p| p.z)
        .fold(f32::INFINITY, f32::min);
    let front = fit.knees[0].z.min(fit.knees[1].z) - 0.1;
    let rear = back - 0.03;
    let half_w = 0.23;
    let top = body
        .iter()
        // (Waden hinter dem Knie liegen tiefer und zählen nicht)
        .filter(|p| {
            near(p, half_w)
                && p.z > rear
                && p.z < front + 0.02
                && p.y < fit.hip.y
                && p.y > fit.hip.y - 0.2
        })
        .map(|p| p.y)
        .fold(f32::INFINITY, f32::min)
        - SEAT_GAP;
    // Rücken über der Sitzfläche
    let lumbar = body
        .iter()
        .filter(|p| near(p, 0.2) && p.y > top + 0.12 && p.y < top + 0.5)
        .map(|p| p.z)
        .fold(f32::INFINITY, f32::min);
    let frame_back = rear.min(lumbar - 0.025);
    let thick = 0.035;
    let leg = 0.034;
    let mut b = Builder::default();
    let seat_center = Vec3::new(cx, top - thick * 0.5, 0.5 * (frame_back + front));
    let seat_half = Vec3::new(half_w, thick * 0.5, 0.5 * (front - frame_back));
    b.supporting = true;
    b.rounded_box(seat_center, seat_half, 0.012, Quat::IDENTITY, WOOD, true);
    b.supporting = false;
    let under = top - thick;
    // Beine; die hinteren gehen als Lehnenpfosten weiter
    let inset = half_w - leg * 0.5 - 0.01;
    let back_tilt = 0.07;
    let post_top = top + 0.5;
    for s in [-1.0f32, 1.0] {
        let x = cx + s * inset;
        // vordere Beine etwas zurückgesetzt, damit die Waden frei bleiben
        let zf = front - leg * 0.5 - 0.06;
        let zb = frame_back + leg * 0.5;
        b.rounded_box(
            Vec3::new(x, under * 0.5, zf),
            Vec3::new(leg * 0.5, under * 0.5, leg * 0.5),
            0.006,
            Quat::IDENTITY,
            WOOD_DARK,
            true,
        );
        // hinteres Bein bis zum Boden, darüber leicht nach hinten geneigter Pfosten
        b.rounded_box(
            Vec3::new(x, under * 0.5, zb),
            Vec3::new(leg * 0.5, under * 0.5, leg * 0.5),
            0.006,
            Quat::IDENTITY,
            WOOD_DARK,
            true,
        );
        let p0 = Vec3::new(x, under, zb);
        let p1 = Vec3::new(x, post_top, zb - back_tilt);
        let dir = p1 - p0;
        b.rounded_box(
            (p0 + p1) * 0.5,
            Vec3::new(leg * 0.5, dir.length() * 0.5, leg * 0.5),
            0.006,
            Quat::from_rotation_arc(Vec3::Y, dir.normalize()),
            WOOD_DARK,
            true,
        );
    }
    // Lehne: zwei Querlatten zwischen den Pfosten
    for (h, height) in [(0.24f32, 0.07f32), (0.43, 0.1)] {
        let y = top + h;
        let t = (y - under) / (post_top - under);
        let z = frame_back + leg * 0.5 - back_tilt * t;
        let tilt = Quat::from_rotation_x(-(back_tilt / (post_top - under)).atan());
        b.rounded_box(
            Vec3::new(cx, y, z),
            Vec3::new(inset + leg * 0.5, height * 0.5, 0.011),
            0.008,
            tilt,
            WOOD,
            true,
        );
    }
    b.finish(PropKind::Chair)
}

/// Sattel: Schnitte von hinten (breit) nach vorn (Nase), Oberseite knapp unter dem Körper.
fn saddle(b: &mut Builder, fit: &RideFit, body: &[Vec3]) -> (Vec3, f32) {
    let cx = fit.hip.x;
    let z_rear = fit.hip.z - 0.11;
    let length = 0.27;
    let rows = 28;
    let width = |t: f32| -> f32 {
        // hinten 15,5 cm, Nase 4 cm, weicher Übergang
        let w = if t < 0.3 {
            0.155
        } else if t < 0.72 {
            let u = (t - 0.3) / 0.42;
            let s = u * u * (3.0 - 2.0 * u);
            0.155 + (0.045 - 0.155) * s
        } else {
            0.045 - 0.008 * (t - 0.72) / 0.28
        };
        // Enden runden
        let e = if t < 0.06 {
            (1.0 - ((0.06 - t) / 0.06).powi(2)).max(0.0).sqrt()
        } else if t > 0.97 {
            (1.0 - ((t - 0.97) / 0.03).powi(2)).max(0.0).sqrt()
        } else {
            1.0
        };
        w * e.max(0.25)
    };
    let crown = |u: f32, w: f32| 0.018 * (2.0 * u / w).powi(2);
    let ts: Vec<f32> = (0..rows).map(|i| i as f32 / (rows - 1) as f32).collect();
    // Oberkante je Schnitt: so hoch wie möglich, ohne den Körper zu berühren
    let mut tops: Vec<Option<f32>> = ts
        .iter()
        .map(|&t| {
            let z = z_rear + t * length;
            let w = width(t).max(0.06);
            body.iter()
                .filter(|p| (p.z - z).abs() < 0.015 && (p.x - cx).abs() < w * 0.5)
                .map(|p| p.y + crown(p.x - cx, w))
                .reduce(f32::min)
                .map(|y| y - SEAT_GAP)
        })
        .collect();
    let fallback = tops
        .iter()
        .flatten()
        .copied()
        .reduce(f32::min)
        .unwrap_or(fit.hip.y - 0.1);
    for t in &mut tops {
        if t.is_none() {
            *t = Some(fallback);
        }
    }
    let raw: Vec<f32> = tops.into_iter().flatten().collect();
    // glätten, aber nie höher als erlaubt; Nase höchstens 1,5 cm über dem hinteren Teil
    let rear_top = raw[..rows / 3]
        .iter()
        .copied()
        .fold(f32::INFINITY, f32::min);
    let mut top: Vec<f32> = raw.iter().map(|y| y.min(rear_top + 0.015)).collect();
    for _ in 0..6 {
        let prev = top.clone();
        for i in 0..rows {
            let a = prev[i.saturating_sub(1)];
            let c = prev[(i + 1).min(rows - 1)];
            top[i] = ((a + 2.0 * prev[i] + c) * 0.25)
                .min(raw[i])
                .min(rear_top + 0.015);
        }
    }
    let seg = 24;
    let depth = 0.05;
    let mut pos = Vec::with_capacity(rows * seg + 2);
    let spow = |x: f32, e: f32| x.signum() * x.abs().powf(e);
    for (i, &t) in ts.iter().enumerate() {
        let z = z_rear + t * length;
        let w = width(t);
        let yt = top[i];
        let yb = yt - depth * (1.0 - 0.4 * t);
        for j in 0..seg {
            let a = std::f32::consts::TAU * j as f32 / seg as f32;
            let x = 0.5 * w * spow(a.cos(), 0.55);
            let s = spow(a.sin(), 0.7);
            let y_top = yt - crown(x, w.max(0.06));
            let y = yb + (y_top - yb) * (0.5 + 0.5 * s);
            pos.push(Vec3::new(cx + x, y, z));
        }
    }
    let mut tris = Builder::grid_tris(rows, seg, true);
    let (first, last) = (pos.len() as u32, pos.len() as u32 + 1);
    let mid = |i: usize| {
        let row = &pos[i * seg..(i + 1) * seg];
        row.iter().copied().sum::<Vec3>() / seg as f32
    };
    let centers: Vec<Vec3> = (0..rows).map(mid).collect();
    let (c0, c1) = (centers[0], centers[rows - 1]);
    pos.push(c0);
    pos.push(c1);
    for j in 0..seg as u32 {
        let j1 = (j + 1) % seg as u32;
        tris.push([first, j, j1]);
        let o = ((rows - 1) * seg) as u32;
        tris.push([last, o + j, o + j1]);
    }
    b.add(pos, tris, SADDLE, true, move |p| {
        let k = (((p.z - z_rear) / length) * (rows - 1) as f32)
            .round()
            .clamp(0.0, (rows - 1) as f32) as usize;
        centers[k]
    });
    // Klemmpunkt unter dem breiten Teil
    let clamp_z = z_rear + 0.3 * length;
    let k = ((0.3 * (rows - 1) as f32).round()) as usize;
    (Vec3::new(cx, top[k] - depth, clamp_z), top[k])
}

/// Fahrrad (Trekkingrad mit Diamantrahmen) passend zu Sitzhaltung, Pedalen und Lenker.
pub fn build_bicycle(fit: &RideFit, avatar: &AvatarData) -> Prop {
    let body = &points_of(avatar, &SEAT_BONES);
    let mut b = Builder::default();
    let cx = fit.hip.x;
    let bb = fit.bottom_bracket;
    let rw = fit.wheel_radius;

    // Sattel und Sattelstütze
    b.supporting = true;
    let (clamp, _) = saddle(&mut b, fit, body);
    let post_dir = (clamp - bb).normalize();
    let exposed = (0.16 * rw / 0.35).clamp(0.08, 0.16);
    let cluster = clamp - post_dir * exposed;
    b.tube(
        clamp - post_dir * 0.0,
        cluster - post_dir * 0.05,
        0.0135,
        METAL,
        true,
    );
    b.tube(bb, cluster, 0.017, FRAME, true);
    b.supporting = false;

    // Lenker
    let bar_y = 0.5 * (fit.grips[0].y + fit.grips[1].y);
    let bar_z = 0.5 * (fit.grips[0].z + fit.grips[1].z);
    let half_bar = 0.5 * (fit.grips[0].x - fit.grips[1].x).abs() + 0.05;
    let bar = Vec3::new(cx, bar_y, bar_z);
    b.tube(
        bar - Vec3::X * half_bar,
        bar + Vec3::X * half_bar,
        0.011,
        METAL,
        true,
    );
    for g in fit.grips {
        let s = (g.x - cx).signum();
        let gc = Vec3::new(g.x + s * 0.01, bar_y, bar_z);
        b.tube(gc - Vec3::X * 0.06, gc + Vec3::X * 0.06, 0.0165, DARK, true);
    }

    // Steuerrohr, Vorbau, Gabel, Vorderrad
    let head_angle = 71f32.to_radians();
    let ha = Vec3::new(0.0, head_angle.sin(), -head_angle.cos());
    let mut steer_top = bar - Vec3::new(0.0, 0.03, 0.08);
    let axle_for = |top: Vec3| {
        let t = (top.y - rw) / ha.y;
        top - ha * t + Vec3::Z * 0.045
    };
    let min_front = 0.58 * rw / 0.35;
    let mut front_axle = axle_for(steer_top);
    if front_axle.z - bb.z < min_front {
        steer_top.z += min_front - (front_axle.z - bb.z);
        front_axle = axle_for(steer_top);
    }
    b.tube(steer_top, bar, 0.016, METAL, true);
    let ht_top = steer_top - ha * 0.025;
    // Steuerrohr bis kurz über den Reifen (Gabelkrone 6 cm über dem Reifen)
    let crown_t = (ht_top.y - (front_axle.y + rw + 0.06)) / ha.y;
    let ht_bot = ht_top - ha * (crown_t - 0.03).clamp(0.1, 0.32);
    b.tube(steer_top + ha * 0.01, ht_top, 0.015, DARK, true);
    b.tube(ht_top, ht_bot, 0.021, FRAME, true);
    let crown = ht_bot - ha * 0.03;
    b.tube(ht_bot, crown, 0.02, METAL, true);
    for s in [-1.0f32, 1.0] {
        let off = Vec3::X * s * 0.05;
        b.tube(crown + off, front_axle + off, 0.012, METAL, true);
    }

    // Rahmen: Oberrohr, Unterrohr, Kettenstreben, Sitzstreben
    let top_from = cluster - post_dir * 0.03;
    b.supporting = true;
    b.tube(top_from, ht_top - ha * 0.02, 0.016, FRAME, true);
    b.supporting = false;
    b.tube(bb, ht_bot + ha * 0.025, 0.02, FRAME, true);
    let rear_axle = bb + Vec3::new(0.0, BB_RISE, -0.45 * rw / 0.35);
    for s in [-1.0f32, 1.0] {
        let off = Vec3::X * s * 0.067;
        b.tube(bb + Vec3::X * s * 0.035, rear_axle + off, 0.01, FRAME, true);
        b.tube(
            cluster - post_dir * 0.02 + Vec3::X * s * 0.02,
            rear_axle + off,
            0.008,
            FRAME,
            true,
        );
    }
    // Tretlagergehäuse
    b.tube(
        bb - Vec3::X * 0.035,
        bb + Vec3::X * 0.035,
        0.021,
        FRAME,
        true,
    );

    // Laufräder: Reifen, Felge, Nabe, Speichen
    for axle in [front_axle, rear_axle] {
        b.torus(axle, Vec3::X, rw - 0.019, 0.019, TIRE, false);
        b.torus(axle, Vec3::X, rw - 0.042, 0.007, METAL, false);
        b.tube(
            axle - Vec3::X * 0.05,
            axle + Vec3::X * 0.05,
            0.016,
            METAL,
            false,
        );
        let spokes = 18;
        for i in 0..spokes {
            let t = std::f32::consts::TAU * i as f32 / spokes as f32;
            let side = if i % 2 == 0 { 1.0 } else { -1.0 };
            let hub = axle + Vec3::new(side * 0.035, t.cos() * 0.022, t.sin() * 0.022);
            let ta = t + 0.35 * side;
            let rim = axle + Vec3::new(0.0, ta.cos(), ta.sin()) * (rw - 0.046);
            b.tube(hub, rim, 0.0012, METAL, false);
        }
    }

    // Kurbeln, Kettenblatt, Pedale (rechts = −x ist die Kettenseite)
    b.tube(
        bb + Vec3::new(-0.058, 0.0, 0.0),
        bb + Vec3::new(-0.062, 0.0, 0.0),
        0.1,
        DARK,
        false,
    );
    for (k, pedal) in fit.pedals.iter().enumerate() {
        let s = if k == 0 { 1.0 } else { -1.0 };
        let arm_x = cx + s * 0.075;
        b.tube(
            Vec3::new(arm_x, bb.y, bb.z),
            Vec3::new(arm_x, pedal.y, pedal.z),
            0.011,
            METAL,
            true,
        );
        let a = fit.crank_angle + k as f32 * std::f32::consts::PI;
        let pitch = foot_pitch(a);
        b.rounded_box(
            *pedal,
            Vec3::new(0.045, 0.011, 0.04),
            0.005,
            Quat::from_rotation_x(pitch),
            DARK,
            true,
        );
        b.tube(
            Vec3::new(arm_x, pedal.y, pedal.z),
            *pedal - Vec3::X * s * 0.04,
            0.006,
            METAL,
            true,
        );
    }
    b.finish(PropKind::Bicycle)
}

/// Radachsen liegen so viel über dem Tretlager (m).
const BB_RISE: f32 = crate::human::BB_DROP;
