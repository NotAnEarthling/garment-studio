//! Auswertungskarten am T-Shirt: normal und eng (Vorder- und Rückenteil auf
//! `GS_ENG` der Breite, Vorgabe 0,8), Frau und Mann.
//!
//! Aufruf: `cargo run --release -p gs-sim --example karten [-- Bilder]`

use gs_avatar::Sdf;
use gs_avatar::human::{Figure, HumanParams, build_human};
use gs_model::presets::{tight_tshirt, tshirt_project};
use gs_sim::maps::*;
use gs_sim::*;

fn main() {
    let frames: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(150);
    let eng: f64 = std::env::var("GS_ENG")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.8);
    for fig in [Figure::Woman, Figure::Man] {
        let avatar = build_human(&HumanParams::preset(fig)).avatar;
        let sdf = Sdf::for_avatar(&avatar);
        for (name, p) in [("weit", tshirt_project()), ("eng", tight_tshirt(eng))] {
            let prep = prepare_simulation(&p, &avatar);
            let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
            s.step(frames, 1.0 / 60.0);
            let x = s.x().to_vec();
            let ev = evaluate(&prep.setup, &x, &sdf, p.sim.gravity as f32);
            let fit = ev.fit(&prep.setup, &FitThresholds::default());
            let all = [true; 4];
            let mut strains: Vec<f32> = (0..ev.strain.len())
                .filter(|&t| ev.area[t] > 0.0)
                .map(|t| ev.strain_of(t, all))
                .collect();
            strains.sort_by(f32::total_cmp);
            let mut stress: Vec<f32> = ev.stress.clone();
            stress.sort_by(f32::total_cmp);
            let mut pr: Vec<f32> = ev.pressure.iter().copied().filter(|p| *p > 0.0).collect();
            pr.sort_by(f32::total_cmp);
            let q = |v: &[f32], f: f32| v.get(((v.len() as f32 - 1.0) * f) as usize).copied();
            let contact = ev.contact.iter().filter(|c| **c).count();
            // Druck nach Höhe: Schulter (über 1,35 m), Brust (1,15–1,35), Hüfte (unter 1,0)
            let band = |lo: f32, hi: f32| {
                let v: Vec<f32> = (0..x.len())
                    .filter(|&i| x[i][1] >= lo && x[i][1] < hi && ev.contact[i])
                    .map(|i| ev.pressure[i])
                    .collect();
                v.iter().sum::<f32>() / v.len().max(1) as f32
            };
            println!(
                "{} {name}: Dehnung Median {:.0} %, 95 % {:.0} %, max {:.0} % | Spannung Median {:.1}, 95 % {:.1}, max {:.0} kPa | Druck an {contact} Punkten: Median {:.2}, 95 % {:.2}, max {:.1} kPa; Schulter {:.2}, Brust {:.2}, Hüfte {:.2} kPa | Passform: nicht tragbar {:.1} % / {} Stellen, eng {:.1} % / {} Stellen",
                fig.label(),
                q(&strains, 0.5).unwrap_or(1.0) * 100.0,
                q(&strains, 0.95).unwrap_or(1.0) * 100.0,
                strains.last().unwrap_or(&1.0) * 100.0,
                q(&stress, 0.5).unwrap_or(0.0),
                q(&stress, 0.95).unwrap_or(0.0),
                stress.last().unwrap_or(&0.0),
                q(&pr, 0.5).unwrap_or(0.0),
                q(&pr, 0.95).unwrap_or(0.0),
                pr.last().unwrap_or(&0.0),
                band(1.35, 2.0),
                band(1.15, 1.35),
                band(0.0, 1.0),
                fit.cant_share * 100.0,
                fit.cant_spots,
                fit.tight_share * 100.0,
                fit.tight_spots,
            );
        }
    }
}
