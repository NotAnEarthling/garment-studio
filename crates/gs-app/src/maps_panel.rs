//! Auswertungskarten in der 3D-Ansicht: Dehnung, Spannung, Passform und Druck.
//!
//! Die Karten werden aus dem laufenden Simulationsstand berechnet (etwa sechsmal je
//! Sekunde, solange die Simulation läuft) und als Farben auf Stoff oder Figur gelegt.

use crate::app::GarmentApp;
use egui::{Color32, Rect};
use gs_sim::maps::{
    DIRECTIONS, Evaluation, FitSummary, MAP_COLORS, MapKind, MapSettings, MapStyle,
    body_pressure_colors, cloth_colors, evaluate, pressure_on_body, vertex_colors,
};

/// Bilder zwischen zwei Auswertungen bei laufender Simulation.
const EVERY_FRAMES: u64 = 10;

/// Farbe des durchscheinenden Stoffs bei der Druckkarte.
const GHOST_COLOR: [u8; 3] = [236, 236, 234];

/// Umkreis, in dem der Druck vom Stoff auf die Figur übertragen wird (m).
const BODY_RADIUS: f32 = 0.015;

#[derive(Default)]
pub struct FitMaps {
    pub settings: MapSettings,
    /// Einstellungsfenster offen?
    pub open: bool,
    pub eval: Option<Evaluation>,
    pub fit: Option<FitSummary>,
    /// Stand, aus dem die Farben stammen: Bild, Simulation, Figur, simulierte Zeit
    stamp: Option<(u64, usize, usize, f32)>,
    applied: Option<MapSettings>,
    /// Farben je Stoffpunkt für die Schnittansicht, mit Kennung der Simulation
    pub pattern_colors: Option<(usize, Vec<[u8; 3]>)>,
    /// Zuletzt per Strg+Klick abgefragter Wert
    pub probe: Option<String>,
}

impl FitMaps {
    pub fn active(&self) -> bool {
        self.settings.kind != MapKind::None
    }

    /// Stoff durchscheinend und ohne Zubehör (Druck liegt auf der Figur)?
    pub fn hide_cloth(&self) -> bool {
        self.settings.kind == MapKind::Pressure
    }

    /// Farben beim nächsten Bild neu setzen (etwa nachdem ein Bild für die
    /// Fernsteuerung eigene Farben benutzt hat).
    pub fn invalidate(&mut self) {
        self.applied = None;
        self.stamp = None;
    }

    pub fn select(&mut self, kind: MapKind) {
        self.settings.kind = if self.settings.kind == kind {
            MapKind::None
        } else {
            kind
        };
        self.open |= self.active();
        self.probe = None;
    }

    /// Nach jedem Bild: Karten neu berechnen und Farben setzen, wenn nötig.
    pub fn update(app: &mut GarmentApp) {
        let s = app.maps.settings;
        let figure = app.avatar_gpu.base_colors().as_ptr() as usize;
        let Some(sim) = app.sim.as_mut() else {
            app.maps.eval = None;
            app.maps.fit = None;
            app.maps.stamp = None;
            return;
        };
        if s.kind == MapKind::None {
            if app.maps.applied.is_some_and(|a| a.kind != MapKind::None) {
                sim.cloth.set_colors(&app.ctx.queue, None);
                sim.cloth.set_ghost(false);
                sim.cloth.set_overlay(&app.ctx.queue, None);
                app.avatar_gpu.set_colors(&app.ctx.queue, None);
                app.avatar_gpu.show_overlay(&app.ctx.queue, true);
            }
            app.maps.pattern_colors = None;
            app.maps.applied = Some(s);
            app.maps.stamp = None;
            return;
        }
        let frames = sim.frames;
        let time = sim.time();
        // Kennung der Simulation (neu aufgebaut = neuer Puffer)
        let count = sim.prep.setup.particles.as_ptr() as usize;
        let fresh = match app.maps.stamp {
            Some((f, c, fig, t)) => {
                c == count
                    && fig == figure
                    && t == time
                    && (f == frames || (sim.running && frames - f < EVERY_FRAMES))
            }
            None => false,
        };
        if fresh && app.maps.applied == Some(s) {
            return;
        }
        if !fresh || app.maps.eval.is_none() {
            let x = sim.positions();
            let gravity = sim.built_from.sim.gravity as f32;
            let ev = evaluate(&sim.prep.setup, &x, &app.sdf, gravity);
            app.maps.fit = Some(ev.fit(&sim.prep.setup, &s.fit));
            app.maps.eval = Some(ev);
            app.maps.stamp = Some((frames, count, figure, time));
        } else if app.maps.applied.is_some_and(|a| a.fit != s.fit)
            && let Some(ev) = &app.maps.eval
        {
            app.maps.fit = Some(ev.fit(&sim.prep.setup, &s.fit));
        }
        let ev = app.maps.eval.as_ref().unwrap();
        app.maps.pattern_colors =
            vertex_colors(&sim.prep.setup, ev, app.maps.fit.as_ref(), &s).map(|c| (count, c));
        match cloth_colors(&sim.prep.setup, ev, app.maps.fit.as_ref(), &s) {
            Some(c) => {
                let style = match s.style {
                    MapStyle::Surface => 0,
                    MapStyle::Mesh => 1,
                    MapStyle::Points => 2,
                };
                if style == 0 {
                    sim.cloth.set_colors(&app.ctx.queue, Some(&c));
                    sim.cloth.set_overlay(&app.ctx.queue, None);
                } else {
                    let n = sim.prep.setup.count;
                    sim.cloth
                        .set_colors(&app.ctx.queue, Some(&vec![GHOST_COLOR; n]));
                    sim.cloth.set_overlay(&app.ctx.queue, Some((&c, style)));
                }
                sim.cloth.set_ghost(false);
                app.avatar_gpu.set_colors(&app.ctx.queue, None);
                app.avatar_gpu.show_overlay(&app.ctx.queue, true);
            }
            None => {
                let x = sim.positions();
                let body = match &sim.refit {
                    Some(r) => r.body().to_vec(),
                    None => app.avatar.positions.clone(),
                };
                let p = pressure_on_body(&body, &x, ev, BODY_RADIUS);
                let c = body_pressure_colors(
                    app.avatar_gpu.base_colors(),
                    app.avatar.overlay.as_deref(),
                    &p,
                    s.pressure_max,
                );
                app.avatar_gpu.set_colors(&app.ctx.queue, Some(&c));
                app.avatar_gpu.show_overlay(&app.ctx.queue, false);
                let n = sim.prep.setup.count;
                sim.cloth
                    .set_colors(&app.ctx.queue, Some(&vec![GHOST_COLOR; n]));
                sim.cloth.set_overlay(&app.ctx.queue, None);
                sim.cloth.set_ghost(true);
            }
        }
        app.maps.applied = Some(s);
    }

    /// Wert am Stoffpunkt `v` als Text (Strg+Klick).
    pub fn probe_text(&self, app_sim: &gs_sim::SimSetup, v: usize) -> Option<String> {
        let ev = self.eval.as_ref()?;
        let tris: Vec<usize> = app_sim
            .triangles
            .iter()
            .enumerate()
            .filter(|(_, t)| t.contains(&(v as u32)))
            .map(|(i, _)| i)
            .collect();
        let mean = |f: &dyn Fn(usize) -> f32| {
            tris.iter().map(|&t| f(t)).sum::<f32>() / tris.len().max(1) as f32
        };
        Some(match self.settings.kind {
            MapKind::Strain => {
                let parts: Vec<String> = (0..4)
                    .map(|k| {
                        format!(
                            "{} {:.1} %",
                            DIRECTIONS[k],
                            mean(&|t| ev.strain[t][k]) * 100.0
                        )
                    })
                    .collect();
                format!("Dehnung: {}", parts.join(" · "))
            }
            MapKind::Stress => format!("Spannung: {:.1} kPa", mean(&|t| ev.stress[t])),
            MapKind::Pressure | MapKind::Fit => format!(
                "Druck: {:.2} kPa · Spannung {:.1} kPa{}",
                ev.pressure[v],
                mean(&|t| ev.stress[t]),
                if ev.contact[v] {
                    ""
                } else {
                    " · liegt nicht an"
                }
            ),
            MapKind::None => return None,
        })
    }

    /// Fenster mit den Einstellungen der gewählten Karte.
    pub fn window(app: &mut GarmentApp, ctx: &egui::Context) {
        let mut open = app.maps.open;
        egui::Window::new("Auswertungskarten")
            .open(&mut open)
            .resizable(false)
            .default_width(280.0)
            .show(ctx, |ui| {
                let s = &mut app.maps.settings;
                ui.horizontal_wrapped(|ui| {
                    for (k, label) in KINDS {
                        ui.selectable_value(&mut s.kind, k, label);
                    }
                });
                ui.separator();
                match s.kind {
                    MapKind::Strain => {
                        ui.horizontal(|ui| {
                            ui.label("Skala:");
                            ui.selectable_value(&mut s.strain_per_fabric, false, "für alle");
                            ui.selectable_value(&mut s.strain_per_fabric, true, "je Stoff");
                        });
                        ui.add_enabled_ui(!s.strain_per_fabric, |ui| {
                            let mut pct = s.strain_range * 100.0;
                            ui.add(
                                egui::Slider::new(&mut pct, 101.0..=200.0)
                                    .text("Obergrenze")
                                    .suffix(" %"),
                            );
                            s.strain_range = pct / 100.0;
                        });
                        if s.strain_per_fabric {
                            ui.weak("Obergrenze je Stoff: 100 % plus doppelte Dehngrenze");
                        }
                        ui.horizontal(|ui| {
                            ui.label("Darstellung:");
                            ui.selectable_value(&mut s.stepped, false, "fließend");
                            ui.selectable_value(&mut s.stepped, true, "Stufen");
                        });
                        ui.label("Richtungen:");
                        ui.horizontal_wrapped(|ui| {
                            for (k, name) in DIRECTIONS.iter().enumerate() {
                                ui.checkbox(&mut s.directions[k], *name);
                            }
                        });
                    }
                    MapKind::Stress => {
                        ui.add(
                            egui::Slider::new(&mut s.stress_max, 5.0..=500.0)
                                .logarithmic(true)
                                .text("Obergrenze")
                                .suffix(" kPa"),
                        );
                        ui.horizontal(|ui| {
                            ui.label("Darstellung:");
                            ui.selectable_value(&mut s.stepped, false, "fließend");
                            ui.selectable_value(&mut s.stepped, true, "Stufen");
                        });
                    }
                    MapKind::Pressure => {
                        ui.add(
                            egui::Slider::new(&mut s.pressure_max, 0.5..=20.0)
                                .logarithmic(true)
                                .text("Obergrenze")
                                .suffix(" kPa"),
                        );
                        ui.weak("Der Stoff ist durchscheinend, die Figur zeigt den Druck.");
                    }
                    MapKind::Fit => {
                        ui.label("Eng ab");
                        ui.add(
                            egui::Slider::new(&mut s.fit.tight_pressure, 0.5..=10.0)
                                .text("Druck")
                                .suffix(" kPa"),
                        );
                        ui.add(
                            egui::Slider::new(&mut s.fit.tight_stress, 5.0..=200.0)
                                .text("Spannung")
                                .suffix(" kPa"),
                        );
                        ui.label("Nicht tragbar ab");
                        ui.add(
                            egui::Slider::new(&mut s.fit.cant_pressure, 0.5..=20.0)
                                .text("Druck")
                                .suffix(" kPa"),
                        );
                        ui.add(
                            egui::Slider::new(&mut s.fit.cant_stress, 5.0..=300.0)
                                .text("Spannung")
                                .suffix(" kPa"),
                        );
                        s.fit.cant_pressure = s.fit.cant_pressure.max(s.fit.tight_pressure);
                        s.fit.cant_stress = s.fit.cant_stress.max(s.fit.tight_stress);
                        ui.weak("Bewertet nur Stellen, an denen der Stoff an der Figur anliegt.");
                    }
                    MapKind::None => {
                        ui.weak("Keine Karte gewählt.");
                    }
                }
                if matches!(s.kind, MapKind::Strain | MapKind::Stress | MapKind::Fit) {
                    ui.horizontal(|ui| {
                        ui.label("Auf dem Stoff:");
                        ui.selectable_value(&mut s.style, MapStyle::Surface, "Fläche");
                        ui.selectable_value(&mut s.style, MapStyle::Mesh, "Netz");
                        ui.selectable_value(&mut s.style, MapStyle::Points, "Punkte");
                    });
                }
                ui.weak("Die Schnittansicht zeigt die Karte auf den Teilen.");
                ui.separator();
                ui.weak(
                    "Klick (Auswahl) oder Strg+Klick auf den Stoff zeigt den Wert an der Stelle.",
                );
                if let Some(p) = &app.maps.probe {
                    ui.label(p);
                }
            });
        app.maps.open = open;
    }

    /// Legende oben rechts in der 3D-Ansicht.
    pub fn legend(&self, painter: &egui::Painter, rect: Rect) {
        let s = &self.settings;
        let font = egui::FontId::proportional(11.0);
        let ink = Color32::from_gray(30);
        let (title, lo, hi, unit): (&str, f32, f32, &str) = match s.kind {
            MapKind::None => return,
            MapKind::Fit => {
                let Some(f) = &self.fit else { return };
                let rows = [
                    (
                        "Nicht tragbar",
                        f.cant_share,
                        f.cant_spots,
                        Color32::from_rgb(225, 25, 30),
                    ),
                    (
                        "Eng",
                        f.tight_share,
                        f.tight_spots,
                        Color32::from_rgb(245, 215, 30),
                    ),
                ];
                let x = rect.right() - 210.0;
                let mut y = rect.top() + 12.0;
                painter.rect_filled(
                    Rect::from_min_size(egui::pos2(x - 8.0, y - 6.0), egui::vec2(206.0, 46.0)),
                    4.0,
                    Color32::from_white_alpha(200),
                );
                for (name, share, spots, col) in rows {
                    painter.text(
                        egui::pos2(x, y),
                        egui::Align2::LEFT_TOP,
                        format!("{name}  {:.1} %  {spots} Stellen", share * 100.0),
                        font.clone(),
                        ink,
                    );
                    painter.rect_filled(
                        Rect::from_min_size(egui::pos2(x + 176.0, y), egui::vec2(14.0, 14.0)),
                        2.0,
                        col,
                    );
                    y += 18.0;
                }
                return;
            }
            MapKind::Strain => {
                let top = if s.strain_per_fabric {
                    f32::NAN
                } else {
                    s.strain_range * 100.0
                };
                ("Dehnung", 100.0, top, "%")
            }
            MapKind::Stress => ("Spannung", 0.0, s.stress_max, "kPa"),
            MapKind::Pressure => ("Druck", 0.0, s.pressure_max, "kPa"),
        };
        let steps = MAP_COLORS.len();
        let (w, h) = (16.0, 18.0);
        let x = rect.right() - 90.0;
        let y0 = rect.top() + 30.0;
        painter.rect_filled(
            Rect::from_min_size(
                egui::pos2(x - 10.0, rect.top() + 8.0),
                egui::vec2(86.0, 30.0 + h * steps as f32),
            ),
            4.0,
            Color32::from_white_alpha(200),
        );
        painter.text(
            egui::pos2(x, rect.top() + 12.0),
            egui::Align2::LEFT_TOP,
            format!("{title} ({unit})"),
            font.clone(),
            ink,
        );
        for k in 0..steps {
            let c = MAP_COLORS[steps - 1 - k];
            let y = y0 + k as f32 * h;
            painter.rect_filled(
                Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h)),
                0.0,
                Color32::from_rgb(c[0], c[1], c[2]),
            );
            let v = hi - (hi - lo) * k as f32 / steps as f32;
            let label = if v.is_finite() {
                format!("{v:.1}")
            } else if k == 0 {
                "je Stoff".into()
            } else {
                String::new()
            };
            painter.text(
                egui::pos2(x + w + 6.0, y),
                egui::Align2::LEFT_CENTER,
                label,
                font.clone(),
                ink,
            );
        }
        painter.text(
            egui::pos2(x + w + 6.0, y0 + steps as f32 * h),
            egui::Align2::LEFT_CENTER,
            format!("{lo:.1}"),
            font,
            ink,
        );
    }
}

pub const KINDS: [(MapKind, &str); 5] = [
    (MapKind::None, "Aus"),
    (MapKind::Strain, "Dehnung"),
    (MapKind::Stress, "Spannung"),
    (MapKind::Fit, "Passform"),
    (MapKind::Pressure, "Druck"),
];
