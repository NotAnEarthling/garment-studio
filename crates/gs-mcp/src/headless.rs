//! Eigenes Studio ohne Fenster: Projekt mit Verlauf, Figur, Simulation (GPU oder CPU) und
//! Bilder über den Renderer. Verhält sich wie die App: Ändert sich der Schnitt, nachdem
//! der Stoff schon gefallen ist, übernimmt die neue Simulation dessen Lage; eine neue Figur
//! mit demselben Netz führt den Stoff in Stufen mit; Sitzen und Radfahren werden erst in
//! der A-Pose angezogen.

use crate::host::{FigureInfo, Host, SimSnapshot, View};
use glam::Vec3;
use gs_avatar::human::{Human, HumanParams, Pose, build_human};
use gs_avatar::props::{Prop, prop_for, scene_sdf};
use gs_avatar::{AvatarData, Sdf};
use gs_mesh::build_display_trim_mesh as build_trim_mesh;
use gs_model::{Command, History, Project};
use gs_render::{AvatarGpu, ClothGpu, Renderer, Scene, TrimGpu, piece_color};
use gs_sim::refit::{RefitPlan, refit_solver_with};
use gs_sim::transfer::prepare_simulation_from;
use gs_sim::{CpuSolver, GpuContext, GpuSolver, Prepared, Solver, prepare_simulation_at};
use std::path::{Path, PathBuf};

/// Bilder je Stufe und Nachlauf beim Mitführen auf eine neue Figur (wie in der App).
const REFIT_FRAMES_PER_STAGE: usize = 6;
const REFIT_SETTLE_FRAMES: usize = 30;
/// So lange fällt der Stoff nach dem Nähen in der A-Pose, bevor die Figur die Haltung wechselt.
const DRESS_SETTLE_S: f32 = 1.0;

// Es gibt je Simulation genau einen Löser; Boxen brächte nichts.
#[allow(clippy::large_enum_variant)]
enum AnySolver {
    Gpu(GpuSolver),
    Cpu(CpuSolver),
}

impl AnySolver {
    fn as_dyn(&mut self) -> &mut dyn Solver {
        match self {
            AnySolver::Gpu(s) => s,
            AnySolver::Cpu(s) => s,
        }
    }
}

struct Sim {
    revision: u64,
    project: Project,
    prep: Prepared,
    solver: AnySolver,
}

impl Sim {
    fn draped(&mut self) -> bool {
        self.solver.as_dyn().time() > 0.0
    }
    fn positions(&mut self) -> Vec<[f32; 4]> {
        self.solver.as_dyn().positions()
    }
}

/// Eine GPU für alle Studios eines Prozesses: Mehrere wgpu-Instanzen nebeneinander
/// vertragen nicht alle Treiber (Software-Vulkan stürzte in parallelen Tests ab).
fn shared_gpu() -> Result<GpuContext, String> {
    static GPU: std::sync::OnceLock<Result<GpuContext, String>> = std::sync::OnceLock::new();
    GPU.get_or_init(GpuContext::new_headless).clone()
}

pub struct Studio {
    history: History,
    path: Option<PathBuf>,
    gpu: Option<GpuContext>,
    gpu_error: Option<String>,
    /// erst beim ersten Bild angelegt
    renderer: Option<Renderer>,
    use_gpu: bool,
    human: Option<Human>,
    with_prop: bool,
    avatar: AvatarData,
    prop: Option<Prop>,
    sdf: Sdf,
    /// Gewählte Haltung, während der Stoff noch in der A-Pose angezogen wird
    pending_pose: Option<(AvatarData, Option<Prop>)>,
    sim: Option<Sim>,
}

impl Studio {
    /// T-Shirt mit Größensatz auf der Frau Gr. 38, wie beim Start der App. `gpu`: wenn
    /// möglich auf der GPU rechnen (sonst CPU, bitgleich wiederholbar).
    pub fn new(gpu: bool) -> Self {
        // Auf der CPU braucht es die GPU erst für Bilder
        let (ctx, gpu_error) = if gpu {
            match shared_gpu() {
                Ok(c) => (Some(c), None),
                Err(e) => (None, Some(e)),
            }
        } else {
            (None, None)
        };
        let params = HumanParams::default();
        let human = build_human(&params);
        let avatar = human.avatar.clone();
        let sdf = Sdf::for_avatar(&avatar);
        Self {
            history: History::new(gs_model::presets::tshirt_graded()),
            path: None,
            use_gpu: gpu && ctx.is_some(),
            gpu: ctx,
            gpu_error,
            renderer: None,
            human: Some(human),
            with_prop: true,
            avatar,
            prop: None,
            sdf,
            pending_pose: None,
            sim: None,
        }
    }

    /// Name des Grafikadapters (oder warum es keinen gibt).
    pub fn adapter(&self) -> String {
        match (&self.gpu, &self.gpu_error) {
            (Some(c), _) => c.adapter_name.clone(),
            (None, Some(e)) => format!("keine GPU: {e}"),
            (None, None) => "keine GPU".into(),
        }
    }

    /// GPU bei Bedarf holen (einmal versucht, Fehler bleibt gemerkt).
    fn ensure_gpu(&mut self) -> bool {
        if self.gpu.is_none() && self.gpu_error.is_none() {
            match shared_gpu() {
                Ok(c) => self.gpu = Some(c),
                Err(e) => self.gpu_error = Some(e),
            }
        }
        self.gpu.is_some()
    }

    fn sim_project(&self) -> Project {
        gs_model::grading::active(self.history.present())
    }

    fn make_solver(&self, prep: &Prepared, sdf: &Sdf) -> Result<AnySolver, String> {
        if self.use_gpu
            && let Some(ctx) = &self.gpu
        {
            return GpuSolver::new(ctx, prep.setup.clone(), sdf).map(AnySolver::Gpu);
        }
        Ok(AnySolver::Cpu(CpuSolver::new(
            prep.setup.clone(),
            sdf.clone(),
        )))
    }

    /// Dieselbe Figur in der A-Pose, wenn sie sitzt oder Rad fährt.
    fn dressing_avatar(&self) -> Option<AvatarData> {
        let h = self.human.as_ref()?;
        if !matches!(h.params.pose, Pose::Sitting | Pose::Cycling)
            || h.avatar.positions != self.avatar.positions
        {
            return None;
        }
        let mut dress = h.clone();
        let mut params = h.params.clone();
        params.pose = Pose::APose;
        dress.repose(&params);
        Some(dress.avatar)
    }

    /// Simulation zum aktuellen Projektstand (neu, oder dem drapierten Stoff folgend).
    fn sync(&mut self) -> Result<(), String> {
        let rev = self.history.revision();
        if self.sim.as_ref().is_some_and(|s| s.revision == rev) {
            return Ok(());
        }
        let project = self.sim_project();
        // Schnitt geändert, Stoff liegt schon: Lage übernehmen
        if let Some(old) = self.sim.as_mut()
            && old.draped()
            && self.pending_pose.is_none()
        {
            let x: Vec<Vec3> = old
                .positions()
                .iter()
                .map(|p| Vec3::from_slice(p))
                .collect();
            let prep =
                prepare_simulation_from(&project, &self.avatar, &old.project, &old.prep.mesh, &x);
            let solver = self.make_solver(&prep, &self.sdf)?;
            self.sim = Some(Sim {
                revision: rev,
                project,
                prep,
                solver,
            });
            return Ok(());
        }
        if self.pending_pose.is_none()
            && let Some(dress) = self.dressing_avatar()
        {
            let target = std::mem::replace(&mut self.avatar, dress);
            self.pending_pose = Some((target, self.prop.take()));
            self.sdf = Sdf::for_avatar(&self.avatar);
        }
        let prep = prepare_simulation_at(&project, &self.avatar, None);
        let solver = self.make_solver(&prep, &self.sdf)?;
        self.sim = Some(Sim {
            revision: rev,
            project,
            prep,
            solver,
        });
        Ok(())
    }

    /// Führt den drapierten Stoff auf eine neue Figur mit gleichem Netz mit.
    fn follow(&mut self, new: &AvatarData, prop: Option<Prop>) -> Result<bool, String> {
        let Some(sim) = self.sim.as_mut() else {
            return Ok(false);
        };
        if sim.revision != self.history.revision()
            || !sim.draped()
            || self.avatar.indices != new.indices
        {
            return Ok(false);
        }
        let Some(plan) = RefitPlan::from_body(&self.avatar.positions, new) else {
            return Ok(false);
        };
        let plan = plan.with_prop(prop);
        let x: Vec<Vec3> = sim
            .positions()
            .iter()
            .map(|p| Vec3::from_slice(p))
            .collect();
        let time = sim.solver.as_dyn().time();
        let project = sim.project.clone();
        let placeholder = Sdf::far(&plan.grid);
        let prep = prepare_simulation_at(&project, new, Some(&x));
        let mut solver = self.make_solver(&prep, &placeholder)?;
        solver.as_dyn().set_time(time);
        let sdf = refit_solver_with(
            solver.as_dyn(),
            &prep.setup,
            plan,
            REFIT_FRAMES_PER_STAGE,
            REFIT_SETTLE_FRAMES,
        )
        .ok_or("Stoff ließ sich nicht auf die neue Figur führen")?;
        self.sdf = sdf;
        self.sim = Some(Sim {
            revision: self.history.revision(),
            project,
            prep,
            solver,
        });
        Ok(true)
    }

    fn set_avatar(&mut self, avatar: AvatarData, prop: Option<Prop>) -> Result<bool, String> {
        self.pending_pose = None;
        let followed = self.follow(&avatar, prop.clone())?;
        if !followed {
            self.sdf = scene_sdf(&avatar, prop.as_ref());
            self.sim = None;
        }
        self.avatar = avatar;
        self.prop = prop;
        Ok(followed)
    }

    /// Ist der Stoff in der A-Pose angezogen, wechselt die Figur in die gewählte Haltung.
    fn pose_when_dressed(&mut self) -> Result<(), String> {
        if self.pending_pose.is_none() {
            return Ok(());
        }
        let sew = self.history.present().sim.sew_time as f32;
        let dressed = self
            .sim
            .as_mut()
            .is_some_and(|s| s.solver.as_dyn().time() >= sew + DRESS_SETTLE_S);
        if dressed && let Some((avatar, prop)) = self.pending_pose.take() {
            self.set_avatar(avatar, prop)?;
        }
        Ok(())
    }
}

impl Host for Studio {
    fn mode(&self) -> &'static str {
        "ohne Fenster"
    }

    fn history(&self) -> &History {
        &self.history
    }

    fn apply(&mut self, cmd: &Command) -> Result<(), String> {
        self.history.apply(cmd)
    }

    fn undo(&mut self) -> bool {
        let can = self.history.can_undo();
        self.history.undo();
        can
    }

    fn redo(&mut self) -> bool {
        let can = self.history.can_redo();
        self.history.redo();
        can
    }

    fn open(&mut self, project: Project, path: Option<PathBuf>) {
        self.history.replace(project);
        self.path = path;
        self.sim = None;
    }

    fn file_path(&self) -> Option<PathBuf> {
        self.path.clone()
    }

    fn set_file_path(&mut self, path: PathBuf) {
        self.path = Some(path);
    }

    fn set_figure(&mut self, params: HumanParams, with_prop: bool) -> Result<String, String> {
        let human = match self.human.take() {
            Some(mut h) if !h.needs_refit(&params) => {
                h.repose(&params);
                h
            }
            _ => build_human(&params),
        };
        let prop = if with_prop { prop_for(&human) } else { None };
        let avatar = human.avatar.clone();
        self.human = Some(human);
        self.with_prop = with_prop;
        let followed = self.set_avatar(avatar, prop.clone())?;
        let mut msg = format!("Figur: {}", self.avatar.name);
        if let Some(p) = &prop {
            msg.push_str(&format!(" mit {}", p.kind.label()));
        }
        if followed {
            msg.push_str("; der Stoff ist der Figur gefolgt");
        }
        Ok(msg)
    }

    fn load_figure(&mut self, path: &Path) -> Result<String, String> {
        let loaded = gs_export::avatar_file::load_avatar_file(path)?;
        self.human = None;
        self.set_avatar(loaded.avatar, None)?;
        Ok(loaded.info)
    }

    fn figure(&self) -> FigureInfo {
        FigureInfo {
            name: self.avatar.name.clone(),
            params: self.human.as_ref().map(|h| h.params.clone()),
            prop: self
                .pending_pose
                .as_ref()
                .and_then(|(_, p)| p.as_ref())
                .or(self.prop.as_ref())
                .map(|p| p.kind.label().to_string()),
            dressing: self.pending_pose.is_some(),
        }
    }

    fn set_backend(&mut self, gpu: bool) -> Result<String, String> {
        if gpu && !self.ensure_gpu() {
            return Err(format!("GPU nicht verfügbar ({})", self.adapter()));
        }
        if gpu != self.use_gpu {
            self.use_gpu = gpu;
            // Lage übernehmen: neuer Solver auf dem gleichen Stand
            if let Some(mut s) = self.sim.take() {
                let x = s.positions();
                let t = s.solver.as_dyn().time();
                let mut solver = self.make_solver(&s.prep, &self.sdf)?;
                solver.as_dyn().set_positions(&x);
                solver.as_dyn().set_time(t);
                s.solver = solver;
                self.sim = Some(s);
            }
        }
        Ok(if self.use_gpu {
            format!("Rechnet auf der GPU ({})", self.adapter())
        } else {
            "Rechnet auf der CPU (bitgleich wiederholbar)".into()
        })
    }

    fn step(&mut self, frames: usize) -> Result<(), String> {
        self.sync()?;
        let mut left = frames;
        while left > 0 {
            // in Häppchen, damit der Haltungswechsel zur rechten Zeit kommt
            let n = left.min(15);
            self.sim
                .as_mut()
                .expect("nach sync vorhanden")
                .solver
                .as_dyn()
                .step(n, 1.0 / 60.0);
            left -= n;
            self.pose_when_dressed()?;
            self.sync()?;
        }
        Ok(())
    }

    fn reset_simulation(&mut self) {
        if let Some((avatar, prop)) = self.pending_pose.take() {
            self.sdf = scene_sdf(&avatar, prop.as_ref());
            self.avatar = avatar;
            self.prop = prop;
        }
        self.sim = None;
    }

    fn snapshot(&mut self) -> Result<SimSnapshot<'_>, String> {
        let current = self
            .sim
            .as_ref()
            .is_some_and(|s| s.revision == self.history.revision());
        if self.sim.is_none() {
            self.sync()?;
        }
        let gpu = self.use_gpu;
        let sim = self.sim.as_mut().expect("eben gebaut");
        let x = sim.positions();
        let time = sim.solver.as_dyn().time();
        Ok(SimSnapshot {
            project: &sim.project,
            mesh: &sim.prep.mesh,
            setup: &sim.prep.setup,
            sdf: &self.sdf,
            avatar: &self.avatar,
            x,
            time,
            backend: if gpu { "GPU" } else { "CPU" },
            current,
        })
    }

    fn render(&mut self, view: &View) -> Result<image::RgbaImage, String> {
        if self.sim.is_none() {
            self.sync()?;
        }
        if !self.ensure_gpu() {
            return Err(format!("Bilder brauchen eine GPU ({})", self.adapter()));
        }
        if self.renderer.is_none() {
            let device = &self.gpu.as_ref().expect("eben geholt").device;
            self.renderer = Some(Renderer::new(device));
        }
        let (Some(ctx), Some(renderer)) = (&self.gpu, &self.renderer) else {
            return Err(format!("Bilder brauchen eine GPU ({})", self.adapter()));
        };
        let sim = self.sim.as_mut().expect("eben gebaut");
        let x = sim.solver.as_dyn().positions();
        let mesh = &sim.prep.mesh;
        let colors: Vec<[u8; 4]> = mesh
            .piece_of
            .iter()
            .map(|&p| piece_color(p as usize))
            .collect();
        let cloth = ClothGpu::new(
            renderer,
            &ctx.device,
            None,
            mesh.vertex_count(),
            &mesh.triangles,
            &mesh.seam_pairs,
            &colors,
        );
        cloth.upload(&ctx.queue, &x);
        let trims = TrimGpu::new(
            renderer,
            &ctx.device,
            &cloth,
            &build_trim_mesh(&sim.project, mesh),
        );
        let avatar = AvatarGpu::new(&ctx.device, &self.avatar);
        if let Some(paint) = &view.paint {
            cloth.set_colors(&ctx.queue, paint.cloth.as_deref());
            cloth.set_ghost(paint.ghost);
            if let Some((p, max)) = &paint.body_pressure {
                let c = gs_sim::maps::body_pressure_colors(
                    avatar.base_colors(),
                    self.avatar.overlay.as_deref(),
                    p,
                    *max,
                );
                avatar.set_colors(&ctx.queue, Some(&c));
                avatar.show_overlay(&ctx.queue, false);
            }
        }
        let prop = self
            .prop
            .as_ref()
            .map(|p| AvatarGpu::new(&ctx.device, &p.render_data(Vec3::ZERO)));
        Ok(renderer.capture(
            ctx,
            view.size,
            &view.camera,
            &Scene {
                avatar: Some(&avatar),
                prop: prop.as_ref(),
                cloth: Some(&cloth),
                trims: (!view.paint.as_ref().is_some_and(|p| p.ghost)).then_some(&trims),
                show_avatar: view.show_avatar,
            },
        ))
    }
}
