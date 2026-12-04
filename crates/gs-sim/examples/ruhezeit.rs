//! Wie lange braucht das T-Shirt auf der Männerfigur, bis die Nähte zu sind
//! und der Stoff ruht? Gibt je Zeitpunkt Naht, Dehnung und Bewegung aus.
use glam::Vec3;
use gs_avatar::Sdf;
use gs_avatar::human::{Figure, HumanParams, build_human};
use gs_model::presets::tshirt_project;
use gs_sim::*;
use std::time::Instant;

fn main() {
    let human = build_human(&HumanParams::preset(Figure::Man));
    let sdf = Sdf::for_avatar(&human.avatar);
    let prep = prepare_simulation(&tshirt_project(), &human.avatar);
    let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
    let mut prev = s.positions();
    let mut seams_closed: Option<f32> = None;
    let mut rest: Option<f32> = None;
    let t0 = Instant::now();
    println!("t_s  Naht_max_mm  Dehnung_mittel_%  Dehnung_max_%  Bewegung_max_mm_je_Bild");
    let total: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(600);
    let mut last_mv = vec![];
    for frame in 1..=total {
        s.step(1, 1.0 / 60.0);
        let x = s.positions();
        let mv = x
            .iter()
            .zip(&prev)
            .map(|(a, b)| {
                let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
            })
            .fold(0.0f32, f32::max);
        if frame == total {
            last_mv = x
                .iter()
                .zip(&prev)
                .enumerate()
                .map(|(i, (a, b))| ((Vec3::from_slice(a) - Vec3::from_slice(b)).length(), i))
                .collect();
        }
        prev = x.clone();
        let t = frame as f32 / 60.0;
        let m = metrics(&prep.setup, &x, &sdf);
        if seams_closed.is_none() && m.seam_max < 0.003 {
            seams_closed = Some(t);
        }
        if rest.is_none() && seams_closed.is_some() && mv < 0.0005 {
            rest = Some(t);
        }
        if frame % 15 == 0 {
            println!(
                "{t:.2}  {:.2}  {:.2}  {:.1}  {:.2}",
                m.seam_max * 1000.0,
                m.strain_mean * 100.0,
                m.strain_max * 100.0,
                mv * 1000.0
            );
        }
    }
    last_mv.sort_by(|a, b| b.0.total_cmp(&a.0));
    let m = &prep.mesh;
    let bnd: std::collections::BTreeSet<u32> = m
        .pieces
        .iter()
        .flat_map(|p| p.boundary.iter().copied())
        .collect();
    let x = s.positions();
    for (d, i) in last_mv.iter().take(12) {
        println!(
            "bewegt {:.2} mm: {} ({:.0}, {:.0}) Rand {} Körperabstand {:.1} mm Lage ({:.3}, {:.3}, {:.3})",
            d * 1000.0,
            m.pieces[m.piece_of[*i] as usize].piece_id,
            m.rest2d[*i][0],
            m.rest2d[*i][1],
            bnd.contains(&(*i as u32)),
            (sdf.value(Vec3::from_slice(&x[*i])) + sdf.skin) * 1000.0,
            x[*i][0],
            x[*i][1],
            x[*i][2]
        );
    }
    let moving = last_mv.iter().filter(|(d, _)| *d > 0.0001).count();
    println!(
        "Punkte mit mehr als 0,1 mm Bewegung: {moving} von {}",
        last_mv.len()
    );
    println!(
        "Nähte zu (<3 mm) nach {:?} s, Ruhe (<0,5 mm je Bild) nach {:?} s; Rechenzeit CPU {:.1} s für 10 s",
        seams_closed,
        rest,
        t0.elapsed().as_secs_f32()
    );
}
