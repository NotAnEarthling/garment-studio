//! Eicht die Biegung der Bibliotheksstoffe am Fallversuch: sucht je Stoff den Faktor
//! auf alle Biegewerte, bei dem der Fallkoeffizient den Zielwert trifft.
//! `cargo run --release -p gs-sim --example eichen -- [id …]`

use gs_model::Fabric;
use gs_model::presets::{fabric_drape_target, fabrics};
use gs_sim::drape::run_drape_cpu;
use rayon::prelude::*;

fn scaled(f: &Fabric, s: f64) -> Fabric {
    let mut g = f.clone();
    g.bend_warp *= s;
    g.bend_weft *= s;
    g.bend_bias_right = g.bend_bias_right.map(|v| v * s);
    g.bend_bias_left = g.bend_bias_left.map(|v| v * s);
    g
}

fn main() {
    let ids: Vec<String> = std::env::args().skip(1).collect();
    let lib: Vec<_> = fabrics()
        .into_iter()
        .filter(|f| ids.is_empty() || ids.contains(&f.id))
        .collect();
    let rows: Vec<_> = lib
        .par_iter()
        .map(|f| {
            let target = fabric_drape_target(&f.id).unwrap_or(0.5);
            let dc = |s: f64| run_drape_cpu(&scaled(f, s), 8.0, 4.0).coefficient as f64;
            // Sekantenverfahren auf ln(Faktor)
            let (mut a, mut fa) = (0.0f64, dc(1.0) - target);
            let mut best = (a, fa);
            if fa.abs() > 0.015 {
                let mut b: f64 = if fa > 0.0 { -0.5 } else { 0.5 };
                let mut fb = dc(b.exp()) - target;
                for _ in 0..4 {
                    if fb.abs() < best.1.abs() {
                        best = (b, fb);
                    }
                    if fb.abs() <= 0.015 || (fb - fa).abs() < 1e-6 {
                        break;
                    }
                    let c = (b - fb * (b - a) / (fb - fa)).clamp(b - 1.5, b + 1.5);
                    (a, fa) = (b, fb);
                    b = c;
                    fb = dc(b.exp()) - target;
                }
                if fb.abs() < best.1.abs() {
                    best = (b, fb);
                }
            }
            (f, target, best.0.exp(), best.1 + target)
        })
        .collect();
    for (f, target, s, got) in rows {
        let g = scaled(f, s);
        println!(
            "{:<15} Ziel {target:.2} erreicht {got:.2}  Faktor {s:.3}  bw {:.3} bf {:.3}",
            f.id, g.bend_warp, g.bend_weft
        );
    }
}
