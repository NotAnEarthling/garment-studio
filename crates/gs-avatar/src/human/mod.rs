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
mod subdiv;

pub use measure::Measure;
pub use pose::{BB_DROP, CRANK_ANGLE, ChairFit, Pose, RideFit, SeatFit, foot_pitch};
pub use shape::Macro;
pub use sizes::{SizeRow, SizeSystem};

use crate::{AvatarData, Bone, Skin, SurfaceKind, SurfacePart, bake_sdf, estimate_landmarks};
use data::{Model, model};
use glam::{Mat4, Vec3};
use measure::{Body, Levels, Regions};
use pose::{PoseBones, Poser, apply_pose, apply_walk, bone_frame, skin_dq, walk_stride};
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

/// Haarfarben (sRGB) für Kopfhaar und Augenbrauen; frei wählbar über
/// [`HumanParams::hair_rgb`].
pub const HAIR_TONES: [(&str, [u8; 3]); 7] = [
    ("Schwarz", [30, 26, 24]),
    ("Dunkelbraun", [58, 42, 32]),
    ("Braun", [96, 68, 46]),
    ("Dunkelblond", [138, 108, 72]),
    ("Blond", [196, 166, 112]),
    ("Rot", [138, 66, 36]),
    ("Grau", [158, 156, 150]),
];

/// Voreinstellung der Brustform: die Rohdaten sind schon rund, sobald die Warze
/// weggeformt ist; dazu leicht birnenförmig.
pub const BREAST_ROUND: f32 = 0.0;
pub const BREAST_TEARDROP: f32 = 0.15;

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
    /// Brustform: 0 wie in den MakeHuman-Daten (eher spitz) … 1 rund
    pub breast_round: f32,
    /// Brustform: 0 … 1 Volumen nach unten (Tropfenform)
    pub breast_teardrop: f32,
    /// Sollmaße in cm; nicht angegebene Maße folgen dem Körperbau
    pub measurements: BTreeMap<Measure, f32>,
    pub pose: Pose,
    pub skin_rgb: [u8; 3],
    pub eye_rgb: [u8; 3],
    /// Kurzhaarschnitt und Augenbrauen (aufgemalt)
    pub hair_rgb: [u8; 3],
    /// Kopfhaar aufmalen (kurz geschoren); aus: kahl
    pub hair: bool,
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
            breast_round: BREAST_ROUND,
            breast_teardrop: BREAST_TEARDROP,
            measurements: m.iter().copied().collect(),
            pose: Pose::APose,
            skin_rgb: SKIN_TONES[1].1,
            eye_rgb: [86, 110, 140],
            hair_rgb: HAIR_TONES[2].1,
            hair: true,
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
            breast_round: self.breast_round,
            breast_teardrop: self.breast_teardrop,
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
    /// Ebenen der Unterwäsche (für die Punkte der Unterteilung)
    underwear: Option<Underwear>,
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
    soften_breasts(params, m, &mut positions, &heads, &tails);
    if params.underwear {
        // Slip leicht glätten (Stoff überspannt Mulden); das Oberteil nicht, sonst wird die
        // Brust kegelförmig
        let uw = Underwear::new(params, m, &positions, &heads, &tails);
        let brief = Underwear { top: None, ..uw };
        let excl = uncovered(m);
        let c: Vec<f32> = (0..m.body_vertex_count)
            .map(|i| brief.cover(positions[i], excl[i]))
            .collect();
        smooth_covered(&mut positions, &m.indices, &c);
    }
    let underwear = params
        .underwear
        .then(|| Underwear::new(params, m, &positions, &heads, &tails));
    let rest = Rest {
        positions,
        heads,
        tails,
        underwear,
    };
    let (avatar, seat) = pose_avatar(params, &rest, None);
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
        self.params.hair_rgb = params.hair_rgb;
        self.params.hair = params.hair;
        self.params.name = params.name.clone();
        (self.avatar, self.seat) = pose_avatar(&self.params, &self.rest, None);
    }

    /// Gehzyklus als Folge von Körperformen (`phases` Stufen eines Doppelschritts, gehen
    /// auf der Stelle wie auf einem Laufband). Alle Formen haben das Netz von `avatar`.
    pub fn walk_cycle(&self, phases: usize) -> Vec<Vec<Vec3>> {
        let n = phases.max(2);
        let posed: Vec<(Vec<Vec3>, f32)> = std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..n)
                .map(|k| {
                    scope.spawn(move || {
                        let (a, _, floor) = pose_avatar_floor(
                            &self.params,
                            &self.rest,
                            Drive::Walk(k as f32 / n as f32),
                        );
                        (a.positions, floor)
                    })
                })
                .collect();
            jobs.into_iter()
                .map(|j| j.join().expect("Gehphase"))
                .collect()
        });
        // Der Standfuß steht in jeder Phase schon genau auf dem Boden (siehe apply_walk),
        // daraus ergibt sich das natürliche Heben und Senken des Körpers. Gemessen wird der
        // Boden am geglätteten Körper; die Abweichung dazu ist je Phase etwas anders (je
        // nachdem, welche Ecke der Sohle aufliegt), deshalb einheitlich der Mittelwert.
        let floor = posed.iter().map(|p| p.1).sum::<f32>() / n as f32;
        posed
            .into_iter()
            .map(|(mut pos, _)| {
                for p in &mut pos {
                    p.y -= floor;
                }
                pos
            })
            .collect()
    }

    /// Animation zwischen Haltungen: `keys` sind (Zeit in s, Haltung), aufsteigend. Liefert
    /// die Körperform alle `dt` Sekunden von der ersten bis zur letzten Zeit. Zwischen zwei
    /// Schlüsseln drehen die Gelenke gleichmäßig beschleunigt und gebremst (Smoothstep),
    /// Gliedmaßen behalten ihre Länge. Sitzen und Radfahren brauchen ein Requisit und
    /// werden hier wie Stehen ohne Requisit behandelt (ohne Sitzfläche).
    pub fn animation_bodies(&self, keys: &[(f32, Pose)], dt: f32) -> Vec<Vec<Vec3>> {
        if keys.is_empty() {
            return Vec::new();
        }
        let dt = dt.max(1e-3);
        let mats: Vec<Vec<Mat4>> = keys
            .iter()
            .map(|k| pose_matrices(&self.rest, k.1))
            .collect();
        let t0 = keys[0].0;
        let t1 = keys[keys.len() - 1].0;
        let frames = ((t1 - t0) / dt).round().max(0.0) as usize + 1;
        let bones: Vec<Vec<Mat4>> = (0..frames)
            .map(|f| {
                let t = t0 + f as f32 * dt;
                let i = keys
                    .windows(2)
                    .position(|w| t <= w[1].0)
                    .unwrap_or(keys.len().saturating_sub(2));
                if keys.len() == 1 {
                    return mats[0].clone();
                }
                let (a, b) = (keys[i], keys[i + 1]);
                let s = ((t - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0);
                let s = s * s * (3.0 - 2.0 * s);
                blend_bones(&self.rest, &mats[i], &mats[i + 1], s)
            })
            .collect();
        let posed: Vec<(Vec<Vec3>, f32)> = std::thread::scope(|scope| {
            let jobs: Vec<_> = bones
                .iter()
                .map(|b| {
                    scope.spawn(move || {
                        let (a, _, floor) =
                            pose_avatar_floor(&self.params, &self.rest, Drive::Bones(b));
                        (a.positions, floor)
                    })
                })
                .collect();
            jobs.into_iter()
                .map(|j| j.join().expect("Animationsbild"))
                .collect()
        });
        posed.into_iter().map(|p| p.0).collect()
    }

    /// Länge eines Doppelschritts (m) im Gehzyklus von [`Human::walk_cycle`]. Geteilt durch
    /// die Dauer des Zyklus ergibt das die Gehgeschwindigkeit (für den Fahrtwind).
    pub fn walk_stride(&self) -> f32 {
        let m = model();
        let len = |n: &str| {
            let b = m.bone(n);
            (self.rest.tails[b] - self.rest.heads[b]).length()
        };
        walk_stride(len("thigh_l"), len("calf_l"))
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
            || a.breast_round != params.breast_round
            || a.breast_teardrop != params.breast_teardrop
            || a.measurements != params.measurements
            || a.underwear != params.underwear
    }
}

fn pose_avatar(
    params: &HumanParams,
    rest: &Rest,
    walk: Option<f32>,
) -> (AvatarData, Option<SeatFit>) {
    let drive = match walk {
        Some(p) => Drive::Walk(p),
        None => Drive::Pose(params.pose),
    };
    let (a, seat, _) = pose_avatar_floor(params, rest, drive);
    (a, seat)
}

/// Was die Knochen stellt: eine Haltung, eine Phase des Gehzyklus oder fertige
/// Knochenmatrizen (Animation zwischen Haltungen).
#[derive(Clone, Copy)]
enum Drive<'a> {
    Pose(Pose),
    Walk(f32),
    Bones(&'a [Mat4]),
}

/// Knochenmatrizen (Ruhe → Haltung, vor dem Absenken auf den Boden) einer Haltung.
fn pose_matrices(rest: &Rest, pose: Pose) -> Vec<Mat4> {
    let m = model();
    let parents: Vec<Option<usize>> = m.bones.iter().map(|b| b.parent).collect();
    let mut poser = Poser::new(&parents, &rest.heads, &rest.tails);
    let pb = pose_bones(m, rest);
    apply_pose(&mut poser, &pb, pose);
    poser.m
}

/// Mischt zwei Sätze Knochenmatrizen: Drehungen je Knochen relativ zum Elternknochen
/// sphärisch, Gelenke folgen der Kette (so bleiben Arme und Beine gleich lang). Nur die
/// Wurzel wird linear verschoben.
fn blend_bones(rest: &Rest, a: &[Mat4], b: &[Mat4], t: f32) -> Vec<Mat4> {
    let m = model();
    let n = m.bones.len();
    let rot = |x: &Mat4| x.to_scale_rotation_translation().1.normalize();
    let mut out: Vec<Option<Mat4>> = vec![None; n];
    let mut world_rot: Vec<glam::Quat> = vec![glam::Quat::IDENTITY; n];
    // Eltern vor Kindern (die Reihenfolge der Daten ist nicht zugesichert)
    fn solve(
        i: usize,
        m: &Model,
        rest: &Rest,
        a: &[Mat4],
        b: &[Mat4],
        t: f32,
        out: &mut Vec<Option<Mat4>>,
        world_rot: &mut Vec<glam::Quat>,
        rot: &dyn Fn(&Mat4) -> glam::Quat,
    ) {
        if out[i].is_some() {
            return;
        }
        let h = rest.heads[i];
        let (ra, rb) = (rot(&a[i]), rot(&b[i]));
        let (r, head) = match m.bones[i].parent {
            Some(p) => {
                solve(p, m, rest, a, b, t, out, world_rot, rot);
                let (pa, pb) = (rot(&a[p]), rot(&b[p]));
                let la = pa.inverse() * ra;
                let mut lb = pb.inverse() * rb;
                if la.dot(lb) < 0.0 {
                    lb = -lb;
                }
                let local = la.slerp(lb, t).normalize();
                let parent = out[p].expect("Elternknochen gerade gelöst");
                (world_rot[p] * local, parent.transform_point3(h))
            }
            None => {
                let mut rb2 = rb;
                if ra.dot(rb2) < 0.0 {
                    rb2 = -rb2;
                }
                (
                    ra.slerp(rb2, t).normalize(),
                    a[i].transform_point3(h).lerp(b[i].transform_point3(h), t),
                )
            }
        };
        world_rot[i] = r;
        out[i] =
            Some(Mat4::from_translation(head) * Mat4::from_quat(r) * Mat4::from_translation(-h));
    }
    for i in 0..n {
        solve(i, m, rest, a, b, t, &mut out, &mut world_rot, &rot);
    }
    out.into_iter()
        .map(|x| x.expect("alle Knochen gelöst"))
        .collect()
}

fn pose_bones(m: &Model, rest: &Rest) -> PoseBones {
    let lr = |n: &str| [m.bone(&format!("{n}_l")), m.bone(&format!("{n}_r"))];
    let finger = |side: &str| {
        ["index", "middle", "ring", "pinky", "thumb"]
            .map(|f| [1, 2, 3].map(|j| m.bone(&format!("{f}_0{j}_{side}"))))
    };
    let body = &rest.positions[..m.body_vertex_count];
    let ground = body.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    let height = body.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max) - ground;
    PoseBones {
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
        ground,
        sole: [0, 1].map(|k| {
            let foot = lr("foot")[k];
            let mut under = vec![false; m.bones.len()];
            under[foot] = true;
            for (i, b) in m.bones.iter().enumerate() {
                if let Some(par) = b.parent {
                    under[i] = under[i] || under[par];
                }
            }
            body.iter()
                .zip(&m.dominant)
                .filter(|(_, d)| under[**d as usize])
                .map(|(v, _)| *v)
                .collect()
        }),
    }
}

/// Wie [`pose_avatar`], liefert dazu, um wie viel die Figur abgesenkt wurde, damit sie auf
/// dem Boden steht.
fn pose_avatar_floor(
    params: &HumanParams,
    rest: &Rest,
    drive: Drive,
) -> (AvatarData, Option<SeatFit>, f32) {
    let m = model();
    let parents: Vec<Option<usize>> = m.bones.iter().map(|b| b.parent).collect();
    let mut poser = Poser::new(&parents, &rest.heads, &rest.tails);
    let pb = pose_bones(m, rest);
    let mut seat = match drive {
        Drive::Walk(phase) => {
            apply_walk(&mut poser, &pb, phase);
            None
        }
        Drive::Pose(pose) => apply_pose(&mut poser, &pb, pose),
        Drive::Bones(b) => {
            poser.m = b.to_vec();
            None
        }
    };

    let rest_normals = vertex_normals(&rest.positions, &m.indices);
    let (mut positions, _) = skin_dq(
        &poser.m,
        &rest.positions,
        &rest_normals,
        &m.skin_joints,
        &m.skin_weights,
    );
    // Nach dem Posieren wieder auf den Boden stellen (auf dem Fahrrad: Räder auf den Boden);
    // maßgeblich ist der unterteilte (geglättete) Körper, der an den Sohlen etwas höher liegt
    let floor = match &seat {
        Some(SeatFit::Bicycle(r)) => r.bottom_bracket.y - (r.wheel_radius - BB_DROP),
        _ => {
            let [bf, bc] = m.body_tris;
            let mut p = positions.clone();
            let mut idx = m.indices.clone();
            let (mut j, mut w) = (m.skin_joints.clone(), m.skin_weights.clone());
            let mut scratch = vec![0.0f32; p.len()];
            let body = subdiv::loop_subdivide(
                &mut p,
                &mut idx,
                bf * 3..(bf + bc) * 3,
                &mut j,
                &mut w,
                &mut scratch,
            );
            idx[body]
                .iter()
                .map(|&i| p[i as usize].y)
                .fold(f32::INFINITY, f32::min)
        }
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
    // Körper einmal glatt unterteilen (rundere Formen, wie MakeHuman sie zeigt). Die
    // Unterwäsche-Kanten werden auf der ebenso unterteilten Grundhaltung neu bestimmt,
    // damit sie gerade bleiben.
    let [bf, bc] = m.body_tris;
    let mut rest_pos = rest.positions.clone();
    rest_pos.resize(positions.len(), Vec3::ZERO);
    let mut excl: Vec<f32> = uncovered(m).iter().map(|&e| e as u8 as f32).collect();
    excl.resize(positions.len(), 1.0);
    let mut rest_idx = indices.clone();
    let (mut rj, mut rw) = (joints.clone(), weights.clone());
    subdiv::loop_subdivide(
        &mut rest_pos,
        &mut rest_idx,
        bf * 3..(bf + bc) * 3,
        &mut rj,
        &mut rw,
        &mut excl,
    );
    let mut overlay = vec![-1.0f32; positions.len()];
    let body = subdiv::loop_subdivide(
        &mut positions,
        &mut indices,
        bf * 3..(bf + bc) * 3,
        &mut joints,
        &mut weights,
        &mut overlay,
    );
    if let Some(uw) = &rest.underwear {
        for &i in &indices[body.clone()] {
            let i = i as usize;
            overlay[i] = uw.cover(rest_pos[i], excl[i] > 0.0);
        }
    }
    let eye_start = eye_start + (body.len() - bc * 3);
    let face = Face::new(m, &rest.positions, rest.heads[m.bone("head")]);
    let mut colors = surface_colors(params, &positions, &indices, body.clone(), &eyes);
    let mut on_body = vec![false; positions.len()];
    for &i in &indices[body.clone()] {
        on_body[i as usize] = true;
    }
    let rest_normals = vertex_normals(&rest_pos, &rest_idx);
    for (i, c) in colors.iter_mut().enumerate() {
        if on_body[i] {
            face.paint(params, rest_pos[i], rest_normals[i], c);
        }
    }
    let parts = vec![
        SurfacePart {
            kind: SurfaceKind::Skin,
            first_index: body.start as u32,
            index_count: body.len() as u32,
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
    (avatar, seat, floor)
}

/// Gesicht und Kopfhaar, in der Grundhaltung vermessen: Augenmitten, Mundlinie und
/// Kopfmitte. Die Maße darunter sind in Augenabständen angegeben, damit sie für Kinder
/// und Erwachsene gleichermaßen passen.
struct Face {
    eyes: [Vec3; 2],
    /// Augenabstand (Pupillen)
    ipd: f32,
    /// Höhe des Mundspalts
    mouth_y: f32,
    /// Tiefe der Mundmitte
    mouth_z: f32,
    /// Kopfmitte (x = 0)
    center: Vec3,
}

impl Face {
    fn new(m: &Model, rest: &[Vec3], head: Vec3) -> Face {
        let eye = |k: usize| {
            let [f, c] = m.eye_tris[k];
            let ids = &m.indices[f * 3..(f + c) * 3];
            ids.iter().map(|&i| rest[i as usize]).sum::<Vec3>() / ids.len() as f32
        };
        let eyes = [eye(0), eye(1)];
        let ipd = eyes[0].distance(eyes[1]);
        let ey = (eyes[0].y + eyes[1].y) * 0.5;
        // Mundspalt im Profil der Mittellinie: von der Nasenspitze abwärts die erste Mulde
        // (unter der Nase), dann die Oberlippe, dann die nächste Mulde
        let n = m.body_vertex_count;
        let step = 0.02 * ipd;
        let ks: Vec<f32> = (0..60).map(|k| -0.3 - 0.02 * k as f32).collect();
        let raw: Vec<f32> = ks
            .iter()
            .map(|k| {
                let y = ey + k * ipd;
                rest[..n]
                    .iter()
                    .filter(|p| p.x.abs() < 0.15 * ipd && (p.y - y).abs() < 1.5 * step)
                    .map(|p| p.z)
                    .fold(f32::NEG_INFINITY, f32::max)
            })
            .collect();
        let z: Vec<f32> = (0..raw.len())
            .map(|i| {
                let g = |j: usize| raw[j.min(raw.len() - 1)];
                let l = if i > 0 { g(i - 1) } else { g(i) };
                (l + 2.0 * g(i) + g(i + 1)) * 0.25
            })
            .collect();
        let nose = (0..30)
            .filter(|&i| z[i].is_finite())
            .max_by(|&a, &b| z[a].total_cmp(&z[b]))
            .unwrap_or(0);
        let next = |from: usize, up: bool| {
            (from + 1..z.len() - 1).find(|&i| {
                let (a, b, c) = (z[i - 1], z[i], z[i + 1]);
                a.is_finite()
                    && b.is_finite()
                    && c.is_finite()
                    && if up { b >= a && b > c } else { b <= a && b < c }
            })
        };
        let gap = next(nose, false)
            .and_then(|i| next(i, true))
            .and_then(|i| next(i, false));
        let (mouth_y, mouth_z) = match gap {
            Some(i) => (ey + ks[i] * ipd, z[i]),
            None => {
                let i = 40;
                (ey + ks[i] * ipd, z[i])
            }
        };
        Face {
            eyes,
            ipd,
            mouth_y,
            mouth_z,
            center: Vec3::new(0.0, ey, head.z),
        }
    }

    /// Färbt einen Hautpunkt (Grundhaltung `p`, Normale `n`) als Haar, Braue oder Lippe.
    fn paint(&self, params: &HumanParams, p: Vec3, n: Vec3, c: &mut [u8; 4]) {
        let d = self.ipd;
        let skin = Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32);
        let hair = Vec3::from(params.hair_rgb.map(|v| v as f32));
        let female = 1.0 - params.gender.clamp(0.0, 1.0);
        let mut col = skin;
        let q = p - self.center;
        let front = n.z > 0.2 && q.z > 0.0;

        // Lippen: Linse um den Mundspalt, Oberlippe mit angedeutetem Amorbogen
        if front && (q.y - (self.mouth_y - self.center.y)).abs() < 0.4 * d {
            let u = p.x.abs() / (0.38 * d);
            if u < 1.0 && p.z > self.mouth_z - 0.45 * d {
                let dy = p.y - self.mouth_y;
                let shape = (1.0 - u * u).max(0.0).powf(0.55);
                let bow = 1.0 - 0.18 * (-(u / 0.18).powi(2)).exp();
                let half = if dy > 0.0 {
                    0.15 * d * shape * bow
                } else {
                    0.18 * d * shape
                };
                let edge = 0.05 * d;
                let a = ((half - dy.abs()) / edge + 0.5).clamp(0.0, 1.0);
                let lip = skin * Vec3::new(0.88, 0.66, 0.66 + 0.04 * female);
                col = col.lerp(lip, a * (0.45 + 0.3 * female));
            }
        }

        // Augenbrauen: Bogen über jedem Auge, innen kräftiger
        for e in self.eyes {
            if !front {
                break;
            }
            let out = (p.x.abs() - e.x.abs()) / d;
            if !(-0.42..=0.55).contains(&out) {
                continue;
            }
            let t = (out + 0.42) / 0.97;
            let mid = e.y + d * (0.33 + 0.07 * (1.0 - ((t - 0.55) / 0.55).powi(2)).max(0.0));
            let half = d * (0.042 - 0.024 * t) * (1.0 + 0.5 * params.gender.clamp(0.0, 1.0));
            let dist = (p.y - mid).abs();
            let edge = 0.05 * d;
            let mut a = ((half - dist) / edge + 0.5).clamp(0.0, 1.0);
            // Enden ausblenden
            a *= ((out + 0.42) / 0.08).clamp(0.0, 1.0) * ((0.55 - out) / 0.15).clamp(0.0, 1.0);
            col = col.lerp(hair, a * 0.65);
        }

        // Kopfhaar: kurz geschoren, Haaransatz abhängig von der Richtung um die Kopfmitte
        if params.hair {
            let az = q.x.abs().atan2(q.z); // 0 vorn, π/2 seitlich, π hinten
            const LINE: [(f32, f32); 7] = [
                (0.0, 1.12),
                (0.6, 1.05),
                (1.0, 0.88),
                (1.35, 0.62),
                (1.75, 0.55),
                (2.3, -0.3),
                (std::f32::consts::PI, -0.85),
            ];
            let mut h = LINE[0].1;
            for w in LINE.windows(2) {
                if az >= w[0].0 && az <= w[1].0 {
                    let t = (az - w[0].0) / (w[1].0 - w[0].0);
                    h = w[0].1 + (w[1].1 - w[0].1) * t;
                }
            }
            let edge = 0.12 * d;
            let a = ((q.y - h * d) / edge + 0.5).clamp(0.0, 1.0);
            if a > 0.0 {
                // Kopfhaut scheint leicht durch
                col = col.lerp(hair, a * 0.88);
            }
        }
        let col = col.round().clamp(Vec3::ZERO, Vec3::splat(255.0));
        (c[0], c[1], c[2]) = (col.x as u8, col.y as u8, col.z as u8);
    }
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
/// Figur wie bei Anprobe-Avataren üblich neutral wirkt. Bestimmt in der Grundhaltung über
/// Ebenen; je Punkt: Abstand zum Rand in m (positiv = bedeckt). Die Grenzen sind eben, daher
/// zeichnet der Shader nach linearer Interpolation eine scharfe Kante.
#[derive(Clone, Copy, Debug)]
struct Underwear {
    brief_top: f32,
    crotch: f32,
    /// Oberteil: (unten, oben), falls vorhanden
    top: Option<(f32, f32)>,
}

impl Underwear {
    fn new(params: &HumanParams, m: &Model, pos: &[Vec3], heads: &[Vec3], tails: &[Vec3]) -> Self {
        let lv = Body {
            model: m,
            pos,
            heads,
            tails,
        }
        .levels(regions());
        let top_needed = params.gender < 0.5 || params.age < 15.0;
        Self {
            brief_top: lv.hips + 0.5 * (lv.waist - lv.hips),
            crotch: lv.crotch,
            top: top_needed.then_some((lv.underbust - 0.03, lv.bust + 0.07)),
        }
    }

    /// Abstand zum Rand an der Stelle `p` (Grundhaltung); `excluded`: Arm oder Finger.
    fn cover(&self, p: Vec3, excluded: bool) -> f32 {
        if excluded {
            return -1.0;
        }
        let leg_cut = self.crotch - 0.025 + 0.5 * p.x.abs();
        // Beinausschnitt schräg: Abstand senkrecht zur Linie y = leg_cut(x)
        let brief = (self.brief_top - p.y).min((p.y - leg_cut) / 1.118);
        let top = match self.top {
            Some((lo, hi)) => (p.y - lo).min(hi - p.y),
            None => -1.0,
        };
        brief.max(top)
    }
}

/// Punkte, die nie bedeckt sind (Arme, Hände, Finger).
fn uncovered(m: &Model) -> Vec<bool> {
    let arms: Vec<u16> = ["upperarm", "lowerarm", "hand"]
        .iter()
        .flat_map(|n| {
            [
                m.bone(&format!("{n}_l")) as u16,
                m.bone(&format!("{n}_r")) as u16,
            ]
        })
        .collect();
    (0..m.body_vertex_count)
        .map(|i| {
            let n = &m.bones[m.dominant[i] as usize].name;
            arms.contains(&m.dominant[i])
                || ["thumb", "index", "middle", "ring", "pinky"]
                    .iter()
                    .any(|f| n.starts_with(f))
        })
        .collect()
}

/// Formt die Brustwarzen weg (mit und ohne aufgemalte Unterwäsche; die Brust soll rund sein).
/// Warze und Hof sind im MakeHuman-Netz deutlich feiner vermascht als die übrige Brust;
/// diese Stelle wird je Seite gesucht und mit Laplace-Glättung zu einer glatten Haut
/// zwischen ihrem Rand eingeebnet. Die Gesamtform kommt aus den MakeHuman-Zielen (siehe
/// `breast_round`, `breast_teardrop`).
fn soften_breasts(
    params: &HumanParams,
    m: &Model,
    pos: &mut [Vec3],
    heads: &[Vec3],
    tails: &[Vec3],
) {
    // auch ohne Unterwäsche: die Brust soll rund sein, ohne Warze
    let uw = Underwear::new(params, m, pos, heads, tails);
    let Some(top) = uw.top else {
        return;
    };
    let n = m.body_vertex_count;
    let excl = uncovered(m);
    let only_top = Underwear {
        brief_top: f32::NEG_INFINITY,
        crotch: f32::INFINITY,
        top: Some(top),
    };
    let covered: Vec<bool> = (0..n)
        .map(|i| only_top.cover(pos[i], excl[i]) > 0.01)
        .collect();
    let mut nb: Vec<Vec<u32>> = vec![Vec::new(); n];
    for t in m.indices.chunks_exact(3) {
        for k in 0..3 {
            let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
            if a < n && b < n && (covered[a] || covered[b]) {
                nb[a].push(b as u32);
                nb[b].push(a as u32);
            }
        }
    }
    for l in &mut nb {
        l.sort_unstable();
        l.dedup();
    }
    let edge = |i: usize| {
        nb[i]
            .iter()
            .map(|&j| pos[i].distance(pos[j as usize]))
            .sum::<f32>()
            / nb[i].len().max(1) as f32
    };
    let el: Vec<f32> = (0..n).map(edge).collect();
    let mut lens: Vec<f32> = (0..n).filter(|&i| covered[i]).map(|i| el[i]).collect();
    if lens.is_empty() {
        return;
    }
    lens.sort_by(f32::total_cmp);
    let fine = lens[lens.len() / 2] * 0.6;
    let normals = vertex_normals(pos, &m.indices);
    for side in [1.0f32, -1.0] {
        let patch: Vec<usize> = (0..n)
            .filter(|&i| covered[i] && pos[i].x * side > 0.0 && normals[i].z > 0.3 && el[i] < fine)
            .collect();
        if patch.len() < 8 {
            continue;
        }
        let c = patch.iter().map(|&i| pos[i]).sum::<Vec3>() / patch.len() as f32;
        let r = patch
            .iter()
            .map(|&i| pos[i].distance(c))
            .fold(0.0f32, f32::max);
        // Warze mit Hof ist 2 bis 3 cm groß; sonst wurde nicht die Warze gefunden
        if r > 0.04 {
            continue;
        }
        // örtliches Achsenkreuz: Höhe entlang der mittleren Flächennormale
        let up = patch
            .iter()
            .map(|&i| normals[i])
            .sum::<Vec3>()
            .normalize_or_zero();
        if up == Vec3::ZERO {
            continue;
        }
        let near: Vec<usize> = (0..n)
            .filter(|&i| covered[i] && pos[i].distance(c) < 2.5 * r && normals[i].dot(up) > 0.2)
            .collect();
        let ax = up.any_orthonormal_vector();
        let ay = up.cross(ax);
        let local = |p: Vec3| {
            let d = p - c;
            (d.dot(ax), d.dot(ay), d.dot(up))
        };
        // Höhenfeld h(u, v) = a + b u + c v + d u² + e uv + f v² durch den Ring um die Warze
        let mut ata = [[0.0f64; 6]; 6];
        let mut atb = [0.0f64; 6];
        for &i in &near {
            let d = pos[i].distance(c);
            if d < 1.1 * r || d > 1.8 * r {
                continue;
            }
            let (u, v, h) = local(pos[i]);
            let (u, v) = (u as f64 / r as f64, v as f64 / r as f64);
            let row = [1.0, u, v, u * u, u * v, v * v];
            for (k, rk) in row.iter().enumerate() {
                for (l, rl) in row.iter().enumerate() {
                    ata[k][l] += rk * rl;
                }
                atb[k] += rk * h as f64;
            }
        }
        let Some(coef) = solve6(ata, atb) else {
            continue;
        };
        for &i in &near {
            let d = pos[i].distance(c);
            let w = ((1.7 * r - d) / (0.5 * r)).clamp(0.0, 1.0);
            if w == 0.0 {
                continue;
            }
            let (u, v, h) = local(pos[i]);
            let (uu, vv) = (u as f64 / r as f64, v as f64 / r as f64);
            let fit = (coef[0]
                + coef[1] * uu
                + coef[2] * vv
                + coef[3] * uu * uu
                + coef[4] * uu * vv
                + coef[5] * vv * vv) as f32;
            // nur nach innen: der Stoff liegt auf der Wölbung, die Warze verschwindet darunter
            if h > fit {
                pos[i] -= up * ((h - fit) * w);
            }
        }
    }
}

/// Löst ein 6×6-Gleichungssystem (Gauß mit Spaltenpivot).
fn solve6(mut a: [[f64; 6]; 6], mut b: [f64; 6]) -> Option<[f64; 6]> {
    for k in 0..6 {
        let p = (k..6).max_by(|&i, &j| a[i][k].abs().total_cmp(&a[j][k].abs()))?;
        if a[p][k].abs() < 1e-12 {
            return None;
        }
        a.swap(k, p);
        b.swap(k, p);
        for i in k + 1..6 {
            let f = a[i][k] / a[k][k];
            for j in k..6 {
                a[i][j] -= f * a[k][j];
            }
            b[i] -= f * b[k];
        }
    }
    let mut x = [0.0f64; 6];
    for k in (0..6).rev() {
        let s: f64 = (k + 1..6).map(|j| a[k][j] * x[j]).sum();
        x[k] = (b[k] - s) / a[k][k];
    }
    Some(x)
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
    // Taubin-Glättung: abwechselnd glätten (λ) und zurückblähen (μ). Reine Laplace-Schritte
    // ließen die bedeckte Fläche schrumpfen; am Bund und an den Beinausschnitten stünde die
    // Haut dann über, als schnüre der Slip ein.
    const LAMBDA: f32 = 0.5;
    const MU: f32 = -0.53;
    for k in 0..20 {
        let factor = if k % 2 == 0 { LAMBDA } else { MU };
        let old = pos[..n].to_vec();
        for i in 0..n {
            if weight(cover[i]) == 0.0 || nb[i].is_empty() {
                continue;
            }
            let avg = nb[i].iter().map(|&j| old[j as usize]).sum::<Vec3>() / nb[i].len() as f32;
            pos[i] += (avg - old[i]) * (factor * weight(cover[i]));
        }
    }
}

/// Farben je Punkt (sRGB) mit Materialkennung im Alphakanal, siehe `AvatarData::colors`.
/// Haut: Alpha 1…127 trägt die Umgebungsverdeckung (Falten, Achseln, zwischen den Fingern).
fn surface_colors(
    params: &HumanParams,
    positions: &[Vec3],
    indices: &[u32],
    body: std::ops::Range<usize>,
    eyes: &[(Vec3, Vec<u32>)],
) -> Vec<[u8; 4]> {
    let normals = vertex_normals(positions, indices);
    // grobes Abstandsfeld nur für die Verdeckung
    let sdf = bake_sdf(positions, &indices[body.clone()], 0.012, 0.1, 4.0);
    let mut out = vec![[236, 232, 226, 200]; positions.len()];
    let mut skin: Vec<u32> = indices[body].to_vec();
    skin.sort_unstable();
    skin.dedup();
    for i in skin.into_iter().map(|i| i as usize) {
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
