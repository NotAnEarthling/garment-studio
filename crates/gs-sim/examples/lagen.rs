//! Zwei T-Shirts übereinander, Nahtlücke über die Zeit:
//! `cargo run --release -p gs-sim --example lagen -- [äußere Lage] [Bilder] [Stoff]`
use gs_avatar::Sdf;
use gs_avatar::human::{Figure, HumanParams, build_human};
use gs_sim::{CpuSolver, Solver, metrics, prepare_simulation};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let layer: u32 = args.first().and_then(|a| a.parse().ok()).unwrap_or(1);
    let frames: usize = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(150);
    let stoff = args.get(2).cloned().unwrap_or("denim-light".into());
    let mut p = gs_model::presets::tshirt_project();
    let f = gs_model::presets::fabrics()
        .into_iter()
        .find(|f| f.id == stoff)
        .unwrap();
    if p.fabric(&stoff).is_none() {
        p.fabrics.push(f);
    }
    let mut outer = p.pieces.clone();
    for pc in &mut outer {
        pc.id = format!("{}-2", pc.id);
        pc.fabric_id = stoff.clone();
        pc.layer = layer;
        for pt in &mut pc.outline {
            pt.x *= 1.1;
            pt.y *= 1.1;
            for h in [&mut pt.handle_in, &mut pt.handle_out]
                .into_iter()
                .flatten()
            {
                h[0] *= 1.1;
                h[1] *= 1.1;
            }
        }
    }
    let mut seams = p.seams.clone();
    for s in &mut seams {
        s.id = format!("{}-2", s.id);
        for side in s.a.iter_mut().chain(s.b.iter_mut()) {
            side.piece_id = format!("{}-2", side.piece_id);
        }
    }
    p.pieces.extend(outer);
    p.seams.extend(seams);
    let avatar = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let sdf = Sdf::for_avatar(&avatar);
    let prep = prepare_simulation(&p, &avatar);
    let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
    for k in 0..frames / 10 {
        s.step(10, 1.0 / 60.0);
        let m = metrics(&prep.setup, s.x(), &sdf);
        println!(
            "Bild {:>3}: Naht max {:6.2} mm, mittel {:.3} mm; Dehnung mittel {:.2} %, max {:.0} %; in der Figur {}",
            (k + 1) * 10,
            m.seam_max * 1000.0,
            m.seam_mean * 1000.0,
            m.strain_mean * 100.0,
            m.strain_max * 100.0,
            m.inside
        );
    }
}
