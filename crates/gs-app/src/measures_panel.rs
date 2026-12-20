//! Maßtabelle: Maßpunkte am Schnitt, je Größe und auf Wunsch am drapierten Stoff.

use crate::app::GarmentApp;
use gs_model::grading::graded;
use gs_model::{Command, MeasureKind, Project};

/// Länge in cm mit deutschem Komma.
fn cm(mm: f64) -> String {
    format!("{:.1}", mm / 10.0).replace('.', ",")
}

impl GarmentApp {
    /// Abschnitt „Maßtabelle“ in den Eigenschaften.
    pub fn measures_panel(&mut self, ui: &mut egui::Ui, project: &Project) {
        let id_3d = ui.make_persistent_id("masse_3d");
        egui::CollapsingHeader::new(format!("Maßtabelle ({})", project.measures.len()))
            .id_salt("masstabelle")
            .default_open(!project.measures.is_empty())
            .show(ui, |ui| {
                if project.measures.is_empty() {
                    ui.weak(
                        "Mit dem Werkzeug Maßpunkt (A) zwei Stellen auf Kanten eines Teils \
                         anklicken; mit Umschalt beim zweiten Klick wird entlang der Kontur \
                         gemessen.",
                    );
                    return;
                }
                let active = gs_model::grading::active(project);
                let sizes: Vec<(String, Project)> = project
                    .grading
                    .as_ref()
                    .map(|g| {
                        (0..g.sizes.len())
                            .map(|k| (g.sizes[k].name.clone(), graded(project, k)))
                            .collect()
                    })
                    .unwrap_or_default();
                let measured: Option<Vec<(String, f64)>> = ui.data(|d| d.get_temp(id_3d));
                for m in &project.measures {
                    ui.horizontal(|ui| {
                        let mut name = m.name.clone();
                        let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(110.0));
                        if r.lost_focus() && name != m.name && !name.trim().is_empty() {
                            let mut e = m.clone();
                            e.name = name.trim().to_string();
                            self.run(Command::SetMeasure(e));
                        }
                        let len = m.length(&active).map_or("–".into(), cm);
                        let kind = match m.kind {
                            MeasureKind::Straight => "gerade",
                            MeasureKind::Along => "Kontur",
                        };
                        ui.label(format!("{len} cm"))
                            .on_hover_text(format!("{kind}, am Schnitt der gewählten Größe"));
                        if let Some(v) = measured
                            .as_ref()
                            .and_then(|v| v.iter().find(|(id, _)| id == &m.id))
                        {
                            ui.weak(format!("3D {} cm", cm(v.1)))
                                .on_hover_text("am drapierten Stoff gemessen");
                        }
                        if ui.small_button("Entfernen").clicked() {
                            self.run(Command::RemoveMeasure(m.id.clone()));
                        }
                    });
                    if !sizes.is_empty() {
                        let row: Vec<String> = sizes
                            .iter()
                            .map(|(n, p)| format!("{n} {}", m.length(p).map_or("–".into(), cm)))
                            .collect();
                        ui.weak(row.join(" · "));
                    }
                }
                ui.horizontal(|ui| {
                    let can = self.sim.is_some();
                    if ui
                        .add_enabled(can, egui::Button::new("Am Stoff messen (3D)"))
                        .on_hover_text(
                            "Misst jede Strecke über die Oberfläche des drapierten Stoffs, \
                             wie ein Maßband am Kleidungsstück.",
                        )
                        .clicked()
                        && let Some(sim) = &mut self.sim
                    {
                        let x = sim.positions();
                        let built = sim.built_from.clone();
                        let v: Vec<(String, f64)> = project
                            .measures
                            .iter()
                            .filter_map(|m| {
                                gs_mesh::trims::measure_length_3d(&built, &sim.prep.mesh, &x, m)
                                    .map(|l| (m.id.clone(), l))
                            })
                            .collect();
                        ui.data_mut(|d| d.insert_temp(id_3d, v));
                    }
                    if measured.is_some() && ui.small_button("3D-Werte ausblenden").clicked() {
                        ui.data_mut(|d| d.remove::<Vec<(String, f64)>>(id_3d));
                    }
                });
            });
    }
}
