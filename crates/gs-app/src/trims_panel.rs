//! Zubehör in den Eigenschaften: Liste aller Steppnähte, Knöpfe, Knopflöcher und
//! Reißverschlüsse, Einstellungen des gewählten Stücks.

use crate::app::GarmentApp;
use crate::pattern_view::{trim_label, trim_piece};
use gs_model::trims::Rgb;
use gs_model::{ButtonStyle, Command, Project, SeamSide, Trim};

/// Schieberegler, der erst beim Loslassen (oder bei Tastatureingabe) übernimmt.
fn slider(
    ui: &mut egui::Ui,
    v: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    label: &str,
    unit: &str,
) -> bool {
    let before = *v;
    let r = ui.add(
        egui::Slider::new(v, range)
            .text(label)
            .suffix(unit)
            .clamping(egui::SliderClamping::Never),
    );
    r.drag_stopped() || (*v != before && !ui.ctx().egui_is_using_pointer())
}

fn color(ui: &mut egui::Ui, c: &mut Rgb, label: &str) -> bool {
    ui.horizontal(|ui| {
        let r = ui.color_edit_button_srgb(c);
        ui.label(label);
        r.changed()
    })
    .inner
}

fn reversed(s: &SeamSide) -> SeamSide {
    SeamSide {
        from: s.to,
        to: s.from,
        ..s.clone()
    }
}

impl GarmentApp {
    pub fn trims_panel(&mut self, ui: &mut egui::Ui, project: &Project) {
        ui.heading("Zubehör");
        let t = &project.trims;
        if t.is_empty() {
            ui.weak("Noch keins. Werkzeuge Steppnaht (T), Knopf (B), Knopfloch (H), Reißverschluss (Z), Heften (J).");
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("zubehoer")
            .max_height(160.0)
            .show(ui, |ui| {
                let ids: Vec<String> = t.ids().map(str::to_string).collect();
                for id in ids {
                    ui.horizontal(|ui| {
                        let sel = self.selected_trim.as_deref() == Some(id.as_str());
                        if ui.selectable_label(sel, trim_label(project, &id)).clicked() {
                            self.selected_trim = Some(id.clone());
                            self.selected_piece = trim_piece(project, &id);
                            self.selected_point = None;
                        }
                        if ui.small_button("×").on_hover_text("Entfernen").clicked() {
                            self.run(Command::RemoveTrim(id.clone()));
                            if sel {
                                self.selected_trim = None;
                            }
                        }
                    });
                }
            });
        let Some(id) = self.selected_trim.clone() else {
            return;
        };
        ui.separator();
        if let Some(x) = t.topstitches.iter().find(|x| x.id == id) {
            ui.label(egui::RichText::new("Steppnaht").strong());
            let mut e = x.clone();
            let mut go = false;
            go |= slider(ui, &mut e.inset, 0.0..=40.0, "Abstand zur Kante", " mm");
            let mut rows = e.rows as f64;
            go |= slider(ui, &mut rows, 1.0..=3.0, "Reihen", "");
            e.rows = rows.round() as u32;
            if e.rows > 1 {
                go |= slider(ui, &mut e.row_gap, 2.0..=40.0, "Reihenabstand", " mm");
            }
            go |= slider(ui, &mut e.stitch_length, 1.5..=8.0, "Stichlänge", " mm");
            go |= slider(ui, &mut e.thread, 0.3..=2.0, "Fadenstärke", " mm");
            go |= color(ui, &mut e.color, "Garnfarbe");
            if go && e != *x {
                self.run(Command::SetTrim(Trim::Topstitch(e)));
            }
        } else if let Some(x) = t.tacks.iter().find(|x| x.id == id) {
            ui.label(egui::RichText::new("Heftstich").strong());
            let mut e = x.clone();
            let mut go = false;
            go |= slider(ui, &mut e.length, 0.0..=100.0, "Fadenlänge", " mm");
            go |= slider(ui, &mut e.strength, 0.0..=1.0, "Heftstärke", "");
            if go && e != *x {
                self.run(Command::SetTrim(Trim::Tack(e)));
            }
        } else if let Some(x) = t.lacings.iter().find(|x| x.id == id) {
            ui.label(egui::RichText::new("Schnürung").strong());
            let mut e = x.clone();
            let mut go = false;
            go |= slider(
                ui,
                &mut e.gap,
                0.0..=150.0,
                "Reihenabstand angezogen",
                " mm",
            );
            go |= slider(ui, &mut e.cord, 1.0..=12.0, "Schnur", " mm");
            go |= color(ui, &mut e.color, "Schnurfarbe");
            go |= color(ui, &mut e.eyelet_color, "Ösenfarbe");
            let len: f64 = e.segment_targets().iter().sum();
            ui.weak(format!(
                "{} Ösen, Schnur zwischen den Ösen {:.0} mm",
                e.eyelets.len(),
                len
            ));
            if go && e != *x {
                self.run(Command::SetTrim(Trim::Lacing(e)));
            }
        } else if let Some(x) = t.pipings.iter().find(|x| x.id == id) {
            ui.label(egui::RichText::new("Paspel").strong());
            let mut e = x.clone();
            let mut go = false;
            go |= slider(ui, &mut e.diameter, 1.0..=15.0, "Durchmesser", " mm");
            go |= ui.checkbox(&mut e.caps, "Enden abgeschlossen").changed();
            go |= color(ui, &mut e.color, "Farbe");
            ui.weak(format!("Gewicht {:.1} g/m", e.grams_per_m()));
            if go && e != *x {
                self.run(Command::SetTrim(Trim::Piping(e)));
            }
        } else if let Some(x) = t.hook_loops.iter().find(|x| x.id == id) {
            ui.label(egui::RichText::new("Klettverschluss").strong());
            let mut e = x.clone();
            let mut go = false;
            go |= slider(ui, &mut e.width, 10.0..=100.0, "Bandbreite", " mm");
            go |= ui.checkbox(&mut e.fastened, "geschlossen").changed();
            go |= color(ui, &mut e.color, "Bandfarbe");
            ui.weak("Das Hakenband ist dunkel, das Flauschband hell gezeichnet.");
            if go && e != *x {
                self.run(Command::SetTrim(Trim::HookLoop(e)));
            }
        } else if let Some(x) = t.buttons.iter().find(|x| x.id == id) {
            ui.label(egui::RichText::new("Knopf").strong());
            let mut e = x.clone();
            let mut go = false;
            go |= slider(ui, &mut e.diameter, 6.0..=40.0, "Durchmesser", " mm");
            go |= slider(ui, &mut e.thickness, 1.0..=8.0, "Höhe", " mm");
            go |= slider(ui, &mut e.weight, 0.0..=5.0, "Gewicht", " g");
            egui::ComboBox::from_label("Form")
                .selected_text(e.style.label())
                .show_ui(ui, |ui| {
                    for s in ButtonStyle::ALL {
                        go |= ui.selectable_value(&mut e.style, s, s.label()).changed();
                    }
                });
            go |= color(ui, &mut e.color, "Farbe");
            if go && e != *x {
                self.run(Command::SetTrim(Trim::Button(e.clone())));
            }
            if ui
                .button("Auf alle Knöpfe übertragen")
                .on_hover_text("Form, Größe, Farbe und Gewicht für alle Knöpfe übernehmen")
                .clicked()
            {
                self.history.begin_gesture();
                for b in t.buttons.iter().filter(|b| b.id != e.id) {
                    self.run(Command::SetTrim(Trim::Button(gs_model::Button {
                        id: b.id.clone(),
                        piece_id: b.piece_id.clone(),
                        at: b.at,
                        ..e.clone()
                    })));
                }
                self.history.end_gesture();
            }
        } else if let Some(x) = t.buttonholes.iter().find(|x| x.id == id) {
            ui.label(egui::RichText::new("Knopfloch").strong());
            let mut e = x.clone();
            let mut go = false;
            go |= slider(ui, &mut e.length, 6.0..=50.0, "Länge", " mm");
            go |= slider(ui, &mut e.angle, 0.0..=180.0, "Richtung", "°");
            go |= color(ui, &mut e.color, "Garnfarbe");
            let name = |b: &Option<String>| match b {
                Some(b) => format!("{} ({})", trim_label(project, b), b),
                None => "offen".into(),
            };
            egui::ComboBox::from_label("Zugeknöpft mit")
                .selected_text(name(&e.button))
                .show_ui(ui, |ui| {
                    go |= ui.selectable_value(&mut e.button, None, "offen").changed();
                    for b in t.buttons.iter().filter(|b| b.piece_id != e.piece_id) {
                        go |= ui
                            .selectable_value(
                                &mut e.button,
                                Some(b.id.clone()),
                                name(&Some(b.id.clone())),
                            )
                            .changed();
                    }
                });
            if go && e != *x {
                self.run(Command::SetTrim(Trim::Buttonhole(e)));
            }
            let open = t.buttonholes.iter().any(|h| h.button.is_some());
            ui.horizontal(|ui| {
                if ui.button("Alle aufknöpfen").clicked() {
                    self.set_all_fastened(project, false);
                }
                if !open && ui.button("Alle zuknöpfen").on_hover_text(
                    "Jedes Knopfloch mit dem nächsten freien Knopf eines anderen Teils verbinden",
                ).clicked() {
                    self.set_all_fastened(project, true);
                }
            });
        } else if let Some(x) = t.zippers.iter().find(|x| x.id == id) {
            ui.label(egui::RichText::new("Reißverschluss").strong());
            let mut e = x.clone();
            let mut go = false;
            let mut pct = e.closed * 100.0;
            go |= slider(ui, &mut pct, 0.0..=100.0, "Geschlossen", " %");
            e.closed = pct / 100.0;
            ui.horizontal(|ui| {
                if ui.button("Öffnen").clicked() {
                    e.closed = 0.0;
                    go = true;
                }
                if ui.button("Schließen").clicked() {
                    e.closed = 1.0;
                    go = true;
                }
                if ui
                    .button("Richtung umkehren")
                    .on_hover_text("Schließt vom anderen Ende her")
                    .clicked()
                {
                    e.a = reversed(&e.a);
                    e.b = reversed(&e.b);
                    go = true;
                }
            });
            go |= slider(ui, &mut e.width, 3.0..=12.0, "Breite der Kette", " mm");
            go |= slider(ui, &mut e.weight, 0.0..=80.0, "Gewicht", " g/m");
            go |= ui.checkbox(&mut e.metal, "Metallzähne").changed();
            go |= color(ui, &mut e.teeth_color, "Zähne");
            go |= color(ui, &mut e.tape_color, "Band");
            if go && e != *x {
                self.run(Command::SetTrim(Trim::Zipper(e)));
            }
        }
    }

    fn set_all_fastened(&mut self, project: &Project, on: bool) {
        let t = &project.trims;
        let mut used: Vec<String> = Vec::new();
        self.history.begin_gesture();
        for h in &t.buttonholes {
            let mut e = h.clone();
            e.button = if on {
                let slot = project.piece(&h.piece_id).map(|p| p.placement.slot);
                t.buttons
                    .iter()
                    .filter(|b| b.piece_id != h.piece_id && !used.contains(&b.id))
                    .filter(|b| project.piece(&b.piece_id).map(|p| p.placement.slot) == slot)
                    .min_by(|a, b| {
                        let d = |x: &gs_model::Button| (x.at[0] - h.at[0]).hypot(x.at[1] - h.at[1]);
                        d(a).total_cmp(&d(b))
                    })
                    .map(|b| b.id.clone())
            } else {
                None
            };
            if let Some(b) = &e.button {
                used.push(b.clone());
            }
            if e != *h {
                self.run(Command::SetTrim(Trim::Buttonhole(e)));
            }
        }
        self.history.end_gesture();
    }
}
