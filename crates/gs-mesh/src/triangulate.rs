use gs_model::geometry::{P2, dist_to_polygon, point_in_polygon};
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};

/// Dreiecksnetz eines Polygons.
#[derive(Clone, Debug)]
pub struct Mesh2D {
    /// Punkte in mm
    pub points: Vec<P2>,
    /// Dreiecke gegen den Uhrzeigersinn
    pub triangles: Vec<[u32; 3]>,
    /// Anzahl Randpunkte; sie stehen am Anfang von `points` in Konturreihenfolge.
    pub boundary_count: usize,
}

fn tri_area(p: &[P2], t: [u32; 3]) -> f64 {
    let (a, b, c) = (p[t[0] as usize], p[t[1] as usize], p[t[2] as usize]);
    ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) / 2.0
}

/// Vernetzt ein Polygon gleichmäßig: Randpunkte werden übernommen, das Innere
/// mit einem Sechseckgitter der Weite `h` gefüllt, dann Delaunay mit erzwungenen
/// Randkanten und eine leichte Glättung.
pub fn triangulate_polygon(boundary: &[P2], h: f64) -> Mesh2D {
    triangulate_with(boundary, &[], &[], h).mesh
}

/// Ergebnis von [`triangulate_with`].
#[derive(Clone, Debug)]
pub struct Mesh2DWith {
    pub mesh: Mesh2D,
    /// Netzpunkte je Innenlinie, der Reihe nach
    pub line_vertices: Vec<Vec<u32>>,
}

/// Verteilt Punkte im Abstand von etwa `h` auf einer offenen Polylinie.
pub fn resample_polyline(line: &[P2], h: f64) -> Vec<P2> {
    let mut out = Vec::new();
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let n = (len / h).round().max(1.0) as usize;
        for k in 0..n {
            let t = k as f64 / n as f64;
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    if let Some(&last) = line.last() {
        out.push(last);
    }
    out
}

/// Verteilt Punkte im Abstand von etwa `h` auf einem geschlossenen Polygon.
pub fn resample_closed(poly: &[P2], h: f64) -> Vec<P2> {
    let mut closed = poly.to_vec();
    if let Some(&first) = poly.first() {
        closed.push(first);
    }
    let mut out = resample_polyline(&closed, h);
    out.pop();
    out
}

/// Wie [`triangulate_polygon`], zusätzlich mit Löchern (geschlossene Polygone,
/// werden ausgeschnitten) und Innenlinien (offene Polylinien, werden zu
/// erzwungenen Netzkanten). Löcher und Linien sollten schon mit etwa `h`
/// abgetastet sein; Linienpunkte nahe am Rand rasten auf Randpunkte ein.
pub fn triangulate_with(
    boundary: &[P2],
    holes: &[Vec<P2>],
    lines: &[Vec<P2>],
    h: f64,
) -> Mesh2DWith {
    let nb = boundary.len();
    let mut pts: Vec<P2> = boundary.to_vec();
    let mut hole_ranges = Vec::new();
    for hole in holes {
        let start = pts.len();
        pts.extend_from_slice(hole);
        hole_ranges.push((start, pts.len()));
    }
    // Linienpunkte: nahe vorhandene Punkte werden wiederverwendet
    let snap = 0.3 * h;
    let mut line_vertices = Vec::new();
    for line in lines {
        let mut idx: Vec<u32> = Vec::new();
        for &p in line {
            let near = pts
                .iter()
                .position(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < snap);
            let i = match near {
                Some(i) => i as u32,
                None => {
                    pts.push(p);
                    (pts.len() - 1) as u32
                }
            };
            if idx.last() != Some(&i) {
                idx.push(i);
            }
        }
        line_vertices.push(idx);
    }
    let fixed = pts.len();
    let in_hole = |p: P2| holes.iter().any(|hole| point_in_polygon(p, hole));
    let near_line = |p: P2| {
        lines.iter().any(|l| {
            l.windows(2)
                .any(|w| gs_model::geometry::dist_to_segment(p, w[0], w[1]) < 0.6 * h)
        })
    };
    let near_hole = |p: P2| holes.iter().any(|hole| dist_to_polygon(p, hole) < 0.6 * h);
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for p in boundary {
        min_x = min_x.min(p[0]);
        max_x = max_x.max(p[0]);
        min_y = min_y.min(p[1]);
        max_y = max_y.max(p[1]);
    }
    let dy = h * 3f64.sqrt() / 2.0;
    let mut row = 0;
    let mut y = min_y + dy * 0.5;
    while y < max_y {
        let shift = if row % 2 == 1 { h / 2.0 } else { 0.0 };
        let mut x = min_x + shift;
        while x < max_x {
            let p = [x, y];
            if point_in_polygon(p, boundary)
                && dist_to_polygon(p, boundary) > 0.6 * h
                && !in_hole(p)
                && !near_hole(p)
                && !near_line(p)
            {
                pts.push(p);
            }
            x += h;
        }
        y += dy;
        row += 1;
    }
    let mut cdt: ConstrainedDelaunayTriangulation<Point2<f64>> =
        ConstrainedDelaunayTriangulation::new();
    let mut handles = Vec::with_capacity(pts.len());
    for p in &pts {
        handles.push(cdt.insert(Point2::new(p[0], p[1])).expect("gültiger Punkt"));
    }
    let mut constrain = |i: usize, j: usize| {
        let (a, b) = (handles[i], handles[j]);
        if a != b && cdt.can_add_constraint(a, b) {
            cdt.add_constraint(a, b);
        }
    };
    for i in 0..nb {
        constrain(i, (i + 1) % nb);
    }
    for &(s0, s1) in &hole_ranges {
        for i in s0..s1 {
            constrain(i, if i + 1 == s1 { s0 } else { i + 1 });
        }
    }
    for idx in &line_vertices {
        for w in idx.windows(2) {
            constrain(w[0] as usize, w[1] as usize);
        }
    }
    // Index je Netzpunkt der Triangulierung
    let mut index_of = vec![u32::MAX; cdt.num_vertices()];
    for (i, h) in handles.iter().enumerate() {
        if index_of[h.index()] == u32::MAX {
            index_of[h.index()] = i as u32;
        }
    }

    let mut triangles = Vec::new();
    for face in cdt.inner_faces() {
        let v = face.vertices();
        let t = [
            index_of[v[0].fix().index()],
            index_of[v[1].fix().index()],
            index_of[v[2].fix().index()],
        ];
        if t.contains(&u32::MAX) {
            continue;
        }
        let c = [
            (pts[t[0] as usize][0] + pts[t[1] as usize][0] + pts[t[2] as usize][0]) / 3.0,
            (pts[t[0] as usize][1] + pts[t[1] as usize][1] + pts[t[2] as usize][1]) / 3.0,
        ];
        if !point_in_polygon(c, boundary) || in_hole(c) {
            continue;
        }
        let area = tri_area(&pts, t);
        if area.abs() < 1e-9 {
            continue;
        }
        triangles.push(if area > 0.0 { t } else { [t[0], t[2], t[1]] });
    }
    smooth(&mut pts, &triangles, fixed, 4);
    Mesh2DWith {
        mesh: Mesh2D {
            points: pts,
            triangles,
            boundary_count: nb,
        },
        line_vertices,
    }
}

/// Laplace-Glättung der Innenpunkte; ein Schritt, der ein Dreieck umklappen würde, wird verworfen.
fn smooth(p: &mut [P2], tris: &[[u32; 3]], fixed: usize, iterations: usize) {
    let n = p.len();
    let mut nbrs: Vec<Vec<u32>> = vec![Vec::new(); n];
    for t in tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            if !nbrs[a as usize].contains(&b) {
                nbrs[a as usize].push(b);
            }
            if !nbrs[b as usize].contains(&a) {
                nbrs[b as usize].push(a);
            }
        }
    }
    for _ in 0..iterations {
        let backup = p.to_vec();
        for v in fixed..n {
            let nb = &nbrs[v];
            if nb.is_empty() {
                continue;
            }
            let (mut sx, mut sy) = (0.0, 0.0);
            for &w in nb {
                sx += backup[w as usize][0];
                sy += backup[w as usize][1];
            }
            let k = nb.len() as f64;
            p[v] = [
                0.5 * backup[v][0] + 0.5 * sx / k,
                0.5 * backup[v][1] + 0.5 * sy / k,
            ];
        }
        if tris.iter().any(|&t| tri_area(p, t) <= 0.0) {
            p.copy_from_slice(&backup);
            return;
        }
    }
}
