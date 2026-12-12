//! Easy-Design: fertige Vorlage wählen, Farben setzen, Druckmotive auflegen und Bilder
//! bis 4K ausgeben, ohne Schnittkonstruktion. Die Motive liegen auf den Schnittteilen
//! und verziehen sich mit dem Stoff; Farben und Motive ändern die Simulation nicht.

use crate::app::GarmentApp;
use egui::Ui;
use glam::Vec3;
use gs_model::design::suggested_placement;
use gs_model::presets::{
    gathered_skirt_project, jacket_project, shirt_project, skirt_project, tshirt_project,
};
use gs_model::{Command, Design, Print, Project};
use gs_render::mockup::{SIZES, VIEWS, frame_camera};
use gs_render::{RenderOptions, Scene, bake_surface, load_print_images, piece_color};
use image::RgbaImage;
use std::collections::HashMap;

/// Auflösung der Oberfläche in der Ansicht und bei der Ausgabe (Pixel je mm).
const LIVE_PX_PER_MM: f32 = 2.0;
const EXPORT_PX_PER_MM: f32 = 4.0;

/// Fertige Vorlagen für den schnellen Entwurf.
pub const TEMPLATES: [(&str, fn() -> Project); 5] = [
    ("T-Shirt", tshirt_project),
    ("Hemd", shirt_project),
    ("Jacke", jacket_project),
    ("Rock", skirt_project),
    ("Kräuselrock", gathered_skirt_project),
];

/// Was ausgegeben wird: aktuelle Ansicht, eine feste Ansicht oder alle vier.
const VIEW_CHOICES: [&str; 6] = [
    "Aktuelle Ansicht",
    "Vorn",
    "Schräg",
    "Seite",
    "Hinten",
    "Alle vier",
];

pub struct EasyDesign {
    /// Modus an: nur 3D-Ansicht und dieses Bedienfeld
    pub on: bool,
    images: HashMap<String, RgbaImage>,
    errors: Vec<String>,
    /// Simulation (Kennung) und Entwurf, aus denen die Oberfläche gebacken ist
    stamp: Option<(usize, Design, f32)>,
    selected: Option<String>,
    all_color: [u8; 3],
    size: usize,
    view: usize,
    transparent: bool,
}

impl Default for EasyDesign {
    fn default() -> Self {
        Self {
            on: false,
            images: HashMap::new(),
            errors: Vec::new(),
            stamp: None,
            selected: None,
            all_color: [31, 58, 95],
            size: 1,
            view: 5,
            transparent: false,
        }
    }
}

fn sim_id(app: &GarmentApp) -> Option<usize> {
    app.sim
        .as_ref()
        .map(|s| s.prep.setup.particles.as_ptr() as usize)
}

impl EasyDesign {
    /// Nach jedem Bild: Oberfläche neu backen, wenn sich Entwurf oder Simulation geändert hat.
    pub fn update(app: &mut GarmentApp) {
        Self::apply(app, LIVE_PX_PER_MM);
    }

    fn apply(app: &mut GarmentApp, px_per_mm: f32) {
        let Some(id) = sim_id(app) else {
            app.easy.stamp = None;
            return;
        };
        let design = app.history.present().design.clone();
        if app
            .easy
            .stamp
            .as_ref()
            .is_some_and(|(i, d, r)| *i == id && *d == design && *r >= px_per_mm)
        {
            return;
        }
        let ctx = app.ctx.clone();
        let renderer = app.renderer.clone();
        let Some(sim) = app.sim.as_mut() else {
            return;
        };
        if design.is_empty() {
            sim.cloth
                .set_surface(&renderer, &ctx.device, &ctx.queue, None);
            app.easy.stamp = Some((id, design, px_per_mm));
            return;
        }
        let mut project = sim.built_from.clone();
        project.design = design.clone();
        // fehlende Bilder nachladen (relative Pfade ab dem Ordner der Projektdatei)
        let missing: Vec<&Print> = project
            .design
            .prints
            .iter()
            .filter(|p| !app.easy.images.contains_key(&p.image))
            .collect();
        if !missing.is_empty() {
            let mut only = project.clone();
            only.design.prints = missing.into_iter().cloned().collect();
            let base = app.file_path.as_ref().and_then(|p| p.parent());
            let (imgs, errs) = load_print_images(&only, base);
            app.easy.images.extend(imgs);
            app.easy.errors = errs;
        }
        let max = ctx.device.limits().max_texture_dimension_2d.min(8192);
        let bake = bake_surface(
            &project,
            &sim.prep.mesh,
            &app.easy.images,
            |i| {
                let c = piece_color(i);
                [c[0], c[1], c[2]]
            },
            px_per_mm,
            max,
        );
        sim.cloth
            .set_surface(&renderer, &ctx.device, &ctx.queue, Some(&bake));
        app.easy.stamp = Some((id, design, px_per_mm));
    }

    /// Bedienfeld (rechts) im Easy-Design-Modus.
    pub fn ui(app: &mut GarmentApp, ui: &mut Ui) {
        ui.heading("Easy-Design");
        ui.label("Vorlage wählen, Farbe und Motive auflegen, Bilder ausgeben.");
        ui.separator();
        Self::templates_ui(app, ui);
        ui.separator();
        Self::colors_ui(app, ui);
        ui.separator();
        Self::prints_ui(app, ui);
        ui.separator();
        Self::export_ui(app, ui);
    }

    fn templates_ui(app: &mut GarmentApp, ui: &mut Ui) {
        ui.strong("Vorlage");
        ui.horizontal_wrapped(|ui| {
            for (label, make) in TEMPLATES {
                if ui.button(label).clicked() {
                    let mut p = make();
                    // Entwurf mitnehmen, soweit die Teile passen
                    let old = app.history.present().design.clone();
                    p.design.prints = old
                        .prints
                        .into_iter()
                        .filter(|pr| p.piece(&pr.piece_id).is_some())
                        .collect();
                    if !old.colors.is_empty() {
                        let c = app.easy.all_color;
                        let ids: Vec<String> = p.pieces.iter().map(|x| x.id.clone()).collect();
                        for id in ids {
                            let keep = old.colors.iter().find(|x| x.piece_id == id).map(|x| x.rgb);
                            p.design.set_color(&id, Some(keep.unwrap_or(c)));
                        }
                    }
                    app.history.replace(p);
                    app.reset_sim();
                    app.file_path = None;
                    app.selected_trim = None;
                    if let Some(s) = &mut app.sim {
                        s.running = true;
                    }
                    app.status = format!("Vorlage {label}: wird angezogen");
                }
            }
        });
        ui.horizontal(|ui| {
            let running = app.sim.as_ref().is_some_and(|s| s.running);
            if ui
                .button(if running { "Pause" } else { "Simulieren" })
                .clicked()
                && let Some(s) = &mut app.sim
            {
                s.running = !running;
            }
            if ui.button("Neu anziehen").clicked() {
                app.reset_sim();
                if let Some(s) = &mut app.sim {
                    s.running = true;
                }
            }
            if ui.button("Figur …").clicked() {
                app.avatar_panel.open = true;
            }
        });
        // Stoff für alle Teile
        let project = app.history.present();
        let current = project.pieces.first().map(|p| p.fabric_id.clone());
        let fabrics: Vec<(String, String)> = project
            .fabrics
            .iter()
            .map(|f| (f.id.clone(), f.name.clone()))
            .collect();
        let mut chosen = current.clone();
        egui::ComboBox::from_label("Stoff (alle Teile)")
            .selected_text(
                fabrics
                    .iter()
                    .find(|(id, _)| Some(id) == current.as_ref())
                    .map_or("–", |(_, n)| n.as_str()),
            )
            .show_ui(ui, |ui| {
                for (id, name) in &fabrics {
                    ui.selectable_value(&mut chosen, Some(id.clone()), name);
                }
            });
        if chosen != current
            && let Some(fabric_id) = chosen
        {
            let ids: Vec<String> = app
                .history
                .present()
                .pieces
                .iter()
                .map(|p| p.id.clone())
                .collect();
            app.history.begin_gesture();
            for id in ids {
                app.run(Command::SetPieceFabric {
                    id,
                    fabric_id: fabric_id.clone(),
                });
            }
            app.history.end_gesture();
        }
    }

    fn colors_ui(app: &mut GarmentApp, ui: &mut Ui) {
        ui.strong("Farbe");
        let mut design = app.history.present().design.clone();
        let pieces: Vec<(usize, String, String)> = app
            .history
            .present()
            .pieces
            .iter()
            .enumerate()
            .map(|(i, p)| (i, p.id.clone(), p.name.clone()))
            .collect();
        let mut changed = false;
        // Haben alle Teile dieselbe eigene Farbe, zeigt das Feld sie an
        if let Some(first) = pieces.first().and_then(|(_, id, _)| design.color_of(id))
            && pieces
                .iter()
                .all(|(_, id, _)| design.color_of(id) == Some(first))
        {
            app.easy.all_color = first;
        }
        ui.horizontal(|ui| {
            let r = egui::color_picker::color_edit_button_srgb(ui, &mut app.easy.all_color);
            ui.label("Alle Teile");
            if r.changed() {
                for (_, id, _) in &pieces {
                    design.set_color(id, Some(app.easy.all_color));
                }
                changed = true;
            }
            gesture(app, &r);
        });
        egui::CollapsingHeader::new("Je Teil").show(ui, |ui| {
            for (i, id, name) in &pieces {
                ui.horizontal(|ui| {
                    let c = piece_color(*i);
                    let mut rgb = design.color_of(id).unwrap_or([c[0], c[1], c[2]]);
                    let r = egui::color_picker::color_edit_button_srgb(ui, &mut rgb);
                    ui.label(name);
                    if r.changed() {
                        design.set_color(id, Some(rgb));
                        changed = true;
                    }
                    gesture(app, &r);
                    if design.color_of(id).is_some() && ui.small_button("Zurück").clicked() {
                        design.set_color(id, None);
                        changed = true;
                    }
                });
            }
        });
        if changed {
            app.run(Command::SetDesign(design));
        }
    }

    fn prints_ui(app: &mut GarmentApp, ui: &mut Ui) {
        ui.strong("Druckmotive");
        let mut design = app.history.present().design.clone();
        let mut changed = false;
        if ui.button("Bild hinzufügen …").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Bild", &["png", "jpg", "jpeg", "webp", "bmp"])
                .pick_file()
        {
            let project = app.history.present();
            // aufs gewählte Teil, sonst aufs Vorderteil, sonst aufs erste
            let piece = app
                .selected_piece
                .as_deref()
                .and_then(|id| project.piece(id))
                .or_else(|| project.piece("front"))
                .or_else(|| project.pieces.first());
            if let Some(piece) = piece {
                let (center, width) = suggested_placement(piece);
                let id = design.fresh_print_id();
                design.prints.push(Print {
                    id: id.clone(),
                    piece_id: piece.id.clone(),
                    image: path.to_string_lossy().into_owned(),
                    center,
                    width,
                    rotation: 0.0,
                    opacity: 1.0,
                });
                app.easy.selected = Some(id);
                changed = true;
            }
        }
        for e in &app.easy.errors {
            ui.colored_label(egui::Color32::from_rgb(200, 60, 50), e);
        }
        let pieces: Vec<(String, String)> = app
            .history
            .present()
            .pieces
            .iter()
            .map(|p| (p.id.clone(), p.name.clone()))
            .collect();
        let mut remove = None;
        for pr in &mut design.prints {
            let file = std::path::Path::new(&pr.image)
                .file_name()
                .map_or(pr.image.clone(), |f| f.to_string_lossy().into_owned());
            let on = app.easy.selected.as_deref() == Some(&pr.id);
            let piece_name = pieces
                .iter()
                .find(|(id, _)| *id == pr.piece_id)
                .map_or("?", |(_, n)| n.as_str());
            if ui
                .selectable_label(on, format!("{file} – {piece_name}"))
                .clicked()
            {
                app.easy.selected = if on { None } else { Some(pr.id.clone()) };
            }
            if !on {
                continue;
            }
            ui.indent(&pr.id, |ui| {
                let before = pr.piece_id.clone();
                egui::ComboBox::from_id_salt(("teil", &pr.id))
                    .selected_text(piece_name)
                    .show_ui(ui, |ui| {
                        for (id, name) in &pieces {
                            ui.selectable_value(&mut pr.piece_id, id.clone(), name);
                        }
                    });
                if pr.piece_id != before {
                    if let Some(p) = app.history.present().piece(&pr.piece_id) {
                        (pr.center, pr.width) = suggested_placement(p);
                    }
                    changed = true;
                }
                let mut edit = |ui: &mut Ui, r: egui::Response| {
                    changed |= r.changed();
                    gesture(app, &r);
                    let _ = ui;
                };
                ui.horizontal(|ui| {
                    ui.label("Lage x");
                    let r = ui.add(
                        egui::DragValue::new(&mut pr.center[0])
                            .speed(2.0)
                            .suffix(" mm"),
                    );
                    edit(ui, r);
                    ui.label("y");
                    let r = ui.add(
                        egui::DragValue::new(&mut pr.center[1])
                            .speed(2.0)
                            .suffix(" mm"),
                    );
                    edit(ui, r);
                });
                let r = ui.add(egui::Slider::new(&mut pr.width, 20.0..=600.0).text("Breite (mm)"));
                edit(ui, r);
                let r =
                    ui.add(egui::Slider::new(&mut pr.rotation, -180.0..=180.0).text("Drehung (°)"));
                edit(ui, r);
                let r = ui.add(egui::Slider::new(&mut pr.opacity, 0.0..=1.0).text("Deckkraft"));
                edit(ui, r);
                ui.horizontal(|ui| {
                    if ui.button("Mittig setzen").clicked()
                        && let Some(p) = app.history.present().piece(&pr.piece_id)
                    {
                        pr.center = suggested_placement(p).0;
                        pr.rotation = 0.0;
                        changed = true;
                    }
                    if ui.button("Entfernen").clicked() {
                        remove = Some(pr.id.clone());
                    }
                });
            });
        }
        if let Some(id) = remove {
            design.prints.retain(|p| p.id != id);
            changed = true;
        }
        if changed {
            app.run(Command::SetDesign(design));
        }
    }

    fn export_ui(app: &mut GarmentApp, ui: &mut Ui) {
        ui.strong("Bilder ausgeben");
        egui::ComboBox::from_label("Größe")
            .selected_text(SIZES[app.easy.size].0)
            .show_ui(ui, |ui| {
                for (i, (label, _, _)) in SIZES.iter().enumerate() {
                    ui.selectable_value(&mut app.easy.size, i, *label);
                }
            });
        egui::ComboBox::from_label("Ansicht")
            .selected_text(VIEW_CHOICES[app.easy.view])
            .show_ui(ui, |ui| {
                for (i, label) in VIEW_CHOICES.iter().enumerate() {
                    ui.selectable_value(&mut app.easy.view, i, *label);
                }
            });
        ui.checkbox(
            &mut app.easy.transparent,
            "Hintergrund durchsichtig (ohne Boden)",
        );
        if ui
            .add_enabled(app.sim.is_some(), egui::Button::new("Bilder speichern …"))
            .clicked()
        {
            Self::export(app);
        }
    }

    /// Bilder in der gewählten Größe und Ansicht speichern (PNG).
    fn export(app: &mut GarmentApp) {
        let (_, w, h) = SIZES[app.easy.size];
        let views: Vec<(String, Option<f32>)> = match app.easy.view {
            0 => vec![("ansicht".into(), None)],
            5 => VIEWS
                .iter()
                .map(|(n, y)| (n.to_string(), Some(*y)))
                .collect(),
            i => vec![(VIEWS[i - 1].0.to_string(), Some(VIEWS[i - 1].1))],
        };
        let name = app.history.present().name.clone();
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG", &["png"])
            .set_file_name(format!("{name}.png"))
            .save_file()
        else {
            return;
        };
        // Oberfläche für die Ausgabe in höherer Auflösung
        Self::apply(app, EXPORT_PX_PER_MM);
        let Some(sim) = app.sim.as_mut() else {
            return;
        };
        let x = sim.positions();
        let pts = || x.iter().map(|p| Vec3::new(p[0], p[1], p[2]));
        let aspect = w as f32 / h as f32;
        let scene = Scene {
            avatar: Some(&app.avatar_gpu),
            prop: app.prop_gpu.as_ref(),
            cloth: app.sim.as_ref().map(|s| &s.cloth),
            trims: app.sim.as_ref().map(|s| &s.trims),
            show_avatar: app.show_avatar,
        };
        let opts = RenderOptions {
            transparent: app.easy.transparent,
        };
        let stem = path
            .file_stem()
            .map_or("bild".into(), |s| s.to_string_lossy().into_owned());
        let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let mut saved = Vec::new();
        for (view, yaw) in &views {
            let cam = match yaw {
                Some(y) => frame_camera(pts(), *y, 0.08, aspect, 0.12),
                None => app.view3d.camera(),
            };
            let img = app
                .renderer
                .capture_with(&app.ctx, [w, h], &cam, &scene, opts);
            let file = if views.len() == 1 {
                path.clone()
            } else {
                dir.join(format!("{stem}-{view}.png"))
            };
            match img.save(&file) {
                Ok(()) => saved.push(file.display().to_string()),
                Err(e) => {
                    app.status = format!("Bild nicht gespeichert: {e}");
                    return;
                }
            }
        }
        app.status = format!("{} Bild(er) gespeichert: {}", saved.len(), saved.join(", "));
    }
}

/// Ziehen an einem Regler wird ein Schritt beim Rückgängigmachen.
fn gesture(app: &mut GarmentApp, r: &egui::Response) {
    if r.drag_started() {
        app.history.begin_gesture();
    }
    if r.drag_stopped() {
        app.history.end_gesture();
    }
}
