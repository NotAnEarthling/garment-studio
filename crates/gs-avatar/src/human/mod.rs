//! Menschenfigur aus den CC0-Daten von MakeHuman/MPFB: Grundnetz mit Augen, Morph-Ziele
//! für Körperbau und Maße, Skelett mit 53 Knochen (MPFB „game_engine“, wie in SaddleQuest),
//! Posen und Hautfarben.
//!
//! Ablauf: Grundwerte mischen → Maße einpassen (Größe über die Grundwerte, Umfänge und
//! Längen über die örtlichen Maß-Ziele) → Skelett aus den Gelenkpunkten → Pose →
//! Verformung → Bezugspunkte, Farben und Abstandsfeld.

mod data;
mod measure;
mod pose;
mod shape;
mod sizes;

pub use measure::Measure;
pub use pose::{BB_DROP, CRANK_ANGLE, ChairFit, Pose, RideFit, SeatFit, foot_pitch};
pub use shape::Macro;
pub use sizes::{SizeRow, SizeSystem};

use crate::{AvatarData, Bone, Skin, SurfaceKind, SurfacePart, bake_sdf, estimate_landmarks};
use data::{Model, model};
use glam::{Mat4, Vec3};
use measure::{Body, Levels, Regions};
use pose::{PoseBones, Poser, apply_pose, bone_frame, skin_dq};
use serde::{Deserialize, Serialize};
use shape::{Controls, LocalPair, ShapeBase, compose, macro_mix};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Hautfarben (sRGB) als Ausgangspunkt; frei wählbar über [`HumanParams::skin_rgb`].
pub const SKIN_TONES: [(&str, [u8; 3]); 6] = [
    ("Sehr hell", [243, 208, 186]),
    ("Hell", [234, 189, 160]),
    ("Mittel", [214, 163, 126]),
    ("Oliv", [190, 140, 100]),
    ("Braun", [140, 92, 62]),
    ("Dunkel", [92, 60, 42]),
];

/// Einstellungen einer Figur.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HumanParams {
    pub name: String,
    /// 0 weiblich … 1 männlich
    pub gender: f32,
    /// Jahre, 11 bis 90
    pub age: f32,
    /// 0…1, 0,5 durchschnittlich
    pub muscle: f32,
    pub weight: f32,
    /// Brust (nur weiblicher Anteil), 0…1
    pub cup: f32,
    pub firmness: f32,
    /// Sollmaße in cm; nicht angegebene Maße folgen dem Körperbau
    pub measurements: BTreeMap<Measure, f32>,
    pub pose: Pose,
    pub skin_rgb: [u8; 3],
    pub eye_rgb: [u8; 3],
    /// aufgemalte Unterwäsche (Slip, bei Frauen und Kindern auch Oberteil)
    pub underwear: bool,
}

impl Default for HumanParams {
    fn default() -> Self {
        Self::preset(Figure::Woman)
    }
}

/// Mitgelieferte Grundfiguren (Maße nach üblichen Größentabellen).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Figure {
    /// Frau, Konfektionsgröße 38
    Woman,
    /// Frau, Größe 44
    WomanCurvy,
    /// Mann, Größe 50
    Man,
    /// Mann, Größe 56
    ManStrong,
    /// Kind, Größe 146
    Child,
}

impl Figure {
    pub const ALL: [Figure; 5] = [
        Figure::Woman,
        Figure::WomanCurvy,
        Figure::Man,
        Figure::ManStrong,
        Figure::Child,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Figure::Woman => "Frau (Gr. 38)",
            Figure::WomanCurvy => "Frau (Gr. 44)",
            Figure::Man => "Mann (Gr. 50)",
            Figure::ManStrong => "Mann (Gr. 56)",
            Figure::Child => "Kind (Gr. 146)",
        }
    }
}

impl HumanParams {
    pub fn preset(f: Figure) -> Self {
        use Measure::*;
        let (gender, age, muscle, weight, cup, m): (f32, f32, f32, f32, f32, &[(Measure, f32)]) =
            match f {
                Figure::Woman => (
                    0.0,
                    28.0,
                    0.5,
                    0.45,
                    0.5,
                    &[(Height, 168.0), (Bust, 88.0), (Waist, 72.0), (Hips, 97.0)],
                ),
                Figure::WomanCurvy => (
                    0.0,
                    35.0,
                    0.45,
                    0.75,
                    0.65,
                    &[(Height, 168.0), (Bust, 100.0), (Waist, 86.0), (Hips, 108.0)],
                ),
                Figure::Man => (
                    1.0,
                    30.0,
                    0.55,
                    0.5,
                    0.5,
                    &[(Height, 180.0), (Bust, 100.0), (Waist, 88.0), (Hips, 100.0)],
                ),
                Figure::ManStrong => (
                    1.0,
                    40.0,
                    0.6,
                    0.75,
                    0.5,
                    &[
                        (Height, 182.0),
                        (Bust, 112.0),
                        (Waist, 102.0),
                        (Hips, 110.0),
                    ],
                ),
                Figure::Child => (
                    0.5,
                    11.0,
                    0.5,
                    0.5,
                    0.0,
                    &[(Height, 146.0), (Bust, 72.0), (Waist, 62.0), (Hips, 76.0)],
                ),
            };
        Self {
            name: f.label().to_string(),
            gender,
            age,
            muscle,
            weight,
            cup,
            firmness: 0.5,
            measurements: m.iter().copied().collect(),
            pose: Pose::APose,
            skin_rgb: SKIN_TONES[1].1,
            eye_rgb: [86, 110, 140],
            underwear: true,
        }
    }

    fn macro_values(&self) -> Macro {
        Macro {
            gender: self.gender,
            age: self.age,
            muscle: self.muscle,
            weight: self.weight,
            cup: self.cup,
            firmness: self.firmness,
        }
    }
}

/// Ergebnis: Figur für Darstellung, Simulation und Export, dazu die gemessenen Maße.
#[derive(Clone, Debug)]
pub struct Human {
    pub params: HumanParams,
    pub avatar: AvatarData,
    /// tatsächliche Maße in cm (in der Grundhaltung gemessen)
    pub measured: BTreeMap<Measure, f32>,
    /// Wo die Figur sitzt (Posen „Sitzen“ und „Radfahren“), für Stuhl und Fahrrad
    pub seat: Option<SeatFit>,
    rest: Rest,
}

/// Eingepasste Form in Grundhaltung; wird für Posenwechsel ohne neues Einpassen behalten.
#[derive(Clone, Debug)]
struct Rest {
    positions: Vec<Vec3>,
    heads: Vec<Vec3>,
    tails: Vec<Vec3>,
    /// je Körperpunkt: Abstand zum Rand der aufgemalten Unterwäsche (m, positiv innen)
    cover: Vec<f32>,
}

fn regions() -> &'static Regions {
    static R: OnceLock<Regions> = OnceLock::new();
    R.get_or_init(|| Regions::new(model()))
}

/// Gelenkpunkte → Kopf und Spitze je Knochen.
fn bone_ends(m: &Model, joints: &[Vec3]) -> (Vec<Vec3>, Vec<Vec3>) {
    let center = |j: usize| -> Vec3 {
        let ids = &m.joints[j];
        ids.iter().map(|&i| joints[i as usize]).sum::<Vec3>() / ids.len() as f32
    };
    let heads = m.bones.iter().map(|b| center(b.head)).collect();
    let tails = m.bones.iter().map(|b| center(b.tail)).collect();
    (heads, tails)
}

/// Maß-Ziele dürfen über den Datenbereich (±1) hinaus verstärkt werden; bis ±2 bleibt die
/// Form glatt.
const LOCAL_LIMIT: f32 = 2.0;

struct Fitter<'a> {
    m: &'a Model,
    base: ShapeBase,
    locals: Vec<LocalPair>,
    /// Index in `locals` je Maß
    slot: BTreeMap<Measure, usize>,
    fixed: Cell<Option<Levels>>,
}

impl Fitter<'_> {
    /// Misst `which`. Mit `fixed` bleiben die Höhen von Brust, Taille und Hüfte fest, damit
    /// ein Regler das Maß stetig verändert (die gesuchten Höhen könnten sonst springen).
    fn eval_with(
        &self,
        c: &Controls,
        which: &[Measure],
        fixed: Option<&Levels>,
    ) -> (Vec<f32>, Levels) {
        let (pos, joints) = compose(self.m, &self.base, &self.locals, c);
        let (heads, tails) = bone_ends(self.m, &joints);
        let body = Body {
            model: self.m,
            pos: &pos,
            heads: &heads,
            tails: &tails,
        };
        let r = regions();
        let lv = match fixed {
            Some(f) => {
                let (floor, top, crotch) = body.basic_levels(r);
                Levels {
                    floor,
                    top,
                    crotch,
                    ..*f
                }
            }
            None => body.levels(r),
        };
        (which.iter().map(|&w| body.measure(r, &lv, w)).collect(), lv)
    }

    fn eval(&self, c: &Controls, which: &[Measure]) -> Vec<f32> {
        self.eval_with(c, which, self.fixed.get().as_ref()).0
    }

    /// Höhen für die folgenden Einpass-Schritte neu bestimmen.
    fn refresh_levels(&self, c: &Controls) {
        self.fixed.set(Some(self.eval_with(c, &[], None).1));
    }

    /// Sucht den Reglerwert, bei dem `which` den Sollwert `goal` (m) erreicht (Sekantenverfahren).
    fn solve(&self, c: &mut Controls, which: Measure, goal: f32) {
        let (lo, hi) = if which == Measure::Height {
            (0.0, 1.0)
        } else {
            (-LOCAL_LIMIT, LOCAL_LIMIT)
        };
        let set = |c: &mut Controls, v: f32| -> f32 {
            let v = v.clamp(lo, hi);
            match which {
                Measure::Height => c.height = v,
                _ => c.local[self.slot[&which]] = v,
            }
            v
        };
        let f = |c: &mut Controls, x: f32| -> (f32, f32) {
            let x = set(c, x);
            (x, self.eval(c, &[which])[0] - goal)
        };
        let start = match which {
            Measure::Height => c.height,
            _ => c.local[self.slot[&which]],
        };
        let (mut x0, mut f0) = f(c, start);
        let mut best = (x0, f0);
        if f0.abs() > 0.0005 {
            let (mut x1, mut f1) = f(c, if x0 > 0.0 { x0 - 0.25 } else { x0 + 0.25 });
            for _ in 0..6 {
                if f1.abs() < best.1.abs() {
                    best = (x1, f1);
                }
                if f1.abs() < 0.0005 || (x1 - x0).abs() < 1e-4 {
                    break;
                }
                let slope = (f1 - f0) / (x1 - x0);
                if slope.abs() < 1e-6 {
                    break;
                }
                let x2 = (x1 - f1 / slope).clamp(lo, hi);
                if (x2 - x1).abs() < 1e-4 {
                    break;
                }
                (x0, f0) = (x1, f1);
                (x1, f1) = f(c, x2);
            }
        }
        set(c, best.0);
        // Rest der Körpergröße über gleichmäßige Skalierung
        if which == Measure::Height {
            let h = self.eval(c, &[which])[0];
            c.scale *= goal / h;
        }
    }
}

/// Baut eine Figur nach den Einstellungen.
pub fn build_human(params: &HumanParams) -> Human {
    let m = model();
    let mix = macro_mix(m, &params.macro_values());
    let mut locals = Vec::new();
    let mut slot = BTreeMap::new();
    for meas in Measure::ALL {
        let mods = meas.modifiers();
        if mods.is_empty() {
            continue;
        }
        let ids = |suffix: &str| -> Vec<usize> {
            mods.iter()
                .filter_map(|n| m.target(&format!("{n}-{suffix}")))
                .collect()
        };
        slot.insert(meas, locals.len());
        locals.push((ids("decr"), ids("incr")));
    }
    let fitter = Fitter {
        m,
        base: ShapeBase::new(m, &mix),
        locals,
        slot,
        fixed: Cell::new(None),
    };
    let mut c = Controls {
        height: 0.5,
        scale: 1.0,
        local: vec![0.0; fitter.locals.len()],
    };
    // Reihenfolge: Längen, dann Größe, dann Umfänge; zwei Durchgänge wegen Wechselwirkung.
    let order = [
        Measure::Inseam,
        Measure::ArmLength,
        Measure::BackLength,
        Measure::ShoulderWidth,
        Measure::Height,
        Measure::Bust,
        Measure::Underbust,
        Measure::Waist,
        Measure::Hips,
        Measure::Neck,
        Measure::UpperArm,
        Measure::Wrist,
        Measure::Thigh,
        Measure::Knee,
        Measure::Calf,
        Measure::Ankle,
    ];
    let wanted: Vec<(Measure, f32)> = order
        .iter()
        .filter_map(|w| params.measurements.get(w).map(|cm| (*w, cm / 100.0)))
        .filter(|(_, v)| v.is_finite() && *v > 0.0)
        .collect();
    for pass in 0..3 {
        fitter.refresh_levels(&c);
        for &(w, goal) in &wanted {
            if w == Measure::Bust {
                // nach Längen und Größe: Höhen neu bestimmen
                fitter.refresh_levels(&c);
            }
            if pass > 0 && w == Measure::Height {
                // Größe nur noch über die Skalierung nachführen
                let h = fitter.eval(&c, &[w])[0];
                c.scale *= goal / h;
                continue;
            }
            fitter.solve(&mut c, w, goal);
        }
    }
    let measured: BTreeMap<Measure, f32> = Measure::ALL
        .iter()
        .zip({
            let (v, _) = fitter.eval_with(&c, &Measure::ALL, None);
            v
        })
        .map(|(w, v)| (*w, v * 100.0))
        .collect();

    let (mut positions, joints) = compose(m, &fitter.base, &fitter.locals, &c);
    let (mut heads, mut tails) = bone_ends(m, &joints);
    // Boden auf y = 0, Becken über dem Ursprung
    let pelvis = heads[m.bone("pelvis")];
    let floor = positions[..m.body_vertex_count]
        .iter()
        .map(|p| p.y)
        .fold(f32::INFINITY, f32::min);
    let shift = Vec3::new(-pelvis.x, -floor, -pelvis.z);
    for p in positions
        .iter_mut()
        .chain(heads.iter_mut())
        .chain(tails.iter_mut())
    {
        *p += shift;
    }
    let cover = if params.underwear {
        let c = underwear(params, m, &positions, &heads, &tails);
        smooth_covered(&mut positions, &m.indices, &c);
        // Ränder auf der geglätteten Form neu bestimmen, damit sie gerade bleiben
        underwear(params, m, &positions, &heads, &tails)
    } else {
        vec![-1.0; m.body_vertex_count]
    };
    let rest = Rest {
        positions,
        heads,
        tails,
        cover,
    };
    let (avatar, seat) = pose_avatar(params, &rest);
    Human {
        params: params.clone(),
        avatar,
        measured,
        seat,
        rest,
    }
}

impl Human {
    /// Wechselt Pose oder Farben, ohne die Maße neu einzupassen.
    pub fn repose(&mut self, params: &HumanParams) {
        self.params.pose = params.pose;
        self.params.skin_rgb = params.skin_rgb;
        self.params.eye_rgb = params.eye_rgb;
        self.params.name = params.name.clone();
        (self.avatar, self.seat) = pose_avatar(&self.params, &self.rest);
    }

    /// Muss die Form neu eingepasst werden, um `params` zu erreichen?
    pub fn needs_refit(&self, params: &HumanParams) -> bool {
        let a = &self.params;
        a.gender != params.gender
            || a.age != params.age
            || a.muscle != params.muscle
            || a.weight != params.weight
            || a.cup != params.cup
            || a.firmness != params.firmness
            || a.measurements != params.measurements
            || a.underwear != params.underwear
    }
}

fn pose_avatar(params: &HumanParams, rest: &Rest) -> (AvatarData, Option<SeatFit>) {
    let m = model();
    let parents: Vec<Option<usize>> = m.bones.iter().map(|b| b.parent).collect();
    let mut poser = Poser::new(&parents, &rest.heads, &rest.tails);
    let lr = |n: &str| [m.bone(&format!("{n}_l")), m.bone(&format!("{n}_r"))];
    let finger = |side: &str| {
        ["index", "middle", "ring", "pinky", "thumb"]
            .map(|f| [1, 2, 3].map(|j| m.bone(&format!("{f}_0{j}_{side}"))))
    };
    let body = &rest.positions[..m.body_vertex_count];
    let height = body.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max)
        - body.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    let pb = PoseBones {
        pelvis: m.bone("pelvis"),
        spine1: m.bone("spine_01"),
        neck: m.bone("neck_01"),
        upperarm: lr("upperarm"),
        lowerarm: lr("lowerarm"),
        hand: lr("hand"),
        thigh: lr("thigh"),
        calf: lr("calf"),
        foot: lr("foot"),
        fingers: [finger("l"), finger("r")],
        height,
    };
    let mut seat = apply_pose(&mut poser, &pb, params.pose);

    let rest_normals = vertex_normals(&rest.positions, &m.indices);
    let (mut positions, _) = skin_dq(
        &poser.m,
        &rest.positions,
        &rest_normals,
        &m.skin_joints,
        &m.skin_weights,
    );
    // Nach dem Posieren wieder auf den Boden stellen (auf dem Fahrrad: Räder auf den Boden)
    let floor = match &seat {
        Some(SeatFit::Bicycle(r)) => r.bottom_bracket.y - (r.wheel_radius - BB_DROP),
        _ => positions[..m.body_vertex_count]
            .iter()
            .map(|p| p.y)
            .fold(f32::INFINITY, f32::min),
    };
    if let Some(s) = &mut seat {
        s.translate(Vec3::new(0.0, -floor, 0.0));
    }
    if floor.abs() > 1e-6 {
        for p in &mut positions {
            p.y -= floor;
        }
        poser.translate_all(Vec3::new(0.0, -floor, 0.0));
    }

    // Skelett in der gewählten Pose als Bindehaltung (so passen Export und Simulation zusammen)
    let world: Vec<Mat4> = m
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let r = bone_frame(rest.heads[i], rest.tails[i], b.roll);
            poser.m[i] * Mat4::from_mat3(r).with_translation_rest(rest.heads[i])
        })
        .collect();
    let bones: Vec<Bone> = m
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let local = match b.parent {
                Some(p) => world[p].inverse() * world[i],
                None => world[i],
            };
            let (s, r, t) = local.to_scale_rotation_translation();
            Bone {
                name: b.name.clone(),
                parent: b.parent,
                translation: t.into(),
                rotation: r.normalize().into(),
                scale: s.into(),
                inverse_bind: {
                    // letzte Zeile exakt (0, 0, 0, 1), wie glTF verlangt
                    let mut m = world[i].inverse().to_cols_array();
                    (m[3], m[7], m[11], m[15]) = (0.0, 0.0, 0.0, 1.0);
                    m
                },
            }
        })
        .collect();
    let bone_world: Vec<(String, Vec3)> = m
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| (b.name.clone(), poser.head(i)))
        .collect();
    let mut landmarks = estimate_landmarks(&positions[..m.body_vertex_count], &bone_world);
    // Rumpf genauer als über die Hüllbox (die Arme verfälschen sie)
    let pelvis = poser.head(m.bone("pelvis"));
    landmarks.torso_center = [pelvis.x, pelvis.z];
    let (torso_r, arm_r) = body_radii(m, &positions, &poser);
    landmarks.torso_radius = torso_r;
    landmarks.arm_radius = arm_r;

    // Augen feiner unterteilen, damit Iris und Pupille scharf werden
    let mut indices = m.indices.clone();
    let mut joints = m.skin_joints.clone();
    let mut weights = m.skin_weights.clone();
    let eye_start = m.eye_tris[0][0] * 3;
    let eyes = subdivide_eyes(
        &mut positions,
        &mut indices,
        &mut joints,
        &mut weights,
        m,
        2,
    );
    let colors = surface_colors(params, m, &positions, &indices, &eyes);
    let mut overlay = rest.cover.clone();
    overlay.resize(positions.len(), -1.0);
    let [bf, bc] = m.body_tris;
    let parts = vec![
        SurfacePart {
            kind: SurfaceKind::Skin,
            first_index: (bf * 3) as u32,
            index_count: (bc * 3) as u32,
        },
        SurfacePart {
            kind: SurfaceKind::Eye,
            first_index: eye_start as u32,
            index_count: (indices.len() - eye_start) as u32,
        },
    ];
    let avatar = AvatarData {
        name: params.name.clone(),
        positions,
        indices,
        skin: Some(Skin {
            bones,
            joints,
            weights,
        }),
        landmarks,
        colors: Some(colors),
        parts,
        overlay: Some(overlay),
    };
    (avatar, seat)
}

/// Radien der Hüllzylinder für das Anlegen der Schnittteile: Rumpf (waagerecht um die
/// Körpermitte, Arme ausgenommen) und Oberarm (um die Knochenachse), je mit 2 cm Luft.
fn body_radii(m: &Model, positions: &[Vec3], poser: &Poser) -> (f32, f32) {
    let ids = |names: &[&str]| -> Vec<u16> { names.iter().map(|n| m.bone(n) as u16).collect() };
    let torso = ids(&[
        "pelvis",
        "spine_01",
        "spine_02",
        "spine_03",
        "clavicle_l",
        "clavicle_r",
    ]);
    let c = poser.head(m.bone("pelvis"));
    let (ua, la) = (m.bone("upperarm_l"), m.bone("lowerarm_l"));
    let (a, b) = (poser.head(ua), poser.head(la));
    let ab = b - a;
    let (mut tr, mut ar) = (0.0f32, 0.0f32);
    for (i, p) in positions[..m.body_vertex_count].iter().enumerate() {
        let d = m.dominant[i];
        if torso.contains(&d) {
            tr = tr.max(((p.x - c.x).powi(2) + (p.z - c.z).powi(2)).sqrt());
        } else if d as usize == ua {
            let t = ((*p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
            ar = ar.max((*p - (a + ab * t)).length());
        }
    }
    (tr + 0.02, ar + 0.02)
}

trait WithTranslation {
    fn with_translation_rest(self, t: Vec3) -> Mat4;
}

impl WithTranslation for Mat4 {
    fn with_translation_rest(mut self, t: Vec3) -> Mat4 {
        self.w_axis = t.extend(1.0);
        self
    }
}

fn vertex_normals(pos: &[Vec3], indices: &[u32]) -> Vec<Vec3> {
    let mut n = vec![Vec3::ZERO; pos.len()];
    for t in indices.chunks_exact(3) {
        let (a, b, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
        let f = (b - a).cross(c - a);
        for &i in t {
            n[i as usize] += f;
        }
    }
    n.iter().map(|v| v.normalize_or_zero()).collect()
}

/// Unterteilt die Augäpfel `levels`-mal (Mittelpunkte auf die Kugel gelegt). Hängt neue
/// Punkte an und ersetzt die Augendreiecke am Ende der Liste. Liefert je Auge
/// (Mittelpunkt, Punktindizes).
fn subdivide_eyes(
    positions: &mut Vec<Vec3>,
    indices: &mut Vec<u32>,
    joints: &mut Vec<[u16; 4]>,
    weights: &mut Vec<[f32; 4]>,
    m: &Model,
    levels: usize,
) -> Vec<(Vec3, Vec<u32>)> {
    let start = m.eye_tris[0][0] * 3;
    let mut result = Vec::new();
    let mut new_tris: Vec<u32> = Vec::new();
    for [first, count] in m.eye_tris {
        let mut tris: Vec<[u32; 3]> = indices[first * 3..(first + count) * 3]
            .chunks_exact(3)
            .map(|t| [t[0], t[1], t[2]])
            .collect();
        let mut ids: Vec<u32> = tris.iter().flatten().copied().collect();
        ids.sort_unstable();
        ids.dedup();
        let c = ids.iter().map(|&i| positions[i as usize]).sum::<Vec3>() / ids.len() as f32;
        for _ in 0..levels {
            let mut mid = std::collections::HashMap::new();
            let mut next = Vec::with_capacity(tris.len() * 4);
            for t in &tris {
                let mut e = [0u32; 3];
                for k in 0..3 {
                    let (a, b) = (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
                    e[k] = *mid.entry((a, b)).or_insert_with(|| {
                        let (pa, pb) = (positions[a as usize], positions[b as usize]);
                        let r = ((pa - c).length() + (pb - c).length()) / 2.0;
                        positions.push(c + ((pa + pb) / 2.0 - c).normalize() * r);
                        joints.push(joints[a as usize]);
                        weights.push(weights[a as usize]);
                        let id = (positions.len() - 1) as u32;
                        ids.push(id);
                        id
                    });
                }
                next.push([t[0], e[0], e[2]]);
                next.push([t[1], e[1], e[0]]);
                next.push([t[2], e[2], e[1]]);
                next.push([e[0], e[1], e[2]]);
            }
            tris = next;
        }
        new_tris.extend(tris.iter().flatten());
        result.push((c, ids));
    }
    indices.truncate(start);
    indices.extend(new_tris);
    result
}

/// Aufgemalte Unterwäsche (Slip, bei Frauen und Kindern zusätzlich ein Oberteil), damit die
/// Figur wie bei Anprobe-Avataren üblich neutral wirkt. Bestimmt in der Grundhaltung;
/// Ergebnis je Körperpunkt: Abstand zum Rand in m (positiv = bedeckt). Die Grenzen sind
/// eben, daher zeichnet der Shader nach linearer Interpolation eine scharfe Kante.
fn underwear(
    params: &HumanParams,
    m: &Model,
    pos: &[Vec3],
    heads: &[Vec3],
    tails: &[Vec3],
) -> Vec<f32> {
    let r = regions();
    let body = Body {
        model: m,
        pos,
        heads,
        tails,
    };
    let lv = body.levels(r);
    let arms: Vec<u16> = ["upperarm", "lowerarm", "hand"]
        .iter()
        .flat_map(|n| {
            [
                m.bone(&format!("{n}_l")) as u16,
                m.bone(&format!("{n}_r")) as u16,
            ]
        })
        .collect();
    let finger = |i: usize| {
        let n = &m.bones[m.dominant[i] as usize].name;
        ["thumb", "index", "middle", "ring", "pinky"]
            .iter()
            .any(|f| n.starts_with(f))
    };
    let top_needed = params.gender < 0.5 || params.age < 15.0;
    let brief_top = lv.hips + 0.5 * (lv.waist - lv.hips);
    (0..m.body_vertex_count)
        .map(|i| {
            let p = pos[i];
            if arms.contains(&m.dominant[i]) || finger(i) {
                return -1.0;
            }
            let leg_cut = lv.crotch - 0.025 + 0.5 * p.x.abs();
            // Beinausschnitt schräg: Abstand senkrecht zur Linie y = leg_cut(x)
            let brief = (brief_top - p.y).min((p.y - leg_cut) / 1.118);
            let top = if top_needed {
                (p.y - (lv.underbust - 0.03)).min(lv.bust + 0.07 - p.y)
            } else {
                -1.0
            };
            brief.max(top)
        })
        .collect()
}

/// Glättet bedeckte Stellen leicht (Stoff überspannt Mulden und Spitzen).
fn smooth_covered(pos: &mut [Vec3], indices: &[u32], cover: &[f32]) {
    let weight = |d: f32| (d / 0.012 + 0.5).clamp(0.0, 1.0);
    let n = cover.len();
    let mut nb: Vec<Vec<u32>> = vec![Vec::new(); n];
    for t in indices.chunks_exact(3) {
        for k in 0..3 {
            let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
            if a < n && b < n {
                nb[a].push(b as u32);
                nb[b].push(a as u32);
            }
        }
    }
    for _ in 0..10 {
        let old = pos[..n].to_vec();
        for i in 0..n {
            if weight(cover[i]) == 0.0 || nb[i].is_empty() {
                continue;
            }
            let avg = nb[i].iter().map(|&j| old[j as usize]).sum::<Vec3>() / nb[i].len() as f32;
            pos[i] += (avg - old[i]) * (0.5 * weight(cover[i]));
        }
    }
}

/// Farben je Punkt (sRGB) mit Materialkennung im Alphakanal, siehe `AvatarData::colors`.
/// Haut: Alpha 1…127 trägt die Umgebungsverdeckung (Falten, Achseln, zwischen den Fingern).
fn surface_colors(
    params: &HumanParams,
    m: &Model,
    positions: &[Vec3],
    indices: &[u32],
    eyes: &[(Vec3, Vec<u32>)],
) -> Vec<[u8; 4]> {
    let n_body = m.body_vertex_count;
    let normals = vertex_normals(positions, indices);
    // grobes Abstandsfeld nur für die Verdeckung
    let [bf, bc] = m.body_tris;
    let sdf = bake_sdf(positions, &indices[bf * 3..(bf + bc) * 3], 0.012, 0.1, 4.0);
    let mut out = vec![[236, 232, 226, 200]; positions.len()];
    for i in 0..n_body {
        let (p, n) = (positions[i], normals[i]);
        let mut occ = 0.0;
        for (k, d) in [0.012f32, 0.025, 0.045].iter().enumerate() {
            let s = sdf.value(p + n * *d).max(0.0);
            occ += ((d - s) / d).clamp(0.0, 1.0) * 0.5f32.powi(k as i32);
        }
        let ao = (1.0 - occ * 0.75).clamp(0.0, 1.0);
        let [r, g, b] = params.skin_rgb;
        out[i] = [r, g, b, 1 + (ao * 126.0).round() as u8];
    }
    // Augen: Pupille (Ø 4 mm), Iris (Ø 11,5 mm) mit dunklerem Rand, Lederhaut
    for (c, ids) in eyes {
        let front = ids
            .iter()
            .map(|&i| positions[i as usize])
            .max_by(|a, b| a.z.total_cmp(&b.z))
            .unwrap();
        let radius = (front - *c).length();
        let axis = (front - *c) / radius;
        for &i in ids {
            let q = positions[i as usize] - *c;
            // Abstand von der Blickachse
            let off = (q - axis * q.dot(axis)).length();
            let front_side = q.dot(axis) > 0.0;
            let [er, eg, eb] = params.eye_rgb;
            let col = if front_side && off < 0.002 {
                [14, 12, 12]
            } else if front_side && off < 0.0048 {
                [er, eg, eb]
            } else if front_side && off < 0.0058 {
                [er / 2, eg / 2, eb / 2]
            } else {
                [238, 234, 228]
            };
            out[i as usize] = [col[0], col[1], col[2], 200];
        }
    }
    out
}
