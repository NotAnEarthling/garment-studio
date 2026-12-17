//! Farbvarianten und Stückliste in den Eigenschaften.

use crate::app::GarmentApp;
use gs_model::bom::bill_of_materials;
use gs_model::{Command, Project};

fn num(v: f64, d: usize) -> String {
    format!("{v:.d$}").replace('.', ",")
}

impl GarmentApp {
    pub fn production_panel(&mut self, ui: &mut egui::Ui, project: &Project) {
        egui::CollapsingHeader::new(format!("Farbvarianten ({})", project.colorways.len()))
            .id_salt("farbvarianten")
            .show(ui, |ui| {
                ui.weak(
                    "Speichert Farben, Muster und Motive als Variante. Übernehmen setzt sie \
                     wieder; der Schnitt bleibt gleich.",
                );
                for c in &project.colorways {
                    ui.horizontal(|ui| {
                        let current = c.design == project.design;
                        ui.label(if current {
                            egui::RichText::new(&c.name).strong()
                        } else {
                            egui::RichText::new(&c.name)
                        });
                        if ui.small_button("Übernehmen").clicked() {
                            self.run(Command::ApplyColorway(c.id.clone()));
                        }
                        if ui
                            .small_button("Überschreiben")
                            .on_hover_text("Speichert die aktuellen Farben in dieser Variante.")
                            .clicked()
                        {
                            self.run(Command::SaveColorway {
                                id: c.id.clone(),
                                name: c.name.clone(),
                            });
                        }
                        if ui.small_button("Entfernen").clicked() {
                            self.run(Command::RemoveColorway(c.id.clone()));
                        }
                    });
                }
                let name_id = ui.make_persistent_id("neue_farbvariante");
                let mut name: String = ui
                    .data(|d| d.get_temp(name_id))
                    .unwrap_or_else(|| format!("Variante {}", project.colorways.len() + 1));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut name).desired_width(120.0));
                    if ui.button("Als neue Variante speichern").clicked() {
                        let id = project.fresh_id("farbe");
                        if self.run(Command::SaveColorway {
                            id,
                            name: name.clone(),
                        }) {
                            name = format!("Variante {}", project.colorways.len() + 2);
                        }
                    }
                });
                ui.data_mut(|d| d.insert_temp(name_id, name));
            });
        if ui
            .button("Strickstoff …")
            .on_hover_text(
                "Strickstoff aus einer Maschenprobe (Garn, Teilung, Maschenbild) anlegen.",
            )
            .clicked()
            && self.knit.is_none()
        {
            self.knit = Some(gs_model::knit::KnitSwatch::jersey());
        }
        if ui
            .button("UV-Editor …")
            .on_hover_text("Lage der Teile im UV-Raum für Texturen und den Export.")
            .clicked()
        {
            self.uv_open = true;
        }
        if ui
            .button("Animation …")
            .on_hover_text("Haltungen der Figur zu Zeitpunkten, Stoff folgt der Bewegung.")
            .clicked()
        {
            self.animation_open = true;
        }
        egui::CollapsingHeader::new("Stückliste")
            .id_salt("stueckliste")
            .show(ui, |ui| {
                let bom = bill_of_materials(&gs_model::grading::active(project));
                if bom.lines.is_empty() {
                    ui.weak("Noch keine Teile.");
                    return;
                }
                egui::Grid::new("bom").striped(true).show(ui, |ui| {
                    for l in &bom.lines {
                        ui.label(l.group);
                        ui.label(&l.item);
                        let d = if l.unit == "Stück" { 0 } else { 2 };
                        ui.label(format!("{} {}", num(l.quantity, d), l.unit));
                        ui.label(format!("{} g", num(l.grams, 1)));
                        ui.end_row();
                    }
                    ui.label("");
                    ui.strong("Gewicht gesamt");
                    ui.label("");
                    ui.strong(format!("{} g", num(bom.total_grams(), 0)));
                    ui.end_row();
                });
                ui.weak("Stoff als Nettofläche der Teile, ohne Nahtzugabe und Verschnitt.");
                if ui.button("Als CSV speichern …").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("CSV", &["csv"])
                        .set_file_name(format!("{} Stückliste.csv", project.name))
                        .save_file()
                {
                    self.status = match std::fs::write(&path, bom.to_csv()) {
                        Ok(()) => format!("Stückliste gespeichert: {}", path.display()),
                        Err(e) => format!("Speichern fehlgeschlagen: {e}"),
                    };
                }
            });
    }
}
