//! 3D-Ansicht: zeichnet Avatar und Stoff mit wgpu in eine eigene Textur, die
//! egui als Bild anzeigt. Kamera drehen, verschieben, zoomen; Stoff greifen.

use crate::app::{GarmentApp, Tool};
use egui::{Color32, Rect, Sense};
use glam::Vec3;
use gs_render::{OrbitCamera, Scene, Viewport};
use gs_sim::GpuContext;

struct Grab {
    index: usize,
    /// Punkt und Normale der Ebene, auf der der Punkt gezogen wird
    plane_point: Vec3,
    plane_normal: Vec3,
}

pub struct View3d {
    camera: OrbitCamera,
    viewport: Option<Viewport>,
    texture: Option<egui::TextureId>,
    grab: Option<Grab>,
    /// Easy-Design: gezogenes Motiv und Abstand seiner Mitte zum Zeiger (mm)
    print_drag: Option<(String, [f64; 2])>,
    /// Linie in 3D: gesetzte Punkte (Teil, Punkt im Teil in mm, Lage im Raum)
    styleline: Vec<(String, [f64; 2], Vec3)>,
}

impl View3d {
    pub fn new(_ctx: &GpuContext, _rs: &egui_wgpu::RenderState) -> Self {
        Self::placeholder()
    }

    /// Leere Ansicht ohne GPU-Mittel (Platzhalter während `show`).
    pub fn placeholder() -> Self {
        Self {
            camera: OrbitCamera::default(),
            viewport: None,
            texture: None,
            grab: None,
            print_drag: None,
            styleline: Vec::new(),
        }
    }

    /// Aktuelle Kamera (für Bildausgaben).
    pub fn camera(&self) -> OrbitCamera {
        self.camera
    }

    pub fn reset_camera(&mut self) {
        self.camera = OrbitCamera::default();
    }

    fn ensure_viewport(&mut self, rs: &egui_wgpu::RenderState, size: [u32; 2]) {
        if self.viewport.as_ref().is_some_and(|v| v.size == size) {
            return;
        }
        let vp = Viewport::new(&rs.device, size);
        let mut r = rs.renderer.write();
        match self.texture {
            Some(id) => r.update_egui_texture_from_wgpu_texture(
                &rs.device,
                &vp.color_view,
                wgpu::FilterMode::Linear,
                id,
            ),
            None => {
                self.texture = Some(r.register_native_texture(
                    &rs.device,
                    &vp.color_view,
                    wgpu::FilterMode::Linear,
                ))
            }
        }
        self.viewport = Some(vp);
    }

    fn ray(&self, rect: Rect, p: egui::Pos2) -> (Vec3, Vec3) {
        let u = (p.x - rect.left()) / rect.width();
        let v = (p.y - rect.top()) / rect.height();
        self.camera.ray(rect.width() / rect.height().max(1.0), u, v)
    }

    /// Nächster Stoffpunkt unter dem Zeiger: (Index, Lage).
    fn pick_vertex(&self, rect: Rect, p: egui::Pos2, pos: &[[f32; 4]]) -> Option<(usize, Vec3)> {
        let (o, d) = self.ray(rect, p);
        let mut best: Option<(f32, usize, Vec3)> = None;
        for (i, q) in pos.iter().enumerate() {
            let x = Vec3::new(q[0], q[1], q[2]);
            let t = (x - o).dot(d);
            if t <= 0.0 {
                continue;
            }
            let off = (o + d * t - x).length();
            // Fangradius wächst mit der Entfernung; nahe Punkte bevorzugt
            if off < 0.012 * t.max(0.5)
                && best.as_ref().is_none_or(|b| {
                    t < b.0 - 0.02 || (t < b.0 + 0.02 && off < (o + d * b.0 - b.2).length())
                })
            {
                best = Some((t, i, x));
            }
        }
        best.map(|(_, i, x)| (i, x))
    }

    /// Pin am angeklickten Stoffpunkt anlegen (an seiner aktuellen Lage) oder entfernen.
    fn toggle_pin(&mut self, rect: Rect, p: egui::Pos2, app: &mut GarmentApp) {
        let Some(sim) = app.sim.as_mut() else { return };
        let pos = sim.positions();
        let Some((v, x)) = self.pick_vertex(rect, p, &pos) else {
            return;
        };
        let project = app.history.present().clone();
        // Netz und Pins der Simulation sind in der eingestellten Größe
        let sized = sim.built_from.clone();
        let mesh = &sim.prep.mesh;
        let existing = sized
            .pins
            .iter()
            .find(|pin| mesh.nearest_vertex(&pin.piece_id, pin.at) == Some(v as u32))
            .map(|pin| pin.id.clone());
        let piece = &project.pieces[mesh.piece_of[v] as usize];
        // zurück in die Grundgröße (die Verschiebung ist dort fast dieselbe)
        let mut at = mesh.rest2d[v];
        if let Some(g) = &project.grading {
            let d = gs_model::grading::displacement_at(piece, at, g.step(g.active));
            at = [at[0] - d[0], at[1] - d[1]];
        }
        let pin = gs_model::Pin {
            id: project.fresh_id("pin"),
            piece_id: piece.id.clone(),
            at,
            target: [x.x as f64, x.y as f64, x.z as f64],
        };
        match existing {
            Some(id) => {
                if app.run(gs_model::Command::RemovePin(id)) {
                    app.status = "Pin entfernt".into();
                }
            }
            None => {
                let name = piece.name.clone();
                if app.run(gs_model::Command::AddPin(pin)) {
                    app.status = format!("Pin auf {name} gesetzt");
                }
            }
        }
    }

    fn styleline_click(&mut self, rect: Rect, p: egui::Pos2, app: &mut GarmentApp) {
        let Some((piece_id, at)) = self.pick_piece(rect, p, app) else {
            app.status = "Auf den Stoff klicken".into();
            return;
        };
        let (o, d) = self.ray(rect, p);
        let world = app
            .sim
            .as_mut()
            .and_then(|sim| self.pick_vertex(rect, p, &sim.positions()))
            .map_or(o + d, |(_, x)| x);
        if let Some((first, last, _)) = self.styleline.last() {
            if first != &piece_id {
                app.status = "Die Linie muss auf einem Teil bleiben.".into();
                return;
            }
            // zweiter Klick eines Doppelklicks
            if (last[0] - at[0]).hypot(last[1] - at[1]) < 3.0 {
                return;
            }
        }
        self.styleline.push((piece_id, at, world));
        app.status = format!(
            "{} Punkte. Doppelklick oder Eingabe legt die Linie in den Schnitt.",
            self.styleline.len()
        );
    }

    /// Legt die gezeichneten Punkte als Innenlinie in den Schnitt (Grundgröße).
    fn finish_styleline(&mut self, app: &mut GarmentApp) {
        let pts = std::mem::take(&mut self.styleline);
        if pts.len() < 2 {
            return;
        }
        let project = app.history.present().clone();
        let piece_id = pts[0].0.clone();
        let Some(pc) = project.piece(&piece_id) else {
            return;
        };
        // Die Simulation zeigt die gewählte Größe; auf die Grundgröße zurückrechnen
        let step = project
            .grading
            .as_ref()
            .map_or(0.0, |g| g.step(g.active) - g.step(g.base));
        let points: Vec<[f64; 2]> = pts
            .iter()
            .map(|(_, at, _)| {
                let d = gs_model::grading::displacement_at(pc, *at, step);
                [at[0] - d[0], at[1] - d[1]]
            })
            .collect();
        let id = project.fresh_id("linie");
        if app.run(gs_model::Command::AddInternalLine {
            piece_id,
            line: gs_model::InternalLine {
                id,
                points,
                fold_angle: 180.0,
            },
        }) {
            app.status = "Linie als Innenlinie in den Schnitt übernommen.".into();
        }
    }

    /// Treffer auf dem Stoff unter dem Zeiger: Teilkennung und Punkt im Teil (mm).
    fn pick_piece(
        &self,
        rect: Rect,
        p: egui::Pos2,
        app: &mut GarmentApp,
    ) -> Option<(String, [f64; 2])> {
        let sim = app.sim.as_mut()?;
        let pos = sim.positions();
        let (o, d) = self.ray(rect, p);
        let (piece, at) = crate::design_panel::pick_surface(o, d, &pos, &sim.prep.mesh)?;
        Some((sim.built_from.pieces.get(piece)?.id.clone(), at))
    }

    /// Easy-Design: Klick wählt das Motiv unter dem Zeiger, Ziehen verschiebt es auf dem
    /// Stoff (auch auf ein anderes Teil), Umschalt- oder Strg+Rad ändert Größe bzw. Drehung.
    fn drag_prints(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        rect: Rect,
        app: &mut GarmentApp,
    ) {
        let primary = egui::PointerButton::Primary;
        if resp.clicked_by(primary) || resp.drag_started_by(primary) {
            let press = ui
                .input(|i| i.pointer.press_origin())
                .or(resp.interact_pointer_pos());
            let hit = press.and_then(|p| self.pick_piece(rect, p, app));
            let design = app.history.present().design.clone();
            let found = hit.and_then(|(piece, at)| app.easy.print_at(&design, &piece, at));
            if resp.clicked_by(primary) {
                app.easy.select(found.as_ref().map(|f| f.0.clone()));
            } else if let Some((id, offset)) = found {
                app.easy.select(Some(id.clone()));
                app.history.begin_gesture();
                self.print_drag = Some((id, offset));
            }
        }
        if let Some((id, offset)) = self.print_drag.clone() {
            if resp.dragged_by(primary)
                && let Some(p) = resp.interact_pointer_pos()
                && let Some((piece, at)) = self.pick_piece(rect, p, app)
            {
                let mut design = app.history.present().design.clone();
                if let Some(pr) = design.prints.iter_mut().find(|x| x.id == id) {
                    if pr.piece_id == piece {
                        pr.center = [at[0] + offset[0], at[1] + offset[1]];
                    } else {
                        // auf ein anderes Teil gewechselt: Mitte unter den Zeiger
                        pr.piece_id = piece;
                        pr.center = at;
                        self.print_drag = Some((id.clone(), [0.0, 0.0]));
                    }
                    app.run(gs_model::Command::SetDesign(design));
                }
            }
            if resp.drag_stopped() {
                app.history.end_gesture();
                self.print_drag = None;
            }
        }
        // Größe (Umschalt+Rad) und Drehung (Strg+Rad) des gewählten Motivs
        if resp.hovered()
            && let Some(id) = app.easy.selected().map(str::to_owned)
        {
            let (scroll, shift, ctrl) = ui.input(|i| {
                let d = i.smooth_scroll_delta;
                (d.x + d.y, i.modifiers.shift, i.modifiers.command)
            });
            if scroll != 0.0 && (shift || ctrl) {
                let mut design = app.history.present().design.clone();
                if let Some(pr) = design.prints.iter_mut().find(|x| x.id == id) {
                    if shift {
                        pr.width = (pr.width * (scroll as f64 * 0.0006).exp()).clamp(20.0, 2000.0);
                    } else {
                        pr.rotation =
                            (pr.rotation + scroll as f64 * 0.05 + 180.0).rem_euclid(360.0) - 180.0;
                    }
                    app.run(gs_model::Command::SetDesign(design));
                }
            }
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        app: &mut GarmentApp,
        rs: &egui_wgpu::RenderState,
    ) {
        let resp = ui.interact(
            rect,
            ui.scope_id().with("3d-ansicht"),
            Sense::click_and_drag(),
        );

        // Easy-Design: Motive anklicken und auf dem Stoff ziehen
        if app.easy.on {
            self.drag_prints(ui, &resp, rect, app);
        }

        // Kamera
        let grabbing = app.tool == Tool::Grab && !app.easy.on;
        if resp.dragged_by(egui::PointerButton::Secondary)
            || (resp.dragged_by(egui::PointerButton::Primary)
                && !grabbing
                && self.print_drag.is_none())
        {
            let d = resp.drag_delta();
            self.camera.orbit(d.x, d.y);
        }
        if resp.dragged_by(egui::PointerButton::Middle) {
            let d = resp.drag_delta();
            self.camera.pan(d.x, d.y);
        }
        let resize = app.easy.on
            && app.easy.selected().is_some()
            && ui.input(|i| i.modifiers.shift || i.modifiers.command);
        if resp.hovered() && !resize {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.camera.zoom((-scroll * 0.002).exp());
            }
        }

        // Stoff greifen
        if grabbing && resp.drag_started_by(egui::PointerButton::Primary) {
            let press = ui
                .input(|i| i.pointer.press_origin())
                .or(resp.interact_pointer_pos());
            if let (Some(p), Some(sim)) = (press, app.sim.as_mut())
                && let Some((index, x)) = self.pick_vertex(rect, p, &sim.positions())
            {
                self.grab = Some(Grab {
                    index,
                    plane_point: x,
                    plane_normal: (self.camera.target - self.camera.eye()).normalize(),
                });
                sim.running = true;
                app.status = "Stoff gegriffen".into();
            }
        }
        // Strg+Klick (mit dem Auswahlwerkzeug auch ein einfacher Klick): Wert der
        // Auswertungskarte an der Stelle
        let ctrl = ui.input(|i| i.modifiers.command);
        if (ctrl || app.tool == Tool::Select)
            && app.maps.active()
            && resp.clicked()
            && let Some(p) = resp.interact_pointer_pos()
            && let Some(sim) = app.sim.as_mut()
        {
            let pos = sim.positions();
            let text = self
                .pick_vertex(rect, p, &pos)
                .and_then(|(v, _)| app.maps.probe_text(&sim.prep.setup, v))
                .unwrap_or_else(|| "kein Stoff unter dem Zeiger".into());
            app.status = text.clone();
            app.maps.probe = Some(text);
        }
        // Linie in 3D zeichnen: Punkte auf dem Stoff, Doppelklick/Eingabe beendet
        if app.tool == Tool::Styleline {
            if !ctrl
                && resp.clicked()
                && let Some(p) = resp.interact_pointer_pos()
            {
                self.styleline_click(rect, p, app);
            }
            if resp.double_clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.finish_styleline(app);
            }
        } else {
            self.styleline.clear();
        }
        // Pin setzen oder lösen
        if app.tool == Tool::Pin
            && !ctrl
            && resp.clicked()
            && let Some(p) = resp.interact_pointer_pos()
        {
            self.toggle_pin(rect, p, app);
        }
        if let Some(g) = &self.grab {
            if resp.dragged_by(egui::PointerButton::Primary)
                && let Some(p) = resp.interact_pointer_pos()
            {
                let (o, d) = self.ray(rect, p);
                let denom = d.dot(g.plane_normal);
                if denom.abs() > 1e-4 {
                    let t = (g.plane_point - o).dot(g.plane_normal) / denom;
                    let target = o + d * t;
                    if let Some(sim) = app.sim.as_mut() {
                        sim.grab(&app.ctx, g.index, Some(target));
                    }
                }
            }
            if resp.drag_stopped() || !grabbing {
                if let Some(sim) = app.sim.as_mut() {
                    sim.grab(&app.ctx, g.index, None);
                }
                self.grab = None;
            }
        }

        // Zeichnen
        let ppp = ui.ctx().pixels_per_point();
        let size = [
            (rect.width() * ppp).round().max(1.0) as u32,
            (rect.height() * ppp).round().max(1.0) as u32,
        ];
        self.ensure_viewport(rs, size);
        let vp = self.viewport.as_ref().unwrap();
        let scene = Scene {
            avatar: Some(&app.avatar_gpu),
            prop: app.prop_gpu.as_ref(),
            cloth: app.sim.as_ref().map(|s| &s.cloth),
            trims: app
                .sim
                .as_ref()
                .filter(|_| !app.maps.hide_cloth())
                .map(|s| &s.trims),
            show_avatar: app.show_avatar,
        };
        let mut enc = rs
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("3D-Ansicht"),
            });
        app.renderer
            .render(&rs.queue, &mut enc, vp, &self.camera, &scene);
        rs.queue.submit([enc.finish()]);
        if let Some(id) = self.texture {
            ui.painter_at(rect).image(
                id,
                rect,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        app.maps.legend(&ui.painter_at(rect), rect);
        // Pins als Marker über dem Bild
        let vp = self.camera.view_proj(rect.width() / rect.height().max(1.0));
        let painter = ui.painter_at(rect);
        let screen = |w: Vec3| {
            let p = vp * glam::Vec4::new(w.x, w.y, w.z, 1.0);
            (p.w > 0.0).then(|| {
                egui::pos2(
                    rect.left() + (p.x / p.w + 1.0) / 2.0 * rect.width(),
                    rect.top() + (1.0 - p.y / p.w) / 2.0 * rect.height(),
                )
            })
        };
        let line: Vec<egui::Pos2> = self.styleline.iter().filter_map(|s| screen(s.2)).collect();
        if line.len() >= 2 {
            painter.add(egui::Shape::line(
                line.clone(),
                egui::Stroke::new(2.0, Color32::from_rgb(40, 200, 210)),
            ));
        }
        for s in &line {
            painter.circle_filled(*s, 3.5, Color32::from_rgb(40, 200, 210));
        }
        for pin in &app.history.present().pins {
            let p = vp
                * glam::Vec4::new(
                    pin.target[0] as f32,
                    pin.target[1] as f32,
                    pin.target[2] as f32,
                    1.0,
                );
            if p.w <= 0.0 {
                continue;
            }
            let (x, y) = (p.x / p.w, p.y / p.w);
            let s = egui::pos2(
                rect.left() + (x + 1.0) / 2.0 * rect.width(),
                rect.top() + (1.0 - y) / 2.0 * rect.height(),
            );
            painter.circle(
                s,
                4.5,
                Color32::from_rgb(220, 40, 60),
                egui::Stroke::new(1.5, Color32::WHITE),
            );
        }
        let hint = if grabbing {
            "Linke Taste: Stoff ziehen · Rechte Taste: drehen · Mitte: verschieben · Rad: zoomen"
        } else if app.tool == Tool::Pin {
            "Klick: Pin setzen oder lösen · Ziehen: drehen · Mitte: verschieben · Rad: zoomen"
        } else {
            "Linke Taste: drehen · Mitte: verschieben · Rad: zoomen"
        };
        let painter = ui.painter_at(rect);
        let galley = painter.layout_no_wrap(
            hint.to_string(),
            egui::FontId::proportional(11.0),
            Color32::from_gray(40),
        );
        let pos = rect.left_bottom() + egui::vec2(8.0, -8.0 - galley.size().y);
        painter.rect_filled(
            Rect::from_min_size(pos, galley.size()).expand(4.0),
            4.0,
            Color32::from_white_alpha(200),
        );
        painter.galley(pos, galley, Color32::from_gray(40));
        if self.grab.is_some() || app.sim.as_ref().is_some_and(|s| s.running) {
            ui.ctx().request_repaint();
        }
    }
}
