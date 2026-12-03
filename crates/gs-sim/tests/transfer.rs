//! Schnittänderung bei drapiertem Stoff: Lage übernehmen statt neu umlegen.

use glam::Vec3;
use gs_avatar::{Sdf, build_mannequin};
use gs_model::Command;
use gs_model::presets::tshirt_project;
use gs_sim::transfer::{moved_pieces, prepare_simulation_from};
use gs_sim::*;
use std::time::Instant;

fn drape() -> (gs_model::Project, Prepared, Vec<Vec3>, Sdf) {
    let project = tshirt_project();
    let avatar = build_mannequin();
    let sdf = Sdf::for_avatar(&avatar);
    let prep = prepare_simulation(&project, &avatar);
    let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
    s.step(90, 1.0 / 60.0);
    let x: Vec<Vec3> = s.positions().iter().map(|p| Vec3::from_slice(p)).collect();
    (project, prep, x, sdf)
}

#[test]
fn unveraenderter_schnitt_behaelt_die_lage_genau() {
    let (project, prep, x, _) = drape();
    let t0 = Instant::now();
    let next = prepare_simulation_from(&project, &build_mannequin(), &project, &prep.mesh, &x);
    println!(
        "Übernahme von {} Punkten: {:.1} ms",
        x.len(),
        t0.elapsed().as_secs_f64() * 1000.0
    );
    assert_eq!(next.initial.len(), x.len());
    let worst = next
        .initial
        .iter()
        .zip(&x)
        .map(|(a, b)| a.distance(*b))
        .fold(0.0f32, f32::max);
    assert!(worst < 1e-4, "größte Abweichung {worst} m");
    assert_eq!(next.setup.settings.sew_time, 0.0);
}

#[test]
fn laengerer_saum_folgt_dem_drapierten_stoff() {
    let (project, prep, x, sdf) = drape();
    // Vorderteil 40 mm länger: beide Saumecken nach unten
    let mut changed = project.clone();
    for index in [0, 1] {
        let pt = &project.pieces[0].outline[index];
        changed = Command::MovePoint {
            id: "front".into(),
            index,
            x: pt.x,
            y: pt.y - 40.0,
        }
        .apply(&changed)
        .unwrap();
    }
    let avatar = build_mannequin();
    let next = prepare_simulation_from(&changed, &avatar, &project, &prep.mesh, &x);
    // Nähte bleiben geschlossen: Nahtpaare liegen nah beieinander
    let worst_seam = next
        .mesh
        .seam_pairs
        .iter()
        .map(|[a, b]| next.initial[*a as usize].distance(next.initial[*b as usize]))
        .fold(0.0f32, f32::max);
    println!(
        "größter Nahtabstand nach Übernahme: {:.1} mm",
        worst_seam * 1000.0
    );

    // Die Seitennähte passen nicht mehr (vorn 40 mm länger); alle anderen bleiben zu
    assert!(worst_seam < 0.05, "{worst_seam}");
    let other = next
        .mesh
        .seam_pairs
        .iter()
        .zip(&next.mesh.seam_of_pair)
        .filter(|(_, s)| !changed.seams[**s].id.starts_with("side"))
        .map(|([a, b], _)| next.initial[*a as usize].distance(next.initial[*b as usize]))
        .fold(0.0f32, f32::max);
    assert!(other < 0.005, "übrige Nähte {other}");
    // Der Stoff bleibt am Körper: der Schwerpunkt liegt kaum woanders
    let c_old: Vec3 = x.iter().copied().sum::<Vec3>() / x.len() as f32;
    let c_new: Vec3 = next.initial.iter().copied().sum::<Vec3>() / next.initial.len() as f32;
    assert!(c_old.distance(c_new) < 0.03, "{}", c_old.distance(c_new));
    // und läuft ruhig weiter
    let mut s = CpuSolver::new(next.setup.clone(), sdf.clone());
    s.step(30, 1.0 / 60.0);
    let m = metrics(&next.setup, &s.positions(), &sdf);
    println!(
        "nach 30 Bildern: Naht max {:.2} mm, Dehnung max {:.1} %",
        m.seam_max * 1000.0,
        m.strain_max * 100.0
    );
    assert!(m.seam_max < 0.01);
}

#[test]
fn neu_platzierte_teile_werden_umgelegt() {
    let p = tshirt_project();
    let mut q = p.clone();
    q.pieces[2].placement.distance += 20.0;
    assert_eq!(moved_pieces(&p, &q), vec![q.pieces[2].id.clone()]);
    assert!(moved_pieces(&p, &p).is_empty());
}
