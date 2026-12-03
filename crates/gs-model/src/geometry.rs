//! Geometrie der Schnittkontur: Bézierkanten, Abtastung nach Bogenlänge, Treffertests.

use crate::types::{OutlinePoint, PointKind, Vec2};

pub type P2 = [f64; 2];

/// Kontrollpunkte (kubische Bézierkurve) der Konturkante `i`.
pub fn edge_control_points(outline: &[OutlinePoint], i: usize) -> [P2; 4] {
    let n = outline.len();
    let a = &outline[i % n];
    let b = &outline[(i + 1) % n];
    let prev = &outline[(i + n - 1) % n];
    let next = &outline[(i + 2) % n];
    let p0 = [a.x, a.y];
    let p3 = [b.x, b.y];
    let p1 = if let Some(h) = a.handle_out {
        [a.x + h[0], a.y + h[1]]
    } else if a.kind == PointKind::Smooth {
        [a.x + (b.x - prev.x) / 6.0, a.y + (b.y - prev.y) / 6.0]
    } else {
        p0
    };
    let p2 = if let Some(h) = b.handle_in {
        [b.x + h[0], b.y + h[1]]
    } else if b.kind == PointKind::Smooth {
        [b.x - (next.x - a.x) / 6.0, b.y - (next.y - a.y) / 6.0]
    } else {
        p3
    };
    [p0, p1, p2, p3]
}

pub fn is_straight(c: &[P2; 4]) -> bool {
    c[1] == c[0] && c[2] == c[3]
}

pub fn bezier(c: &[P2; 4], t: f64) -> P2 {
    let u = 1.0 - t;
    let (a, b, d, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    [
        a * c[0][0] + b * c[1][0] + d * c[2][0] + e * c[3][0],
        a * c[0][1] + b * c[1][1] + d * c[2][1] + e * c[3][1],
    ]
}

/// Tabelle zur Abtastung einer Kante nach Bogenlänge.
#[derive(Clone, Debug)]
pub struct EdgeTable {
    pub points: Vec<P2>,
    /// kumulierte Länge je Tabellenpunkt
    pub lengths: Vec<f64>,
    pub length: f64,
}

pub fn edge_table(outline: &[OutlinePoint], i: usize, steps: usize) -> EdgeTable {
    let c = edge_control_points(outline, i);
    let k = if is_straight(&c) { 1 } else { steps };
    let mut points = Vec::with_capacity(k + 1);
    let mut lengths = Vec::with_capacity(k + 1);
    let mut len = 0.0;
    for s in 0..=k {
        let p = bezier(&c, s as f64 / k as f64);
        if s > 0 {
            len += dist(p, points[s - 1]);
        }
        points.push(p);
        lengths.push(len);
    }
    EdgeTable {
        points,
        lengths,
        length: len,
    }
}

/// Standardauflösung der Kantentabellen.
pub fn edge_table_default(outline: &[OutlinePoint], i: usize) -> EdgeTable {
    edge_table(outline, i, 96)
}

/// Punkt bei Anteil `f` (0..1) der Bogenlänge.
pub fn point_at_fraction(t: &EdgeTable, f: f64) -> P2 {
    let target = f.clamp(0.0, 1.0) * t.length;
    let l = &t.lengths;
    let (mut lo, mut hi) = (0usize, l.len() - 1);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if l[mid] < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let seg = l[hi] - l[lo];
    let w = if seg > 0.0 {
        (target - l[lo]) / seg
    } else {
        0.0
    };
    let (a, b) = (t.points[lo], t.points[hi]);
    [a[0] + (b[0] - a[0]) * w, a[1] + (b[1] - a[1]) * w]
}

pub fn edge_length(outline: &[OutlinePoint], i: usize) -> f64 {
    edge_table_default(outline, i).length
}

/// Kontur als feines Polygon (für Zeichnen, Fläche, Treffertests).
pub fn outline_polygon(outline: &[OutlinePoint], steps: usize) -> Vec<P2> {
    let mut out = Vec::new();
    for i in 0..outline.len() {
        let c = edge_control_points(outline, i);
        let k = if is_straight(&c) { 1 } else { steps };
        for s in 0..k {
            out.push(bezier(&c, s as f64 / k as f64));
        }
    }
    out
}

pub fn dist(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub fn signed_area(poly: &[Vec2]) -> f64 {
    let n = poly.len();
    let mut a = 0.0;
    for i in 0..n {
        let j = (i + n - 1) % n;
        a += poly[j][0] * poly[i][1] - poly[i][0] * poly[j][1];
    }
    a / 2.0
}

pub fn point_in_polygon(p: Vec2, poly: &[Vec2]) -> bool {
    let n = poly.len();
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi, xj, yj) = (poly[i][0], poly[i][1], poly[j][0], poly[j][1]);
        if (yi > p[1]) != (yj > p[1]) && p[0] < (xj - xi) * (p[1] - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

pub fn dist_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2
    } else {
        0.0
    }
    .clamp(0.0, 1.0);
    (p[0] - (a[0] + t * dx)).hypot(p[1] - (a[1] + t * dy))
}

pub fn dist_to_polygon(p: Vec2, poly: &[Vec2]) -> f64 {
    let n = poly.len();
    (0..n)
        .map(|i| dist_to_segment(p, poly[(i + n - 1) % n], poly[i]))
        .fold(f64::INFINITY, f64::min)
}

/// Ergebnis von [`nearest_edge`].
#[derive(Clone, Copy, Debug)]
pub struct EdgeHit {
    pub edge: usize,
    /// Anteil entlang der Kante (0 bis 1, nach Bogenlänge)
    pub fraction: f64,
    pub dist: f64,
}

/// Nächste Kante zu einem Punkt.
pub fn nearest_edge(outline: &[OutlinePoint], p: Vec2) -> EdgeHit {
    let mut best = EdgeHit {
        edge: 0,
        fraction: 0.0,
        dist: f64::INFINITY,
    };
    for i in 0..outline.len() {
        let t = edge_table(outline, i, 48);
        for s in 1..t.points.len() {
            let (a, b) = (t.points[s - 1], t.points[s]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l2 = dx * dx + dy * dy;
            let u = if l2 > 0.0 {
                ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2
            } else {
                0.0
            }
            .clamp(0.0, 1.0);
            let d = (p[0] - (a[0] + u * dx)).hypot(p[1] - (a[1] + u * dy));
            if d < best.dist {
                let along = t.lengths[s - 1] + u * (t.lengths[s] - t.lengths[s - 1]);
                best = EdgeHit {
                    edge: i,
                    fraction: if t.length > 0.0 {
                        along / t.length
                    } else {
                        0.0
                    },
                    dist: d,
                };
            }
        }
    }
    best
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

pub fn bounds(poly: &[Vec2]) -> Bounds {
    let mut b = Bounds {
        min_x: f64::INFINITY,
        min_y: f64::INFINITY,
        max_x: f64::NEG_INFINITY,
        max_y: f64::NEG_INFINITY,
    };
    for p in poly {
        b.min_x = b.min_x.min(p[0]);
        b.max_x = b.max_x.max(p[0]);
        b.min_y = b.min_y.min(p[1]);
        b.max_y = b.max_y.max(p[1]);
    }
    b
}

/// Parameter t der Bézierkurve bei Anteil `f` der Bogenlänge (Tabelle gleichmäßig in t).
pub fn param_at_fraction(t: &EdgeTable, f: f64) -> f64 {
    let target = f.clamp(0.0, 1.0) * t.length;
    let l = &t.lengths;
    let k = l.len() - 1;
    if k == 0 || t.length <= 0.0 {
        return f.clamp(0.0, 1.0);
    }
    let mut lo = 0usize;
    let mut hi = k;
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if l[mid] < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let seg = l[hi] - l[lo];
    let w = if seg > 0.0 {
        (target - l[lo]) / seg
    } else {
        0.0
    };
    (lo as f64 + w) / k as f64
}

fn lerp(a: P2, b: P2, t: f64) -> P2 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// Teilt eine kubische Bézierkurve bei `t` (de Casteljau) in zwei Hälften.
pub fn split_bezier(c: &[P2; 4], t: f64) -> ([P2; 4], [P2; 4]) {
    let (p01, p12, p23) = (
        lerp(c[0], c[1], t),
        lerp(c[1], c[2], t),
        lerp(c[2], c[3], t),
    );
    let (p012, p123) = (lerp(p01, p12, t), lerp(p12, p23, t));
    let m = lerp(p012, p123, t);
    ([c[0], p01, p012, m], [m, p123, p23, c[3]])
}

/// Länge der ganzen Kontur (Nählinie) in mm.
pub fn perimeter(outline: &[OutlinePoint]) -> f64 {
    (0..outline.len()).map(|i| edge_length(outline, i)).sum()
}

/// Fläche der Kontur in mm².
pub fn area(outline: &[OutlinePoint]) -> f64 {
    signed_area(&outline_polygon(outline, 32)).abs()
}

fn normalize(v: P2) -> P2 {
    let l = v[0].hypot(v[1]);
    if l > 1e-12 {
        [v[0] / l, v[1] / l]
    } else {
        [0.0, 0.0]
    }
}

/// Schnittpunkt der Geraden a + s·da und b + t·db.
fn line_intersection(a: P2, da: P2, b: P2, db: P2) -> Option<P2> {
    let den = da[0] * db[1] - da[1] * db[0];
    if den.abs() < 1e-9 {
        return None;
    }
    let s = ((b[0] - a[0]) * db[1] - (b[1] - a[1]) * db[0]) / den;
    Some([a[0] + da[0] * s, a[1] + da[1] * s])
}

/// Schnittkante mit Nahtzugabe: die Nählinie (gegen den Uhrzeigersinn) um die
/// Zugabe der jeweiligen Kante nach außen versetzt. `widths[i]` gilt für Kante i.
/// Ecken werden spitz verlängert (höchstens um das Vierfache der Zugabe), sonst
/// abgeschrägt.
pub fn offset_outline(outline: &[OutlinePoint], widths: &[f64], steps: usize) -> Vec<P2> {
    let n = outline.len();
    if n < 3 {
        return vec![];
    }
    // jede Kante als versetzte Polylinie
    let mut edges: Vec<Vec<P2>> = Vec::with_capacity(n);
    for i in 0..n {
        let c = edge_control_points(outline, i);
        let k = if is_straight(&c) { 1 } else { steps };
        let pts: Vec<P2> = (0..=k).map(|s| bezier(&c, s as f64 / k as f64)).collect();
        let w = widths.get(i).copied().unwrap_or(0.0);
        let m = pts.len();
        let off: Vec<P2> = (0..m)
            .map(|s| {
                let d = if s == 0 {
                    sub2(pts[1], pts[0])
                } else if s == m - 1 {
                    sub2(pts[m - 1], pts[m - 2])
                } else {
                    sub2(pts[s + 1], pts[s - 1])
                };
                let nrm = normalize([d[1], -d[0]]);
                [pts[s][0] + nrm[0] * w, pts[s][1] + nrm[1] * w]
            })
            .collect();
        edges.push(off);
    }
    let mut out = Vec::new();
    for i in 0..n {
        let cur = &edges[i];
        let next = &edges[(i + 1) % n];
        // Innere Punkte der Kante; Anfang und Ende ersetzt die Ecke
        out.extend_from_slice(&cur[1..cur.len() - 1]);
        let a_end = cur[cur.len() - 1];
        let a_dir = sub2(a_end, cur[cur.len() - 2]);
        let b_start = next[0];
        let b_dir = sub2(next[1], next[0]);
        let corner = outline[(i + 1) % n].pos();
        let wmax = widths
            .get(i)
            .copied()
            .unwrap_or(0.0)
            .max(widths.get((i + 1) % n).copied().unwrap_or(0.0));
        match line_intersection(a_end, a_dir, b_start, b_dir) {
            Some(x) if dist(x, corner) <= 4.0 * wmax + 1e-9 => out.push(x),
            _ => {
                out.push(a_end);
                if dist(a_end, b_start) > 1e-9 {
                    out.push(b_start);
                }
            }
        }
    }
    out
}

fn sub2(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

/// Schnittkante eines Teils mit seinen Nahtzugaben.
pub fn allowance_outline(outline: &[OutlinePoint], default: f64) -> Vec<P2> {
    let widths: Vec<f64> = outline
        .iter()
        .map(|p| p.allowance.unwrap_or(default).max(0.0))
        .collect();
    offset_outline(outline, &widths, 24)
}
