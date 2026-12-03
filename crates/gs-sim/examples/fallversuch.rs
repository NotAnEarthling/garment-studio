//! Fallversuch für die ganze Stoffbibliothek (oder einzelne Stoffe):
//! `cargo run --release -p gs-sim --example fallversuch -- [id …]`
//! Gibt Fallkoeffizient und Faltenzahl je Stoff aus.

use gs_sim::drape::run_drape_cpu;
use rayon::prelude::*;

fn main() {
    let ids: Vec<String> = std::env::args().skip(1).collect();
    let lib: Vec<_> = gs_model::presets::fabrics()
        .into_iter()
        .filter(|f| ids.is_empty() || ids.contains(&f.id))
        .collect();
    let rows: Vec<_> = lib
        .par_iter()
        .map(|f| (f, run_drape_cpu(f, 8.0, 4.0)))
        .collect();
    for (f, r) in rows {
        println!(
            "{:<12} {:<26} Fallkoeffizient {:.2}  Falten {}",
            f.id, f.name, r.coefficient, r.nodes
        );
    }
}
