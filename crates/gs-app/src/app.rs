use crate::avatar_panel::AvatarPanel;
use crate::pattern_view::{PatternView, side_label};
use crate::sim::{Advanced, Backend, Simulation, structure_key};
use crate::view3d::View3d;
use gs_avatar::props::{Prop, scene_sdf};
use gs_avatar::{AvatarData, Sdf, build_mannequin};
use gs_export::{ExportOptions, export_garment_glb};
use gs_model::presets::{
    elastic_skirt_project, empty_project, gathered_skirt_project, hoodie_project, jacket_project,
    rectangle_piece, shirt_project, skirt_project, skirt_zipper_project, trousers_project,
    tshirt_graded, tshirt_project,
};
use gs_model::{
    AvatarSource, Command, Fabric, History, PieceState, PlacementSlot, Project, SeamDirection,
    parse_project, serialize_project,
};
use gs_render::{AvatarGpu, Renderer, piece_color};
use gs_sim::GpuContext;
use gs_sim::refit::RefitPlan;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Draw,
    Rect,
    Ellipse,
    Curve,
    Dart,
    Measure,
    Seam,
    Line,
    Shape,
    Grab,
    Pin,
    Topstitch,
    Button,
    Buttonhole,
    Zipper,
    Trace,
    Steam,
    Tack,
    HookLoop,
    Piping,
    Lacing,
    Pom,
    Styleline,
    Distress,
}

impl Tool {
    pub const ALL: [(Tool, &'static str, &'static str); 25] = [
        (Tool::Select, "Auswählen", "V"),
        (Tool::Draw, "Polygon", "P"),
        (Tool::Rect, "Rechteck", "R"),
        (Tool::Ellipse, "Ellipse", "E"),
        (Tool::Curve, "Kurve", "C"),
        (Tool::Dart, "Abnäher", "D"),
        (Tool::Measure, "Maßband", "M"),
        (Tool::Seam, "Naht", "N"),
        (Tool::Line, "Innenlinie", "I"),
        (Tool::Shape, "Innenform", "O"),
        (Tool::Grab, "Stoff ziehen", "G"),
        (Tool::Pin, "Pin", "K"),
        (Tool::Topstitch, "Steppnaht", "T"),
        (Tool::Button, "Knopf", "B"),
        (Tool::Buttonhole, "Knopfloch", "H"),
        (Tool::Zipper, "Reißverschluss", "Z"),
        (Tool::Trace, "Nachzeichnen", "X"),
        (Tool::Steam, "Dampf", "U"),
        (Tool::Tack, "Heften", "J"),
        (Tool::HookLoop, "Klett", "Q"),
        (Tool::Piping, "Paspel", "W"),
        (Tool::Lacing, "Schnürung", "L"),
        (Tool::Pom, "Maßpunkt", "A"),
        (Tool::Styleline, "Linie in 3D", "Y"),
        (Tool::Distress, "Distressing", "F"),
    ];

    /// Kurzhilfe für die Statuszeile beim Wechsel auf das Werkzeug.
    pub fn hint(self) -> &'static str {
        match self {
            Tool::Select => {
                "Ziehen verschiebt; Doppelklick auf Kante: Punkt einfügen; Rechtsklick: rund/eckig"
            }
            Tool::Draw => "Punkte klicken; ersten Punkt anklicken oder Eingabe schließt das Teil.",
            Tool::Rect => "Rechteck aufziehen.",
            Tool::Ellipse => "Ellipse aufziehen, mit Umschalt als Kreis.",
            Tool::Curve => {
                "Kante anfassen und ziehen, um sie zu biegen. Doppelklick macht sie wieder gerade."
            }
            Tool::Dart => {
                "An der Kante ansetzen und zur Spitze ziehen. Breite links oben einstellen."
            }
            Tool::Measure => {
                "Zwischen zwei Stellen ziehen, um den Abstand zu messen. Punkte rasten ein."
            }
            Tool::Seam => "Kante anklicken (oder Abschnitt ziehen), dann die Gegenseite.",
            Tool::Line => "In ein Teil klicken und die Linie Punkt für Punkt setzen.",
            Tool::Shape => "In ein Teil klicken und die Form Punkt für Punkt setzen.",
            Tool::Grab => "Stoff im 3D-Fenster ziehen.",
            Tool::Pin => "Im 3D-Fenster auf den Stoff klicken, um ihn festzustecken.",
            Tool::Topstitch => {
                "Kante anklicken oder Abschnitt ziehen; Umschalt+Klick steppt das Teil rundum."
            }
            Tool::Button => "In ein Teil klicken, um einen Knopf zu setzen.",
            Tool::Buttonhole => {
                "In ein Teil klicken. Liegt dort ein Knopf eines anderen Teils, wird zugeknöpft."
            }
            Tool::Zipper => "Erste Kante anklicken (oder Abschnitt ziehen), dann die Gegenkante.",
            Tool::Steam => {
                "In ein Teil klicken: der Stoff dort schrumpft (Wert unter Verarbeitung einstellbar)."
            }
            Tool::Tack => "Erste Stelle anklicken, dann die zweite (auch auf einem anderen Teil).",
            Tool::Distress => {
                "In ein Teil klicken: Loch, Destroyed, Abrieb oder Laufmasche setzen (Art links \
                 oben); für ausgefranste Kanten nahe an die Schnittkante klicken. Größe und \
                 Stärke unter Verarbeitung."
            }
            Tool::Styleline => {
                "Im 3D-Fenster Punkte auf den Stoff klicken; Doppelklick oder Eingabe legt sie \
                 als Innenlinie in den Schnitt."
            }
            Tool::Pom => {
                "Zwei Stellen auf Kanten eines Teils anklicken; Umschalt beim zweiten Klick misst \
                 entlang der Kontur. Die Maße stehen in der Maßtabelle."
            }
            Tool::Lacing => {
                "Ösen der Reihe nach anklicken (abwechselnd links und rechts); Eingabe oder \
                 erneuter Klick auf die letzte Öse schließt die Schnürung ab."
            }
            Tool::Piping => "Kante anklicken (oder Abschnitt ziehen) für eine Paspel.",
            Tool::HookLoop => {
                "Hakenband: Anfang und Ende anklicken, dann Flauschband in derselben Richtung."
            }
            Tool::Trace => {
                "In eine Fläche klicken, die Innenlinien oder eine Innenform begrenzen: sie wird \
                 ein neues Teil. Linienmodus: Umschalt+Klick wählt Kanten und Innenlinien, \
                 Eingabe zeichnet sie als Teil nach, Alt+Eingabe als Innenform."
            }
        }
    }
}

/// Längere Nahtnamen stehen in einer eigenen Zeile über ihren Knöpfen.
const SEAM_LABEL_CHARS: usize = 40;

/// So lange fällt der Stoff nach dem Nähen in der A-Pose, bevor die Figur die Haltung wechselt.
const DRESS_SETTLE_S: f32 = 1.0;

pub struct GarmentApp {
    pub history: History,
    pub tool: Tool,
    pub selected_piece: Option<String>,
    pub selected_point: Option<usize>,
    /// Gewähltes Zubehör (Knopf, Knopfloch, Steppnaht, Reißverschluss)
    pub selected_trim: Option<String>,
    pub status: String,
    pub ctx: GpuContext,
    pub renderer: Arc<Renderer>,
    pub avatar: AvatarData,
    pub sdf: Sdf,
    pub avatar_gpu: AvatarGpu,
    /// Stuhl oder Fahrrad zur Pose (Kollisionskörper)
    pub prop: Option<Prop>,
    pub prop_gpu: Option<AvatarGpu>,
    pub show_avatar: bool,
    pub backend: Backend,
    pub sim: Option<Simulation>,
    built_revision: Option<u64>,
    pub pattern: PatternView,
    pub view3d: View3d,
    pub file_path: Option<std::path::PathBuf>,
    pub avatar_panel: AvatarPanel,
    /// Fenster „Bibliothek“ (Stoffe, Figuren, Vorlagen aus eigenen Ordnern)
    pub library: crate::library_panel::LibraryPanel,
    /// Fenster „Schnitt ausgeben“
    pub export: crate::export_panel::PatternExport,
    /// UV-Editor-Fenster offen
    pub uv_open: bool,
    /// Fenster „Animation“ offen
    pub animation_open: bool,
    /// Auto-Anpassung: wie weit die Spannung abgebaut wird (0 … 1)
    pub autofit_degree: f64,
    /// Maschenprobe im Fenster „Strickstoff“ (None = zu)
    pub knit: Option<gs_model::knit::KnitSwatch>,
    /// zuletzt aufgenommene Animation (Punktlagen je Bild)
    pub recorded: Option<Vec<Vec<[f32; 4]>>>,
    /// Beim Größenwechsel wechselt die Menschenfigur mit
    pub size_moves_figure: bool,
    /// Gewählte Figur in Sitz- oder Fahrradhaltung, während der Stoff noch in der A-Pose
    /// angezogen wird; danach folgt er ihr in Stufen.
    pub(crate) pose_after_dressing: Option<(AvatarData, Option<Prop>)>,
    /// Auswertungskarten (Dehnung, Spannung, Passform, Druck)
    pub maps: crate::maps_panel::FitMaps,
    /// Easy-Design: Vorlage, Farben, Druckmotive, Bildausgabe
    pub easy: crate::design_panel::EasyDesign,
    /// Steuerkanal für KI-Assistenten (MCP), wenn erlaubt
    pub remote: Option<gs_mcp::bridge::ControlServer>,
}

impl GarmentApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let rs = cc
            .wgpu_render_state
            .as_ref()
            .ok_or("Garment Studio braucht wgpu (DirectX 12, Vulkan oder Metal)")?;
        let info = rs.adapter.get_info();
        let ctx = GpuContext {
            device: rs.device.clone(),
            queue: rs.queue.clone(),
            adapter_name: format!("{} ({:?})", info.name, info.backend),
        };
        let renderer = Arc::new(Renderer::new(&ctx.device));
        // Start mit der Menschenfigur „Frau (Gr. 38)“
        let avatar_panel = AvatarPanel::new();
        let avatar = avatar_panel.avatar();
        let sdf = Sdf::for_avatar(&avatar);
        let avatar_gpu = AvatarGpu::new(&ctx.device, &avatar);
        let view3d = View3d::new(&ctx, rs);
        let mut app = Self {
            history: History::new(tshirt_graded()),
            tool: Tool::Select,
            selected_piece: None,
            selected_point: None,
            selected_trim: None,
            status: format!("Bereit. Grafik: {}", ctx.adapter_name),
            ctx,
            renderer,
            avatar,
            sdf,
            avatar_gpu,
            prop: None,
            prop_gpu: None,
            show_avatar: true,
            backend: Backend::Gpu,
            sim: None,
            built_revision: None,
            pattern: PatternView::default(),
            view3d,
            file_path: None,
            avatar_panel,
            library: crate::library_panel::LibraryPanel::new(),
            export: Default::default(),
            uv_open: false,
            animation_open: false,
            autofit_degree: 1.0,
            knit: None,
            recorded: None,
            size_moves_figure: true,
            pose_after_dressing: None,
            maps: Default::default(),
            easy: Default::default(),
            remote: None,
        };
        if std::env::args().any(|a| a == "--steuerung") {
            app.set_remote(true, &cc.egui_ctx);
        }
        app.rebuild_sim();
        // Startargumente: Projektdatei öffnen, `--easy` startet im Easy-Design-Modus
        for arg in std::env::args().skip(1) {
            if arg == "--easy" {
                app.easy.on = true;
            } else if arg.ends_with(".json") {
                app.open_path(arg.into());
            }
        }
        Ok(app)
    }

    /// Das Projekt in der eingestellten Größe: das, was simuliert und exportiert wird.
    pub fn sim_project(&self) -> Project {
        gs_model::grading::active(self.history.present())
    }

    /// Füllung einer Steppkammer: Partnerlage, Daunen oder Vlies, Füllgewicht.
    fn filling_controls(
        &mut self,
        ui: &mut egui::Ui,
        project: &gs_model::Project,
        pc: &gs_model::Piece,
    ) {
        use gs_model::{FillKind, Filling};
        let mut fill = pc.filling.clone();
        let mut on = fill.is_some();
        ui.checkbox(&mut on, "Füllung (Daunen/Vlies)")
            .on_hover_text(
                "Dieses Teil und eine zweite, rundum angenähte Lage bilden eine Kammer, die \
             gefüllt aufbauscht (Steppjacke, Decke). Die Füllung macht beide Lagen schwerer.",
            );
        if on && fill.is_none() {
            let Some(partner) = project.pieces.iter().find(|o| o.id != pc.id) else {
                ui.weak("Dafür braucht es ein zweites Teil.");
                return;
            };
            fill = Some(Filling {
                partner: partner.id.clone(),
                kind: FillKind::Down { fill_power: 650.0 },
                weight: 100.0,
            });
        } else if !on {
            fill = None;
        }
        if let Some(f) = &mut fill {
            let name = |id: &str| {
                project
                    .piece(id)
                    .map(|o| o.name.clone())
                    .unwrap_or_default()
            };
            egui::ComboBox::from_label("zweite Lage")
                .selected_text(name(&f.partner))
                .show_ui(ui, |ui| {
                    for o in project.pieces.iter().filter(|o| o.id != pc.id) {
                        ui.selectable_value(&mut f.partner, o.id.clone(), &o.name);
                    }
                });
            let mut down = matches!(f.kind, FillKind::Down { .. });
            ui.horizontal(|ui| {
                ui.radio_value(&mut down, true, "Daunen");
                ui.radio_value(&mut down, false, "Vlies");
            });
            match (&mut f.kind, down) {
                (FillKind::Down { fill_power }, true) => {
                    ui.add(
                        egui::Slider::new(fill_power, 400.0..=900.0)
                            .text("Bauschkraft (cuin)")
                            .step_by(25.0),
                    )
                    .on_hover_text("Fill Power: 550 einfach, 650 gut, 800 sehr gut.");
                }
                (FillKind::Batting { thickness }, false) => {
                    ui.add(egui::Slider::new(thickness, 1.0..=60.0).text("Vliesdicke (mm)"));
                }
                (_, true) => f.kind = FillKind::Down { fill_power: 650.0 },
                (_, false) => f.kind = FillKind::Batting { thickness: 10.0 },
            }
            ui.add(
                egui::Slider::new(&mut f.weight, 20.0..=400.0)
                    .text("Füllgewicht (g/m²)")
                    .step_by(5.0),
            );
            ui.weak(format!(
                "Bauschhöhe in der Kammermitte: {:.0} mm",
                f.loft_mm()
            ));
        }
        if fill != pc.filling && !ui.ctx().egui_is_using_pointer() {
            self.run(Command::SetFilling {
                piece_id: pc.id.clone(),
                filling: fill,
            });
        }
    }

    pub fn run(&mut self, cmd: Command) -> bool {
        match self.history.apply(&cmd) {
            Ok(()) => true,
            Err(e) => {
                self.status = e;
                false
            }
        }
    }

    /// Baut Netz und Solver neu, wenn sich das Dokument geändert hat.
    fn rebuild_sim(&mut self) {
        let running = self.sim.as_ref().is_some_and(|s| s.resume_after_refit());
        // Sitzen und Radfahren: Teile lassen sich um die gebeugte Figur nicht sauber anlegen.
        // Erst in der A-Pose anziehen, dann folgt der Stoff der gewählten Haltung.
        if let Some((avatar, prop)) = self.pose_after_dressing.take() {
            self.sdf = scene_sdf(&avatar, prop.as_ref());
            self.avatar = avatar;
            self.prop = prop;
        }
        if let Some(dress) = self.avatar_panel.dressing_for(&self.avatar) {
            let target = std::mem::replace(&mut self.avatar, dress);
            self.pose_after_dressing = Some((target, self.prop.take()));
            self.sdf = Sdf::for_avatar(&self.avatar);
            self.status =
                "Stoff wird in der A-Pose angezogen, danach folgt er der gewählten Haltung"
                    .to_string();
        }
        let sdf = self.sdf.clone();
        let avatar = self.avatar.clone();
        self.sim = self.build_sim(&avatar, &sdf, None);
        if let Some(s) = &mut self.sim {
            s.running = running;
        }
        // eine laufende Zwischenform der Figur durch die fertige ersetzen
        self.avatar_gpu = AvatarGpu::new(&self.ctx.device, &self.avatar);
        self.upload_prop(Some(0.0));
        self.built_revision = Some(self.history.revision());
    }

    /// Neue Simulation (bei Bedarf auf der CPU, wenn die GPU versagt).
    fn build_sim(
        &mut self,
        avatar: &AvatarData,
        sdf: &Sdf,
        start: Option<&[glam::Vec3]>,
    ) -> Option<Simulation> {
        let project = self.sim_project();
        let result = Simulation::new(
            &project,
            avatar,
            sdf,
            start,
            &self.ctx,
            &self.renderer,
            self.backend,
        )
        .or_else(|e| {
            if self.backend == Backend::Gpu {
                self.status = format!("GPU-Solver nicht verfügbar ({e}), rechne auf der CPU");
                self.backend = Backend::Cpu;
                Simulation::new(
                    &project,
                    avatar,
                    sdf,
                    start,
                    &self.ctx,
                    &self.renderer,
                    Backend::Cpu,
                )
            } else {
                Err(e)
            }
        });
        match result {
            Ok(s) => Some(s),
            Err(e) => {
                self.status = e;
                None
            }
        }
    }

    /// Schnitt geändert, Stoff schon drapiert: neue Simulation übernimmt dessen Lage.
    fn follow_pattern(&mut self) -> bool {
        if self.pattern.reset_on_edit || self.built_revision.is_none() {
            return false;
        }
        let project = self.sim_project();
        let Some(old) = self.sim.as_mut() else {
            return false;
        };
        // während die Figur wechselt, baut der gewohnte Weg neu auf
        if old.refit.is_some() || !old.draped() {
            return false;
        }
        let running = old.running;
        match Simulation::following(
            old,
            &project,
            &self.avatar,
            &self.sdf,
            &self.ctx,
            &self.renderer,
            self.backend,
        ) {
            Ok(mut s) => {
                s.running = running;
                self.sim = Some(s);
                self.built_revision = Some(self.history.revision());
                true
            }
            Err(_) => false,
        }
    }

    /// Ist der Stoff in der A-Pose vernäht und gefallen, wechselt die Figur in die gewählte
    /// Haltung (der Stoff folgt in Stufen).
    pub(crate) fn pose_when_dressed(&mut self) {
        if self.pose_after_dressing.is_none()
            || self.built_revision != Some(self.history.revision())
        {
            return;
        }
        let sew_time = self.history.present().sim.sew_time as f32;
        let dressed = self
            .sim
            .as_mut()
            .is_some_and(|s| s.refit.is_none() && s.time() >= sew_time + DRESS_SETTLE_S);
        if dressed && let Some((avatar, prop)) = self.pose_after_dressing.take() {
            self.set_avatar(avatar, prop);
        }
    }

    /// Gehört die Simulation nicht mehr zum aktuellen Projektstand?
    pub(crate) fn stale(&self) -> bool {
        self.built_revision != Some(self.history.revision())
    }

    pub(crate) fn reset_sim(&mut self) {
        self.built_revision = None;
    }

    /// Neue Figur. Liegt schon simulierter Stoff auf der alten und haben beide dasselbe Netz
    /// (alle Menschenfiguren), wird der Stoff in Stufen mitgeführt; sonst neu angelegt.
    pub fn set_avatar(&mut self, avatar: AvatarData, prop: Option<Prop>) {
        self.pose_after_dressing = None;
        let followed = self.follow_avatar(&avatar, prop.clone());
        self.sdf = scene_sdf(&avatar, prop.as_ref());
        self.avatar = avatar;
        self.prop = prop;
        // während des Übergangs erscheint das Requisit erst in den Hebestufen
        self.upload_prop(if followed { None } else { Some(0.0) });
        if !followed {
            self.reset_sim();
        }
    }

    /// Requisit für die Darstellung, um `lift` abgesenkt (`None`: ausblenden).
    fn upload_prop(&mut self, lift: Option<f32>) {
        self.prop_gpu = match (&self.prop, lift) {
            (Some(p), Some(l)) => Some(AvatarGpu::new(
                &self.ctx.device,
                &p.render_data(-glam::Vec3::Y * l),
            )),
            _ => None,
        };
    }

    fn follow_avatar(&mut self, new: &AvatarData, prop: Option<Prop>) -> bool {
        let up_to_date = self.built_revision == Some(self.history.revision());
        let Some(sim) = &mut self.sim else {
            return false;
        };
        if !up_to_date || !sim.draped() || self.avatar.indices != new.indices {
            return false;
        }
        // von der gerade gezeigten Form aus (auch mitten in einem Übergang)
        let from: Vec<glam::Vec3> = match &sim.refit {
            Some(r) => r.body().to_vec(),
            None => self.avatar.positions.clone(),
        };
        let Some(plan) = RefitPlan::from_body(&from, new) else {
            return false;
        };
        let plan = plan.with_prop(prop);
        let x: Vec<glam::Vec3> = sim
            .positions()
            .iter()
            .map(|p| glam::Vec3::from_slice(p))
            .collect();
        let time = sim.time();
        let resume = sim.resume_after_refit();
        let placeholder = Sdf::far(&plan.grid);
        let Some(mut s) = self.build_sim(new, &placeholder, Some(&x)) else {
            return false;
        };
        let stages = plan.stages();
        s.start_refit(plan, time, resume);
        self.sim = Some(s);
        self.built_revision = Some(self.history.revision());
        self.status = format!("Stoff folgt der neuen Figur ({stages} Stufen)");
        true
    }

    /// Figur geht auf der Stelle, der Stoff folgt (Vorschau). Braucht eine Menschenfigur
    /// und schon drapierten Stoff.
    pub fn start_walk(&mut self) -> Result<(), String> {
        let up_to_date = self.built_revision == Some(self.history.revision());
        let Some(sim) = &mut self.sim else {
            return Err("Noch keine Simulation".into());
        };
        if sim.walking() {
            return Ok(());
        }
        if !up_to_date || !sim.draped() {
            return Err("Erst anziehen lassen, dann gehen".into());
        }
        let cycle = self
            .avatar_panel
            .walk_cycle(&self.avatar, crate::sim::WALK_PHASES)
            .ok_or("Gehen geht nur mit einer Menschenfigur")?;
        let from: Vec<glam::Vec3> = match &sim.refit {
            Some(r) => r.body().to_vec(),
            None => self.avatar.positions.clone(),
        };
        let (plan, loop_from) =
            RefitPlan::cycle(&from, &cycle, &self.avatar).ok_or("Gehzyklus passt nicht")?;
        let x: Vec<glam::Vec3> = sim
            .positions()
            .iter()
            .map(|p| glam::Vec3::from_slice(p))
            .collect();
        let time = sim.time();
        let placeholder = Sdf::far(&plan.grid);
        let avatar = self.avatar.clone();
        let mut s = self
            .build_sim(&avatar, &placeholder, Some(&x))
            .ok_or("Simulation ließ sich nicht aufbauen")?;
        let speed = self.avatar_panel.walk_stride() / crate::sim::WALK_CYCLE_SECONDS;
        s.start_walk(plan, loop_from, time, speed);
        self.sim = Some(s);
        self.built_revision = Some(self.history.revision());
        self.upload_prop(None);
        self.status = "Figur geht".into();
        Ok(())
    }

    /// Animation des Projekts abspielen: die Figur geht von ihrer Form in die erste Haltung,
    /// dann durch alle Schlüssel; der Stoff folgt durch Kollision und Trägheit.
    pub fn start_animation(&mut self) -> Result<(), String> {
        let keys: Vec<(f32, gs_avatar::human::Pose)> = self
            .history
            .present()
            .animation
            .iter()
            .filter_map(|k| crate::animation_panel::pose_by_id(&k.pose).map(|p| (k.time as f32, p)))
            .collect();
        if keys.len() < 2 {
            return Err("Eine Animation braucht mindestens zwei Schlüssel".into());
        }
        let up_to_date = self.built_revision == Some(self.history.revision());
        let Some(sim) = &mut self.sim else {
            return Err("Noch keine Simulation".into());
        };
        if !up_to_date || !sim.draped() {
            return Err("Erst anziehen lassen, dann abspielen".into());
        }
        let dt = crate::sim::ANIMATION_FRAMES_PER_STAGE as f32 / 60.0;
        let bodies = self
            .avatar_panel
            .animation_bodies(&self.avatar, &keys, dt)
            .ok_or("Animation geht nur mit einer Menschenfigur")?;
        let from: Vec<glam::Vec3> = match &sim.refit {
            Some(r) => r.body().to_vec(),
            None => self.avatar.positions.clone(),
        };
        let (plan, start) = RefitPlan::sequence(&from, &bodies, &self.avatar)
            .ok_or("Animation passt nicht zur Figur")?;
        let x: Vec<glam::Vec3> = sim
            .positions()
            .iter()
            .map(|p| glam::Vec3::from_slice(p))
            .collect();
        let time = sim.time();
        let placeholder = Sdf::far(&plan.grid);
        let avatar = self.avatar.clone();
        let mut s = self
            .build_sim(&avatar, &placeholder, Some(&x))
            .ok_or("Simulation ließ sich nicht aufbauen")?;
        s.start_animation(plan, start, time);
        self.sim = Some(s);
        self.built_revision = Some(self.history.revision());
        self.upload_prop(None);
        self.status = "Animation läuft".into();
        Ok(())
    }

    /// Auto-Anpassung: misst die Spannung je Teil auf der Figur und streckt den Schnitt
    /// (ein Rückgängig-Schritt). Die Simulation baut danach neu auf.
    pub fn auto_fit(&mut self) -> Result<String, String> {
        let up_to_date = self.built_revision == Some(self.history.revision());
        let Some(sim) = &mut self.sim else {
            return Err("Noch keine Simulation".into());
        };
        if !up_to_date || !sim.draped() || sim.refit.is_some() {
            return Err("Erst anziehen lassen und warten, bis der Stoff ruht".into());
        }
        let x = sim.positions();
        let fits = gs_sim::autofit::fit_pieces(&sim.prep.mesh, &x, self.autofit_degree);
        let changes: Vec<_> = fits
            .iter()
            .filter(|f| f.scale.iter().any(|s| *s > 1.001))
            .collect();
        if changes.is_empty() {
            return Ok("Schnitt passt: kein Teil ist über die Tragezugabe gespannt".into());
        }
        self.history.begin_gesture();
        let mut ok = true;
        for f in &changes {
            ok &= self.run(Command::ScalePiece {
                id: f.piece_id.clone(),
                sx: f.scale[0],
                sy: f.scale[1],
            });
        }
        self.history.end_gesture();
        let list: Vec<String> = changes
            .iter()
            .map(|f| {
                format!(
                    "{} +{:.1} % / +{:.1} %",
                    f.piece_id,
                    (f.scale[0] - 1.0) * 100.0,
                    (f.scale[1] - 1.0) * 100.0
                )
            })
            .collect();
        if ok {
            Ok(format!(
                "Schnitt angepasst (Breite/Länge): {}",
                list.join(", ")
            ))
        } else {
            Err("Anpassung nur teilweise übernommen".into())
        }
    }

    /// Gehen beenden: die Figur kehrt in ihre Haltung zurück, der Stoff folgt.
    pub fn stop_walk(&mut self) {
        if !self
            .sim
            .as_ref()
            .is_some_and(|s| s.walking() || s.animating())
        {
            return;
        }
        let avatar = self.avatar.clone();
        let prop = self.prop.clone();
        if !self.follow_avatar(&avatar, prop) {
            self.reset_sim();
        }
    }

    fn open_project(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Garment Studio", &["json"])
            .pick_file()
        else {
            return;
        };
        self.open_path(path);
    }

    /// Öffnet eine Projektdatei (auch beim Start: `garment-studio datei.garment.json`).
    pub fn open_path(&mut self, path: std::path::PathBuf) {
        match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|s| parse_project(&s).map_err(|e| e.to_string()))
        {
            Ok(p) => {
                self.open_template(p);
                self.status = format!("Geöffnet: {}", path.display());
                self.file_path = Some(path);
            }
            Err(e) => self.status = e,
        }
    }

    /// Ersetzt das Projekt (Datei oder Bibliotheksvorlage); ohne Dateipfad.
    pub fn open_template(&mut self, p: Project) {
        self.history.replace(p);
        self.reset_sim();
        self.selected_piece = None;
        self.selected_point = None;
        self.selected_trim = None;
        self.file_path = None;
    }

    fn save_project(&mut self, ask: bool) {
        let path = match (&self.file_path, ask) {
            (Some(p), false) => Some(p.clone()),
            _ => rfd::FileDialog::new()
                .add_filter("Garment Studio", &["json"])
                .set_file_name("projekt.garment.json")
                .save_file(),
        };
        let Some(path) = path else { return };
        match std::fs::write(&path, serialize_project(self.history.present())) {
            Ok(()) => {
                self.status = format!("Gespeichert: {}", path.display());
                self.file_path = Some(path);
            }
            Err(e) => self.status = format!("Speichern fehlgeschlagen: {e}"),
        }
    }

    /// Projekt an die Simulation angleichen: nur Pins/Einfrieren/Zubehör geändert, dann
    /// läuft sie weiter, sonst folgt sie dem Schnitt oder wird neu aufgebaut.
    pub(crate) fn sync_sim(&mut self) {
        if self.built_revision == Some(self.history.revision()) {
            return;
        }
        let project = self.sim_project();
        match &mut self.sim {
            Some(sim)
                if self.built_revision.is_some() && sim.structure == structure_key(&project) =>
            {
                sim.sync_fixed(&project, &self.ctx);
                sim.sync_trims(&project, &self.ctx, &self.renderer);
                self.built_revision = Some(self.history.revision());
            }
            _ => {
                if !self.follow_pattern() {
                    self.rebuild_sim();
                }
            }
        }
    }

    /// Ein Bild der laufenden Simulation rechnen (samt Figurwechsel in Stufen).
    pub(crate) fn advance_frame(&mut self) {
        let Some(s) = &mut self.sim else { return };
        if !s.running {
            return;
        }
        match s.advance(&self.ctx, &self.sdf) {
            Advanced::Nothing => {}
            Advanced::Body => {
                let mut lift = None;
                if let Some(r) = &s.refit {
                    let mut a = self.avatar.clone();
                    a.positions = r.body().to_vec();
                    self.avatar_gpu = AvatarGpu::new(&self.ctx.device, &a);
                    lift = r.prop_lift();
                }
                self.upload_prop(lift);
            }
            Advanced::RefitDone => {
                self.avatar_gpu = AvatarGpu::new(&self.ctx.device, &self.avatar);
                self.upload_prop(Some(0.0));
                self.status = format!("Stoff sitzt auf {}", self.avatar.name);
            }
        }
    }

    /// Steuerkanal für KI-Assistenten öffnen oder schließen.
    pub fn set_remote(&mut self, on: bool, ctx: &egui::Context) {
        if !on {
            self.remote = None;
            self.status = "Steuerung durch KI beendet".into();
            return;
        }
        if self.remote.is_some() {
            return;
        }
        let wake = ctx.clone();
        match gs_mcp::bridge::ControlServer::start(move || wake.request_repaint()) {
            Ok(s) => {
                self.status = format!("Steuerung durch KI erlaubt (lokal, Port {})", s.port);
                self.remote = Some(s);
            }
            Err(e) => self.status = format!("Steuerkanal ließ sich nicht öffnen: {e}"),
        }
    }

    fn load_avatar(&mut self) {
        let exts = gs_export::avatar_file::avatar_dialog_extensions();
        let label = format!(
            "Figur ({})",
            gs_export::avatar_file::avatar_extensions()
                .iter()
                .map(|e| e.to_ascii_uppercase())
                .collect::<Vec<_>>()
                .join(", ")
        );
        let Some(path) = rfd::FileDialog::new().add_filter(label, &exts).pick_file() else {
            return;
        };
        self.load_avatar_path(&path);
    }

    /// Lädt eine Figur aus einer Datei in einem der Figurformate.
    pub(crate) fn load_avatar_path(&mut self, path: &std::path::Path) {
        match gs_export::avatar_file::load_avatar_file(path) {
            Ok(l) => {
                self.status = l.info;
                self.set_avatar(l.avatar, None);
            }
            Err(e) => self.status = e,
        }
    }

    fn export_glb(&mut self) {
        let Some(sim) = self.sim.as_mut() else { return };
        let pos = sim.positions();
        let project = &sim.built_from;
        let glb = export_garment_glb(
            project,
            &sim.export_mesh(),
            &pos,
            Some(&self.avatar),
            &ExportOptions::default(),
        );
        let Some(path) = rfd::FileDialog::new()
            .add_filter("glTF binär", &["glb"])
            .set_file_name(format!("{}.glb", project.name))
            .save_file()
        else {
            return;
        };
        self.status = match std::fs::write(&path, &glb) {
            Ok(()) => format!("Exportiert: {} ({} KB)", path.display(), glb.len() / 1024),
            Err(e) => format!("Export fehlgeschlagen: {e}"),
        };
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        let cmd = |k| KeyboardShortcut::new(Modifiers::COMMAND, k);
        let cmd_shift = |k| KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, k);
        if ctx.input_mut(|i| {
            i.consume_shortcut(&cmd_shift(Key::Z)) || i.consume_shortcut(&cmd(Key::Y))
        }) {
            self.history.redo();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::Z))) {
            self.history.undo();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::S))) {
            self.save_project(false);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::L))) {
            self.library.open = !self.library.open;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::O))) {
            self.open_project();
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        ctx.input(|i| {
            for (tool, _, key) in Tool::ALL {
                let k = Key::from_name(key).unwrap();
                if i.key_pressed(k) && i.modifiers.is_none() {
                    self.tool = tool;
                }
            }
        });
        // Leertaste vorab verbrauchen, damit ein fokussierter Knopf nicht zusätzlich auslöst
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space))
            && let Some(s) = &mut self.sim
        {
            s.running = !s.running;
        }
        if ctx.input(|i| i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)) {
            if let Some(id) = self.selected_trim.take() {
                self.run(Command::RemoveTrim(id));
            } else if let (Some(id), Some(pt)) = (self.selected_piece.clone(), self.selected_point)
            {
                if self.run(Command::DeletePoint { id, index: pt }) {
                    self.selected_point = None;
                }
            } else if self.pattern.selected_edge.is_some() {
                self.status = "Kante gewählt: zum Löschen des Teils erst das Teil anklicken".into();
            } else if let Some(id) = self.selected_piece.clone() {
                self.run(Command::RemovePiece(id));
                self.selected_piece = None;
            }
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.pattern.cancel();
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Datei", |ui| {
                if ui.button("Neues Projekt").clicked() {
                    self.history.replace(empty_project());
                    self.reset_sim();
                    self.file_path = None;
                }
                if ui.button("T-Shirt-Vorlage").clicked() {
                    self.history.replace(tshirt_project());
                    self.reset_sim();
                    self.file_path = None;
                }
                if ui.button("T-Shirt-Vorlage mit Größen 34–46").clicked() {
                    self.history.replace(tshirt_graded());
                    self.reset_sim();
                    self.file_path = None;
                }
                if ui.button("Rock-Vorlage").clicked() {
                    self.history.replace(skirt_project());
                    self.reset_sim();
                    self.file_path = None;
                }
                if ui.button("Gummizugrock").clicked() {
                    self.history.replace(elastic_skirt_project());
                    self.reset_sim();
                    self.file_path = None;
                }
                if ui.button("Kräuselrock mit Bund").clicked() {
                    self.history.replace(gathered_skirt_project());
                    self.reset_sim();
                    self.file_path = None;
                }
                for (label, make) in [
                    ("Hemd mit Knopfleiste", shirt_project as fn() -> Project),
                    ("Jacke mit Reißverschluss", jacket_project),
                    ("Rock mit Reißverschluss", skirt_zipper_project),
                    ("Kapuzenpullover", hoodie_project),
                    ("Hose", trousers_project),
                ] {
                    if ui.button(label).clicked() {
                        self.history.replace(make());
                        self.reset_sim();
                        self.file_path = None;
                        self.selected_trim = None;
                    }
                }
                ui.separator();
                if ui.button("Öffnen …   Strg+O").clicked() {
                    self.open_project();
                }
                if ui.button("Speichern   Strg+S").clicked() {
                    self.save_project(false);
                }
                if ui.button("Speichern unter …").clicked() {
                    self.save_project(true);
                }
                ui.separator();
                if ui.button("Bibliothek …   Strg+L").clicked() {
                    self.library.open = true;
                }
                if ui
                    .button("Schnitt importieren (DXF, PLT, PDF, AI, ZPRJ) …")
                    .clicked()
                {
                    self.import_pattern_dxf();
                }
                ui.separator();
                if ui
                    .button("Avatar laden (GLB, glTF, VRM, FBX, DAE, OBJ) …")
                    .clicked()
                {
                    self.load_avatar();
                }
                if ui.button("Menschenfigur anpassen …").clicked() {
                    self.avatar_panel.open = true;
                    self.set_avatar(self.avatar_panel.avatar(), self.avatar_panel.prop());
                }
                if ui.button("Schaufensterpuppe verwenden").clicked() {
                    self.set_avatar(build_mannequin(), None);
                }
                ui.separator();
                let mut remote = self.remote.is_some();
                if ui
                    .checkbox(&mut remote, "Steuerung durch KI erlauben")
                    .on_hover_text(
                        "Öffnet einen lokalen Kanal, über den ein KI-Assistent \
                         (MCP-Server garment-studio-mcp) das Programm bedienen kann.",
                    )
                    .changed()
                {
                    self.set_remote(remote, ui.ctx());
                }
                ui.separator();
                if ui.button("Als GLB exportieren …").clicked() {
                    self.export_glb();
                }
                if ui.button("Als OBJ exportieren (mm) …").clicked() {
                    self.export_obj();
                }
                if ui.button("Als FBX exportieren (mm) …").clicked() {
                    self.export_fbx();
                }
                if ui.button("Als USD exportieren (usdz, usda) …").clicked() {
                    self.export_usd();
                }
                let recording = self.sim.as_ref().is_some_and(|s| s.recording.is_some());
                let label = if recording {
                    "Aufnahme beenden"
                } else {
                    "Animation aufnehmen"
                };
                if ui.button(label).clicked() {
                    self.toggle_recording();
                }
                if ui
                    .add_enabled(
                        self.recorded.is_some(),
                        egui::Button::new("Aufnahme ausgeben (MDD, PC2, OBJ-Folge, USD) …"),
                    )
                    .clicked()
                {
                    self.export_recording();
                }
                if ui.button("Schnitt ausgeben (PDF, DXF, SVG) …").clicked() {
                    self.export.open = true;
                }
            });
            ui.menu_button("Bearbeiten", |ui| {
                if ui
                    .add_enabled(
                        self.history.can_undo(),
                        egui::Button::new("Rückgängig   Strg+Z"),
                    )
                    .clicked()
                {
                    self.history.undo();
                }
                if ui
                    .add_enabled(
                        self.history.can_redo(),
                        egui::Button::new("Wiederholen   Strg+Y"),
                    )
                    .clicked()
                {
                    self.history.redo();
                }
                ui.separator();
                if ui.button("Rechteck hinzufügen").clicked() {
                    let id = self.history.present().fresh_id("teil");
                    let mut piece = rectangle_piece(&id, "Rechteck", 300.0, 400.0, 0.0, 0.0);
                    piece.sheet = Some([0.0, -500.0]);
                    if self.run(Command::AddPiece(piece)) {
                        self.selected_piece = Some(id);
                    }
                }
                if ui
                    .add_enabled(
                        !self.history.present().pins.is_empty(),
                        egui::Button::new("Alle Pins löschen"),
                    )
                    .clicked()
                {
                    self.run(Command::ClearPins(None));
                }
            });
            ui.menu_button("Ansicht", |ui| {
                ui.checkbox(&mut self.easy.on, "Easy-Design-Modus")
                    .on_hover_text("Vorlage, Farben und Druckmotive ohne Schnittkonstruktion");
                ui.checkbox(&mut self.show_avatar, "Avatar zeigen");
                if ui.button("Kamera zurücksetzen").clicked() {
                    self.view3d.reset_camera();
                }
                if ui.button("Schnitt einpassen").clicked() {
                    self.pattern.fit_next = true;
                }
                ui.separator();
                ui.menu_button("Auswertungskarten", |ui| {
                    for (kind, label) in crate::maps_panel::KINDS.into_iter().skip(1) {
                        let on = self.maps.settings.kind == kind;
                        if ui.selectable_label(on, label).clicked() {
                            self.maps.select(kind);
                        }
                    }
                    ui.separator();
                    if ui.button("Einstellungen …").clicked() {
                        self.maps.open = true;
                    }
                });
            });
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.toggle_value(&mut self.easy.on, "Easy-Design")
                .on_hover_text("Vorlage, Farben und Druckmotive ohne Schnittkonstruktion");
            ui.separator();
            // Im Easy-Design-Modus gibt es keine Schnittwerkzeuge
            if !self.easy.on {
                for (tool, label, key) in Tool::ALL {
                    ui.selectable_value(&mut self.tool, tool, label)
                        .on_hover_text(format!("Taste {key}"));
                }
                ui.separator();
            }
            let running = self.sim.as_ref().is_some_and(|s| s.running);
            if ui
                .button(if running { "Pause" } else { "Simulieren" })
                .on_hover_text("Leertaste")
                .clicked()
                && let Some(s) = &mut self.sim
            {
                s.running = !running;
            }
            if ui
                .button("Zurücksetzen")
                .on_hover_text("Teile wieder um die Figur legen")
                .clicked()
            {
                self.reset_sim();
            }
            ui.separator();
            ui.label("Rechenweg:");
            let before = self.backend;
            ui.selectable_value(&mut self.backend, Backend::Gpu, "GPU");
            ui.selectable_value(&mut self.backend, Backend::Cpu, "CPU");
            if before != self.backend {
                self.reset_sim();
            }
        });
    }

    /// Kennwerte des Stoffs eines Teils. Änderungen gelten für alle Teile mit
    /// diesem Stoff; "Als eigenen Stoff" legt vorher eine Kopie an.
    fn fabric_editor(&mut self, ui: &mut egui::Ui, project: &Project, piece_id: &str, f: Fabric) {
        egui::CollapsingHeader::new(format!("Stoffeigenschaften: {}", f.name))
            .id_salt("stoff")
            .show(ui, |ui| {
                let users = project.pieces.iter().filter(|p| p.fabric_id == f.id).count();
                if users > 1 {
                    ui.weak(format!("gilt für {users} Teile"));
                }
                let mut e = f.clone();
                let mut changed_by_drag = false;
                let mut row = |ui: &mut egui::Ui,
                               v: &mut f64,
                               range: std::ops::RangeInclusive<f64>,
                               label: &str,
                               unit: &str,
                               log: bool,
                               tip: &str| {
                    let r = ui
                        .add(
                            egui::Slider::new(v, range)
                                .text(label)
                                .suffix(unit)
                                .logarithmic(log)
                                .clamping(egui::SliderClamping::Never),
                        )
                        .on_hover_text(tip);
                    changed_by_drag |= r.drag_stopped();
                };
                row(ui, &mut e.density, 20.0..=800.0, "Gewicht", " g/m²", true, "Flächengewicht");
                row(ui, &mut e.stretch_warp, 10.0..=20000.0, "Dehnung Kette", " N/m", true,
                    "Zugsteifigkeit in Kettrichtung: Kraft je Meter Breite für 100 % Dehnung");
                row(ui, &mut e.stretch_weft, 10.0..=20000.0, "Dehnung Schuss", " N/m", true,
                    "Zugsteifigkeit in Schussrichtung");
                row(ui, &mut e.shear, 1.0..=5000.0, "Schub", " N/m", true,
                    "Schubsteifigkeit: wie stark der Stoff schräg zum Fadenlauf nachgibt");
                row(ui, &mut e.bend_warp, 0.1..=2000.0, "Biegung Kette", " µN·m", true,
                    "Biegesteifigkeit beim Biegen in Kettrichtung");
                row(ui, &mut e.bend_weft, 0.1..=2000.0, "Biegung Schuss", " µN·m", true,
                    "Biegesteifigkeit beim Biegen in Schussrichtung");
                let (br0, bl0) = f.bend_bias();
                let (mut br, mut bl) = (br0, bl0);
                row(ui, &mut br, 0.1..=2000.0, "Biegung schräg rechts", " µN·m", true,
                    "Biegesteifigkeit beim Biegen 45° rechts der Kette (Köper ist hier oft anders als links)");
                row(ui, &mut bl, 0.1..=2000.0, "Biegung schräg links", " µN·m", true,
                    "Biegesteifigkeit beim Biegen 45° links der Kette");
                if br != br0 {
                    e.bend_bias_right = Some(br);
                }
                if bl != bl0 {
                    e.bend_bias_left = Some(bl);
                }
                row(ui, &mut e.buckling, 0.01..=1.0, "Knicken Kette", "", false,
                    "Restbiegesteifigkeit nach dem Knicken: klein = scharfe, schmale Falten, 1 = kein Knicken");
                let (kf0, kb0) = (
                    f.buckling_weft.unwrap_or(f.buckling),
                    f.buckling_bias.unwrap_or(f.buckling),
                );
                let (mut kf, mut kb) = (kf0, kb0);
                row(ui, &mut kf, 0.01..=1.0, "Knicken Schuss", "", false,
                    "Restbiegesteifigkeit nach dem Knicken beim Biegen in Schussrichtung");
                row(ui, &mut kb, 0.01..=1.0, "Knicken schräg", "", false,
                    "Restbiegesteifigkeit nach dem Knicken beim Biegen schräg zum Fadenlauf");
                if kf != kf0 {
                    e.buckling_weft = Some(kf);
                }
                if kb != kb0 {
                    e.buckling_bias = Some(kb);
                }
                let mut limit = e.stretch_limit * 100.0;
                row(ui, &mut limit, 0.5..=100.0, "Dehngrenze", " %", true,
                    "Ab dieser Dehnung wird der Stoff deutlich steifer (Gewebe wenige %, Maschenware 30 bis 50 %)");
                e.stretch_limit = limit / 100.0;
                row(ui, &mut e.stretch_stiffening, 1.0..=30.0, "Versteifung", "×", true,
                    "Wie viel steifer der Stoff über der Dehngrenze wird (1 = gleichbleibend)");
                row(ui, &mut e.damping, 0.0..=1.0, "Innere Dämpfung", "", false,
                    "Bremst Schwingungen im Stoff: hoch = ruhig und träge (Leder, Neopren), niedrig = lebhaft (Seide)");
                row(ui, &mut e.friction, 0.0..=1.0, "Reibung", "", false, "Reibung am Körper");
                row(ui, &mut e.thickness, 0.2..=10.0, "Dicke", " mm", false,
                    "Stoffdicke, zugleich Kollisionsabstand");
                if e != f && (changed_by_drag || !ui.ctx().egui_is_using_pointer()) {
                    self.run(Command::SetFabric(e));
                }
                ui.horizontal(|ui| {
                    if let Some(lib) = gs_model::presets::fabrics().into_iter().find(|l| l.id == f.id)
                        && lib != f
                        && ui.button("Bibliothekswerte").clicked()
                    {
                        self.run(Command::SetFabric(lib));
                    }
                    if users > 1 && ui.button("Als eigenen Stoff").on_hover_text(
                        "Kopie anlegen, damit Änderungen nur dieses Teil betreffen",
                    ).clicked() {
                        let mut copy = f.clone();
                        let mut k = 2;
                        while project.fabric(&format!("{}-{k}", f.id)).is_some() {
                            k += 1;
                        }
                        copy.id = format!("{}-{k}", f.id);
                        copy.name = format!("{} {k}", f.name);
                        let id = copy.id.clone();
                        self.run(Command::AddFabric(copy));
                        self.run(Command::SetPieceFabric {
                            id: piece_id.to_string(),
                            fabric_id: id,
                        });
                    }
                });
            });
    }

    fn properties(&mut self, ui: &mut egui::Ui) {
        let project = self.history.present().clone();
        self.sizes_panel(ui, &project);
        self.measures_panel(ui, &project);
        self.production_panel(ui, &project);
        ui.heading("Schnittteile");
        for (i, pc) in project.pieces.iter().enumerate() {
            let c = piece_color(i);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(r, 2.0, egui::Color32::from_rgb(c[0], c[1], c[2]));
                if ui
                    .selectable_label(self.selected_piece.as_deref() == Some(&pc.id), &pc.name)
                    .clicked()
                {
                    self.selected_piece = Some(pc.id.clone());
                    self.selected_point = None;
                }
            });
        }
        if let Some(pc) = self
            .selected_piece
            .as_ref()
            .and_then(|id| project.piece(id))
            .cloned()
        {
            ui.separator();
            ui.heading(&pc.name);
            let mut name = pc.name.clone();
            ui.horizontal(|ui| {
                ui.label("Name");
                if ui.text_edit_singleline(&mut name).lost_focus() && name != pc.name {
                    self.run(Command::RenamePiece {
                        id: pc.id.clone(),
                        name: name.clone(),
                    });
                }
            });
            let mut fabric = pc.fabric_id.clone();
            egui::ComboBox::from_label("Stoff")
                .selected_text(
                    project
                        .fabric(&fabric)
                        .map(|f| f.name.clone())
                        .unwrap_or_default(),
                )
                .show_ui(ui, |ui| {
                    for f in &project.fabrics {
                        ui.selectable_value(&mut fabric, f.id.clone(), &f.name);
                    }
                    // weitere Stoffe aus der Bibliothek, beim Wählen ins Projekt übernommen
                    let more: Vec<_> = gs_model::presets::fabrics()
                        .into_iter()
                        .filter(|l| project.fabric(&l.id).is_none())
                        .collect();
                    if !more.is_empty() {
                        ui.separator();
                        ui.weak("Bibliothek");
                        for l in more {
                            if ui.selectable_label(false, &l.name).clicked() {
                                fabric = l.id.clone();
                                self.run(Command::AddFabric(l));
                            }
                        }
                    }
                });
            if fabric != pc.fabric_id {
                self.run(Command::SetPieceFabric {
                    id: pc.id.clone(),
                    fabric_id: fabric,
                });
            }
            let mut grain = pc.grain;
            let r = ui
                .add(
                    egui::Slider::new(&mut grain, 0.0..=180.0)
                        .text("Fadenlauf")
                        .step_by(1.0)
                        .suffix("°"),
                )
                .on_hover_text("0° = Kette senkrecht im Schnitt, 45° = schräg (Bias)");
            if r.drag_stopped() || (grain != pc.grain && !ui.ctx().egui_is_using_pointer()) {
                self.run(Command::SetGrain {
                    id: pc.id.clone(),
                    grain,
                });
            }
            if let Some(f) = project.fabric(&pc.fabric_id).cloned() {
                self.fabric_editor(ui, &project, &pc.id, f);
            }
            let mut state = pc.state;
            egui::ComboBox::from_label("Zustand")
                .selected_text(state.label())
                .show_ui(ui, |ui| {
                    for st in PieceState::ALL {
                        ui.selectable_value(&mut state, st, st.label());
                    }
                })
                .response
                .on_hover_text(
                    "Eingefroren: bleibt stehen, andere Teile stoßen und nähen sich daran. \
                     Deaktiviert: nimmt mit seinen Nähten nicht teil.",
                );
            if state != pc.state {
                self.run(Command::SetPieceState {
                    id: pc.id.clone(),
                    state,
                });
            }
            let mut layer = pc.layer;
            ui.add(egui::Slider::new(&mut layer, 0..=4).text("Lage"))
                .on_hover_text(
                    "Teile mit höherer Lage liegen außen, etwa die Leiste mit den Knopflöchern \
                     oder eine Jacke über dem Hemd.",
                );
            if layer != pc.layer && !ui.ctx().egui_is_using_pointer() {
                self.run(Command::SetLayer {
                    id: pc.id.clone(),
                    layer,
                });
            }
            self.filling_controls(ui, &project, &pc);
            let mut res = pc.resolution;
            if ui
                .add(
                    egui::Slider::new(&mut res, 4.0..=40.0)
                        .text("Netzweite (mm)")
                        .step_by(1.0),
                )
                .drag_stopped()
                || (res != pc.resolution && !ui.ctx().egui_is_using_pointer())
            {
                self.run(Command::SetResolution {
                    id: pc.id.clone(),
                    resolution: res,
                });
            }
            let mut placement = pc.placement.clone();
            egui::ComboBox::from_label("Platzierung")
                .selected_text(placement.slot.label())
                .show_ui(ui, |ui| {
                    for s in PlacementSlot::ALL {
                        ui.selectable_value(&mut placement.slot, s, s.label());
                    }
                });
            ui.add(
                egui::Slider::new(&mut placement.distance, 0.0..=80.0)
                    .text("Abstand (mm)")
                    .clamping(egui::SliderClamping::Never),
            );
            // Werte außerhalb des Schiebebereichs (etwa aus Vorlagen) nicht abschneiden
            ui.add(
                egui::Slider::new(&mut placement.offset[1], -1600.0..=300.0)
                    .text("Höhe (mm)")
                    .clamping(egui::SliderClamping::Never),
            );
            if placement != pc.placement && !ui.ctx().egui_is_using_pointer() {
                self.run(Command::SetPlacement {
                    id: pc.id.clone(),
                    placement,
                });
            }
            self.construction_panel(ui, &project, &pc);
            self.finishing_panel(ui, &project, &pc);
            if !pc.internal_lines.is_empty() {
                ui.label("Innenlinien");
            }
            for (k, line) in pc.internal_lines.iter().enumerate() {
                ui.horizontal(|ui| {
                    let mut angle = line.fold_angle;
                    let r = ui
                        .add(
                            egui::Slider::new(&mut angle, 0.0..=360.0)
                                .text(format!("Linie {} Faltwinkel", k + 1))
                                .step_by(1.0)
                                .suffix("°"),
                        )
                        .on_hover_text("180° = flach, kleiner oder größer = gefaltet");
                    if r.drag_stopped()
                        || (angle != line.fold_angle && !ui.ctx().egui_is_using_pointer())
                    {
                        self.run(Command::SetFoldAngle {
                            piece_id: pc.id.clone(),
                            id: line.id.clone(),
                            angle,
                        });
                    }
                    if ui
                        .small_button("Schneiden")
                        .on_hover_text("Teil an dieser Linie zerschneiden (ohne Naht)")
                        .clicked()
                    {
                        self.run(Command::CutPiece {
                            id: pc.id.clone(),
                            line_id: line.id.clone(),
                            new_id: project.fresh_id("teil"),
                            seam_id: None,
                        });
                    }
                    if ui
                        .small_button("Schneiden + Nähen")
                        .on_hover_text(
                            "Schneiden und nähen: Teil an dieser Linie teilen und die \
                             Schnittkanten wieder zusammennähen",
                        )
                        .clicked()
                    {
                        self.run(Command::CutPiece {
                            id: pc.id.clone(),
                            line_id: line.id.clone(),
                            new_id: project.fresh_id("teil"),
                            seam_id: Some(project.fresh_id("naht")),
                        });
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text("Linie löschen")
                        .clicked()
                    {
                        self.run(Command::RemoveInternalLine {
                            piece_id: pc.id.clone(),
                            id: line.id.clone(),
                        });
                    }
                });
            }
            if !pc.internal_shapes.is_empty() {
                ui.label("Innenformen");
            }
            for (k, shape) in pc.internal_shapes.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(format!("Form {}", k + 1));
                    let mut hole = shape.hole;
                    if ui.checkbox(&mut hole, "Loch").changed() {
                        self.run(Command::SetShapeHole {
                            piece_id: pc.id.clone(),
                            id: shape.id.clone(),
                            hole,
                        });
                    }
                    if ui.small_button("×").on_hover_text("Form löschen").clicked() {
                        self.run(Command::RemoveInternalShape {
                            piece_id: pc.id.clone(),
                            id: shape.id.clone(),
                        });
                    }
                });
            }
            let pins = project.pins.iter().filter(|p| p.piece_id == pc.id).count();
            if pins > 0
                && ui
                    .button(format!("{pins} Pins dieses Teils löschen"))
                    .clicked()
            {
                self.run(Command::ClearPins(Some(pc.id.clone())));
            }
            if ui.button("Teil löschen").clicked() {
                self.run(Command::RemovePiece(pc.id.clone()));
                self.selected_piece = None;
            }
        }
        ui.separator();
        ui.heading("Nähte");
        egui::ScrollArea::vertical()
            .id_salt("naehte")
            .max_height(180.0)
            .show(ui, |ui| {
                for s in &project.seams {
                    let label = |v: &[gs_model::SeamSide]| {
                        v.iter()
                            .map(|x| side_label(&project, x))
                            .collect::<Vec<_>>()
                            .join(" + ")
                    };
                    let name = format!("{} – {}", label(&s.a), label(&s.b));
                    // lange Nähte (M:N) in eigener, umbrechender Zeile statt einer breiten Spalte
                    let long = name.chars().count() > SEAM_LABEL_CHARS;
                    if long {
                        ui.add(egui::Label::new(&name).wrap());
                    }
                    ui.horizontal(|ui| {
                        let (la, lb) = (
                            gs_model::commands::seam_length(&project, &s.a),
                            gs_model::commands::seam_length(&project, &s.b),
                        );
                        if !long {
                            ui.label(&name);
                        }
                        let diff = (la - lb).abs();
                        let text = format!("Δ {diff:.0} mm");
                        if diff > 3.0 {
                            ui.colored_label(egui::Color32::from_rgb(220, 120, 0), text)
                        } else {
                            ui.weak(text)
                        }
                        .on_hover_text(format!(
                            "Seite A {} · Seite B {}",
                            crate::pattern_view::fmt_len(la),
                            crate::pattern_view::fmt_len(lb)
                        ));
                        let mut dir = s.direction;
                        if ui
                            .small_button(if dir == SeamDirection::Opposite {
                                "gegen"
                            } else {
                                "gleich"
                            })
                            .on_hover_text(
                                "Nährichtung: gegenläufig oder gleichläufig. Klick kehrt um.",
                            )
                            .clicked()
                        {
                            dir = if dir == SeamDirection::Opposite {
                                SeamDirection::Same
                            } else {
                                SeamDirection::Opposite
                            };
                            self.run(Command::SetSeamDirection {
                                id: s.id.clone(),
                                direction: dir,
                            });
                        }
                        if ui.small_button("×").on_hover_text("Naht löschen").clicked() {
                            self.run(Command::RemoveSeam(s.id.clone()));
                        }
                    });
                }
            });
        ui.separator();
        self.trims_panel(ui, &project);
        ui.separator();
        ui.heading("Simulation");
        ui.horizontal(|ui| {
            ui.label("Qualität");
            for (name, res, steps) in gs_model::presets::QUALITY_LEVELS {
                let active = project.sim.substeps == steps
                    && project.pieces.iter().all(|pc| pc.resolution == res);
                if ui
                    .selectable_label(active, name)
                    .on_hover_text(format!("Netzweite {res} mm, {steps} Teilschritte je Bild"))
                    .clicked()
                    && !active
                {
                    self.run(Command::SetQuality {
                        resolution: res,
                        substeps: steps,
                    });
                }
            }
        });
        let mut sim = project.sim.clone();
        ui.add(egui::Slider::new(&mut sim.substeps, 5..=120).text("Teilschritte je Bild"));
        ui.add(egui::Slider::new(&mut sim.sew_time, 0.0..=3.0).text("Nähzeit (s)"));
        ui.add(egui::Slider::new(&mut sim.damping, 0.0..=3.0).text("Dämpfung"));
        ui.checkbox(&mut sim.tearing, "Stoff kann reißen")
            .on_hover_text(
                "Wird der Stoff über seine Reißdehnung gezogen (z. B. mit „Stoff ziehen“), reißt \
             er dort. Gewebe wie Denim reißen bei etwa 15 bis 25 % Dehnung, Maschenware erst \
             weit darüber. Feinere Qualität gibt feinere Risskanten.",
            );
        let mut follow = !self.pattern.reset_on_edit;
        ui.checkbox(&mut follow, "Stoff folgt Schnittänderungen")
            .on_hover_text(
                "An: Der drapierte Stoff passt sich an, während der Schnitt bearbeitet wird. \
                 Aus: Jede Änderung legt die Teile neu um die Figur.",
            );
        self.pattern.reset_on_edit = !follow;
        if sim != project.sim && !ui.ctx().egui_is_using_pointer() {
            self.run(Command::SetSim(sim));
        }
        if project.avatar.source == AvatarSource::Mannequin {
            ui.label(format!("Avatar: {}", self.avatar.name));
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(&self.status);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(s) = &mut self.sim {
                    if s.walking() {
                        ui.label("Figur geht");
                        ui.separator();
                    } else if let Some(r) = s.refit.as_ref().filter(|r| r.is_animation()) {
                        let (k, n) = r.progress();
                        ui.label(if k >= n {
                            "Animation zu Ende".to_string()
                        } else {
                            format!("Animation: Stufe {k} von {n}")
                        });
                        ui.separator();
                    } else if let Some(r) = &s.refit {
                        let (k, n) = r.progress();
                        ui.label(format!("Figur wechselt: Stufe {k} von {n}"));
                        ui.separator();
                    }
                    let kind = s.solver.as_dyn().kind();
                    let t = s.time();
                    if let Some(m) = s.metrics.filter(|_| !s.walking() && !s.animating()) {
                        ui.label(format!(
                            "Naht {:.2} mm · Dehnung {:.1} % · in Figur {}",
                            m.seam_mean * 1000.0,
                            m.strain_mean * 100.0,
                            m.inside
                        ));
                        ui.separator();
                    }
                    ui.label(format!(
                        "{} · {} Punkte · {} Bedingungen · {} Farben · {:.1} s · {:.2} ms/Bild",
                        kind,
                        s.prep.setup.count,
                        s.prep.setup.pairs.len(),
                        s.prep.setup.colors(),
                        t,
                        s.step_ms
                    ));
                }
            });
        });
    }
}

impl eframe::App for GarmentApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.shortcuts(ctx);
        crate::remote::serve(self);
        let dragging = ctx.egui_is_using_pointer();
        let stale = self.built_revision != Some(self.history.revision());
        if stale && dragging {
            // während einer Geste höchstens fünfmal je Sekunde nachführen
            let now = ctx.input(|i| i.time);
            if now - self.pattern.live_at > 0.2 && self.follow_pattern() {
                self.pattern.live_at = now;
            }
        } else if stale {
            self.sync_sim();
        }
        self.pose_when_dressed();
        if self.sim.as_ref().is_some_and(|s| s.running) {
            self.advance_frame();
            ctx.request_repaint();
        }
        crate::maps_panel::FitMaps::update(self);
        crate::design_panel::EasyDesign::update(self);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        egui::Panel::top("menü").show(ui, |ui| {
            self.menu(ui);
            self.toolbar(ui);
        });
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        if let Some((a, prop)) = self.avatar_panel.show(ui.ctx()) {
            self.status = match &prop {
                Some(p) => format!("Avatar: {} mit {}", a.name, p.kind.label()),
                None => format!("Avatar: {}", a.name),
            };
            self.set_avatar(a, prop);
        }
        self.pattern_export_window(ui.ctx());
        self.library_window(ui.ctx());
        self.uv_window(ui.ctx());
        self.animation_window(ui.ctx());
        self.knit_window(ui.ctx());
        crate::maps_panel::FitMaps::window(self, ui.ctx());
        egui::Panel::right("eigenschaften")
            .default_size(340.0)
            .size_range(240.0..=420.0)
            .resizable(true)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if self.easy.on {
                        crate::design_panel::EasyDesign::ui(self, ui);
                    } else {
                        self.properties(ui);
                    }
                });
            });
        egui::CentralPanel::default().show(ui, |ui| {
            let full = ui.available_rect_before_wrap();
            let rs = frame.wgpu_render_state().expect("wgpu");
            if self.easy.on {
                // nur die 3D-Ansicht
                let mut view = std::mem::replace(&mut self.view3d, View3d::placeholder());
                view.show(ui, full, self, rs);
                self.view3d = view;
                return;
            }
            let half = full.width() / 2.0;
            let left = egui::Rect::from_min_size(full.min, egui::vec2(half - 2.0, full.height()));
            let right =
                egui::Rect::from_min_max(egui::pos2(full.min.x + half + 2.0, full.min.y), full.max);
            let mut pattern = std::mem::take(&mut self.pattern);
            pattern.show(ui, left, self);
            self.pattern = pattern;
            let mut view = std::mem::replace(&mut self.view3d, View3d::placeholder());
            view.show(ui, right, self, rs);
            self.view3d = view;
        });
    }
}
