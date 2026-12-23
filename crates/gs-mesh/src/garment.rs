use crate::triangulate::{resample_closed, resample_polyline, triangulate_with};
use gs_model::geometry::{EdgeTable, P2, edge_table_default, outline_polygon, point_at_fraction};
use gs_model::{Piece, Project, SeamDirection, SeamSide};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct PieceMeshInfo {
    pub piece_id: String,
    /// Index des Teils in `Project::pieces`
    pub piece_index: usize,
    pub vertex_start: usize,
    pub vertex_count: usize,
    pub tri_start: usize,
    pub tri_count: usize,
    /// globale Indizes der Randpunkte in Konturreihenfolge
    pub boundary: Vec<u32>,
    /// Kante und Anteil der Kantenlänge je Randpunkt (parallel zu `boundary`)
    pub boundary_at: Vec<(usize, f64)>,
    /// Innenlinien: Kennung und globale Punktfolge
    pub lines: Vec<(String, Vec<u32>)>,
}

/// Kante einer Innenlinie mit ihrem Faltwinkel (Grad, 180 = flach).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoldEdge {
    pub edge: [u32; 2],
    pub angle: f32,
}

/// Alle aktiven Teile eines Projekts als ein gemeinsames Netz mit Nahtpaaren.
/// Deaktivierte Teile und ihre Nähte fehlen.
#[derive(Clone, Debug)]
pub struct GarmentMesh {
    /// 2D-Ruhelage je Punkt (mm, im Koordinatensystem des Teils)
    pub rest2d: Vec<P2>,
    /// Index des Teils im Projekt je Punkt
    pub piece_of: Vec<u16>,
    pub triangles: Vec<[u32; 3]>,
    pub pieces: Vec<PieceMeshInfo>,
    /// Punktpaare, die durch Nähte verbunden werden (globale Indizes)
    pub seam_pairs: Vec<[u32; 2]>,
    /// Index der Naht im Projekt je Paar. Reißverschlüsse folgen den Nähten
    /// (`seams.len() + k` für Reißverschluss k), zugeknöpfte Knöpfe haben
    /// [`BUTTON_PAIR`].
    pub seam_of_pair: Vec<usize>,
    /// Netzkanten auf Innenlinien
    pub fold_edges: Vec<FoldEdge>,
    /// Gegenüberliegende Punkte auf dem offenen Teil eines Reißverschlusses mit
    /// ihrem Mindestabstand (mm): die freien Kanten dürfen sich nicht näher kommen,
    /// also auch nicht übereinanderschieben.
    pub open_pairs: Vec<([u32; 2], f64)>,
}

impl GarmentMesh {
    pub fn vertex_count(&self) -> usize {
        self.rest2d.len()
    }

    /// Dasselbe Netz ohne die Dreiecke mit `drop[k] == true` (z. B. gerissene); die Punkte
    /// bleiben, die Bereiche der Teile werden angepasst.
    pub fn without_triangles(&self, drop: &[bool]) -> GarmentMesh {
        let mut out = self.clone();
        out.triangles.clear();
        for info in &mut out.pieces {
            let start = out.triangles.len();
            for k in info.tri_start..info.tri_start + info.tri_count {
                if !drop.get(k).copied().unwrap_or(false) {
                    out.triangles.push(self.triangles[k]);
                }
            }
            info.tri_start = start;
            info.tri_count = out.triangles.len() - start;
        }
        out
    }

    /// Nahtpaare, die nach dem Nähen verschweißt werden (ohne Knopf und Knopfloch,
    /// die als zwei Lagen übereinander bleiben).
    pub fn weld_pairs(&self) -> Vec<[u32; 2]> {
        self.seam_pairs
            .iter()
            .zip(&self.seam_of_pair)
            .filter(|(_, s)| **s != BUTTON_PAIR)
            .map(|(p, _)| *p)
            .collect()
    }

    /// Netzinfo eines Teils, falls es vernetzt wurde.
    pub fn piece(&self, piece_id: &str) -> Option<&PieceMeshInfo> {
        self.pieces.iter().find(|p| p.piece_id == piece_id)
    }

    /// Nächster Netzpunkt eines Teils zu einer Lage im Teil (mm).
    pub fn nearest_vertex(&self, piece_id: &str, at: P2) -> Option<u32> {
        let info = self.piece(piece_id)?;
        (info.vertex_start..info.vertex_start + info.vertex_count)
            .min_by(|&a, &b| {
                let d = |i: usize| {
                    let p = self.rest2d[i];
                    (p[0] - at[0]).hypot(p[1] - at[1])
                };
                d(a).total_cmp(&d(b))
            })
            .map(|i| i as u32)
    }
}

/// Kennzeichen eines Paars aus Knopf und Knopfloch in `seam_of_pair`.
pub const BUTTON_PAIR: usize = usize::MAX;

/// Projekt, in dem jeder Reißverschluss als zusätzliche Naht über seine ganze
/// Länge steht (beide Seiten bekommen so gleich viele Randpunkte).
fn with_zipper_seams(project: &Project) -> std::borrow::Cow<'_, Project> {
    if project.trims.zippers.is_empty() {
        return std::borrow::Cow::Borrowed(project);
    }
    let mut p = project.clone();
    for z in &project.trims.zippers {
        p.seams.push(gs_model::Seam {
            id: format!("zipper:{}", z.id),
            a: vec![z.a.clone()],
            b: vec![z.b.clone()],
            direction: z.direction,
        });
    }
    std::borrow::Cow::Owned(p)
}

/// Öffnungswinkel eines offenen Reißverschlusses über dem Schieber: zusätzlicher
/// Mindestabstand der Kanten je mm Abstand zum Schieber, und seine Obergrenze (mm).
const OPEN_SPREAD: f64 = 0.25;
const OPEN_SPREAD_MAX: f64 = 120.0;

/// Schlüssel eines Nahtabschnitts: (Naht, Seite b?, Abschnitt)
type SegKey = (usize, bool, usize);

struct Interval {
    lo: f64,
    hi: f64,
    count: usize,
    key: Option<SegKey>,
}

struct SideRef<'a> {
    key: SegKey,
    side: &'a SeamSide,
    count: usize,
}

/// Tastet die Kontur ab und merkt sich, welche Randpunkte zu welchem Nahtabschnitt
/// gehören (in Richtung from → to).
fn sample_boundary(
    piece: &Piece,
    tables: &[EdgeTable],
    sides: &[SideRef],
) -> (Vec<P2>, Vec<(usize, f64)>, HashMap<SegKey, Vec<u32>>) {
    let mut points: Vec<P2> = Vec::new();
    let mut at: Vec<(usize, f64)> = Vec::new();
    let mut pending: Vec<(SegKey, usize, usize, bool)> = Vec::new();
    for (e, t) in tables.iter().enumerate().take(piece.outline.len()) {
        let mut on_edge: Vec<Interval> = sides
            .iter()
            .filter(|s| s.side.edge == e)
            .map(|s| Interval {
                lo: s.side.from.min(s.side.to),
                hi: s.side.from.max(s.side.to),
                count: s.count,
                key: Some(s.key),
            })
            .collect();
        on_edge.sort_by(|a, b| a.lo.total_cmp(&b.lo));
        let mut intervals: Vec<Interval> = Vec::new();
        let mut cursor = 0.0;
        for iv in on_edge {
            let lo = iv.lo.max(cursor);
            if iv.hi <= lo + 1e-9 {
                continue; // überlappende Nahtabschnitte werden ignoriert
            }
            if lo > cursor + 1e-6 {
                intervals.push(Interval {
                    lo: cursor,
                    hi: lo,
                    count: 0,
                    key: None,
                });
            }
            cursor = iv.hi;
            intervals.push(Interval { lo, ..iv });
        }
        if cursor < 1.0 - 1e-6 {
            intervals.push(Interval {
                lo: cursor,
                hi: 1.0,
                count: 0,
                key: None,
            });
        }
        for iv in intervals {
            let count = if iv.count > 0 {
                iv.count
            } else {
                ((t.length * (iv.hi - iv.lo)) / piece.resolution)
                    .round()
                    .max(1.0) as usize
            };
            if let Some(key) = iv.key {
                let side = sides.iter().find(|s| s.key == key).unwrap().side;
                pending.push((key, points.len(), count, side.from > side.to));
            }
            for j in 0..count {
                let f = iv.lo + (iv.hi - iv.lo) * j as f64 / count as f64;
                points.push(point_at_fraction(t, f));
                at.push((e, f));
            }
        }
    }
    let mut side_indices = HashMap::new();
    for (key, start, count, reversed) in pending {
        let mut idx: Vec<u32> = (0..=count)
            .map(|j| ((start + j) % points.len()) as u32)
            .collect();
        if reversed {
            idx.reverse();
        }
        side_indices.insert(key, idx);
    }
    (points, at, side_indices)
}

/// Teilt `n` Abschnitte nach Länge auf die Teilstücke auf (jedes mindestens 1).
fn distribute(lengths: &[f64], n: usize) -> Vec<usize> {
    let total: f64 = lengths.iter().sum::<f64>().max(1e-9);
    let n = n.max(lengths.len());
    let exact: Vec<f64> = lengths.iter().map(|l| l / total * n as f64).collect();
    let mut c: Vec<usize> = exact.iter().map(|x| (x.floor() as usize).max(1)).collect();
    // Rest nach größtem Nachkommaanteil verteilen, Überschuss beim größten abziehen
    let mut order: Vec<usize> = (0..lengths.len()).collect();
    order.sort_by(|&a, &b| (exact[b] - exact[b].floor()).total_cmp(&(exact[a] - exact[a].floor())));
    let mut k = 0;
    while c.iter().sum::<usize>() < n {
        c[order[k % order.len()]] += 1;
        k += 1;
    }
    while c.iter().sum::<usize>() > n {
        let i = (0..c.len()).max_by_key(|&i| c[i]).unwrap();
        if c[i] <= 1 {
            break;
        }
        c[i] -= 1;
    }
    c
}

/// Punkte einer Nahtseite mit Parameter 0..1 entlang der ganzen Seite.
fn side_params(
    global: &HashMap<SegKey, Vec<u32>>,
    si: usize,
    b: bool,
    counts: &[usize],
    reverse: bool,
) -> Vec<(f64, u32)> {
    let n: usize = counts.iter().sum();
    let mut out = Vec::new();
    let mut acc = 0;
    for (k, &c) in counts.iter().enumerate() {
        if let Some(idx) = global.get(&(si, b, k)) {
            for (j, &v) in idx.iter().enumerate() {
                let t = (acc + j) as f64 / n as f64;
                out.push((if reverse { 1.0 - t } else { t }, v));
            }
        }
        acc += c;
    }
    out
}

fn nearest(list: &[(f64, u32)], t: f64) -> Option<u32> {
    list.iter()
        .min_by(|a, b| (a.0 - t).abs().total_cmp(&(b.0 - t).abs()))
        .map(|x| x.1)
}

pub fn build_garment_mesh(project: &Project) -> GarmentMesh {
    let original = project;
    let zipper_base = project.seams.len();
    let extended = with_zipper_seams(project);
    let project: &Project = &extended;
    let active = |id: &str| project.piece(id).is_some_and(|p| p.state.takes_part());
    let tables: HashMap<&str, Vec<EdgeTable>> = project
        .pieces
        .iter()
        .map(|pc| {
            (
                pc.id.as_str(),
                (0..pc.outline.len())
                    .map(|i| edge_table_default(&pc.outline, i))
                    .collect(),
            )
        })
        .collect();
    let seg_len = |side: &SeamSide| {
        tables
            .get(side.piece_id.as_str())
            .and_then(|t| t.get(side.edge))
            .map(|t| t.length * (side.to - side.from).abs())
            .unwrap_or(0.0)
    };
    // Abschnittszahl je Nahtabschnitt: beide Seiten zusammen haben N Abschnitte.
    let mut seg_counts: Vec<Option<(Vec<usize>, Vec<usize>)>> = Vec::new();
    for s in &project.seams {
        let usable = s.sides().all(|x| active(&x.piece_id)) && !s.a.is_empty() && !s.b.is_empty();
        if !usable {
            seg_counts.push(None);
            continue;
        }
        let la: Vec<f64> = s.a.iter().map(seg_len).collect();
        let lb: Vec<f64> = s.b.iter().map(seg_len).collect();
        let h = s
            .sides()
            .filter_map(|x| project.piece(&x.piece_id).map(|p| p.resolution))
            .fold(f64::INFINITY, f64::min);
        let n = (la.iter().sum::<f64>().max(lb.iter().sum()) / h)
            .round()
            .max(1.0) as usize;
        let n = n.max(s.a.len()).max(s.b.len());
        seg_counts.push(Some((distribute(&la, n), distribute(&lb, n))));
    }

    let mut mesh = GarmentMesh {
        rest2d: vec![],
        piece_of: vec![],
        triangles: vec![],
        pieces: vec![],
        seam_pairs: vec![],
        seam_of_pair: vec![],
        open_pairs: vec![],
        fold_edges: vec![],
    };
    let mut global_side: HashMap<SegKey, Vec<u32>> = HashMap::new();

    for (pi, pc) in project.pieces.iter().enumerate() {
        if !pc.state.takes_part() {
            continue;
        }
        let mut sides = Vec::new();
        for (si, s) in project.seams.iter().enumerate() {
            let Some((ca, cb)) = &seg_counts[si] else {
                continue;
            };
            for (b, list, counts) in [(false, &s.a, ca), (true, &s.b, cb)] {
                for (k, side) in list.iter().enumerate() {
                    if side.piece_id == pc.id {
                        sides.push(SideRef {
                            key: (si, b, k),
                            side,
                            count: counts[k],
                        });
                    }
                }
            }
        }
        let h = pc.resolution;
        let (points, boundary_at, side_indices) =
            sample_boundary(pc, &tables[pc.id.as_str()], &sides);
        let mut holes = Vec::new();
        let mut lines = Vec::new();
        let mut angles = Vec::new();
        let mut line_ids: Vec<Option<&str>> = Vec::new();
        for shape in &pc.internal_shapes {
            let poly = resample_closed(&outline_polygon(&shape.outline, 16), h);
            if poly.len() < 3 {
                continue;
            }
            if shape.hole {
                holes.push(poly);
            } else {
                let mut closed = poly.clone();
                closed.push(poly[0]);
                lines.push(closed);
                angles.push(None);
                line_ids.push(None);
            }
        }
        // Löcher aus dem Distressing: feiner abgetastet als das Netz, damit der
        // gerissene Rand seine Zacken behält
        for d in pc.distresses.iter().filter(|d| d.cuts_hole()) {
            let poly = d.outline((h * 0.5).clamp(1.5, 5.0));
            if poly.len() >= 3 {
                holes.push(poly);
            }
        }
        for line in &pc.internal_lines {
            if line.points.len() < 2 {
                continue;
            }
            lines.push(resample_polyline(&line.points, h));
            angles.push(Some(line.fold_angle as f32));
            line_ids.push(Some(&line.id));
        }
        let m = triangulate_with(&points, &holes, &lines, h);
        let v_start = mesh.rest2d.len() as u32;
        let t_start = mesh.triangles.len();
        for (idx, angle) in m.line_vertices.iter().zip(&angles) {
            if let Some(angle) = *angle {
                for w in idx.windows(2) {
                    mesh.fold_edges.push(FoldEdge {
                        edge: [w[0] + v_start, w[1] + v_start],
                        angle,
                    });
                }
            }
        }
        let piece_lines: Vec<(String, Vec<u32>)> = m
            .line_vertices
            .iter()
            .zip(&line_ids)
            .filter_map(|(idx, id)| {
                Some((
                    (*id)?.to_string(),
                    idx.iter().map(|i| i + v_start).collect(),
                ))
            })
            .collect();
        let m = m.mesh;
        mesh.rest2d.extend_from_slice(&m.points);
        mesh.piece_of
            .extend(std::iter::repeat_n(pi as u16, m.points.len()));
        mesh.triangles
            .extend(m.triangles.iter().map(|t| t.map(|i| i + v_start)));
        for (k, idx) in side_indices {
            global_side.insert(k, idx.iter().map(|i| i + v_start).collect());
        }
        mesh.pieces.push(PieceMeshInfo {
            piece_id: pc.id.clone(),
            piece_index: pi,
            vertex_start: v_start as usize,
            vertex_count: m.points.len(),
            tri_start: t_start,
            tri_count: m.triangles.len(),
            boundary: (0..m.boundary_count as u32).map(|i| i + v_start).collect(),
            boundary_at,
            lines: piece_lines,
        });
    }

    // Paare über den Parameter entlang der ganzen Seite: jeder Punkt der einen
    // Seite wird mit dem nächsten der anderen verbunden (M:N, auch ungleiche Längen).
    for (si, s) in project.seams.iter().enumerate() {
        let Some((ca, cb)) = &seg_counts[si] else {
            continue;
        };
        let a = side_params(&global_side, si, false, ca, false);
        let b = side_params(
            &global_side,
            si,
            true,
            cb,
            s.direction == SeamDirection::Opposite,
        );
        if a.is_empty() || b.is_empty() {
            continue;
        }
        // Länge der Seite a in der Ruhelage (mm)
        let side_len: f64 = a
            .windows(2)
            .map(|w| {
                let (p, q) = (mesh.rest2d[w[0].1 as usize], mesh.rest2d[w[1].1 as usize]);
                (p[0] - q[0]).hypot(p[1] - q[1])
            })
            .sum();
        let mut pairs: Vec<([u32; 2], f64)> = Vec::new();
        for &(t, v) in &a {
            if let Some(w) = nearest(&b, t) {
                pairs.push(([v, w], t));
            }
        }
        for &(t, w) in &b {
            if let Some(v) = nearest(&a, t) {
                pairs.push(([v, w], t));
            }
        }
        // Reißverschluss: nur der geschlossene Teil verbindet
        let zipper = (si >= zipper_base).then(|| &original.trims.zippers[si - zipper_base]);
        let closed = zipper.map(|z| z.closed);
        let mut seen = std::collections::HashSet::new();
        for (p, t) in pairs {
            if closed.is_some_and(|c| c <= 0.0 || t > c + 1e-9) {
                if let Some(z) = zipper
                    && p[0] != p[1]
                    && seen.insert(p)
                {
                    // über dem Schieber laufen die Kanten im V auseinander
                    let above = (t - z.closed.max(0.0)) * side_len;
                    let gap = z.width + 2.0 + (OPEN_SPREAD * above).min(OPEN_SPREAD_MAX);
                    mesh.open_pairs.push((p, gap));
                }
                continue;
            }
            if p[0] != p[1] && seen.insert(p) {
                mesh.seam_pairs.push(p);
                mesh.seam_of_pair.push(si);
            }
        }
    }
    // Zugeknöpft: Knopf und Mitte des Knopflochs werden verbunden
    for h in &original.trims.buttonholes {
        let Some(b) = h.button.as_ref().and_then(|b| original.trims.button(b)) else {
            continue;
        };
        if let (Some(v), Some(w)) = (
            mesh.nearest_vertex(&b.piece_id, b.at),
            mesh.nearest_vertex(&h.piece_id, h.at),
        ) && v != w
        {
            mesh.seam_pairs.push([v, w]);
            mesh.seam_of_pair.push(BUTTON_PAIR);
        }
    }
    mesh
}
