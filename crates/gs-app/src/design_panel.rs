//! Easy-Design: fertige Vorlage wählen, Farben setzen, Druckmotive auflegen und Bilder
//! bis 4K ausgeben, ohne Schnittkonstruktion. Die Motive liegen auf den Schnittteilen
//! und verziehen sich mit dem Stoff; Farben und Motive ändern die Simulation nicht.

use crate::app::GarmentApp;
use egui::Ui;
use glam::Vec3;
use gs_model::design::suggested_placement;
use gs_model::presets::{
    gathered_skirt_project, hoodie_project, jacket_project, shirt_project, skirt_project,
    trousers_project, tshirt_project,
};
use gs_model::{Command, Design, Print, Project};
use gs_render::mockup::{SIZES, VIEWS, frame_camera, turntable};
use gs_render::video::Mp4Video;
use gs_render::{RenderOptions, Scene, bake_surface, load_print_images, piece_color};
use gs_sim::Wind;
use image::RgbaImage;
use std::collections::HashMap;

/// Auflösung der Oberfläche in der Ansicht und bei der Ausgabe (Pixel je mm).
const LIVE_PX_PER_MM: f32 = 2.0;
const EXPORT_PX_PER_MM: f32 = 4.0;

/// Fertige Vorlagen für den schnellen Entwurf.
pub const TEMPLATES: [(&str, fn() -> Project); 7] = [
    ("T-Shirt", tshirt_project),
    ("Hemd", shirt_project),
    ("Jacke", jacket_project),
    ("Rock", skirt_project),
    ("Kräuselrock", gathered_skirt_project),
    ("Hoodie", hoodie_project),
    ("Hose", trousers_project),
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
    /// Wind (Vorschau): an, Richtung in Grad (0 = von vorn), Stärke m/s, Böigkeit 0…1
    wind_on: bool,
    wind_dir: f32,
    wind_speed: f32,
    wind_gust: f32,
    /// Video: Länge (s), Bilder je Sekunde, einmal um die Figur drehen
    video_secs: f32,
    video_fps: u32,
    video_spin: bool,
    /// Fotorealistisch (Pfadverfolgung) statt Ansichtsbild; Rauschschwelle; Licht 0 Studio, 1 Tag
    photo: bool,
    noise: f32,
    light: usize,
    /// zuletzt gebackene Oberfläche (für die Pfadverfolgung)
    bake: Option<std::sync::Arc<gs_render::SurfaceBake>>,
    /// laufende Pfadverfolgung
    photo_job: Option<PhotoJob>,
}

/// Pfadverfolgung im Hintergrund: Fortschritt in Promille, Ergebnis gespeicherte Dateien.
struct PhotoJob {
    progress: std::sync::Arc<std::sync::atomic::AtomicU32>,
    handle: std::thread::JoinHandle<Result<Vec<String>, String>>,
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
            wind_on: false,
            wind_dir: 20.0,
            wind_speed: 4.0,
            wind_gust: 0.5,
            video_secs: 6.0,
            video_fps: 30,
            video_spin: true,
            photo: false,
            noise: 0.05,
            light: 0,
            bake: None,
            photo_job: None,
        }
    }
}

fn sim_id(app: &GarmentApp) -> Option<usize> {
    app.sim
        .as_ref()
        .map(|s| s.prep.setup.particles.as_ptr() as usize ^ (s.torn_settled << 40))
}

impl EasyDesign {
    /// Nach jedem Bild: Oberfläche neu backen, wenn sich Entwurf oder Simulation geändert hat.
    pub fn update(app: &mut GarmentApp) {
        let wind = app.easy.wind();
        if let Some(sim) = app.sim.as_mut() {
            // beim Gehen kommt der Fahrtwind dazu (die Figur geht auf der Stelle)
            let wind = if sim.walking() {
                wind.with_headwind(sim.walk_speed)
            } else {
                wind
            };
            sim.solver.as_dyn().set_wind(wind);
        }
        Self::apply(app, LIVE_PX_PER_MM);
    }

    /// Wind der Vorschau (nur im Easy-Design-Modus).
    fn wind(&self) -> Wind {
        if self.on && self.wind_on {
            Wind::from_direction(self.wind_dir, self.wind_speed, self.wind_gust)
        } else {
            Wind::default()
        }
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
        // Distressing braucht die Oberfläche auch ohne Entwurf (Fäden, Löcher, Ausbleichen)
        let distressed = sim
            .built_from
            .pieces
            .iter()
            .any(|p| !p.distresses.is_empty())
            || sim.torn.iter().any(|&t| t);
        if design.is_empty() && !distressed {
            sim.cloth
                .set_surface(&renderer, &ctx.device, &ctx.queue, None);
            app.easy.bake = None;
            app.easy.stamp = Some((id, design, px_per_mm));
            return;
        }
        let mut project = sim.built_from.clone();
        project.design = design.clone();
        // fehlende Bilder nachladen (relative Pfade ab dem Ordner der Projektdatei)
        let have = &app.easy.images;
        let mut only = project.clone();
        only.design.prints.retain(|p| !have.contains_key(&p.image));
        only.design
            .patterns
            .retain(|m| !have.contains_key(&m.image));
        if !only.design.prints.is_empty() || !only.design.patterns.is_empty() {
            let base = app.file_path.as_ref().and_then(|p| p.parent());
            let (imgs, errs) = load_print_images(&only, base);
            app.easy.images.extend(imgs);
            app.easy.errors = errs;
        }
        let max = ctx.device.limits().max_texture_dimension_2d.min(8192);
        let mut bake = bake_surface(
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
        gs_render::paint_torn(&mut bake, &project, &sim.prep.mesh, &sim.torn);
        sim.cloth
            .set_surface(&renderer, &ctx.device, &ctx.queue, Some(&bake));
        app.easy.bake = Some(std::sync::Arc::new(bake));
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
        Self::patterns_ui(app, ui);
        ui.separator();
        Self::motion_ui(app, ui);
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
                    clip: false,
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
                let r = ui
                    .checkbox(&mut pr.clip, "An der Naht abschneiden")
                    .on_hover_text("Aus: das Motiv läuft über Nähte auf angenähte Teile weiter");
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

    fn patterns_ui(app: &mut GarmentApp, ui: &mut Ui) {
        ui.strong("Allover-Muster");
        let mut design = app.history.present().design.clone();
        let mut changed = false;
        if ui
            .button("Muster hinzufügen …")
            .on_hover_text(
                "Ein Bild wiederholt sich als Kachel über die Teile, wie bedruckter Stoff",
            )
            .clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Bild", &["png", "jpg", "jpeg", "webp", "bmp"])
                .pick_file()
        {
            design.patterns.push(gs_model::FabricPattern {
                image: path.to_string_lossy().into_owned(),
                tile: 120.0,
                rotation: 0.0,
                offset: [0.0, 0.0],
                opacity: 1.0,
                pieces: vec![],
            });
            changed = true;
        }
        let pieces: Vec<(String, String)> = app
            .history
            .present()
            .pieces
            .iter()
            .map(|p| (p.id.clone(), p.name.clone()))
            .collect();
        let mut remove = None;
        for (k, m) in design.patterns.iter_mut().enumerate() {
            let file = std::path::Path::new(&m.image)
                .file_name()
                .map_or(m.image.clone(), |f| f.to_string_lossy().into_owned());
            egui::CollapsingHeader::new(file)
                .id_salt(("muster", k))
                .default_open(true)
                .show(ui, |ui| {
                    let mut edit = |r: egui::Response| {
                        changed |= r.changed();
                        gesture(app, &r);
                    };
                    edit(ui.add(egui::Slider::new(&mut m.tile, 10.0..=600.0).text("Kachel (mm)")));
                    edit(ui.add(
                        egui::Slider::new(&mut m.rotation, -180.0..=180.0).text("Drehung (°)"),
                    ));
                    edit(ui.add(egui::Slider::new(&mut m.opacity, 0.0..=1.0).text("Deckkraft")));
                    ui.horizontal(|ui| {
                        ui.label("Versatz");
                        edit(
                            ui.add(
                                egui::DragValue::new(&mut m.offset[0])
                                    .speed(1.0)
                                    .suffix(" mm"),
                            ),
                        );
                        edit(
                            ui.add(
                                egui::DragValue::new(&mut m.offset[1])
                                    .speed(1.0)
                                    .suffix(" mm"),
                            ),
                        );
                    });
                    let mut all = m.pieces.is_empty();
                    if ui.checkbox(&mut all, "Alle Teile").changed() {
                        m.pieces = if all {
                            vec![]
                        } else {
                            pieces.iter().map(|p| p.0.clone()).collect()
                        };
                        changed = true;
                    }
                    if !all {
                        for (id, name) in &pieces {
                            let mut on = m.pieces.contains(id);
                            if ui.checkbox(&mut on, name).changed() {
                                if on {
                                    m.pieces.push(id.clone());
                                } else {
                                    m.pieces.retain(|x| x != id);
                                }
                                changed = true;
                            }
                        }
                    }
                    if ui.button("Entfernen").clicked() {
                        remove = Some(k);
                    }
                });
        }
        if let Some(k) = remove {
            design.patterns.remove(k);
            changed = true;
        }
        if changed {
            app.run(Command::SetDesign(design));
        }
    }

    fn motion_ui(app: &mut GarmentApp, ui: &mut Ui) {
        ui.strong("Bewegung");
        let e = &mut app.easy;
        let was = e.wind_on;
        ui.checkbox(&mut e.wind_on, "Wind");
        ui.add_enabled_ui(e.wind_on, |ui| {
            ui.add(
                egui::Slider::new(&mut e.wind_dir, 0.0..=359.0)
                    .suffix("°")
                    .text("aus Richtung (0 = von vorn)"),
            );
            ui.add(
                egui::Slider::new(&mut e.wind_speed, 0.0..=15.0)
                    .suffix(" m/s")
                    .text("Stärke"),
            );
            ui.add(egui::Slider::new(&mut e.wind_gust, 0.0..=1.0).text("Böen"));
        });
        if e.wind_on
            && !was
            && let Some(s) = &mut app.sim
        {
            s.running = true;
        }
        let walking = app.sim.as_ref().is_some_and(|s| s.walking());
        let human = app.avatar_panel.is_human(&app.avatar);
        if walking {
            if ui.button("Stehen bleiben").clicked() {
                app.stop_walk();
            }
        } else if ui
            .add_enabled(human, egui::Button::new("Gehen"))
            .on_disabled_hover_text("Gehen geht nur mit einer Menschenfigur")
            .clicked()
            && let Err(e) = app.start_walk()
        {
            app.status = e;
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
        ui.checkbox(&mut app.easy.photo, "Fotorealistisch (Pfadverfolgung)")
            .on_hover_text("Licht wird physikalisch verfolgt: weiche Schatten, Licht zwischen Stoff und Figur, Glanz je Stoffart. Dauert je nach Größe Sekunden bis Minuten.");
        if app.easy.photo {
            ui.horizontal(|ui| {
                ui.label("Licht");
                ui.selectable_value(&mut app.easy.light, 0, "Studio");
                ui.selectable_value(&mut app.easy.light, 1, "Tageslicht");
            });
            ui.add(
                egui::Slider::new(&mut app.easy.noise, 0.01..=0.2)
                    .logarithmic(true)
                    .text("Rauschschwelle"),
            )
            .on_hover_text("Kleiner = weniger Körnung, dauert länger");
        }
        if let Some(job) = &app.easy.photo_job {
            let p = job.progress.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0;
            ui.add(
                egui::ProgressBar::new(p)
                    .show_percentage()
                    .text("Pfadverfolgung"),
            );
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
            if job.handle.is_finished() {
                let job = app.easy.photo_job.take().expect("gerade geprüft");
                app.status = match job.handle.join() {
                    Ok(Ok(saved)) => {
                        format!("{} Foto(s) gespeichert: {}", saved.len(), saved.join(", "))
                    }
                    Ok(Err(e)) => e,
                    Err(_) => "Pfadverfolgung abgebrochen".into(),
                };
            }
        } else if ui
            .add_enabled(app.sim.is_some(), egui::Button::new("Bilder speichern …"))
            .clicked()
        {
            Self::export(app);
        }
        ui.add_space(4.0);
        ui.strong("Video (MP4)");
        ui.add(
            egui::Slider::new(&mut app.easy.video_secs, 2.0..=30.0)
                .suffix(" s")
                .text("Länge"),
        );
        egui::ComboBox::from_label("Bilder je Sekunde")
            .selected_text(app.easy.video_fps.to_string())
            .show_ui(ui, |ui| {
                for f in [24, 30, 60] {
                    ui.selectable_value(&mut app.easy.video_fps, f, f.to_string());
                }
            });
        ui.checkbox(&mut app.easy.video_spin, "Einmal ganz herum (360°)");
        ui.label("Wind und Gehen laufen im Video weiter.");
        if ui
            .add_enabled(app.sim.is_some(), egui::Button::new("Video speichern …"))
            .clicked()
        {
            Self::export_video(app);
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
        if app.easy.photo {
            let cams: Vec<(std::path::PathBuf, gs_render::OrbitCamera)> = views
                .iter()
                .map(|(view, yaw)| {
                    let cam = match yaw {
                        Some(y) => frame_camera(pts(), *y, 0.08, aspect, 0.12),
                        None => app.view3d.camera(),
                    };
                    let file = if views.len() == 1 {
                        path.clone()
                    } else {
                        dir.join(format!("{stem}-{view}.png"))
                    };
                    (file, cam)
                })
                .collect();
            let Some(sim) = app.sim.as_ref() else {
                return;
            };
            let mut avatar = app.avatar.clone();
            if let Some(r) = &sim.refit {
                avatar.positions = r.body().to_vec();
            }
            let lighting = if app.easy.light == 1 {
                gs_render::pathtrace::Lighting::daylight()
            } else {
                gs_render::pathtrace::Lighting::studio()
            };
            let mut project = sim.built_from.clone();
            project.design = app.history.present().design.clone();
            let trims = gs_mesh::build_display_trim_mesh(&sim.built_from, &sim.prep.mesh);
            let pt = gs_render::pathtrace::garment_scene(
                &project,
                &sim.export_mesh(),
                &x,
                app.easy.bake.as_deref(),
                Some(&trims),
                app.show_avatar.then_some(&avatar),
                lighting,
                !app.easy.transparent,
            );
            let settings = gs_render::pathtrace::PtSettings {
                noise_threshold: app.easy.noise,
                transparent: app.easy.transparent,
                ..Default::default()
            };
            let progress = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
            let prog = progress.clone();
            let handle = std::thread::spawn(move || {
                let n = cams.len() as f32;
                let mut saved = Vec::new();
                for (k, (file, cam)) in cams.iter().enumerate() {
                    let img = gs_render::pathtrace::render_with_progress(
                        &pt,
                        cam,
                        [w, h],
                        &settings,
                        |f| {
                            prog.store(
                                ((k as f32 + f) / n * 1000.0) as u32,
                                std::sync::atomic::Ordering::Relaxed,
                            )
                        },
                    );
                    img.to_rgba8(settings.exposure)
                        .save(file)
                        .map_err(|e| format!("Bild nicht gespeichert: {e}"))?;
                    saved.push(file.display().to_string());
                }
                Ok(saved)
            });
            app.easy.photo_job = Some(PhotoJob { progress, handle });
            app.status = "Pfadverfolgung läuft …".into();
            return;
        }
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

impl EasyDesign {
    /// Video in der gewählten Größe: Kamera dreht einmal um die Figur (oder steht still),
    /// laufende Simulation (Wind, Gehen) rechnet zwischen den Bildern weiter.
    fn export_video(app: &mut GarmentApp) {
        let (_, w, h) = SIZES[app.easy.size];
        let name = app.history.present().name.clone();
        let Some(path) = rfd::FileDialog::new()
            .add_filter("MP4-Video", &["mp4"])
            .set_file_name(format!("{name}.mp4"))
            .save_file()
        else {
            return;
        };
        Self::apply(app, EXPORT_PX_PER_MM);
        let Some(sim) = app.sim.as_mut() else {
            return;
        };
        let x = sim.positions();
        let aspect = w as f32 / h as f32;
        let yaw = match app.easy.view {
            1..=4 => Some(VIEWS[app.easy.view - 1].1),
            0 => None,
            _ => Some(0.0),
        };
        let cam = match yaw {
            // ganze Figur im Bild
            Some(y) => frame_camera(
                x.iter()
                    .map(|p| Vec3::new(p[0], p[1], p[2]))
                    .chain(app.avatar.positions.iter().copied()),
                y,
                0.08,
                aspect,
                0.08,
            ),
            None => app.view3d.camera(),
        };
        let fps = app.easy.video_fps.max(1);
        let n = ((app.easy.video_secs * fps as f32).round() as usize).max(1);
        let steps = 60.0 / fps as f32;
        let mut mp4 = match Mp4Video::create(&path, [w, h], fps) {
            Ok(v) => v,
            Err(e) => {
                app.status = format!("Video nicht angelegt: {e}");
                return;
            }
        };
        let opts = RenderOptions { transparent: false };
        let mut owed = 0.0f32;
        for k in 0..n {
            if k > 0 {
                owed += steps;
                while owed >= 1.0 {
                    owed -= 1.0;
                    app.advance_frame();
                }
            }
            let view = if app.easy.video_spin {
                turntable(&cam, k, n)
            } else {
                cam
            };
            let scene = Scene {
                avatar: Some(&app.avatar_gpu),
                prop: app.prop_gpu.as_ref(),
                cloth: app.sim.as_ref().map(|s| &s.cloth),
                trims: app.sim.as_ref().map(|s| &s.trims),
                show_avatar: app.show_avatar,
            };
            let img = app
                .renderer
                .capture_with(&app.ctx, [w, h], &view, &scene, opts);
            if let Err(e) = mp4.push(&img) {
                app.status = format!("Video abgebrochen: {e}");
                return;
            }
        }
        app.status = match mp4.finish() {
            Ok(f) => format!("Video gespeichert: {} ({f} Bilder)", path.display()),
            Err(e) => format!("Video nicht gespeichert: {e}"),
        };
    }
}

/// Vorderster Treffer eines Strahls auf dem Stoff: Projektindex des Teils und Punkt in
/// der 2D-Ruhelage des Teils (mm), aus den Schwerpunktkoordinaten des Dreiecks.
pub fn pick_surface(
    origin: Vec3,
    dir: Vec3,
    pos: &[[f32; 4]],
    mesh: &gs_mesh::GarmentMesh,
) -> Option<(usize, [f64; 2])> {
    let p = |i: u32| {
        let q = pos[i as usize];
        Vec3::new(q[0], q[1], q[2])
    };
    let mut best: Option<(f32, usize, f32, f32)> = None;
    for (t_i, tri) in mesh.triangles.iter().enumerate() {
        if tri.iter().any(|&v| v as usize >= pos.len()) {
            continue;
        }
        // Möller–Trumbore
        let (a, b, c) = (p(tri[0]), p(tri[1]), p(tri[2]));
        let e1 = b - a;
        let e2 = c - a;
        let h = dir.cross(e2);
        let det = e1.dot(h);
        if det.abs() < 1e-12 {
            continue;
        }
        let f = 1.0 / det;
        let s = origin - a;
        let u = f * s.dot(h);
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = s.cross(e1);
        let v = f * dir.dot(q);
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let t = f * e2.dot(q);
        if t > 1e-4 && best.is_none_or(|b| t < b.0) {
            best = Some((t, t_i, u, v));
        }
    }
    let (_, t_i, u, v) = best?;
    let tri = mesh.triangles[t_i];
    let r = |k: usize| mesh.rest2d[tri[k] as usize];
    let (u, v) = (u as f64, v as f64);
    let w = 1.0 - u - v;
    let at = [
        w * r(0)[0] + u * r(1)[0] + v * r(2)[0],
        w * r(0)[1] + u * r(1)[1] + v * r(2)[1],
    ];
    Some((mesh.piece_of[tri[0] as usize] as usize, at))
}

impl EasyDesign {
    /// Oberstes Motiv auf Teil `piece_id` an der Stelle `at` (mm): Kennung und Abstand
    /// der Motivmitte zum Punkt.
    pub fn print_at(
        &self,
        design: &Design,
        piece_id: &str,
        at: [f64; 2],
    ) -> Option<(String, [f64; 2])> {
        design
            .prints
            .iter()
            .rev()
            .filter(|p| p.piece_id == piece_id)
            .find(|p| {
                let aspect = self
                    .images
                    .get(&p.image)
                    .map_or(1.0, |i| i.height() as f64 / i.width().max(1) as f64);
                let t = p.uv(at, aspect);
                (0.0..=1.0).contains(&t[0]) && (0.0..=1.0).contains(&t[1])
            })
            .map(|p| (p.id.clone(), [p.center[0] - at[0], p.center[1] - at[1]]))
    }

    pub fn select(&mut self, id: Option<String>) {
        self.selected = id;
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strahl_trifft_teil_an_der_richtigen_stelle() {
        let mut p = gs_model::presets::empty_project();
        p.pieces.push(gs_model::presets::rectangle_piece(
            "t", "Tuch", 400.0, 400.0, 0.0, 0.0,
        ));
        let mesh = gs_mesh::build_garment_mesh(&p);
        // Teil flach in z = 0, 1 mm = 1 mm
        let pos: Vec<[f32; 4]> = mesh
            .rest2d
            .iter()
            .map(|q| [(q[0] / 1000.0) as f32, (q[1] / 1000.0) as f32, 0.0, 1.0])
            .collect();
        let b = gs_model::geometry::bounds(&mesh.rest2d);
        let want = [b.min_x + 120.0, b.min_y + 250.0];
        let o = Vec3::new((want[0] / 1000.0) as f32, (want[1] / 1000.0) as f32, 1.0);
        let (piece, at) = pick_surface(o, Vec3::NEG_Z, &pos, &mesh).expect("Treffer");
        assert_eq!(piece, 0);
        assert!(
            (at[0] - want[0]).abs() < 0.5 && (at[1] - want[1]).abs() < 0.5,
            "{at:?}"
        );
        assert!(pick_surface(o, Vec3::Z, &pos, &mesh).is_none());
    }
}
