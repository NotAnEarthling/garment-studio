//! Garment Studio: Schnittteile zeichnen, vernähen, auf der GPU drapieren und als GLB exportieren.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod animation_panel;
mod app;
mod avatar_panel;
mod design_panel;
mod export_panel;
mod finishing_panel;
mod grading_panel;
mod interchange;
mod knit_panel;
mod library_panel;
mod maps_panel;
mod measures_panel;
mod pattern_panel;
mod pattern_view;
mod production_panel;
mod remote;
mod sim;
mod trims_panel;
mod uv_panel;
mod view3d;

fn main() -> eframe::Result {
    env_logger::init();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Garment Studio")
            .with_inner_size([1500.0, 900.0])
            .with_min_inner_size([900.0, 560.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "Garment Studio",
        options,
        Box::new(|cc| Ok(Box::new(app::GarmentApp::new(cc)?))),
    )
}

#[cfg(test)]
mod tests {
    /// Alle Quelltexte der Oberfläche (`src/**/*.rs`).
    fn sources() -> Vec<String> {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let path = e.unwrap().path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|x| x == "rs") {
                    out.push(std::fs::read_to_string(&path).unwrap());
                }
            }
        }
        let mut out = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut out,
        );
        out
    }

    /// Nicht-ASCII-Zeichen in Zeichenketten-Literalen (ohne Kommentare).
    fn literal_chars(src: &str) -> Vec<char> {
        let mut out = Vec::new();
        for line in src.lines() {
            let code = line.trim_start();
            if code.starts_with("//") {
                continue;
            }
            let mut inside = false;
            let mut escaped = false;
            for c in code.chars() {
                if inside {
                    if escaped {
                        escaped = false;
                    } else if c == '\\' {
                        escaped = true;
                    } else if c == '"' {
                        inside = false;
                    } else if !c.is_ascii() {
                        out.push(c);
                    }
                } else if c == '"' {
                    inside = true;
                }
            }
        }
        out
    }

    /// Jedes Zeichen in den Texten der Oberfläche muss in den eingebauten Schriften vorkommen,
    /// sonst zeigt egui ein leeres Kästchen.
    #[test]
    fn alle_zeichen_der_oberflaeche_sind_in_der_schrift() {
        let ctx = egui::Context::default();
        // Die Texturänderungen bewusst verwerfen: egui 0.38 meldet sonst im
        // Debug-Build beim Wegwerfen unbearbeitete Änderungen.
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        let font = egui::FontId::proportional(14.0);
        let sources = sources();
        assert!(sources.len() >= 8, "Quelltexte nicht gefunden");
        let mut missing: Vec<char> = sources
            .iter()
            .flat_map(|s| literal_chars(s))
            .filter(|&c| !ctx.fonts_mut(|f| f.has_glyph(&font, c)))
            .collect();
        missing.sort_unstable();
        missing.dedup();
        assert!(missing.is_empty(), "Zeichen ohne Glyphe: {missing:?}");
    }
}
