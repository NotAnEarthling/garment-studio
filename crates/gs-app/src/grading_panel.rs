//! Größensatz in den Eigenschaften: anlegen, Größe wählen (die Figur kann
//! mitwechseln), Schrittwerte und Gradierregeln je Teil und Punkt.

use crate::app::GarmentApp;
use gs_model::{Command, GradeSize, Grading, Piece, Project};

/// Vorlagen für Größensätze.
fn grading_presets() -> Vec<(&'static str, Grading)> {
    let mut men = Grading::even(&["44", "46", "48", "50", "52", "54", "56"], 3);
    men.sizes[0].step = -3.0;
    vec![
        ("Damen 34–46", Grading::women()),
        ("Herren 44–56", men),
        (
            "XS–XXL",
            Grading::even(&["XS", "S", "M", "L", "XL", "XXL"], 2),
        ),
    ]
}

impl GarmentApp {
    /// Abschnitt „Größen“ oben in den Eigenschaften.
    pub fn sizes_panel(&mut self, ui: &mut egui::Ui, project: &Project) {
        egui::CollapsingHeader::new("Größen")
            .id_salt("groessen")
            .default_open(true)
            .show(ui, |ui| match &project.grading {
                None => {
                    ui.label("Nur die gezeichnete Größe. Ein Größensatz gradiert den Schnitt.");
                    ui.horizontal_wrapped(|ui| {
                        for (label, g) in grading_presets() {
                            if ui
                                .button(format!("{label} anlegen"))
                                .on_hover_text(
                                    "Legt den Größensatz an. Teile ohne Regeln bekommen \
                                     proportionale Regeln (Breite und Länge je Größe).",
                                )
                                .clicked()
                            {
                                self.run(Command::SetGrading(Some(g)));
                                for pc in &project.pieces {
                                    if !gs_model::grading::has_rules(pc) {
                                        let (w, l) = default_rule(pc);
                                        self.run(Command::AutoGrade {
                                            id: pc.id.clone(),
                                            width: w,
                                            length: l,
                                        });
                                    }
                                }
                                self.status = format!("Größensatz {label} angelegt");
                            }
                        }
                    });
                }
                Some(g) => {
                    let g = g.clone();
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Größe");
                        for (i, s) in g.sizes.iter().enumerate() {
                            let text = if i == g.base {
                                egui::RichText::new(&s.name).underline()
                            } else {
                                egui::RichText::new(&s.name)
                            };
                            if ui
                                .selectable_label(i == g.active, text)
                                .on_hover_text(if i == g.base {
                                    "Grundgröße (gezeichnet)"
                                } else {
                                    "simulieren und anzeigen"
                                })
                                .clicked()
                                && i != g.active
                            {
                                self.choose_size(i, &s.name);
                            }
                        }
                    });
                    ui.checkbox(&mut self.size_moves_figure, "Figur wechselt mit der Größe")
                        .on_hover_text(
                            "Stellt die Menschenfigur auf dieselbe Konfektionsgröße \
                             (Brust, Taille, Hüfte nach Größentabelle).",
                        );
                    let mut show = !self.pattern.hide_nest;
                    ui.checkbox(&mut show, "Größensatz im Schnitt zeigen");
                    self.pattern.hide_nest = !show;
                    if g.active != g.base {
                        ui.weak(format!(
                            "Bearbeitet wird die Grundgröße {}; die Simulation zeigt {}.",
                            g.base_name(),
                            g.active_name()
                        ));
                    }
                    egui::CollapsingHeader::new("Schritte bearbeiten")
                        .id_salt("schritte")
                        .show(ui, |ui| self.steps_editor(ui, &g));
                    if ui.button("Größensatz entfernen").clicked() {
                        self.run(Command::SetGrading(None));
                    }
                }
            });
    }

    fn steps_editor(&mut self, ui: &mut egui::Ui, g: &Grading) {
        ui.weak("Schritt = Größensprünge gegenüber der Grundgröße (1,5 für einen großen Sprung).");
        let mut next = g.clone();
        let mut remove = None;
        egui::Grid::new("schrittliste")
            .num_columns(4)
            .show(ui, |ui| {
                for (i, s) in next.sizes.iter_mut().enumerate() {
                    ui.add(egui::TextEdit::singleline(&mut s.name).desired_width(48.0));
                    ui.add_enabled(
                        i != g.base,
                        egui::DragValue::new(&mut s.step)
                            .speed(0.05)
                            .max_decimals(2),
                    );
                    ui.radio_value(&mut next.base, i, "Grund");
                    if ui.small_button("×").clicked() && g.sizes.len() > 1 && i != g.base {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
            });
        if let Some(i) = remove {
            next.sizes.remove(i);
            if next.base > i {
                next.base -= 1;
            }
            next.active = next.base;
        }
        if ui.small_button("+ Größe").clicked() {
            let last = next.sizes.last().map_or(0.0, |s| s.step);
            next.sizes.push(GradeSize {
                name: format!("{}", next.sizes.len() + 1),
                step: last + 1.0,
            });
        }
        if next != *g && !ui.ctx().egui_is_using_pointer() && !ui.ctx().egui_wants_keyboard_input()
        {
            self.run(Command::SetGrading(Some(next)));
        }
    }

    /// Wechselt die angezeigte Größe; die Menschenfigur folgt auf Wunsch.
    pub fn choose_size(&mut self, index: usize, name: &str) {
        if !self.run(Command::SetActiveSize(index)) {
            return;
        }
        self.status = format!("Größe {name}");
        let human = self.avatar.indices == self.avatar_panel.avatar().indices;
        if self.size_moves_figure && human {
            match self.avatar_panel.dress_size(name) {
                Some((a, prop)) => {
                    self.status =
                        format!("Größe {name}, Figur auf Konfektionsgröße {name} gestellt");
                    self.set_avatar(a, prop);
                }
                None => {
                    self.status =
                        format!("Größe {name}: keine passende Konfektionsgröße für die Figur");
                }
            }
        }
    }

    /// Gradierregeln des gewählten Teils und Punkts (im Abschnitt „Konstruktion“).
    pub fn grade_rules(&mut self, ui: &mut egui::Ui, project: &Project, pc: &Piece) {
        let Some(g) = &project.grading else { return };
        ui.separator();
        ui.label(format!(
            "Gradierung (je Größe, Grundgröße {})",
            g.base_name()
        ));
        let id = ui.make_persistent_id(("gradiermass", &pc.id));
        let (mut w, mut l) = ui
            .data(|d| d.get_temp::<(f64, f64)>(id))
            .unwrap_or_else(|| default_rule(pc));
        ui.horizontal(|ui| {
            ui.label("Breite +");
            ui.add(egui::DragValue::new(&mut w).speed(0.5).suffix(" mm"));
            ui.label("Länge +");
            ui.add(egui::DragValue::new(&mut l).speed(0.5).suffix(" mm"));
        });
        ui.data_mut(|d| d.insert_temp(id, (w, l)));
        if ui
            .button("Proportional gradieren")
            .on_hover_text(
                "Setzt die Regeln aller Punkte: ganze Breite und Länge wachsen je Größe um \
                 diese Maße, die Oberkante bleibt stehen.",
            )
            .clicked()
        {
            self.run(Command::AutoGrade {
                id: pc.id.clone(),
                width: w,
                length: l,
            });
        }
        if let Some(i) = self.selected_point.filter(|&i| i < pc.outline.len()) {
            let pt = &pc.outline[i];
            let mut has = pt.grade.is_some();
            let mut d = pt.grade.unwrap_or([0.0; 2]);
            ui.horizontal(|ui| {
                ui.checkbox(&mut has, format!("Punkt {i}"));
                ui.label("x");
                ui.add_enabled(
                    has,
                    egui::DragValue::new(&mut d[0]).speed(0.2).suffix(" mm"),
                );
                ui.label("y");
                ui.add_enabled(
                    has,
                    egui::DragValue::new(&mut d[1]).speed(0.2).suffix(" mm"),
                );
            });
            let next = has.then_some(d);
            if next != pt.grade && !ui.ctx().egui_is_using_pointer() {
                self.run(Command::SetGrade {
                    id: pc.id.clone(),
                    index: i,
                    grade: next,
                });
            }
        }
    }
}

/// Vorschlag für proportionale Regeln: Ärmel und schmale Teile wachsen weniger.
fn default_rule(pc: &Piece) -> (f64, f64) {
    let b = gs_model::geometry::bounds(&gs_model::geometry::outline_polygon(&pc.outline, 8));
    let w = b.max_x - b.min_x;
    if w < 420.0 { (8.0, 5.0) } else { (20.0, 6.0) }
}
