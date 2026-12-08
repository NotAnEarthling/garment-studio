//! Zwei T-Shirts übereinander (innen Gr. 38, außen gradiert), Nahtlücke und
//! Durchdrücken der inneren Lage über die Zeit:
//! `cargo run --release -p gs-sim --example lagen -- [äußere Größe] [Bilder] [Stoff] [äußere Lage]`
//!
//! Als Größe geht auch `x1.1`: dann ist das äußere Shirt wie früher das innere,
//! um 10 % hochskaliert (zum Vergleich).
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
        println!(
            "Bild {:>3}: Naht max {:6.2} mm, mittel {:.3} mm; Dehnung mittel {:.2} %, max {:.0} %; in der Figur {}; innen durch {} von {} ({:.1} %), tiefste {:.1} mm",
            (k + 1) * 10,
            m.seam_max * 1000.0,
            m.seam_mean * 1000.0,
            m.strain_mean * 100.0,
            m.strain_max * 100.0,
            m.inside,
            d.through,
            d.near,
            100.0 * d.through as f64 / d.near.max(1) as f64,
            d.depth * 1000.0
        );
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
    let mut r = PushThrough {
        near: 0,
        through: 0,
        depth: 0.0,
    };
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
        r.near += 1;
        let nn = n[best];
        let len = (nn[0] * nn[0] + nn[1] * nn[1] + nn[2] * nn[2]).sqrt();
        if len == 0.0 {
            continue;
        }
        let d = sub(x[i], x[best]);
        let h = (d[0] * nn[0] + d[1] * nn[1] + d[2] * nn[2]) / len;
        if h > 0.0 {
            r.through += 1;
            r.depth = r.depth.max(h);
        }
    }
    r
}
