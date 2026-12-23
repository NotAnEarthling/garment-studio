//! 2D-Schnittansicht: Teile zeigen, Punkte und Teile verschieben, zeichnen, nähen,
//! Innenlinien und Innenformen anlegen. Die Konstruktionswerkzeuge (Rechteck,
//! Ellipse, Kurve, Abnäher, Maßband, Griffe, Fadenlauf) stehen in [`tools`].

mod tools;
mod trims;

pub use tools::fmt_len;
pub use trims::{trim_label, trim_piece};

use crate::app::{GarmentApp, Tool};
use egui::{Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use gs_mesh::triangulate_polygon;
use gs_model::geometry::{
    P2, bounds, edge_table_default, nearest_edge, outline_polygon, point_at_fraction,
    point_in_polygon, signed_area,
};
use gs_model::presets::rectangle_piece;
use gs_model::{
    Command, InternalLine, InternalShape, OutlinePoint, Piece, PieceState, PointKind, Project,
    Seam, SeamDirection, SeamSide,
};
use gs_render::piece_color;

/// Fangradius in Bildpunkten.
const PICK_PX: f32 = 9.0;

const SEAM_COLORS: [Color32; 6] = [
    Color32::from_rgb(230, 80, 80),
    Color32::from_rgb(240, 170, 40),
    Color32::from_rgb(60, 190, 110),
    Color32::from_rgb(70, 150, 240),
    Color32::from_rgb(190, 90, 220),
    Color32::from_rgb(40, 200, 200),
];

enum Drag {
    Point {
        id: String,
        index: usize,
    },
    /// Bézier-Griff des gewählten Punkts
    Handle {
        id: String,
        index: usize,
        out: bool,
    },
    /// Fadenlaufpfeil drehen (Mitte des Pfeils, Weltkoordinaten)
    Grain {
        id: String,
        center: P2,
    },
    Piece {
        id: String,
        start_sheet: P2,
        start_world: P2,
    },
    /// Knopf oder Knopfloch verschieben
    Trim {
        id: String,
    },
    Pan,
}

#[derive(Default)]
pub struct PatternView {
    /// Verschiebung des Ursprungs gegenüber der Mitte der Ansicht (Bildpunkte)
    pan: Vec2,
    /// Bildpunkte je mm; 0 = noch nicht eingepasst
    scale: f32,
    pub fit_next: bool,
    drag: Option<Drag>,
    draw_points: Vec<P2>,
    /// Nahtabschnitte der Seiten A und B, die gerade aufgebaut werden
    seam_sides: [Vec<SeamSide>; 2],
    /// true, sobald Seite A fertig ist
    seam_on_b: bool,
    /// Beginn eines freien Abschnitts beim Ziehen entlang einer Kante: (Teil, Kante, Anteil)
    seam_drag: Option<(String, usize, f64)>,
    /// Teil und Punkte (im Teil, mm) einer Innenlinie oder Innenform im Aufbau
    inner_piece: Option<String>,
    inner_points: Vec<P2>,
    /// Gewählte Kante des gewählten Teils (Kante i läuft von Punkt i nach i+1)
    pub selected_edge: Option<usize>,
    /// Konstruktionswerkzeuge: laufende Geste
    construct: Option<tools::Gesture>,
    /// Ergebnis des Maßbands (Weltkoordinaten)
    measure: Option<(P2, P2)>,
    /// Öffnung und Länge neuer Abnäher (mm); 0 = Vorgabe
    pub dart_width: f64,
    pub dart_depth: f64,
    /// Art neuer Abnutzungsstellen (Werkzeug Distressing)
    pub distress_kind: gs_model::DistressKind,
    /// Schnittänderungen legen den Stoff neu um, statt die drapierte Lage zu übernehmen
    pub reset_on_edit: bool,
    /// Zeitpunkt der letzten Übernahme während einer Geste (s)
    pub live_at: f64,
    last_tool: Option<Tool>,
    /// Größensatz (alle gradierten Umrisse) ausblenden
    pub hide_nest: bool,
    /// Reißverschluss im Aufbau: erste Seite
    zipper_a: Option<SeamSide>,
    /// Heftstich im Aufbau: erste Stelle
    tack_a: Option<(String, P2)>,
    /// Gesetzte Punkte des Klettverschlusses (Haken Anfang/Ende, Flausch Anfang)
    hook_loop_pts: Vec<(String, P2)>,
    /// Ösen der Schnürung, die gerade gesetzt wird
    lace_pts: Vec<gs_model::Eyelet>,
    /// erster Maßpunkt
    pom_a: Option<gs_model::MeasurePoint>,
    /// Nachzeichnen im Linienmodus: Teil, gewählte Kanten und Innenlinien
    trace_sel: Option<(String, Vec<usize>, Vec<String>)>,
}

/// Legt ein neues Teil aus einer Kontur in Blattkoordinaten an. Der Ursprung des
/// Teils liegt unten in der Mitte, das Teil bleibt auf dem Blatt, wo es gezeichnet wurde.
fn add_drawn_piece(app: &mut GarmentApp, mut outline: Vec<OutlinePoint>) {
    let b = bounds(&outline_polygon(&outline, 16));
    let origin = [((b.min_x + b.max_x) / 2.0).round(), b.min_y.round()];
    for p in &mut outline {
        p.x -= origin[0];
        p.y -= origin[1];
    }
    let project = app.history.present();
    let id = project.fresh_id("teil");
    let n = project.pieces.len() + 1;
    let mut piece = rectangle_piece(
        &id,
        &format!("Teil {n}"),
        b.max_x - b.min_x,
        b.max_y - b.min_y,
        0.0,
        0.0,
    );
    piece.outline = outline;
    piece.sheet = Some(origin);
    if app.run(Command::AddPiece(piece)) {
        app.selected_piece = Some(id);
        app.selected_point = None;
        app.status = format!(
            "Neues Teil {} × {}. Platzierung rechts einstellen.",
            tools::fmt_len(b.max_x - b.min_x),
            tools::fmt_len(b.max_y - b.min_y)
        );
    }
}

/// Rundet einen Kantenanteil und rastet nahe den Enden ein.
fn snap_fraction(f: f64) -> f64 {
    if f < 0.02 {
        0.0
    } else if f > 0.98 {
        1.0
    } else {
        (f * 1000.0).round() / 1000.0
    }
}

/// Kurzbeschreibung eines Nahtabschnitts für Statuszeile und Liste.
pub fn side_label(project: &Project, s: &SeamSide) -> String {
    let name = project
        .piece(&s.piece_id)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "?".into());
    if s.from == 0.0 && s.to == 1.0 {
        format!("{name} {}", s.edge)
    } else {
        format!(
            "{name} {} ({:.0}–{:.0} %)",
            s.edge,
            s.from * 100.0,
            s.to * 100.0
        )
    }
}

/// Lage eines Teils auf dem Blatt; Teile ohne Angabe werden nebeneinander gelegt.
pub(crate) fn sheet_offsets(project: &Project) -> Vec<P2> {
    let mut cursor = 0.0;
    project
        .pieces
        .iter()
        .map(|pc| match pc.sheet {
            Some(s) => s,
            None => {
                let b = bounds(&outline_polygon(&pc.outline, 8));
                let s = [cursor - b.min_x, 0.0];
                cursor += b.max_x - b.min_x + 60.0;
                s
            }
        })
        .collect()
}

fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn with_alpha(c: [u8; 4], a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], a)
}

impl PatternView {
    pub fn cancel(&mut self) {
        self.construct = None;
        self.measure = None;
        self.draw_points.clear();
        self.seam_sides = Default::default();
        self.seam_on_b = false;
        self.seam_drag = None;
        self.inner_piece = None;
        self.inner_points.clear();
        self.zipper_a = None;
        self.tack_a = None;
        self.hook_loop_pts.clear();
        self.lace_pts.clear();
        self.pom_a = None;
    }

    /// Anteil auf Kante `edge` von Teil `id`, der dem Zeiger am nächsten liegt.
    fn edge_fraction(
        &self,
        rect: Rect,
        project: &Project,
        offsets: &[P2],
        id: &str,
        edge: usize,
        pos: Pos2,
    ) -> Option<f64> {
        let idx = project.piece_index(id)?;
        let pc = &project.pieces[idx];
        let t = edge_table_default(&pc.outline, edge);
        (0..=200).map(|k| k as f64 / 200.0).min_by(|a, b| {
            let d = |f: f64| {
                self.to_screen(rect, add(point_at_fraction(&t, f), offsets[idx]))
                    .distance(pos)
            };
            d(*a).total_cmp(&d(*b))
        })
    }

    /// Ein Abschnitt kam dazu: ohne Umschalt ist die aktuelle Seite fertig.
    fn seam_segment_added(&mut self, app: &mut GarmentApp, project: &Project, more: bool) {
        let side = usize::from(self.seam_on_b);
        let labels: Vec<String> = self.seam_sides[side]
            .iter()
            .map(|s| side_label(project, s))
            .collect();
        if more {
            app.status = format!(
                "Seite {}: {}. Weitere Abschnitte mit Umschalt, Eingabe beendet die Seite",
                if self.seam_on_b { "B" } else { "A" },
                labels.join(" + ")
            );
        } else {
            self.finish_seam_side(app, project);
        }
    }

    fn finish_seam_side(&mut self, app: &mut GarmentApp, project: &Project) {
        let side = usize::from(self.seam_on_b);
        if self.seam_sides[side].is_empty() {
            return;
        }
        if !self.seam_on_b {
            self.seam_on_b = true;
            app.status =
                "Seite A fertig. Jetzt die Gegenseite anklicken (Umschalt für mehrere Abschnitte)"
                    .into();
            return;
        }
        let [a, b] = std::mem::take(&mut self.seam_sides);
        self.seam_on_b = false;
        let label = |v: &[SeamSide]| {
            v.iter()
                .map(|s| side_label(project, s))
                .collect::<Vec<_>>()
                .join(" + ")
        };
        let text = format!("{} mit {}", label(&a), label(&b));
        let seam = Seam {
            id: project.fresh_id("naht"),
            a,
            b,
            direction: SeamDirection::Opposite,
        };
        if app.run(Command::AddSeam(seam)) {
            app.status = format!("Naht angelegt: {text}. Richtung lässt sich rechts umkehren.");
        }
    }

    fn finish_inner(&mut self, app: &mut GarmentApp, project: &Project) {
        let Some(piece_id) = self.inner_piece.take() else {
            return;
        };
        let mut pts = std::mem::take(&mut self.inner_points);
        pts.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1.0);
        let ok = if app.tool == Tool::Line {
            pts.len() >= 2
                && app.run(Command::AddInternalLine {
                    piece_id,
                    line: InternalLine {
                        id: project.fresh_id("linie"),
                        points: pts,
                        fold_angle: 180.0,
                    },
                })
        } else {
            if signed_area(&pts) < 0.0 {
                pts.reverse();
            }
            pts.len() >= 3
                && app.run(Command::AddInternalShape {
                    piece_id,
                    shape: InternalShape {
                        id: project.fresh_id("form"),
                        outline: pts
                            .iter()
                            .map(|p| OutlinePoint::corner(p[0], p[1]))
                            .collect(),
                        hole: false,
                    },
                })
        };
        if ok {
            app.status = if app.tool == Tool::Line {
                "Innenlinie angelegt. Faltwinkel rechts einstellen.".into()
            } else {
                "Innenform angelegt. Rechts lässt sie sich zum Loch machen.".into()
            };
        }
    }

    pub(crate) fn to_screen(&self, rect: Rect, w: P2) -> Pos2 {
        rect.center() + self.pan + Vec2::new(w[0] as f32 * self.scale, -w[1] as f32 * self.scale)
    }

    fn to_world(&self, rect: Rect, s: Pos2) -> P2 {
        let d = s - rect.center() - self.pan;
        [(d.x / self.scale) as f64, (-d.y / self.scale) as f64]
    }

    fn fit(&mut self, rect: Rect, project: &Project, offsets: &[P2]) {
        let mut all = Vec::new();
        for (pc, off) in project.pieces.iter().zip(offsets) {
            all.extend(
                outline_polygon(&pc.outline, 8)
                    .into_iter()
                    .map(|p| add(p, *off)),
            );
        }
        if all.is_empty() {
            all = vec![[-500.0, -500.0], [500.0, 500.0]];
        }
        let b = bounds(&all);
        let (w, h) = (
            (b.max_x - b.min_x).max(1.0) as f32,
            (b.max_y - b.min_y).max(1.0) as f32,
        );
        self.scale = ((rect.width() - 40.0) / w)
            .min((rect.height() - 40.0) / h)
            .max(0.01);
        let c = Vec2::new(
            ((b.min_x + b.max_x) / 2.0) as f32,
            ((b.min_y + b.max_y) / 2.0) as f32,
        );
        self.pan = Vec2::new(-c.x * self.scale, c.y * self.scale);
    }

    /// Nächster Konturpunkt in Bildpunkten: (Teil-ID, Index).
    fn pick_point(
        &self,
        rect: Rect,
        project: &Project,
        offsets: &[P2],
        pos: Pos2,
        prefer: Option<&str>,
    ) -> Option<(String, usize)> {
        let mut best: Option<(f32, bool, String, usize)> = None;
        for (pc, off) in project.pieces.iter().zip(offsets) {
            let preferred = prefer == Some(pc.id.as_str());
            for (i, p) in pc.outline.iter().enumerate() {
                let d = self.to_screen(rect, add(p.pos(), *off)).distance(pos);
                if d > PICK_PX {
                    continue;
                }
                let better = match &best {
                    None => true,
                    Some((bd, bp, ..)) => (preferred && !bp) || (preferred == *bp && d < *bd),
                };
                if better {
                    best = Some((d, preferred, pc.id.clone(), i));
                }
            }
        }
        best.map(|(_, _, id, i)| (id, i))
    }

    /// Oberstes Teil unter dem Zeiger.
    fn pick_piece(
        &self,
        rect: Rect,
        project: &Project,
        offsets: &[P2],
        pos: Pos2,
    ) -> Option<String> {
        let w = self.to_world(rect, pos);
        project
            .pieces
            .iter()
            .zip(offsets)
            .rev()
            .find(|(pc, off)| point_in_polygon(sub(w, **off), &outline_polygon(&pc.outline, 12)))
            .map(|(pc, _)| pc.id.clone())
    }

    /// Nächste Kante innerhalb des Fangradius: (Teil-ID, Kante, Anteil).
    fn pick_edge(
        &self,
        rect: Rect,
        project: &Project,
        offsets: &[P2],
        pos: Pos2,
    ) -> Option<(String, usize, f64)> {
        let w = self.to_world(rect, pos);
        let mut best: Option<(f64, String, usize, f64)> = None;
        for (pc, off) in project.pieces.iter().zip(offsets) {
            let hit = nearest_edge(&pc.outline, sub(w, *off));
            if best.as_ref().is_none_or(|b| hit.dist < b.0) {
                best = Some((hit.dist, pc.id.clone(), hit.edge, hit.fraction));
            }
        }
        best.filter(|b| b.0 * self.scale as f64 <= PICK_PX as f64)
            .map(|(_, id, e, f)| (id, e, f))
    }

    fn edge_polyline(
        &self,
        rect: Rect,
        pc: &Piece,
        off: P2,
        edge: usize,
        from: f64,
        to: f64,
    ) -> Vec<Pos2> {
        let t = edge_table_default(&pc.outline, edge);
        (0..=24)
            .map(|s| {
                self.to_screen(
                    rect,
                    add(
                        point_at_fraction(&t, from + (to - from) * s as f64 / 24.0),
                        off,
                    ),
                )
            })
            .collect()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, rect: Rect, app: &mut GarmentApp) {
        let project = app.history.present().clone();
        let offsets = sheet_offsets(&project);
        if self.scale <= 0.0 || self.fit_next {
            self.fit(rect, &project, &offsets);
            self.fit_next = false;
        }
        let resp = ui.interact(
            rect,
            ui.scope_id().with("schnittansicht"),
            Sense::click_and_drag(),
        );
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, Color32::from_gray(246));
        let hover = resp.hover_pos();
        if self.last_tool != Some(app.tool) {
            if self.last_tool.is_some() {
                app.status = app.tool.hint().into();
            }
            self.last_tool = Some(app.tool);
            self.construct = None;
            self.measure = None;
        }
        if app.selected_piece.is_none() {
            self.selected_edge = None;
        }

        // Zoom um den Zeiger
        if let Some(h) = hover {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let before = self.to_world(rect, h);
                self.scale = (self.scale * (scroll * 0.002).exp()).clamp(0.02, 20.0);
                let after = self.to_screen(rect, before);
                self.pan += h - after;
            }
        }
        if resp.dragged_by(egui::PointerButton::Middle) {
            self.pan += resp.drag_delta();
        }

        self.handle_input(ui, rect, &resp, app, &project, &offsets);

        // Zeichnen nach der Eingabe, damit Änderungen sofort sichtbar sind
        let project = app.history.present().clone();
        let offsets = sheet_offsets(&project);
        self.draw_grid(&painter, rect);
        for (i, (pc, off)) in project.pieces.iter().zip(&offsets).enumerate() {
            self.draw_allowance(&painter, rect, pc, *off, piece_color(i));
        }
        for (i, (pc, off)) in project.pieces.iter().zip(&offsets).enumerate() {
            let selected = app.selected_piece.as_deref() == Some(pc.id.as_str());
            self.draw_piece(
                &painter,
                rect,
                pc,
                *off,
                piece_color(i),
                selected,
                app.selected_point.filter(|_| selected),
            );
        }
        self.draw_map(&painter, rect, app, &project, &offsets);
        for (k, s) in project.seams.iter().enumerate() {
            let col = SEAM_COLORS[k % SEAM_COLORS.len()];
            for side in s.sides() {
                if let Some(idx) = project.piece_index(&side.piece_id) {
                    let pc = &project.pieces[idx];
                    if side.edge < pc.outline.len() {
                        let line = self.edge_polyline(
                            rect,
                            pc,
                            offsets[idx],
                            side.edge,
                            side.from,
                            side.to,
                        );
                        painter.add(Shape::line(line.clone(), Stroke::new(4.0, col)));
                        let mid = line[line.len() / 2];
                        painter.text(
                            mid + Vec2::new(6.0, -6.0),
                            egui::Align2::LEFT_BOTTOM,
                            format!("{}", k + 1),
                            egui::FontId::proportional(11.0),
                            col,
                        );
                    }
                }
            }
        }
        for pin in &project.pins {
            if let Some(idx) = project.piece_index(&pin.piece_id) {
                let s = self.to_screen(rect, add(pin.at, offsets[idx]));
                painter.circle(
                    s,
                    4.0,
                    Color32::from_rgb(220, 40, 60),
                    Stroke::new(1.2, Color32::WHITE),
                );
            }
        }
        self.draw_trims(&painter, rect, app, &project, &offsets);
        self.draw_trim_overlay(&painter, rect, &project, &offsets);
        if !self.hide_nest {
            self.draw_nest(&painter, rect, &project, &offsets);
        }
        self.draw_construction(&painter, rect, app, &project, &offsets, hover);
        self.draw_tool_overlay(&painter, rect, app, &project, &offsets, hover);
        self.tool_options(ui, rect, app);
    }

    fn handle_input(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        resp: &egui::Response,
        app: &mut GarmentApp,
        project: &Project,
        offsets: &[P2],
    ) {
        let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
        match app.tool {
            Tool::Select | Tool::Grab => {
                if resp.drag_started_by(egui::PointerButton::Primary)
                    && let Some(p) = resp.interact_pointer_pos()
                {
                    let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
                    if let Some(d) = self.pick_handle_or_grain(rect, app, project, offsets, press) {
                        app.history.begin_gesture();
                        self.drag = Some(d);
                    } else if let Some(id) = self.pick_trim(rect, project, offsets, press, false) {
                        app.selected_trim = Some(id.clone());
                        app.selected_piece = trim_piece(project, &id);
                        app.selected_point = None;
                        app.history.begin_gesture();
                        self.drag = Some(Drag::Trim { id });
                    } else if let Some((id, index)) = self.pick_point(
                        rect,
                        project,
                        offsets,
                        press,
                        app.selected_piece.as_deref(),
                    ) {
                        app.selected_piece = Some(id.clone());
                        app.selected_point = Some(index);
                        self.selected_edge = None;
                        app.history.begin_gesture();
                        self.drag = Some(Drag::Point { id, index });
                    } else if let Some(id) = self.pick_piece(rect, project, offsets, press) {
                        let idx = project.piece_index(&id).unwrap();
                        app.selected_piece = Some(id.clone());
                        app.selected_point = None;
                        app.history.begin_gesture();
                        self.drag = Some(Drag::Piece {
                            id,
                            start_sheet: offsets[idx],
                            start_world: self.to_world(rect, press),
                        });
                    } else {
                        self.drag = Some(Drag::Pan);
                    }
                }
                if resp.dragged_by(egui::PointerButton::Primary)
                    && let Some(p) = pointer
                {
                    let w = self.to_world(rect, p);
                    match &self.drag {
                        Some(Drag::Point { id, index }) => {
                            if let Some(idx) = project.piece_index(id) {
                                let local = sub(w, offsets[idx]);
                                app.run(Command::MovePoint {
                                    id: id.clone(),
                                    index: *index,
                                    x: local[0].round(),
                                    y: local[1].round(),
                                });
                            }
                        }
                        Some(Drag::Piece {
                            id,
                            start_sheet,
                            start_world,
                        }) => {
                            let d = sub(w, *start_world);
                            app.run(Command::MoveOnSheet {
                                id: id.clone(),
                                x: (start_sheet[0] + d[0]).round(),
                                y: (start_sheet[1] + d[1]).round(),
                            });
                        }
                        Some(Drag::Pan) => self.pan += resp.drag_delta(),
                        Some(Drag::Trim { id }) => {
                            let id = id.clone();
                            self.drag_trim(app, project, offsets, &id, w);
                        }
                        Some(Drag::Handle { id, index, out }) => {
                            let (id, index, out) = (id.clone(), *index, *out);
                            let shift = ui.input(|i| i.modifiers.shift);
                            self.drag_handle(app, project, offsets, &id, index, out, w, shift);
                        }
                        Some(Drag::Grain { id, center }) => {
                            // Knopf sitzt am unteren Ende des Pfeils
                            let d = sub(*center, w);
                            let mut g = d[0].atan2(d[1]).to_degrees();
                            let step = if ui.input(|i| i.modifiers.shift) {
                                45.0
                            } else {
                                1.0
                            };
                            g = (g / step).round() * step;
                            let g = g.rem_euclid(180.0);
                            app.run(Command::SetGrain {
                                id: id.clone(),
                                grain: g,
                            });
                            app.status =
                                format!("Fadenlauf {g:.0}° (Umschalt rastet in 45°-Schritten)");
                        }
                        None => {}
                    }
                }
                if resp.drag_stopped() {
                    if matches!(
                        self.drag,
                        Some(
                            Drag::Point { .. }
                                | Drag::Trim { .. }
                                | Drag::Piece { .. }
                                | Drag::Handle { .. }
                                | Drag::Grain { .. }
                        )
                    ) {
                        app.history.end_gesture();
                    }
                    self.drag = None;
                }
                if resp.double_clicked()
                    && let Some(p) = pointer
                {
                    if let Some((id, edge, fraction)) = self.pick_edge(rect, project, offsets, p) {
                        let pc = project.piece(&id).unwrap();
                        let at =
                            point_at_fraction(&edge_table_default(&pc.outline, edge), fraction);
                        if app.run(Command::InsertPoint {
                            id: id.clone(),
                            edge,
                            x: at[0].round(),
                            y: at[1].round(),
                            fraction,
                        }) {
                            app.selected_piece = Some(id);
                            app.selected_point = Some(edge + 1);
                            app.status = "Punkt eingefügt".into();
                        }
                    }
                } else if resp.clicked()
                    && let Some(p) = pointer
                {
                    app.selected_trim = None;
                    let edge_hit = self.pick_edge(rect, project, offsets, p).is_some()
                        || self.pick_point(rect, project, offsets, p, None).is_some();
                    let trim = self
                        .pick_trim(rect, project, offsets, p, false)
                        .or_else(|| {
                            (!edge_hit)
                                .then(|| self.pick_trim(rect, project, offsets, p, true))
                                .flatten()
                        });
                    if let Some(id) = trim {
                        app.selected_piece = trim_piece(project, &id);
                        app.selected_point = None;
                        self.selected_edge = None;
                        app.status = trim_label(project, &id);
                        app.selected_trim = Some(id);
                    } else if let Some((id, index)) =
                        self.pick_point(rect, project, offsets, p, app.selected_piece.as_deref())
                    {
                        app.selected_piece = Some(id);
                        app.selected_point = Some(index);
                        self.selected_edge = None;
                    } else if let Some((id, edge, _)) = self.pick_edge(rect, project, offsets, p) {
                        let len = project
                            .piece(&id)
                            .map(|pc| edge_table_default(&pc.outline, edge).length)
                            .unwrap_or(0.0);
                        app.status = format!("Kante {edge}: {}", tools::fmt_len(len));
                        app.selected_piece = Some(id);
                        app.selected_point = None;
                        self.selected_edge = Some(edge);
                    } else if let Some(id) = self.pick_piece(rect, project, offsets, p) {
                        app.selected_piece = Some(id);
                        app.selected_point = None;
                        self.selected_edge = None;
                    } else {
                        app.selected_piece = None;
                        app.selected_point = None;
                        self.selected_edge = None;
                    }
                }
                if resp.secondary_clicked()
                    && let Some(p) = pointer
                    && let Some((id, index)) =
                        self.pick_point(rect, project, offsets, p, app.selected_piece.as_deref())
                {
                    let kind = match project.piece(&id).unwrap().outline[index].kind {
                        PointKind::Corner => PointKind::Smooth,
                        PointKind::Smooth => PointKind::Corner,
                    };
                    app.run(Command::SetPointKind {
                        id: id.clone(),
                        index,
                        kind,
                    });
                    app.status = format!(
                        "Punkt ist jetzt {}",
                        if kind == PointKind::Smooth {
                            "rund"
                        } else {
                            "eckig"
                        }
                    );
                }
            }
            Tool::Draw => {
                if resp.clicked()
                    && let Some(p) = pointer
                {
                    let close = self.draw_points.len() >= 3
                        && self.to_screen(rect, self.draw_points[0]).distance(p) <= PICK_PX;
                    if close {
                        self.finish_drawing(app);
                    } else {
                        let w = self.to_world(rect, p);
                        self.draw_points.push([w[0].round(), w[1].round()]);
                        app.status = "Weiter klicken; ersten Punkt anklicken oder Eingabe schließt die Form, Esc bricht ab".into();
                    }
                }
                if self.draw_points.len() >= 3 && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.finish_drawing(app);
                }
                if resp.dragged_by(egui::PointerButton::Primary) {
                    self.pan += resp.drag_delta();
                }
            }
            Tool::Seam => {
                let more = ui.input(|i| i.modifiers.shift);
                if resp.drag_started_by(egui::PointerButton::Primary)
                    && let Some(p) = resp.interact_pointer_pos()
                {
                    let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
                    self.seam_drag = self
                        .pick_edge(rect, project, offsets, press)
                        .map(|(id, e, f)| (id, e, snap_fraction(f)));
                }
                if resp.dragged_by(egui::PointerButton::Primary) && self.seam_drag.is_none() {
                    self.pan += resp.drag_delta();
                }
                if resp.drag_stopped()
                    && let Some((id, edge, f0)) = self.seam_drag.take()
                    && let Some(p) = pointer
                    && let Some(f1) = self.edge_fraction(rect, project, offsets, &id, edge, p)
                {
                    let f1 = snap_fraction(f1);
                    let len = project
                        .piece(&id)
                        .map(|pc| edge_table_default(&pc.outline, edge).length)
                        .unwrap_or(0.0);
                    if (f1 - f0).abs() * len >= 5.0 {
                        let side = usize::from(self.seam_on_b);
                        self.seam_sides[side].push(SeamSide {
                            piece_id: id,
                            edge,
                            from: f0,
                            to: f1,
                        });
                        self.seam_segment_added(app, project, more);
                    }
                }
                if resp.clicked()
                    && let Some(p) = pointer
                    && let Some((id, edge, _)) = self.pick_edge(rect, project, offsets, p)
                {
                    let side = usize::from(self.seam_on_b);
                    self.seam_sides[side].push(SeamSide::whole(&id, edge));
                    self.seam_segment_added(app, project, more);
                }
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.finish_seam_side(app, project);
                }
            }
            Tool::Line | Tool::Shape => {
                if resp.clicked()
                    && let Some(p) = pointer
                {
                    if self.inner_piece.is_none() {
                        self.inner_piece = self
                            .pick_piece(rect, project, offsets, p)
                            .or_else(|| app.selected_piece.clone());
                        app.selected_piece = self.inner_piece.clone();
                        app.selected_point = None;
                    }
                    match self
                        .inner_piece
                        .as_ref()
                        .and_then(|id| project.piece_index(id))
                    {
                        None => {
                            self.inner_piece = None;
                            app.status = "In ein Schnittteil klicken".into();
                        }
                        Some(idx) => {
                            let local = sub(self.to_world(rect, p), offsets[idx]);
                            let close = app.tool == Tool::Shape
                                && self.inner_points.len() >= 3
                                && self
                                    .to_screen(rect, add(self.inner_points[0], offsets[idx]))
                                    .distance(p)
                                    <= PICK_PX;
                            if close {
                                self.finish_inner(app, project);
                            } else {
                                self.inner_points.push([local[0].round(), local[1].round()]);
                                app.status = if app.tool == Tool::Line {
                                    "Weiter klicken; Eingabe oder Doppelklick beendet die Linie, Esc bricht ab".into()
                                } else {
                                    "Weiter klicken; ersten Punkt anklicken oder Eingabe schließt die Form".into()
                                };
                            }
                        }
                    }
                }
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if enter || (app.tool == Tool::Line && resp.double_clicked()) {
                    self.finish_inner(app, project);
                }
                if resp.dragged_by(egui::PointerButton::Primary) {
                    self.pan += resp.drag_delta();
                }
            }
            Tool::Pin | Tool::Styleline => {
                if resp.dragged_by(egui::PointerButton::Primary) {
                    self.pan += resp.drag_delta();
                }
            }
            Tool::Rect | Tool::Ellipse | Tool::Curve | Tool::Dart | Tool::Measure => {
                self.construction_input(ui, rect, resp, app, project, offsets);
            }
            Tool::Topstitch
            | Tool::Button
            | Tool::Buttonhole
            | Tool::Zipper
            | Tool::Trace
            | Tool::Steam
            | Tool::Distress
            | Tool::Tack
            | Tool::HookLoop
            | Tool::Piping
            | Tool::Lacing
            | Tool::Pom => {
                self.trims_input(ui, rect, resp, app, project, offsets);
            }
        }
        if app.tool != Tool::Zipper {
            self.zipper_a = None;
        }
        if app.tool != Tool::Tack {
            self.tack_a = None;
        }
        if app.tool != Tool::HookLoop {
            self.hook_loop_pts.clear();
        }
        if app.tool != Tool::Lacing {
            self.lace_pts.clear();
        }
        if app.tool != Tool::Pom {
            self.pom_a = None;
        }
        if app.tool != Tool::Trace {
            self.trace_sel = None;
        }
        if app.tool != Tool::Draw {
            self.draw_points.clear();
        }
        if app.tool != Tool::Seam {
            self.seam_sides = Default::default();
            self.seam_on_b = false;
        }
        if !matches!(app.tool, Tool::Seam | Tool::Topstitch | Tool::Zipper) {
            self.seam_drag = None;
        }
        if !matches!(app.tool, Tool::Line | Tool::Shape) {
            self.inner_piece = None;
            self.inner_points.clear();
        }
    }

    fn finish_drawing(&mut self, app: &mut GarmentApp) {
        let mut pts = std::mem::take(&mut self.draw_points);
        if signed_area(&pts) < 0.0 {
            pts.reverse();
        }
        let outline = pts
            .iter()
            .map(|p| OutlinePoint::corner(p[0], p[1]))
            .collect();
        add_drawn_piece(app, outline);
    }

    /// Auswertungskarte auf den Teilen: das Simulationsnetz in seiner 2D-Ruhelage,
    /// je Punkt in der Farbe der Karte. Teile, deren Kontur in der simulierten Größe
    /// anders aussieht als im Schnitt (Größensatz), bleiben ohne Karte.
    fn draw_map(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        app: &mut GarmentApp,
        project: &Project,
        offsets: &[P2],
    ) {
        let Some(sim) = app.sim.as_ref() else { return };
        let Some((id, colors)) = &app.maps.pattern_colors else {
            return;
        };
        let mesh = &sim.prep.mesh;
        if *id != sim.prep.setup.particles.as_ptr() as usize || colors.len() != mesh.rest2d.len() {
            return;
        }
        // Teil der Simulation -> Versatz im Schnitt
        let place: Vec<Option<P2>> = sim
            .built_from
            .pieces
            .iter()
            .map(|sp| {
                let idx = project.piece_index(&sp.id)?;
                (project.pieces[idx].outline == sp.outline).then_some(offsets[idx])
            })
            .collect();
        let mut out = egui::Mesh::default();
        for t in &mesh.triangles {
            let Some(off) = place
                .get(mesh.piece_of[t[0] as usize] as usize)
                .copied()
                .flatten()
            else {
                continue;
            };
            let base = out.vertices.len() as u32;
            for &v in t {
                let c = colors[v as usize];
                out.colored_vertex(
                    self.to_screen(rect, add(mesh.rest2d[v as usize], off)),
                    Color32::from_rgb(c[0], c[1], c[2]),
                );
            }
            out.add_triangle(base, base + 1, base + 2);
        }
        painter.add(Shape::mesh(out));
        for (sp, off) in sim.built_from.pieces.iter().zip(&place) {
            let Some(off) = off else { continue };
            let line: Vec<Pos2> = outline_polygon(&sp.outline, 16)
                .iter()
                .map(|p| self.to_screen(rect, add(*p, *off)))
                .collect();
            painter.add(Shape::closed_line(
                line,
                Stroke::new(1.2, Color32::from_gray(60)),
            ));
        }
    }

    fn draw_grid(&self, painter: &egui::Painter, rect: Rect) {
        let step_mm = if self.scale > 0.5 { 10.0 } else { 100.0 };
        let a = self.to_world(rect, rect.left_bottom());
        let b = self.to_world(rect, rect.right_top());
        let line = |major: bool| {
            Stroke::new(
                1.0,
                if major {
                    Color32::from_gray(222)
                } else {
                    Color32::from_gray(236)
                },
            )
        };
        let mut x = (a[0] / step_mm).floor() * step_mm;
        while x <= b[0] {
            let sx = self.to_screen(rect, [x, 0.0]).x;
            painter.line_segment(
                [Pos2::new(sx, rect.top()), Pos2::new(sx, rect.bottom())],
                line((x / 100.0).fract().abs() < 1e-6),
            );
            x += step_mm;
        }
        let mut y = (a[1] / step_mm).floor() * step_mm;
        while y <= b[1] {
            let sy = self.to_screen(rect, [0.0, y]).y;
            painter.line_segment(
                [Pos2::new(rect.left(), sy), Pos2::new(rect.right(), sy)],
                line((y / 100.0).fract().abs() < 1e-6),
            );
            y += step_mm;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_piece(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        pc: &Piece,
        off: P2,
        color: [u8; 4],
        selected: bool,
        sel_point: Option<usize>,
    ) {
        let poly = outline_polygon(&pc.outline, 16);
        if poly.len() < 3 {
            return;
        }
        // Füllung über eine Randvernetzung (Teile können konkav sein)
        let m = triangulate_polygon(&poly, 1e9);
        let alpha = match (pc.state, selected) {
            (PieceState::Deactivated, _) => 25,
            (_, true) => 120,
            _ => 70,
        };
        let fill = with_alpha(color, alpha);
        let mut mesh = egui::Mesh::default();
        for p in &m.points {
            mesh.colored_vertex(self.to_screen(rect, add(*p, off)), fill);
        }
        for t in &m.triangles {
            mesh.add_triangle(t[0], t[1], t[2]);
        }
        painter.add(Shape::mesh(mesh));
        let outline: Vec<Pos2> = poly
            .iter()
            .map(|p| self.to_screen(rect, add(*p, off)))
            .collect();
        painter.add(Shape::closed_line(
            outline,
            Stroke::new(
                if selected { 2.0 } else { 1.2 },
                with_alpha(color, 255).gamma_multiply(0.7),
            ),
        ));
        // Innenformen: Löcher in Hintergrundfarbe, sonst nur Umriss
        let ink = with_alpha(color, 255).gamma_multiply(0.55);
        for shape in &pc.internal_shapes {
            let poly = outline_polygon(&shape.outline, 16);
            if poly.len() < 3 {
                continue;
            }
            let pts: Vec<Pos2> = poly
                .iter()
                .map(|p| self.to_screen(rect, add(*p, off)))
                .collect();
            if shape.hole {
                let m = triangulate_polygon(&poly, 1e9);
                let mut mesh = egui::Mesh::default();
                for p in &m.points {
                    mesh.colored_vertex(
                        self.to_screen(rect, add(*p, off)),
                        Color32::from_gray(246),
                    );
                }
                for t in &m.triangles {
                    mesh.add_triangle(t[0], t[1], t[2]);
                }
                painter.add(Shape::mesh(mesh));
            }
            painter.add(Shape::closed_line(pts, Stroke::new(1.2, ink)));
        }
        // Innenlinien: gefaltete gestrichelt
        for line in &pc.internal_lines {
            let pts: Vec<Pos2> = line
                .points
                .iter()
                .map(|p| self.to_screen(rect, add(*p, off)))
                .collect();
            if (line.fold_angle - 180.0).abs() > 0.5 {
                painter.extend(Shape::dashed_line(&pts, Stroke::new(1.6, ink), 6.0, 4.0));
                if let Some(last) = pts.last() {
                    painter.text(
                        *last + Vec2::new(4.0, -4.0),
                        egui::Align2::LEFT_BOTTOM,
                        format!("{:.0}°", line.fold_angle),
                        egui::FontId::proportional(10.0),
                        ink,
                    );
                }
            } else {
                painter.add(Shape::line(pts, Stroke::new(1.4, ink)));
            }
        }
        self.draw_finishing(painter, rect, pc, off);
        for (i, p) in pc.outline.iter().enumerate() {
            let s = self.to_screen(rect, add(p.pos(), off));
            let active = sel_point == Some(i);
            let r = if active {
                5.0
            } else if selected {
                4.0
            } else {
                3.0
            };
            let fill = if active {
                Color32::from_rgb(255, 140, 0)
            } else {
                Color32::WHITE
            };
            let stroke = Stroke::new(1.2, Color32::from_gray(60));
            match p.kind {
                PointKind::Corner => {
                    painter.rect(
                        Rect::from_center_size(s, Vec2::splat(r * 2.0)),
                        0.0,
                        fill,
                        stroke,
                        egui::StrokeKind::Middle,
                    );
                }
                PointKind::Smooth => {
                    painter.circle(s, r, fill, stroke);
                }
            }
        }
        let b = bounds(&poly);
        let c = self.to_screen(
            rect,
            add([(b.min_x + b.max_x) / 2.0, (b.min_y + b.max_y) / 2.0], off),
        );
        let label = match pc.state {
            PieceState::Active => pc.name.clone(),
            state => format!("{} ({})", pc.name, state.label().to_lowercase()),
        };
        painter.text(
            c,
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(13.0),
            Color32::from_gray(50),
        );
    }

    /// Umrisse aller Größen des Größensatzes, die aktive kräftiger, mit Legende.
    fn draw_nest(&self, painter: &egui::Painter, rect: Rect, project: &Project, offsets: &[P2]) {
        let Some(g) = &project.grading else { return };
        let n = g.sizes.len();
        for i in 0..n {
            if i == g.base {
                continue;
            }
            let [r, gr, b] = gs_export::pattern::size_rgb(i, n);
            let col = Color32::from_rgb(r, gr, b);
            let width = if i == g.active { 2.2 } else { 1.0 };
            let sized = gs_model::grading::graded(project, i);
            for (pc, off) in sized.pieces.iter().zip(offsets) {
                let pts: Vec<Pos2> = outline_polygon(&pc.outline, 16)
                    .iter()
                    .map(|p| self.to_screen(rect, add(*p, *off)))
                    .collect();
                if pts.len() > 2 {
                    painter.add(Shape::closed_line(
                        pts,
                        Stroke::new(width, col.gamma_multiply(0.85)),
                    ));
                }
            }
        }
        // Legende unten links
        let mut x = rect.left() + 10.0;
        let y = rect.bottom() - 14.0;
        for (i, s) in g.sizes.iter().enumerate() {
            let [r, gr, b] = gs_export::pattern::size_rgb(i, n);
            let col = if i == g.base {
                Color32::from_gray(60)
            } else {
                Color32::from_rgb(r, gr, b)
            };
            painter.line_segment(
                [Pos2::new(x, y), Pos2::new(x + 14.0, y)],
                Stroke::new(if i == g.active { 3.0 } else { 1.5 }, col),
            );
            let label = if i == g.base {
                format!("{} Grund", s.name)
            } else {
                s.name.clone()
            };
            let r = painter.text(
                Pos2::new(x + 18.0, y),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(if i == g.active { 13.0 } else { 11.0 }),
                Color32::from_gray(if i == g.active { 20 } else { 80 }),
            );
            x = r.right() + 12.0;
        }
    }

    fn draw_tool_overlay(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        app: &GarmentApp,
        project: &Project,
        offsets: &[P2],
        hover: Option<Pos2>,
    ) {
        let accent = Color32::from_rgb(255, 120, 0);
        match app.tool {
            Tool::Draw => {
                let mut pts: Vec<Pos2> = self
                    .draw_points
                    .iter()
                    .map(|p| self.to_screen(rect, *p))
                    .collect();
                for p in &pts {
                    painter.circle(*p, 4.0, Color32::WHITE, Stroke::new(1.5, accent));
                }
                if let Some(h) = hover {
                    pts.push(h);
                }
                if pts.len() >= 2 {
                    painter.add(Shape::line(pts, Stroke::new(1.5, accent)));
                }
                if self.draw_points.len() >= 3 {
                    painter.circle_stroke(
                        self.to_screen(rect, self.draw_points[0]),
                        PICK_PX,
                        Stroke::new(1.0, accent),
                    );
                }
            }
            Tool::Seam => {
                let draw = |side: &SeamSide, col: Color32, width: f32| {
                    if let Some(idx) = project.piece_index(&side.piece_id) {
                        let pc = &project.pieces[idx];
                        if side.edge < pc.outline.len() {
                            painter.add(Shape::line(
                                self.edge_polyline(
                                    rect,
                                    pc,
                                    offsets[idx],
                                    side.edge,
                                    side.from,
                                    side.to,
                                ),
                                Stroke::new(width, col),
                            ));
                        }
                    }
                };
                let side_b = Color32::from_rgb(40, 120, 230);
                for s in &self.seam_sides[0] {
                    draw(s, accent, 6.0);
                }
                for s in &self.seam_sides[1] {
                    draw(s, side_b, 6.0);
                }
                let current = if self.seam_on_b { side_b } else { accent };
                if let Some((id, edge, f0)) = &self.seam_drag
                    && let Some(h) = hover
                    && let Some(f1) = self.edge_fraction(rect, project, offsets, id, *edge, h)
                {
                    draw(
                        &SeamSide {
                            piece_id: id.clone(),
                            edge: *edge,
                            from: *f0,
                            to: snap_fraction(f1),
                        },
                        current,
                        6.0,
                    );
                } else if let Some(h) = hover
                    && let Some((id, edge, _)) = self.pick_edge(rect, project, offsets, h)
                {
                    draw(
                        &SeamSide::whole(&id, edge),
                        current.gamma_multiply(0.5),
                        6.0,
                    );
                }
            }
            Tool::Line | Tool::Shape => {
                if let Some(idx) = self
                    .inner_piece
                    .as_ref()
                    .and_then(|id| project.piece_index(id))
                {
                    let mut pts: Vec<Pos2> = self
                        .inner_points
                        .iter()
                        .map(|p| self.to_screen(rect, add(*p, offsets[idx])))
                        .collect();
                    for p in &pts {
                        painter.circle(*p, 3.5, Color32::WHITE, Stroke::new(1.5, accent));
                    }
                    if let Some(h) = hover {
                        pts.push(h);
                    }
                    if pts.len() >= 2 {
                        painter.add(Shape::line(pts, Stroke::new(1.5, accent)));
                    }
                }
            }
            _ => {}
        }
    }
}
