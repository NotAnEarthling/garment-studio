//! Fenster „Schnitt ausgeben“: DXF, PDF (A4-Kacheln oder Plotter) und SVG,
//! in einer oder mehreren Größen.

use crate::app::GarmentApp;
use gs_export::pattern::{
    PatternOptions, PdfPaper, pattern_sheet, write_dxf, write_pdf, write_svg,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PatternFormat {
    Dxf,
    PdfA4,
    PdfPlotter,
    Svg,
}

impl PatternFormat {
    pub const ALL: [PatternFormat; 4] = [Self::PdfA4, Self::PdfPlotter, Self::Dxf, Self::Svg];
    pub fn label(self) -> &'static str {
        match self {
            Self::Dxf => "DXF (Schnitt-CAD, Ebenen nach ASTM/AAMA)",
            Self::PdfA4 => "PDF auf A4 (zum Zusammenkleben)",
            Self::PdfPlotter => "PDF als ein Blatt (Plotter)",
            Self::Svg => "SVG (Vektorgrafik)",
        }
    }
    pub fn extension(self) -> &'static str {
        match self {
            Self::Dxf => "dxf",
            Self::PdfA4 | Self::PdfPlotter => "pdf",
            Self::Svg => "svg",
        }
    }
}

pub struct PatternExport {
    pub open: bool,
    pub format: PatternFormat,
    /// gewählte Größen (Index in den Größensatz)
    pub sizes: Vec<bool>,
    pub allowance: bool,
    pub sheet_width: f64,
}

impl Default for PatternExport {
    fn default() -> Self {
        Self {
            open: false,
            format: PatternFormat::PdfA4,
            sizes: vec![],
            allowance: true,
            sheet_width: 1500.0,
        }
    }
}

impl PatternExport {
    /// Datei im gewählten Format.
    pub fn render(&self, project: &gs_model::Project) -> (Vec<u8>, usize) {
        let opts = PatternOptions {
            sizes: self
                .sizes
                .iter()
                .enumerate()
                .filter_map(|(i, &on)| on.then_some(i))
                .collect(),
            allowance: self.allowance,
            sheet_width: self.sheet_width,
            ..Default::default()
        };
        let sheet = pattern_sheet(project, &opts);
        let n = sheet.pieces.len();
        let data = match self.format {
            PatternFormat::Dxf => write_dxf(&sheet),
            PatternFormat::PdfA4 => write_pdf(&sheet, PdfPaper::A4Tiles),
            PatternFormat::PdfPlotter => write_pdf(&sheet, PdfPaper::Plotter),
            PatternFormat::Svg => write_svg(&sheet).into_bytes(),
        };
        (data, n)
    }
}

impl GarmentApp {
    pub fn pattern_export_window(&mut self, ctx: &egui::Context) {
        if !self.export.open {
            return;
        }
        let project = self.history.present().clone();
        let mut open = true;
        let mut save = false;
        egui::Window::new("Schnitt ausgeben")
            .open(&mut open)
            .default_width(320.0)
            .resizable(false)
            .show(ctx, |ui| {
                let e = &mut self.export;
                for f in PatternFormat::ALL {
                    ui.radio_value(&mut e.format, f, f.label());
                }
                ui.separator();
                if let Some(g) = &project.grading {
                    if e.sizes.len() != g.sizes.len() {
                        e.sizes = (0..g.sizes.len()).map(|i| i == g.active).collect();
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Größen");
                        for (i, s) in g.sizes.iter().enumerate() {
                            ui.checkbox(&mut e.sizes[i], &s.name);
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.small_button("alle").clicked() {
                            e.sizes.iter_mut().for_each(|s| *s = true);
                        }
                        if ui.small_button("nur aktive").clicked() {
                            for (i, s) in e.sizes.iter_mut().enumerate() {
                                *s = i == g.active;
                            }
                        }
                    });
                    if e.sizes.iter().filter(|s| **s).count() > 1 {
                        ui.weak("Mehrere Größen liegen als Größensatz übereinander, je Größe eine Farbe.");
                    }
                } else {
                    e.sizes.clear();
                }
                ui.checkbox(&mut e.allowance, "Schnittkante mit Nahtzugabe")
                    .on_hover_text("Aus: nur die Nählinie wird ausgegeben");
                ui.add(
                    egui::Slider::new(&mut e.sheet_width, 600.0..=2000.0)
                        .text("Breite der Anordnung")
                        .suffix(" mm"),
                )
                .on_hover_text("Stoffbreite bzw. Plotterbreite; die Teile werden in Reihen gelegt");
                ui.separator();
                save = ui.button("Speichern …").clicked();
            });
        self.export.open = open;
        if save {
            let fmt = self.export.format;
            let Some(path) = rfd::FileDialog::new()
                .add_filter(fmt.extension().to_uppercase(), &[fmt.extension()])
                .set_file_name(format!("{}.{}", project.name, fmt.extension()))
                .save_file()
            else {
                return;
            };
            let (data, n) = self.export.render(&project);
            self.status = match std::fs::write(&path, &data) {
                Ok(()) => format!(
                    "Schnitt ausgegeben: {} ({n} Teile, {} KB)",
                    path.display(),
                    data.len().div_ceil(1024)
                ),
                Err(e) => format!("Ausgabe fehlgeschlagen: {e}"),
            };
            self.export.open = false;
        }
    }
}
