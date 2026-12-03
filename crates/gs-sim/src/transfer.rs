//! Schnittänderung bei schon drapiertem Stoff: Das neue Netz übernimmt die Lage
//! des alten, statt die Teile wieder um die Figur zu legen. Jeder neue Netzpunkt
//! sucht seine 2D-Lage im alten Netz desselben Teils und nimmt die 3D-Lage des
//! Dreiecks dort (baryzentrisch, außerhalb linear fortgesetzt). Teile, die neu
//! sind oder anders platziert wurden, werden wie gewohnt umgelegt.

use crate::{Prepared, build_sim_setup, pinned_vertices, place_garment};
use glam::Vec3;
use gs_avatar::{AvatarData, body_frames};
use gs_mesh::{GarmentMesh, build_garment_mesh};
use gs_model::Project;
use std::collections::HashMap;

/// Raster über die Dreiecke eines Teils im 2D-Schnitt.
struct TriGrid {
    min: [f64; 2],
    cell: f64,
    nx: usize,
    ny: usize,
    cells: Vec<Vec<u32>>,
}

impl TriGrid {
    fn new(mesh: &GarmentMesh, tris: &[u32], cell: f64) -> Self {
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        for &t in tris {
            for &v in &mesh.triangles[t as usize] {
                let p = mesh.rest2d[v as usize];
                for k in 0..2 {
                    min[k] = min[k].min(p[k]);
                    max[k] = max[k].max(p[k]);
                }
            }
        }
        let nx = (((max[0] - min[0]) / cell).ceil() as usize).max(1);
        let ny = (((max[1] - min[1]) / cell).ceil() as usize).max(1);
        let mut cells = vec![Vec::new(); nx * ny];
        let mut g = Self {
            min,
            cell,
            nx,
            ny,
            cells: vec![],
        };
        for &t in tris {
            let tri = mesh.triangles[t as usize];
            let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for &v in &tri {
                let p = mesh.rest2d[v as usize];
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            let (x0, y0) = g.index(lo);
            let (x1, y1) = g.index(hi);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    cells[y * nx + x].push(t);
                }
            }
        }
        g.cells = cells;
        g
    }

    fn index(&self, p: [f64; 2]) -> (usize, usize) {
        let x = ((p[0] - self.min[0]) / self.cell).floor();
        let y = ((p[1] - self.min[1]) / self.cell).floor();
        (
            (x.max(0.0) as usize).min(self.nx - 1),
            (y.max(0.0) as usize).min(self.ny - 1),
        )
    }
}

fn barycentric(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> [f64; 3] {
    let (v0, v1, v2) = (
        [b[0] - a[0], b[1] - a[1]],
        [c[0] - a[0], c[1] - a[1]],
        [p[0] - a[0], p[1] - a[1]],
    );
    let den = v0[0] * v1[1] - v1[0] * v0[1];
    if den.abs() < 1e-12 {
        return [1.0, 0.0, 0.0];
    }
    let v = (v2[0] * v1[1] - v1[0] * v2[1]) / den;
    let w = (v0[0] * v2[1] - v2[0] * v0[1]) / den;
    [1.0 - v - w, v, w]
}

fn closest_on_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    [a[0] + t * dx, a[1] + t * dy]
}

fn closest_on_triangle(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> [f64; 2] {
    let w = barycentric(p, a, b, c);
    if w.iter().all(|&x| x >= 0.0) {
        return p;
    }
    let d = |q: [f64; 2]| (q[0] - p[0]).hypot(q[1] - p[1]);
    [
        closest_on_segment(p, a, b),
        closest_on_segment(p, b, c),
        closest_on_segment(p, c, a),
    ]
    .into_iter()
    .min_by(|x, y| d(*x).total_cmp(&d(*y)))
    .unwrap()
}

fn dist_to_triangle(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    let q = closest_on_triangle(p, a, b, c);
    (q[0] - p[0]).hypot(q[1] - p[1])
}

/// Lage der Punkte des neuen Netzes aus der Lage des alten. `None` für Punkte von
/// Teilen, die im alten Netz fehlen (oder in `skip` stehen).
pub fn transfer_positions(
    old: &GarmentMesh,
    old_x: &[Vec3],
    new: &GarmentMesh,
    skip: &[String],
) -> Vec<Option<Vec3>> {
    let mut out = vec![None; new.vertex_count()];
    let old_by_id: HashMap<&str, _> = old
        .pieces
        .iter()
        .map(|p| (p.piece_id.as_str(), p))
        .collect();
    for info in &new.pieces {
        if skip.contains(&info.piece_id) {
            continue;
        }
        let Some(oi) = old_by_id.get(info.piece_id.as_str()) else {
            continue;
        };
        let tris: Vec<u32> = (oi.tri_start..oi.tri_start + oi.tri_count)
            .map(|t| t as u32)
            .collect();
        if tris.is_empty() {
            continue;
        }
        // Zellgröße etwa zwei Kantenlängen
        let mut edge = 0.0;
        for &t in tris.iter().take(64) {
            let [a, b, _] = old.triangles[t as usize];
            let (p, q) = (old.rest2d[a as usize], old.rest2d[b as usize]);
            edge += (p[0] - q[0]).hypot(p[1] - q[1]);
        }
        let cell = (2.0 * edge / tris.len().min(64) as f64).max(1.0);
        let grid = TriGrid::new(old, &tris, cell);
        for v in info.vertex_start..info.vertex_start + info.vertex_count {
            let p = new.rest2d[v];
            let (cx, cy) = grid.index(p);
            // im eigenen Feld suchen, dann ringweise weiter: Dreieck mit dem
            // kleinsten 2D-Abstand (0 = Punkt liegt darin)
            let mut best: Option<(f64, u32)> = None;
            for ring in 0..(grid.nx.max(grid.ny)) {
                let (x0, x1) = (cx.saturating_sub(ring), (cx + ring).min(grid.nx - 1));
                let (y0, y1) = (cy.saturating_sub(ring), (cy + ring).min(grid.ny - 1));
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        if ring > 0 && x != x0 && x != x1 && y != y0 && y != y1 {
                            continue;
                        }
                        for &t in &grid.cells[y * grid.nx + x] {
                            let [a, b, c] = old.triangles[t as usize];
                            let d = dist_to_triangle(
                                p,
                                old.rest2d[a as usize],
                                old.rest2d[b as usize],
                                old.rest2d[c as usize],
                            );
                            if best.is_none_or(|bst| d < bst.0) {
                                best = Some((d, t));
                            }
                        }
                    }
                }
                if let Some((d, _)) = best
                    && (d < 1e-9 || (ring as f64 - 1.0) * grid.cell > d)
                {
                    break;
                }
            }
            if let Some((d, t)) = best {
                let [a, b, c] = old.triangles[t as usize];
                let (pa, pb, pc) = (
                    old.rest2d[a as usize],
                    old.rest2d[b as usize],
                    old.rest2d[c as usize],
                );
                let (xa, xb, xc) = (old_x[a as usize], old_x[b as usize], old_x[c as usize]);
                let at = |w: [f64; 3]| xa * w[0] as f32 + xb * w[1] as f32 + xc * w[2] as f32;
                let w = barycentric(p, pa, pb, pc);
                if d < 1e-9 {
                    out[v] = Some(at(w));
                } else {
                    // nächster Punkt q im alten Netz, von dort in Richtung der
                    // Fortsetzung mit der Länge aus dem Schnitt weiter
                    let q = closest_on_triangle(p, pa, pb, pc);
                    let xq = at(barycentric(q, pa, pb, pc));
                    let dir = at(w) - xq;
                    let len = (d / 1000.0) as f32;
                    out[v] = Some(if dir.length() > 1e-9 {
                        xq + dir.normalize() * len
                    } else {
                        xq
                    });
                }
            }
        }
    }
    out
}

/// Teile, deren Lage am Körper sich geändert hat (Platzierung, Zustand), werden
/// neu umgelegt statt übernommen.
pub fn moved_pieces(old: &Project, new: &Project) -> Vec<String> {
    new.pieces
        .iter()
        .filter(|pc| {
            old.piece(&pc.id).is_none_or(|o| {
                o.placement != pc.placement
                    || (o.state == gs_model::PieceState::Deactivated)
                        != (pc.state == gs_model::PieceState::Deactivated)
            })
        })
        .map(|pc| pc.id.clone())
        .collect()
}

/// Wie [`crate::prepare_simulation`], aber der Stoff behält die Lage aus einer
/// laufenden Simulation (`old`, `old_x`, gebaut aus `old_project`). Die Nähte
/// gelten sofort als geschlossen (keine neue Nähzeit).
pub fn prepare_simulation_from(
    project: &Project,
    avatar: &AvatarData,
    old_project: &Project,
    old: &GarmentMesh,
    old_x: &[Vec3],
) -> Prepared {
    let mesh = build_garment_mesh(project);
    let body = body_frames(avatar);
    let placed = place_garment(project, &mesh, &body);
    let skip = moved_pieces(old_project, project);
    let moved = transfer_positions(old, old_x, &mesh, &skip);
    let mut initial: Vec<Vec3> = moved
        .iter()
        .zip(&placed)
        .map(|(m, p)| m.unwrap_or(*p))
        .collect();
    for (v, target) in pinned_vertices(project, &mesh) {
        initial[v as usize] = target;
    }
    let mut setup = build_sim_setup(project, &mesh, &initial);
    setup.settings.sew_time = 0.0;
    Prepared {
        mesh,
        body,
        initial,
        setup,
    }
}
