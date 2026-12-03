//! Leistungsmessung: simuliert das T-Shirt mit verschiedenen Netzweiten und
//! Teilschritten auf der GPU und gibt Rechenzeit je Bild und Qualität aus.
//! Aufruf: gs-bench [Sekunden je Messung, Standard 3]

use gs_avatar::{Sdf, build_mannequin};
use gs_model::presets::tshirt_project;
use gs_sim::{GpuContext, GpuSolver, Solver, metrics, prepare_simulation};
use std::fmt::Write as _;
use std::time::Instant;

/// Gibt eine Zeile aus und merkt sie für die Ergebnisdatei.
macro_rules! out {
    ($buf:expr, $($t:tt)*) => {{
        let line = format!($($t)*);
        println!("{line}");
        let _ = writeln!($buf, "{line}");
    }};
}

fn main() {
    let seconds: f32 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(3.0);
    let ctx = match GpuContext::new_headless() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let mut buf = String::new();
    out!(buf, "Grafik: {}", ctx.adapter_name);
    let avatar = build_mannequin();
    let sdf = Sdf::for_avatar(&avatar);
    let frames = (seconds * 60.0).round() as usize;
    out!(
        buf,
        "Netzweite_mm  Teilschritte  Punkte  ms_je_Bild  Bilder_je_s  Naht_mm  Dehnung_%  Dehnung_max_%  in_Figur"
    );
    for resolution in [16.0, 12.0, 10.0, 8.0, 6.0] {
        for substeps in [20, 30, 40, 60] {
            let mut project = tshirt_project();
            for p in &mut project.pieces {
                p.resolution = resolution;
            }
            project.sim.substeps = substeps;
            let prep = prepare_simulation(&project, &avatar);
            let mut solver = match GpuSolver::new(&ctx, prep.setup.clone(), &sdf) {
                Ok(s) => s,
                Err(e) => {
                    out!(buf, "{resolution:>12}  {substeps:>12}  Fehler: {e}");
                    continue;
                }
            };
            // Aufwärmen, dann messen
            solver.step(10, 1.0 / 60.0);
            solver.wait();
            let t0 = Instant::now();
            for _ in 0..frames - 10 {
                solver.step(1, 1.0 / 60.0);
            }
            solver.wait();
            let ms = t0.elapsed().as_secs_f32() * 1000.0 / (frames - 10) as f32;
            let m = metrics(&prep.setup, &solver.positions(), &sdf);
            out!(
                buf,
                "{resolution:>12}  {substeps:>12}  {:>6}  {ms:>10.2}  {:>11.0}  {:>7.2}  {:>9.2}  {:>13.1}  {:>8}",
                prep.setup.count,
                1000.0 / ms,
                m.seam_mean * 1000.0,
                m.strain_mean * 100.0,
                m.strain_max * 100.0,
                m.inside
            );
        }
    }
    // Ergebnis neben das Programm schreiben und auf Enter warten (Start per Doppelklick)
    let path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("bench-ergebnis.txt")))
        .unwrap_or_else(|| "bench-ergebnis.txt".into());
    match std::fs::write(&path, &buf) {
        Ok(()) => println!("\nGespeichert: {}", path.display()),
        Err(e) => println!("\nSpeichern fehlgeschlagen: {e}"),
    }
    if std::env::args().nth(2).as_deref() != Some("--ohne-warten") {
        println!("Fertig. Enter schließt das Fenster.");
        let _ = std::io::stdin().read_line(&mut String::new());
    }
}
