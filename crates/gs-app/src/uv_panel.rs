//! UV-Editor: Lage der Schnittteile im UV-Raum für Texturen und den Export.

use crate::app::GarmentApp;
use egui::{Color32, Pos2, Sense, Stroke};
use gs_model::geometry::{P2, outline_polygon, point_in_polygon};
use gs_model::uv::{auto_islands, uv_center};
use gs_model::{Command, Project, UvIsland};

/// Wirksame UV-Lage jedes Teils (eigene oder automatische).
pub fn islands(project: &Project) -> Vec<(String, UvIsland, bool)> {
    let auto = auto_islands(project, 20.0);
    project
        .pieces
        .iter()
        .filter_map(|pc| match &pc.uv {
            Some(u) => Some((pc.id.clone(), u.clone(), true)),
            None => auto
                .iter()
                .find(|(id, _)| id == &pc.id)
                .map(|(_, u)| (pc.id.clone(), u.clone(), false)),
        })
        .collect()
}

/// Umriss eines Teils im UV-Raum.
fn uv_outline(project: &Project, id: &str, island: &UvIsland) -> Vec<P2> {
    let Some(pc) = project.piece(id) else {
        return vec![];
    };
    let c = uv_center(pc);
    outline_polygon(&pc.outline, 12)
        .iter()
        .map(|p| island.map(*p, c))
        .collect()
}

/// UV-Bild: Umrisse aller Teile auf weißem Grund (Kantenlänge `size` Pixel), zum
/// Bemalen in anderen Programmen.
pub fn uv_layout_image(project: &Project, size: u32) -> image::RgbaImage {
    let mut img = image::RgbaImage::from_pixel(size, size, image::Rgba([255, 255, 255, 255]));
    let s = size as f64;
    for (id, island, _) in islands(project) {
        let poly = uv_outline(project, &id, &island);
        for k in 0..poly.len() {
            let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
            let (x0, y0) = (a[0] * s, (1.0 - a[1]) * s);
            let (x1, y1) = (b[0] * s, (1.0 - b[1]) * s);
            let n = ((x1 - x0).abs().max((y1 - y0).abs()).ceil() as usize).max(1);
            for i in 0..=n {
                let t = i as f64 / n as f64;
                let (x, y) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
                // 2 Pixel breit
                for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
                    let (px, py) = ((x + dx).floor(), (y + dy).floor());
                    if px >= 0.0 && py >= 0.0 && px < s && py < s {
                        img.put_pixel(px as u32, py as u32, image::Rgba([20, 20, 20, 255]));
                    }
                }
            }
        }
    }
    img
}

#[derive(Default, Clone)]
struct UvDrag {
    id: String,
}

impl GarmentApp {
    pub fn uv_window(&mut self, ctx: &egui::Context) {
        let mut open = self.uv_open;
        if !open {
            return;
        }
        let project = self.history.present().clone();
        egui::Window::new("UV-Editor")
            .open(&mut open)
            .default_size([520.0, 600.0])
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("Automatisch anordnen")
                        .on_hover_text("Alle Teile nebeneinander in eine Kachel, gleicher Maßstab.")
                        .clicked()
                    {
                        self.history.begin_gesture();
                        for (id, u) in auto_islands(&project, 20.0) {
                            self.run(Command::SetUv {
                                piece_id: id,
                                uv: Some(u),
                            });
                        }
                        self.history.end_gesture();
                    }
                    if ui
                        .button("Originalgröße")
                        .on_hover_text(
                            "1 UV-Einheit = 1 m Stoff, Teile an ihrer Lage auf dem Blatt.",
                        )
                        .clicked()
                    {
                        // jedes Teil an seiner Lage auf dem Blatt, linke untere Ecke bei 0
                        let offs = crate::pattern_view::sheet_offsets(&project);
                        let (mut mx, mut my) = (f64::INFINITY, f64::INFINITY);
                        for (pc, o) in project.pieces.iter().zip(&offs) {
                            let b = gs_model::geometry::bounds(&outline_polygon(&pc.outline, 8));
                            mx = mx.min(b.min_x + o[0]);
                            my = my.min(b.min_y + o[1]);
                        }
                        self.history.begin_gesture();
                        for (pc, o) in project.pieces.iter().zip(&offs) {
                            let c = uv_center(pc);
                            let mm = UvIsland::MM_PER_UV;
                            self.run(Command::SetUv {
                                piece_id: pc.id.clone(),
                                uv: Some(UvIsland {
                                    offset: [(c[0] + o[0] - mx) / mm, (c[1] + o[1] - my) / mm],
                                    rotation: 0.0,
                                    scale: 1.0,
                                }),
                            });
                        }
                        self.history.end_gesture();
                    }
                    if ui.button("UV-Bild speichern …").clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("PNG", &["png"])
                            .set_file_name(format!("{} UV.png", project.name))
                            .save_file()
                    {
                        self.status = match uv_layout_image(&project, 2048).save(&path) {
                            Ok(()) => format!("UV-Bild gespeichert: {}", path.display()),
                            Err(e) => format!("Speichern fehlgeschlagen: {e}"),
                        };
                    }
                });
                let sel = self.selected_piece.clone();
                if let Some(id) = &sel
                    && let Some((_, u, own)) = islands(&project).into_iter().find(|x| &x.0 == id)
                {
                    ui.horizontal(|ui| {
                        let mut e = u.clone();
                        ui.label(if own {
                            "Gewähltes Teil:"
                        } else {
                            "Gewähltes Teil (automatisch):"
                        });
                        if ui.small_button("links 90°").clicked() {
                            e.rotation = (e.rotation + 90.0).rem_euclid(360.0);
                        }
                        if ui.small_button("rechts 90°").clicked() {
                            e.rotation = (e.rotation - 90.0).rem_euclid(360.0);
                        }
                        ui.add(
                            egui::Slider::new(&mut e.scale, 0.1..=5.0)
                                .text("Maßstab")
                                .logarithmic(true),
                        );
                        if e != u && !ui.ctx().egui_is_using_pointer() {
                            self.run(Command::SetUv {
                                piece_id: id.clone(),
                                uv: Some(e),
                            });
                        }
                    });
                }
                let size = ui.available_width().min(ui.available_height()).max(200.0);
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(size, size), Sense::click_and_drag());
                let to_screen = |q: P2| {
                    Pos2::new(
                        rect.left() + q[0] as f32 * rect.width(),
                        rect.bottom() - q[1] as f32 * rect.height(),
                    )
                };
                let to_uv = |p: Pos2| {
                    [
                        ((p.x - rect.left()) / rect.width()) as f64,
                        ((rect.bottom() - p.y) / rect.height()) as f64,
                    ]
                };
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 0.0, Color32::from_gray(250));
                for k in 1..10 {
                    let f = k as f32 / 10.0;
                    let c = Stroke::new(0.5, Color32::from_gray(225));
                    painter.line_segment(
                        [
                            Pos2::new(rect.left() + f * size, rect.top()),
                            Pos2::new(rect.left() + f * size, rect.bottom()),
                        ],
                        c,
                    );
                    painter.line_segment(
                        [
                            Pos2::new(rect.left(), rect.top() + f * size),
                            Pos2::new(rect.right(), rect.top() + f * size),
                        ],
                        c,
                    );
                }
                painter.rect_stroke(
                    rect,
                    0.0,
                    Stroke::new(1.0, Color32::from_gray(120)),
                    egui::StrokeKind::Inside,
                );
                let isl = islands(&project);
                for (id, u, own) in &isl {
                    let poly: Vec<Pos2> = uv_outline(&project, id, u)
                        .into_iter()
                        .map(to_screen)
                        .collect();
                    let selected = sel.as_deref() == Some(id.as_str());
                    let col = if selected {
                        Color32::from_rgb(230, 120, 20)
                    } else if *own {
                        Color32::from_rgb(40, 90, 170)
                    } else {
                        Color32::from_gray(130)
                    };
                    painter.add(egui::Shape::closed_line(
                        poly,
                        Stroke::new(if selected { 2.0 } else { 1.2 }, col),
                    ));
                }
                // Teil anklicken und ziehen
                let drag_id = ui.make_persistent_id("uv_zug");
                let hit = |p: Pos2| {
                    let q = to_uv(p);
                    isl.iter()
                        .rev()
                        .find(|(id, u, _)| point_in_polygon(q, &uv_outline(&project, id, u)))
                        .map(|(id, u, _)| (id.clone(), u.clone()))
                };
                if resp.drag_started()
                    && let Some(p) = resp.interact_pointer_pos()
                    && let Some((id, u)) = hit(p)
                {
                    self.selected_piece = Some(id.clone());
                    let _ = u;
                    ui.data_mut(|d| d.insert_temp(drag_id, UvDrag { id }));
                    self.history.begin_gesture();
                }
                if resp.dragged()
                    && let Some(d) = ui.data(|d| d.get_temp::<UvDrag>(drag_id))
                    && let Some((_, u, _)) = isl.iter().find(|x| x.0 == d.id)
                {
                    let delta = resp.drag_delta();
                    let e = UvIsland {
                        offset: [
                            u.offset[0] + (delta.x / rect.width()) as f64,
                            u.offset[1] - (delta.y / rect.height()) as f64,
                        ],
                        ..u.clone()
                    };
                    self.run(Command::SetUv {
                        piece_id: d.id.clone(),
                        uv: Some(e),
                    });
                }
                if resp.drag_stopped() && ui.data(|d| d.get_temp::<UvDrag>(drag_id)).is_some() {
                    ui.data_mut(|d| d.remove::<UvDrag>(drag_id));
                    self.history.end_gesture();
                }
                if resp.clicked()
                    && let Some(p) = resp.interact_pointer_pos()
                {
                    self.selected_piece = hit(p).map(|h| h.0);
                }
                ui.weak("Blau: eigene Lage · Grau: automatisch · Ziehen verschiebt das Teil.");
            });
        self.uv_open = open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uv_bild_zeigt_die_umrisse() {
        let p = gs_model::presets::tshirt_project();
        let img = uv_layout_image(&p, 512);
        let dark = img.pixels().filter(|px| px.0[0] < 100).count();
        // Umfang aller Teile in Pixeln, grob: mehrere tausend dunkle Pixel
        assert!(dark > 2000, "{dark}");
        // Rand bleibt frei (Abstand 20 mm)
        assert!((0..512).all(|x| img.get_pixel(x, 0).0[0] == 255));
    }
}
