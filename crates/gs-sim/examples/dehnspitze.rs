//! Wo sitzt die größte Fadendehnung des T-Shirts auf der Männerfigur?
use glam::Vec3;
use gs_avatar::Sdf;
use gs_avatar::human::{Figure, HumanParams, build_human};
use gs_model::presets::tshirt_project;
use gs_sim::*;

fn main() {
    let secs: f32 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(2.0);
    let avatar = match std::env::args().nth(2).as_deref() {
        Some("puppe") => gs_avatar::build_mannequin(),
        Some("frau") => build_human(&HumanParams::preset(Figure::Woman)).avatar,
        _ => build_human(&HumanParams::preset(Figure::Man)).avatar,
    };
    let sdf = Sdf::for_avatar(&avatar);
    let project = tshirt_project();
    for sm in &project.seams {
        println!(
            "Naht {} : {:.1} / {:.1} mm",
            sm.id,
            gs_model::commands::seam_length(&project, &sm.a),
            gs_model::commands::seam_length(&project, &sm.b)
        );
    }
    if secs == 0.0 {
        return;
    }
    let prep = prepare_simulation(&project, &avatar);
    let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
    s.step((secs * 60.0) as usize, 1.0 / 60.0);
    let x = s.positions();
    let setup = &prep.setup;
    let mesh = &prep.mesh;
    let boundary: std::collections::BTreeSet<u32> = mesh
        .pieces
        .iter()
        .flat_map(|p| p.boundary.iter().copied())
        .collect();
    let mut list = vec![];
    let mut hist = [0usize; 6];
    for (t, d) in setup.membranes.iter().zip(&setup.membrane_inv) {
        let p = |v: u32| Vec3::from_slice(&x[v as usize]);
        let (e1, e2) = (p(t[1]) - p(t[0]), p(t[2]) - p(t[0]));
        for (dir, f) in [
            ("Kette", e1 * d[0] + e2 * d[2]),
            ("Schuss", e1 * d[1] + e2 * d[3]),
        ] {
            let s = f.length() - 1.0;
            let b = match s.abs() {
                a if a < 0.02 => 0,
                a if a < 0.05 => 1,
                a if a < 0.1 => 2,
                a if a < 0.2 => 3,
                a if a < 0.3 => 4,
                _ => 5,
            };
            hist[b] += 1;
            list.push((s, dir, *t));
        }
    }
    println!("Anteile |Dehnung| <2 %, <5 %, <10 %, <20 %, <30 %, darüber: {hist:?}");
    list.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
    for (s, dir, t) in list.iter().take(2) {
        for &v in &t[..3] {
            let v = v as usize;
            let groups: Vec<u32> = (0..setup.weld_offsets.len().saturating_sub(1))
                .filter(|&g| {
                    setup.weld_members
                        [setup.weld_offsets[g] as usize..setup.weld_offsets[g + 1] as usize]
                        .contains(&(v as u32))
                })
                .flat_map(|g| {
                    setup.weld_members
                        [setup.weld_offsets[g] as usize..setup.weld_offsets[g + 1] as usize]
                        .to_vec()
                })
                .collect();
            let gi: Vec<String> = groups
                .iter()
                .map(|&w| {
                    let w = w as usize;
                    format!(
                        "{}({:.0},{:.0})@({:.3},{:.3},{:.3})",
                        mesh.pieces[mesh.piece_of[w] as usize].piece_id,
                        mesh.rest2d[w][0],
                        mesh.rest2d[w][1],
                        x[w][0],
                        x[w][1],
                        x[w][2]
                    )
                })
                .collect();
            println!(
                "  {s:+.3} {dir} v{v} ruhe ({:.1},{:.1}) 3d ({:.4},{:.4},{:.4}) Gruppe {gi:?}",
                mesh.rest2d[v][0], mesh.rest2d[v][1], x[v][0], x[v][1], x[v][2]
            );
        }
    }
    for (s, dir, t) in list.iter().take(15) {
        let v = t[0] as usize;
        let piece = &mesh.pieces[mesh.piece_of[v] as usize].piece_id;
        let on_b = t[..3].iter().filter(|v| boundary.contains(v)).count();
        let r = mesh.rest2d[v];
        println!(
            "{:+.1} % {dir:6} Teil {piece:10} Ruhe ({:.0}, {:.0}) mm, Randpunkte {on_b}, Lage ({:.3}, {:.3}, {:.3}), Körperabstand {:.1} mm",
            s * 100.0,
            r[0],
            r[1],
            x[v][0],
            x[v][1],
            x[v][2],
            (sdf.value(Vec3::from_slice(&x[v])) + sdf.skin) * 1000.0
        );
    }
}
