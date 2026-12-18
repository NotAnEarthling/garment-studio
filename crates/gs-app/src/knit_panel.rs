//! Fenster „Strickstoff“: Maschenprobe bearbeiten und als Stoff anlegen.

use crate::app::GarmentApp;
use gs_model::Command;
use gs_model::knit::Stitch;

fn num(v: f64, d: usize) -> String {
    format!("{v:.d$}").replace('.', ",")
}

impl GarmentApp {
    pub fn knit_window(&mut self, ctx: &egui::Context) {
        let Some(mut s) = self.knit.clone() else {
            return;
        };
        let mut open = true;
        let mut create = false;
        let mut texture = false;
        egui::Window::new("Strickstoff aus Maschenprobe")
            .open(&mut open)
            .default_width(380.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Vorlage:");
                    use Stitch::*;
                    for (name, rows) in [
                        ("Jersey", vec![vec![Front; 2]; 2]),
                        ("Rippe 1:1", vec![vec![Front, Back]; 2]),
                        ("Rippe 2:2", vec![vec![Front, Front, Back, Back]; 2]),
                        ("Links-Links", vec![vec![Front; 2], vec![Back; 2]]),
                        ("Perlfang", vec![vec![Front, Tuck], vec![Tuck, Front]]),
                    ] {
                        if ui.small_button(name).clicked() {
                            s.stitches = rows;
                        }
                    }
                });
                let (mut rows, mut cols) =
                    (s.stitches.len(), s.stitches.first().map_or(1, |r| r.len()));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut cols)
                            .range(1..=12)
                            .prefix("Stäbchen "),
                    );
                    ui.add(
                        egui::DragValue::new(&mut rows)
                            .range(1..=12)
                            .prefix("Reihen "),
                    );
                });
                s.stitches.resize(rows, vec![Stitch::Front; cols]);
                for r in &mut s.stitches {
                    r.resize(cols, Stitch::Front);
                }
                ui.weak("Feld anklicken wechselt: V rechts · – links · T Fang · · Flottung");
                egui::Grid::new("maschen")
                    .spacing([2.0, 2.0])
                    .show(ui, |ui| {
                        for r in &mut s.stitches {
                            for st in r.iter_mut() {
                                if ui
                                    .add_sized([22.0, 22.0], egui::Button::new(st.symbol()))
                                    .on_hover_text(st.label())
                                    .clicked()
                                {
                                    let k = Stitch::ALL.iter().position(|x| x == st).unwrap_or(0);
                                    *st = Stitch::ALL[(k + 1) % Stitch::ALL.len()];
                                }
                            }
                            ui.end_row();
                        }
                    });
                ui.add(egui::Slider::new(&mut s.yarn_mm, 0.1..=4.0).text("Garn (mm)"));
                ui.add(
                    egui::Slider::new(&mut s.gauge, 3.0..=40.0).text("Teilung (Nadeln je Zoll)"),
                );
                ui.add(egui::Slider::new(&mut s.tightness, 0.0..=1.0).text("Festigkeit"));
                let r = s.fabric("vorschau", "Vorschau");
                let f = &r.fabric;
                ui.separator();
                ui.label(format!(
                    "{} tex · Maschenlänge {} mm · {} Stäbchen und {} Reihen je cm",
                    num(r.tex, 0),
                    num(r.loop_mm, 1),
                    num(r.wales_per_cm, 1),
                    num(r.courses_per_cm, 1)
                ));
                ui.label(format!(
                    "{} g/m² · Dicke {} mm · Zug längs {} / quer {} N/m · Biegung {} µN·m",
                    num(f.density, 0),
                    num(f.thickness, 1),
                    num(f.stretch_warp, 0),
                    num(f.stretch_weft, 0),
                    num(f.bend_warp, 2)
                ));
                ui.weak("Geschätzt aus der Maschengeometrie, ausgehend vom Baumwolljersey.");
                ui.horizontal(|ui| {
                    create = ui.button("Als Stoff anlegen").clicked();
                    texture = ui
                        .button("Maschenbild auflegen")
                        .on_hover_text("Legt das Maschenbild maßstabsgetreu als Muster auf das gewählte Teil (ohne Auswahl: auf alle Teile aus Strickstoff, sonst auf alle).")
                        .clicked();
                });
            });
        if create {
            let project = self.history.present().clone();
            let id = project.fresh_id("strick");
            let n = project
                .fabrics
                .iter()
                .filter(|f| f.id.starts_with("strick"))
                .count()
                + 1;
            let f = s.fabric(&id, &format!("Strickstoff {n}")).fabric;
            if self.run(Command::AddFabric(f)) {
                self.status = format!("Strickstoff {n} angelegt; im Stoffmenü des Teils wählbar.");
            }
        }
        if texture {
            self.status = match self.apply_knit_texture(&s) {
                Ok(m) | Err(m) => m,
            };
        }
        self.knit = open.then_some(s);
    }

    /// Maschenbild als Bilddatei speichern (neben der Projektdatei, sonst im temporären
    /// Ordner) und als Allover-Muster auflegen.
    fn apply_knit_texture(&mut self, s: &gs_model::knit::KnitSwatch) -> Result<String, String> {
        let project = self.history.present().clone();
        let pieces: Vec<String> = match &self.selected_piece {
            Some(id) => vec![id.clone()],
            None => project
                .pieces
                .iter()
                .filter(|p| p.fabric_id.starts_with("strick"))
                .map(|p| p.id.clone())
                .collect(),
        };
        let color = pieces
            .first()
            .and_then(|id| project.design.color_of(id))
            .unwrap_or([214, 208, 196]);
        let (img, tile) = gs_render::knit::knit_texture(s, color);
        let dir = match &self.file_path {
            Some(p) => p.parent().map(|d| d.to_path_buf()).unwrap_or_default(),
            None => std::env::temp_dir().join("garment-studio"),
        };
        std::fs::create_dir_all(&dir).map_err(|e| format!("Ordner fehlt: {e}"))?;
        let n = project.design.patterns.len() + 1;
        let file = dir.join(format!("maschenbild-{n}.png"));
        img.save(&file)
            .map_err(|e| format!("Maschenbild nicht gespeichert: {e}"))?;
        // neben der Projektdatei relativ ablegen, damit das Projekt verschiebbar bleibt
        let image = if self.file_path.is_some() {
            file.file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            file.display().to_string()
        };
        let mut design = project.design.clone();
        design.patterns.push(gs_model::FabricPattern {
            image,
            tile,
            rotation: 0.0,
            offset: [0.0, 0.0],
            opacity: 1.0,
            pieces: pieces.clone(),
        });
        if !self.run(Command::SetDesign(design)) {
            return Err("Muster nicht übernommen".into());
        }
        Ok(format!(
            "Maschenbild ({tile:.1} mm je Rapport) aufgelegt auf {}; sichtbar im Easy-Design und in Bildern.",
            if pieces.is_empty() {
                "alle Teile".to_string()
            } else {
                pieces.join(", ")
            }
        ))
    }
}
