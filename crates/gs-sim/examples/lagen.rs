//! Zwei T-Shirts übereinander (innen Gr. 38, außen gradiert), Nahtlücke und
//! Durchdrücken der inneren Lage über die Zeit:
//! `cargo run --release -p gs-sim --example lagen -- [äußere Größe] [Bilder] [Stoff] [äußere Lage]`
//!
//! Als Größe geht auch `x1.1`: dann ist das äußere Shirt wie früher das innere,
//! um 10 % hochskaliert (zum Vergleich).
//!
//! Drei Maße fürs Durchdrücken: „innen durch“ (nächste äußere Ecke, alt, zählt auch
//! Punkte unter Falten der äußeren Lage), „genau“ (nächstes äußeres Dreieck) und
//! „unter äußerem Stoff“ (zwischen innerem Punkt und Körper liegt äußerer Stoff; so
//! sieht man die innere Lage von außen). Mit `LAGEN_DETAIL=1` am Ende: wo genau.
use gs_avatar::Sdf;
use gs_avatar::human::{Figure, HumanParams, build_human};
use gs_sim::{CpuSolver, Solver, metrics, prepare_simulation};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let size = args.first().cloned().unwrap_or("44".into());
    let frames: usize = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(150);
    let stoff = args.get(2).cloned().unwrap_or("denim-light".into());
    let layer: u32 = args.get(3).and_then(|a| a.parse().ok()).unwrap_or(1);
    let p = match size.strip_prefix('x') {
        Some(f) => scaled(&stoff, f.parse().unwrap(), layer),
        None => gs_model::presets::layered_tshirts(&stoff, &size, layer),
    };
    let avatar = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let sdf = Sdf::for_avatar(&avatar);
    let prep = prepare_simulation(&p, &avatar);
    let outer: Vec<bool> = prep
        .mesh
        .piece_of
        .iter()
        .map(|&i| p.pieces[i as usize].layer > 0)
        .collect();
    let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
    for k in 0..frames / 10 {
        s.step(10, 1.0 / 60.0);
        let m = metrics(&prep.setup, s.x(), &sdf);
        let d = push_through(s.x(), &prep.mesh.triangles, &outer);
        let e = exact_through(s.x(), &prep.mesh.triangles, &outer);
        let u = under_list(s.x(), &prep.mesh.triangles, &outer, &sdf);
        println!(
            "Bild {:>3}: Naht max {:6.2} mm, mittel {:.3} mm; Dehnung mittel {:.2} %, max {:.0} %; in der Figur {}; innen durch {} von {} ({:.1} %), tiefste {:.1} mm; genau: {} von {} ({:.1} %), tiefste {:.1} mm; unter äußerem Stoff {} ({:.1} %)",
            (k + 1) * 10,
            m.seam_max * 1000.0,
            m.seam_mean * 1000.0,
            m.strain_mean * 100.0,
            m.strain_max * 100.0,
            m.inside,
            d.through,
            d.near,
            100.0 * d.through as f64 / d.near.max(1) as f64,
            d.depth * 1000.0,
            e.through,
            e.near,
            100.0 * e.through as f64 / e.near.max(1) as f64,
            e.depth * 1000.0,
            u.len(),
            100.0 * u.len() as f64 / d.near.max(1) as f64
        );
    }
    if std::env::var_os("LAGEN_DETAIL").is_some() {
        detail(s.x(), &prep.setup, &outer, &sdf);
    }
}

/// Wo drückt die innere Lage durch? Aufgeteilt nach Naht, Rand und Höhe.
fn detail(x: &[[f32; 4]], setup: &gs_sim::SimSetup, outer: &[bool], sdf: &Sdf) {
    let tris = &setup.triangles;
    let mut edge = std::collections::BTreeMap::<(u32, u32), u32>::new();
    for t in tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *edge.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let mut rim = vec![false; x.len()];
    for (&(a, b), &c) in &edge {
        if c == 1 {
            rim[a as usize] = true;
            rim[b as usize] = true;
        }
    }
    let seam: Vec<bool> = setup.self_col.info.iter().map(|i| i[3] > 0.0).collect();
    let d: Vec<_> = under_list(x, tris, outer, sdf);
    let mut cat = std::collections::BTreeMap::<String, (usize, f32)>::new();
    for &(i, j, h) in &d {
        let y = x[i][1];
        let key = format!(
            "innen {}{} / außen {}{} / Höhe {:.1}",
            if seam[i] { "Naht" } else { "-" },
            if rim[i] { "+Rand" } else { "" },
            if seam[j] { "Naht" } else { "-" },
            if rim[j] { "+Rand" } else { "" },
            (y * 10.0).floor() / 10.0
        );
        let e = cat.entry(key).or_default();
        e.0 += 1;
        e.1 = e.1.max(h);
    }
    // Wie viele Dreiecke fallen aus vollen Rasterzellen der Selbstkollision?
    let sc = &setup.self_col;
    let mut count = vec![0u32; sc.table as usize];
    for t in tris {
        let c = [0, 1, 2].map(|k| {
            ((x[t[0] as usize][k] + x[t[1] as usize][k] + x[t[2] as usize][k]) / 3.0 / sc.cell)
                .floor() as i32
        });
        count[gs_sim::selfcol::cell_hash(c, sc.table - 1) as usize] += 1;
    }
    let lost: u32 = count
        .iter()
        .map(|&c| c.saturating_sub(gs_sim::selfcol::SLOTS as u32))
        .sum();
    let maxc = count.iter().max().unwrap();
    println!(
        "Raster: Zelle {:.1} mm, {} Dreiecke, verloren {lost}, voll {} Zellen, max {maxc}",
        sc.cell * 1000.0,
        tris.len(),
        count
            .iter()
            .filter(|&&c| c as usize > gs_sim::selfcol::SLOTS)
            .count()
    );
    let mut spots = std::collections::BTreeMap::<[i32; 3], (usize, f32)>::new();
    for &(i, _, h) in &d {
        let k = [0, 1, 2].map(|c| (x[i][c] / 0.04).round() as i32);
        let e = spots.entry(k).or_default();
        e.0 += 1;
        e.1 = e.1.max(h);
    }
    for (k, (n, h)) in &spots {
        println!(
            "Stelle x {:+.2} y {:.2} z {:+.2}: {n} Punkte, bis {:.1} mm",
            k[0] as f32 * 0.04,
            k[1] as f32 * 0.04,
            k[2] as f32 * 0.04,
            h * 1000.0
        );
    }
    if let Some(&(i, _, h)) = d.iter().max_by(|a, b| a.2.total_cmp(&b.2)) {
        why(i, h, x, setup, outer, &seam);
    }
    for (k, (n, h)) in cat {
        println!("{k}: {n} Punkte, tiefste {:.1} mm", h * 1000.0);
    }
}

/// Das alte Vergleichsstück: äußeres Shirt = inneres × `f`.
fn scaled(stoff: &str, f: f64, layer: u32) -> gs_model::Project {
    let mut p = gs_model::presets::layered_tshirts(stoff, "38", layer);
    for pc in p.pieces.iter_mut().filter(|pc| pc.layer > 0) {
        for pt in &mut pc.outline {
            pt.x *= f;
            pt.y *= f;
            for h in [&mut pt.handle_in, &mut pt.handle_out]
                .into_iter()
                .flatten()
            {
                h[0] *= f;
                h[1] *= f;
            }
        }
    }
    p
}

struct PushThrough {
    /// Innere Punkte, die näher als 15 mm an der äußeren Lage liegen
    near: usize,
    /// davon auf der Außenseite der äußeren Lage
    through: usize,
    /// größter Abstand außerhalb (m)
    depth: f32,
}

/// Wie viele Punkte der inneren Lage liegen außerhalb der äußeren? Bezug ist der
/// nächste Punkt der äußeren Lage mit seiner (nach außen zeigenden) Normale.
fn push_through(x: &[[f32; 4]], tris: &[[u32; 3]], outer: &[bool]) -> PushThrough {
    let mut r = PushThrough {
        near: 0,
        through: 0,
        depth: 0.0,
    };
    let list = near_list(x, tris, outer);
    r.near = list.len();
    for (_, _, h) in list.into_iter().filter(|e| e.2 > 0.0) {
        r.through += 1;
        r.depth = r.depth.max(h);
    }
    r
}

/// Innere Punkte nahe der äußeren Lage: (innen, nächster äußerer, Abstand über dessen Normale).
fn near_list(x: &[[f32; 4]], tris: &[[u32; 3]], outer: &[bool]) -> Vec<(usize, usize, f32)> {
    let sub = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let mut n = vec![[0.0f32; 3]; x.len()];
    for t in tris.iter().filter(|t| outer[t[0] as usize]) {
        let (a, b, c) = (x[t[0] as usize], x[t[1] as usize], x[t[2] as usize]);
        let (u, v) = (sub(b, a), sub(c, a));
        let f = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        for &i in t {
            for k in 0..3 {
                n[i as usize][k] += f[k];
            }
        }
    }
    let outs: Vec<usize> = (0..x.len()).filter(|&i| outer[i]).collect();
    let mut r = Vec::new();
    for i in (0..x.len()).filter(|&i| !outer[i]) {
        let (mut best, mut bd) = (usize::MAX, 0.015f32 * 0.015);
        for &j in &outs {
            let d = sub(x[i], x[j]);
            let d2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            if d2 < bd {
                bd = d2;
                best = j;
            }
        }
        if best == usize::MAX {
            continue;
        }
        let nn = n[best];
        let len = (nn[0] * nn[0] + nn[1] * nn[1] + nn[2] * nn[2]).sqrt();
        if len == 0.0 {
            r.push((i, best, 0.0));
            continue;
        }
        let d = sub(x[i], x[best]);
        r.push((i, best, (d[0] * nn[0] + d[1] * nn[1] + d[2] * nn[2]) / len));
    }
    r
}

/// Genaueres Maß: nächster Punkt auf der äußeren Lage (Dreieck statt Ecke). Gezählt
/// wird nur, wenn dieser Punkt im Innern eines Dreiecks liegt (dort ist die Seite
/// eindeutig); durch heißt: auf der Seite der Normale.
fn exact_through(x: &[[f32; 4]], tris: &[[u32; 3]], outer: &[bool]) -> PushThrough {
    exact_list(x, tris, outer).iter().fold(
        PushThrough {
            near: 0,
            through: 0,
            depth: 0.0,
        },
        |mut r, &(_, _, h)| {
            r.near += 1;
            if h > 0.0 {
                r.through += 1;
                r.depth = r.depth.max(h);
            }
            r
        },
    )
}

/// (innerer Punkt, Abstand über der Normale) für alle eindeutigen Fälle bis 15 mm.
fn exact_list(x: &[[f32; 4]], tris: &[[u32; 3]], outer: &[bool]) -> Vec<(usize, usize, f32)> {
    use glam::Vec3;
    use rayon::prelude::*;
    let v = |i: u32| Vec3::from_slice(&x[i as usize]);
    let otris: Vec<([Vec3; 3], usize)> = tris
        .iter()
        .filter(|t| outer[t[0] as usize])
        .map(|t| ([v(t[0]), v(t[1]), v(t[2])], t[0] as usize))
        .collect();
    let lim = 0.015f32;
    (0..x.len())
        .into_par_iter()
        .filter(|&i| !outer[i])
        .filter_map(|i| {
            let p = Vec3::from_slice(&x[i]);
            let mut best: Option<(f32, f32, bool, usize)> = None; // (Abstand², Höhe, innen, Ecke)
            for ([a, b, c], j) in &otris {
                let lo = a.min(*b).min(*c) - Vec3::splat(lim);
                let hi = a.max(*b).max(*c) + Vec3::splat(lim);
                if p.cmplt(lo).any() || p.cmpgt(hi).any() {
                    continue;
                }
                let (q, interior) = closest_on_triangle(p, *a, *b, *c);
                let d2 = (p - q).length_squared();
                if d2 > lim * lim || best.is_some_and(|b| b.0 <= d2) {
                    continue;
                }
                let n = (*b - *a).cross(*c - *a).normalize_or_zero();
                best = Some((d2, (p - q).dot(n), interior, *j));
            }
            best.filter(|b| b.2).map(|b| (i, b.3, b.1))
        })
        .collect()
}

/// Nächster Punkt auf dem Dreieck und ob er im Innern liegt (nicht auf Kante/Ecke).
fn closest_on_triangle(
    p: glam::Vec3,
    a: glam::Vec3,
    b: glam::Vec3,
    c: glam::Vec3,
) -> (glam::Vec3, bool) {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, false);
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, false);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return (a + ab * (d1 / (d1 - d3)), false);
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, false);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return (a + ac * (d2 / (d2 - d6)), false);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return (b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6))), false);
    }
    let den = 1.0 / (va + vb + vc);
    (a + ab * (vb * den) + ac * (vc * den), true)
}

/// Warum bleibt der innere Punkt `i` durchgedrückt? Prüft die äußeren Dreiecke über ihm
/// und, für deren Ecken, die inneren Dreiecke unter ihnen (wie `tri_push`).
fn why(i: usize, h: f32, x: &[[f32; 4]], setup: &gs_sim::SimSetup, outer: &[bool], seam: &[bool]) {
    use glam::Vec3;
    let v = |k: u32| Vec3::from_slice(&x[k as usize]);
    let p = v(i as u32);
    println!(
        "tiefster Punkt {i} ({:.3} {:.3} {:.3}), {:.1} mm durch, Naht {}",
        p.x,
        p.y,
        p.z,
        h * 1000.0,
        seam[i]
    );
    let cell = setup.self_col.cell;
    let thick = setup.contact[i][0];
    let mut js = std::collections::BTreeSet::new();
    for t in &setup.triangles {
        if !outer[t[0] as usize] {
            continue;
        }
        let (a, b, c) = (v(t[0]), v(t[1]), v(t[2]));
        let (q, inside) = closest_on_triangle(p, a, b, c);
        if (p - q).length() < 0.02 && inside {
            let n = (b - a).cross(c - a).normalize();
            println!(
                "  außen {:?} Abstand {:.1} mm über Normale {:.1} mm, Naht {:?}",
                t,
                (p - q).length() * 1000.0,
                (p - q).dot(n) * 1000.0,
                t.map(|k| seam[k as usize])
            );
            js.extend(t.iter().copied());
        }
    }
    for j in js {
        let pj = v(j);
        let mut hits = Vec::new();
        for t in &setup.triangles {
            if outer[t[0] as usize] {
                continue;
            }
            let (a, b, c) = (v(t[0]), v(t[1]), v(t[2]));
            let n = (b - a).cross(c - a).normalize();
            let d = (pj - a).dot(n);
            if d.abs() > cell {
                continue;
            }
            let q = pj - n * d;
            let (v0, v1, v2) = (b - a, c - a, q - a);
            let (d00, d01, d11, d20, d21) =
                (v0.dot(v0), v0.dot(v1), v1.dot(v1), v2.dot(v0), v2.dot(v1));
            let den = d00 * d11 - d01 * d01;
            let vv = (d11 * d20 - d01 * d21) / den;
            let ww = (d00 * d21 - d01 * d20) / den;
            let uu = 1.0 - vv - ww;
            if uu >= -0.02 && vv >= -0.02 && ww >= -0.02 {
                let skip = seam[j as usize] && t.iter().any(|&k| seam[k as usize]);
                hits.push(format!(
                    "{:.1}{}{}",
                    d * 1000.0,
                    if skip { "N" } else { "" },
                    if thick - d > 0.0 { "!" } else { "" }
                ));
            }
        }
        println!(
            "  äußere Ecke {j} Naht {}: innere Dreiecke darunter (mm, N=Naht übersprungen, != schiebt) {:?}",
            seam[j as usize], hits
        );
    }
}

/// Innere Punkte, zwischen denen und dem Körper äußerer Stoff liegt (so sieht man sie
/// von außen): Strecke vom Punkt zum Körper (entlang des Abstandsfelds, höchstens
/// 60 mm) gegen die äußeren Dreiecke. Ergebnis (innen, Dreiecksecke, Abstand bis zum
/// Schnitt).
fn under_list(
    x: &[[f32; 4]],
    tris: &[[u32; 3]],
    outer: &[bool],
    sdf: &Sdf,
) -> Vec<(usize, usize, f32)> {
    use glam::Vec3;
    use rayon::prelude::*;
    let v = |i: u32| Vec3::from_slice(&x[i as usize]);
    let otris: Vec<([Vec3; 3], usize)> = tris
        .iter()
        .filter(|t| outer[t[0] as usize])
        .map(|t| ([v(t[0]), v(t[1]), v(t[2])], t[0] as usize))
        .collect();
    (0..x.len())
        .into_par_iter()
        .filter(|&i| !outer[i])
        .filter_map(|i| {
            let p = Vec3::from_slice(&x[i]);
            let len = sdf.value(p).clamp(0.0, 0.06);
            if len <= 0.0 {
                return None;
            }
            let dir = -sdf.gradient(p).normalize_or_zero();
            let q = p + dir * len;
            let (lo, hi) = (p.min(q), p.max(q));
            let mut first: Option<(f32, usize)> = None;
            for ([a, b, c], j) in &otris {
                if a.max(*b).max(*c).cmplt(lo).any() || a.min(*b).min(*c).cmpgt(hi).any() {
                    continue;
                }
                if let Some(t) = segment_hits(p, dir, len, *a, *b, *c)
                    && first.is_none_or(|f| t < f.0)
                {
                    first = Some((t, *j));
                }
            }
            first.map(|(t, j)| (i, j, t))
        })
        .collect()
}

/// Schnitt der Strecke `p + dir·t`, 0 < t < len, mit dem Dreieck (Möller–Trumbore).
fn segment_hits(
    p: glam::Vec3,
    dir: glam::Vec3,
    len: f32,
    a: glam::Vec3,
    b: glam::Vec3,
    c: glam::Vec3,
) -> Option<f32> {
    let (e1, e2) = (b - a, c - a);
    let h = dir.cross(e2);
    let det = e1.dot(h);
    if det.abs() < 1e-12 {
        return None;
    }
    let f = 1.0 / det;
    let s = p - a;
    let u = f * s.dot(h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let w = f * dir.dot(q);
    if w < 0.0 || u + w > 1.0 {
        return None;
    }
    let t = f * e2.dot(q);
    (t > 1e-5 && t < len).then_some(t)
}
