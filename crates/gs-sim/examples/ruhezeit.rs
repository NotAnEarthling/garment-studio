//! Wie lange braucht das T-Shirt auf der Männerfigur, bis die Nähte zu sind
//! und der Stoff ruht? Gibt je Zeitpunkt Naht, Dehnung und Bewegung aus.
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
    for frame in 1..=600 {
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
    println!(
        "Nähte zu (<3 mm) nach {:?} s, Ruhe (<0,5 mm je Bild) nach {:?} s; Rechenzeit CPU {:.1} s für 10 s",
        seams_closed,
        rest,
        t0.elapsed().as_secs_f32()
    );
}
