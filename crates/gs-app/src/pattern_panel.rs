//! Eigenschaften der Schnittkonstruktion: Maße, Nahtzugabe, Punkt- und
//! Kantenwerte, Spiegeln, Aufklappen und Abnäher.

use crate::app::GarmentApp;
use crate::pattern_view::fmt_len;
use gs_model::geometry::{
    area, bounds, edge_control_points, edge_length, is_straight, outline_polygon, perimeter,
};
use gs_model::{Command, MirrorAxis, Piece, PointKind, Project};

/// Neue Lage des Endpunkts von Kante `edge`, damit die Kante `target` mm lang wird
/// (entlang der Sehne; bei Kurven in wenigen Schritten angenähert).
fn endpoint_for_length(
    project: &Project,
    pc: &Piece,
    edge: usize,
    target: f64,
) -> Option<[f64; 2]> {
    let n = pc.outline.len();
    let end = (edge + 1) % n;
    let a = pc.outline[edge].pos();
    let mut b = pc.outline[end].pos();
    let mut p = project.clone();
    for _ in 0..6 {
        let cur = edge_length(&p.piece(&pc.id)?.outline, edge);
        if cur < 1e-6 {
            return None;
        }
        let s = target / cur;
        b = [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s];
        p = Command::MovePoint {
            id: pc.id.clone(),
            index: end,
            x: b[0],
            y: b[1],
        }
        .apply(&p)
        .ok()?;
    }
    Some([(b[0] * 10.0).round() / 10.0, (b[1] * 10.0).round() / 10.0])
}

impl GarmentApp {
    /// Abschnitt „Konstruktion“ in den Eigenschaften des gewählten Teils.
    pub fn construction_panel(&mut self, ui: &mut egui::Ui, project: &Project, pc: &Piece) {
        egui::CollapsingHeader::new("Konstruktion")
            .id_salt("konstruktion")
            .default_open(true)
            .show(ui, |ui| {
                let b = bounds(&outline_polygon(&pc.outline, 16));
                ui.label(format!(
                    "{} × {} · Umfang {} · Fläche {:.0} cm²",
                    fmt_len(b.max_x - b.min_x),
                    fmt_len(b.max_y - b.min_y),
                    fmt_len(perimeter(&pc.outline)),
                    area(&pc.outline) / 100.0
                ));
                let mut sa = pc.seam_allowance;
                let r = ui
                    .add(
                        egui::Slider::new(&mut sa, 0.0..=40.0)
                            .text("Nahtzugabe")
                            .step_by(1.0)
                            .suffix(" mm"),
                    )
                    .on_hover_text("Für alle Kanten ohne eigenen Wert. Nur Zeichnung, die Simulation näht auf der Nählinie.");
                if r.drag_stopped() || (sa != pc.seam_allowance && !ui.ctx().egui_is_using_pointer()) {
                    self.run(Command::SetSeamAllowance {
                        id: pc.id.clone(),
                        width: sa,
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("Spiegeln links/rechts")
                        .on_hover_text("Links und rechts tauschen; Nähte wandern mit")
                        .clicked()
                    {
                        self.run(Command::MirrorPiece {
                            id: pc.id.clone(),
                            axis: MirrorAxis::Vertical,
                        });
                    }
                    if ui.button("Spiegeln oben/unten").clicked() {
                        self.run(Command::MirrorPiece {
                            id: pc.id.clone(),
                            axis: MirrorAxis::Horizontal,
                        });
                    }
                    if ui
                        .button("Gespiegelte Kopie")
                        .on_hover_text("Seitenverkehrtes Gegenstück für die andere Körperseite")
                        .clicked()
                    {
                        let id = project.fresh_id("teil");
                        if self.run(Command::DuplicateMirrored {
                            id: pc.id.clone(),
                            new_id: id.clone(),
                        }) {
                            self.selected_piece = Some(id);
                            self.selected_point = None;
                            self.pattern.selected_edge = None;
                        }
                    }
                });

                self.pleat_controls(ui, pc);

                let n = pc.outline.len();
                if let Some(i) = self.selected_point.filter(|&i| i < n) {
                    ui.separator();
                    let pt = &pc.outline[i];
                    ui.label(format!("Punkt {i}"));
                    let (mut x, mut y) = (pt.x, pt.y);
                    ui.horizontal(|ui| {
                        ui.label("x");
                        ui.add(egui::DragValue::new(&mut x).speed(1.0).suffix(" mm"));
                        ui.label("y");
                        ui.add(egui::DragValue::new(&mut y).speed(1.0).suffix(" mm"));
                    });
                    if (x != pt.x || y != pt.y) && !ui.ctx().egui_is_using_pointer() {
                        self.run(Command::MovePoint {
                            id: pc.id.clone(),
                            index: i,
                            x,
                            y,
                        });
                    }
                    ui.horizontal(|ui| {
                        let mut kind = pt.kind;
                        ui.selectable_value(&mut kind, PointKind::Corner, "Ecke");
                        ui.selectable_value(&mut kind, PointKind::Smooth, "Rund");
                        if kind != pt.kind {
                            self.run(Command::SetPointKind {
                                id: pc.id.clone(),
                                index: i,
                                kind,
                            });
                        }
                        if (pt.handle_in.is_some() || pt.handle_out.is_some())
                            && ui.button("Griffe zurücksetzen").clicked()
                        {
                            self.run(Command::SetHandles {
                                id: pc.id.clone(),
                                index: i,
                                handle_in: None,
                                handle_out: None,
                            });
                        }
                    });
                }

                self.grade_rules(ui, project, pc);

                if let Some(e) = self.pattern.selected_edge.filter(|&e| e < n) {
                    ui.separator();
                    let len = edge_length(&pc.outline, e);
                    let straight = is_straight(&edge_control_points(&pc.outline, e));
                    ui.label(format!(
                        "Kante {e} ({})",
                        if straight { "gerade" } else { "Kurve" }
                    ));
                    let mut l = len;
                    ui.horizontal(|ui| {
                        ui.label("Länge");
                        ui.add(egui::DragValue::new(&mut l).speed(1.0).suffix(" mm"))
                            .on_hover_text("Verschiebt den Endpunkt entlang der Kante");
                    });
                    if (l - len).abs() > 0.05
                        && l > 1.0
                        && !ui.ctx().egui_is_using_pointer()
                        && let Some(at) = endpoint_for_length(project, pc, e, l)
                    {
                        self.run(Command::MovePoint {
                            id: pc.id.clone(),
                            index: (e + 1) % n,
                            x: at[0],
                            y: at[1],
                        });
                    }
                    let own = pc.outline[e].allowance;
                    ui.horizontal(|ui| {
                        let mut has = own.is_some();
                        let mut w = own.unwrap_or(pc.seam_allowance);
                        ui.checkbox(&mut has, "eigene Nahtzugabe")
                            .on_hover_text("z. B. 0 mm am Stoffbruch, 30 mm am Saum");
                        ui.add_enabled(
                            has,
                            egui::DragValue::new(&mut w).range(0.0..=200.0).suffix(" mm"),
                        );
                        let next = has.then_some(w);
                        if next != own && !ui.ctx().egui_is_using_pointer() {
                            self.run(Command::SetEdgeAllowance {
                                id: pc.id.clone(),
                                edge: e,
                                width: next,
                            });
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(straight, egui::Button::new("Am Stoffbruch aufklappen"))
                            .on_hover_text("Halbes Teil an dieser geraden Kante zum ganzen Teil spiegeln")
                            .clicked()
                            && self.run(Command::Unfold {
                                id: pc.id.clone(),
                                edge: e,
                            })
                        {
                            self.pattern.selected_edge = None;
                            self.status = "Aufgeklappt; Nähte der gespiegelten Hälfte neu setzen".into();
                        }
                        let (w, d) = (self.pattern.width(), self.pattern.depth());
                        if ui
                            .button(format!("Abnäher {} × {}", fmt_len(w), fmt_len(d)))
                            .on_hover_text("In der Kantenmitte; Maße im Abnäher-Werkzeug (D) einstellen")
                            .clicked()
                            && self.run(Command::AddDart {
                                id: pc.id.clone(),
                                edge: e,
                                fraction: 0.5,
                                width: w,
                                depth: d,
                                seam_id: project.fresh_id("abnaeher"),
                            })
                        {
                            self.pattern.selected_edge = None;
                        }
                    });
                }
            });
    }
}

/// Einstellungen für Falten und Fülle (bleiben während der Sitzung erhalten).
#[derive(Clone, Copy)]
struct PleatSettings {
    line: usize,
    count: u32,
    depth: f64,
    spacing: f64,
    tack: bool,
    left: bool,
    amount: f64,
    boxed: bool,
}

impl Default for PleatSettings {
    fn default() -> Self {
        Self {
            line: 0,
            count: 4,
            depth: 30.0,
            spacing: 30.0,
            tack: true,
            left: true,
            amount: 100.0,
            boxed: false,
        }
    }
}

impl GarmentApp {
    /// Falten einlegen und Fülle (Schlitzen und Spreizen) an einer geraden Innenlinie,
    /// die von Kante zu Kante reicht.
    fn pleat_controls(&mut self, ui: &mut egui::Ui, pc: &Piece) {
        let straight: Vec<(usize, &gs_model::InternalLine)> = pc
            .internal_lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.points.len() == 2)
            .collect();
        if straight.is_empty() {
            return;
        }
        let key = ui.make_persistent_id("falten-einstellungen");
        let mut st: PleatSettings = ui.data_mut(|d| *d.get_temp_mut_or_default(key));
        egui::CollapsingHeader::new("Falten und Fülle")
            .id_salt("falten")
            .default_open(false)
            .show(ui, |ui| {
                ui.label("Gerade Innenlinie von Kante zu Kante als Lage der ersten Falte bzw. als Schlitz:");
                if !straight.iter().any(|(k, _)| *k == st.line) {
                    st.line = straight[0].0;
                }
                egui::ComboBox::from_id_salt("faltenlinie")
                    .selected_text(format!("Linie {}", st.line + 1))
                    .show_ui(ui, |ui| {
                        for (k, _) in &straight {
                            ui.selectable_value(&mut st.line, *k, format!("Linie {}", k + 1));
                        }
                    });
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut st.left, true, "Seite links");
                    ui.selectable_value(&mut st.left, false, "Seite rechts");
                })
                .response
                .on_hover_text("In Laufrichtung der Linie gesehen");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut st.boxed, false, "Messerfalten");
                    ui.selectable_value(&mut st.boxed, true, "Kellerfalten");
                });
                ui.add(egui::Slider::new(&mut st.count, 1..=20).text("Falten"));
                ui.add(
                    egui::Slider::new(&mut st.depth, 5.0..=100.0)
                        .text("Tiefe")
                        .suffix(" mm"),
                );
                ui.add(
                    egui::Slider::new(&mut st.spacing, 0.0..=200.0)
                        .text("Abstand")
                        .suffix(" mm"),
                );
                ui.checkbox(&mut st.tack, "Am Linienanfang zuheften (Bund)");
                let line = &pc.internal_lines[st.line];
                let (start, end) = (line.points[0], line.points[1]);
                let (label, hint) = if st.boxed {
                    (
                        "Kellerfalten einlegen",
                        "Teil wird je Falte um 4 × Tiefe breiter; zwei Brüche stoßen außen in der Mitte aneinander",
                    )
                } else {
                    (
                        "Messerfalten einlegen",
                        "Teil wird je Falte um 2 × Tiefe breiter; Innen- und Außenbruch als Linien",
                    )
                };
                if ui.button(label).on_hover_text(hint).clicked()
                {
                    self.run(Command::AddPleats {
                        id: pc.id.clone(),
                        start,
                        end,
                        left: st.left,
                        count: st.count,
                        depth: st.depth,
                        spacing: st.spacing,
                        tack_start: st.tack,
                        boxed: st.boxed,
                    });
                }
                ui.separator();
                ui.add(
                    egui::Slider::new(&mut st.amount, 5.0..=400.0)
                        .text("Öffnung am Linienanfang")
                        .suffix(" mm"),
                );
                if ui
                    .button("Auffächern (Fülle)")
                    .on_hover_text("Schlitzt an der Linie und dreht die Seite um das Linienende")
                    .clicked()
                {
                    self.run(Command::SpreadFan {
                        id: pc.id.clone(),
                        start,
                        end,
                        left: st.left,
                        amount: st.amount,
                    });
                }
            });
        ui.data_mut(|d| d.insert_temp(key, st));
    }
}
