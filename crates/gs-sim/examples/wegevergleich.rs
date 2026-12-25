//! Vergleicht CPU- und GPU-Weg Bild für Bild: wie weit die Punkte je Teil
//! auseinanderliegen, dazu zwei GPU-Läufe gegeneinander (Streuung durch die
//! Reihenfolge der Atomics). Aufruf: `wegevergleich [vorlage] [bilder]`.
use gs_avatar::Sdf;
use gs_avatar::human::{Figure, HumanParams, build_human};
use gs_model::presets;
use gs_sim::{CpuSolver, GpuContext, GpuSolver, Solver};

fn main() {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "hose".into());
    let frames: usize = args.next().map_or(240, |s| s.parse().expect("Zahl"));
    let mut project = match name.as_str() {
        "hoodie" => presets::hoodie_project(),
        "tshirt" => presets::tshirt_project(),
        _ => presets::trousers_project(),
    };
    // drittes Argument "ohne-selbst": Selbstkollision aus (grenzt den Unterschied ein)
    if args.next().as_deref() == Some("ohne-selbst") {
        project.sim.self_collision = false;
    }
    let avatar = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let sdf = Sdf::for_avatar(&avatar);
    let prep = gs_sim::prepare_simulation(&project, &avatar);
    let ctx = GpuContext::new_headless().expect("GPU");
    let mut cpu = CpuSolver::new(prep.setup.clone(), sdf.clone());
    let mut g1 = GpuSolver::new(&ctx, prep.setup.clone(), &sdf).expect("GPU-Solver");
    let mut g2 = GpuSolver::new(&ctx, prep.setup.clone(), &sdf).expect("GPU-Solver");
    let pieces: Vec<_> = prep
        .mesh
        .pieces
        .iter()
        .map(|i| {
            (
                i.piece_id.clone(),
                i.vertex_start..i.vertex_start + i.vertex_count,
            )
        })
        .collect();
    let dist = |a: &[[f32; 4]], b: &[[f32; 4]], r: std::ops::Range<usize>| {
        let (mut sum, mut max) = (0.0f32, 0.0f32);
        for v in r.clone() {
            let d = ((a[v][0] - b[v][0]).powi(2)
                + (a[v][1] - b[v][1]).powi(2)
                + (a[v][2] - b[v][2]).powi(2))
            .sqrt();
            sum += d;
            max = max.max(d);
        }
        (1000.0 * sum / r.len().max(1) as f32, 1000.0 * max)
    };
    let n = prep.mesh.vertex_count();
    print!("{:>5} {:>14} {:>14}", "Bild", "CPU-GPU mm", "GPU-GPU mm");
    for (id, _) in &pieces {
        print!(" {id:>7}");
    }
    println!();
    for f in 1..=frames {
        cpu.step(1, 1.0 / 60.0);
        g1.step(1, 1.0 / 60.0);
        g2.step(1, 1.0 / 60.0);
        if f == 1 || f == 5 {
            // Punkte mit dem größten Abstand: Teil, 2D-Lage, Abstand
            let (c, a) = (cpu.positions(), g1.positions());
            let mut d: Vec<(f32, usize)> = (0..n)
                .map(|v| {
                    let e = ((c[v][0] - a[v][0]).powi(2)
                        + (c[v][1] - a[v][1]).powi(2)
                        + (c[v][2] - a[v][2]).powi(2))
                    .sqrt();
                    (e, v)
                })
                .collect();
            d.sort_by(|x, y| y.0.total_cmp(&x.0));
            for &(e, v) in d.iter().take(12) {
                let id = &pieces.iter().find(|(_, r)| r.contains(&v)).unwrap().0;
                println!(
                    "   Bild {f}: {id} 2D {:?} {:.1} mm, Start {:.1} mm von der Haut",
                    prep.mesh.rest2d[v],
                    1000.0 * e,
                    1000.0 * sdf.value(prep.initial[v]),
                );
            }
        }
        if f <= 10 || f % 10 == 0 {
            let (c, a, b) = (cpu.positions(), g1.positions(), g2.positions());
            let (cm, cx) = dist(&c, &a, 0..n);
            let (gm, gx) = dist(&a, &b, 0..n);
            print!("{f:5} {cm:6.2}/{cx:7.1} {gm:6.2}/{gx:7.1}");
            for (_, r) in &pieces {
                print!(" {:7.1}", dist(&c, &a, r.clone()).0);
            }
            println!();
        }
    }
}
