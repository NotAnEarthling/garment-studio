//! Körpermaße wie mit dem Maßband: Umfänge als konvexe Hülle eines Schnitts durch das
//! Netz (ein Maßband überspannt Mulden), Längen über Gelenke und Oberflächenpunkte.
//! Alle Werte in Metern, gemessen in der Grundhaltung (A-Pose) vor dem Posieren.

use super::data::Model;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Ein einstellbares Körpermaß.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Measure {
    Height,
    Bust,
    Underbust,
    Waist,
    Hips,
    Neck,
    ShoulderWidth,
    BackLength,
    ArmLength,
    UpperArm,
    Wrist,
    Inseam,
    Thigh,
    Knee,
    Calf,
    Ankle,
}

impl Measure {
    pub const ALL: [Measure; 16] = [
        Measure::Height,
        Measure::Bust,
        Measure::Underbust,
        Measure::Waist,
        Measure::Hips,
        Measure::Neck,
        Measure::ShoulderWidth,
        Measure::BackLength,
        Measure::ArmLength,
        Measure::UpperArm,
        Measure::Wrist,
        Measure::Inseam,
        Measure::Thigh,
        Measure::Knee,
        Measure::Calf,
        Measure::Ankle,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Measure::Height => "Körpergröße",
            Measure::Bust => "Brustumfang",
            Measure::Underbust => "Unterbrustumfang",
            Measure::Waist => "Taillenumfang",
            Measure::Hips => "Hüftumfang",
            Measure::Neck => "Halsumfang",
            Measure::ShoulderWidth => "Schulterbreite",
            Measure::BackLength => "Rückenlänge",
            Measure::ArmLength => "Armlänge",
            Measure::UpperArm => "Oberarmumfang",
            Measure::Wrist => "Handgelenk",
            Measure::Inseam => "Schrittlänge",
            Measure::Thigh => "Oberschenkelumfang",
            Measure::Knee => "Knieumfang",
            Measure::Calf => "Wadenumfang",
            Measure::Ankle => "Knöchelumfang",
        }
    }

    /// Örtliche MakeHuman-Ziele, mit denen das Maß eingestellt wird (ohne -decr/-incr).
    /// Die Körpergröße wird über die Grundwerte geregelt und hat keine.
    pub(crate) fn modifiers(self) -> &'static [&'static str] {
        match self {
            Measure::Height => &[],
            Measure::Bust => &["measure-bust-circ"],
            Measure::Underbust => &["measure-underbust-circ"],
            Measure::Waist => &["measure-waist-circ"],
            Measure::Hips => &["measure-hips-circ"],
            Measure::Neck => &["measure-neck-circ"],
            Measure::ShoulderWidth => &["measure-shoulder-dist"],
            Measure::BackLength => &["measure-napetowaist-dist"],
            Measure::ArmLength => &["measure-upperarm-length", "measure-lowerarm-length"],
            Measure::UpperArm => &["measure-upperarm-circ"],
            Measure::Wrist => &["measure-wrist-circ"],
            Measure::Inseam => &["measure-upperleg-height", "measure-lowerleg-height"],
            Measure::Thigh => &["measure-thigh-circ"],
            Measure::Knee => &["measure-knee-circ"],
            Measure::Calf => &["measure-calf-circ"],
            Measure::Ankle => &["measure-ankle-circ"],
        }
    }

    /// Sinnvoller Bereich für Regler (cm).
    pub fn range_cm(self) -> (f32, f32) {
        match self {
            Measure::Height => (130.0, 210.0),
            Measure::Bust => (60.0, 150.0),
            Measure::Underbust => (55.0, 140.0),
            Measure::Waist => (45.0, 150.0),
            Measure::Hips => (65.0, 160.0),
            Measure::Neck => (25.0, 55.0),
            Measure::ShoulderWidth => (28.0, 55.0),
            Measure::BackLength => (30.0, 55.0),
            Measure::ArmLength => (45.0, 75.0),
            Measure::UpperArm => (18.0, 50.0),
            Measure::Wrist => (11.0, 22.0),
            Measure::Inseam => (55.0, 100.0),
            Measure::Thigh => (35.0, 85.0),
            Measure::Knee => (26.0, 50.0),
            Measure::Calf => (25.0, 55.0),
            Measure::Ankle => (17.0, 32.0),
        }
    }
}

/// Netz und Skelett in Grundhaltung, dazu was zum Messen gebraucht wird.
pub(crate) struct Body<'a> {
    pub model: &'a Model,
    pub pos: &'a [Vec3],
    pub heads: &'a [Vec3],
    pub tails: &'a [Vec3],
}

/// Bereiche des Netzes nach dem stärksten Knochen eines Punkts.
pub(crate) struct Regions {
    torso: Vec<[u32; 3]>,
    hips: Vec<[u32; 3]>,
    neck: Vec<[u32; 3]>,
    arm_l: Vec<[u32; 3]>,
    leg_l: Vec<[u32; 3]>,
    /// Punkte der Körpermitte im Schritt
    midline: Vec<u32>,
    bones: BoneIds,
}

#[derive(Clone, Copy)]
struct BoneIds {
    pelvis: usize,
    spine1: usize,
    spine2: usize,
    neck: usize,
    head: usize,
    upperarm: usize,
    lowerarm: usize,
    hand: usize,
    thigh: usize,
    calf: usize,
    foot: usize,
}

impl Regions {
    pub fn new(m: &Model) -> Self {
        let b = |n| m.bone(n);
        let bones = BoneIds {
            pelvis: b("pelvis"),
            spine1: b("spine_01"),
            spine2: b("spine_02"),
            neck: b("neck_01"),
            head: b("head"),
            upperarm: b("upperarm_l"),
            lowerarm: b("lowerarm_l"),
            hand: b("hand_l"),
            thigh: b("thigh_l"),
            calf: b("calf_l"),
            foot: b("foot_l"),
        };
        let set = |names: &[&str]| -> Vec<u16> { names.iter().map(|n| m.bone(n) as u16).collect() };
        let torso = set(&[
            "pelvis",
            "spine_01",
            "spine_02",
            "spine_03",
            "clavicle_l",
            "clavicle_r",
        ]);
        let hips = set(&["pelvis", "spine_01", "spine_02", "thigh_l", "thigh_r"]);
        let neck = set(&["neck_01", "spine_03", "head"]);
        let arm = set(&["upperarm_l", "lowerarm_l", "hand_l"]);
        let leg = set(&["thigh_l", "calf_l", "foot_l"]);
        let [first, count] = m.body_tris;
        let tris: Vec<[u32; 3]> = m.indices[first * 3..(first + count) * 3]
            .chunks_exact(3)
            .map(|t| [t[0], t[1], t[2]])
            .collect();
        let pick = |s: &[u16], side: f32| -> Vec<[u32; 3]> {
            tris.iter()
                .filter(|t| {
                    t.iter().all(|&i| {
                        s.contains(&m.dominant[i as usize]) && m.base[i as usize].x * side >= -0.002
                    })
                })
                .copied()
                .collect()
        };
        let crotch_bones = [
            bones.pelvis as u16,
            bones.thigh as u16,
            m.bone("thigh_r") as u16,
        ];
        let midline = (0..m.body_vertex_count as u32)
            .filter(|&i| {
                m.base[i as usize].x.abs() < 0.004 && crotch_bones.contains(&m.dominant[i as usize])
            })
            .collect();
        Self {
            torso: pick(&torso, 0.0),
            hips: pick(&hips, 0.0),
            neck: pick(&neck, 0.0),
            arm_l: pick(&arm, 1.0),
            leg_l: pick(&leg, 1.0),
            midline,
            bones,
        }
    }
}

fn cross2(o: Vec2, a: Vec2, b: Vec2) -> f32 {
    (a - o).perp_dot(b - o)
}

/// Umfang der konvexen Hülle.
fn hull_perimeter(mut pts: Vec<Vec2>) -> f32 {
    if pts.len() < 3 {
        return 0.0;
    }
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let mut hull: Vec<Vec2> = Vec::with_capacity(pts.len() * 2);
    for pass in 0..2 {
        let start = hull.len();
        let iter: Box<dyn Iterator<Item = &Vec2>> = if pass == 0 {
            Box::new(pts.iter())
        } else {
            Box::new(pts.iter().rev())
        };
        for &p in iter {
            while hull.len() >= start + 2
                && cross2(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0
            {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    (0..hull.len())
        .map(|i| (hull[(i + 1) % hull.len()] - hull[i]).length())
        .sum()
}

/// Umfang des Schnitts der Dreiecke `tris` mit der Ebene durch `p` mit Normale `n`.
/// `near`: nur Schnittpunkte innerhalb dieses Abstands von `p` (trennt z. B. Hals und Kopf).
fn girth(pos: &[Vec3], tris: &[[u32; 3]], p: Vec3, n: Vec3, near: f32) -> f32 {
    let n = n.normalize();
    let u = n.any_orthonormal_vector();
    let v = n.cross(u);
    let mut pts = Vec::new();
    for t in tris {
        let x = [pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]];
        let d = x.map(|q| (q - p).dot(n));
        for k in 0..3 {
            let (a, b) = (k, (k + 1) % 3);
            if (d[a] < 0.0) != (d[b] < 0.0) {
                let s = d[a] / (d[a] - d[b]);
                let q = x[a] + (x[b] - x[a]) * s;
                if (q - p).length() < near {
                    pts.push(Vec2::new((q - p).dot(u), (q - p).dot(v)));
                }
            }
        }
    }
    hull_perimeter(pts)
}

fn horizontal(pos: &[Vec3], tris: &[[u32; 3]], y: f32) -> f32 {
    girth(pos, tris, Vec3::new(0.0, y, 0.0), Vec3::Y, f32::INFINITY)
}

/// Größter oder kleinster Umfang entlang eines Abschnitts (`steps` Proben).
fn extreme(steps: usize, f: impl Fn(f32) -> f32, largest: bool) -> (f32, f32) {
    let mut best = (
        0.0,
        if largest {
            f32::NEG_INFINITY
        } else {
            f32::INFINITY
        },
    );
    for k in 0..=steps {
        let t = k as f32 / steps as f32;
        let g = f(t);
        if g > 0.0 && ((largest && g > best.1) || (!largest && g < best.1)) {
            best = (t, g);
        }
    }
    best
}

/// Wichtige Höhen des Rumpfs.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Levels {
    pub floor: f32,
    pub top: f32,
    pub crotch: f32,
    pub bust: f32,
    pub underbust: f32,
    pub waist: f32,
    pub hips: f32,
}

impl Body<'_> {
    /// Boden, Scheitel und Schritt (schnell, ändern sich mit jeder Längenänderung).
    pub fn basic_levels(&self, r: &Regions) -> (f32, f32, f32) {
        let body = &self.pos[..self.model.body_vertex_count];
        let (mut floor, mut top) = (f32::INFINITY, f32::NEG_INFINITY);
        for p in body {
            floor = floor.min(p.y);
            top = top.max(p.y);
        }
        let knee = self.heads[r.bones.calf].y;
        let crotch = r
            .midline
            .iter()
            .map(|&i| self.pos[i as usize].y)
            .filter(|&y| y > knee)
            .fold(f32::INFINITY, f32::min);
        (floor, top, crotch)
    }

    /// Alle Höhen; Brust, Unterbrust, Taille und Hüfte werden gesucht.
    pub fn levels(&self, r: &Regions) -> Levels {
        let b = r.bones;
        let (floor, top, crotch) = self.basic_levels(r);
        let h = top - floor;
        // Brust: größter Rumpfumfang zwischen Brustwirbel und knapp unter der Achsel
        let (lo, hi) = (self.heads[b.spine2].y, self.heads[b.upperarm].y - 0.05 * h);
        let (t, _) = extreme(
            30,
            |t| horizontal(self.pos, &r.torso, lo + (hi - lo) * t),
            true,
        );
        let bust = lo + (hi - lo) * t;
        // Unterbrust: wo die Vorderkante unter der Brust zurückweicht
        let front_at = |y: f32| -> f32 {
            let mut f = f32::NEG_INFINITY;
            for t in &r.torso {
                let x = [
                    self.pos[t[0] as usize],
                    self.pos[t[1] as usize],
                    self.pos[t[2] as usize],
                ];
                for k in 0..3 {
                    let (a, c) = (x[k], x[(k + 1) % 3]);
                    if (a.y < y) != (c.y < y) && a.x.abs() < 0.12 {
                        let s = (y - a.y) / (c.y - a.y);
                        f = f.max(a.z + (c.z - a.z) * s);
                    }
                }
            }
            f
        };
        let (u0, u1) = (bust - 0.075 * h, bust - 0.02 * h);
        let mut underbust = u0;
        let mut best = f32::INFINITY;
        for k in 0..=20 {
            let y = u1 + (u0 - u1) * k as f32 / 20.0;
            let f = front_at(y);
            // erstes deutliches Minimum von oben (kleiner Vorrang für höhere Lagen)
            if f < best - 0.001 {
                best = f;
                underbust = y;
            }
        }
        let (w0, w1) = (self.heads[b.spine1].y, underbust - 0.02 * h);
        // Taille: schmalste Stelle; bei flachem Verlauf die Mitte des schmalen Bereichs
        let samples: Vec<(f32, f32)> = (0..=40)
            .map(|k| {
                let y = w0 + (w1 - w0) * k as f32 / 40.0;
                (y, horizontal(self.pos, &r.torso, y))
            })
            .filter(|s| s.1 > 0.0)
            .collect();
        let min = samples.iter().map(|s| s.1).fold(f32::INFINITY, f32::min);
        let near: Vec<f32> = samples
            .iter()
            .filter(|s| s.1 <= min * 1.006)
            .map(|s| s.0)
            .collect();
        let waist = near.iter().sum::<f32>() / near.len().max(1) as f32;
        let (h0, h1) = (crotch + 0.01 * h, waist - 0.03 * h);
        let (t, _) = extreme(
            40,
            |t| horizontal(self.pos, &r.hips, h0 + (h1 - h0) * t),
            true,
        );
        let hips = h0 + (h1 - h0) * t;
        Levels {
            floor,
            top,
            crotch,
            bust,
            underbust,
            waist,
            hips,
        }
    }

    /// Schulterpunkt (Schulterhöhe außen): der Oberflächenpunkt nahe dem Schultergelenk,
    /// der am weitesten schräg nach außen oben liegt.
    fn shoulder_point(&self, r: &Regions, side: f32) -> Vec3 {
        let j = self.heads[r.bones.upperarm];
        let j = Vec3::new(j.x * side, j.y, j.z);
        let dir = Vec3::new(side * 0.6, 1.0, 0.0).normalize();
        let mut best = (f32::NEG_INFINITY, j);
        for p in &self.pos[..self.model.body_vertex_count] {
            let d = *p - j;
            if d.length() < 0.12 && d.z.abs() < 0.03 {
                let s = d.dot(dir);
                if s > best.0 {
                    best = (s, *p);
                }
            }
        }
        best.1
    }

    fn along(&self, tris: &[[u32; 3]], bone: usize, t0: f32, t1: f32, largest: bool) -> f32 {
        let (a, b) = (self.heads[bone], self.tails[bone]);
        let len = (b - a).length();
        extreme(
            16,
            |t| {
                girth(
                    self.pos,
                    tris,
                    a + (b - a) * (t0 + (t1 - t0) * t),
                    b - a,
                    len * 0.9,
                )
            },
            largest,
        )
        .1
    }

    pub fn measure(&self, r: &Regions, lv: &Levels, which: Measure) -> f32 {
        let b = r.bones;
        match which {
            Measure::Height => lv.top - lv.floor,
            Measure::Bust => horizontal(self.pos, &r.torso, lv.bust),
            Measure::Underbust => horizontal(self.pos, &r.torso, lv.underbust),
            Measure::Waist => horizontal(self.pos, &r.torso, lv.waist),
            Measure::Hips => horizontal(self.pos, &r.hips, lv.hips),
            Measure::Neck => {
                let (a, c) = (self.heads[b.neck], self.heads[b.head]);
                girth(self.pos, &r.neck, a + (c - a) * 0.45, c - a, 0.12)
            }
            Measure::ShoulderWidth => {
                (self.shoulder_point(r, 1.0) - self.shoulder_point(r, -1.0)).length()
            }
            Measure::BackLength => self.heads[b.neck].y - lv.waist,
            Measure::ArmLength => {
                let s = self.shoulder_point(r, 1.0);
                (self.heads[b.lowerarm] - s).length()
                    + (self.heads[b.hand] - self.heads[b.lowerarm]).length()
            }
            Measure::UpperArm => self.along(&r.arm_l, b.upperarm, 0.25, 0.6, true),
            Measure::Wrist => self.along(&r.arm_l, b.lowerarm, 0.82, 0.97, false),
            Measure::Inseam => lv.crotch - lv.floor,
            Measure::Thigh => self.along(&r.leg_l, b.thigh, 0.08, 0.35, true),
            Measure::Knee => {
                let (a, c) = (self.heads[b.calf], self.tails[b.calf]);
                girth(self.pos, &r.leg_l, a, c - a, 0.15)
            }
            Measure::Calf => self.along(&r.leg_l, b.calf, 0.15, 0.5, true),
            Measure::Ankle => {
                let (a, c) = (self.heads[b.calf], self.heads[b.foot]);
                girth(self.pos, &r.leg_l, a + (c - a) * 0.9, c - a, 0.1)
            }
        }
    }
}
