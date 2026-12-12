//! Selbstkollision: Punkt gegen Dreieck über ein Hash-Raster.
//!
//! Je Teilschritt wird jedes Dreieck in die Rasterzelle seines Schwerpunkts
//! eingetragen. Jeder Punkt prüft die Dreiecke der 27 Zellen um sich (die
//! Zelle ist so groß wie der Weg vom Schwerpunkt zur Dreiecksecke plus
//! Stoffdicke, damit kein berührendes Dreieck fehlt): Auf welcher Seite lag er im vorigen Teilschritt?
//! Ist er jetzt näher als die Stoffdicke oder schon durch, wird er auf diese
//! Seite zurückgeschoben (anteilig nach Masse, die Dreieckspunkte erledigen
//! ihren Teil über die Dreiecke der anderen Lage). Alle Punkte rechnen mit
//! derselben Ausgangslage (Jacobi), dadurch ist das Ergebnis unabhängig von
//! der Reihenfolge. Die GPU (selfcol.wgsl) rechnet dieselben Regeln.
//!
//! Liegen Punkt und Dreieck in verschiedenen Lagen (`Piece::layer`), entscheidet
//! nicht die vorige Seite, sondern die Lage: die höhere liegt außen, also auf der
//! Seite der Dreiecksnormale (die angelegten Teile sind so vernetzt, dass die
//! Normalen vom Körper weg zeigen, siehe Test `stoffnormalen_zeigen_nach_aussen`).
//! Die äußere Lage weicht allein aus, greift tiefer (bis eine Rasterzelle) und
//! rückt höchstens [`LAYER_STEP`] je Teilschritt, wobei die Verschiebung auch die
//! vorige Lage mitnimmt: verhakte Lagen lösen sich so ohne Schwung.
//!
//! Ausgenommen sind Paare, die im Schnitt nah beieinander liegen (gleiches
//! Teil, Abstand in der Ruhelage klein), und Punkte an Nähten gegen Dreiecke
//! an Nähten eines anderen Teils, weil sich dort die Teile berühren sollen. Das
//! gilt zwischen verschiedenen Lagen nur, bis die Nähte verschweißt sind: danach
//! hält die äußere Lage auch an den Nähten Abstand (sonst drückt die innere Lage in
//! der Achsel, wo Seiten- und Ärmelnaht zusammenkommen, durch die äußere).

use crate::setup::SimSetup;
use glam::Vec3;
use rayon::prelude::*;

/// Plätze je Rasterzelle.
pub const SLOTS: usize = 16;
/// Größte Verschiebung je Teilschritt, mit der verschiedene Lagen sortiert werden (m).
pub const LAYER_STEP: f32 = 0.0005;
/// Spielraum für die Bewegung in einem Teilschritt (m).
pub const MARGIN: f32 = 0.004;

/// Selbstkollision greift, sobald die Nähte zu 70 % zusammengezogen sind.
/// Vorher liegen die Teile weit auseinander, und nicht geschlossene Nähte
/// sollen durch andere Teile hindurchgreifen dürfen.
pub fn self_active(sew: f32) -> bool {
    sew <= 0.3
}

/// Hat das Projekt Teile in verschiedenen Lagen? Dann stoßen diese Lagen schon
/// während des Nähens aneinander, damit die obere außen bleibt.
pub fn has_layers(setup: &SimSetup) -> bool {
    let first = setup.contact.first().map_or(0.0, |c| c[3]);
    setup.contact.iter().any(|c| c[3] != first)
}

/// Raster und Ausnahmen für die Selbstkollision, aus der Ruhelage berechnet.
#[derive(Clone, Debug, Default)]
pub struct SelfSetup {
    /// je Punkt: Ruhelage x, y (m), Teil, Naht (1 = an einer Naht, 2 = an einer Naht
    /// zwischen verschiedenen Lagen, etwa Knopfleiste an Rückenteil und Ärmel)
    pub info: Vec<[f32; 4]>,
    /// Kantenlänge einer Rasterzelle (m)
    pub cell: f32,
    /// Zellen der Hash-Tabelle (Zweierpotenz)
    pub table: u32,
    /// Quadrat des Ruhelagen-Abstands, unter dem Paare im selben Teil nicht kollidieren (m²)
    pub skip2: f32,
}

#[inline]
pub fn cell_hash(c: [i32; 3], mask: u32) -> u32 {
    ((c[0] as u32).wrapping_mul(73_856_093)
        ^ (c[1] as u32).wrapping_mul(19_349_663)
        ^ (c[2] as u32).wrapping_mul(83_492_791))
        & mask
}

#[inline]
fn cell_of(p: Vec3, cell: f32) -> [i32; 3] {
    let q = (p / cell).floor();
    [q.x as i32, q.y as i32, q.z as i32]
}

/// Ausnahmen und Rastergröße aus Netz und Nähten.
pub fn self_setup(
    rest2d_mm: &[[f64; 2]],
    piece_of: &[u16],
    triangles: &[[u32; 3]],
    seam_vertices: &[u32],
    cross_layer: &[u32],
    thickness_max: f32,
) -> SelfSetup {
    let n = rest2d_mm.len();
    // Kantenlängen in der Ruhelage
    let mut edges: Vec<f32> = triangles
        .iter()
        .flat_map(|t| {
            (0..3).map(move |k| {
                let (a, b) = (rest2d_mm[t[k] as usize], rest2d_mm[t[(k + 1) % 3] as usize]);
                ((a[0] - b[0]).hypot(a[1] - b[1]) / 1000.0) as f32
            })
        })
        .collect();
    if edges.is_empty() {
        return SelfSetup::default();
    }
    edges.sort_by(f32::total_cmp);
    let median = edges[edges.len() / 2];
    let p95 = edges[edges.len() * 19 / 20];
    // Punkte an Nähten und ihre Nachbarn
    let mut seam = vec![false; n];
    for &v in seam_vertices {
        seam[v as usize] = true;
    }
    let mut near = seam.clone();
    for t in triangles {
        if t.iter().any(|&v| seam[v as usize]) {
            for &v in t {
                near[v as usize] = true;
            }
        }
    }
    // dasselbe für Nähte zwischen verschiedenen Lagen
    let mut cross = vec![false; n];
    for &v in cross_layer {
        cross[v as usize] = true;
    }
    let mut near_cross = cross.clone();
    for t in triangles {
        if t.iter().any(|&v| cross[v as usize]) {
            for &v in t {
                near_cross[v as usize] = true;
            }
        }
    }
    let info = (0..n)
        .map(|i| {
            [
                (rest2d_mm[i][0] / 1000.0) as f32,
                (rest2d_mm[i][1] / 1000.0) as f32,
                piece_of[i] as f32,
                if near_cross[i] {
                    2.0
                } else if near[i] {
                    1.0
                } else {
                    0.0
                },
            ]
        })
        .collect();
    let skip = 2.5 * median;
    SelfSetup {
        info,
        cell: 0.67 * p95 + thickness_max + MARGIN,
        table: (triangles.len() * 2).next_power_of_two().max(1024) as u32,
        skip2: skip * skip,
    }
}

/// Raster und Zwischenspeicher für den CPU-Solver.
pub struct SelfGrid {
    count: Vec<u32>,
    slots: Vec<u32>,
    out: Vec<[f32; 4]>,
}

impl SelfGrid {
    pub fn new(s: &SelfSetup, n: usize) -> Self {
        Self {
            count: vec![0; s.table as usize],
            slots: vec![0; s.table as usize * SLOTS],
            out: vec![[0.0; 4]; n],
        }
    }
}

/// Ein Durchgang Selbstkollision auf der CPU.
/// `layers_only`: nur Punkte und Dreiecke verschiedener Lagen (während des Nähens).
/// `seams_closed`: Nähte sind verschweißt; verschiedene Lagen stoßen sich dann auch
/// Naht gegen Naht.
///
/// Verschiebungen, die verschiedene Lagen sortieren, wandern auch in `prev`, damit sie
/// keine Geschwindigkeit erzeugen (sonst würde die äußere Lage weggeschleudert).
pub fn self_collide(
    setup: &SimSetup,
    grid: &mut SelfGrid,
    x: &mut [[f32; 4]],
    prev: &mut [[f32; 4]],
    layers_only: bool,
    seams_closed: bool,
) {
    let s = &setup.self_col;
    if s.cell <= 0.0 {
        return;
    }
    let mask = s.table - 1;
    let tris = &setup.triangles;
    grid.count.fill(0);
    for (t, tri) in tris.iter().enumerate() {
        let h = cell_hash(cell_of(centroid(x, tri), s.cell), mask) as usize;
        let k = grid.count[h] as usize;
        grid.count[h] += 1;
        if k < SLOTS {
            grid.slots[h * SLOTS + k] = t as u32;
        }
    }
    let (count, slots) = (&grid.count, &grid.slots);
    let xs: &[[f32; 4]] = x;
    let ps: &[[f32; 4]] = prev;
    let body = |(i, out): (usize, &mut [f32; 4])| {
        let (d, sort) = vertex_push(
            i,
            xs,
            ps,
            setup,
            count,
            slots,
            mask,
            layers_only,
            seams_closed,
        );
        *out = [xs[i][0] + d.x, xs[i][1] + d.y, xs[i][2] + d.z, sort];
    };
    if x.len() >= 2048 {
        grid.out.par_iter_mut().enumerate().for_each(body);
    } else {
        grid.out.iter_mut().enumerate().for_each(body);
    }
    for ((xi, pi), o) in x.iter_mut().zip(prev.iter_mut()).zip(&grid.out) {
        for k in 0..3 {
            pi[k] += (o[k] - xi[k]) * o[3];
        }
        xi[..3].copy_from_slice(&o[..3]);
    }
}

fn centroid(x: &[[f32; 4]], t: &[u32; 3]) -> Vec3 {
    (Vec3::from_slice(&x[t[0] as usize])
        + Vec3::from_slice(&x[t[1] as usize])
        + Vec3::from_slice(&x[t[2] as usize]))
        / 3.0
}

/// Verschiebung eines Punkts aus allen Dreiecken seiner Zelle und der Anteil davon,
/// der Lagen sortiert.
fn vertex_push(
    i: usize,
    x: &[[f32; 4]],
    prev: &[[f32; 4]],
    setup: &SimSetup,
    count: &[u32],
    slots: &[u32],
    mask: u32,
    layers_only: bool,
    seams_closed: bool,
) -> (Vec3, f32) {
    let s = &setup.self_col;
    let wi = x[i][3];
    if wi == 0.0 {
        return (Vec3::ZERO, 0.0);
    }
    let xi = Vec3::from_slice(&x[i]);
    let pi = Vec3::from_slice(&prev[i]);
    let home = cell_of(xi, s.cell);
    let mut sum = Vec3::ZERO;
    let mut hits = 0u32;
    let (mut all, mut sorted) = (0.0f32, 0.0f32);
    for n in 0..27 {
        let c = [
            home[0] + n % 3 - 1,
            home[1] + (n / 3) % 3 - 1,
            home[2] + n / 9 - 1,
        ];
        let h = cell_hash(c, mask) as usize;
        let used = (count[h] as usize).min(SLOTS);
        for k in 0..used {
            let t = setup.triangles[slots[h * SLOTS + k] as usize];
            if let Some((push, sort)) =
                tri_push(i, xi, pi, t, x, prev, setup, layers_only, seams_closed)
            {
                sum += push;
                hits += 1;
                let l = push.length();
                all += l;
                sorted += l * sort;
            }
        }
    }
    if hits == 0 {
        (Vec3::ZERO, 0.0)
    } else {
        (
            sum / hits as f32,
            if all > 0.0 { sorted / all } else { 0.0 },
        )
    }
}

/// Verschiebung von Punkt `i` durch Dreieck `t`, falls sie sich berühren, und der
/// Anteil davon, der verschiedene Lagen sortiert (0 bis 1).
fn tri_push(
    i: usize,
    xi: Vec3,
    pi: Vec3,
    t: [u32; 3],
    x: &[[f32; 4]],
    prev: &[[f32; 4]],
    setup: &SimSetup,
    layers_only: bool,
    seams_closed: bool,
) -> Option<(Vec3, f32)> {
    let s = &setup.self_col;
    let (my_layer, tri_layer) = (setup.contact[i][3], setup.contact[t[0] as usize][3]);
    if layers_only && my_layer == tri_layer {
        return None;
    }
    let me = s.info[i];
    let wi = x[i][3];
    let thick = setup.contact[i][0];
    let mu = setup.contact[i][1];
    if t.contains(&(i as u32)) {
        return None;
    }
    // Naht gegen Naht derselben Lage (auch innerhalb eines Teils, etwa die
    // Ärmelnaht). Verschiedene Lagen stoßen sich auch an den Nähten, sobald diese
    // verschweißt sind (vorher wandern die offenen Nahtkanten durch die andere Lage),
    // außer an Nähten, die die beiden Lagen miteinander verbinden: dort sollen sie sich
    // berühren (Knopfleiste in Lage 1 an Rückenteil und Ärmel in Lage 0).
    let joined = me[3] > 1.5 || t.iter().any(|&v| s.info[v as usize][3] > 1.5);
    if (my_layer == tri_layer || !seams_closed || joined)
        && me[3] > 0.0
        && t.iter().any(|&v| s.info[v as usize][3] > 0.0)
    {
        return None;
    }
    let (layer_i, layer_t) = (my_layer, tri_layer);
    // gleiches Teil: nur Punkte, die im Schnitt weit auseinander liegen
    if s.info[t[0] as usize][2] == me[2]
        && t.iter().any(|&v| {
            let o = s.info[v as usize];
            let (dx, dy) = (o[0] - me[0], o[1] - me[1]);
            dx * dx + dy * dy < s.skip2
        })
    {
        return None;
    }
    let a = Vec3::from_slice(&x[t[0] as usize]);
    let b = Vec3::from_slice(&x[t[1] as usize]);
    let c = Vec3::from_slice(&x[t[2] as usize]);
    let nrm = (b - a).cross(c - a);
    let len = nrm.length();
    if len < 1e-12 {
        return None;
    }
    let nrm = nrm / len;
    let d = (xi - a).dot(nrm);
    // äußere Lage gegen innere: sortiert, greift tief und schiebt allein
    let outer = layer_i > layer_t;
    let reach = if outer {
        s.cell.max(thick + MARGIN)
    } else {
        thick + MARGIN
    };
    if d.abs() > reach {
        return None;
    }
    // Lage in der Dreiecksebene (baryzentrisch)
    let q = xi - nrm * d;
    let bary = barycentric(q, a, b, c)?;
    // Seite im vorigen Teilschritt
    let (pa, pb, pc) = (
        Vec3::from_slice(&prev[t[0] as usize]),
        Vec3::from_slice(&prev[t[1] as usize]),
        Vec3::from_slice(&prev[t[2] as usize]),
    );
    let pn = (pb - pa).cross(pc - pa);
    let dp = (pi - pa).dot(pn);
    let side = if layer_i != layer_t {
        // höhere Lage außen, auf der Seite der Normale
        if layer_i > layer_t { 1.0 } else { -1.0 }
    } else if dp.abs() > 1e-12 {
        dp.signum()
    } else if d != 0.0 {
        d.signum()
    } else {
        1.0
    };
    let mut depth = thick - side * d;
    if depth <= 0.0 {
        return None;
    }
    if layer_i < layer_t && side * d < 0.0 {
        // innere Lage auf der falschen Seite: das löst die äußere
        return None;
    }
    let share = if outer {
        // verhakte Lagen schrittweise lösen
        depth = depth.min(LAYER_STEP);
        1.0
    } else {
        let wt = (x[t[0] as usize][3] + x[t[1] as usize][3] + x[t[2] as usize][3]) / 3.0;
        wi / (wi + wt)
    };
    let mut push = nrm * (side * depth);
    // Reibung zwischen den Lagen: Bewegung gegeneinander in der Ebene bremsen
    let moved_t = (a - pa) * bary[0] + (b - pb) * bary[1] + (c - pc) * bary[2];
    let rel = (xi - pi) - moved_t;
    let tang = rel - nrm * rel.dot(nrm);
    let tl = tang.length();
    if tl > 1e-12 {
        push -= tang * (mu * depth / tl).min(1.0);
    }
    // Anteil, der Lagen sortiert: was über das Zurückschieben der eigenen Bewegung in
    // diesem Teilschritt hinausgeht (das bremst wie ein normaler Kontakt)
    let sort = if outer {
        let inward = (-(xi - pi).dot(nrm) * side).max(0.0);
        ((depth - inward) / depth).max(0.0)
    } else {
        0.0
    };
    Some((push * share, sort))
}

/// Baryzentrische Koordinaten von `q` (in der Ebene) oder `None`, wenn außerhalb.
#[inline]
fn barycentric(q: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<[f32; 3]> {
    let (v0, v1, v2) = (b - a, c - a, q - a);
    let (d00, d01, d11) = (v0.dot(v0), v0.dot(v1), v1.dot(v1));
    let (d20, d21) = (v2.dot(v0), v2.dot(v1));
    let den = d00 * d11 - d01 * d01;
    if den.abs() < 1e-20 {
        return None;
    }
    let v = (d11 * d20 - d01 * d21) / den;
    let w = (d00 * d21 - d01 * d20) / den;
    let u = 1.0 - v - w;
    // kleine Toleranz, damit Punkte genau über Kanten und Ecken nicht durchrutschen
    const EPS: f32 = -0.02;
    (u >= EPS && v >= EPS && w >= EPS).then_some([u, v, w])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nahtpunkte zwischen verschiedenen Lagen (Knopfleiste an Rückenteil) sind
    /// gekennzeichnet, damit sich die Lagen dort berühren dürfen.
    #[test]
    fn naht_zwischen_lagen_ist_gekennzeichnet() {
        let p = gs_model::presets::shirt_project();
        let prep = crate::prepare_simulation(&p, &gs_avatar::build_mannequin());
        let info = &prep.setup.self_col.info;
        let layer = |v: u32| prep.setup.contact[v as usize][3];
        let pairs = prep.mesh.weld_pairs();
        let cross: Vec<&[u32; 2]> = pairs
            .iter()
            .filter(|[a, b]| layer(*a) != layer(*b))
            .collect();
        assert!(!cross.is_empty(), "Hemd hat Nähte zwischen den Lagen");
        assert!(
            cross
                .iter()
                .all(|[a, b]| info[*a as usize][3] == 2.0 && info[*b as usize][3] == 2.0)
        );
        // Nähte innerhalb einer Lage bleiben einfache Nahtpunkte
        let same = pairs
            .iter()
            .filter(|[a, b]| layer(*a) == layer(*b))
            .any(|[a, _]| info[*a as usize][3] == 1.0);
        assert!(same);
    }
}
