//! Bedingungen, Färbung und Nahtgruppen in flachen Feldern (für CPU und GPU gleich).

use crate::selfcol::{SelfSetup, self_setup};
use glam::Vec3;
use gs_mesh::GarmentMesh;
use gs_model::{PieceState, Project, SimSettings};
use std::collections::HashMap;

/// Nachgiebigkeit eines halb so starken Heftstichs (m/N): gibt bei 1 N um 1 mm nach.
const TACK_COMPLIANCE: f64 = 1e-3;
/// Füllung: Lagenpunkte weiter als das gelten nicht als Gegenpunkte (m).
const FILL_MATCH_M: f32 = 0.06;
/// Nachgiebigkeit der Füllung (m/N): Daunen geben unter Last nach, ohne zu kollabieren.
const FILL_COMPLIANCE: f32 = 2e-3;
/// Klettverschluss hält fest, gibt aber unter Last etwas nach (m/N)
const HOOK_LOOP_COMPLIANCE: f32 = 1e-5;
/// Schnur dehnt sich unter Zug nur wenig (m/N)
const CORD_COMPLIANCE: f32 = 1e-5;
/// Nachgiebigkeit, mit der die Füllung zu weit aufgegangene Lagen zurückholt
const FILL_PULL_COMPLIANCE: f32 = 2e-2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstraintKind {
    Stretch = 0,
    Bend = 1,
    Seam = 2,
    /// Mindestabstand: schiebt nur auseinander, wenn die Punkte näher sind
    /// (offene Reißverschlusskanten)
    Spread = 3,
    /// Füllung (Daunen, Watte): drückt fest auf die Bauschhöhe auseinander und
    /// zieht weich zurück, wenn die Lagen weiter aufgehen (begrenztes
    /// Füllvolumen); Raffung-Feld = Nachgiebigkeit beim Zurückziehen
    Fill = 4,
    /// Schnur: zieht wie eine Naht während der Nähzeit auf die Länge `min`
    /// zusammen, wirkt aber nur auf Zug (eine Schnur drückt nicht)
    Cord = 5,
}

impl ConstraintKind {
    pub fn from_f32(v: f32) -> Self {
        match v as u32 {
            0 => Self::Stretch,
            1 => Self::Bend,
            3 => Self::Spread,
            4 => Self::Fill,
            5 => Self::Cord,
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
    /// Die beiden Dreiecke (Index in `triangles`) an jedem Scharnier, parallel zu
    /// `hinges`: reißt eines, biegt das Scharnier nicht mehr.
    pub hinge_tris: Vec<[u32; 2]>,
    /// Membran je Dreieck (Kette, Schuss, Schub getrennt): Punkte a, b, c, frei;
    /// nach Farben sortiert
    pub membranes: Vec<[u32; 4]>,
    /// Inverse der Ruhelage im Fadenlauf-System (Zeilen d00, d01, d10, d11, 1/m)
    pub membrane_inv: Vec<[f32; 4]>,
    /// Nachgiebigkeit Kette, Schuss, Schub (m/N) und Dämpfungszeit (s)
    pub membrane_params: Vec<[f32; 4]>,
    /// Dehngrenze, Versteifung darüber, frei, frei
    pub membrane_limits: Vec<[f32; 4]>,
    pub membrane_color_offsets: Vec<u32>,
    /// Netzkanten mit Ruhelänge (m), zum Messen der Dehnung
    pub edges: Vec<[u32; 2]>,
    pub edge_rest: Vec<f32>,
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
        self.color_offsets.len() - 1 + self.hinge_colors() + self.membrane_colors()
    }
    pub fn membrane_colors(&self) -> usize {
        self.membrane_color_offsets.len().saturating_sub(1)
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

/// Zeitkonstante der inneren Dämpfung bei Dämpfung 1 (s). Im Solver wird daraus
/// γ = τ / Δt (XPBD-Dämpfung nach Macklin u. a. 2016).
pub const DAMPING_TAU: f64 = 3e-4;

/// Winkel der Strecke `d` zur Kette `warp`, gegen den Uhrzeigersinn, 0 bis π.
pub fn grain_angle_of(warp: [f64; 2], d: [f64; 2]) -> f64 {
    let cross = warp[0] * d[1] - warp[1] * d[0];
    let dot = warp[0] * d[0] + warp[1] * d[1];
    cross.atan2(dot).rem_euclid(std::f64::consts::PI)
}

/// Inverse der Ruhelage eines Dreiecks in Fadenlauf-Koordinaten (Kette, Schuss) und
/// seine Fläche. `None` bei entartetem Dreieck.
pub fn membrane_rest(p: [[f64; 2]; 3], warp: [f64; 2]) -> Option<([f64; 4], f64)> {
    let weft = [-warp[1], warp[0]];
    let m = |q: [f64; 2]| {
        [
            q[0] * warp[0] + q[1] * warp[1],
            q[0] * weft[0] + q[1] * weft[1],
        ]
    };
    let (a, b, c) = (m(p[0]), m(p[1]), m(p[2]));
    let e1 = [b[0] - a[0], b[1] - a[1]];
    let e2 = [c[0] - a[0], c[1] - a[1]];
    let det = e1[0] * e2[1] - e2[0] * e1[1];
    let area = det.abs() / 2.0;
    if area < 1e-12 {
        return None;
    }
    Some(([e2[1] / det, -e2[0] / det, -e1[1] / det, e1[0] / det], area))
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
    // Schnürungen: Ösen plus Schnur, jedes Schnurstück halb auf seine beiden Ösen
    for l in &project.trims.lacings {
        let vs: Vec<Option<u32>> = l
            .eyelets
            .iter()
            .map(|e| mesh.nearest_vertex(&e.piece_id, e.at))
            .collect();
        for v in vs.iter().flatten() {
            mass[*v as usize] += gs_model::Lacing::EYELET_GRAMS / 1000.0;
        }
        let per_mm = l.cord_grams_per_m() / 1000.0 / 1000.0;
        for (k, len) in l.segment_targets().into_iter().enumerate() {
            for v in [vs[k], vs[k + 1]].into_iter().flatten() {
                mass[v as usize] += per_mm * len / 2.0;
            }
        }
    }
    // Paspeln: Gewicht je Meter entlang der Kante
    for x in &project.trims.pipings {
        let Some(pc) = project.piece(&x.side.piece_id) else {
            continue;
        };
        let poly = gs_model::trims::side_polyline(pc, &x.side, pc.resolution.max(2.0));
        let len: f64 = poly
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum();
        let kg = x.grams_per_m() / 1000.0 * len / 1000.0 / poly.len() as f64;
        for p in &poly {
            if let Some(v) = mesh.nearest_vertex(&x.side.piece_id, *p) {
                mass[v as usize] += kg;
            }
        }
    }
    // Klettbänder: Flächengewicht mal Bandfläche, auf die Stellen des Bandes verteilt
    for h in &project.trims.hook_loops {
        let samples = hook_loop_samples(h, 10.0);
        let w = if h.width.is_finite() {
            h.width.clamp(10.0, 100.0)
        } else {
            25.0
        };
        for (k, (pid, a, b)) in h.strips().into_iter().enumerate() {
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            let kg = gs_model::HookLoop::TAPE_AREAL_KG_M2 * len * w / 1e6 / samples.len() as f64;
            for s in &samples {
                let p = if k == 0 { s.0 } else { s.1 };
                if let Some(v) = mesh.nearest_vertex(pid, p) {
                    mass[v as usize] += kg;
                }
            }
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

/// Stellen auf Haken- und Flauschband, die aufeinandergehören: drei Reihen über
/// die Bandbreite, längs etwa alle `step` mm; je Paar (Haken, Flausch) im Teil.
pub fn hook_loop_samples(h: &gs_model::HookLoop, step: f64) -> Vec<([f64; 2], [f64; 2])> {
    let frame = |a: [f64; 2], b: [f64; 2]| {
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = d[0].hypot(d[1]).max(1e-9);
        (l, [-d[1] / l, d[0] / l])
    };
    let (lh, nh) = frame(h.hook_start, h.hook_end);
    let (ll, nl) = frame(h.loop_start, h.loop_end);
    let n = ((lh.max(ll) / step.max(1.0)).ceil() as usize).clamp(1, 2000);
    let w = if h.width.is_finite() {
        h.width.clamp(10.0, 100.0)
    } else {
        25.0
    };
    let lerp = |a: [f64; 2], b: [f64; 2], t: f64, nrm: [f64; 2], o: f64| {
        [
            a[0] + (b[0] - a[0]) * t + nrm[0] * o,
            a[1] + (b[1] - a[1]) * t + nrm[1] * o,
        ]
    };
    let mut out = Vec::with_capacity((n + 1) * 3);
    for k in 0..=n {
        let t = k as f64 / n as f64;
        for o in [-w / 3.0, 0.0, w / 3.0] {
            out.push((
                lerp(h.hook_start, h.hook_end, t, nh, o),
                lerp(h.loop_start, h.loop_end, t, nl, o),
            ));
        }
    }
    out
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

    // Distressing: Schwächung je Dreieck (Destroyed, Abrieb, Laufmaschen, Fransen)
    let weak = distress_weakening(project, mesh);
    // Massen aus den Dreiecksflächen
    let mut mass = vec![0f64; n];
    for (ti, t) in mesh.triangles.iter().enumerate() {
        let (a, b, c) = (r[t[0] as usize], r[t[1] as usize], r[t[2] as usize]);
        let area =
            ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0 / 1e6;
        let kg = area * fabric_of[mesh.piece_of[t[0] as usize] as usize].density * weak[ti].mass
            / 1000.0
            / 3.0;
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
    // anliegende Dreiecke je Kante (parallel zu `edge_list`)
    let mut edge_tris: Vec<Vec<usize>> = Vec::new();
    for (ti, t) in mesh.triangles.iter().enumerate() {
        for e in 0..3 {
            let (a, b, c) = (t[e], t[(e + 1) % 3], t[(e + 2) % 3]);
            let key = (a.min(b), a.max(b));
            match edges.get(&key) {
                Some(&k) => {
                    edge_list[k].1.push(c);
                    edge_tris[k].push(ti);
                }
                None => {
                    edges.insert(key, edge_list.len());
                    edge_list.push((key, vec![c]));
                    edge_tris.push(vec![ti]);
                }
            }
        }
    }
    // mittlere Schwächung der Dreiecke an einer Kante
    let edge_weak = |k: usize| {
        let ts = &edge_tris[k];
        let n = ts.len().max(1) as f64;
        let s =
            |f: fn(&gs_model::Weakening) -> f64| ts.iter().map(|&t| f(&weak[t])).sum::<f64>() / n;
        (s(|w| w.bend), 0.5 * (s(|w| w.warp) + s(|w| w.weft)))
    };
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
    // Kette des Teils im Schnitt (Fadenlauf: 0° = senkrecht)
    let warp_of = |i: u32| {
        let g = project.pieces[mesh.piece_of[i as usize] as usize]
            .grain
            .to_radians();
        [g.sin(), g.cos()]
    };
    // Winkel einer Kante zur Kette, gegen den Uhrzeigersinn (0 bis π)
    let grain_angle = |i: u32, j: u32| {
        let (a, b) = (r[i as usize], r[j as usize]);
        grain_angle_of(warp_of(i), [b[0] - a[0], b[1] - a[1]])
    };
    // Membran: Kette, Schuss und Schub je Dreieck getrennt
    let mut membrane_list: Vec<([u32; 4], [f32; 4], [f32; 4], [f32; 4])> = Vec::new();
    for (ti, t) in mesh.triangles.iter().enumerate() {
        let f = &fabric_of[mesh.piece_of[t[0] as usize] as usize];
        let m = |v: u32| [r[v as usize][0] / 1000.0, r[v as usize][1] / 1000.0];
        let Some((inv, area)) = membrane_rest([m(t[0]), m(t[1]), m(t[2])], warp_of(t[0])) else {
            continue;
        };
        let comp = |e: f64| (1.0 / (e.max(1e-3) * area)) as f32;
        let w = weak[ti];
        membrane_list.push((
            [t[0], t[1], t[2], ti as u32],
            inv.map(|x| x as f32),
            [
                comp(f.stretch_warp * w.warp),
                comp(f.stretch_weft * w.weft),
                comp(f.shear * w.shear),
                (f.damping.clamp(0.0, 1.0) * DAMPING_TAU) as f32,
            ],
            [
                f.stretch_limit.max(1e-3) as f32,
                // durchtrennte Fäden versteifen auch überdehnt nicht mehr
                (1.0 + (f.stretch_stiffening.max(1.0) - 1.0) * w.warp.min(w.weft).min(1.0)) as f32,
                // Reißdehnung (0 = reißt nie); geschwächter Stoff reißt früher
                // Fasern sind nie gleich fest: ±30 % je Dreieck, damit ein Riss
                // unregelmäßig weiterläuft statt dem Netz zu folgen
                if project.sim.tearing {
                    let spread = 0.7 + 0.6 * gs_model::distress::hash(ti as u32, 0x7EA2, 5);
                    (f.tear_limit() * spread * w.warp.max(w.weft).sqrt().clamp(0.3, 1.0)) as f32
                } else {
                    0.0
                },
                // gerissen (1) oder ganz (0)
                0.0,
            ],
        ));
    }
    let mut list: Vec<Raw> = Vec::new();
    let mut hinge_list: Vec<([u32; 4], [f32; 4], [f32; 4], [u32; 2])> = Vec::new();
    let mut edges = Vec::with_capacity(edge_list.len());
    let mut edge_rest = Vec::with_capacity(edge_list.len());
    for (k, ((i, j), opp)) in edge_list.iter().enumerate() {
        let f = &fabric_of[mesh.piece_of[*i as usize] as usize];
        let theta = grain_angle(*i, *j);
        let len_m = rest(*i, *j) as f64;
        edges.push([*i, *j]);
        edge_rest.push(len_m as f32);
        // Kantenfeder, nur noch für Gummizug und Kräuseln (siehe `finish_membranes`);
        // Federsteifigkeit der Kante aus der Flächensteifigkeit: k = E·A/L²
        let (bend_k, stretch_k) = edge_weak(k);
        let k_edge = f.stretch_at(theta) * stretch_k * edge_area[k] / (len_m * len_m).max(1e-12);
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
            let b = (f.bend_at(theta) * bend_k).max(1e-9);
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
        let b = (f.bend_at(theta) * bend_k).max(1e-12);
        let compliance = edge_area[k] / (3.0 * b);
        let threshold = hinge_measure_at(pts, w, BUCKLE_ANGLE_DEG.to_radians());
        let tris = &edge_tris[k];
        hinge_list.push((
            [*i, *j, c, d],
            w.map(|x| x as f32),
            [
                compliance as f32,
                threshold as f32,
                f.buckling_at(theta) as f32,
                (f.damping.clamp(0.0, 1.0) * DAMPING_TAU) as f32,
            ],
            [tris[0] as u32, tris.get(1).map_or(tris[0], |&t| t) as u32],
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
    // Heftstiche: wie eine Naht zusammengezogen, aber nur bis auf die Fadenlänge
    // und ohne Verschweißen
    for t in &project.trims.tacks {
        let (Some(v), Some(w)) = (
            mesh.nearest_vertex(&t.a_piece, t.a_at),
            mesh.nearest_vertex(&t.b_piece, t.b_at),
        ) else {
            continue;
        };
        let strength = if t.strength.is_finite() {
            t.strength.clamp(0.0, 1.0)
        } else {
            1.0
        };
        if v == w || strength <= 0.0 {
            continue;
        }
        list.push(Raw {
            i: v,
            j: w,
            rest: initial[v as usize].distance(initial[w as usize]),
            compliance: (TACK_COMPLIANCE * (1.0 - strength) / strength) as f32,
            kind: ConstraintKind::Seam,
            min: (t.length.clamp(0.0, 500.0) / 1000.0) as f32,
        });
    }

    // Klettverschluss (geschlossen): jeder Netzpunkt unter dem Hakenband wird an
    // die entsprechende Stelle des Flauschbands gezogen. Die Netze beider Bänder
    // passen nicht Punkt auf Punkt; der Versatz in der Fläche bleibt als
    // Mindestabstand stehen, sonst zögen sich die Paare gegenseitig schief.
    for h in project.trims.hook_loops.iter().filter(|h| h.fastened) {
        let (Some(ih), Some(_)) = (mesh.piece(&h.hook_piece), mesh.piece(&h.loop_piece)) else {
            continue;
        };
        let w = if h.width.is_finite() {
            h.width.clamp(10.0, 100.0)
        } else {
            25.0
        };
        let frame = |a: [f64; 2], b: [f64; 2]| {
            let d = [b[0] - a[0], b[1] - a[1]];
            let l = d[0].hypot(d[1]).max(1e-9);
            (l, [d[0] / l, d[1] / l], [-d[1] / l, d[0] / l])
        };
        let (lh, th, nh) = frame(h.hook_start, h.hook_end);
        let (ll, tl, nl) = frame(h.loop_start, h.loop_end);
        for v in ih.vertex_start..ih.vertex_start + ih.vertex_count {
            let p = [r[v][0] - h.hook_start[0], r[v][1] - h.hook_start[1]];
            let along = p[0] * th[0] + p[1] * th[1];
            let across = p[0] * nh[0] + p[1] * nh[1];
            if !(-1.0..=lh + 1.0).contains(&along) || across.abs() > w / 2.0 {
                continue;
            }
            let s = along.clamp(0.0, lh) / lh * ll;
            let q = [
                h.loop_start[0] + tl[0] * s + nl[0] * across,
                h.loop_start[1] + tl[1] * s + nl[1] * across,
            ];
            let Some(wv) = mesh.nearest_vertex(&h.loop_piece, q) else {
                continue;
            };
            let wu = wv as usize;
            if wu == v {
                continue;
            }
            let off = (r[wu][0] - q[0]).hypot(r[wu][1] - q[1]) / 1000.0;
            list.push(Raw {
                i: v as u32,
                j: wv,
                rest: initial[v].distance(initial[wu]),
                compliance: HOOK_LOOP_COMPLIANCE,
                kind: ConstraintKind::Seam,
                min: (contact[v][0].max(contact[wu][0]) * 1.2).max(off as f32),
            });
        }
    }

    // Schnürungen: jedes Schnurstück zieht beim Nähen auf seine Ziellänge
    for l in &project.trims.lacings {
        let targets = l.segment_targets();
        for (k, w) in l.eyelets.windows(2).enumerate() {
            let (Some(v), Some(u)) = (
                mesh.nearest_vertex(&w[0].piece_id, w[0].at),
                mesh.nearest_vertex(&w[1].piece_id, w[1].at),
            ) else {
                continue;
            };
            if v == u {
                continue;
            }
            list.push(Raw {
                i: v,
                j: u,
                rest: initial[v as usize].distance(initial[u as usize]),
                compliance: CORD_COMPLIANCE,
                kind: ConstraintKind::Cord,
                min: (targets[k] / 1000.0) as f32,
            });
        }
    }

    // Füllung: die beiden Lagen einer Kammer auseinanderdrücken (Kissenprofil) und
    // das Füllgewicht auf beide verteilen
    let mut fill_mass = vec![0f64; n];
    for (pi, pc) in project.pieces.iter().enumerate() {
        let Some(fill) = &pc.filling else { continue };
        let (Some(ia), Some(ib)) = (
            mesh.pieces.iter().find(|x| x.piece_index == pi),
            mesh.piece(&fill.partner),
        ) else {
            continue;
        };
        let loft = fill.loft_mm();
        if loft <= 0.0 {
            continue;
        }
        let poly = gs_model::geometry::outline_polygon(&pc.outline, 16);
        let b_range = ib.vertex_start..ib.vertex_start + ib.vertex_count;
        // Rundung zum Rand: auf 1,5 Bauschhöhen steigt die Höhe von 0 auf voll
        let ramp = 1.5 * loft;
        for v in ia.vertex_start..ia.vertex_start + ia.vertex_count {
            let d = gs_model::geometry::dist_to_polygon(r[v], &poly);
            let s = (d / ramp).min(1.0);
            let h = loft * (1.0 - (1.0 - s) * (1.0 - s));
            // Gegenpunkt: nächster Punkt der Partnerlage in der Ausgangslage
            let Some(w) = b_range.clone().min_by(|&a, &b| {
                initial[a]
                    .distance_squared(initial[v])
                    .total_cmp(&initial[b].distance_squared(initial[v]))
            }) else {
                continue;
            };
            if initial[w].distance(initial[v]) > FILL_MATCH_M {
                continue;
            }
            if h > 0.5 {
                list.push(Raw {
                    i: v as u32,
                    j: w as u32,
                    rest: (h / 1000.0) as f32,
                    compliance: FILL_COMPLIANCE,
                    kind: ConstraintKind::Fill,
                    min: FILL_PULL_COMPLIANCE,
                });
            }
        }
        // Füllgewicht: Fläche des Teils mal g/m², halb auf jede Lage
        let area_m2 = gs_model::geometry::area(&pc.outline) / 1e6;
        let grams = area_m2 * fill.weight.clamp(0.0, 2000.0);
        for info in [ia, ib] {
            let per = grams / 2.0 / 1000.0 / info.vertex_count.max(1) as f64;
            for v in info.vertex_start..info.vertex_start + info.vertex_count {
                fill_mass[v] += per;
            }
        }
    }

    for ([i, j], gap) in &mesh.open_pairs {
        list.push(Raw {
            i: *i,
            j: *j,
            rest: (*gap / 1000.0) as f32,
            compliance: 0.0,
            kind: ConstraintKind::Spread,
            min: 0.0,
        });
    }

    let (sorted, color_offsets) = color_constraints(&list, |c| (c.i, c.j), n);
    let (hinges_sorted, hinge_color_offsets) = color_hinges(&hinge_list, |h| h.0, n);
    let (weld_members, weld_offsets) = weld_groups(&mesh.weld_pairs(), n);
    let self_thickness_max = contact.iter().map(|c| c[0]).fold(0.0, f32::max);
    // Nahtpunkte, die Teile verschiedener Lagen verbinden
    let cross_layer: Vec<u32> = mesh
        .weld_pairs()
        .iter()
        .filter(|[a, b]| contact[*a as usize][3] != contact[*b as usize][3])
        .flat_map(|&[a, b]| [a, b])
        .collect();
    let self_col = if project.sim.self_collision {
        self_setup(
            &mesh.rest2d,
            &mesh.piece_of,
            &mesh.triangles,
            &weld_members,
            &cross_layer,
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
        hinge_tris: hinges_sorted.iter().map(|h| h.3).collect(),
        membranes: membrane_list.iter().map(|m| m.0).collect(),
        membrane_inv: membrane_list.iter().map(|m| m.1).collect(),
        membrane_params: membrane_list.iter().map(|m| m.2).collect(),
        membrane_limits: membrane_list.iter().map(|m| m.3).collect(),
        membrane_color_offsets: vec![0],
        edges,
        edge_rest,
        self_col,
        self_thickness_max,
        weld_members,
        weld_offsets,
        settings: project.sim.clone(),
    };
    for (v, add) in fill_mass.into_iter().enumerate() {
        let w = setup.free_inv_mass[v];
        if add <= 0.0 || w <= 0.0 {
            continue;
        }
        let inv = (1.0 / (1.0 / w as f64 + add)) as f32;
        setup.free_inv_mass[v] = inv;
        if setup.particles[v][3] > 0.0 {
            setup.particles[v][3] = inv;
        }
    }
    // Gummizug, Kräuseln, Einlagen
    let before: Vec<[f32; 4]> = setup.params.clone();
    crate::finishing::apply_finishing(project, mesh, &mut setup);
    finish_membranes(&mut setup, &before);
    setup
}

/// Gerissene Dreiecke für die Anzeige: dazu kommen Dreiecke, die nach dem Riss an
/// keiner Kante mehr mit dem Stoff verbunden sind (sie hingen nur noch an Ecken).
pub fn visible_torn(triangles: &[[u32; 3]], torn: &[bool]) -> Vec<bool> {
    let mut out: Vec<bool> = (0..triangles.len())
        .map(|k| torn.get(k).copied().unwrap_or(false))
        .collect();
    if !out.iter().any(|&t| t) {
        return out;
    }
    let mut by_edge: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (k, t) in triangles.iter().enumerate() {
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            by_edge.entry((a.min(b), a.max(b))).or_default().push(k);
        }
    }
    for _ in 0..2 {
        let snapshot = out.clone();
        for (k, t) in triangles.iter().enumerate() {
            if snapshot[k] {
                continue;
            }
            let mut intact = 0;
            let mut torn_next = 0;
            for e in 0..3 {
                let (a, b) = (t[e], t[(e + 1) % 3]);
                for &o in &by_edge[&(a.min(b), a.max(b))] {
                    if o != k {
                        if snapshot[o] {
                            torn_next += 1;
                        } else {
                            intact += 1;
                        }
                    }
                }
            }
            if intact == 0 && torn_next > 0 {
                out[k] = true;
            }
        }
    }
    out
}

/// Schwächung je Dreieck durch Distressing (1 überall, wo keine Abnutzung liegt).
pub fn distress_weakening(project: &Project, mesh: &GarmentMesh) -> Vec<gs_model::Weakening> {
    let mut out = vec![gs_model::Weakening::NONE; mesh.triangles.len()];
    for info in &mesh.pieces {
        let pc = &project.pieces[info.piece_index];
        if pc.distresses.is_empty() {
            continue;
        }
        let (poly, free) = gs_model::distress::free_outline(project, pc);
        let edge = |p: [f64; 2]| gs_model::distress::nearest_free_edge_dir(&poly, &free, p);
        let r = &mesh.rest2d;
        for ti in info.tri_start..info.tri_start + info.tri_count {
            let t = mesh.triangles[ti];
            out[ti] = gs_model::distress::triangle_weakening(
                &pc.distresses,
                t.map(|v| r[v as usize]),
                pc.grain,
                &edge,
            );
        }
    }
    out
}

/// Verteilt die Dehnung auf Membran und Kantenfedern, nachdem die Stoffverarbeitung
/// ihre Kanten verändert hat. Dreiecke mit einer gerafften Kante (Gummizug, Kräuseln)
/// rechnen weiter mit Kantenfedern, weil sich deren Ruhelänge in eine Richtung
/// verkürzt; alle anderen nur mit der Membran (Einlagen versteifen sie). Danach
/// werden Kanten und Dreiecke neu gefärbt.
fn finish_membranes(setup: &mut SimSetup, before: &[[f32; 4]]) {
    let n = setup.count;
    let mut pair_of: HashMap<(u32, u32), usize> = HashMap::new();
    for (k, [a, b]) in setup.pairs.iter().enumerate() {
        if ConstraintKind::from_f32(setup.params[k][2]) == ConstraintKind::Stretch {
            pair_of.insert(((*a).min(*b), (*a).max(*b)), k);
        }
    }
    let mut keep = vec![false; setup.pairs.len()];
    let mut list = Vec::with_capacity(setup.membranes.len());
    for m in 0..setup.membranes.len() {
        let t = setup.membranes[m];
        let ks: Vec<usize> = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]
            .iter()
            .filter_map(|&(a, b)| pair_of.get(&(a.min(b), a.max(b))).copied())
            .collect();
        if ks.iter().any(|&k| setup.params[k][3] != 0.0) {
            // gerafft oder gedämpft: Kantenfedern statt Membran
            for &k in &ks {
                keep[k] = true;
            }
            continue;
        }
        // Einlage: Kanten wurden um denselben Faktor steifer
        let stiffer = ks
            .iter()
            .map(|&k| before[k][1] / setup.params[k][1].max(1e-30))
            .fold(1.0f32, f32::max);
        let mut prm = setup.membrane_params[m];
        for c in &mut prm[..3] {
            *c /= stiffer;
        }
        list.push((t, setup.membrane_inv[m], prm, setup.membrane_limits[m]));
    }
    let (sorted, offsets) = color_hinges(&list, |m| [m.0[0], m.0[1], m.0[2], m.0[2]], n);
    setup.membranes = sorted.iter().map(|m| m.0).collect();
    setup.membrane_inv = sorted.iter().map(|m| m.1).collect();
    setup.membrane_params = sorted.iter().map(|m| m.2).collect();
    setup.membrane_limits = sorted.iter().map(|m| m.3).collect();
    setup.membrane_color_offsets = offsets;
    // übrige Bedingungen ohne die Kantenfedern der Membrandreiecke neu färben
    let pairs: Vec<([u32; 2], [f32; 4])> = setup
        .pairs
        .iter()
        .zip(&setup.params)
        .enumerate()
        .filter(|(k, (_, p))| keep[*k] || ConstraintKind::from_f32(p[2]) != ConstraintKind::Stretch)
        .map(|(_, (ij, p))| (*ij, *p))
        .collect();
    let (sorted, offsets) = color_constraints(&pairs, |c| (c.0[0], c.0[1]), n);
    setup.pairs = sorted.iter().map(|c| c.0).collect();
    setup.params = sorted.iter().map(|c| c.1).collect();
    setup.color_offsets = offsets;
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

/// Zusätzliche Dämpfung (1/s) nach dem Nähen, siehe [`settle_damping`].
pub const SETTLE_DAMPING: f32 = 8.0;
/// Wie lange (s nach dem Ende der Nähzeit) die Beruhigung voll wirkt …
pub const SETTLE_HOLD: f32 = 1.5;
/// … und über wie viele Sekunden sie danach ausläuft.
pub const SETTLE_FADE: f32 = 1.0;

/// Beruhigung genähter Kleidung: Nach dem Zusammenziehen der Nähte pendeln lose
/// Säume sonst sekundenlang vor und zurück, weil nur die schwache Luftdämpfung sie
/// bremst. Die Zusatzdämpfung setzt mit dem Verschweißen ein, hält [`SETTLE_HOLD`]
/// Sekunden und läuft dann aus; danach gilt wieder nur die Dämpfung des Projekts.
/// Ohne Nähte (`sewn` falsch: Fallversuch, Eichung) bleibt sie null.
pub fn settle_damping(time: f32, sew_time: f32, sewn: bool) -> f32 {
    if !sewn {
        return 0.0;
    }
    let t = time - sew_time;
    let ramp_in = (t / 0.3).clamp(0.0, 1.0);
    let ramp_out = (1.0 - (t - SETTLE_HOLD) / SETTLE_FADE).clamp(0.0, 1.0);
    SETTLE_DAMPING * ramp_in * ramp_out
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
