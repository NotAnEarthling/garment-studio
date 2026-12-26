//! Stoffverarbeitung im Eigenschaftenfeld: Gummizug, Kräuseln und Einlagen,
//! dazu ihre Darstellung im Schnittfenster.

use crate::app::GarmentApp;
use crate::pattern_view::{PatternView, fmt_len};
use egui::{Color32, Pos2, Rect, Shape, Stroke};
use gs_model::geometry::{P2, edge_table, outline_polygon, point_at_fraction};
use gs_model::{
    Along, Command, ELASTIC_FORCE, Elastic, ElasticKind, INTERFACING_PRESETS, Interfacing,
    InterfacingArea, Piece, Project,
};

/// Raffung neuer Gummizüge und Kräuselungen (Länge danach / davor).
const NEW_RATIO: f64 = 0.7;
/// Breite neuer Einlagestreifen an Kanten (mm).
const NEW_STRIP: f64 = 30.0;
/// Vorlage neuer Einlagen (Index in INTERFACING_PRESETS).
const NEW_PRESET: usize = 1;

const ELASTIC_COLOR: Color32 = Color32::from_rgb(220, 60, 140);
const GATHER_COLOR: Color32 = Color32::from_rgb(150, 70, 200);
const INTERFACING_COLOR: Color32 = Color32::from_rgb(90, 110, 140);

fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}

/// Punkte (mm, im Teil) entlang eines Gummizugs.
fn elastic_path(pc: &Piece, el: &Elastic) -> Vec<P2> {
    match &el.along {
        Along::Edge { edge, from, to } => {
            if *edge >= pc.outline.len() {
                return vec![];
            }
            let t = edge_table(&pc.outline, *edge, 48);
            (0..=24)
                .map(|k| point_at_fraction(&t, from + (to - from) * k as f64 / 24.0))
                .collect()
        }
        Along::Line { line_id } => pc
            .internal_lines
            .iter()
            .find(|l| &l.id == line_id)
            .map(|l| l.points.clone())
            .unwrap_or_default(),
    }
}

fn along_label(pc: &Piece, el: &Elastic) -> String {
    match &el.along {
        Along::Edge { edge, from, to } => {
            if (from - 0.0).abs() < 1e-6 && (to - 1.0).abs() < 1e-6 {
                format!("Kante {edge}")
            } else {
                format!(
                    "Kante {edge} ({:.0}–{:.0} %)",
                    from.min(*to) * 100.0,
                    from.max(*to) * 100.0
                )
            }
        }
        Along::Line { line_id } => {
            let k = pc.internal_lines.iter().position(|l| &l.id == line_id);
            k.map(|k| format!("Linie {}", k + 1))
                .unwrap_or_else(|| "Linie".into())
        }
    }
}

fn area_label(pc: &Piece, it: &Interfacing) -> String {
    match &it.area {
        InterfacingArea::Piece => "ganzes Teil".into(),
        InterfacingArea::Shape { shape_id } => {
            let k = pc.internal_shapes.iter().position(|s| &s.id == shape_id);
            k.map(|k| format!("Form {}", k + 1))
                .unwrap_or_else(|| "Form".into())
        }
        InterfacingArea::Edge { edge, width } => format!("Kante {edge}, {}", fmt_len(*width)),
    }
}

impl PatternView {
    /// Einlagen als graue Schraffur, Gummizüge als Zickzack, Kräuseln als Wellenlinie.
    pub(crate) fn draw_finishing(&self, painter: &egui::Painter, rect: Rect, pc: &Piece, off: P2) {
        let s = |p: P2| self.to_screen(rect, add(p, off));
        for it in &pc.interfacings {
            let poly: Vec<P2> = match &it.area {
                InterfacingArea::Piece => outline_polygon(&pc.outline, 16),
                InterfacingArea::Shape { shape_id } => {
                    match pc.internal_shapes.iter().find(|x| &x.id == shape_id) {
                        Some(sh) => outline_polygon(&sh.outline, 16),
                        None => continue,
                    }
                }
                InterfacingArea::Edge { edge, width } => {
                    if *edge >= pc.outline.len() {
                        continue;
                    }
                    // Streifen: Kante und nach innen versetzte Kante
                    let t = edge_table(&pc.outline, *edge, 32);
                    let pts = &t.points;
                    let mut inner = Vec::new();
                    for (k, p) in pts.iter().enumerate() {
                        let (a, b) = (pts[k.saturating_sub(1)], pts[(k + 1).min(pts.len() - 1)]);
                        let d = [b[0] - a[0], b[1] - a[1]];
                        let l = d[0].hypot(d[1]).max(1e-9);
                        // Kontur läuft gegen den Uhrzeigersinn: innen liegt links
                        inner.push([p[0] - d[1] / l * width, p[1] + d[0] / l * width]);
                    }
                    let mut poly = pts.clone();
                    poly.extend(inner.into_iter().rev());
                    poly
                }
            };
            if poly.len() < 3 {
                continue;
            }
            let pts: Vec<Pos2> = poly.iter().map(|p| s(*p)).collect();
            painter.add(Shape::closed_line(
                pts.clone(),
                Stroke::new(1.0, INTERFACING_COLOR.gamma_multiply(0.8)),
            ));
            // Schraffur: diagonale Linien im Abstand von 8 Pixeln, auf das Polygon beschnitten
            let bb = Rect::from_points(&pts);
            let step = 8.0;
            let mut c = bb.min.x - bb.height();
            while c < bb.max.x {
                let (a, b) = (Pos2::new(c, bb.max.y), Pos2::new(c + bb.height(), bb.min.y));
                for seg in clip_segment(a, b, &pts) {
                    painter
                        .line_segment(seg, Stroke::new(0.8, INTERFACING_COLOR.gamma_multiply(0.5)));
                }
                c += step;
            }
        }
        for el in &pc.elastics {
            let path: Vec<Pos2> = elastic_path(pc, el).into_iter().map(s).collect();
            if path.len() < 2 {
                continue;
            }
            let (color, amp) = match el.kind {
                ElasticKind::Elastic => (ELASTIC_COLOR, 3.5),
                ElasticKind::Gather => (GATHER_COLOR, 2.5),
            };
            painter.add(Shape::line(
                zigzag(&path, amp, 6.0, el.kind == ElasticKind::Gather),
                Stroke::new(1.8, color),
            ));
            painter.text(
                path[path.len() / 2] + egui::vec2(0.0, -8.0),
                egui::Align2::CENTER_BOTTOM,
                format!("{:.0} %", el.ratio * 100.0),
                egui::FontId::proportional(10.0),
                color,
            );
        }
    }
}

/// Zickzack (oder Welle) um einen Linienzug, Bogenlänge `period` Pixel je Zacke.
fn zigzag(path: &[Pos2], amp: f32, period: f32, wave: bool) -> Vec<Pos2> {
    let mut out = Vec::new();
    let mut s = 0.0f32;
    for w in path.windows(2) {
        let d = w[1] - w[0];
        let len = d.length();
        if len < 1e-3 {
            continue;
        }
        let n = egui::vec2(-d.y, d.x) / len;
        let steps = ((len / (period / 4.0)).ceil() as usize).max(1);
        for k in 0..steps {
            let t = k as f32 / steps as f32;
            let phase = (s + len * t) / period * std::f32::consts::TAU;
            let off = if wave {
                phase.sin()
            } else {
                // Dreieckswelle
                (2.0 / std::f32::consts::PI) * phase.sin().asin()
            };
            out.push(w[0] + d * t + n * (amp * off));
        }
        s += len;
    }
    if let Some(last) = path.last() {
        out.push(*last);
    }
    out
}

/// Teile der Strecke a–b, die im Polygon liegen.
fn clip_segment(a: Pos2, b: Pos2, poly: &[Pos2]) -> Vec<[Pos2; 2]> {
    let d = b - a;
    let mut ts = vec![0.0f32, 1.0];
    for k in 0..poly.len() {
        let (p, q) = (poly[k], poly[(k + 1) % poly.len()]);
        let e = q - p;
        let den = d.x * e.y - d.y * e.x;
        if den.abs() < 1e-9 {
            continue;
        }
        let w = p - a;
        let t = (w.x * e.y - w.y * e.x) / den;
        let u = (w.x * d.y - w.y * d.x) / den;
        if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
            ts.push(t);
        }
    }
    ts.sort_by(|x, y| x.total_cmp(y));
    let inside = |p: Pos2| {
        let mut c = false;
        for k in 0..poly.len() {
            let (pi, pj) = (poly[k], poly[(k + poly.len() - 1) % poly.len()]);
            if (pi.y > p.y) != (pj.y > p.y)
                && p.x < (pj.x - pi.x) * (p.y - pi.y) / (pj.y - pi.y) + pi.x
            {
                c = !c;
            }
        }
        c
    };
    ts.windows(2)
        .filter(|w| w[1] - w[0] > 1e-4 && inside(a + d * ((w[0] + w[1]) / 2.0)))
        .map(|w| [a + d * w[0], a + d * w[1]])
        .collect()
}

impl GarmentApp {
    /// Abschnitt „Verarbeitung“ in den Eigenschaften des gewählten Teils.
    pub fn finishing_panel(&mut self, ui: &mut egui::Ui, project: &Project, pc: &Piece) {
        egui::CollapsingHeader::new("Verarbeitung")
            .id_salt("verarbeitung")
            .default_open(
                !pc.elastics.is_empty()
                    || !pc.interfacings.is_empty()
                    || !pc.steams.is_empty()
                    || !pc.distresses.is_empty(),
            )
            .show(ui, |ui| {
                self.steam_list(ui, pc);
                self.distress_list(ui, pc);
                let edge = self
                    .pattern
                    .selected_edge
                    .filter(|&e| e < pc.outline.len());
                let new_elastic = |kind: ElasticKind, along: Along| Elastic {
                    id: project.fresh_id(if kind == ElasticKind::Elastic {
                        "gummi"
                    } else {
                        "kraeusel"
                    }),
                    along,
                    kind,
                    ratio: NEW_RATIO,
                    force: ELASTIC_FORCE,
                };
                ui.label("Raffen")
                    .on_hover_text("Zieht den Stoff entlang einer Kante oder Innenlinie zusammen; er legt sich in Falten.");
                ui.horizontal_wrapped(|ui| {
                    let mut targets: Vec<(String, Along)> = Vec::new();
                    if let Some(e) = edge {
                        targets.push((
                            format!("Kante {e}"),
                            Along::Edge {
                                edge: e,
                                from: 0.0,
                                to: 1.0,
                            },
                        ));
                    }
                    for (k, l) in pc.internal_lines.iter().enumerate() {
                        targets.push((
                            format!("Linie {}", k + 1),
                            Along::Line {
                                line_id: l.id.clone(),
                            },
                        ));
                    }
                    if targets.is_empty() {
                        ui.weak("Kante wählen oder Innenlinie zeichnen");
                    }
                    for (label, along) in targets {
                        for kind in [ElasticKind::Elastic, ElasticKind::Gather] {
                            if ui
                                .small_button(format!("{} {label}", kind.label()))
                                .on_hover_text(match kind {
                                    ElasticKind::Elastic => "Gummiband: rafft und gibt beim Dehnen nach",
                                    ElasticKind::Gather => "Kräuselfaden: rafft fest auf die eingestellte Länge",
                                })
                                .clicked()
                            {
                                self.run(Command::AddElastic {
                                    piece_id: pc.id.clone(),
                                    elastic: new_elastic(kind, along.clone()),
                                });
                            }
                        }
                    }
                });
                for el in &pc.elastics {
                    ui.horizontal(|ui| {
                        ui.label(format!("{} {}", el.kind.label(), along_label(pc, el)));
                        if ui.small_button("×").on_hover_text("Entfernen").clicked() {
                            self.run(Command::RemoveElastic {
                                piece_id: pc.id.clone(),
                                id: el.id.clone(),
                            });
                        }
                    });
                    let mut next = el.clone();
                    let mut pct = el.ratio * 100.0;
                    let r = ui
                        .add(
                            egui::Slider::new(&mut pct, 20.0..=100.0)
                                .text("Länge danach")
                                .step_by(1.0)
                                .suffix(" %"),
                        )
                        .on_hover_text("100 % = ungerafft, 50 % = auf die halbe Länge zusammengezogen");
                    next.ratio = pct / 100.0;
                    let mut used_pointer = r.dragged();
                    if el.kind == ElasticKind::Elastic {
                        let r = ui
                            .add(
                                egui::Slider::new(&mut next.force, 2.0..=60.0)
                                    .text("Zugkraft")
                                    .step_by(0.5)
                                    .suffix(" N"),
                            )
                            .on_hover_text("Kraft des Gummibands bei doppelter Länge; Wäschegummi um 12 N, Bundgummi 25 N und mehr");
                        used_pointer |= r.dragged();
                    }
                    if next != *el && !used_pointer {
                        self.run(Command::SetElastic {
                            piece_id: pc.id.clone(),
                            elastic: next,
                        });
                    }
                }

                ui.separator();
                ui.label("Einlage")
                    .on_hover_text("Aufgebügelte Verstärkung: steifer gegen Dehnen und Biegen, etwas schwerer");
                ui.horizontal_wrapped(|ui| {
                    let mut areas: Vec<(String, InterfacingArea)> =
                        vec![("ganzes Teil".into(), InterfacingArea::Piece)];
                    if let Some(e) = edge {
                        areas.push((
                            format!("Streifen an Kante {e}"),
                            InterfacingArea::Edge {
                                edge: e,
                                width: NEW_STRIP,
                            },
                        ));
                    }
                    for (k, sh) in pc.internal_shapes.iter().enumerate() {
                        if !sh.hole {
                            areas.push((
                                format!("Form {}", k + 1),
                                InterfacingArea::Shape {
                                    shape_id: sh.id.clone(),
                                },
                            ));
                        }
                    }
                    for (label, area) in areas {
                        if ui.small_button(format!("+ {label}")).clicked() {
                            self.run(Command::AddInterfacing {
                                piece_id: pc.id.clone(),
                                interfacing: Interfacing::preset(
                                    &project.fresh_id("einlage"),
                                    area,
                                    NEW_PRESET,
                                ),
                            });
                        }
                    }
                });
                for it in &pc.interfacings {
                    ui.horizontal(|ui| {
                        ui.label(format!("Einlage {}", area_label(pc, it)));
                        let current = it.preset_name().unwrap_or("eigene");
                        let mut chosen = None;
                        egui::ComboBox::from_id_salt(("einlage", &it.id))
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                for (k, p) in INTERFACING_PRESETS.iter().enumerate() {
                                    if ui.selectable_label(current == p.0, p.0).clicked() {
                                        chosen = Some(k);
                                    }
                                }
                            });
                        if let Some(k) = chosen {
                            self.run(Command::SetInterfacing {
                                piece_id: pc.id.clone(),
                                interfacing: Interfacing::preset(&it.id, it.area.clone(), k),
                            });
                        }
                        if ui.small_button("×").on_hover_text("Entfernen").clicked() {
                            self.run(Command::RemoveInterfacing {
                                piece_id: pc.id.clone(),
                                id: it.id.clone(),
                            });
                        }
                    });
                    let mut next = it.clone();
                    if let InterfacingArea::Edge { width, .. } = &mut next.area {
                        ui.add(
                            egui::Slider::new(width, 5.0..=150.0)
                                .text("Breite")
                                .step_by(1.0)
                                .suffix(" mm"),
                        );
                    }
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut next.stretch)
                                .range(1.0..=50.0)
                                .speed(0.05)
                                .prefix("Zug ×"),
                        );
                        ui.add(
                            egui::DragValue::new(&mut next.bend)
                                .range(1.0..=500.0)
                                .speed(0.2)
                                .prefix("Biegung ×"),
                        );
                        ui.add(
                            egui::DragValue::new(&mut next.weight)
                                .range(0.0..=500.0)
                                .speed(1.0)
                                .prefix("+")
                                .suffix(" g/m²"),
                        );
                    });
                    if next != *it && !ui.ctx().egui_is_using_pointer() {
                        self.run(Command::SetInterfacing {
                            piece_id: pc.id.clone(),
                            interfacing: next,
                        });
                    }
                }
            });
    }
}

impl GarmentApp {
    /// Abnutzungsstellen (Distressing) des Teils: Art, Größe, Drehung, Stärke.
    fn distress_list(&mut self, ui: &mut egui::Ui, pc: &Piece) {
        if pc.distresses.is_empty() {
            return;
        }
        ui.label("Distressing").on_hover_text(
            "Löcher, Destroyed-Stellen, Abrieb, Laufmaschen und Fransen. Werkzeug Distressing (F).",
        );
        for d in &pc.distresses {
            let mut e = d.clone();
            let mut go = false;
            let slider = |ui: &mut egui::Ui, v: &mut f64, range, suffix: &str, text: &str| {
                let r = ui.add(egui::Slider::new(v, range).suffix(suffix).text(text));
                r.drag_stopped() || (r.changed() && !ui.ctx().egui_is_using_pointer())
            };
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(("distress", &d.id))
                    .selected_text(e.kind.label())
                    .show_ui(ui, |ui| {
                        for k in gs_model::DistressKind::ALL {
                            if ui.selectable_value(&mut e.kind, k, k.label()).changed() {
                                go = true;
                            }
                        }
                    });
                if ui
                    .small_button("Neu")
                    .on_hover_text("Andere zufällige Form und Fäden")
                    .clicked()
                {
                    e.seed = e.seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    go = true;
                }
                if ui
                    .small_button("×")
                    .on_hover_text("Stelle entfernen")
                    .clicked()
                {
                    self.run(Command::RemoveDistress {
                        piece_id: pc.id.clone(),
                        id: Some(d.id.clone()),
                    });
                }
            });
            let (wl, hl) = match e.kind {
                gs_model::DistressKind::Ladder => ("Breite", "Länge"),
                gs_model::DistressKind::Fray => ("Randlänge", "Fransentiefe"),
                _ => ("Breite", "Höhe"),
            };
            go |= slider(ui, &mut e.size[0], 0.5..=600.0, " mm", wl);
            go |= slider(ui, &mut e.size[1], 0.5..=600.0, " mm", hl);
            if !matches!(
                e.kind,
                gs_model::DistressKind::Ladder | gs_model::DistressKind::Fray
            ) {
                go |= slider(ui, &mut e.rotation, -180.0..=180.0, "°", "Drehung");
            }
            let mut pct = e.amount * 100.0;
            go |= slider(ui, &mut pct, 0.0..=100.0, " %", "Stärke");
            e.amount = pct / 100.0;
            if e.kind == gs_model::DistressKind::Hole {
                go |= slider(ui, &mut e.runs, 0.0..=400.0, " mm", "Laufmaschen");
            }
            if go && e != *d {
                if e.kind != d.kind {
                    e.size = e.kind.default_size();
                }
                self.run(Command::SetDistress {
                    piece_id: pc.id.clone(),
                    distress: e,
                });
            }
        }
        if pc.distresses.len() > 1 && ui.button("Alle Abnutzungen entfernen").clicked() {
            self.run(Command::RemoveDistress {
                piece_id: pc.id.clone(),
                id: None,
            });
        }
        ui.separator();
    }

    /// Dampfstellen des Teils mit Stärke, Größe und Härte.
    fn steam_list(&mut self, ui: &mut egui::Ui, pc: &Piece) {
        if pc.steams.is_empty() {
            return;
        }
        ui.label("Dampf").on_hover_text(
            "Negativ schrumpft, positiv weitet den Stoff an der Stelle. Werkzeug Dampf (U).",
        );
        for st in &pc.steams {
            let mut e = st.clone();
            let mut pct = e.amount * 100.0;
            let mut dia = e.radius * 2.0;
            let mut hard = e.hardness * 100.0;
            let mut go = false;
            ui.horizontal(|ui| {
                let r = ui.add(
                    egui::Slider::new(&mut pct, -50.0..=50.0)
                        .suffix(" %")
                        .text("Änderung"),
                );
                go |= r.drag_stopped() || (r.changed() && !ui.ctx().egui_is_using_pointer());
                if ui
                    .small_button("×")
                    .on_hover_text("Dampfstelle entfernen")
                    .clicked()
                {
                    self.run(Command::RemoveSteam {
                        piece_id: pc.id.clone(),
                        id: Some(st.id.clone()),
                    });
                }
            });
            let r = ui.add(
                egui::Slider::new(&mut dia, 10.0..=600.0)
                    .suffix(" mm")
                    .text("Durchmesser"),
            );
            go |= r.drag_stopped() || (r.changed() && !ui.ctx().egui_is_using_pointer());
            let r = ui.add(
                egui::Slider::new(&mut hard, 0.0..=100.0)
                    .suffix(" %")
                    .text("Härte"),
            );
            go |= r.drag_stopped() || (r.changed() && !ui.ctx().egui_is_using_pointer());
            e.amount = pct / 100.0;
            e.radius = dia / 2.0;
            e.hardness = hard / 100.0;
            if go && e != *st {
                self.run(Command::SetSteam {
                    piece_id: pc.id.clone(),
                    steam: e,
                });
            }
        }
        if pc.steams.len() > 1 && ui.button("Allen Dampf entfernen").clicked() {
            self.run(Command::RemoveSteam {
                piece_id: pc.id.clone(),
                id: None,
            });
        }
        ui.separator();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schraffur_bleibt_im_polygon() {
        let sq = [
            Pos2::new(0.0, 0.0),
            Pos2::new(10.0, 0.0),
            Pos2::new(10.0, 10.0),
            Pos2::new(0.0, 10.0),
        ];
        let segs = clip_segment(Pos2::new(-5.0, 5.0), Pos2::new(15.0, 5.0), &sq);
        assert_eq!(segs.len(), 1);
        assert!((segs[0][0].x - 0.0).abs() < 1e-4 && (segs[0][1].x - 10.0).abs() < 1e-4);
    }

    #[test]
    fn zickzack_folgt_der_linie() {
        let z = zigzag(
            &[Pos2::new(0.0, 0.0), Pos2::new(60.0, 0.0)],
            3.0,
            6.0,
            false,
        );
        assert!(z.len() > 20);
        assert!(z.iter().all(|p| p.y.abs() <= 3.01));
    }
}
