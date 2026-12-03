//! Zubehör in der Simulation: Knopfleiste bleibt in der Lage, Reißverschluss schließt.

use glam::Vec3;
use gs_avatar::human::{Figure, HumanParams, build_human};
use gs_avatar::Sdf;
use gs_model::presets::{jacket_project, shirt_project};
use gs_sim::*;

/// Anteil der Punkte der unteren Hälfte im Überlappbereich, die außen über der
/// oberen Hälfte liegen (gemessen entlang der Normale der nächsten oberen Stelle).
fn outside_share(prep: &Prepared, x: &[[f32; 4]]) -> f32 {
    let m = &prep.mesh;
    let r = m.piece("frontR").unwrap();
    let p = |v: usize| Vec3::from_slice(&x[v]);
    let (mut out, mut total) = (0, 0);
    for v in r.vertex_start..r.vertex_start + r.vertex_count {
        let q = m.rest2d[v];
        if !(2.0..16.0).contains(&q[0]) || !(80.0..600.0).contains(&q[1]) {
            continue;
        }
        // gleiche Stelle auf der oberen Hälfte (gleiche 2D-Lage)
        let w = m.nearest_vertex("frontL", q).unwrap() as usize;
        // Außenrichtung grob: weg von der Körperachse
        let axis = Vec3::new(0.0, p(w).y, 0.0);
        let outward = (p(w) - axis).normalize();
        total += 1;
        if (p(v) - p(w)).dot(outward) > 0.0 {
            out += 1;
        }
    }
    out as f32 / total.max(1) as f32
}

#[test]
fn knopfleiste_bleibt_unter_der_oberen_haelfte() {
    let avatar = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let sdf = Sdf::for_avatar(&avatar);
    let project = shirt_project();
    let prep = prepare_simulation(&project, &avatar);
    let buttons = prep
        .mesh
        .seam_of_pair
        .iter()
        .filter(|&&s| s == gs_mesh::BUTTON_PAIR)
        .count();
    assert_eq!(buttons, 5);
    let before = outside_share(&prep, &prep.setup.particles);
    let mut solver = CpuSolver::new(prep.setup.clone(), sdf.clone());
    solver.step(150, 1.0 / 60.0);
    let x = solver.positions();
    let after = outside_share(&prep, &x);
    println!("untere Hälfte außen: vorher {before:.2}, nachher {after:.2}");
    assert!(after < 0.05, "{after}");
}

#[test]
fn reissverschluss_verbindet_nur_den_geschlossenen_teil() {
    let mut p = jacket_project();
    let full = gs_mesh::build_garment_mesh(&p)
        .seam_of_pair
        .iter()
        .filter(|&&s| s == p.seams.len())
        .count();
    p.trims.zippers[0].closed = 0.5;
    let half = gs_mesh::build_garment_mesh(&p)
        .seam_of_pair
        .iter()
        .filter(|&&s| s == p.seams.len())
        .count();
    p.trims.zippers[0].closed = 0.0;
    let none = gs_mesh::build_garment_mesh(&p)
        .seam_of_pair
        .iter()
        .filter(|&&s| s == p.seams.len())
        .count();
    println!("Paare: zu {full}, halb {half}, offen {none}");
    assert!(full > 40);
    assert!((half as f32 / full as f32 - 0.5).abs() < 0.05);
    assert_eq!(none, 0);
}
