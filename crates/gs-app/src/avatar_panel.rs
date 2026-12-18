//! Fenster „Avatar“: Menschenfigur wählen und anpassen (Grundfigur, Körperbau, Maße in cm,
//! Pose, Haut- und Augenfarbe). Einstellungen lassen sich als `.gsavatar.json` speichern.

use gs_avatar::AvatarData;
use gs_avatar::human::{
    Figure, HAIR_TONES, Human, HumanParams, Measure, Pose, SKIN_TONES, SizeSystem, build_human,
};
use gs_avatar::props::{Prop, prop_for};

pub struct AvatarPanel {
    pub open: bool,
    /// Einstellungen im Fenster (können der gebauten Figur vorauslaufen)
    params: HumanParams,
    human: Human,
    message: String,
    /// gewähltes Größensystem (`None`: nach Körperbau)
    sizes: Option<SizeSystem>,
    /// Stuhl bzw. Fahrrad zur Pose als Kollisionskörper (Fenster und gebauter Stand)
    with_prop: bool,
    built_with_prop: bool,
}

impl AvatarPanel {
    pub fn new() -> Self {
        let params = HumanParams::preset(Figure::Woman);
        let human = build_human(&params);
        Self {
            open: false,
            params,
            human,
            message: String::new(),
            sizes: None,
            with_prop: true,
            built_with_prop: true,
        }
    }

    /// Requisit zur aktuellen Pose (Stuhl, Fahrrad), wenn eingeschaltet.
    pub fn prop(&self) -> Option<Prop> {
        if self.built_with_prop {
            prop_for(&self.human)
        } else {
            None
        }
    }

    /// Stellt die Figur auf eine Konfektionsgröße (Name wie „42“) ihres
    /// Größensystems; liefert die neue Figur, wenn sie sich ändert.
    pub fn dress_size(&mut self, name: &str) -> Option<(AvatarData, Option<Prop>)> {
        let size: u32 = name.trim().parse().ok()?;
        let system = self
            .sizes
            .unwrap_or_else(|| SizeSystem::for_body(self.params.gender, self.params.age));
        let m = system.measures(size)?;
        self.params.measurements.extend(m);
        if self.params == self.human.params {
            return None;
        }
        if self.human.needs_refit(&self.params) {
            self.human = build_human(&self.params);
        } else {
            self.human.repose(&self.params);
        }
        self.built_with_prop = self.with_prop;
        Some((self.human.avatar.clone(), self.prop()))
    }

    /// Dieselbe Figur in der A-Pose, wenn `avatar` die Figur dieses Fensters in einer Haltung
    /// ist, in der sich Teile nicht sauber anlegen lassen (Sitzen, Radfahren).
    pub fn dressing_for(&self, avatar: &AvatarData) -> Option<AvatarData> {
        if !matches!(self.human.params.pose, Pose::Sitting | Pose::Cycling)
            || avatar.positions != self.human.avatar.positions
        {
            return None;
        }
        let mut dress = self.human.clone();
        let mut params = self.human.params.clone();
        params.pose = Pose::APose;
        dress.repose(&params);
        Some(dress.avatar)
    }

    /// Gehzyklus der Figur dieses Fensters, wenn `avatar` sie ist.
    pub fn walk_cycle(&self, avatar: &AvatarData, phases: usize) -> Option<Vec<Vec<glam::Vec3>>> {
        (avatar.positions == self.human.avatar.positions).then(|| self.human.walk_cycle(phases))
    }

    /// Körperformen einer Animation (siehe [`gs_avatar::human::Human::animation_bodies`]).
    pub fn animation_bodies(
        &self,
        avatar: &AvatarData,
        keys: &[(f32, gs_avatar::human::Pose)],
        dt: f32,
    ) -> Option<Vec<Vec<glam::Vec3>>> {
        (avatar.positions == self.human.avatar.positions)
            .then(|| self.human.animation_bodies(keys, dt))
    }

    /// Länge eines Doppelschritts (m) der Figur dieses Fensters.
    pub fn walk_stride(&self) -> f32 {
        self.human.walk_stride()
    }

    /// Einstellungen der gebauten Figur.
    pub fn params(&self) -> &HumanParams {
        &self.human.params
    }

    /// Ist `avatar` eine Menschenfigur (dasselbe Netz wie die Figur dieses Fensters)?
    pub fn is_human(&self, avatar: &AvatarData) -> bool {
        avatar.indices == self.human.avatar.indices
    }

    /// Übernimmt Einstellungen von außen (Fernsteuerung) und liefert die neue Figur.
    pub fn apply_params(
        &mut self,
        params: HumanParams,
        with_prop: bool,
    ) -> (AvatarData, Option<Prop>) {
        if self.human.needs_refit(&params) {
            self.human = build_human(&params);
        } else {
            self.human.repose(&params);
        }
        self.params = params;
        self.with_prop = with_prop;
        self.built_with_prop = with_prop;
        (self.human.avatar.clone(), self.prop())
    }

    /// Die aktuelle Figur.
    pub fn avatar(&self) -> AvatarData {
        self.human.avatar.clone()
    }

    /// Zeigt das Fenster; liefert eine neue Figur samt Requisit, wenn sie sich geändert hat.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<(AvatarData, Option<Prop>)> {
        if !self.open {
            return None;
        }
        let mut open = self.open;
        egui::Window::new("Avatar")
            .open(&mut open)
            .default_width(330.0)
            .resizable(true)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(640.0)
                    .show(ui, |ui| self.contents(ui));
            });
        self.open = open;
        // Neu bauen erst, wenn kein Regler mehr gezogen wird
        if self.params != self.human.params && !ctx.egui_is_using_pointer() {
            if self.human.needs_refit(&self.params) {
                self.human = build_human(&self.params);
            } else {
                self.human.repose(&self.params);
            }
            self.built_with_prop = self.with_prop;
            return Some((self.human.avatar.clone(), self.prop()));
        }
        if self.with_prop != self.built_with_prop {
            self.built_with_prop = self.with_prop;
            return Some((self.human.avatar.clone(), self.prop()));
        }
        None
    }

    fn contents(&mut self, ui: &mut egui::Ui) {
        let p = &mut self.params;
        ui.horizontal(|ui| {
            ui.label("Grundfigur");
            egui::ComboBox::from_id_salt("grundfigur")
                .selected_text(&p.name)
                .show_ui(ui, |ui| {
                    for f in Figure::ALL {
                        if ui
                            .selectable_label(p.name == f.label(), f.label())
                            .clicked()
                        {
                            let keep = (
                                p.pose,
                                p.skin_rgb,
                                p.eye_rgb,
                                p.hair_rgb,
                                p.hair,
                                p.underwear,
                            );
                            *p = HumanParams::preset(f);
                            (
                                p.pose,
                                p.skin_rgb,
                                p.eye_rgb,
                                p.hair_rgb,
                                p.hair,
                                p.underwear,
                            ) = keep;
                        }
                    }
                });
        });
        // Konfektionsgröße: setzt Brust, Taille und Hüfte (bei Kindern auch die Größe)
        let system = self
            .sizes
            .unwrap_or_else(|| SizeSystem::for_body(p.gender, p.age));
        let current = system.nearest(&self.human.measured);
        ui.horizontal(|ui| {
            ui.label("Größe");
            egui::ComboBox::from_id_salt("groessensystem")
                .width(70.0)
                .selected_text(system.label())
                .show_ui(ui, |ui| {
                    for s in SizeSystem::ALL {
                        if ui.selectable_label(system == s, s.label()).clicked() {
                            self.sizes = Some(s);
                        }
                    }
                });
            egui::ComboBox::from_id_salt("groesse")
                .width(60.0)
                .selected_text(format!("{current}"))
                .show_ui(ui, |ui| {
                    for r in system.table() {
                        let text =
                            format!("{}  ({:.0}/{:.0}/{:.0})", r.size, r.bust, r.waist, r.hips);
                        if ui.selectable_label(r.size == current, text).clicked()
                            && let Some(m) = system.measures(r.size)
                        {
                            p.measurements.extend(m);
                        }
                    }
                })
                .response
                .on_hover_text(
                    "Konfektionsgröße (Brust/Taille/Hüfte in cm, Richtwerte nach gängigen \
                     deutschen Größentabellen). Angezeigt wird die Größe, die der Figur am \
                     nächsten kommt.",
                );
        });
        ui.horizontal(|ui| {
            ui.label("Pose");
            egui::ComboBox::from_id_salt("pose")
                .selected_text(p.pose.label())
                .show_ui(ui, |ui| {
                    for pose in Pose::ALL {
                        ui.selectable_value(&mut p.pose, pose, pose.label());
                    }
                });
        });
        if matches!(p.pose, Pose::Sitting | Pose::Cycling) {
            let what = if p.pose == Pose::Sitting {
                "Stuhl"
            } else {
                "Fahrrad"
            };
            ui.checkbox(&mut self.with_prop, format!("{what} als Kollisionskörper"))
                .on_hover_text(
                    "Der Stoff liegt auf Sitzfläche bzw. Sattel auf und stößt an Lenker, \
                     Rahmen und Pedalen an. Beim Wechsel in die Pose hebt sich das Requisit \
                     von unten in seine Lage.",
                );
        }

        ui.separator();
        ui.heading("Körperbau");
        ui.add(egui::Slider::new(&mut p.gender, 0.0..=1.0).text("weiblich – männlich"));
        ui.add(
            egui::Slider::new(&mut p.age, 11.0..=90.0)
                .text("Alter (Jahre)")
                .integer(),
        );
        ui.add(egui::Slider::new(&mut p.muscle, 0.0..=1.0).text("Muskeln"));
        ui.add(egui::Slider::new(&mut p.weight, 0.0..=1.0).text("Körperfett"));
        if p.gender < 0.99 {
            ui.add(egui::Slider::new(&mut p.cup, 0.0..=1.0).text("Brustvolumen"));
            ui.add(egui::Slider::new(&mut p.firmness, 0.0..=1.0).text("Brustfestigkeit"));
            ui.add(egui::Slider::new(&mut p.breast_round, 0.0..=1.0).text("Brust flacher"))
                .on_hover_text("flacher und breiter auslaufend");
            ui.add(egui::Slider::new(&mut p.breast_teardrop, 0.0..=1.0).text("Brust Tropfenform"))
                .on_hover_text("Volumen nach unten verlagert (birnenförmig)");
        }

        ui.separator();
        ui.heading("Maße (cm)");
        ui.label(
            egui::RichText::new(
                "Ein Maß festlegen: Regler ziehen. × gibt es wieder frei, dann folgt es dem Körperbau.",
            )
            .small(),
        );
        egui::Grid::new("masse")
            .num_columns(3)
            .striped(true)
            .show(ui, |ui| {
                for m in Measure::ALL {
                    let measured = self.human.measured.get(&m).copied().unwrap_or(0.0);
                    let fixed = p.measurements.get(&m).copied();
                    ui.label(m.label());
                    let mut v = fixed.unwrap_or(measured);
                    let (lo, hi) = m.range_cm();
                    let r = ui.add(
                        egui::Slider::new(&mut v, lo..=hi)
                            .step_by(0.5)
                            .suffix(" cm"),
                    );
                    if r.changed() {
                        p.measurements.insert(m, v);
                    }
                    if fixed.is_some() {
                        let off = measured - v;
                        let tip = if off.abs() >= 0.3 {
                            format!("festgelegt; erreicht {measured:.1} cm (Grenze der Form)")
                        } else {
                            "festgelegt".to_string()
                        };
                        if ui
                            .small_button("×")
                            .on_hover_text(format!("{tip}; klicken gibt es frei"))
                            .clicked()
                        {
                            p.measurements.remove(&m);
                        }
                    } else {
                        ui.weak("frei").on_hover_text("folgt dem Körperbau");
                    }
                    ui.end_row();
                }
            });

        ui.separator();
        ui.heading("Aussehen");
        ui.horizontal_wrapped(|ui| {
            ui.label("Haut");
            swatches(ui, &SKIN_TONES, &mut p.skin_rgb);
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut p.hair, "Haar");
            swatches(ui, &HAIR_TONES, &mut p.hair_rgb);
        });
        ui.horizontal(|ui| {
            ui.label("Augen");
            ui.color_edit_button_srgb(&mut p.eye_rgb);
            ui.checkbox(&mut p.underwear, "Unterwäsche");
        });

        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Speichern …").clicked() {
                self.message = save(&self.params);
            }
            if ui.button("Laden …").clicked() {
                match load() {
                    Some(Ok(loaded)) => self.params = loaded,
                    Some(Err(e)) => self.message = e,
                    None => {}
                }
            }
        });
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        if let Some(sk) = &self.human.avatar.skin {
            ui.label(
                egui::RichText::new(format!(
                    "{} Punkte, {} Knochen (MPFB-Skelett)",
                    self.human.avatar.positions.len(),
                    sk.bones.len()
                ))
                .small(),
            );
        }
    }
}

fn save(p: &HumanParams) -> String {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("Garment-Studio-Avatar", &["json"])
        .set_file_name(format!("{}.gsavatar.json", p.name))
        .save_file()
    else {
        return String::new();
    };
    match serde_json::to_string_pretty(p)
        .map_err(|e| e.to_string())
        .and_then(|s| std::fs::write(&path, s).map_err(|e| e.to_string()))
    {
        Ok(()) => format!("Gespeichert: {}", path.display()),
        Err(e) => format!("Speichern fehlgeschlagen: {e}"),
    }
}

fn load() -> Option<Result<HumanParams, String>> {
    let path = rfd::FileDialog::new()
        .add_filter("Garment-Studio-Avatar", &["json"])
        .pick_file()?;
    Some(
        std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|s| serde_json::from_str(&s).map_err(|e| format!("Avatar-Datei: {e}"))),
    )
}

/// Farbfelder zum Anklicken und ein Farbwähler für eigene Farben.
fn swatches(ui: &mut egui::Ui, tones: &[(&str, [u8; 3])], value: &mut [u8; 3]) {
    for &(name, rgb) in tones {
        let c = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
        ui.painter().rect_filled(rect, 4.0, c);
        if *value == rgb {
            ui.painter().rect_stroke(
                rect,
                4.0,
                egui::Stroke::new(2.0, ui.visuals().strong_text_color()),
                egui::StrokeKind::Outside,
            );
        }
        if resp.on_hover_text(name).clicked() {
            *value = rgb;
        }
    }
    ui.color_edit_button_srgb(value);
}
