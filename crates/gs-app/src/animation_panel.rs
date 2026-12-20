//! Animations-Editor: Haltungen der Figur zu Zeitpunkten (Schlüssel). Beim Abspielen drehen
//! die Gelenke zwischen den Schlüsseln, der Stoff folgt durch Kollision und Trägheit.

use crate::app::GarmentApp;
use gs_avatar::human::Pose;
use gs_model::{ANIMATION_POSES, AnimationKey, Command};

/// Haltung zum Namen aus [`ANIMATION_POSES`].
pub fn pose_by_id(id: &str) -> Option<Pose> {
    Some(match id {
        "APose" => Pose::APose,
        "TPose" => Pose::TPose,
        "Relaxed" => Pose::Relaxed,
        "Walking" => Pose::Walking,
        "HandsOnHips" => Pose::HandsOnHips,
        _ => return None,
    })
}

fn label(id: &str) -> &str {
    ANIMATION_POSES
        .iter()
        .find(|(i, _)| *i == id)
        .map_or(id, |(_, l)| l)
}

impl GarmentApp {
    pub fn animation_window(&mut self, ctx: &egui::Context) {
        let mut open = self.animation_open;
        if !open {
            return;
        }
        let mut keys = self.history.present().animation.clone();
        let before = keys.clone();
        let mut play = false;
        let mut stop = false;
        let moving = self
            .sim
            .as_ref()
            .is_some_and(|s| s.animating() || s.walking());
        egui::Window::new("Animation")
            .open(&mut open)
            .default_width(360.0)
            .show(ctx, |ui| {
                ui.label("Haltungen der Figur zu Zeitpunkten. Dazwischen drehen die Gelenke gleichmäßig an und ab; der Stoff folgt von selbst.");
                ui.separator();
                let mut remove = None;
                egui::Grid::new("animation_keys").striped(true).show(ui, |ui| {
                    ui.strong("Zeit");
                    ui.strong("Haltung");
                    ui.end_row();
                    for (i, k) in keys.iter_mut().enumerate() {
                        ui.add(
                            egui::DragValue::new(&mut k.time)
                                .range(0.0..=120.0)
                                .speed(0.05)
                                .fixed_decimals(2)
                                .suffix(" s"),
                        );
                        egui::ComboBox::from_id_salt(("anim_pose", i))
                            .selected_text(label(&k.pose).to_string())
                            .show_ui(ui, |ui| {
                                for (id, l) in ANIMATION_POSES {
                                    ui.selectable_value(&mut k.pose, id.to_string(), l);
                                }
                            });
                        if ui.small_button("Entfernen").clicked() {
                            remove = Some(i);
                        }
                        ui.end_row();
                    }
                });
                if let Some(i) = remove {
                    keys.remove(i);
                }
                if ui.button("Schlüssel hinzufügen").clicked() {
                    let t = keys.last().map_or(0.0, |k| k.time + 1.0);
                    let pose = if keys.is_empty() { "APose" } else { "HandsOnHips" };
                    keys.push(AnimationKey {
                        time: t,
                        pose: pose.into(),
                    });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(keys.len() >= 2, egui::Button::new("Abspielen"))
                        .clicked()
                    {
                        play = true;
                    }
                    if ui.add_enabled(moving, egui::Button::new("Beenden")).clicked() {
                        stop = true;
                    }
                });
                if let Some(d) = keys.last().map(|k| k.time - keys[0].time) {
                    ui.weak(format!("Dauer {d:.2} s. Als Video: Easy-Design › Video speichern, solange die Animation läuft."));
                }
            });
        self.animation_open = open;
        if keys != before {
            // Zeiten sortiert halten, sonst lehnt der Befehl ab
            let mut sorted = keys.clone();
            sorted.sort_by(|a, b| a.time.total_cmp(&b.time));
            if !self.run(Command::SetAnimation(sorted)) {
                // Ablehnung (z. B. gleiche Zeiten) steht in der Statuszeile
            }
        }
        if stop {
            self.stop_walk();
        }
        if play && let Err(e) = self.start_animation() {
            self.status = e;
        }
    }
}
