//! Aus einer eingelesenen Schnitt-DXF (und ggf. Gradiertabelle) werden Teile
//! des Projekts: Nählinie als Kontur, Nahtzugaben je Kante aus dem Abstand zur
//! Schnittkante, Fadenlauf, Innenlinien, Ausschnitte und Gradierregeln je Punkt.
//!
//! Die dichten Polylinien der Datei werden auf wenige Punkte verdichtet: Ecken
//! bleiben Ecken, dazwischen glatte Punkte, solange die Kurve dadurch höchstens
//! 0,3 mm von der Vorlage abweicht; sonst bleibt jede nötige Stütze ein Eckpunkt.

use crate::dxf_read::{DxfPattern, DxfPiece};
use crate::rul::RuleTable;
use gs_model::geometry::{P2, dist, dist_to_polygon, signed_area};
use gs_model::{
    GradeSize, Grading, InternalLine, InternalShape, OutlinePoint, Piece, PieceState, Placement,
    PlacementSlot, Project,
};

/// Ergebnis eines Schnitt-Imports.
#[derive(Clone, Debug)]
pub struct PatternImport {
    pub pieces: Vec<Piece>,
    pub grading: Option<Grading>,
    /// Hinweise für die Person (was übernommen, was nicht).
    pub notes: Vec<String>,
}

/// Größte Abweichung (mm) der verdichteten Kontur von der Vorlage.
pub const MAX_DEVIATION: f64 = 0.3;

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn lerp(a: P2, b: P2, t: f64) -> P2 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// Doppelte Punkte entfernen (geschlossene Polylinie).
fn clean(poly: &[P2]) -> Vec<P2> {
    let mut out: Vec<P2> = Vec::with_capacity(poly.len());
    for p in poly {
        if out.last().is_none_or(|q| dist(*q, *p) > 0.01) {
            out.push(*p);
        }
    }
    while out.len() > 3 && dist(out[0], out[out.len() - 1]) <= 0.01 {
        out.pop();
    }
    out
}

/// Knickwinkel (Grad) an Punkt i einer geschlossenen Polylinie.
pub(crate) fn turn_angle(poly: &[P2], i: usize) -> f64 {
    let n = poly.len();
    let a = sub(poly[i], poly[(i + n - 1) % n]);
    let b = sub(poly[(i + 1) % n], poly[i]);
    let cross = a[0] * b[1] - a[1] * b[0];
    let dot = a[0] * b[0] + a[1] * b[1];
    cross.atan2(dot).abs().to_degrees()
}

/// Ecken: markierte Eckpunkte und Knicke über 30°.
fn corners(poly: &[P2], marks: &[P2]) -> Vec<usize> {
    let mut c: Vec<usize> = (0..poly.len())
        .filter(|&i| turn_angle(poly, i) > 30.0 || marks.iter().any(|m| dist(*m, poly[i]) < 0.05))
        .collect();
    if c.is_empty() {
        c.push(0);
    }
    c
}

fn dist_to_segment(p: P2, a: P2, b: P2) -> f64 {
    gs_model::geometry::dist_to_segment(p, a, b)
}

fn norm(v: P2) -> P2 {
    let l = v[0].hypot(v[1]);
    if l < 1e-12 {
        [0.0, 0.0]
    } else {
        [v[0] / l, v[1] / l]
    }
}

fn bez(c: &[P2; 4], t: f64) -> P2 {
    gs_model::geometry::bezier(c, t)
}

/// Richtung am Anfang eines Abschnitts: zum ersten Punkt, der mindestens 3 mm
/// (oder ein Viertel des Abschnitts) entfernt ist.
fn tangent(pts: &[P2]) -> P2 {
    // Parabel durch die ersten drei Punkte, wenn sie dicht liegen
    if pts.len() >= 3 {
        let (s1, s2) = (dist(pts[0], pts[1]), dist(pts[1], pts[2]));
        if s1 > 1e-9 && s2 > 1e-9 && s1 > 1.0 {
            let a = -(2.0 * s1 + s2) / (s1 * (s1 + s2));
            let b = (s1 + s2) / (s1 * s2);
            let c = -s1 / (s2 * (s1 + s2));
            return norm([
                a * pts[0][0] + b * pts[1][0] + c * pts[2][0],
                a * pts[0][1] + b * pts[1][1] + c * pts[2][1],
            ]);
        }
    }
    let total: f64 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
    let reach = (total * 0.1).clamp(0.5, 3.0);
    let q = pts
        .iter()
        .skip(1)
        .find(|q| dist(**q, pts[0]) >= reach)
        .unwrap_or(&pts[pts.len() - 1]);
    norm(sub(*q, pts[0]))
}

/// Größter Abstand der Punkte zur Kurve (Kurve fein abgetastet).
fn curve_error(pts: &[P2], c: &[P2; 4]) -> (f64, usize) {
    let poly: Vec<P2> = (0..=64).map(|k| bez(c, k as f64 / 64.0)).collect();
    let mut worst = (0.0, pts.len() / 2);
    for (i, p) in pts.iter().enumerate().take(pts.len() - 1).skip(1) {
        let d = poly
            .windows(2)
            .map(|w| dist_to_segment(*p, w[0], w[1]))
            .fold(f64::INFINITY, f64::min);
        if d > worst.0 {
            worst = (d, i);
        }
    }
    worst
}

/// Kubische Kurve durch `pts` mit vorgegebenen Richtungen an beiden Enden
/// (kleinste Quadrate über die Grifflängen, Parameter nach Bogenlänge).
fn fit_cubic(pts: &[P2], t0: P2, t1: P2) -> [P2; 4] {
    let mut u = vec![0.0];
    for w in pts.windows(2) {
        u.push(u[u.len() - 1] + dist(w[0], w[1]));
    }
    let total = u[u.len() - 1].max(1e-9);
    for x in &mut u {
        *x /= total;
    }
    let mut best = fit_cubic_at(pts, &u, t0, t1);
    let mut best_err = curve_error(pts, &best).0;
    for _ in 0..4 {
        // Newton-Schritt je Punkt: Parameter zum nächsten Kurvenpunkt schieben
        let c = best;
        for (x, p) in u.iter_mut().zip(pts).skip(1) {
            let t = *x;
            let m = 1.0 - t;
            let q = bez(&c, t);
            let d1 = [
                3.0 * (m * m * (c[1][0] - c[0][0])
                    + 2.0 * m * t * (c[2][0] - c[1][0])
                    + t * t * (c[3][0] - c[2][0])),
                3.0 * (m * m * (c[1][1] - c[0][1])
                    + 2.0 * m * t * (c[2][1] - c[1][1])
                    + t * t * (c[3][1] - c[2][1])),
            ];
            let d2 = [
                6.0 * (m * (c[2][0] - 2.0 * c[1][0] + c[0][0])
                    + t * (c[3][0] - 2.0 * c[2][0] + c[1][0])),
                6.0 * (m * (c[2][1] - 2.0 * c[1][1] + c[0][1])
                    + t * (c[3][1] - 2.0 * c[2][1] + c[1][1])),
            ];
            let r = sub(q, *p);
            let num = r[0] * d1[0] + r[1] * d1[1];
            let den = d1[0] * d1[0] + d1[1] * d1[1] + r[0] * d2[0] + r[1] * d2[1];
            if den.abs() > 1e-12 {
                *x = (t - num / den).clamp(0.0, 1.0);
            }
        }
        let c = fit_cubic_at(pts, &u, t0, t1);
        let e = curve_error(pts, &c).0;
        if e < best_err {
            best = c;
            best_err = e;
        } else {
            break;
        }
    }
    best
}

fn fit_cubic_at(pts: &[P2], u: &[f64], t0: P2, t1: P2) -> [P2; 4] {
    let (p0, p3) = (pts[0], pts[pts.len() - 1]);
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (p, &t) in pts.iter().zip(u) {
        let m = 1.0 - t;
        let b1 = 3.0 * m * m * t;
        let b2 = 3.0 * m * t * t;
        let a1 = [t0[0] * b1, t0[1] * b1];
        let a2 = [t1[0] * b2, t1[1] * b2];
        let base = bez(&[p0, p0, p3, p3], t);
        let r = sub(*p, base);
        c00 += a1[0] * a1[0] + a1[1] * a1[1];
        c01 += a1[0] * a2[0] + a1[1] * a2[1];
        c11 += a2[0] * a2[0] + a2[1] * a2[1];
        x0 += a1[0] * r[0] + a1[1] * r[1];
        x1 += a2[0] * r[0] + a2[1] * r[1];
    }
    let det = c00 * c11 - c01 * c01;
    let chord = dist(p0, p3);
    let (mut l0, mut l1) = if det.abs() > 1e-12 {
        ((x0 * c11 - x1 * c01) / det, (c00 * x1 - c01 * x0) / det)
    } else {
        (chord / 3.0, chord / 3.0)
    };
    if l0 < chord * 1e-3 || l1 < chord * 1e-3 || l0 > chord * 2.0 || l1 > chord * 2.0 {
        l0 = chord / 3.0;
        l1 = chord / 3.0;
    }
    [
        p0,
        [p0[0] + t0[0] * l0, p0[1] + t0[1] * l0],
        [p3[0] + t1[0] * l1, p3[1] + t1[1] * l1],
        p3,
    ]
}

/// Kurvenstücke eines Abschnitts: (Endindex im Abschnitt, Kontrollpunkte oder
/// gerade Strecke).
fn fit_run(
    pts: &[P2],
    t0: P2,
    t1: P2,
    tol: f64,
    out: &mut Vec<(usize, Option<[P2; 4]>)>,
    off: usize,
) {
    let n = pts.len();
    let straight = pts
        .iter()
        .all(|p| dist_to_segment(*p, pts[0], pts[n - 1]) <= tol * 0.5);
    if n <= 2 || straight {
        out.push((off + n - 1, None));
        return;
    }
    let c = fit_cubic(pts, t0, t1);
    let (err, at) = curve_error(pts, &c);
    if err <= tol || n < 4 {
        out.push((off + n - 1, Some(c)));
        return;
    }
    let at = at.clamp(1, n - 2);
    let tc = norm(sub(pts[at + 1], pts[at - 1]));
    fit_run(&pts[..=at], t0, [-tc[0], -tc[1]], tol, out, off);
    fit_run(&pts[at..], tc, t1, tol, out, off + at);
}

/// Kontur aus einer dichten Polylinie: Ecken bleiben Ecken, dazwischen
/// Bézierkurven mit Griffen. Ergebnis: Kontur und Index jedes Stützpunkts.
pub(crate) fn fit_outline(poly: &[P2], marks: &[P2]) -> (Vec<OutlinePoint>, Vec<usize>) {
    let n = poly.len();
    let c = corners(poly, marks);
    let tol = MAX_DEVIATION * 0.6;
    let mut outline: Vec<OutlinePoint> = Vec::new();
    let mut support: Vec<usize> = Vec::new();
    let mut corner_at: Vec<usize> = Vec::new();
    let mut pending: Vec<Option<P2>> = vec![None; c.len()];
    for k in 0..c.len() {
        let a = c[k];
        let b = c[(k + 1) % c.len()];
        let mut run = vec![poly[a]];
        let mut i = a;
        loop {
            i = (i + 1) % n;
            run.push(poly[i]);
            if i == b {
                break;
            }
        }
        let rev: Vec<P2> = run.iter().rev().copied().collect();
        let mut segs = Vec::new();
        fit_run(&run, tangent(&run), tangent(&rev), tol, &mut segs, 0);
        // Anfangspunkt (Ecke) und Zwischenpunkte
        corner_at.push(outline.len());
        outline.push(OutlinePoint::corner(poly[a][0], poly[a][1]));
        support.push(a);
        for (j, (end, ctrl)) in segs.iter().enumerate() {
            if let Some(cp) = ctrl {
                let last = outline.len() - 1;
                let s = &mut outline[last];
                s.handle_out = Some(sub(cp[1], cp[0]));
                if j + 1 < segs.len() {
                    let mut p = OutlinePoint::smooth(cp[3][0], cp[3][1]);
                    p.handle_in = Some(sub(cp[2], cp[3]));
                    outline.push(p);
                    support.push((a + end) % n);
                } else {
                    // Griff an der folgenden Ecke merken
                    pending[(k + 1) % c.len()] = Some(sub(cp[2], cp[3]));
                }
            } else if j + 1 < segs.len() {
                let q = run[*end];
                outline.push(OutlinePoint::smooth(q[0], q[1]));
                support.push((a + end) % n);
            }
        }
    }
    // vorgemerkte Eingangsgriffe auf die jeweils nächste Ecke legen
    for (k, h) in pending.iter().enumerate() {
        if h.is_some() {
            outline[corner_at[k]].handle_in = *h;
        }
    }
    // glatte Punkte mit nur einem Griff oder ohne Griffe: als Ecke führen,
    // damit die automatischen Tangenten die Kurve nicht verbiegen
    for p in &mut outline {
        if p.kind == gs_model::PointKind::Smooth
            && (p.handle_in.is_none() || p.handle_out.is_none())
        {
            p.kind = gs_model::PointKind::Corner;
        }
    }
    (outline, support)
}

/// Kumulierte Bogenlängen einer geschlossenen Polylinie (Länge n+1).
fn arc(poly: &[P2]) -> Vec<f64> {
    let mut l = vec![0.0];
    for i in 0..poly.len() {
        let d = dist(poly[i], poly[(i + 1) % poly.len()]);
        l.push(l[i] + d);
    }
    l
}

/// Punkt bei Bogenlänge s (geschlossen).
fn at_length(poly: &[P2], l: &[f64], s: f64) -> P2 {
    let total = l[l.len() - 1];
    let s = s.rem_euclid(total.max(1e-9));
    let k = l.partition_point(|&x| x <= s).clamp(1, poly.len()) - 1;
    let seg = (l[k + 1] - l[k]).max(1e-12);
    lerp(poly[k], poly[(k + 1) % poly.len()], (s - l[k]) / seg)
}

fn nearest_vertex(poly: &[P2], p: P2) -> usize {
    (0..poly.len())
        .min_by(|&a, &b| dist(poly[a], p).total_cmp(&dist(poly[b], p)))
        .unwrap_or(0)
}

/// Für jeden Punkt von `base` der entsprechende Punkt auf `other` (beide
/// gegen den Uhrzeigersinn): gleiche Punktzahl → Punkt für Punkt, sonst
/// abschnittsweise zwischen den Ecken nach Bogenlänge.
pub(crate) fn correspond(base: &[P2], other: &[P2]) -> Vec<P2> {
    let start = nearest_vertex(other, base[0]);
    let other: Vec<P2> = (0..other.len())
        .map(|k| other[(start + k) % other.len()])
        .collect();
    if other.len() == base.len() {
        return other;
    }
    let cb = corners(base, &[]);
    let co = corners(&other, &[]);
    let (lb, lo) = (arc(base), arc(&other));
    if cb.len() == co.len() && cb.len() > 1 && cb[0] == 0 && co[0] == 0 {
        let mut out = vec![[0.0; 2]; base.len()];
        for k in 0..cb.len() {
            let (b0, b1) = (
                cb[k],
                if k + 1 < cb.len() {
                    cb[k + 1]
                } else {
                    base.len()
                },
            );
            let (o0, o1) = (
                co[k],
                if k + 1 < co.len() {
                    co[k + 1]
                } else {
                    other.len()
                },
            );
            let (sb0, sb1) = (lb[b0], lb[b1]);
            let (so0, so1) = (lo[o0], lo[o1]);
            for (i, slot) in out.iter_mut().enumerate().take(b1).skip(b0) {
                let f = (lb[i] - sb0) / (sb1 - sb0).max(1e-9);
                *slot = at_length(&other, &lo, so0 + f * (so1 - so0));
            }
        }
        return out;
    }
    let (tb, to) = (lb[base.len()], lo[other.len()]);
    (0..base.len())
        .map(|i| at_length(&other, &lo, lb[i] / tb.max(1e-9) * to))
        .collect()
}

/// Polylinie einer Größe aus der Gradiertabelle: markierte Punkte verschieben
/// sich nach ihrer Regel, die übrigen nach Bogenlänge zwischen den Nachbarn.
fn graded_by_rules(
    cut: &[P2],
    marks: &[(P2, u32)],
    rul: &RuleTable,
    size: usize,
    reach: f64,
) -> Vec<P2> {
    let n = cut.len();
    let mut fixed: Vec<Option<P2>> = vec![None; n];
    for (p, r) in marks {
        let i = nearest_vertex(cut, *p);
        if dist(cut[i], *p) > reach {
            continue;
        }
        if let Some(d) = rul.rule(*r).and_then(|v| v.get(size)) {
            fixed[i] = Some(*d);
        }
    }
    let known: Vec<usize> = (0..n).filter(|&i| fixed[i].is_some()).collect();
    if known.is_empty() {
        return cut.to_vec();
    }
    let l = arc(cut);
    let total = l[n];
    let mut out = cut.to_vec();
    for i in 0..n {
        let d = match fixed[i] {
            Some(d) => d,
            None => {
                // vorheriger und nächster markierter Punkt (ringförmig)
                let next = known.iter().copied().find(|&k| k > i).unwrap_or(known[0]);
                let prev = known
                    .iter()
                    .copied()
                    .rev()
                    .find(|&k| k < i)
                    .unwrap_or(known[known.len() - 1]);
                let span = (l[next] - l[prev]).rem_euclid(total);
                let pos = (l[i] - l[prev]).rem_euclid(total);
                let t = if span > 1e-9 { pos / span } else { 0.0 };
                lerp(fixed[prev].unwrap(), fixed[next].unwrap(), t)
            }
        };
        out[i] = [cut[i][0] + d[0], cut[i][1] + d[1]];
    }
    out
}

pub(crate) fn slot_for(name: &str, sleeves: &mut usize) -> (PlacementSlot, PlacementSlot) {
    let n = name.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| n.contains(x));
    if has(&["sleeve", "ärmel", "aermel", "arm"]) {
        *sleeves += 1;
        if *sleeves % 2 == 1 {
            (PlacementSlot::ArmLeft, PlacementSlot::ArmLeft)
        } else {
            (PlacementSlot::ArmRight, PlacementSlot::ArmRight)
        }
    } else if has(&["back", "rück", "rueck", "hinten", "rücken"]) {
        (PlacementSlot::Back, PlacementSlot::Back)
    } else {
        (PlacementSlot::Front, PlacementSlot::Front)
    }
}

/// Fadenlauf-Winkel (Grad, 0 = senkrecht) aus einer Linie.
fn grain_angle(g: [P2; 2]) -> f64 {
    let mut d = sub(g[1], g[0]);
    if d[1] < 0.0 || (d[1] == 0.0 && d[0] > 0.0) {
        d = [-d[0], -d[1]];
    }
    let a = (-d[0]).atan2(d[1]).to_degrees();
    (a * 100.0).round() / 100.0
}

fn round(v: f64, step: f64) -> f64 {
    (v / step).round() * step
}

struct SizePlan {
    names: Vec<String>,
    base: usize,
}

fn size_plan(pat: &DxfPattern, rul: Option<&RuleTable>) -> SizePlan {
    if let Some(r) = rul.filter(|r| !r.sizes.is_empty()) {
        let base = r
            .sample_index()
            .or_else(|| {
                pat.sample_size
                    .as_ref()
                    .and_then(|s| r.sizes.iter().position(|n| n == s))
            })
            .unwrap_or(0);
        return SizePlan {
            names: r.sizes.clone(),
            base,
        };
    }
    let most = pat
        .pieces
        .iter()
        .max_by_key(|p| p.sizes.len())
        .map_or(1, |p| p.sizes.len());
    let named = pat
        .pieces
        .iter()
        .find(|p| p.sizes.len() == most && p.sizes.iter().all(|s| !s.size.is_empty()));
    let names: Vec<String> = match named {
        Some(p) => p.sizes.iter().map(|s| s.size.clone()).collect(),
        None => (1..=most).map(|k| k.to_string()).collect(),
    };
    let base = pat
        .sample_size
        .as_ref()
        .and_then(|s| names.iter().position(|n| n == s))
        .unwrap_or(if most > 1 && named.is_none() {
            most / 2
        } else {
            0
        });
    SizePlan { names, base }
}

/// Größen eines Teils in der Reihenfolge der Größenliste (None = fehlt).
fn piece_sizes<'a>(pc: &'a DxfPiece, plan: &SizePlan) -> Vec<Option<&'a crate::dxf_read::DxfSize>> {
    if pc.sizes.len() == 1 {
        let s = &pc.sizes[0];
        return plan
            .names
            .iter()
            .enumerate()
            .map(|(k, n)| ((s.size.is_empty() && k == plan.base) || &s.size == n).then_some(s))
            .collect();
    }
    if pc.sizes.iter().all(|s| !s.size.is_empty()) {
        return plan
            .names
            .iter()
            .map(|n| pc.sizes.iter().find(|s| &s.size == n))
            .collect();
    }
    if pc.sizes.len() == plan.names.len() {
        return pc.sizes.iter().map(Some).collect();
    }
    plan.names.iter().map(|_| None).collect()
}

fn convert_piece(
    pc: &DxfPiece,
    plan: &SizePlan,
    rul: Option<&RuleTable>,
    id: String,
    fabric_id: &str,
    sleeves: &mut usize,
    notes: &mut Vec<String>,
) -> Option<(Piece, Vec<(usize, Vec<P2>)>)> {
    let sizes = piece_sizes(pc, plan);
    let base = sizes
        .get(plan.base)
        .copied()
        .flatten()
        .or_else(|| pc.sizes.first())?;
    let cut = clean(&base.cut);
    let sew = base.sew.as_ref().map(|s| clean(s));
    let line = sew.clone().unwrap_or_else(|| cut.clone());
    if line.len() < 3 || signed_area(&line).abs() < 1.0 {
        notes.push(format!("{}: Kontur zu klein, übergangen", pc.name));
        return None;
    }
    let marks: Vec<P2> = if sew.is_some() {
        vec![]
    } else {
        pc.turn_points.clone()
    };
    let (mut outline, support) = fit_outline(&line, &marks);

    // Nahtzugabe je Kante: Abstand der Kantenmitte zur Schnittkante
    let mut allowance = 0.0;
    if sew.is_some() {
        let ls = arc(&line);
        let widths: Vec<f64> = (0..support.len())
            .map(|k| {
                let (a, b) = (support[k], support[(k + 1) % support.len()]);
                let (sa, mut sb) = (ls[a], ls[b]);
                if sb <= sa {
                    sb += ls[line.len()];
                }
                let m = at_length(&line, &ls, (sa + sb) / 2.0);
                round(dist_to_polygon(m, &cut), 0.5)
            })
            .collect();
        let mut sorted = widths.clone();
        sorted.sort_by(f64::total_cmp);
        allowance = sorted[sorted.len() / 2];
        for (p, w) in outline.iter_mut().zip(&widths) {
            if (w - allowance).abs() > 0.25 {
                p.allowance = Some(*w);
            }
        }
    }

    // Gradierung: Verschiebung je Stützpunkt, über alle Größen nach kleinsten
    // Quadraten auf eine Regel je Schritt gebracht.
    let use_sew = sew.is_some();
    let mut versions: Vec<(usize, Vec<P2>)> = Vec::new();
    for (k, s) in sizes.iter().enumerate() {
        if k == plan.base {
            continue;
        }
        match s {
            Some(s) if !std::ptr::eq(*s, base) => {
                let poly = match (&s.sew, use_sew) {
                    (Some(sw), true) => correspond(&line, &ccw_clean(sw)),
                    _ => {
                        // über die Schnittkante: Verschiebung des nächsten Schnittpunkts
                        let other = correspond(&cut, &ccw_clean(&s.cut));
                        line.iter()
                            .map(|p| {
                                let j = nearest_vertex(&cut, *p);
                                let d = sub(other[j], cut[j]);
                                [p[0] + d[0], p[1] + d[1]]
                            })
                            .collect()
                    }
                };
                versions.push((k, support.iter().map(|&i| sub(poly[i], line[i])).collect()));
            }
            _ => {
                if let Some(r) = rul
                    && !pc.rule_marks.is_empty()
                {
                    // Regeln direkt an der Nählinie, sonst über die Schnittkante
                    let on_line = line
                        .iter()
                        .filter(|q| pc.rule_marks.iter().any(|m| dist(m.0, **q) < 0.05))
                        .count();
                    let poly: Vec<P2> = if sew.is_some() && on_line >= 3 {
                        let other = graded_by_rules(&line, &pc.rule_marks, r, k, 0.05);
                        let base_d = graded_by_rules(&line, &pc.rule_marks, r, plan.base, 0.05);
                        line.iter()
                            .enumerate()
                            .map(|(j, p)| {
                                let d = sub(other[j], base_d[j]);
                                [p[0] + d[0], p[1] + d[1]]
                            })
                            .collect()
                    } else {
                        let other = graded_by_rules(&cut, &pc.rule_marks, r, k, 1.0);
                        let base_d = graded_by_rules(&cut, &pc.rule_marks, r, plan.base, 1.0);
                        line.iter()
                            .map(|p| {
                                let j = nearest_vertex(&cut, *p);
                                let d = sub(other[j], base_d[j]);
                                [p[0] + d[0], p[1] + d[1]]
                            })
                            .collect()
                    };
                    versions.push((k, support.iter().map(|&i| sub(poly[i], line[i])).collect()));
                }
            }
        }
    }
    // In Teilkoordinaten: Mitte unten im Ursprung
    let b = gs_model::geometry::bounds(&line);
    let o = [(b.min_x + b.max_x) / 2.0, b.min_y];
    let local = |p: P2| [round(p[0] - o[0], 0.001), round(p[1] - o[1], 0.001)];
    for p in &mut outline {
        let q = local([p.x, p.y]);
        p.x = q[0];
        p.y = q[1];
    }
    let h = b.max_y - b.min_y;
    let (slot, _) = slot_for(&pc.name, sleeves);
    let internal_lines = pc
        .internal_lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.len() >= 2)
        .map(|(k, l)| InternalLine {
            id: format!("{id}-l{}", k + 1),
            points: l.iter().map(|p| local(*p)).collect(),
            fold_angle: 180.0,
        })
        .collect();
    let internal_shapes = pc
        .cutouts
        .iter()
        .enumerate()
        .map(|(k, c)| {
            let c: Vec<P2> = clean(c).into_iter().map(local).collect();
            let (o, _) = fit_outline(&c, &[]);
            InternalShape {
                id: format!("{id}-s{}", k + 1),
                outline: o,
                hole: true,
            }
        })
        .collect();
    if pc.mirror.is_some() {
        notes.push(format!(
            "{}: Spiegelachse (Stoffbruch) – als halbes Teil übernommen",
            pc.name
        ));
    }
    if pc.quantity > 1 {
        notes.push(format!(
            "{}: Anzahl {} – weitere Teile per Spiegeln anlegen",
            pc.name, pc.quantity
        ));
    }
    let piece = Piece {
        id: id.clone(),
        name: pc.name.clone(),
        outline,
        grain: pc.grain.map_or(0.0, grain_angle),
        fabric_id: fabric_id.to_string(),
        resolution: gs_model::presets::DEFAULT_RESOLUTION,
        placement: Placement {
            slot,
            offset: [0.0, -round(h * 0.87, 1.0)],
            distance: 0.0,
        },
        sheet: Some([round(o[0], 0.001), round(o[1], 0.001)]),
        internal_lines,
        internal_shapes,
        state: PieceState::Active,
        seam_allowance: allowance,
        elastics: vec![],
        interfacings: vec![],
        steams: vec![],
        distresses: Vec::new(),
        filling: None,
        uv: None,
        layer: 0,
    };
    Some((piece, versions))
}

/// Schrittweite jeder Größe aus den Verschiebungen aller Teile: Bezug ist die
/// Nachbargröße der Grundgröße (Schritt ±1), jede andere Größe wird auf sie
/// projiziert. So kommen ungleiche Sprünge (etwa 1,5 Schritte) heraus.
fn estimate_steps(all: &[Vec<(usize, Vec<P2>)>], count: usize, base: usize) -> Vec<f64> {
    let mut steps: Vec<f64> = (0..count).map(|k| k as f64 - base as f64).collect();
    let reference = if base + 1 < count {
        base + 1
    } else {
        base.wrapping_sub(1)
    };
    if reference >= count {
        return steps;
    }
    let sign = steps[reference];
    let get =
        |vs: &Vec<(usize, Vec<P2>)>, k: usize| vs.iter().find(|v| v.0 == k).map(|v| v.1.clone());
    for k in 0..count {
        if k == base || k == reference {
            continue;
        }
        let (mut dot, mut rr) = (0.0, 0.0);
        for vs in all {
            if let (Some(a), Some(r)) = (get(vs, k), get(vs, reference)) {
                for (d, e) in a.iter().zip(&r) {
                    dot += d[0] * e[0] + d[1] * e[1];
                    rr += e[0] * e[0] + e[1] * e[1];
                }
            }
        }
        if rr > 1e-6 {
            steps[k] = round(sign * dot / rr, 0.05);
        }
    }
    steps
}

/// Gradierregel je Punkt nach kleinsten Quadraten; gibt die größte Restabweichung zurück.
fn fit_grades(pc: &mut Piece, versions: &[(usize, Vec<P2>)], steps: &[f64]) -> f64 {
    let mut worst: f64 = 0.0;
    if versions.is_empty() {
        return 0.0;
    }
    for (i, p) in pc.outline.iter_mut().enumerate() {
        let (mut sx, mut sy, mut ss) = (0.0, 0.0, 0.0);
        for (k, d) in versions {
            let st = steps[*k];
            sx += st * d[i][0];
            sy += st * d[i][1];
            ss += st * st;
        }
        if ss < 1e-12 {
            continue;
        }
        let g = [round(sx / ss, 0.001), round(sy / ss, 0.001)];
        for (k, d) in versions {
            let st = steps[*k];
            worst = worst.max(dist(d[i], [g[0] * st, g[1] * st]));
        }
        if g != [0.0, 0.0] {
            p.grade = Some(g);
        }
    }
    worst
}

fn ccw_clean(p: &[P2]) -> Vec<P2> {
    let mut c = clean(p);
    if signed_area(&c) < 0.0 {
        c.reverse();
    }
    c
}

/// Wandelt einen eingelesenen Schnitt in Teile. `fabrics` dient zur Zuordnung
/// der Materialangabe; ohne Treffer bekommt jedes Teil `default_fabric`.
pub fn import_pattern(
    pat: &DxfPattern,
    rul: Option<&RuleTable>,
    fabrics: &[gs_model::Fabric],
    default_fabric: &str,
) -> PatternImport {
    let plan = size_plan(pat, rul);
    let mut notes = pat.warnings.clone();
    let mut pieces = Vec::new();
    let mut all_versions = Vec::new();
    let mut sleeves = 0;
    for (k, pc) in pat.pieces.iter().enumerate() {
        let fabric = fabrics
            .iter()
            .find(|f| {
                !pc.material.is_empty()
                    && (f.name.eq_ignore_ascii_case(&pc.material)
                        || f.id.eq_ignore_ascii_case(&pc.material))
            })
            .map_or(default_fabric, |f| f.id.as_str());
        if let Some(p) = convert_piece(
            pc,
            &plan,
            rul,
            format!("dxf{}", k + 1),
            fabric,
            &mut sleeves,
            &mut notes,
        ) {
            pieces.push(p.0);
            all_versions.push(p.1);
        }
    }
    let steps = estimate_steps(&all_versions, plan.names.len(), plan.base);
    for (pc, v) in pieces.iter_mut().zip(&all_versions) {
        let worst = fit_grades(pc, v, &steps);
        if worst > 1.0 {
            notes.push(format!(
                "{}: Größensprünge nicht gleichförmig, Abweichung bis {worst:.1} mm",
                pc.name
            ));
        }
    }
    let graded = pieces
        .iter()
        .any(|p| p.outline.iter().any(|q| q.grade.is_some()));
    let grading = (plan.names.len() > 1 && graded).then(|| Grading {
        sizes: plan
            .names
            .iter()
            .enumerate()
            .map(|(k, n)| GradeSize {
                name: n.clone(),
                step: steps[k],
            })
            .collect(),
        base: plan.base,
        active: plan.base,
    });
    PatternImport {
        pieces,
        grading,
        notes,
    }
}

/// Neues Projekt aus einem Schnitt (Stoffe und Einstellungen der leeren Vorlage).
pub fn project_from_pattern(
    pat: &DxfPattern,
    rul: Option<&RuleTable>,
    name: &str,
) -> (Project, Vec<String>) {
    let mut p = gs_model::presets::empty_project();
    p.name = if pat.style.is_empty() {
        name.to_string()
    } else {
        pat.style.clone()
    };
    let imp = import_pattern(pat, rul, &p.fabrics, "jersey");
    p.pieces = imp.pieces;
    p.grading = imp.grading;
    (p, imp.notes)
}
