//! Zubehör in der Simulation: Knopfleiste bleibt in der Lage, Reißverschluss schließt.

use glam::Vec3;
use gs_avatar::Sdf;
use gs_avatar::human::{Figure, HumanParams, build_human};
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

/// Kanten des einen Teils, die ein Dreieck des anderen durchstoßen (oberhalb `y_min` mm
/// in der Ruhelage), zählt Durchdringungen zweier Teile.
fn crossings(prep: &Prepared, x: &[[f32; 4]], a: &str, b: &str, y_min: f64) -> usize {
    let m = &prep.mesh;
    let (ia, ib) = (
        m.pieces.iter().position(|p| p.piece_id == a).unwrap() as u16,
        m.pieces.iter().position(|p| p.piece_id == b).unwrap() as u16,
    );
    let p = |v: u32| Vec3::from_slice(&x[v as usize]);
    let upper = |t: &[u32; 3], piece: u16| {
        m.piece_of[t[0] as usize] == piece && t.iter().all(|&v| m.rest2d[v as usize][1] > y_min)
    };
    let tris_b: Vec<&[u32; 3]> = m.triangles.iter().filter(|t| upper(t, ib)).collect();
    let mut edges: Vec<(u32, u32)> = m
        .triangles
        .iter()
        .filter(|t| upper(t, ia))
        .flat_map(|t| (0..3).map(move |k| (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]))))
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let mut n = 0;
    for &(e0, e1) in &edges {
        let (o, d) = (p(e0), p(e1) - p(e0));
        for t in &tris_b {
            // Möller-Trumbore, Treffer innerhalb der Kante
            let (v0, v1, v2) = (p(t[0]), p(t[1]), p(t[2]));
            let (e1t, e2t) = (v1 - v0, v2 - v0);
            let h = d.cross(e2t);
            let det = e1t.dot(h);
            if det.abs() < 1e-12 {
                continue;
            }
            let s = o - v0;
            let u = s.dot(h) / det;
            let q = s.cross(e1t);
            let v = d.dot(q) / det;
            let tt = e2t.dot(q) / det;
            if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && (0.0..=1.0).contains(&tt) {
                n += 1;
            }
        }
    }
    n
}

/// Halb offener Reißverschluss: die freien Vorderkanten oben schieben sich beim
/// Anziehen nicht ineinander, sondern laufen über dem Schieber im V auseinander.
#[test]
fn offene_vorderkanten_durchdringen_sich_nicht() {
    let avatar = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let sdf = Sdf::for_avatar(&avatar);
    let mut project = jacket_project();
    project.trims.zippers[0].closed = 0.45;
    let prep = prepare_simulation(&project, &avatar);
    assert!(!prep.mesh.open_pairs.is_empty());
    let mut solver = CpuSolver::new(prep.setup.clone(), sdf);
    solver.step(150, 1.0 / 60.0);
    let x = solver.positions();
    let n = crossings(&prep, &x, "frontR", "frontL", 300.0)
        + crossings(&prep, &x, "frontL", "frontR", 300.0);
    println!("Durchdringungen oben: {n}");
    assert!(n < 5, "{n}");
    // über dem Schieber im V auseinander: oben stehen die Kanten deutlich auseinander
    let (top, gap) = prep
        .mesh
        .open_pairs
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    let d = Vec3::from_slice(&x[top[0] as usize]).distance(Vec3::from_slice(&x[top[1] as usize]));
    println!(
        "oben {:.0} mm auseinander (mindestens {gap:.0} mm)",
        d * 1000.0
    );
    assert!(d * 1000.0 > 0.9 * *gap as f32, "{d}");
}
