//! Reißen: Stoff, der über seine Reißdehnung gezogen wird, reißt; ohne Reißen oder unter
//! dem eigenen Gewicht bleibt er ganz.

use glam::Vec3;
use gs_avatar::Sdf;
use gs_mesh::build_garment_mesh;
use gs_model::Project;
use gs_model::presets::{empty_project, rectangle_piece};
use gs_sim::*;

/// Tuch 300 × 300 mm aus Jersey, oben festgehalten. Liefert Aufbau und den Punkt unten
/// in der Mitte.
fn sheet(tearing: bool) -> (SimSetup, usize) {
    let mut project: Project = empty_project();
    project.pieces = vec![rectangle_piece("tuch", "Tuch", 300.0, 300.0, 0.0, 0.0)];
    project.pieces[0].resolution = 8.0;
    project.sim.sew_time = 0.0;
    project.sim.tearing = tearing;
    let mesh = build_garment_mesh(&project);
    let initial: Vec<Vec3> = mesh
        .rest2d
        .iter()
        .map(|p| Vec3::new(p[0] as f32 / 1000.0, 2.0 + p[1] as f32 / 1000.0, 0.0))
        .collect();
    let mut setup = build_sim_setup(&project, &mesh, &initial);
    let top = mesh.rest2d.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    let bottom = mesh.rest2d.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
    let mid_x = mesh.rest2d.iter().map(|p| p[0]).sum::<f64>() / mesh.rest2d.len() as f64;
    for (i, p) in mesh.rest2d.iter().enumerate() {
        if p[1] > top - 0.1 {
            setup.particles[i][3] = 0.0;
        }
    }
    let grab = (0..mesh.rest2d.len())
        .min_by(|&a, &b| {
            let d = |i: usize| (mesh.rest2d[i][0] - mid_x).hypot(mesh.rest2d[i][1] - bottom);
            d(a).total_cmp(&d(b))
        })
        .unwrap();
    (setup, grab)
}

/// Hängt das Tuch aus, zieht dann den unteren Punkt langsam 40 cm nach unten.
fn pull(s: &mut dyn Solver, grab: usize) -> usize {
    s.step(60, 1.0 / 60.0);
    let start = Vec3::from_slice(&s.positions()[grab]);
    for k in 1..=90 {
        let target = start - Vec3::Y * (0.4 * k as f32 / 90.0);
        s.grab(grab, Some(target));
        s.step(1, 1.0 / 60.0);
    }
    s.torn().iter().filter(|&&t| t).count()
}

#[test]
fn ueberdehnter_stoff_reisst_und_ganzer_bleibt_ganz() {
    let (setup, grab) = sheet(true);
    let tris = setup.triangles.len();
    let mut s = CpuSolver::new(setup.clone(), Sdf::empty());
    s.step(60, 1.0 / 60.0);
    assert_eq!(
        s.torn().iter().filter(|&&t| t).count(),
        0,
        "unter dem eigenen Gewicht reißt nichts"
    );
    let mut s = CpuSolver::new(setup, Sdf::empty());
    let torn = pull(&mut s, grab);
    println!("{torn} von {tris} Dreiecken gerissen");
    assert!(torn > 0, "40 cm Zug an einem Punkt reißt den Jersey");
    assert!(torn < tris / 4, "der Riss bleibt örtlich ({torn})");

    let (setup, grab) = sheet(false);
    let mut s = CpuSolver::new(setup, Sdf::empty());
    assert!(s.torn().is_empty());
    assert_eq!(pull(&mut s, grab), 0);
}

#[test]
fn gpu_reisst_wie_die_cpu() {
    let Ok(ctx) = GpuContext::new_headless() else {
        println!("übersprungen: keine GPU");
        return;
    };
    let (setup, grab) = sheet(true);
    let mut cpu = CpuSolver::new(setup.clone(), Sdf::empty());
    let mut gpu = GpuSolver::new(&ctx, setup, &Sdf::empty()).expect("GPU-Solver");
    let a = pull(&mut cpu, grab);
    let b = pull(&mut gpu, grab);
    println!("CPU {a}, GPU {b} Dreiecke gerissen");
    assert!(b > 0);
    // Reihenfolge der Atomics weicht ab, die Größenordnung muss passen
    assert!((a as f64 - b as f64).abs() <= (a.max(b) as f64 * 0.5).max(4.0));
}
