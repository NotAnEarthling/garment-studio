//! Zubehör in der Schnittansicht: Steppnähte an Kanten, Knöpfe und Knopflöcher im
//! Teil, Reißverschlüsse zwischen zwei Kanten. Zeichnen, Setzen, Auswählen, Ziehen.

use super::{PICK_PX, PatternView, add, snap_fraction, sub};
use crate::app::{GarmentApp, Tool};
use egui::{Color32, Pos2, Rect, Shape, Stroke, Vec2};
use gs_model::geometry::{P2, edge_table_default, outline_polygon, point_in_polygon};
use gs_model::trims::{Rgb, side_polyline, stitches, topstitch_rows};
use gs_model::{
    Button, Buttonhole, Command, Eyelet, HookLoop, Lacing, Piping, Project, SeamDirection,
    SeamSide, Steam, Tack, Topstitch, Trim, Zipper,
};

const SELECT: Color32 = Color32::from_rgb(255, 120, 0);

/// Farbe für die Zeichnung: sehr helle Garne würden auf dem Blatt verschwinden.
fn ink(c: Rgb) -> Color32 {
    let lum = 0.3 * c[0] as f32 + 0.59 * c[1] as f32 + 0.11 * c[2] as f32;
    if lum > 200.0 {
        Color32::from_gray(110)
    } else {
        Color32::from_rgb(c[0], c[1], c[2])
    }
}

/// Bezeichnung eines Zubehörteils für Liste und Statuszeile.
pub fn trim_label(project: &Project, id: &str) -> String {
    let t = &project.trims;
    let piece = |pid: &str| {
        project
            .piece(pid)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| pid.to_string())
    };
    if let Some(x) = t.topstitches.iter().find(|x| x.id == id) {
        return format!(
            "Steppnaht {} Kante {}",
            piece(&x.side.piece_id),
            x.side.edge
        );
    }
    if let Some(x) = t.buttons.iter().find(|x| x.id == id) {
        return format!("Knopf auf {}", piece(&x.piece_id));
    }
    if let Some(x) = t.tacks.iter().find(|x| x.id == id) {
        return if x.a_piece == x.b_piece {
            format!("Heftstich auf {}", piece(&x.a_piece))
        } else {
            format!("Heftstich {} – {}", piece(&x.a_piece), piece(&x.b_piece))
        };
    }
    if let Some(x) = t.lacings.iter().find(|x| x.id == id) {
        return format!("Schnürung mit {} Ösen", x.eyelets.len());
    }
    if let Some(x) = t.pipings.iter().find(|x| x.id == id) {
        return format!("Paspel {} Kante {}", piece(&x.side.piece_id), x.side.edge);
    }
    if let Some(x) = t.hook_loops.iter().find(|x| x.id == id) {
        return if x.hook_piece == x.loop_piece {
            format!("Klett auf {}", piece(&x.hook_piece))
        } else {
            format!("Klett {} – {}", piece(&x.hook_piece), piece(&x.loop_piece))
        };
    }
    if let Some(x) = t.buttonholes.iter().find(|x| x.id == id) {
        return format!("Knopfloch auf {}", piece(&x.piece_id));
    }
    if let Some(x) = t.zippers.iter().find(|x| x.id == id) {
        return format!(
            "Reißverschluss {} – {}",
            piece(&x.a.piece_id),
            piece(&x.b.piece_id)
        );
    }
    id.to_string()
}

/// Teil des Zubehörs, an dem es hängt (für die Auswahl).
pub fn trim_piece(project: &Project, id: &str) -> Option<String> {
    let t = &project.trims;
    t.topstitches
        .iter()
        .find(|x| x.id == id)
        .map(|x| x.side.piece_id.clone())
        .or_else(|| {
            t.buttons
                .iter()
                .find(|x| x.id == id)
                .map(|x| x.piece_id.clone())
        })
        .or_else(|| {
            t.buttonholes
                .iter()
                .find(|x| x.id == id)
                .map(|x| x.piece_id.clone())
        })
        .or_else(|| {
            t.zippers
                .iter()
                .find(|x| x.id == id)
                .map(|x| x.a.piece_id.clone())
        })
        .or_else(|| {
            t.tacks
                .iter()
                .find(|x| x.id == id)
                .map(|x| x.a_piece.clone())
        })
        .or_else(|| {
            t.lacings
                .iter()
                .find(|x| x.id == id)
                .and_then(|x| x.eyelets.first())
                .map(|e| e.piece_id.clone())
        })
        .or_else(|| {
            t.pipings
                .iter()
                .find(|x| x.id == id)
                .map(|x| x.side.piece_id.clone())
        })
        .or_else(|| {
            t.hook_loops
                .iter()
                .find(|x| x.id == id)
                .map(|x| x.hook_piece.clone())
        })
}

impl PatternView {
    fn local_in_piece(
        &self,
        rect: Rect,
        project: &Project,
        offsets: &[P2],
        pos: Pos2,
    ) -> Option<(String, P2)> {
        let id = self.pick_piece(rect, project, offsets, pos)?;
        let idx = project.piece_index(&id)?;
        let w = self.to_world(rect, pos);
        let local = sub(w, offsets[idx]);
        Some((id, [local[0].round(), local[1].round()]))
    }

    /// Knopf oder Knopfloch unter dem Zeiger, sonst Steppnaht oder Reißverschluss nahe dem Zeiger.
    pub(super) fn pick_trim(
        &self,
        rect: Rect,
        project: &Project,
        offsets: &[P2],
        pos: Pos2,
        lines: bool,
    ) -> Option<String> {
        let t = &project.trims;
        let screen = |pid: &str, at: P2| {
            project
                .piece_index(pid)
                .map(|i| self.to_screen(rect, add(at, offsets[i])))
        };
        let px = |mm: f64| (mm as f32 * self.scale).max(PICK_PX);
        for b in &t.buttons {
            if screen(&b.piece_id, b.at).is_some_and(|s| s.distance(pos) <= px(b.diameter / 2.0)) {
                return Some(b.id.clone());
            }
        }
        for h in &t.buttonholes {
            if screen(&h.piece_id, h.at).is_some_and(|s| s.distance(pos) <= px(h.length / 2.0)) {
                return Some(h.id.clone());
            }
        }
        if !lines {
            return None;
        }
        let near_line = |pid: &str, pts: &[P2]| {
            pts.windows(2).any(|w| {
                let (Some(a), Some(b)) = (screen(pid, w[0]), screen(pid, w[1])) else {
                    return false;
                };
                let ab = b - a;
                let t = ((pos - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
                (a + ab * t).distance(pos) <= 5.0
            })
        };
        for s in &t.topstitches {
            if let Some(pc) = project.piece(&s.side.piece_id)
                && topstitch_rows(pc, s)
                    .iter()
                    .any(|r| near_line(&s.side.piece_id, r))
            {
                return Some(s.id.clone());
            }
        }
        None
    }

    /// Eingaben der Zubehör-Werkzeuge.
    /// Werkzeug Distressing: neue Abnutzungsstelle an der Klickstelle. Größe und Stärke
    /// kommen von der letzten Stelle derselben Art.
    fn add_distress(&mut self, app: &mut GarmentApp, project: &Project, piece_id: String, at: P2) {
        let Some(pc) = project.piece(&piece_id) else {
            return;
        };
        let kind = self.distress_kind;
        let prefix = match kind {
            gs_model::DistressKind::Hole => "loch",
            gs_model::DistressKind::Destroyed => "destroyed",
            gs_model::DistressKind::Abrasion => "abrieb",
            gs_model::DistressKind::Ladder => "laufmasche",
            gs_model::DistressKind::Fray => "fransen",
        };
        let id = (1..)
            .map(|i| format!("{prefix}{i}"))
            .find(|id| !pc.distresses.iter().any(|s| &s.id == id))
            .unwrap();
        let count: usize = project.pieces.iter().map(|p| p.distresses.len()).sum();
        let seed = (count as u32 + 1).wrapping_mul(2_654_435_761) >> 8;
        let mut d = gs_model::Distress::new(&id, kind, at, seed);
        if let Some(last) = project
            .pieces
            .iter()
            .flat_map(|p| p.distresses.iter())
            .filter(|x| x.kind == kind)
            .last()
        {
            d.size = last.size;
            d.rotation = last.rotation;
            d.amount = last.amount;
            d.runs = last.runs;
        }
        // Kante: auf den nächsten Randpunkt setzen, damit die Fransen am Saum liegen
        if kind == gs_model::DistressKind::Fray {
            let poly = gs_model::geometry::outline_polygon(&pc.outline, 16);
            let (dist, _) = gs_model::distress::nearest_edge_dir(&poly, at);
            if dist > d.size[0] / 2.0 {
                app.status = "Für ausgefranste Kanten nahe an die Schnittkante klicken.".into();
                return;
            }
        }
        let label = kind.label();
        if app.run(Command::SetDistress {
            piece_id,
            distress: d.clone(),
        }) {
            app.status = format!(
                "{label}: {:.0} × {:.0} mm gesetzt. Größe, Drehung und Stärke unter Verarbeitung.",
                d.size[0], d.size[1]
            );
        }
    }

    pub(super) fn trims_input(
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
        if app.tool == Tool::Pom {
            if resp.dragged_by(egui::PointerButton::Primary) {
                self.pan += resp.drag_delta();
            }
            if resp.clicked()
                && let Some(p) = pointer
            {
                match self.pick_edge(rect, project, offsets, p) {
                    Some((piece_id, edge, t)) => {
                        self.pom_click(app, project, piece_id, edge, t, shift)
                    }
                    None => app.status = "Auf eine Kante klicken".into(),
                }
            }
            return;
        }
        // Abschnitt entlang einer Kante ziehen (Steppnaht, Reißverschluss)
        if matches!(app.tool, Tool::Topstitch | Tool::Zipper | Tool::Piping) {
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
            let mut picked: Option<SeamSide> = None;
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
                    picked = Some(SeamSide {
                        piece_id: id,
                        edge,
                        from: f0,
                        to: f1,
                    });
                }
            }
            if resp.clicked()
                && let Some(p) = pointer
                && let Some((id, edge, _)) = self.pick_edge(rect, project, offsets, p)
            {
                picked = Some(SeamSide::whole(&id, edge));
            }
            if let Some(side) = picked {
                if app.tool == Tool::Topstitch {
                    self.add_topstitch(app, project, side, shift);
                } else if app.tool == Tool::Piping {
                    let id = project.fresh_id("paspel");
                    let mut x = Piping::new(&id, side);
                    if let Some(last) = project.trims.pipings.last() {
                        x.diameter = last.diameter;
                        x.color = last.color;
                        x.caps = last.caps;
                    }
                    if app.run(Command::SetTrim(Trim::Piping(x))) {
                        app.selected_trim = Some(id);
                        app.status = "Paspel angelegt; Durchmesser und Farbe rechts.".into();
                    }
                } else {
                    self.zipper_side(app, project, side);
                }
            }
            return;
        }
        if resp.dragged_by(egui::PointerButton::Primary) {
            self.pan += resp.drag_delta();
        }
        if app.tool == Tool::Trace && self.trace_lines_input(ui, rect, resp, app, project, offsets)
        {
            return;
        }
        if app.tool == Tool::Lacing
            && self.lace_pts.len() >= 2
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
        {
            self.finish_lacing(app, project);
            return;
        }
        if !resp.clicked() {
            return;
        }
        let Some(p) = pointer else { return };
        let Some((piece_id, at)) = self.local_in_piece(rect, project, offsets, p) else {
            app.status = "In ein Schnittteil klicken".into();
            return;
        };
        match app.tool {
            Tool::Button => {
                let id = project.fresh_id("knopf");
                let mut b = Button::new(&id, &piece_id, at);
                // Form und Farbe vom letzten Knopf übernehmen
                if let Some(last) = project.trims.buttons.last() {
                    b = Button {
                        id: id.clone(),
                        piece_id: piece_id.clone(),
                        at,
                        ..last.clone()
                    };
                }
                if app.run(Command::SetTrim(Trim::Button(b))) {
                    app.selected_trim = Some(id);
                    app.status =
                        "Knopf gesetzt. Mit dem Werkzeug Knopfloch die Gegenstelle setzen.".into();
                }
            }
            Tool::Buttonhole => {
                let id = project.fresh_id("knopfloch");
                let mut h = Buttonhole::new(&id, &piece_id, at);
                if let Some(last) = project.trims.buttonholes.last() {
                    h.angle = last.angle;
                    h.length = last.length;
                    h.color = last.color;
                }
                // Knopf an derselben Stelle eines anderen Teils mit gleicher Platzierung:
                // gleich zuknöpfen (übereinanderliegende Leisten)
                let slot = project.piece(&piece_id).map(|p| p.placement.slot);
                let taken: Vec<&str> = project
                    .trims
                    .buttonholes
                    .iter()
                    .filter_map(|x| x.button.as_deref())
                    .collect();
                let button = project
                    .trims
                    .buttons
                    .iter()
                    .filter(|b| b.piece_id != piece_id && !taken.contains(&b.id.as_str()))
                    .filter(|b| project.piece(&b.piece_id).map(|p| p.placement.slot) == slot)
                    .map(|b| ((b.at[0] - at[0]).hypot(b.at[1] - at[1]), b))
                    .filter(|(d, _)| *d <= 25.0)
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((_, b)) = button {
                    h.at = b.at;
                    h.length = h.length.max(b.diameter + 2.0);
                    h.button = Some(b.id.clone());
                }
                let linked = h.button.is_some();
                if app.run(Command::SetTrim(Trim::Buttonhole(h))) {
                    app.selected_trim = Some(id);
                    app.status = if linked {
                        "Knopfloch gesetzt und zugeknöpft.".into()
                    } else {
                        "Knopfloch gesetzt. Rechts lässt es sich mit einem Knopf zuknöpfen.".into()
                    };
                }
            }
            Tool::Steam => {
                let Some(pc) = project.piece(&piece_id) else {
                    return;
                };
                let id = (1..)
                    .map(|i| format!("dampf{i}"))
                    .find(|id| !pc.steams.iter().any(|s| &s.id == id))
                    .unwrap();
                // Stärke und Größe vom letzten Dampf übernehmen
                let last = project.pieces.iter().flat_map(|p| p.steams.last()).last();
                let steam = match last {
                    Some(l) => Steam {
                        id: id.clone(),
                        at,
                        ..l.clone()
                    },
                    None => Steam::new(&id, at),
                };
                if app.run(Command::SetSteam {
                    piece_id,
                    steam: steam.clone(),
                }) {
                    app.status = format!(
                        "Dampf: {:+.0} % in {:.0} mm Durchmesser. Werte unter Verarbeitung.",
                        steam.amount * 100.0,
                        steam.radius * 2.0
                    );
                }
            }
            Tool::Distress => self.add_distress(app, project, piece_id, at),
            Tool::Tack => match self.tack_a.take() {
                None => {
                    self.tack_a = Some((piece_id, at));
                    app.status = "Erste Heftstelle gesetzt, jetzt die zweite anklicken.".into();
                }
                Some((a_piece, a_at)) => {
                    let id = project.fresh_id("heft");
                    let mut t = Tack::new(&id, &a_piece, a_at, &piece_id, at);
                    if let Some(last) = project.trims.tacks.last() {
                        t.length = last.length;
                        t.strength = last.strength;
                    }
                    if app.run(Command::SetTrim(Trim::Tack(t))) {
                        app.selected_trim = Some(id);
                        app.status =
                            "Heftstich gesetzt; beim Nähen werden die Stellen zusammengezogen."
                                .into();
                    }
                }
            },
            Tool::Lacing => {
                // erneuter Klick auf die letzte Öse schließt ab
                if let Some(last) = self.lace_pts.last()
                    && last.piece_id == piece_id
                    && (last.at[0] - at[0]).hypot(last.at[1] - at[1]) < 6.0
                {
                    self.finish_lacing(app, project);
                    return;
                }
                self.lace_pts.push(Eyelet { piece_id, at });
                app.status = format!(
                    "{} Ösen gesetzt. Weiter klicken; Eingabe schließt ab.",
                    self.lace_pts.len()
                );
            }
            Tool::HookLoop => {
                if let Some((first, _)) = self.hook_loop_pts.last()
                    && self.hook_loop_pts.len() % 2 == 1
                    && first != &piece_id
                {
                    app.status = "Das Bandende muss auf demselben Teil liegen.".into();
                    return;
                }
                self.hook_loop_pts.push((piece_id, at));
                let pts = &self.hook_loop_pts;
                if pts.len() < 4 {
                    app.status = match pts.len() {
                        1 => "Hakenband: jetzt das Ende anklicken.",
                        2 => "Flauschband: Anfang anklicken (gleiche Richtung wie das Hakenband).",
                        _ => "Flauschband: jetzt das Ende anklicken.",
                    }
                    .into();
                    return;
                }
                let pts = std::mem::take(&mut self.hook_loop_pts);
                let id = project.fresh_id("klett");
                let mut h = HookLoop::new(
                    &id,
                    &pts[0].0,
                    [pts[0].1, pts[1].1],
                    &pts[2].0,
                    [pts[2].1, pts[3].1],
                );
                if let Some(last) = project.trims.hook_loops.last() {
                    h.width = last.width;
                    h.color = last.color;
                }
                if app.run(Command::SetTrim(Trim::HookLoop(h))) {
                    app.selected_trim = Some(id);
                    app.status =
                        "Klettverschluss gesetzt; beim Nähen werden die Bänder aufeinandergelegt."
                            .into();
                }
            }
            Tool::Trace => {
                let new_id = project.fresh_id("teil");
                if app.run(Command::TraceArea {
                    id: piece_id,
                    at,
                    new_id: new_id.clone(),
                }) {
                    app.selected_piece = Some(new_id);
                    app.status = "Fläche als neues Teil nachgezeichnet; es liegt eine Lage weiter \
                                  außen."
                        .into();
                }
            }
            _ => {}
        }
    }

    /// Linienmodus des Nachzeichnens: Umschalt+Klick wählt Kanten und Innenlinien eines
    /// Teils (erneut: abwählen), Eingabe zeichnet sie als Teil nach, Alt+Eingabe als
    /// Innenform, Esc verwirft. Liefert true, wenn die Eingabe verbraucht ist.
    fn trace_lines_input(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        resp: &egui::Response,
        app: &mut GarmentApp,
        project: &Project,
        offsets: &[P2],
    ) -> bool {
        let (shift, alt, enter, esc) = ui.input(|i| {
            (
                i.modifiers.shift,
                i.modifiers.alt,
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
            )
        });
        // Auswahl hervorheben
        if let Some((pid, edges, lines)) = &self.trace_sel
            && let Some((k, pc)) = project
                .pieces
                .iter()
                .enumerate()
                .find(|(_, p)| &p.id == pid)
        {
            let off = offsets[k];
            let painter = ui.painter_at(rect);
            let stroke = Stroke::new(3.0, Color32::from_rgb(40, 110, 230));
            for &e in edges {
                if e < pc.outline.len() {
                    let pts = self.edge_polyline(rect, pc, off, e, 0.0, 1.0);
                    painter.add(Shape::line(pts, stroke));
                }
            }
            for l in pc.internal_lines.iter().filter(|l| lines.contains(&l.id)) {
                let pts = l
                    .points
                    .iter()
                    .map(|q| self.to_screen(rect, add(*q, off)))
                    .collect();
                painter.add(Shape::line(pts, stroke));
            }
        }
        if esc {
            self.trace_sel = None;
            return true;
        }
        if enter && let Some((pid, edges, lines)) = self.trace_sel.clone() {
            let new_id = if alt {
                project.fresh_id("form")
            } else {
                project.fresh_id("teil")
            };
            if app.run(Command::TraceLines {
                id: pid,
                edges,
                lines,
                new_id: new_id.clone(),
                as_shape: alt,
            }) {
                self.trace_sel = None;
                if !alt {
                    app.selected_piece = Some(new_id);
                }
                app.status = if alt {
                    "Auswahl als Innenform nachgezeichnet.".into()
                } else {
                    "Auswahl als neues Teil nachgezeichnet; es liegt eine Lage weiter außen.".into()
                };
            }
            return true;
        }
        if !(resp.clicked() && shift) {
            return self.trace_sel.is_some() && resp.clicked();
        }
        let Some(p) = resp.interact_pointer_pos() else {
            return true;
        };
        let w = self.to_world(rect, p);
        // nächste Innenlinie oder Kante innerhalb des Fangradius
        let mut best: Option<(f64, String, Result<usize, String>)> = None;
        for (pc, off) in project.pieces.iter().zip(offsets) {
            let local = sub(w, *off);
            for l in &pc.internal_lines {
                for seg in l.points.windows(2) {
                    let d = seg_dist(local, seg[0], seg[1]);
                    if best.as_ref().is_none_or(|b| d < b.0) {
                        best = Some((d, pc.id.clone(), Err(l.id.clone())));
                    }
                }
            }
        }
        if let Some((id, e, _)) = self.pick_edge(rect, project, offsets, p) {
            // Kante zählt, wenn sie mindestens so nah ist wie die beste Innenlinie
            let pc = project.piece(&id).unwrap();
            let k = project.pieces.iter().position(|x| x.id == id).unwrap();
            let d = gs_model::geometry::nearest_edge(&pc.outline, sub(w, offsets[k])).dist;
            if best.as_ref().is_none_or(|b| d <= b.0) {
                best = Some((d, id, Ok(e)));
            }
        }
        let Some((d, pid, hit)) = best.filter(|b| b.0 * self.scale as f64 <= PICK_PX as f64) else {
            app.status = "Umschalt+Klick auf eine Kante oder Innenlinie".into();
            return true;
        };
        let _ = d;
        let sel = self
            .trace_sel
            .get_or_insert_with(|| (pid.clone(), vec![], vec![]));
        if sel.0 != pid {
            *sel = (pid.clone(), vec![], vec![]);
        }
        match hit {
            Ok(e) => {
                if let Some(i) = sel.1.iter().position(|x| *x == e) {
                    sel.1.remove(i);
                } else {
                    sel.1.push(e);
                }
            }
            Err(l) => {
                if let Some(i) = sel.2.iter().position(|x| *x == l) {
                    sel.2.remove(i);
                } else {
                    sel.2.push(l);
                }
            }
        }
        app.status = format!(
            "{} Kanten, {} Innenlinien gewählt. Eingabe: als Teil, Alt+Eingabe: als Innenform, Esc: verwerfen.",
            sel.1.len(),
            sel.2.len()
        );
        true
    }

    fn add_topstitch(
        &mut self,
        app: &mut GarmentApp,
        project: &Project,
        side: SeamSide,
        all: bool,
    ) {
        let template = project.trims.topstitches.last().cloned();
        let sides: Vec<SeamSide> = if all {
            let n = project.piece(&side.piece_id).map_or(0, |p| p.outline.len());
            (0..n).map(|e| SeamSide::whole(&side.piece_id, e)).collect()
        } else {
            vec![side]
        };
        let mut p = project.clone();
        let mut last = None;
        for s in sides {
            let id = p.fresh_id("stepp");
            let t = match &template {
                Some(t) => Topstitch {
                    id: id.clone(),
                    side: s,
                    ..t.clone()
                },
                None => Topstitch::new(&id, s),
            };
            match Command::SetTrim(Trim::Topstitch(t)).apply(&p) {
                Ok(next) => {
                    p = next;
                    last = Some(id);
                }
                Err(e) => app.status = e,
            }
        }
        if let Some(id) = last {
            // ein Schritt im Verlauf, auch für „rundum“
            app.history.begin_gesture();
            for t in p
                .trims
                .topstitches
                .iter()
                .filter(|t| !project.trims.contains(&t.id))
            {
                app.run(Command::SetTrim(Trim::Topstitch(t.clone())));
            }
            app.history.end_gesture();
            app.selected_trim = Some(id);
            app.status = if all {
                "Steppnaht rundum angelegt.".into()
            } else {
                "Steppnaht angelegt. Umschalt+Klick steppt das ganze Teil rundum.".into()
            };
        }
    }

    fn pom_click(
        &mut self,
        app: &mut GarmentApp,
        project: &Project,
        piece_id: String,
        edge: usize,
        t: f64,
        along: bool,
    ) {
        let pt = gs_model::MeasurePoint {
            piece_id,
            edge,
            t: snap_fraction(t),
        };
        let Some(a) = self.pom_a.take() else {
            self.pom_a = Some(pt);
            app.status = "Erster Maßpunkt gesetzt, jetzt den zweiten anklicken.".into();
            return;
        };
        if a.piece_id != pt.piece_id {
            self.pom_a = Some(a);
            app.status = "Der zweite Maßpunkt muss auf demselben Teil liegen.".into();
            return;
        }
        let id = project.fresh_id("mass");
        let m = gs_model::Measure {
            id: id.clone(),
            name: format!("Maß {}", project.measures.len() + 1),
            a,
            b: pt,
            kind: if along {
                gs_model::MeasureKind::Along
            } else {
                gs_model::MeasureKind::Straight
            },
        };
        let len = m.length(project);
        if app.run(Command::SetMeasure(m)) {
            app.status = format!(
                "Maßpunkt angelegt: {} cm (Maßtabelle in den Eigenschaften).",
                len.map_or("–".into(), |l| format!("{:.1}", l / 10.0)
                    .replace('.', ","))
            );
        }
    }

    fn finish_lacing(&mut self, app: &mut GarmentApp, project: &Project) {
        let eyelets = std::mem::take(&mut self.lace_pts);
        if eyelets.len() < 2 {
            app.status = "Eine Schnürung braucht mindestens zwei Ösen.".into();
            return;
        }
        let id = project.fresh_id("schnuerung");
        let mut l = Lacing::new(&id, eyelets);
        if let Some(last) = project.trims.lacings.last() {
            l.cord = last.cord;
            l.gap = last.gap;
            l.color = last.color;
            l.eyelet_color = last.eyelet_color;
        }
        if app.run(Command::SetTrim(Trim::Lacing(l))) {
            app.selected_trim = Some(id);
            app.status =
                "Schnürung angelegt; beim Nähen wird sie bis auf den Reihenabstand angezogen."
                    .into();
        }
    }

    fn zipper_side(&mut self, app: &mut GarmentApp, project: &Project, side: SeamSide) {
        let Some(a) = self.zipper_a.take() else {
            app.status = format!(
                "Reißverschluss Seite A: {}. Jetzt die Gegenkante anklicken.",
                super::side_label(project, &side)
            );
            self.zipper_a = Some(side);
            return;
        };
        let id = project.fresh_id("rv");
        let mut z = Zipper::new(&id, a, side, SeamDirection::Opposite);
        if let Some(last) = project.trims.zippers.last() {
            z = Zipper {
                id: id.clone(),
                a: z.a,
                b: z.b,
                direction: SeamDirection::Opposite,
                ..last.clone()
            };
        }
        if app.run(Command::SetTrim(Trim::Zipper(z))) {
            app.selected_trim = Some(id);
            app.status =
                "Reißverschluss angelegt. Rechts lässt er sich öffnen und schließen.".into();
        }
    }

    /// Zeichnet alles Zubehör auf dem Blatt.
    pub(super) fn draw_trims(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        app: &GarmentApp,
        project: &Project,
        offsets: &[P2],
    ) {
        let t = &project.trims;
        let sel = app.selected_trim.as_deref();
        let at = |pid: &str, p: P2| {
            project
                .piece_index(pid)
                .map(|i| self.to_screen(rect, add(p, offsets[i])))
        };
        for s in &t.topstitches {
            let Some(pc) = project.piece(&s.side.piece_id) else {
                continue;
            };
            let selected = sel == Some(s.id.as_str());
            let w = if selected { 2.4 } else { 1.4 };
            let col = if selected { SELECT } else { ink(s.color) };
            for row in topstitch_rows(pc, s) {
                // bei kleinem Maßstab nur gestrichelt, sonst jeder Stich
                if self.scale * s.stitch_length as f32 >= 4.0 {
                    for [a, b] in stitches(&row, s.stitch_length) {
                        if let (Some(a), Some(b)) = (at(&pc.id, a), at(&pc.id, b)) {
                            painter.line_segment([a, b], Stroke::new(w, col));
                        }
                    }
                } else {
                    let pts: Vec<Pos2> = row.iter().filter_map(|p| at(&pc.id, *p)).collect();
                    painter.extend(Shape::dashed_line(&pts, Stroke::new(w, col), 3.0, 2.0));
                }
            }
        }
        // Dampf: gepunkteter Kreis, innen der Bereich voller Wirkung
        for pc in &project.pieces {
            for st in &pc.steams {
                let Some(c) = at(&pc.id, st.at) else { continue };
                let col = if st.amount < 0.0 {
                    Color32::from_rgb(70, 140, 220)
                } else {
                    Color32::from_rgb(220, 120, 60)
                };
                let r = st.radius as f32 * self.scale;
                let ring: Vec<Pos2> = (0..=48)
                    .map(|k| {
                        let a = k as f32 / 48.0 * std::f32::consts::TAU;
                        c + Vec2::new(a.cos(), a.sin()) * r
                    })
                    .collect();
                painter.extend(Shape::dashed_line(&ring, Stroke::new(1.2, col), 2.0, 3.0));
                painter.circle_stroke(
                    c,
                    r * st.hardness.clamp(0.0, 1.0) as f32,
                    Stroke::new(0.8, col.gamma_multiply(0.6)),
                );
            }
        }
        // Distressing: Umriss der Stelle, Laufmaschen als Linien
        for pc in &project.pieces {
            for d in &pc.distresses {
                let col = match d.kind {
                    gs_model::DistressKind::Abrasion => Color32::from_rgb(150, 170, 200),
                    gs_model::DistressKind::Fray => Color32::from_rgb(200, 150, 90),
                    _ => Color32::from_rgb(210, 80, 80),
                };
                if matches!(
                    d.kind,
                    gs_model::DistressKind::Hole
                        | gs_model::DistressKind::Destroyed
                        | gs_model::DistressKind::Abrasion
                ) {
                    let mut ring: Vec<Pos2> = d
                        .outline(2.0)
                        .iter()
                        .filter_map(|q| at(&pc.id, *q))
                        .collect();
                    if let Some(&first) = ring.first() {
                        ring.push(first);
                    }
                    let stroke = Stroke::new(1.3, col);
                    if d.kind == gs_model::DistressKind::Abrasion {
                        painter.extend(Shape::dashed_line(&ring, stroke, 3.0, 3.0));
                    } else {
                        painter.add(Shape::line(ring, stroke));
                    }
                }
                for (s, dir, len, _) in d.ladders(pc.grain) {
                    let e = [s[0] + dir[0] * len, s[1] + dir[1] * len];
                    if let (Some(a), Some(b)) = (at(&pc.id, s), at(&pc.id, e)) {
                        painter.line_segment([a, b], Stroke::new(1.0, col));
                    }
                }
                if d.kind == gs_model::DistressKind::Fray
                    && let Some(c) = at(&pc.id, d.at)
                {
                    let r = (d.size[0] / 2.0) as f32 * self.scale;
                    let ring: Vec<Pos2> = (0..=48)
                        .map(|k| {
                            let a = k as f32 / 48.0 * std::f32::consts::TAU;
                            c + Vec2::new(a.cos(), a.sin()) * r
                        })
                        .collect();
                    painter.extend(Shape::dashed_line(&ring, Stroke::new(1.0, col), 2.0, 3.0));
                }
            }
        }
        // Heftstiche: gestrichelte Verbindung
        for h in &t.tacks {
            let (Some(a), Some(b)) = (at(&h.a_piece, h.a_at), at(&h.b_piece, h.b_at)) else {
                continue;
            };
            let selected = sel == Some(h.id.as_str());
            let col = if selected {
                SELECT
            } else {
                Color32::from_rgb(230, 190, 40)
            };
            painter.extend(Shape::dashed_line(&[a, b], Stroke::new(1.6, col), 4.0, 3.0));
            painter.circle_filled(a, 3.0, col);
            painter.circle_filled(b, 3.0, col);
        }
        // Maßpunkte: Messstrecke türkis mit Länge in cm
        for m in &project.measures {
            let pts: Vec<Pos2> = m
                .path(project, 2.0)
                .iter()
                .filter_map(|p| at(&m.a.piece_id, *p))
                .collect();
            if pts.len() < 2 {
                continue;
            }
            let col = Color32::from_rgb(40, 200, 210);
            painter.add(Shape::line(pts.clone(), Stroke::new(1.6, col)));
            for p in [pts[0], pts[pts.len() - 1]] {
                painter.circle_filled(p, 3.0, col);
            }
            let mid = pts[pts.len() / 2];
            let len = m.length(project).unwrap_or(0.0);
            painter.text(
                mid + Vec2::new(4.0, -4.0),
                egui::Align2::LEFT_BOTTOM,
                format!(
                    "{}: {} cm",
                    m.name,
                    format!("{:.1}", len / 10.0).replace('.', ",")
                ),
                egui::FontId::proportional(11.0),
                col,
            );
        }
        if let Some(a) = &self.pom_a
            && let Some(pos) = a.position(project)
            && let Some(p) = at(&a.piece_id, pos)
        {
            painter.circle_stroke(p, 5.0, Stroke::new(1.6, SELECT));
        }
        // Schnürungen: Ösen als Ringe, Schnur gestrichelt (verbindet Teile)
        for l in &t.lacings {
            let selected = sel == Some(l.id.as_str());
            let col = if selected {
                SELECT
            } else {
                ink(l.eyelet_color)
            };
            let pts: Vec<Option<Pos2>> = l.eyelets.iter().map(|e| at(&e.piece_id, e.at)).collect();
            for w in pts.windows(2) {
                if let (Some(a), Some(b)) = (w[0], w[1]) {
                    let cord = if selected { SELECT } else { ink(l.color) };
                    painter.extend(Shape::dashed_line(
                        &[a, b],
                        Stroke::new(1.4, cord),
                        5.0,
                        3.0,
                    ));
                }
            }
            for p in pts.iter().flatten() {
                painter.circle_stroke(
                    *p,
                    (l.cord as f32 * 0.6 * self.scale).max(3.0),
                    Stroke::new(1.8, col),
                );
            }
        }
        for (k, e) in self.lace_pts.iter().enumerate() {
            if let Some(a) = at(&e.piece_id, e.at) {
                painter.circle_stroke(a, 5.0, Stroke::new(1.6, SELECT));
                if k > 0
                    && let Some(b) = at(&self.lace_pts[k - 1].piece_id, self.lace_pts[k - 1].at)
                {
                    painter.line_segment([b, a], Stroke::new(1.0, SELECT));
                }
            }
        }
        // Paspeln: kräftige Linie knapp außerhalb der Kante
        for x in &t.pipings {
            let Some(pc) = project.piece(&x.side.piece_id) else {
                continue;
            };
            let selected = sel == Some(x.id.as_str());
            let col = if selected { SELECT } else { ink(x.color) };
            let poly = side_polyline(pc, &x.side, 2.0);
            let pts: Vec<Pos2> = poly.iter().filter_map(|p| at(&pc.id, *p)).collect();
            let w = (x.diameter as f32 * self.scale).max(2.5);
            painter.add(Shape::line(pts, Stroke::new(w, col)));
        }
        // Klettbänder: Haken dunkel, Flausch heller, Breite maßstäblich
        for h in &t.hook_loops {
            let selected = sel == Some(h.id.as_str());
            for (k, (pid, a, b)) in h.strips().into_iter().enumerate() {
                let (Some(a), Some(b)) = (at(pid, a), at(pid, b)) else {
                    continue;
                };
                let base = ink(h.color);
                let col = if selected {
                    SELECT
                } else if k == 0 {
                    base
                } else {
                    base.gamma_multiply(0.55)
                };
                let w = (h.width as f32 * self.scale).max(2.0);
                painter.line_segment([a, b], Stroke::new(w, col.gamma_multiply(0.8)));
                // Pfeil zeigt die Richtung (Anfang auf Anfang)
                let d = (b - a).normalized();
                let tip = a + (b - a) * 0.5;
                let n = egui::vec2(-d.y, d.x) * 4.0;
                painter.line_segment([tip - d * 6.0 + n, tip], Stroke::new(1.4, Color32::WHITE));
                painter.line_segment([tip - d * 6.0 - n, tip], Stroke::new(1.4, Color32::WHITE));
            }
        }
        for (pid, p) in &self.hook_loop_pts {
            if let Some(a) = at(pid, *p) {
                painter.circle_stroke(a, 5.0, Stroke::new(1.6, SELECT));
            }
        }
        if let Some((pid, p)) = &self.tack_a
            && let Some(a) = at(pid, *p)
        {
            painter.circle_stroke(a, 5.0, Stroke::new(1.6, SELECT));
        }
        for z in &t.zippers {
            let selected = sel == Some(z.id.as_str());
            let col = if selected { SELECT } else { ink(z.teeth_color) };
            let mut marker: Option<Pos2> = None;
            for (k, side) in z.sides().iter().enumerate() {
                let Some(pc) = project.piece(&side.piece_id) else {
                    continue;
                };
                let poly = side_polyline(pc, side, 2.0);
                let pts: Vec<Pos2> = poly.iter().filter_map(|p| at(&pc.id, *p)).collect();
                if pts.len() < 2 {
                    continue;
                }
                // Zähne als kurze Querstriche, geschlossener Teil kräftig
                let len = pts.len() - 1;
                let closed = if k == 1 && z.direction == SeamDirection::Opposite {
                    1.0 - z.closed
                } else {
                    z.closed
                };
                let step = ((5.0 / self.scale.max(0.01)) as usize).clamp(1, 20);
                let mut i = 0;
                while i < len {
                    let (a, b) = (pts[i], pts[(i + 1).min(len)]);
                    let d = (b - a).normalized();
                    let n = Vec2::new(-d.y, d.x) * 4.0;
                    let f = i as f64 / len as f64;
                    let shut = if k == 1 && z.direction == SeamDirection::Opposite {
                        f >= closed
                    } else {
                        f <= closed
                    };
                    let c = if shut { col } else { col.gamma_multiply(0.45) };
                    painter.line_segment([a - n, a + n], Stroke::new(1.5, c));
                    i += step;
                }
                painter.add(Shape::line(pts.clone(), Stroke::new(1.5, col)));
                if k == 0 {
                    let idx = ((z.closed * len as f64).round() as usize).min(len);
                    marker = Some(pts[idx]);
                }
            }
            if let Some(m) = marker {
                painter.rect_filled(Rect::from_center_size(m, Vec2::new(9.0, 9.0)), 2.0, col);
            }
        }
        for h in &t.buttonholes {
            let Some(c) = at(&h.piece_id, h.at) else {
                continue;
            };
            let selected = sel == Some(h.id.as_str());
            let a = h.angle.to_radians();
            let d =
                Vec2::new(a.cos() as f32, -a.sin() as f32) * (h.length as f32 * self.scale / 2.0);
            let col = if selected {
                SELECT
            } else {
                Color32::from_gray(60)
            };
            painter.line_segment([c - d, c + d], Stroke::new(3.0, col));
            let n = Vec2::new(-d.y, d.x).normalized() * 3.5;
            for e in [c - d, c + d] {
                painter.line_segment([e - n, e + n], Stroke::new(1.5, col));
            }
            // zugeknöpft: Linie zum Knopf
            if let Some(b) = h.button.as_ref().and_then(|b| t.button(b))
                && let Some(bc) = at(&b.piece_id, b.at)
                && bc.distance(c) > 4.0
            {
                painter.extend(Shape::dashed_line(
                    &[c, bc],
                    Stroke::new(1.0, Color32::from_rgb(80, 140, 230)),
                    4.0,
                    3.0,
                ));
            }
        }
        for b in &t.buttons {
            let Some(c) = at(&b.piece_id, b.at) else {
                continue;
            };
            let selected = sel == Some(b.id.as_str());
            let r = (b.diameter as f32 * self.scale / 2.0).max(3.0);
            let fill = Color32::from_rgb(b.color[0], b.color[1], b.color[2]);
            painter.circle(
                c,
                r,
                fill,
                Stroke::new(
                    if selected { 2.5 } else { 1.2 },
                    if selected {
                        SELECT
                    } else {
                        Color32::from_gray(70)
                    },
                ),
            );
            let fastened = t
                .buttonholes
                .iter()
                .any(|h| h.button.as_deref() == Some(b.id.as_str()));
            if fastened {
                painter.circle_stroke(
                    c,
                    r * 0.35,
                    Stroke::new(1.0, Color32::from_rgb(80, 140, 230)),
                );
            }
        }
    }

    /// Hilfslinien des laufenden Werkzeugs.
    pub(super) fn draw_trim_overlay(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        project: &Project,
        offsets: &[P2],
    ) {
        if let Some(side) = &self.zipper_a
            && let Some(idx) = project.piece_index(&side.piece_id)
        {
            let pc = &project.pieces[idx];
            if side.edge < pc.outline.len() {
                let line =
                    self.edge_polyline(rect, pc, offsets[idx], side.edge, side.from, side.to);
                painter.add(Shape::line(line, Stroke::new(5.0, SELECT)));
            }
        }
    }

    /// Verschiebt einen Knopf oder ein Knopfloch (Ziehen im Auswählen-Werkzeug).
    pub(super) fn drag_trim(
        &self,
        app: &mut GarmentApp,
        project: &Project,
        offsets: &[P2],
        id: &str,
        world: P2,
    ) {
        let t = &project.trims;
        let local = |pid: &str| {
            project.piece_index(pid).map(|i| {
                let l = sub(world, offsets[i]);
                [l[0].round(), l[1].round()]
            })
        };
        let inside = |pid: &str, p: P2| {
            project
                .piece(pid)
                .is_some_and(|pc| point_in_polygon(p, &outline_polygon(&pc.outline, 12)))
        };
        if let Some(b) = t.buttons.iter().find(|b| b.id == id)
            && let Some(at) = local(&b.piece_id)
            && inside(&b.piece_id, at)
        {
            app.run(Command::SetTrim(Trim::Button(Button { at, ..b.clone() })));
        } else if let Some(h) = t.buttonholes.iter().find(|h| h.id == id)
            && let Some(at) = local(&h.piece_id)
            && inside(&h.piece_id, at)
        {
            app.run(Command::SetTrim(Trim::Buttonhole(Buttonhole {
                at,
                ..h.clone()
            })));
        }
    }
}

/// Abstand eines Punkts zur Strecke a–b (mm).
fn seg_dist(p: P2, a: P2, b: P2) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}
