//! Bedingungen, Färbung und Nahtgruppen in flachen Feldern (für CPU und GPU gleich).

use crate::selfcol::{SelfSetup, self_setup};
use glam::Vec3;
use gs_mesh::GarmentMesh;
use gs_model::{PieceState, Project, SimSettings};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstraintKind {
    Stretch = 0,
    Bend = 1,
    Seam = 2,
}

impl ConstraintKind {
    pub fn from_f32(v: f32) -> Self {
        match v as u32 {
            0 => Self::Stretch,
            1 => Self::Bend,
            _ => Self::Seam,
        }
    }
}

/// Alles, was ein Solver braucht. Bedingungen sind nach Farben sortiert:
/// innerhalb einer Farbe teilt keine Bedingung einen Punkt mit einer anderen,
/// daher dürfen sie parallel laufen.
#[derive(Clone, Debug)]
pub struct SimSetup {
    pub count: usize,
    /// x, y, z, inverse Masse je Punkt
    pub particles: Vec<[f32; 4]>,
    /// inverse Masse je Punkt ohne Pins und Einfrieren (zum Lösen eines Pins)
    pub free_inv_mass: Vec<f32>,
    /// Stoffdicke (m), Reibung, zusätzlicher Abstand zur Figur (m) und Lage je Punkt
    pub contact: Vec<[f32; 4]>,
    /// Punktpaare je Bedingung
    pub pairs: Vec<[u32; 2]>,
    /// Ruhelänge, Nachgiebigkeit, Art, Raffung (Anteil, um den die Ruhelänge
    /// während der Nähzeit schrumpft; Gummizug und Kräuseln)
    pub params: Vec<[f32; 4]>,
    /// Beginn jeder Farbe in der Bedingungsliste, letzter Eintrag = Gesamtzahl
    pub color_offsets: Vec<u32>,
    pub triangles: Vec<[u32; 3]>,
    /// Biegescharniere: Kantenpunkte 0, 1 und die gegenüberliegenden Punkte 2, 3,
    /// nach Farben sortiert wie die Paare
    pub hinges: Vec<[u32; 4]>,
    /// Gewichte des quadratischen Biegemodells je Scharnier (Summe 0)
    pub hinge_k: Vec<[f32; 4]>,
    /// Nachgiebigkeit, Knickschwelle (m), Restanteil nach dem Knicken, frei
    pub hinge_params: Vec<[f32; 4]>,
    pub hinge_color_offsets: Vec<u32>,
    /// Nahtgruppen (Punkte, die nach dem Nähen verschweißt werden): Mitglieder und Beginn je Gruppe
    pub weld_members: Vec<u32>,
    pub weld_offsets: Vec<u32>,
    /// Selbstkollision (Zellgröße 0 = aus)
    pub self_col: SelfSetup,
    /// größte Stoffdicke (m)
    pub self_thickness_max: f32,
    pub settings: SimSettings,
}

impl SimSetup {
    /// Farben der Paare und der Scharniere zusammen.
    pub fn colors(&self) -> usize {
        self.color_offsets.len() - 1 + self.hinge_colors()
    }
    pub fn hinge_colors(&self) -> usize {
        self.hinge_color_offsets.len().saturating_sub(1)
    }
}

#[derive(Clone, Copy)]
struct Raw {
    i: u32,
    j: u32,
    rest: f32,
    compliance: f32,
    kind: ConstraintKind,
    /// kleinste Länge einer Naht nach dem Nähen (m)
    min: f32,
}

/// Greedy-Färbung: kleinste Farbe, die keiner der beiden Punkte schon trägt.
/// Wie [`color_constraints`], für Bedingungen mit vier Punkten.
pub fn color_hinges<T: Copy>(
    list: &[T],
    ends: impl Fn(&T) -> [u32; 4],
    particle_count: usize,
) -> (Vec<T>, Vec<u32>) {
    let mut used: Vec<u128> = vec![0; particle_count];
    let mut colors = Vec::with_capacity(list.len());
    let mut max_color = 0;
    for c in list {
        let e = ends(c);
        let taken = e.iter().fold(0u128, |m, &i| m | used[i as usize]);
        let col = (!taken).trailing_zeros();
        assert!(col < 128, "mehr als 128 Farben");
        for &i in &e {
            used[i as usize] |= 1 << col;
        }
        colors.push(col as usize);
        max_color = max_color.max(col as usize);
    }
    let mut buckets: Vec<Vec<T>> = vec![Vec::new(); max_color + 1];
    for (c, &col) in list.iter().zip(&colors) {
        buckets[col].push(*c);
    }
    let mut offsets = vec![0u32];
    let mut sorted = Vec::with_capacity(list.len());
    for b in buckets {
        sorted.extend(b);
        offsets.push(sorted.len() as u32);
    }
    if list.is_empty() {
        offsets = vec![0];
    }
    (sorted, offsets)
}

fn cot(a: [f64; 2], b: [f64; 2]) -> f64 {
    let cross = (a[0] * b[1] - a[1] * b[0]).abs();
    (a[0] * b[0] + a[1] * b[1]) / cross.max(1e-12)
}

/// Gewichte des quadratischen Biegemodells (Bergou u. a. 2006) für das Scharnier
/// mit Kante x0-x1 und gegenüberliegenden Punkten x2, x3 in der flachen Ruhelage.
/// Σ kᵢ·xᵢ ist ein Maß der Krümmung an der Kante und verschwindet, solange die
/// beiden Dreiecke eben liegen.
pub fn hinge_weights(x0: [f64; 2], x1: [f64; 2], x2: [f64; 2], x3: [f64; 2]) -> [f64; 4] {
    let sub = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    let (e0, e1, e2, e3, e4) = (
        sub(x1, x0),
        sub(x2, x0),
        sub(x3, x0),
        sub(x2, x1),
        sub(x3, x1),
    );
    let ne0 = [-e0[0], -e0[1]];
    let (c01, c02, c03, c04) = (cot(e0, e1), cot(e0, e2), cot(ne0, e3), cot(ne0, e4));
    [c03 + c04, c01 + c02, -c01 - c03, -c02 - c04]
}

/// Ab dieser Abweichung von der Ebene (Grad) gilt ein Scharnier als geknickt.
pub const BUCKLE_ANGLE_DEG: f64 = 12.0;

/// Betrag von Σ kᵢ·xᵢ, wenn x3 um `angle` (Bogenmaß) aus der Ebene geklappt wird.
pub fn hinge_measure_at(p: [[f64; 2]; 4], k: [f64; 4], angle: f64) -> f64 {
    let (a, b) = (p[0], p[1]);
    let e = [b[0] - a[0], b[1] - a[1]];
    let len = e[0].hypot(e[1]).max(1e-12);
    let u = [e[0] / len, e[1] / len];
    // x3 um die Kante drehen: Anteil quer zur Kante wandert aus der Ebene
    let rel = [p[3][0] - a[0], p[3][1] - a[1]];
    let along = rel[0] * u[0] + rel[1] * u[1];
    let across = [rel[0] - along * u[0], rel[1] - along * u[1]];
    let (sn, cs) = angle.sin_cos();
    let mut pts = [[0.0f64; 3]; 4];
    for i in 0..3 {
        pts[i] = [p[i][0], p[i][1], 0.0];
    }
    let h = across[0].hypot(across[1]);
    pts[3] = [
        a[0] + along * u[0] + across[0] * cs,
        a[1] + along * u[1] + across[1] * cs,
        h * sn,
    ];
    let mut c = [0.0f64; 3];
    for i in 0..4 {
        for d in 0..3 {
            c[d] += k[i] * pts[i][d];
        }
    }
    (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt()
}

pub fn color_constraints<T: Copy>(
    list: &[T],
    ends: impl Fn(&T) -> (u32, u32),
    particle_count: usize,
) -> (Vec<T>, Vec<u32>) {
    let mut used: Vec<u128> = vec![0; particle_count];
    let mut colors = Vec::with_capacity(list.len());
    let mut max_color = 0;
    for c in list {
        let (i, j) = ends(c);
        let taken = used[i as usize] | used[j as usize];
        let col = (!taken).trailing_zeros();
        assert!(col < 128, "mehr als 128 Farben");
        used[i as usize] |= 1 << col;
        used[j as usize] |= 1 << col;
        colors.push(col as usize);
        max_color = max_color.max(col as usize);
    }
    let mut buckets: Vec<Vec<T>> = vec![Vec::new(); max_color + 1];
    for (c, &col) in list.iter().zip(&colors) {
        buckets[col].push(*c);
    }
    let mut offsets = vec![0u32];
    let mut sorted = Vec::with_capacity(list.len());
    for b in buckets {
        sorted.extend(b);
        offsets.push(sorted.len() as u32);
    }
    if list.is_empty() {
        offsets = vec![0];
    }
    (sorted, offsets)
}

/// Netzpunkte der Pins mit ihrem Zielpunkt (m). Pins auf fehlenden oder
/// deaktivierten Teilen fallen weg.
pub fn pinned_vertices(project: &Project, mesh: &GarmentMesh) -> Vec<(u32, Vec3)> {
    project
        .pins
        .iter()
        .filter_map(|pin| {
            let v = mesh.nearest_vertex(&pin.piece_id, pin.at)?;
            let t = pin.target.map(|c| c as f32);
            Some((v, Vec3::from_array(t)))
        })
        .collect()
}

/// Punkte, die festgehalten werden: alle Punkte eingefrorener Teile und gepinnte Punkte.
pub fn fixed_vertices(project: &Project, mesh: &GarmentMesh) -> Vec<u32> {
    let mut out: Vec<u32> = mesh
        .pieces
        .iter()
        .filter(|info| project.pieces[info.piece_index].state == PieceState::Frozen)
        .flat_map(|info| info.vertex_start as u32..(info.vertex_start + info.vertex_count) as u32)
        .collect();
    out.extend(pinned_vertices(project, mesh).into_iter().map(|(v, _)| v));
    out
}

/// Ruheabstand der gegenüberliegenden Punkte `c`, `d` einer Kante `a`-`b`, wenn
/// die beiden Dreiecke im Winkel `angle` (Grad, 180 = flach) zueinander stehen.
pub fn folded_distance(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2], angle: f64) -> f64 {
    let e = [b[0] - a[0], b[1] - a[1]];
    let len = e[0].hypot(e[1]).max(1e-12);
    let u = [e[0] / len, e[1] / len];
    let along = |p: [f64; 2]| (p[0] - a[0]) * u[0] + (p[1] - a[1]) * u[1];
    let across = |p: [f64; 2]| ((p[0] - a[0]) * u[1] - (p[1] - a[1]) * u[0]).abs();
    let s = along(c) - along(d);
    let (hc, hd) = (across(c), across(d));
    (s * s + hc * hc + hd * hd - 2.0 * hc * hd * angle.to_radians().cos())
        .max(0.0)
        .sqrt()
}

/// Gewicht von Knöpfen und Reißverschlüssen auf die Stoffpunkte darunter (kg).
fn add_trim_mass(project: &Project, mesh: &GarmentMesh, mass: &mut [f64]) {
    let r = &mesh.rest2d;
    for b in &project.trims.buttons {
        let Some(info) = mesh.piece(&b.piece_id) else {
            continue;
        };
        let radius = b.diameter / 2.0;
        let mut under: Vec<usize> = (info.vertex_start..info.vertex_start + info.vertex_count)
            .filter(|&v| (r[v][0] - b.at[0]).hypot(r[v][1] - b.at[1]) <= radius)
            .collect();
        if under.is_empty() {
            under.extend(mesh.nearest_vertex(&b.piece_id, b.at).map(|v| v as usize));
        }
        for &v in &under {
            mass[v] += b.weight / 1000.0 / under.len() as f64;
        }
    }
    for z in &project.trims.zippers {
        for side in z.sides() {
            let Some(pc) = project.piece(&side.piece_id) else {
                continue;
            };
            let poly = gs_model::trims::side_polyline(pc, side, pc.resolution.max(2.0));
            let len: f64 = poly
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum();
            let kg = z.weight / 1000.0 * len / 1000.0 / 2.0 / poly.len() as f64;
            for p in &poly {
                if let Some(v) = mesh.nearest_vertex(&side.piece_id, *p) {
                    mass[v as usize] += kg;
                }
            }
        }
    }
}

/// Faltlinien halten ihren Winkel deutlich steifer als normaler Stoff
/// (Faktor auf die Nachgiebigkeit).
const FOLD_STIFFNESS: f64 = 0.02;

pub fn build_sim_setup(project: &Project, mesh: &GarmentMesh, initial: &[Vec3]) -> SimSetup {
    let n = mesh.vertex_count();
    // je Teil im Projekt (piece_of ist der Projektindex)
    let fabric_of: Vec<_> = project
        .pieces
        .iter()
        .map(|pc| {
            project
                .fabric(&pc.fabric_id)
                .unwrap_or(&project.fabrics[0])
                .clone()
        })
        .collect();
    let r = &mesh.rest2d;
    let rest = |a: u32, b: u32| {
        ((r[a as usize][0] - r[b as usize][0]).hypot(r[a as usize][1] - r[b as usize][1]) / 1000.0)
            as f32
    };

    // Massen aus den Dreiecksflächen
    let mut mass = vec![0f64; n];
    for t in &mesh.triangles {
        let (a, b, c) = (r[t[0] as usize], r[t[1] as usize], r[t[2] as usize]);
        let area =
            ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0 / 1e6;
        let kg = area * fabric_of[mesh.piece_of[t[0] as usize] as usize].density / 1000.0 / 3.0;
        for &v in t {
            mass[v as usize] += kg;
        }
    }
    add_trim_mass(project, mesh, &mut mass);
    let free_inv_mass: Vec<f32> = mass
        .iter()
        .map(|&m| if m > 0.0 { (1.0 / m) as f32 } else { 0.0 })
        .collect();
    let mut particles: Vec<[f32; 4]> = (0..n)
        .map(|i| [initial[i].x, initial[i].y, initial[i].z, free_inv_mass[i]])
        .collect();
    for v in fixed_vertices(project, mesh) {
        particles[v as usize][3] = 0.0;
    }
    let contact: Vec<[f32; 4]> = (0..n)
        .map(|i| {
            let pi = mesh.piece_of[i] as usize;
            let f = &fabric_of[pi];
            let t = (f.thickness / 1000.0) as f32;
            // höhere Lagen halten mehr Abstand zur Figur und liegen so außen
            let layer = project.pieces[pi].layer as f32 * t;
            [t, f.friction as f32, layer, project.pieces[pi].layer as f32]
        })
        .collect();

    // Kanten mit gegenüberliegenden Punkten (für Biegung), in fester Reihenfolge
    let mut edges: HashMap<(u32, u32), usize> = HashMap::new();
    let mut edge_list: Vec<((u32, u32), Vec<u32>)> = Vec::new();
    for t in &mesh.triangles {
        for e in 0..3 {
            let (a, b, c) = (t[e], t[(e + 1) % 3], t[(e + 2) % 3]);
            let key = (a.min(b), a.max(b));
            match edges.get(&key) {
                Some(&k) => edge_list[k].1.push(c),
                None => {
                    edges.insert(key, edge_list.len());
                    edge_list.push((key, vec![c]));
                }
            }
        }
    }
    let folds: HashMap<(u32, u32), f32> = mesh
        .fold_edges
        .iter()
        .filter(|f| (f.angle - 180.0).abs() > 0.5)
        .map(|f| {
            let [a, b] = f.edge;
            ((a.min(b), a.max(b)), f.angle)
        })
        .collect();
    // Fläche der anliegenden Dreiecke je Kante (m²)
    let tri_area_m2 = |t: &[u32; 3]| {
        let (a, b, c) = (r[t[0] as usize], r[t[1] as usize], r[t[2] as usize]);
        ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0 / 1e6
    };
    let mut edge_area = vec![0f64; edge_list.len()];
    for t in &mesh.triangles {
        let ar = tri_area_m2(t);
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            edge_area[edges[&(a.min(b), a.max(b))]] += ar;
        }
    }
    // Winkel einer Kante zur Kette des Teils (Fadenlauf: 0° = senkrecht im Schnitt)
    let grain_angle = |i: u32, j: u32| {
        let g = project.pieces[mesh.piece_of[i as usize] as usize]
            .grain
            .to_radians();
        let warp = [g.sin(), g.cos()];
        let (a, b) = (r[i as usize], r[j as usize]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]).max(1e-12);
        ((d[0] * warp[0] + d[1] * warp[1]) / len)
            .clamp(-1.0, 1.0)
            .acos()
    };
    let mut list: Vec<Raw> = Vec::new();
    let mut hinge_list: Vec<([u32; 4], [f32; 4], [f32; 4])> = Vec::new();
    for (k, ((i, j), opp)) in edge_list.iter().enumerate() {
        let f = &fabric_of[mesh.piece_of[*i as usize] as usize];
        let len_m = rest(*i, *j) as f64;
        let theta = grain_angle(*i, *j);
        // Federsteifigkeit der Kante aus der Flächensteifigkeit: k = E·A/L²
        let k_edge = f.stretch_at(theta) * edge_area[k] / (len_m * len_m).max(1e-12);
        list.push(Raw {
            i: *i,
            j: *j,
            rest: len_m as f32,
            compliance: (1.0 / k_edge.max(1e-9)) as f32,
            kind: ConstraintKind::Stretch,
            min: 0.0,
        });
        let [c, d] = opp[..] else { continue };
        if let Some(&angle) = folds.get(&(*i, *j)) {
            // Faltlinie: fester Abstand der Gegenpunkte für den Faltwinkel
            let rest = folded_distance(
                r[*i as usize],
                r[*j as usize],
                r[c as usize],
                r[d as usize],
                angle as f64,
            ) / 1000.0;
            let b = f.bend_at(theta).max(1e-9);
            list.push(Raw {
                i: c,
                j: d,
                rest: rest as f32,
                compliance: (FOLD_STIFFNESS * edge_area[k] / (3.0 * b * 1e3)) as f32,
                kind: ConstraintKind::Bend,
                min: 0.0,
            });
            continue;
        }
        // Biegung: quadratisches Scharniermodell, Punkte in Metern
        let m = |v: u32| [r[v as usize][0] / 1000.0, r[v as usize][1] / 1000.0];
        let pts = [m(*i), m(*j), m(c), m(d)];
        let w = hinge_weights(pts[0], pts[1], pts[2], pts[3]);
        if w.iter().any(|x| !x.is_finite()) {
            continue;
        }
        let b = f.bend_at(theta).max(1e-12);
        let compliance = edge_area[k] / (3.0 * b);
        let threshold = hinge_measure_at(pts, w, BUCKLE_ANGLE_DEG.to_radians());
        hinge_list.push((
            [*i, *j, c, d],
            w.map(|x| x as f32),
            [
                compliance as f32,
                threshold as f32,
                f.buckling.clamp(0.01, 1.0) as f32,
                0.0,
            ],
        ));
    }
    for ([i, j], &si) in mesh.seam_pairs.iter().zip(&mesh.seam_of_pair) {
        let d = initial[*i as usize].distance(initial[*j as usize]);
        // Knopf und Knopfloch: zwei Lagen, die übereinander liegen bleiben
        let min = if si == gs_mesh::BUTTON_PAIR {
            contact[*i as usize][0].max(contact[*j as usize][0]) * 1.2
        } else {
            0.0
        };
        list.push(Raw {
            i: *i,
            j: *j,
            rest: d,
            compliance: 0.0,
            kind: ConstraintKind::Seam,
            min,
        });
    }

    let (sorted, color_offsets) = color_constraints(&list, |c| (c.i, c.j), n);
    let (hinges_sorted, hinge_color_offsets) = color_hinges(&hinge_list, |h| h.0, n);
    let (weld_members, weld_offsets) = weld_groups(&mesh.weld_pairs(), n);
    let self_thickness_max = contact.iter().map(|c| c[0]).fold(0.0, f32::max);
    let self_col = if project.sim.self_collision {
        self_setup(
            &mesh.rest2d,
            &mesh.piece_of,
            &mesh.triangles,
            &weld_members,
            self_thickness_max,
        )
    } else {
        SelfSetup::default()
    };
    let mut setup = SimSetup {
        count: n,
        particles,
        free_inv_mass,
        contact,
        pairs: sorted.iter().map(|c| [c.i, c.j]).collect(),
        params: sorted
            .iter()
            .map(|c| [c.rest, c.compliance, c.kind as u32 as f32, c.min])
            .collect(),
        color_offsets,
        triangles: mesh.triangles.clone(),
        hinges: hinges_sorted.iter().map(|h| h.0).collect(),
        hinge_k: hinges_sorted.iter().map(|h| h.1).collect(),
        hinge_params: hinges_sorted.iter().map(|h| h.2).collect(),
        hinge_color_offsets,
        self_col,
        self_thickness_max,
        weld_members,
        weld_offsets,
        settings: project.sim.clone(),
    };
    // Gummizug, Kräuseln, Einlagen
    crate::finishing::apply_finishing(project, mesh, &mut setup);
    setup
}

/// Fasst über Nahtpaare verbundene Punkte zu Gruppen zusammen (Union-Find).
pub fn weld_groups(seam_pairs: &[[u32; 2]], n: usize) -> (Vec<u32>, Vec<u32>) {
    let mut parent: Vec<u32> = (0..n as u32).collect();
    fn find(parent: &mut [u32], mut i: u32) -> u32 {
        while parent[i as usize] != i {
            parent[i as usize] = parent[parent[i as usize] as usize];
            i = parent[i as usize];
        }
        i
    }
    for [a, b] in seam_pairs {
        let (ra, rb) = (find(&mut parent, *a), find(&mut parent, *b));
        if ra != rb {
            parent[ra as usize] = rb;
        }
    }
    let mut order: Vec<u32> = Vec::new();
    let mut groups: HashMap<u32, Vec<u32>> = HashMap::new();
    for &i in seam_pairs.iter().flatten() {
        let r = find(&mut parent, i);
        let g = groups.entry(r).or_insert_with(|| {
            order.push(r);
            Vec::new()
        });
        if !g.contains(&i) {
            g.push(i);
        }
    }
    let mut members = Vec::new();
    let mut offsets = vec![0u32];
    for r in order {
        members.extend(&groups[&r]);
        offsets.push(members.len() as u32);
    }
    (members, offsets)
}

/// Stärke des Verschweißens: 0 während des Nähens, dann in 0,3 s auf 1.
pub fn weld_strength(time: f32, sew_time: f32) -> f32 {
    ((time - sew_time) / 0.3).clamp(0.0, 1.0)
}

/// Faktor für die Ruhelänge der Nähte: läuft während der Nähzeit von 1 auf 0.
pub fn seam_scale(time: f32, sew_time: f32) -> f32 {
    if sew_time > 0.0 {
        (1.0 - time / sew_time).max(0.0)
    } else {
        0.0
    }
}

/// Anteil der Schwerkraft während des Nähens: bleibt klein, bis die Nähte
/// weitgehend geschlossen sind, damit Röcke und Hosen nicht vorher über die
/// Hüfte rutschen.
pub fn gravity_scale(sew: f32) -> f32 {
    (1.0 - sew).powi(3)
}
