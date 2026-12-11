//! Import eines geriggten Avatars (z. B. MPFB/MakeHuman-Export) aus einer GLB-Datei.

use crate::{Arm, AvatarData, Bone, Landmarks, Skin};
use glam::{Mat4, Vec3, Vec4};

/// Lädt einen Avatar. Verwendet den Knoten mit dem größten Netz in Ruhelage
/// (Bind-Pose). Bezugspunkte kommen aus den Knochennamen, sonst aus der Hüllbox.
pub fn load_avatar_glb(bytes: &[u8], name: &str) -> Result<AvatarData, String> {
    load_avatar_gltf(bytes, None, name)
}

/// Wie [`load_avatar_glb`], liest aber auch glTF als Text (`.gltf`) mit
/// Puffern in eigenen Dateien neben `base` sowie VRM (glTF mit Erweiterungen).
/// Bilder werden nicht geladen. Erweiterungen, die der Leser nicht kennt,
/// werden übergangen, solange die Geometrie lesbar bleibt.
pub fn load_avatar_gltf(
    bytes: &[u8],
    base: Option<&std::path::Path>,
    name: &str,
) -> Result<AvatarData, String> {
    let gltf = gltf::Gltf::from_slice(bytes)
        .or_else(|e| gltf::Gltf::from_slice_without_validation(bytes).map_err(|_| e))
        .map_err(|e| format!("glTF lässt sich nicht lesen: {e}"))?;
    let gltf::Gltf {
        document: doc,
        blob,
    } = gltf;
    let buffers = gltf::import_buffers(&doc, base, blob)
        .map_err(|e| format!("glTF-Puffer fehlen oder sind kaputt: {e}"))?;
    let nodes: Vec<gltf::Node> = doc.nodes().collect();
    let mut parent = vec![None; nodes.len()];
    for n in &nodes {
        for c in n.children() {
            parent[c.index()] = Some(n.index());
        }
    }
    let local: Vec<Mat4> = nodes
        .iter()
        .map(|n| Mat4::from_cols_array_2d(&n.transform().matrix()))
        .collect();
    let world: Vec<Mat4> = (0..nodes.len())
        .map(|mut i| {
            let mut m = local[i];
            while let Some(p) = parent[i] {
                m = local[p] * m;
                i = p;
            }
            m
        })
        .collect();

    let vertex_count = |n: &gltf::Node| -> usize {
        n.mesh()
            .map(|m| {
                m.primitives()
                    .filter_map(|p| p.get(&gltf::Semantic::Positions))
                    .map(|a| a.count())
                    .sum()
            })
            .unwrap_or(0)
    };
    let node = nodes
        .iter()
        .filter(|n| vertex_count(n) > 0)
        .max_by_key(|n| vertex_count(n))
        .ok_or("Die Datei enthält kein Netz")?;
    let mesh = node.mesh().unwrap();
    let skin = node.skin();

    let mut positions = Vec::new();
    let mut indices = Vec::new();
    let mut joints: Vec<[u16; 4]> = Vec::new();
    let mut weights: Vec<[f32; 4]> = Vec::new();
    for prim in mesh.primitives() {
        if prim.mode() != gltf::mesh::Mode::Triangles {
            continue;
        }
        let r = prim.reader(|b| Some(&buffers[b.index()].0[..]));
        let Some(pos) = r.read_positions() else {
            continue;
        };
        let base = positions.len() as u32;
        positions.extend(pos.map(Vec3::from));
        let count = positions.len() as u32 - base;
        match r.read_indices() {
            Some(ix) => indices.extend(ix.into_u32().map(|i| i + base)),
            None => indices.extend(base..base + count),
        }
        if skin.is_some() {
            match (r.read_joints(0), r.read_weights(0)) {
                (Some(j), Some(w)) => {
                    joints.extend(j.into_u16());
                    weights.extend(w.into_f32());
                }
                _ => {
                    joints.extend(std::iter::repeat_n([0u16; 4], count as usize));
                    weights.extend(std::iter::repeat_n([1.0, 0.0, 0.0, 0.0], count as usize));
                }
            }
        }
    }

    let mut bone_world: Vec<(String, Vec3)> = Vec::new();
    let skin_data = if let Some(sk) = skin {
        let joint_nodes: Vec<usize> = sk.joints().map(|j| j.index()).collect();
        let ibms: Vec<Mat4> = sk
            .reader(|b| Some(&buffers[b.index()].0[..]))
            .read_inverse_bind_matrices()
            .map(|it| it.map(|m| Mat4::from_cols_array_2d(&m)).collect())
            .unwrap_or_else(|| vec![Mat4::IDENTITY; joint_nodes.len()]);
        // Ruhelage: Punkte mit den Knochen in Bindestellung verformen.
        let skin_mats: Vec<Mat4> = joint_nodes
            .iter()
            .zip(&ibms)
            .map(|(&j, ibm)| world[j] * *ibm)
            .collect();
        for (i, p) in positions.iter_mut().enumerate() {
            let (jj, ww) = (joints[i], weights[i]);
            let mut acc = Vec4::ZERO;
            let mut wsum = 0.0;
            for k in 0..4 {
                if ww[k] > 0.0 {
                    acc += skin_mats[jj[k] as usize] * p.extend(1.0) * ww[k];
                    wsum += ww[k];
                }
            }
            if wsum > 0.0 {
                *p = (acc / wsum).truncate();
            }
        }
        let bones = joint_nodes
            .iter()
            .enumerate()
            .map(|(i, &j)| {
                let n = &nodes[j];
                let (t, r, s) = n.transform().decomposed();
                // Nächster Vorfahre, der selbst ein Knochen ist
                let mut p = parent[j];
                while let Some(q) = p {
                    if joint_nodes.contains(&q) {
                        break;
                    }
                    p = parent[q];
                }
                let name = n
                    .name()
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("Knochen{i}"));
                bone_world.push((name.clone(), world[j].w_axis.truncate()));
                Bone {
                    name,
                    parent: p.and_then(|q| joint_nodes.iter().position(|&x| x == q)),
                    translation: t,
                    rotation: r,
                    scale: s,
                    inverse_bind: ibms[i].to_cols_array(),
                }
            })
            .collect();
        Some(Skin {
            bones,
            joints,
            weights,
        })
    } else {
        let m = world[node.index()];
        for p in positions.iter_mut() {
            *p = m.transform_point3(*p);
        }
        None
    };
    let landmarks = estimate_landmarks(&positions, &bone_world);
    Ok(AvatarData {
        name: name.to_string(),
        positions,
        indices,
        skin: skin_data,
        landmarks,
        colors: None,
        parts: Vec::new(),
        overlay: None,
    })
}

fn side_of(n: &str) -> Option<char> {
    if n.ends_with(".l") || n.ends_with("_l") {
        Some('l')
    } else if n.ends_with(".r") || n.ends_with("_r") {
        Some('r')
    } else {
        None
    }
}

/// Sucht einen Armknochen nach üblichen Namen von MPFB/MakeHuman (upperarm01.L),
/// Blender-Rigify (upper_arm.L) und Mixamo (mixamorig:LeftArm).
fn find_arm_bone(bones: &[(String, Vec3)], upper: bool, side: char) -> Option<Vec3> {
    let lower: Vec<(String, Vec3)> = bones.iter().map(|(n, p)| (n.to_lowercase(), *p)).collect();
    let word = if side == 'l' { "left" } else { "right" };
    let exact: Vec<String> = if upper {
        ["upperarm", "upperarm0", "upperarm1", "upperarm01"]
            .iter()
            .flat_map(|b| [format!("{b}.{side}"), format!("{b}_{side}")])
            .collect()
    } else {
        ["lowerarm", "lowerarm0", "lowerarm1", "lowerarm01"]
            .iter()
            .flat_map(|b| [format!("{b}.{side}"), format!("{b}_{side}")])
            .collect()
    };
    type NameTest = Box<dyn Fn(&str) -> bool>;
    let tests: Vec<NameTest> = vec![
        Box::new(move |n: &str| exact.iter().any(|e| e == n)),
        Box::new(move |n: &str| {
            let flat = n.replace('_', "");
            side_of(n) == Some(side)
                && if upper {
                    flat.contains("upperarm")
                } else {
                    flat.contains("forearm") || flat.contains("lowerarm")
                }
        }),
        Box::new(move |n: &str| {
            let flat = n.replace('_', "");
            let tail = flat.rsplit(':').next().unwrap_or(&flat).to_string();
            if upper {
                tail == format!("{word}arm")
            } else {
                tail == format!("{word}forearm")
            }
        }),
    ];
    tests
        .iter()
        .find_map(|t| lower.iter().find(|(n, _)| t(n)).map(|(_, p)| *p))
}

/// Bezugspunkte aus Knochen oder, falls keine passenden da sind, aus der Hüllbox (A-Pose angenommen).
pub fn estimate_landmarks(positions: &[Vec3], bones: &[(String, Vec3)]) -> Landmarks {
    let (mut min, mut max) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    for p in positions {
        min = min.min(*p);
        max = max.max(*p);
    }
    let h = max.y - min.y;
    let (cx, cz) = ((min.x + max.x) / 2.0, (min.z + max.z) / 2.0);
    let shoulder_y = min.y + 0.845 * h;
    let sx = 0.11 * h;
    let fallback = |s: f32| Arm {
        shoulder: Vec3::new(cx + s * sx, min.y + 0.8 * h, cz),
        elbow: Vec3::new(cx + s * (sx + 0.11 * h), min.y + 0.69 * h, cz),
    };
    let arm = |side: char, s: f32| match (
        find_arm_bone(bones, true, side),
        find_arm_bone(bones, false, side),
    ) {
        (Some(shoulder), Some(elbow)) => Arm { shoulder, elbow },
        _ => fallback(s),
    };
    // Blickrichtung +z angenommen; die linke Körperseite liegt bei +x.
    let (mut arm_left, mut arm_right) = (arm('l', 1.0), arm('r', -1.0));
    if arm_left.shoulder.x < arm_right.shoulder.x {
        std::mem::swap(&mut arm_left, &mut arm_right);
    }
    Landmarks {
        shoulder_y: shoulder_y.max(arm_left.shoulder.y + 0.05 * h),
        torso_center: [cx, cz],
        torso_radius: 0.115 * h,
        arm_left,
        arm_right,
        arm_radius: 0.05 * h,
    }
}
