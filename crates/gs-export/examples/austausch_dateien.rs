//! Schreibt ein gradiertes T-Shirt in alle Austauschformate, zum Prüfen des
//! Imports in anderen Programmen:
//! `cargo run --release -p gs-export --example austausch_dateien -- <ordner>`
use gs_avatar::{Sdf, build_mannequin};
use gs_export::obj::ObjUnit;
use gs_export::pattern::{
    PatternOptions, PdfPaper, pattern_sheet, write_dxf, write_dxf_aama, write_hpgl, write_pdf,
};
use gs_model::presets::tshirt_graded;
use gs_sim::{CpuSolver, Solver, prepare_simulation};

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("Zielordner angeben"));
    std::fs::create_dir_all(&dir).unwrap();
    let src = tshirt_graded();
    let opts = PatternOptions {
        sizes: (0..src.grading.as_ref().unwrap().sizes.len()).collect(),
        ..Default::default()
    };
    let sheet = pattern_sheet(&src, &opts);
    std::fs::write(dir.join("gs-tshirt-astm.dxf"), write_dxf(&sheet)).unwrap();
    let (dxf, rul) = write_dxf_aama(&sheet, "gs-tshirt-aama");
    std::fs::write(dir.join("gs-tshirt-aama.dxf"), dxf).unwrap();
    std::fs::write(dir.join("gs-tshirt-aama.rul"), rul).unwrap();
    // Plotter und PDF tragen keine Größenstaffel: nur die Grundgröße, wie
    // es andere Programme auch ausgeben (Größen laufen über DXF).
    let base = src.grading.as_ref().unwrap().base;
    let one = pattern_sheet(
        &src,
        &PatternOptions {
            sizes: vec![base],
            ..Default::default()
        },
    );
    std::fs::write(dir.join("gs-tshirt.plt"), write_hpgl(&one)).unwrap();
    std::fs::write(
        dir.join("gs-tshirt.pdf"),
        write_pdf(&one, PdfPaper::Plotter),
    )
    .unwrap();
    let avatar = build_mannequin();
    let prep = prepare_simulation(&src, &avatar);
    let mut s = CpuSolver::new(prep.setup.clone(), Sdf::for_avatar(&avatar));
    s.step(300, 1.0 / 60.0);
    let pos = s.positions();
    let o = gs_export::obj::write_garment_obj(
        &src,
        &prep.mesh,
        &pos,
        ObjUnit::Millimeter,
        "gs-tshirt.mtl",
    );
    std::fs::write(dir.join("gs-tshirt.obj"), o.obj).unwrap();
    std::fs::write(dir.join("gs-tshirt.mtl"), o.mtl).unwrap();
    let f = gs_export::fbx::write_garment_fbx_binary(&src, &prep.mesh, &pos, ObjUnit::Centimeter);
    std::fs::write(dir.join("gs-tshirt.fbx"), f).unwrap();
    let f = gs_export::fbx::write_garment_fbx(&src, &prep.mesh, &pos, ObjUnit::Centimeter);
    std::fs::write(dir.join("gs-tshirt-ascii.fbx"), f).unwrap();
    let glb =
        gs_export::export_garment_glb(&src, &prep.mesh, &pos, Some(&avatar), &Default::default());
    std::fs::write(dir.join("gs-tshirt.glb"), glb).unwrap();
    println!("Geschrieben nach {}", dir.display());
}
