//! Konstruktionswerkzeuge der Schnittansicht: Rechteck und Ellipse aufziehen,
//! Kanten biegen, Abnäher setzen, messen, Bézier-Griffe und Fadenlauf ziehen,
//! Maße, Nahtzugaben und Fadenlauf zeichnen.

use super::{Drag, PICK_PX, PatternView, add, add_drawn_piece, sub, with_alpha};
use crate::app::{GarmentApp, Tool};
use egui::{Align2, Color32, FontId, Pos2, Rect, Shape, Stroke, Vec2};
use gs_model::geometry::{
    P2, allowance_outline, bounds, edge_control_points, edge_table_default, is_straight,
    outline_polygon, point_at_fraction,
};
use gs_model::{Command, OutlinePoint, Piece, PointKind, Project};

/// Bézier-Faktor für Viertelkreise.
const KAPPA: f64 = 0.552_284_75;

/// Laufende Geste eines Konstruktionswerkzeugs.
pub(super) enum Gesture {
    /// Rechteck oder Ellipse: Startpunkt (Welt)
    Span(P2),
    /// Kante biegen: Teil, Kante, Anteil beim Anfassen, Startpunkt (Welt) und die
    /// beiden inneren Kontrollpunkte beim Start (im Teil)
    Bend {
        id: String,
        edge: usize,
        fraction: f64,
        start: P2,
        c1: P2,
        c2: P2,
        a_in: Option<[f64; 2]>,
        b_out: Option<[f64; 2]>,
    },
    /// Abnäher: Teil, Kante, Anteil und Ansatzpunkt (Welt)
    Dart {
        id: String,
        edge: usize,
        fraction: f64,
        start: P2,
    },
    /// Maßband: Startpunkt (Welt)
    Measure(P2),
}

/// Länge in cm mit einer Nachkommastelle (wie im Schnitt üblich).
pub fn fmt_len(mm: f64) -> String {
    format!("{:.1} cm", mm / 10.0).replace('.', ",")
}

/// Ellipse um `c` mit Halbachsen `rx`, `ry`, gegen den Uhrzeigersinn ab unten.
pub fn ellipse_outline(c: P2, rx: f64, ry: f64) -> Vec<OutlinePoint> {
    let (kx, ky) = (KAPPA * rx, KAPPA * ry);
    vec![
        OutlinePoint::smooth(c[0], c[1] - ry)
            .with_in([-kx, 0.0])
            .with_out([kx, 0.0]),
        OutlinePoint::smooth(c[0] + rx, c[1])
            .with_in([0.0, -ky])
            .with_out([0.0, ky]),
        OutlinePoint::smooth(c[0], c[1] + ry)
            .with_in([kx, 0.0])
            .with_out([-kx, 0.0]),
        OutlinePoint::smooth(c[0] - rx, c[1])
            .with_in([0.0, ky])
            .with_out([0.0, -ky]),
    ]
}

fn len2(v: P2) -> f64 {
    v[0].hypot(v[1])
}

fn piece_frame(project: &Project, offsets: &[P2], id: &str) -> Option<(usize, P2)> {
    let idx = project.piece_index(id)?;
    Some((idx, offsets[idx]))
}

/// Fadenlaufpfeil eines Teils: Mitte und halbe Länge (mm, im Teil).
fn grain_arrow(pc: &Piece) -> (P2, P2) {
    let b = bounds(&outline_polygon(&pc.outline, 8));
    let c = [(b.min_x + b.max_x) / 2.0, (b.min_y + b.max_y) / 2.0];
    let half = ((b.max_y - b.min_y).min(b.max_x - b.min_x) * 0.35).clamp(30.0, 250.0);
    let g = pc.grain.to_radians();
    (c, [g.sin() * half, g.cos() * half])
}

/// Wirksame Griffe eines Punkts (auch automatische runder Punkte), relativ zum Punkt.
fn effective_handles(pc: &Piece, index: usize) -> (P2, P2) {
    let n = pc.outline.len();
    let p = pc.outline[index].pos();
    let before = edge_control_points(&pc.outline, (index + n - 1) % n);
    let after = edge_control_points(&pc.outline, index);
    (sub(before[2], p), sub(after[1], p))
}

impl PatternView {
    /// Griff des gewählten Punkts oder Fadenlaufknopf des gewählten Teils unter dem Zeiger.
    pub(super) fn pick_handle_or_grain(
        &self,
        rect: Rect,
        app: &GarmentApp,
        project: &Project,
        offsets: &[P2],
        pos: Pos2,
    ) -> Option<Drag> {
        let id = app.selected_piece.as_ref()?;
        let (idx, off) = piece_frame(project, offsets, id)?;
        let pc = &project.pieces[idx];
        if let Some(index) = app.selected_point.filter(|&i| i < pc.outline.len()) {
            let p = pc.outline[index].pos();
            let (hin, hout) = effective_handles(pc, index);
            for (h, out) in [(hout, true), (hin, false)] {
                if len2(h) > 1e-6
                    && self.to_screen(rect, add(add(p, h), off)).distance(pos) <= PICK_PX
                {
                    return Some(Drag::Handle {
                        id: id.clone(),
                        index,
                        out,
                    });
                }
            }
        }
        let (c, d) = grain_arrow(pc);
        if self.to_screen(rect, add(sub(c, d), off)).distance(pos) <= PICK_PX {
            return Some(Drag::Grain {
                id: id.clone(),
                center: add(c, off),
            });
        }
        None
    }

    /// Griff ziehen. Bei runden Punkten bleibt der Gegengriff auf einer Linie
    /// (Umschalt löst ihn).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn drag_handle(
        &mut self,
        app: &mut GarmentApp,
        project: &Project,
        offsets: &[P2],
        id: &str,
        index: usize,
        out: bool,
        w: P2,
        free: bool,
    ) {
        let Some((idx, off)) = piece_frame(project, offsets, id) else {
            return;
        };
        let pc = &project.pieces[idx];
        if index >= pc.outline.len() {
            return;
        }
        let pt = &pc.outline[index];
        let h = sub(sub(w, off), pt.pos());
        let h = [h[0].round(), h[1].round()];
        let (hin, hout) = effective_handles(pc, index);
        let other = if out { hin } else { hout };
        let other = if pt.kind == PointKind::Smooth && !free && len2(h) > 1e-6 {
            let l = len2(other);
            [-h[0] / len2(h) * l, -h[1] / len2(h) * l]
        } else {
            other
        };
        let keep = |v: P2| (len2(v) > 1e-6 || pt.kind == PointKind::Smooth).then_some(v);
        let (handle_in, handle_out) = if out {
            (keep(other), keep(h))
        } else {
            (keep(h), keep(other))
        };
        app.run(Command::SetHandles {
            id: id.to_string(),
            index,
            handle_in,
            handle_out,
        });
    }

    /// Eingaben für Rechteck, Ellipse, Kurve, Abnäher und Maßband.
    pub(super) fn construction_input(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        resp: &egui::Response,
        app: &mut GarmentApp,
        project: &Project,
        offsets: &[P2],
    ) {
        let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
        let shift = ui.input(|i| i.modifiers.shift);
        if resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = resp.interact_pointer_pos()
        {
            let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
            let w = self.to_world(rect, press);
            self.construct = match app.tool {
                Tool::Rect | Tool::Ellipse => Some(Gesture::Span([w[0].round(), w[1].round()])),
                Tool::Measure => {
                    self.measure = None;
                    Some(Gesture::Measure(self.snap(rect, project, offsets, press)))
                }
                Tool::Curve => self.pick_edge(rect, project, offsets, press).and_then(
                    |(id, edge, fraction)| {
                        let (idx, _) = piece_frame(project, offsets, &id)?;
                        let pc = &project.pieces[idx];
                        let c = edge_control_points(&pc.outline, edge);
                        let n = pc.outline.len();
                        let (a_in, _) = effective_handles(pc, edge);
                        let (_, b_out) = effective_handles(pc, (edge + 1) % n);
                        let a = &pc.outline[edge];
                        let b = &pc.outline[(edge + 1) % n];
                        app.history.begin_gesture();
                        Some(Gesture::Bend {
                            id,
                            edge,
                            fraction: fraction.clamp(0.15, 0.85),
                            start: w,
                            c1: c[1],
                            c2: c[2],
                            a_in: a
                                .handle_in
                                .or((a.kind == PointKind::Smooth).then_some(a_in)),
                            b_out: b
                                .handle_out
                                .or((b.kind == PointKind::Smooth).then_some(b_out)),
                        })
                    },
                ),
                Tool::Dart => {
                    self.pick_edge(rect, project, offsets, press)
                        .map(|(id, edge, fraction)| Gesture::Dart {
                            id,
                            edge,
                            fraction,
                            start: w,
                        })
                }
                _ => None,
            };
            if self.construct.is_none() && !matches!(app.tool, Tool::Rect | Tool::Ellipse) {
                app.status = "Dafür eine Kante anfassen".into();
            }
        }
        if resp.dragged_by(egui::PointerButton::Primary)
            && let Some(p) = pointer
        {
            let w = self.to_world(rect, p);
            match &self.construct {
                Some(Gesture::Bend {
                    id,
                    edge,
                    fraction,
                    start,
                    c1,
                    c2,
                    a_in,
                    b_out,
                }) => {
                    // Der angefasste Punkt folgt dem Zeiger: B(f) verschiebt sich um 3f(1-f)·k
                    let d = sub(w, *start);
                    let s = 3.0 * fraction * (1.0 - fraction);
                    let k = [d[0] / s, d[1] / s];
                    if let Some((idx, _)) = piece_frame(project, offsets, id) {
                        let pc = &project.pieces[idx];
                        let n = pc.outline.len();
                        let (ia, ib) = (*edge, (*edge + 1) % n);
                        let (pa, pb) = (pc.outline[ia].pos(), pc.outline[ib].pos());
                        let out = sub(add(*c1, k), pa);
                        let inn = sub(add(*c2, k), pb);
                        let r = |v: P2| [v[0].round(), v[1].round()];
                        app.run(Command::SetHandles {
                            id: id.clone(),
                            index: ia,
                            handle_in: *a_in,
                            handle_out: Some(r(out)),
                        });
                        app.run(Command::SetHandles {
                            id: id.clone(),
                            index: ib,
                            handle_in: Some(r(inn)),
                            handle_out: *b_out,
                        });
                        let len =
                            edge_table_default(&app.history.present().pieces[idx].outline, *edge)
                                .length;
                        app.status = format!("Kante {edge}: {}", fmt_len(len));
                    }
                }
                Some(Gesture::Span(_) | Gesture::Dart { .. } | Gesture::Measure(_)) => {}
                None => self.pan += resp.drag_delta(),
            }
        }
        if resp.drag_stopped()
            && let Some(g) = self.construct.take()
        {
            let end = pointer.map(|p| self.to_world(rect, p));
            match (g, end) {
                (Gesture::Span(a), Some(b)) => {
                    let b = [b[0].round(), b[1].round()];
                    let (w, h) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
                    if w >= 10.0 && h >= 10.0 {
                        let (x0, y0) = (a[0].min(b[0]), a[1].min(b[1]));
                        let outline = if app.tool == Tool::Rect {
                            vec![
                                OutlinePoint::corner(x0, y0),
                                OutlinePoint::corner(x0 + w, y0),
                                OutlinePoint::corner(x0 + w, y0 + h),
                                OutlinePoint::corner(x0, y0 + h),
                            ]
                        } else {
                            let (rx, ry) = if shift {
                                let r = w.max(h) / 2.0;
                                (r, r)
                            } else {
                                (w / 2.0, h / 2.0)
                            };
                            ellipse_outline([x0 + w / 2.0, y0 + h / 2.0], rx, ry)
                        };
                        add_drawn_piece(app, outline);
                    }
                }
                (Gesture::Bend { .. }, _) => app.history.end_gesture(),
                (
                    Gesture::Dart {
                        id,
                        edge,
                        fraction,
                        start,
                    },
                    Some(e),
                ) => {
                    let depth = len2(sub(e, start)).round();
                    self.place_dart(app, project, &id, edge, fraction, depth);
                }
                (Gesture::Measure(a), Some(_)) => {
                    let b = pointer
                        .map(|p| self.snap(rect, project, offsets, p))
                        .unwrap_or(a);
                    self.measure = Some((a, b));
                    let d = sub(b, a);
                    app.status = format!(
                        "Abstand {} (waagerecht {}, senkrecht {})",
                        fmt_len(len2(d)),
                        fmt_len(d[0].abs()),
                        fmt_len(d[1].abs())
                    );
                }
                _ => {}
            }
        }
        if resp.clicked()
            && let Some(p) = pointer
        {
            match app.tool {
                Tool::Dart => {
                    if let Some((id, edge, fraction)) = self.pick_edge(rect, project, offsets, p) {
                        let depth = self.depth();
                        self.place_dart(app, project, &id, edge, fraction, depth);
                    }
                }
                Tool::Measure => {
                    if let Some((id, edge, _)) = self.pick_edge(rect, project, offsets, p)
                        && let Some(pc) = project.piece(&id)
                    {
                        let len = edge_table_default(&pc.outline, edge).length;
                        app.status = format!("{} Kante {edge}: {}", pc.name, fmt_len(len));
                    }
                }
                _ => {}
            }
        }
        if resp.double_clicked()
            && app.tool == Tool::Curve
            && let Some(p) = pointer
            && let Some((id, edge, _)) = self.pick_edge(rect, project, offsets, p)
            && let Some(pc) = project.piece(&id)
        {
            let n = pc.outline.len();
            let (a, b) = (&pc.outline[edge], &pc.outline[(edge + 1) % n]);
            let flat = |k: PointKind| (k == PointKind::Smooth).then_some([0.0, 0.0]);
            app.run(Command::SetHandles {
                id: id.clone(),
                index: edge,
                handle_in: a.handle_in,
                handle_out: flat(a.kind),
            });
            app.run(Command::SetHandles {
                id: id.clone(),
                index: (edge + 1) % n,
                handle_in: flat(b.kind),
                handle_out: b.handle_out,
            });
            app.status = "Kante ist wieder gerade".into();
        }
    }

    pub fn width(&self) -> f64 {
        if self.dart_width > 0.0 {
            self.dart_width
        } else {
            25.0
        }
    }

    pub fn depth(&self) -> f64 {
        if self.dart_depth > 0.0 {
            self.dart_depth
        } else {
            100.0
        }
    }

    fn place_dart(
        &mut self,
        app: &mut GarmentApp,
        project: &Project,
        id: &str,
        edge: usize,
        fraction: f64,
        depth: f64,
    ) {
        if depth < 10.0 {
            app.status = "Zur Spitze ziehen (mindestens 1 cm)".into();
            return;
        }
        let width = self.width();
        if app.run(Command::AddDart {
            id: id.to_string(),
            edge,
            fraction,
            width,
            depth,
            seam_id: project.fresh_id("abnaeher"),
        }) {
            self.dart_depth = depth;
            app.selected_piece = Some(id.to_string());
            app.selected_point = None;
            self.selected_edge = None;
            app.status = format!(
                "Abnäher {} breit, {} lang; die Schenkel sind vernäht",
                fmt_len(width),
                fmt_len(depth)
            );
        }
    }

    /// Rastet auf Konturpunkte und Kanten ein (Weltkoordinaten).
    fn snap(&self, rect: Rect, project: &Project, offsets: &[P2], pos: Pos2) -> P2 {
        if let Some((id, index)) = self.pick_point(rect, project, offsets, pos, None)
            && let Some((idx, off)) = piece_frame(project, offsets, &id)
        {
            return add(project.pieces[idx].outline[index].pos(), off);
        }
        if let Some((id, edge, f)) = self.pick_edge(rect, project, offsets, pos)
            && let Some((idx, off)) = piece_frame(project, offsets, &id)
        {
            let t = edge_table_default(&project.pieces[idx].outline, edge);
            return add(point_at_fraction(&t, f), off);
        }
        self.to_world(rect, pos)
    }

    /// Schnittkante mit Nahtzugabe (dünne Linie außen).
    pub(super) fn draw_allowance(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        pc: &Piece,
        off: P2,
        color: [u8; 4],
    ) {
        if (0..pc.outline.len()).all(|e| pc.allowance(e) <= 0.0) {
            return;
        }
        let cut = allowance_outline(&pc.outline, pc.seam_allowance);
        if cut.len() < 3 {
            return;
        }
        let pts: Vec<Pos2> = cut
            .iter()
            .map(|p| self.to_screen(rect, add(*p, off)))
            .collect();
        painter.add(Shape::closed_line(
            pts,
            Stroke::new(1.0, with_alpha(color, 255).gamma_multiply(0.45)),
        ));
    }

    /// Fadenlauf, gewählte Kante, Maße, Griffe und die Vorschau der Werkzeuge.
    pub(super) fn draw_construction(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        app: &GarmentApp,
        project: &Project,
        offsets: &[P2],
        hover: Option<Pos2>,
    ) {
        let accent = Color32::from_rgb(255, 120, 0);
        let ink = Color32::from_gray(70);
        // Fadenlauf aller Teile
        for (pc, off) in project.pieces.iter().zip(offsets) {
            let selected = app.selected_piece.as_deref() == Some(pc.id.as_str());
            let (c, d) = grain_arrow(pc);
            let a = self.to_screen(rect, add(sub(c, d), *off));
            let b = self.to_screen(rect, add(add(c, d), *off));
            let col = if selected {
                Color32::from_gray(40)
            } else {
                Color32::from_gray(140)
            };
            painter.line_segment([a, b], Stroke::new(1.2, col));
            let dir = (b - a).normalized();
            let nrm = Vec2::new(-dir.y, dir.x);
            for (tip, s) in [(b, 1.0), (a, -1.0)] {
                painter.add(Shape::convex_polygon(
                    vec![
                        tip,
                        tip - dir * 9.0 * s + nrm * 4.0,
                        tip - dir * 9.0 * s - nrm * 4.0,
                    ],
                    col,
                    Stroke::NONE,
                ));
            }
            if selected {
                painter.circle(a, 5.0, Color32::WHITE, Stroke::new(1.5, accent));
            }
        }
        let Some((idx, off)) = app
            .selected_piece
            .as_ref()
            .and_then(|id| piece_frame(project, offsets, id))
        else {
            self.draw_gesture(painter, rect, app, project, offsets, hover);
            return;
        };
        let pc = &project.pieces[idx];
        let n = pc.outline.len();
        // Kantenlängen am gewählten Teil
        let poly = outline_polygon(&pc.outline, 16);
        let b = bounds(&poly);
        let center = [(b.min_x + b.max_x) / 2.0, (b.min_y + b.max_y) / 2.0];
        let mut placed: Vec<Pos2> = Vec::new();
        for e in 0..n {
            let t = edge_table_default(&pc.outline, e);
            let m = point_at_fraction(&t, 0.5);
            let out = sub(m, center);
            let l = len2(out).max(1e-6);
            let at = self.to_screen(rect, add(m, off))
                + Vec2::new(out[0] as f32, -out[1] as f32) / l as f32 * 14.0;
            let sel = self.selected_edge == Some(e);
            // dicht nebeneinander liegende Maße (Abnäherschenkel) nur einmal
            if !sel && placed.iter().any(|q| q.distance(at) < 24.0) {
                continue;
            }
            placed.push(at);
            painter.text(
                at,
                Align2::CENTER_CENTER,
                fmt_len(t.length),
                FontId::proportional(if sel { 12.0 } else { 10.0 }),
                if sel { accent } else { ink },
            );
        }
        if let Some(e) = self.selected_edge.filter(|&e| e < n) {
            painter.add(Shape::line(
                self.edge_polyline(rect, pc, off, e, 0.0, 1.0),
                Stroke::new(4.0, accent.gamma_multiply(0.8)),
            ));
        }
        // Griffe des gewählten Punkts
        if app.tool == Tool::Select
            && let Some(i) = app.selected_point.filter(|&i| i < n)
        {
            let p = pc.outline[i].pos();
            let ps = self.to_screen(rect, add(p, off));
            let (hin, hout) = effective_handles(pc, i);
            for h in [hin, hout] {
                if len2(h) > 1e-6 {
                    let hs = self.to_screen(rect, add(add(p, h), off));
                    painter.line_segment([ps, hs], Stroke::new(1.0, accent));
                    painter.circle(hs, 4.0, Color32::WHITE, Stroke::new(1.5, accent));
                }
            }
            painter.text(
                ps + Vec2::new(8.0, 8.0),
                Align2::LEFT_TOP,
                format!("{:.0} / {:.0}", p[0], p[1]),
                FontId::proportional(10.0),
                ink,
            );
        }
        self.draw_gesture(painter, rect, app, project, offsets, hover);
    }

    fn draw_gesture(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        app: &GarmentApp,
        project: &Project,
        offsets: &[P2],
        hover: Option<Pos2>,
    ) {
        let accent = Color32::from_rgb(255, 120, 0);
        let label = |at: Pos2, text: String| {
            let galley = painter.layout_no_wrap(text, FontId::proportional(12.0), Color32::WHITE);
            let r = Rect::from_min_size(at + Vec2::new(10.0, -22.0), galley.size()).expand(3.0);
            painter.rect_filled(r, 3.0, Color32::from_black_alpha(170));
            painter.galley(r.min + Vec2::splat(3.0), galley, Color32::WHITE);
        };
        match (&self.construct, hover) {
            (Some(Gesture::Span(a)), Some(h)) => {
                let b = self.to_world(rect, h);
                let (w, hh) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
                let r = Rect::from_two_pos(self.to_screen(rect, *a), h);
                if app.tool == Tool::Rect {
                    painter.rect_stroke(r, 0.0, Stroke::new(1.5, accent), egui::StrokeKind::Middle);
                } else {
                    let o = ellipse_outline(
                        [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
                        w / 2.0,
                        hh / 2.0,
                    );
                    let pts: Vec<Pos2> = outline_polygon(&o, 16)
                        .into_iter()
                        .map(|p| self.to_screen(rect, p))
                        .collect();
                    painter.add(Shape::closed_line(pts, Stroke::new(1.5, accent)));
                }
                label(h, format!("{} × {}", fmt_len(w), fmt_len(hh)));
            }
            (
                Some(Gesture::Dart {
                    id,
                    edge,
                    fraction,
                    start,
                }),
                Some(h),
            ) => {
                if let Some((idx, off)) = piece_frame(project, offsets, id) {
                    let pc = &project.pieces[idx];
                    let t = edge_table_default(&pc.outline, *edge);
                    let half = self.width() / 2.0 / t.length.max(1.0);
                    let p1 = point_at_fraction(&t, (fraction - half).max(0.0));
                    let p2 = point_at_fraction(&t, (fraction + half).min(1.0));
                    let tip = self.to_world(rect, h);
                    let pts = vec![
                        self.to_screen(rect, add(p1, off)),
                        h,
                        self.to_screen(rect, add(p2, off)),
                    ];
                    painter.add(Shape::line(pts, Stroke::new(1.5, accent)));
                    label(
                        h,
                        format!(
                            "Abnäher {} × {}",
                            fmt_len(self.width()),
                            fmt_len(len2(sub(tip, *start)))
                        ),
                    );
                }
            }
            (Some(Gesture::Measure(a)), Some(h)) => {
                let b = self.snap(rect, project, offsets, h);
                let (sa, sb) = (self.to_screen(rect, *a), self.to_screen(rect, b));
                painter.line_segment([sa, sb], Stroke::new(1.5, accent));
                painter.circle_filled(sa, 3.0, accent);
                painter.circle_filled(sb, 3.0, accent);
                label(sb, fmt_len(len2(sub(b, *a))));
            }
            (None, _) => {
                if let Some((a, b)) = self.measure {
                    let (sa, sb) = (self.to_screen(rect, a), self.to_screen(rect, b));
                    painter.line_segment([sa, sb], Stroke::new(1.5, accent));
                    painter.circle_filled(sa, 3.0, accent);
                    painter.circle_filled(sb, 3.0, accent);
                    label(sb, fmt_len(len2(sub(b, a))));
                }
                // Vorschau: Kante unter dem Zeiger
                if matches!(app.tool, Tool::Curve | Tool::Dart)
                    && let Some(h) = hover
                    && let Some((id, edge, _)) = self.pick_edge(rect, project, offsets, h)
                    && let Some((idx, off)) = piece_frame(project, offsets, &id)
                {
                    let pc = &project.pieces[idx];
                    painter.add(Shape::line(
                        self.edge_polyline(rect, pc, off, edge, 0.0, 1.0),
                        Stroke::new(4.0, accent.gamma_multiply(0.5)),
                    ));
                    let len = edge_table_default(&pc.outline, edge).length;
                    let straight = is_straight(&edge_control_points(&pc.outline, edge));
                    label(
                        h,
                        format!(
                            "{}{}",
                            fmt_len(len),
                            if straight { "" } else { " (gebogen)" }
                        ),
                    );
                }
            }
            _ => {}
        }
    }

    /// Kleine Einstellleiste links oben (Abnäherbreite).
    pub(super) fn tool_options(&mut self, ui: &mut egui::Ui, rect: Rect, app: &GarmentApp) {
        if app.tool == Tool::Distress {
            let mut kind = self.distress_kind;
            egui::Area::new(ui.scope_id().with("werkzeugoptionen"))
                .fixed_pos(rect.min + Vec2::new(8.0, 8.0))
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Distressing:");
                            for k in gs_model::DistressKind::ALL {
                                ui.selectable_value(&mut kind, k, k.label());
                            }
                        });
                    });
                });
            self.distress_kind = kind;
            return;
        }
        if app.tool != Tool::Dart {
            return;
        }
        let mut width = self.width();
        let mut depth = self.depth();
        egui::Area::new(ui.scope_id().with("werkzeugoptionen"))
            .fixed_pos(rect.min + Vec2::new(8.0, 8.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Abnäher: Breite");
                        ui.add(
                            egui::DragValue::new(&mut width)
                                .range(4.0..=150.0)
                                .suffix(" mm"),
                        );
                        ui.label("Länge (Klick)");
                        ui.add(
                            egui::DragValue::new(&mut depth)
                                .range(10.0..=400.0)
                                .suffix(" mm"),
                        );
                    });
                });
            });
        self.dart_width = width;
        self.dart_depth = depth;
    }
}
