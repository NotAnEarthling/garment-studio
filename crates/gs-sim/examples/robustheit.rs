//! Wie robust ist das Anziehen? Drapiert Vorlagen auf CPU- und GPU-Weg, auch mit
//! leicht verschobener Ausgangslage, und misst je Lauf: umgeklappte Dreiecke
//! (Stoff liegt verkehrt herum, also übereinandergeschoben oder gefaltet),
//! mittlere Dehnung, größten Nahtabstand, Punkte im Körper und den tiefsten Punkt.
//!
//! Aufruf: `robustheit [vorlagen,…] [versatz_mm,…] [cpu,gpu]`, z. B.
//! `robustheit hose 0,3,-3 cpu,gpu`.
use glam::Vec3;
use gs_avatar::Sdf;
use gs_avatar::human::{Figure, HumanParams, build_human};
use gs_model::presets;
use gs_sim::{CpuSolver, GpuContext, GpuSolver, Solver};

fn main() {
    let mut args = std::env::args().skip(1);
    let names = args
        .next()
        .unwrap_or_else(|| "hose,tshirt,hemd,rock".into());
    let shifts: Vec<f64> = args
        .next()
        .unwrap_or_else(|| "0".into())
        .split(',')
        .map(|s| s.parse().expect("Zahl"))
        .collect();
    let ways = args.next().unwrap_or_else(|| "cpu,gpu".into());
    let frames: usize = args.next().map_or(240, |s| s.parse().expect("Zahl"));
    let avatar = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let sdf = Sdf::for_avatar(&avatar);
    let ctx = ways
        .contains("gpu")
        .then(|| GpuContext::new_headless().expect("GPU"));
    println!(
        "{:8} {:>6} {:4} {:>11} {:>8} {:>9} {:>7} {:>7}",
        "Vorlage", "Versatz", "Weg", "umgeklappt", "Dehnung", "Naht max", "im Körper", "tiefst"
    );
    for name in names.split(',') {
        for &shift in &shifts {
            let mut project = match name {
                "hose" => presets::trousers_project(),
                "hemd" => presets::shirt_project(),
                "rock" => presets::skirt_project(),
                "hoodie" => presets::hoodie_project(),
                _ => presets::tshirt_project(),
            };
            for p in &mut project.pieces {
                p.placement.distance += shift;
            }
            let prep = gs_sim::prepare_simulation(&project, &avatar);
            for way in ways.split(',') {
                let mut solver: Box<dyn Solver> = if way == "gpu" {
                    Box::new(
                        GpuSolver::new(ctx.as_ref().unwrap(), prep.setup.clone(), &sdf)
                            .expect("GPU-Solver"),
                    )
                } else {
                    Box::new(CpuSolver::new(prep.setup.clone(), sdf.clone()))
                };
                solver.step(frames, 1.0 / 60.0);
                let x = solver.positions();
                let m = gs_sim::metrics(&prep.setup, &x, &sdf);
                let flipped = flipped_share(&prep, &x, &sdf);
                println!(
                    "{name:8} {shift:>6.1} {way:4} {:>10.2}% {:>7.2}% {:>7.1}mm {:>9} {:>6.3}m",
                    100.0 * flipped,
                    100.0 * m.strain_mean,
                    1000.0 * m.seam_max,
                    m.inside,
                    m.min_y
                );
            }
        }
    }
}

/// Anteil der Dreiecke nahe am Körper (unter 6 cm), deren Normale anders herum
/// zum Körper zeigt als bei der Mehrheit ihres Teils.
fn flipped_share(prep: &gs_sim::Prepared, x: &[[f32; 4]], sdf: &Sdf) -> f32 {
    let p = |v: u32| Vec3::from_slice(&x[v as usize]);
    let (mut flipped, mut total) = (0usize, 0usize);
    for info in &prep.mesh.pieces {
        let r = info.vertex_start as u32..(info.vertex_start + info.vertex_count) as u32;
        let mut signs = Vec::new();
        for t in &prep.mesh.triangles {
            if !r.contains(&t[0]) {
                continue;
            }
            let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
            let m = (a + b + c) / 3.0;
            if sdf.value(m) > 0.06 {
                continue;
            }
            let n = (b - a).cross(c - a);
            if n.length_squared() < 1e-14 {
                continue;
            }
            signs.push(n.dot(sdf.gradient(m)) > 0.0);
        }
        let pos = signs.iter().filter(|&&s| s).count();
        flipped += pos.min(signs.len() - pos);
        total += signs.len();
    }
    flipped as f32 / total.max(1) as f32
}
