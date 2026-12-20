//! Auto-Anpassung: misst, wie stark jedes Schnittteil auf der Figur in seinen
//! 2D-Richtungen gedehnt ist, und schlägt Streckungen des Schnitts vor, die diese
//! Spannung bis auf eine kleine Restdehnung (Tragezugabe) wegnehmen. Zu weite Teile werden
//! nicht verkleinert: Stauchung verschwindet in Falten und lässt sich nicht verlässlich messen.

use gs_mesh::GarmentMesh;

/// Gemessene Dehnung eines Teils und vorgeschlagene Streckung.
#[derive(Clone, Debug, PartialEq)]
pub struct PieceFit {
    pub piece_index: usize,
    pub piece_id: String,
    /// Dehnung (1 = ungedehnt) längs 2D-x und 2D-y, die drei Viertel der Fläche nicht
    /// überschreiten (flächengewichtetes 75. Perzentil; so zählt die enge Stelle, ohne
    /// dass einzelne Spitzen an Nähten den Schnitt aufblähen)
    pub stretch: [f64; 2],
    /// vorgeschlagene Streckung des Schnitts längs 2D-x und 2D-y (≥ 1)
    pub scale: [f64; 2],
}

/// Restdehnung, die bleiben darf (Stoff liegt leicht gespannt an), als Anteil.
pub const FIT_COMFORT: f64 = 0.02;
/// Anteil der Fläche, dessen Dehnung maßgeblich ist.
pub const FIT_PERCENTILE: f64 = 0.75;
/// Größte Streckung je Durchgang.
pub const FIT_MAX_SCALE: f64 = 1.5;

/// Misst die Dehnung je Teil aus den Positionen `x` (m) und der 2D-Ruhelage (mm).
/// `degree` (0 … 1) bestimmt, wie weit die Streckung die Spannung abbaut.
pub fn fit_pieces(mesh: &GarmentMesh, x: &[[f32; 4]], degree: f64) -> Vec<PieceFit> {
    let degree = degree.clamp(0.0, 1.0);
    mesh.pieces
        .iter()
        .map(|info| {
            let tris = &mesh.triangles[info.tri_start..info.tri_start + info.tri_count];
            let mut samples: [Vec<(f64, f64)>; 2] = [Vec::new(), Vec::new()];
            for t in tris {
                let [a, b, c] = t.map(|i| i as usize);
                if a >= x.len() || b >= x.len() || c >= x.len() {
                    continue;
                }
                let r = |i: usize| mesh.rest2d[i];
                let (u1, u2) = (
                    [r(b)[0] - r(a)[0], r(b)[1] - r(a)[1]],
                    [r(c)[0] - r(a)[0], r(c)[1] - r(a)[1]],
                );
                let det = u1[0] * u2[1] - u2[0] * u1[1];
                if det.abs() < 1e-9 {
                    continue;
                }
                let p = |i: usize| [x[i][0] as f64, x[i][1] as f64, x[i][2] as f64];
                let (pa, pb, pc) = (p(a), p(b), p(c));
                // Kanten im Raum in mm
                let e1: [f64; 3] = std::array::from_fn(|k| (pb[k] - pa[k]) * 1000.0);
                let e2: [f64; 3] = std::array::from_fn(|k| (pc[k] - pa[k]) * 1000.0);
                // F = [e1 e2] · inv([u1 u2]); Spalte 0 = Bild von 2D-x, Spalte 1 = von 2D-y
                let inv = [[u2[1] / det, -u2[0] / det], [-u1[1] / det, u1[0] / det]];
                let col = |j: usize| -> f64 {
                    let v: [f64; 3] =
                        std::array::from_fn(|k| e1[k] * inv[0][j] + e2[k] * inv[1][j]);
                    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
                };
                let w = det.abs() * 0.5;
                // Stauchung zählt als ungedehnt (Falten)
                samples[0].push((col(0).max(1.0), w));
                samples[1].push((col(1).max(1.0), w));
            }
            let stretch = samples.map(|mut v| percentile(&mut v, FIT_PERCENTILE));
            let scale = stretch.map(|s| {
                let full = (s / (1.0 + FIT_COMFORT)).clamp(1.0, FIT_MAX_SCALE);
                1.0 + degree * (full - 1.0)
            });
            PieceFit {
                piece_index: info.piece_index,
                piece_id: info.piece_id.clone(),
                stretch,
                scale,
            }
        })
        .collect()
}

/// Flächengewichtetes Perzentil `q` von (Wert, Gewicht); 1 bei leerer Liste.
fn percentile(v: &mut [(f64, f64)], q: f64) -> f64 {
    let total: f64 = v.iter().map(|e| e.1).sum();
    if v.is_empty() || total <= 0.0 {
        return 1.0;
    }
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut acc = 0.0;
    for &(val, w) in v.iter() {
        acc += w;
        if acc >= q * total {
            return val;
        }
    }
    v[v.len() - 1].0
}
