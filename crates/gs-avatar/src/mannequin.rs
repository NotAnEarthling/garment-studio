//! Eingebaute Schaufensterpuppe (eigene Geometrie, frei verwendbar):
//! Ellipsoide und Kapseln in A-Pose, 1,75 m groß, mit einfachem Skelett,
//! damit Skin-Gewichte und GLB-Export ohne fremden Avatar getestet werden können.

use crate::{Arm, AvatarData, Bone, Landmarks, Skin};
use glam::Vec3;
use std::f32::consts::PI;

struct Part {
    positions: Vec<Vec3>,
    indices: Vec<u32>,
    bones: Vec<String>,
}

struct Ring {
    center: Vec3,
    radius: [f32; 2],
}

/// Gitter aus Ringen; Dreiecke zeigen nach außen relativ zur Achse a..b.
fn ring_mesh(
    rings: &[Ring],
    u: Vec3,
    v: Vec3,
    seg: usize,
    axis_a: Vec3,
    axis_b: Vec3,
    bones: &[&str],
) -> Part {
    let mut positions = Vec::new();
    for r in rings {
        for s in 0..seg {
            let t = 2.0 * PI * s as f32 / seg as f32;
            positions.push(r.center + u * (t.cos() * r.radius[0]) + v * (t.sin() * r.radius[1]));
        }
    }
    let axis = axis_b - axis_a;
    let axis_len2 = axis.length_squared().max(1e-12);
    let mut indices = Vec::new();
    let mut push_tri = |a: usize, b: usize, c: usize| {
        let (pa, pb, pc) = (positions[a], positions[b], positions[c]);
        let n = (pb - pa).cross(pc - pa);
        if n.length() < 1e-12 {
            return;
        }
        let cen = (pa + pb + pc) / 3.0;
        let t = ((cen - axis_a).dot(axis) / axis_len2).clamp(0.0, 1.0);
        let out = cen - (axis_a + axis * t);
        if n.dot(out) >= 0.0 {
            indices.extend([a as u32, b as u32, c as u32]);
        } else {
            indices.extend([a as u32, c as u32, b as u32]);
        }
    };
    for k in 0..rings.len() - 1 {
        for s in 0..seg {
            let (a, b, c, d) = (
                k * seg + s,
                k * seg + (s + 1) % seg,
                (k + 1) * seg + s,
                (k + 1) * seg + (s + 1) % seg,
            );
            push_tri(a, b, d);
            push_tri(a, d, c);
        }
    }
    Part {
        positions,
        indices,
        bones: bones.iter().map(|s| s.to_string()).collect(),
    }
}

fn ellipsoid(center: Vec3, radii: Vec3, bones: &[&str]) -> Part {
    let (seg, ring_count) = (36, 22);
    let rings: Vec<Ring> = (0..=ring_count)
        .map(|k| {
            let phi = PI * k as f32 / ring_count as f32;
            Ring {
                center: center + Vec3::new(0.0, phi.cos() * radii.y, 0.0),
                radius: [phi.sin() * radii.x, phi.sin() * radii.z],
            }
        })
        .collect();
    ring_mesh(
        &rings,
        Vec3::X,
        Vec3::Z,
        seg,
        center - Vec3::Y * 1e-4,
        center + Vec3::Y * 1e-4,
        bones,
    )
}

fn capsule(a: Vec3, b: Vec3, r: f32, bones: &[&str]) -> Part {
    let (seg, half) = (24, 8);
    let d = (b - a).normalize();
    let helper = if d.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let u = d.cross(helper).normalize();
    let v = d.cross(u);
    let mut rings = Vec::new();
    for k in 0..=half {
        let phi = PI / 2.0 * (k as f32 / half as f32);
        rings.push(Ring {
            center: b + d * (phi.cos() * r),
            radius: [phi.sin() * r; 2],
        });
    }
    for k in 0..=half {
        let phi = PI / 2.0 + PI / 2.0 * (k as f32 / half as f32);
        rings.push(Ring {
            center: a + d * (phi.cos() * r),
            radius: [phi.sin() * r; 2],
        });
    }
    ring_mesh(&rings, u, v, seg, a, b, bones)
}

const A_POSE: f32 = 45.0 * PI / 180.0;

/// Gelenkpunkte der Puppe.
pub struct Joints {
    pub dir_l: Vec3,
    list: Vec<(&'static str, Vec3)>,
}

impl Joints {
    pub fn get(&self, name: &str) -> Vec3 {
        self.list
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, p)| *p)
            .unwrap_or_else(|| panic!("Gelenk {name}"))
    }
}

pub fn mannequin_joints() -> Joints {
    let shoulder_l = Vec3::new(0.19, 1.395, 0.0);
    let dir_l = Vec3::new(A_POSE.sin(), -A_POSE.cos(), 0.0);
    let elbow_l = shoulder_l + dir_l * 0.28;
    let wrist_l = elbow_l + dir_l * 0.25;
    let m = |p: Vec3| Vec3::new(-p.x, p.y, p.z);
    Joints {
        dir_l,
        list: vec![
            ("root", Vec3::new(0.0, 0.95, 0.0)),
            ("spine", Vec3::new(0.0, 1.12, 0.0)),
            ("chest", Vec3::new(0.0, 1.3, 0.0)),
            ("neck", Vec3::new(0.0, 1.47, 0.0)),
            ("head", Vec3::new(0.0, 1.56, 0.0)),
            ("upperarm.L", shoulder_l),
            ("lowerarm.L", elbow_l),
            ("hand.L", wrist_l),
            ("upperarm.R", m(shoulder_l)),
            ("lowerarm.R", m(elbow_l)),
            ("hand.R", m(wrist_l)),
            ("thigh.L", Vec3::new(0.09, 0.88, 0.0)),
            ("shin.L", Vec3::new(0.1, 0.48, 0.0)),
            ("foot.L", Vec3::new(0.1, 0.08, 0.0)),
            ("thigh.R", Vec3::new(-0.09, 0.88, 0.0)),
            ("shin.R", Vec3::new(-0.1, 0.48, 0.0)),
            ("foot.R", Vec3::new(-0.1, 0.08, 0.0)),
        ],
    }
}

/// Knochen: Name, Elternknochen, Gelenkpunkt (falls abweichend)
type BoneDef = (&'static str, Option<&'static str>, Option<[f32; 3]>);

const BONE_PARENTS: [BoneDef; 17] = [
    ("root", None, None),
    ("spine", Some("root"), None),
    ("chest", Some("spine"), None),
    ("neck", Some("chest"), None),
    ("head", Some("neck"), Some([0.0, 0.2, 0.0])),
    ("upperarm.L", Some("chest"), None),
    ("lowerarm.L", Some("upperarm.L"), None),
    ("hand.L", Some("lowerarm.L"), None),
    ("upperarm.R", Some("chest"), None),
    ("lowerarm.R", Some("upperarm.R"), None),
    ("hand.R", Some("lowerarm.R"), None),
    ("thigh.L", Some("root"), None),
    ("shin.L", Some("thigh.L"), None),
    ("foot.L", Some("shin.L"), Some([0.0, -0.04, 0.12])),
    ("thigh.R", Some("root"), None),
    ("shin.R", Some("thigh.R"), None),
    ("foot.R", Some("shin.R"), Some([0.0, -0.04, 0.12])),
];

fn build_bones(j: &Joints) -> (Vec<Bone>, Vec<Vec3>, Vec<Vec3>) {
    let names: Vec<&str> = BONE_PARENTS.iter().map(|b| b.0).collect();
    let (mut bones, mut heads, mut tails) = (vec![], vec![], vec![]);
    for (name, parent, tail_offset) in BONE_PARENTS {
        let head = j.get(name);
        let p_idx = parent.map(|p| names.iter().position(|n| *n == p).unwrap());
        let local = match parent {
            Some(p) => head - j.get(p),
            None => head,
        };
        let mut inv = [0.0f32; 16];
        inv[0] = 1.0;
        inv[5] = 1.0;
        inv[10] = 1.0;
        inv[15] = 1.0;
        inv[12] = -head.x;
        inv[13] = -head.y;
        inv[14] = -head.z;
        bones.push(Bone {
            name: name.into(),
            parent: p_idx,
            translation: local.into(),
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            inverse_bind: inv,
        });
        heads.push(head);
        let child = BONE_PARENTS.iter().find(|b| {
            b.1 == Some(name) && !b.0.starts_with("thigh") && !b.0.starts_with("upperarm")
        });
        let tail = if let Some(o) = tail_offset {
            head + Vec3::from(o)
        } else if let Some(c) = child {
            j.get(c.0)
        } else if name.starts_with("hand") {
            head + Vec3::new(head.x.signum() * j.dir_l.x, j.dir_l.y, 0.0) * 0.12
        } else {
            head + Vec3::new(0.0, 0.1, 0.0)
        };
        tails.push(tail);
    }
    (bones, heads, tails)
}

fn seg_dist(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

pub fn build_mannequin() -> AvatarData {
    let j = mannequin_joints();
    let mut parts: Vec<Part> = Vec::new();
    let m = |p: Vec3, s: f32| Vec3::new(p.x * s, p.y, p.z);
    parts.push(ellipsoid(
        Vec3::new(0.0, 1.645, 0.005),
        Vec3::new(0.078, 0.108, 0.095),
        &["head"],
    ));
    parts.push(capsule(
        Vec3::new(0.0, 1.43, 0.0),
        Vec3::new(0.0, 1.57, 0.0),
        0.052,
        &["neck", "head", "chest"],
    ));
    parts.push(ellipsoid(
        Vec3::new(0.0, 1.29, 0.0),
        Vec3::new(0.165, 0.19, 0.105),
        &["chest", "spine"],
    ));
    parts.push(ellipsoid(
        Vec3::new(0.0, 1.09, 0.0),
        Vec3::new(0.14, 0.16, 0.095),
        &["spine", "root", "chest"],
    ));
    parts.push(ellipsoid(
        Vec3::new(0.0, 0.93, 0.0),
        Vec3::new(0.175, 0.14, 0.112),
        &["root", "spine", "thigh.L", "thigh.R"],
    ));
    for (s, side) in [(1.0f32, "L"), (-1.0, "R")] {
        let b = |n: &str| format!("{n}.{side}");
        let (ua, la, hd, th, sh, ft) = (
            b("upperarm"),
            b("lowerarm"),
            b("hand"),
            b("thigh"),
            b("shin"),
            b("foot"),
        );
        parts.push(ellipsoid(
            m(Vec3::new(0.158, 1.39, 0.0), s),
            Vec3::new(0.058, 0.055, 0.058),
            &["chest", &ua],
        ));
        parts.push(capsule(j.get(&ua), j.get(&la), 0.045, &[&ua, &la, "chest"]));
        parts.push(capsule(j.get(&la), j.get(&hd), 0.036, &[&la, &ua, &hd]));
        parts.push(ellipsoid(
            j.get(&hd) + Vec3::new(s * 0.045, -0.045, 0.0),
            Vec3::new(0.035, 0.06, 0.022),
            &[&hd, &la],
        ));
        parts.push(capsule(j.get(&th), j.get(&sh), 0.075, &[&th, &sh, "root"]));
        parts.push(capsule(j.get(&sh), j.get(&ft), 0.05, &[&sh, &th, &ft]));
        parts.push(ellipsoid(
            m(Vec3::new(0.1, 0.04, 0.05), s),
            Vec3::new(0.045, 0.035, 0.11),
            &[&ft, &sh],
        ));
    }

    let (bones, heads, tails) = build_bones(&j);
    let names: Vec<&str> = bones.iter().map(|b| b.name.as_str()).collect();
    let (mut positions, mut indices, mut joints, mut weights) = (vec![], vec![], vec![], vec![]);
    for part in parts {
        let base = positions.len() as u32;
        indices.extend(part.indices.iter().map(|i| i + base));
        let ids: Vec<usize> = part
            .bones
            .iter()
            .map(|b| names.iter().position(|n| n == b).unwrap())
            .collect();
        for p in part.positions {
            let mut scored: Vec<(usize, f32)> = ids
                .iter()
                .map(|&id| (id, 1.0 / (seg_dist(p, heads[id], tails[id]) + 0.01).powi(4)))
                .collect();
            scored.sort_by(|a, b| b.1.total_cmp(&a.1));
            scored.truncate(2);
            let sum: f32 = scored.iter().map(|x| x.1).sum();
            let mut jj = [0u16; 4];
            let mut ww = [0f32; 4];
            for (k, (id, w)) in scored.iter().enumerate() {
                jj[k] = *id as u16;
                ww[k] = w / sum;
            }
            joints.push(jj);
            weights.push(ww);
            positions.push(p);
        }
    }
    AvatarData {
        name: "Schaufensterpuppe".into(),
        positions,
        indices,
        skin: Some(Skin {
            bones,
            joints,
            weights,
        }),
        landmarks: Landmarks {
            shoulder_y: 1.475,
            torso_center: [0.0, 0.0],
            torso_radius: 0.2,
            arm_left: Arm {
                shoulder: j.get("upperarm.L"),
                elbow: j.get("lowerarm.L"),
            },
            arm_right: Arm {
                shoulder: j.get("upperarm.R"),
                elbow: j.get("lowerarm.R"),
            },
            arm_radius: 0.085,
        },
        colors: None,
        parts: Vec::new(),
        overlay: None,
    }
}
