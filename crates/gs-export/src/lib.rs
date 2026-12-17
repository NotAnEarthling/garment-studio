//! Export des Kleidungsstücks als GLB (glTF 2.0, binär).

pub mod avatar_file;
pub mod cache;
pub mod collada;
pub mod dxf_read;
pub mod fbx;
mod glb;
pub mod obj;
pub mod pattern;
pub mod pattern_import;
pub mod ref_project;
pub mod rul;
pub mod usd;

pub use glb::{GlbMesh, GlbTrims, write_glb};

use glam::Vec3;
use gs_avatar::AvatarData;
use gs_mesh::GarmentMesh;
use gs_model::Project;
use gs_sim::weld_groups;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct ExportOptions {
    /// Skin-Gewichte vom Avatar übertragen (nur wenn der Avatar ein Skelett hat)
    pub skin: bool,
    pub color: [f32; 4],
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            skin: true,
            color: [0.24, 0.43, 0.71, 1.0],
        }
    }
}

/// UV je Netzpunkt: Teile mit eigener UV-Lage (UV-Editor) nach ihr, die übrigen
/// automatisch angeordnet. v zählt wie bei glTF von oben.
pub fn piece_uvs(project: &Project, mesh: &GarmentMesh) -> Vec<[f32; 2]> {
    let mut uv = layout_uvs(mesh, 20.0);
    if project.pieces.iter().all(|p| p.uv.is_none()) {
        return uv;
    }
    // gemischt: Teile ohne eigene Lage bekommen die automatische Anordnung
    let auto = gs_model::uv::auto_islands(project, 20.0);
    for info in &mesh.pieces {
        let Some(pc) = project.pieces.get(info.piece_index) else {
            continue;
        };
        let Some(island) = pc
            .uv
            .as_ref()
            .or_else(|| auto.iter().find(|(id, _)| id == &pc.id).map(|(_, i)| i))
        else {
            continue;
        };
        let center = gs_model::uv::uv_center(pc);
        for v in info.vertex_start..info.vertex_start + info.vertex_count {
            let q = island.map(mesh.rest2d[v], center);
            uv[v] = [q[0] as f32, (1.0 - q[1]) as f32];
        }
    }
    uv
}

/// Packt die Schnittteile nebeneinander in [0,1]², gleiche Texeldichte für alle
/// Teile, damit Design-Masken und Texturen maßstabsgetreu bleiben.
pub fn layout_uvs(mesh: &GarmentMesh, padding_mm: f64) -> Vec<[f32; 2]> {
    struct Box_ {
        start: usize,
        count: usize,
        min_x: f64,
        min_y: f64,
        w: f64,
        h: f64,
        x: f64,
        y: f64,
    }
    let mut boxes: Vec<Box_> = mesh
        .pieces
        .iter()
        .map(|info| {
            let pts = &mesh.rest2d[info.vertex_start..info.vertex_start + info.vertex_count];
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            );
            for p in pts {
                min_x = min_x.min(p[0]);
                max_x = max_x.max(p[0]);
                min_y = min_y.min(p[1]);
                max_y = max_y.max(p[1]);
            }
            Box_ {
                start: info.vertex_start,
                count: info.vertex_count,
                min_x,
                min_y,
                w: max_x - min_x,
                h: max_y - min_y,
                x: 0.0,
                y: 0.0,
            }
        })
        .collect();
    // Regale: höchste Teile zuerst, Reihenbreite so gewählt, dass das Ergebnis etwa quadratisch wird.
    let area: f64 = boxes
        .iter()
        .map(|b| (b.w + padding_mm) * (b.h + padding_mm))
        .sum();
    let row_width = boxes
        .iter()
        .map(|b| b.w + 2.0 * padding_mm)
        .fold(area.sqrt() * 1.15, f64::max);
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by(|&a, &b| boxes[b].h.total_cmp(&boxes[a].h));
    let (mut x, mut y, mut row_h, mut used_w) = (padding_mm, padding_mm, 0.0f64, 0.0f64);
    for i in order {
        let b = &mut boxes[i];
        if x + b.w + padding_mm > row_width && x > padding_mm {
            x = padding_mm;
            y += row_h + padding_mm;
            row_h = 0.0;
        }
        b.x = x;
        b.y = y;
        x += b.w + padding_mm;
        row_h = row_h.max(b.h);
        used_w = used_w.max(x);
    }
    let used_h = y + row_h + padding_mm;
    let scale = 1.0 / used_w.max(used_h);
    let mut uv = vec![[0f32; 2]; mesh.vertex_count()];
    for b in &boxes {
        for v in b.start..b.start + b.count {
            let p = mesh.rest2d[v];
            uv[v] = [
                ((b.x + p[0] - b.min_x) * scale) as f32,
                (1.0 - (b.y + p[1] - b.min_y) * scale) as f32,
            ];
        }
    }
    uv
}

/// Positionen verschweißen und glatte Normalen über die Nähte hinweg berechnen.
pub fn finalize_geometry(mesh: &GarmentMesh, pos: &[[f32; 4]]) -> (Vec<Vec3>, Vec<Vec3>) {
    let n = mesh.vertex_count();
    let mut positions: Vec<Vec3> = pos.iter().take(n).map(|p| Vec3::from_slice(p)).collect();
    let (members, offsets) = weld_groups(&mesh.weld_pairs(), n);
    let group_avg = |arr: &mut Vec<Vec3>| {
        for g in offsets.windows(2) {
            let ms = &members[g[0] as usize..g[1] as usize];
            let s: Vec3 = ms.iter().map(|&m| arr[m as usize]).sum();
            let avg = s / ms.len() as f32;
            for &m in ms {
                arr[m as usize] = avg;
            }
        }
    };
    group_avg(&mut positions);
    let mut normals = vec![Vec3::ZERO; n];
    for t in &mesh.triangles {
        let (a, b, c) = (
            positions[t[0] as usize],
            positions[t[1] as usize],
            positions[t[2] as usize],
        );
        let f = (b - a).cross(c - a);
        for &i in t {
            normals[i as usize] += f;
        }
    }
    group_avg(&mut normals);
    for nn in &mut normals {
        *nn = nn.normalize_or(Vec3::Y);
    }
    (positions, normals)
}

/// Überträgt Skin-Gewichte: je Kleidungspunkt die 4 nächsten Avatarpunkte,
/// nach Abstand gewichtet gemischt, dann auf die 4 stärksten Knochen gekürzt.
pub fn transfer_skin(positions: &[Vec3], avatar: &AvatarData) -> (Vec<[u16; 4]>, Vec<[f32; 4]>) {
    let skin = avatar.skin.as_ref().expect("Avatar ohne Skelett");
    let ap = &avatar.positions;
    let cell = 0.03f32;
    let key = |p: Vec3| {
        (
            (p.x / cell).floor() as i32,
            (p.y / cell).floor() as i32,
            (p.z / cell).floor() as i32,
        )
    };
    let mut grid: HashMap<(i32, i32, i32), Vec<u32>> = HashMap::new();
    for (i, p) in ap.iter().enumerate() {
        grid.entry(key(*p)).or_default().push(i as u32);
    }
    let mut joints = Vec::with_capacity(positions.len());
    let mut weights = Vec::with_capacity(positions.len());
    for p in positions {
        let (cx, cy, cz) = key(*p);
        let mut best: Vec<(u32, f32)> = Vec::new();
        for r in 1..=8 {
            best.clear();
            for dx in -r..=r {
                for dy in -r..=r {
                    for dz in -r..=r {
                        if let Some(list) = grid.get(&(cx + dx, cy + dy, cz + dz)) {
                            best.extend(list.iter().map(|&j| (j, ap[j as usize].distance(*p))));
                        }
                    }
                }
            }
            if best.len() >= 4 {
                break;
            }
        }
        best.sort_by(|a, b| a.1.total_cmp(&b.1));
        best.truncate(4);
        let mut acc: Vec<(u16, f32)> = Vec::new();
        for (j, d) in &best {
            let w = 1.0 / (d + 1e-3).powi(2);
            for k in 0..4 {
                let bw = skin.weights[*j as usize][k];
                if bw > 0.0 {
                    let joint = skin.joints[*j as usize][k];
                    match acc.iter_mut().find(|e| e.0 == joint) {
                        Some(e) => e.1 += w * bw,
                        None => acc.push((joint, w * bw)),
                    }
                }
            }
        }
        acc.sort_by(|a, b| b.1.total_cmp(&a.1));
        acc.truncate(4);
        let sum: f32 = acc.iter().map(|e| e.1).sum();
        let (mut jj, mut ww) = ([0u16; 4], [0f32; 4]);
        for (k, (j, w)) in acc.iter().enumerate() {
            jj[k] = *j;
            ww[k] = w / if sum > 0.0 { sum } else { 1.0 };
        }
        if acc.is_empty() {
            ww[0] = 1.0;
        }
        joints.push(jj);
        weights.push(ww);
    }
    (joints, weights)
}

/// Kleidungsstück als GLB-Datei.
pub fn export_garment_glb(
    project: &Project,
    mesh: &GarmentMesh,
    pos: &[[f32; 4]],
    avatar: Option<&AvatarData>,
    opts: &ExportOptions,
) -> Vec<u8> {
    let (positions, normals) = finalize_geometry(mesh, pos);
    let uvs = piece_uvs(project, mesh);
    let skinned = avatar.filter(|a| opts.skin && a.skin.is_some());
    let (joints, weights) = match skinned {
        Some(a) => {
            let (j, w) = transfer_skin(&positions, a);
            (Some(j), Some(w))
        }
        None => (None, None),
    };
    let trims = {
        let tm = gs_mesh::build_trim_mesh(project, mesh);
        (!tm.is_empty()).then(|| {
            let (p, n) = tm.evaluate(pos);
            let positions: Vec<Vec3> = p.iter().map(|v| Vec3::from_array(*v)).collect();
            let (joints, weights) = match skinned {
                Some(a) => {
                    let (j, w) = transfer_skin(&positions, a);
                    (Some(j), Some(w))
                }
                None => (None, None),
            };
            let lin = |c: u8| (c as f32 / 255.0).powf(2.2);
            glb::GlbTrims {
                normals: n.iter().map(|v| Vec3::from_array(*v)).collect(),
                positions,
                colors: tm
                    .vertices
                    .iter()
                    .map(|v| [lin(v.color[0]), lin(v.color[1]), lin(v.color[2]), 1.0])
                    .collect(),
                indices: tm.indices,
                joints,
                weights,
            }
        })
    };
    write_glb(&GlbMesh {
        trims,
        name: project.name.clone(),
        positions,
        normals,
        uvs,
        indices: mesh.triangles.clone(),
        joints,
        weights,
        color: opts.color,
        bones: skinned.map(|a| a.skin.as_ref().unwrap().bones.clone()),
    })
}
