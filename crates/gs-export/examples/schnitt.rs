//! Schreibt die Vorlagen als DXF, PDF und SVG: `cargo run -p gs-export --example schnitt -- <Ordner>`

use gs_export::pattern::{
    PatternOptions, PdfPaper, pattern_sheet, write_dxf, write_pdf, write_svg,
};
use gs_model::presets::{skirt_project, tshirt_graded};

fn main() -> std::io::Result<()> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    std::fs::create_dir_all(&dir)?;
    let shirt = tshirt_graded();
    let all = PatternOptions {
        sizes: (0..shirt.grading.as_ref().unwrap().sizes.len()).collect(),
        ..Default::default()
    };
    let one = PatternOptions::default();
    for (name, project, opts) in [
        ("tshirt-groessensatz", &shirt, &all),
        ("tshirt-38", &shirt, &one),
        ("rock", &skirt_project(), &one),
    ] {
        let sheet = pattern_sheet(project, opts);
        std::fs::write(dir.join(format!("{name}.dxf")), write_dxf(&sheet))?;
        std::fs::write(dir.join(format!("{name}.svg")), write_svg(&sheet))?;
        std::fs::write(
            dir.join(format!("{name}-a4.pdf")),
            write_pdf(&sheet, PdfPaper::A4Tiles),
        )?;
        std::fs::write(
            dir.join(format!("{name}-plotter.pdf")),
            write_pdf(&sheet, PdfPaper::Plotter),
        )?;
        println!(
            "{name}: {} Teile, {:.0} × {:.0} mm",
            sheet.pieces.len(),
            sheet.width,
            sheet.height
        );
    }
    Ok(())
}
