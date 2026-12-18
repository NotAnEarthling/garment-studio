//! Stoffverarbeitung: Gummizug, Kräuseln, Einlagen und Dampf.
//!
//! Alles wirkt als Nachbearbeitung eines fertigen [`SimSetup`]: Gummizüge und
//! Kräuselungen verkürzen die Ruhelänge der Netzkanten entlang ihrer Kante oder
//! Innenlinie (der Solver zieht sie während der Nähzeit allmählich zusammen, der
//! Stoff daneben behält seine Länge und wirft Falten), Einlagen versteifen die
//! Bedingungen in ihrem Bereich und machen ihn schwerer. Die Netztopologie und
//! die Färbung bleiben unverändert.

use crate::setup::{ConstraintKind, SimSetup};
use gs_mesh::{GarmentMesh, PieceMeshInfo};
use gs_model::geometry::{
    dist_to_polygon, dist_to_segment, edge_table_default, outline_polygon, point_in_polygon,
};
use gs_model::{Along, ElasticKind, InterfacingArea, Project};
use std::collections::HashMap;

/// Längenverhältnis der Nahtseiten, ab dem die längere Seite als gekräuselt gilt.
pub const GATHER_SEAM_RATIO: f64 = 0.9;

/// Anteil der Stoffsteifigkeit, den ein Gummizug an seinen Kanten zusätzlich trägt.
const RIM_SHARE: f64 = 1.0;

/// Breite des Streifens neben einer Raffung, in dem der Stoff allmählich mit
/// gerafft wird (mm). Ohne ihn hält der flach vernetzte Stoff das Band auf.
pub const GATHER_STRIP: f64 = 70.0;

/// Verteilt die Raffung `ratio` entlang der Punktfolge `chain` auf den Streifen
/// daneben: Netzkanten werden in Richtung der Linie verkürzt, an der Linie voll,
/// am Rand des Streifens gar nicht (weicher Übergang). Quer zur Linie bleibt die
/// Länge. Liefert die Zahl der verkürzten Kanten.
fn shrink_strip(
    mesh: &GarmentMesh,
    setup: &mut SimSetup,
    stretch: &[usize],
    chain: &[u32],
    ratio: f64,
) -> usize {
    if chain.len() < 2 || ratio >= 1.0 {
        return 0;
    }
    let r = &mesh.rest2d;
    let piece = mesh.piece_of[chain[0] as usize];
    let segs: Vec<([f64; 2], [f64; 2])> = chain
        .windows(2)
        .map(|w| (r[w[0] as usize], r[w[1] as usize]))
        .collect();
    let mut count = 0;
    for &k in stretch {
        let [a, b] = setup.pairs[k];
        if mesh.piece_of[a as usize] != piece || mesh.piece_of[b as usize] != piece {
            continue;
        }
        let (pa, pb) = (r[a as usize], r[b as usize]);
        let m = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0];
        // nächstes Linienstück
        let mut best = (f64::INFINITY, [1.0, 0.0]);
        for (p, q) in &segs {
            let d = [q[0] - p[0], q[1] - p[1]];
            let l2 = (d[0] * d[0] + d[1] * d[1]).max(1e-12);
            let t = (((m[0] - p[0]) * d[0] + (m[1] - p[1]) * d[1]) / l2).clamp(0.0, 1.0);
            let c = [p[0] + d[0] * t, p[1] + d[1] * t];
            let dist = (m[0] - c[0]).hypot(m[1] - c[1]);
            if dist < best.0 {
                let l = l2.sqrt();
                best = (dist, [d[0] / l, d[1] / l]);
            }
        }
        if best.0 >= GATHER_STRIP {
            continue;
        }
        let t = best.0 / GATHER_STRIP;
        let rd = ratio + (1.0 - ratio) * t * t * (3.0 - 2.0 * t);
        let e = [pb[0] - pa[0], pb[1] - pa[1]];
        let el = e[0].hypot(e[1]).max(1e-12);
        let c = ((e[0] * best.1[0] + e[1] * best.1[1]) / el).abs().min(1.0);
        let factor = ((rd * c).powi(2) + (1.0 - c * c)).sqrt();
        let shrink = (1.0 - factor) as f32;
        if shrink > setup.params[k][3] {
            setup.params[k][3] = shrink;
            count += 1;
        }
    }
    count
}

/// Kräuselfaden: Nachgiebigkeit der Kanten (praktisch undehnbar).
const GATHER_COMPLIANCE: f32 = 1e-7;

/// Was die Stoffverarbeitung am Setup geändert hat (für Tests und Anzeige).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FinishingReport {
    /// Netzkanten mit Gummizug oder Kräuselfaden
    pub elastic_edges: usize,
    /// Netzkanten, die als gekräuselte Nahtseite verkürzt wurden
    pub gathered_seam_edges: usize,
    /// Netzpunkte unter einer Einlage
    pub interfaced_vertices: usize,
    /// Netzkanten, die Dampf schrumpft oder weitet
    pub steamed_edges: usize,
    /// Netzpunkte, deren Biegung eine Paspel versteift
    pub piped_vertices: usize,
}

/// Elastizitätsmodul einer geflochtenen Baumwollkordel (Pa), grob geschätzt.
pub const PIPING_CORD_MODULUS: f64 = 0.5e9;

/// Höchstens so viel steifer wird der Stoff unter einer Paspel (hält den Löser stabil).
pub const PIPING_MAX_STIFFENING: f64 = 2000.0;

/// Punktfolge entlang des Abschnitts `from`..`to` der Kante `edge` (in Konturrichtung).
pub fn edge_chain(info: &PieceMeshInfo, edges: usize, edge: usize, from: f64, to: f64) -> Vec<u32> {
    let (lo, hi) = (from.min(to), from.max(to));
    let eps = 1e-6;
    let mut list: Vec<(f64, u32)> = Vec::new();
    for (k, &(e, f)) in info.boundary_at.iter().enumerate() {
        // Der Anfang der nächsten Kante ist das Ende dieser.
        let g = if e == edge {
            Some(f)
        } else if e == (edge + 1) % edges && f < eps {
            Some(1.0)
        } else {
            None
        };
        if let Some(g) = g
            && g >= lo - eps
            && g <= hi + eps
        {
            list.push((g, info.boundary[k]));
        }
    }
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    list.dedup_by_key(|x| x.1);
    list.into_iter().map(|x| x.1).collect()
}

/// Bringt Gummizüge, gekräuselte Nähte und Einlagen in das Setup ein.
pub fn apply_finishing(
    project: &Project,
    mesh: &GarmentMesh,
    setup: &mut SimSetup,
) -> FinishingReport {
    let mut report = FinishingReport::default();
    let r = &mesh.rest2d;
    let rest_mm = |a: u32, b: u32| {
        let (p, q) = (r[a as usize], r[b as usize]);
        (p[0] - q[0]).hypot(p[1] - q[1])
    };
    let mut stretch_of: HashMap<(u32, u32), usize> = HashMap::new();
    for (k, [a, b]) in setup.pairs.iter().enumerate() {
        if ConstraintKind::from_f32(setup.params[k][2]) == ConstraintKind::Stretch {
            stretch_of.insert(((*a).min(*b), (*a).max(*b)), k);
        }
    }
    let find = |a: u32, b: u32| stretch_of.get(&(a.min(b), a.max(b))).copied();
    let mut stretch: Vec<usize> = stretch_of.values().copied().collect();
    stretch.sort_unstable();

    // Gekräuselte Nähte: ist eine Seite deutlich länger, wird ihr Rand auf die Länge
    // der anderen gerafft, statt gegen die Naht gestaucht zu werden.
    for seam in &project.seams {
        let chains = |sides: &[gs_model::SeamSide]| -> Option<Vec<Vec<u32>>> {
            sides
                .iter()
                .map(|s| {
                    let pc = project.piece(&s.piece_id)?;
                    let info = mesh.piece(&s.piece_id)?;
                    Some(edge_chain(info, pc.outline.len(), s.edge, s.from, s.to))
                })
                .collect()
        };
        let (Some(ca), Some(cb)) = (chains(&seam.a), chains(&seam.b)) else {
            continue;
        };
        let len = |cs: &[Vec<u32>]| -> f64 {
            cs.iter()
                .flat_map(|c| c.windows(2).map(|w| rest_mm(w[0], w[1])))
                .sum()
        };
        let (la, lb) = (len(&ca), len(&cb));
        if la <= 0.0 || lb <= 0.0 {
            continue;
        }
        let ratio = la.min(lb) / la.max(lb);
        if ratio >= GATHER_SEAM_RATIO {
            continue;
        }
        let long = if la > lb { &ca } else { &cb };
        for c in long {
            report.gathered_seam_edges += shrink_strip(mesh, setup, &stretch, c, ratio);
        }
    }

    for info in &mesh.pieces {
        let pc = &project.pieces[info.piece_index];
        // Gummizug und Kräuseln
        for el in &pc.elastics {
            let chain = match &el.along {
                Along::Edge { edge, from, to } => {
                    if *edge >= pc.outline.len() {
                        continue;
                    }
                    edge_chain(info, pc.outline.len(), *edge, *from, *to)
                }
                Along::Line { line_id } => match info.lines.iter().find(|l| &l.0 == line_id) {
                    Some((_, v)) => v.clone(),
                    None => continue,
                },
            };
            let ratio = el.sanitized_ratio();
            shrink_strip(mesh, setup, &stretch, &chain, ratio);
            for w in chain.windows(2) {
                let Some(k) = find(w[0], w[1]) else { continue };
                setup.params[k][3] = (1.0 - ratio) as f32;
                setup.params[k][1] = match el.kind {
                    ElasticKind::Gather => GATHER_COMPLIANCE,
                    ElasticKind::Elastic => {
                        // Federsteifigkeit des Bandstücks: F / L bei der gerafften Länge
                        let l = (rest_mm(w[0], w[1]) / 1000.0 * ratio).max(1e-6);
                        let k_band = el.force.max(0.1) / l;
                        // Der Stoff am Band gibt beim Raffen nach, indem er Falten wirft;
                        // auf dem Netz liegt er aber in der Ebene und hält dagegen. Damit
                        // das Band trotzdem auf seine Länge kommt, trägt es die
                        // Kantensteifigkeit des Stoffs zusätzlich zu seiner eigenen.
                        let k_fabric = 1.0 / (setup.params[k][1] as f64).max(1e-12);
                        (1.0 / (k_band + RIM_SHARE * k_fabric)) as f32
                    }
                };
                report.elastic_edges += 1;
            }
        }
        // Dampf: Ruhelänge der Kanten im Bereich ändert sich in alle Richtungen gleich
        if !pc.steams.is_empty() {
            let range = info.vertex_start..info.vertex_start + info.vertex_count;
            for &k in &stretch {
                let [a, b] = setup.pairs[k];
                if !range.contains(&(a as usize)) || !range.contains(&(b as usize)) {
                    continue;
                }
                let (pa, pb) = (r[a as usize], r[b as usize]);
                let m = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0];
                let change: f64 = pc.steams.iter().map(|st| st.effect(m)).sum();
                if change == 0.0 {
                    continue;
                }
                // params[3] ist der Schrumpfanteil (positiv = kürzer)
                let shrink = (setup.params[k][3] as f64 - change).clamp(-0.5, 0.8);
                setup.params[k][3] = shrink as f32;
                report.steamed_edges += 1;
            }
        }
        // Einlagen
        let range = info.vertex_start..info.vertex_start + info.vertex_count;
        for it in &pc.interfacings {
            let inside: Box<dyn Fn([f64; 2]) -> bool> = match &it.area {
                InterfacingArea::Piece => Box::new(|_| true),
                InterfacingArea::Shape { shape_id } => {
                    let Some(sh) = pc.internal_shapes.iter().find(|s| &s.id == shape_id) else {
                        continue;
                    };
                    let poly = outline_polygon(&sh.outline, 16);
                    Box::new(move |p| point_in_polygon(p, &poly) || dist_to_polygon(p, &poly) < 0.5)
                }
                InterfacingArea::Edge { edge, width } => {
                    if *edge >= pc.outline.len() {
                        continue;
                    }
                    let t = edge_table_default(&pc.outline, *edge);
                    let w = width.max(0.0) + 0.5;
                    Box::new(move |p| {
                        t.points
                            .windows(2)
                            .any(|s| dist_to_segment(p, s[0], s[1]) <= w)
                    })
                }
            };
            let mut mask = vec![false; setup.count];
            let mut any = 0;
            for v in range.clone() {
                if inside(r[v]) {
                    mask[v] = true;
                    any += 1;
                }
            }
            if any == 0 {
                continue;
            }
            report.interfaced_vertices += any;
            let (stretch, bend, weight) = it.factors();
            let m = |v: u32| mask[v as usize];
            for (k, [a, b]) in setup.pairs.iter().enumerate() {
                if !(m(*a) && m(*b)) {
                    continue;
                }
                match ConstraintKind::from_f32(setup.params[k][2]) {
                    ConstraintKind::Stretch => setup.params[k][1] /= stretch as f32,
                    ConstraintKind::Bend => setup.params[k][1] /= bend as f32,
                    ConstraintKind::Seam
                    | ConstraintKind::Spread
                    | ConstraintKind::Fill
                    | ConstraintKind::Cord => {}
                }
            }
            for (k, h) in setup.hinges.iter().enumerate() {
                if m(h[0]) && m(h[1]) {
                    setup.hinge_params[k][0] /= bend as f32;
                }
            }
            if weight > 0.0 {
                let mut extra = vec![0f64; setup.count];
                for t in &setup.triangles {
                    if !t.iter().all(|&v| m(v)) {
                        continue;
                    }
                    let (a, b, c) = (r[t[0] as usize], r[t[1] as usize], r[t[2] as usize]);
                    let area = ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]))
                        .abs()
                        / 2.0
                        / 1e6;
                    for &v in t {
                        extra[v as usize] += area * weight / 1000.0 / 3.0;
                    }
                }
                for (v, add) in extra.into_iter().enumerate() {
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
            }
        }
        // Paspeln: die Kordel versteift die Kante gegen Biegen. Ihre Biegesteifigkeit EI
        // wird auf einen Streifen von etwa einer Dreiecksbreite verteilt.
        let fabric_b = project
            .fabric(&pc.fabric_id)
            .map_or(1.0e-6, |f| 0.5 * (f.bend_warp + f.bend_weft) * 1e-6)
            .max(1e-9);
        for pp in project
            .trims
            .pipings
            .iter()
            .filter(|x| x.side.piece_id == pc.id)
        {
            let line = gs_model::trims::side_polyline(pc, &pp.side, 2.0);
            if line.len() < 2 {
                continue;
            }
            let strip_mm = pc.resolution.max(2.0) * 1.1;
            let mut mask = vec![false; setup.count];
            let mut any = 0;
            for v in range.clone() {
                if line
                    .windows(2)
                    .any(|seg| dist_to_segment(r[v], seg[0], seg[1]) <= strip_mm)
                {
                    mask[v] = true;
                    any += 1;
                }
            }
            if any == 0 {
                continue;
            }
            report.piped_vertices += any;
            let factor = (1.0 + pp.bending_rigidity() / (strip_mm / 1000.0 * fabric_b))
                .min(PIPING_MAX_STIFFENING) as f32;
            let m = |v: u32| mask[v as usize];
            // die Kordel dehnt sich auch kaum: Zugsteifigkeit EA einer Baumwollkordel
            // (E ≈ 0,5 GPa) auf denselben Streifen, gemessen an der Zugsteifigkeit des Stoffs
            let fabric_k = project
                .fabric(&pc.fabric_id)
                .map_or(1000.0, |f| 0.5 * (f.stretch_warp + f.stretch_weft))
                .max(1.0);
            let ea = PIPING_CORD_MODULUS
                * std::f64::consts::PI
                * (pp.diameter.clamp(1.0, 15.0) / 2000.0).powi(2);
            let stretch_factor =
                (1.0 + ea / (strip_mm / 1000.0) / fabric_k).min(PIPING_MAX_STIFFENING) as f32;
            for (k, [a, b]) in setup.pairs.iter().enumerate() {
                if !(m(*a) && m(*b)) {
                    continue;
                }
                match ConstraintKind::from_f32(setup.params[k][2]) {
                    ConstraintKind::Bend => setup.params[k][1] /= factor,
                    ConstraintKind::Stretch => setup.params[k][1] /= stretch_factor,
                    _ => {}
                }
            }
            for (k, h) in setup.hinges.iter().enumerate() {
                if m(h[0]) && m(h[1]) {
                    setup.hinge_params[k][0] /= factor;
                    // eine Kordel knickt nicht ein wie ein Gewebe: kein Einknicken
                    setup.hinge_params[k][2] = 1.0;
                }
            }
        }
    }
    report
}
