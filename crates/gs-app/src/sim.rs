//! Simulation im Programm: wählt GPU oder CPU, hält Stoffpuffer und Kennzahlen.

use glam::Vec3;
use gs_avatar::{AvatarData, Sdf};
use gs_mesh::build_display_trim_mesh as build_trim_mesh;
use gs_model::{PieceState, Project, serialize_project};
use gs_render::{ClothGpu, Renderer, TrimGpu, piece_color};
use gs_sim::refit::{RefitPlan, RefitRun, RefitStep};
use gs_sim::transfer::prepare_simulation_from;
use gs_sim::{
    CpuSolver, GpuContext, GpuSolver, Metrics, Prepared, Solver, metrics, pinned_vertices,
    prepare_simulation_at,
};
use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Backend {
    Gpu,
    Cpu,
}

// Es gibt je Simulation genau einen Löser; Boxen brächte nichts.
#[allow(clippy::large_enum_variant)]
pub enum AnySolver {
    Gpu(GpuSolver),
    Cpu(CpuSolver),
}

impl AnySolver {
    pub fn as_dyn(&mut self) -> &mut dyn Solver {
        match self {
            AnySolver::Gpu(s) => s,
            AnySolver::Cpu(s) => s,
        }
    }
}

/// Alles am Projekt außer Pins und Einfrieren. Ändert sich nur das, wird die
/// laufende Simulation angepasst statt neu aufgebaut.
pub fn structure_key(project: &Project) -> String {
    let mut p = project.clone();
    p.pins.clear();
    // Farben und Druckmotive ändern nur die Darstellung
    p.design = Default::default();
    // Maßpunkte messen nur
    p.measures.clear();
    p.colorways.clear();
    p.animation.clear();
    p.bom_prices.clear();
    p.trims = sim_trims(project);
    for pc in &mut p.pieces {
        if pc.state == PieceState::Frozen {
            pc.state = PieceState::Active;
        }
    }
    serialize_project(&p)
}

/// Der Teil des Zubehörs, der die Simulation betrifft (Lage, Gewicht, Verbindungen).
/// Farben, Formen und Steppnähte ändern nur die Darstellung.
fn sim_trims(project: &Project) -> gs_model::Trims {
    let mut t = project.trims.clone();
    t.topstitches.clear();
    for b in &mut t.buttons {
        b.color = [0; 3];
        b.style = Default::default();
        b.thickness = 0.0;
    }
    for h in &mut t.buttonholes {
        h.color = [0; 3];
        h.length = 0.0;
        h.angle = 0.0;
    }
    for x in &mut t.pipings {
        x.color = [0; 3];
        x.caps = false;
    }
    for l in &mut t.lacings {
        l.color = [0; 3];
        l.eyelet_color = [0; 3];
    }
    for h in &mut t.hook_loops {
        h.color = [0; 3];
    }
    for z in &mut t.zippers {
        z.teeth_color = [0; 3];
        z.tape_color = [0; 3];
        z.width = 0.0;
        z.metal = false;
    }
    t
}

/// Festgehaltene Punkte: Pin mit Ziel oder eingefroren an der aktuellen Lage (`None`).
fn fixed_map(project: &Project, prep: &Prepared) -> HashMap<u32, Option<Vec3>> {
    let mut out = HashMap::new();
    for info in &prep.mesh.pieces {
        if project.pieces[info.piece_index].state == PieceState::Frozen {
            for v in info.vertex_start..info.vertex_start + info.vertex_count {
                out.insert(v as u32, None);
            }
        }
    }
    for (v, target) in pinned_vertices(project, &prep.mesh) {
        out.insert(v, Some(target));
    }
    out
}

pub struct Simulation {
    pub prep: Prepared,
    pub structure: String,
    /// Projektstand, aus dem diese Simulation gebaut wurde
    pub built_from: Project,
    /// Lage aus einer drapierten Simulation übernommen (Zeit beginnt wieder bei 0)
    pub followed: bool,
    fixed: HashMap<u32, Option<Vec3>>,
    pub solver: AnySolver,
    pub cloth: ClothGpu,
    /// Zubehör auf dem Stoff und der Stand, aus dem es gebaut ist
    pub trims: TrimGpu,
    trims_from: gs_model::Trims,
    pub running: bool,
    pub metrics: Option<Metrics>,
    /// Rechenzeit des letzten Bildes (CPU) bzw. Zeit für das Einreihen (GPU), ms
    pub step_ms: f32,
    pub frames: u64,
    /// laufender Übergang auf eine neue Figur
    pub refit: Option<RefitRun>,
    /// Gehgeschwindigkeit (m/s) für den Fahrtwind, solange die Figur geht
    pub walk_speed: f32,
    /// läuft die Simulation nach dem Übergang weiter?
    resume: bool,
    /// Aufnahme für Animations-Caches: Punktlagen mit 30 Bildern je Sekunde
    pub recording: Option<Vec<Vec<[f32; 4]>>>,
    /// gerissene Dreiecke (leer, solange nichts reißt)
    pub torn: Vec<bool>,
    torn_count: usize,
    /// Zahl gerissener Dreiecke, sobald sie sich nicht mehr ändert (dann wird die
    /// Oberfläche mit ausgefransten Risskanten neu gebacken)
    pub torn_settled: usize,
}

/// Höchstens so viele Bilder nimmt eine Aufnahme auf (60 s bei 30 Bildern/s).
pub const MAX_RECORDED_FRAMES: usize = 1800;

/// Bilder je Stufe und Nachlauf beim Übergang auf eine neue Figur.
pub const REFIT_FRAMES_PER_STAGE: usize = 6;
pub const REFIT_SETTLE_FRAMES: usize = 30;

/// Gehen: Phasen eines Doppelschritts und Bilder je Phase (ein Doppelschritt ≈ 1,2 s).
pub const WALK_PHASES: usize = 18;
/// Animation: Bilder (je 1/60 s) zwischen zwei berechneten Körperformen.
pub const ANIMATION_FRAMES_PER_STAGE: usize = 4;
pub const WALK_FRAMES_PER_PHASE: usize = 4;
/// Dauer eines Doppelschritts (s) bei 60 Simulationsbildern je Sekunde
pub const WALK_CYCLE_SECONDS: f32 = (WALK_PHASES * WALK_FRAMES_PER_PHASE) as f32 / 60.0;

/// Was ein Bild für die Darstellung der Figur bedeutet.
pub enum Advanced {
    Nothing,
    /// Figur des Übergangs hat eine neue Zwischenform
    Body,
    /// Übergang fertig
    RefitDone,
}

impl Simulation {
    /// `start`: Ausgangslage des Stoffes (sonst um die Figur gelegt).
    pub fn new(
        project: &Project,
        avatar: &AvatarData,
        sdf: &Sdf,
        start: Option<&[Vec3]>,
        ctx: &GpuContext,
        renderer: &Renderer,
        backend: Backend,
    ) -> Result<Self, String> {
        Self::from_prepared(
            prepare_simulation_at(project, avatar, start),
            project,
            sdf,
            ctx,
            renderer,
            backend,
        )
    }

    /// Neue Simulation für einen geänderten Schnitt, die die Lage des schon
    /// drapierten Stoffs aus `old` übernimmt.
    pub fn following(
        old: &mut Simulation,
        project: &Project,
        avatar: &AvatarData,
        sdf: &Sdf,
        ctx: &GpuContext,
        renderer: &Renderer,
        backend: Backend,
    ) -> Result<Self, String> {
        let x: Vec<Vec3> = old
            .positions()
            .iter()
            .map(|p| Vec3::from_slice(p))
            .collect();
        let prep = prepare_simulation_from(project, avatar, &old.built_from, &old.prep.mesh, &x);
        let mut s = Self::from_prepared(prep, project, sdf, ctx, renderer, backend)?;
        s.followed = true;
        Ok(s)
    }

    fn from_prepared(
        prep: Prepared,
        project: &Project,
        sdf: &Sdf,
        ctx: &GpuContext,
        renderer: &Renderer,
        backend: Backend,
    ) -> Result<Self, String> {
        let colors: Vec<[u8; 4]> = prep
            .mesh
            .piece_of
            .iter()
            .map(|&p| piece_color(p as usize))
            .collect();
        let n = prep.setup.count;
        let (solver, cloth) = match backend {
            Backend::Gpu => {
                let s = GpuSolver::new(ctx, prep.setup.clone(), sdf)?;
                let cloth = ClothGpu::new(
                    renderer,
                    &ctx.device,
                    Some(s.particles_buffer()),
                    n,
                    &prep.mesh.triangles,
                    &prep.mesh.seam_pairs,
                    &colors,
                );
                (AnySolver::Gpu(s), cloth)
            }
            Backend::Cpu => {
                let s = CpuSolver::new(prep.setup.clone(), sdf.clone());
                let cloth = ClothGpu::new(
                    renderer,
                    &ctx.device,
                    None,
                    n,
                    &prep.mesh.triangles,
                    &prep.mesh.seam_pairs,
                    &colors,
                );
                cloth.upload(&ctx.queue, s.x());
                (AnySolver::Cpu(s), cloth)
            }
        };
        let trims = TrimGpu::new(
            renderer,
            &ctx.device,
            &cloth,
            &build_trim_mesh(project, &prep.mesh),
        );
        Ok(Self {
            trims,
            trims_from: project.trims.clone(),
            structure: structure_key(project),
            built_from: project.clone(),
            followed: false,
            fixed: fixed_map(project, &prep),
            prep,
            solver,
            cloth,
            running: false,
            metrics: None,
            step_ms: 0.0,
            frames: 0,
            refit: None,
            walk_speed: 0.0,
            resume: false,
            recording: None,
            torn: Vec::new(),
            torn_count: 0,
            torn_settled: 0,
        })
    }

    /// Ist der Stoff schon simuliert (dann folgt er einer neuen Figur, statt neu angelegt
    /// zu werden)?
    pub fn draped(&mut self) -> bool {
        self.refit.is_some() || self.followed || self.solver.as_dyn().time() > 0.0
    }

    /// Startet den Übergang; die Simulation muss auf dem Gitter des Plans aufgebaut sein.
    pub fn start_refit(&mut self, plan: RefitPlan, time: f32, resume: bool) {
        self.solver.as_dyn().set_time(time);
        self.refit = Some(RefitRun::start(
            plan,
            &self.prep.setup,
            REFIT_FRAMES_PER_STAGE,
            REFIT_SETTLE_FRAMES,
        ));
        self.resume = resume;
        self.running = true;
    }

    /// Startet das Gehen auf der Stelle (Plan aus `RefitPlan::cycle`); die Simulation muss
    /// auf dem Gitter des Plans aufgebaut sein.
    pub fn start_walk(&mut self, plan: RefitPlan, loop_from: usize, time: f32, speed: f32) {
        self.walk_speed = speed;
        self.solver.as_dyn().set_time(time);
        self.refit = Some(RefitRun::looping(
            plan,
            &self.prep.setup,
            WALK_FRAMES_PER_PHASE,
            loop_from,
        ));
        self.resume = true;
        self.running = true;
    }

    /// Animation starten (siehe [`RefitRun::animate`]).
    pub fn start_animation(&mut self, plan: RefitPlan, start: usize, time: f32) {
        self.walk_speed = 0.0;
        self.solver.as_dyn().set_time(time);
        self.refit = Some(RefitRun::animate(
            plan,
            &self.prep.setup,
            ANIMATION_FRAMES_PER_STAGE,
            start,
            0,
        ));
        self.resume = true;
        self.running = true;
    }

    /// Läuft gerade eine Animation?
    pub fn animating(&self) -> bool {
        self.refit.as_ref().is_some_and(|r| r.is_animation())
    }

    /// Geht die Figur gerade?
    pub fn walking(&self) -> bool {
        self.refit.as_ref().is_some_and(|r| r.is_looping())
    }

    /// Soll die Simulation nach einem laufenden Übergang weiterlaufen?
    pub fn resume_after_refit(&self) -> bool {
        if self.refit.is_some() {
            self.resume
        } else {
            self.running
        }
    }

    /// Ein Bild weiterrechnen.
    pub fn advance(&mut self, ctx: &GpuContext, sdf: &Sdf) -> Advanced {
        let mut out = Advanced::Nothing;
        if let Some(r) = &mut self.refit {
            match r.tick(self.solver.as_dyn()) {
                RefitStep::Wait => return out,
                RefitStep::Step => {}
                RefitStep::Stage(_) => out = Advanced::Body,
                RefitStep::Done => {
                    self.refit = None;
                    self.running = self.resume;
                    self.update_metrics(sdf);
                    return Advanced::RefitDone;
                }
            }
        }
        let t0 = Instant::now();
        self.solver.as_dyn().step(1, 1.0 / 60.0);
        if let AnySolver::Cpu(s) = &self.solver {
            self.cloth.upload(&ctx.queue, s.x());
        }
        self.step_ms = self.step_ms * 0.9 + t0.elapsed().as_secs_f32() * 1000.0 * 0.1;
        self.frames += 1;
        if self.frames.is_multiple_of(2)
            && self
                .recording
                .as_ref()
                .is_some_and(|r| r.len() < MAX_RECORDED_FRAMES)
        {
            let x = self.solver.as_dyn().positions();
            if let Some(r) = self.recording.as_mut() {
                r.push(x);
            }
        }
        // Reißen: gerissene Dreiecke regelmäßig ausblenden
        if self.frames.is_multiple_of(6) {
            self.sync_torn(ctx);
        }
        // beim Gehen passt das Abstandsfeld der stehenden Figur nicht
        if self.frames.is_multiple_of(30) && !self.walking() && !self.animating() {
            self.update_metrics(sdf);
        }
        out
    }

    /// Netz für die Ausgabe: ohne gerissene Dreiecke.
    pub fn export_mesh(&self) -> std::borrow::Cow<'_, gs_mesh::GarmentMesh> {
        let mesh = &self.prep.mesh;
        if !self.torn.iter().any(|&t| t) {
            return std::borrow::Cow::Borrowed(mesh);
        }
        let out = mesh.without_triangles(&self.torn);
        std::borrow::Cow::Owned(out)
    }

    /// Liest gerissene Dreiecke aus dem Solver und blendet sie in der Ansicht aus.
    pub fn sync_torn(&mut self, ctx: &GpuContext) {
        let raw = self.solver.as_dyn().torn();
        if raw.is_empty() {
            return;
        }
        let count = raw.iter().filter(|&&t| t).count();
        if count != self.torn_count {
            self.torn_count = count;
            let torn = gs_sim::visible_torn(&self.prep.mesh.triangles, &raw);
            self.cloth.set_torn(&ctx.queue, &torn);
            self.torn = torn;
        } else {
            self.torn_settled = count;
        }
    }

    pub fn update_metrics(&mut self, sdf: &Sdf) {
        let x = self.solver.as_dyn().positions();
        self.metrics = Some(metrics(&self.prep.setup, &x, sdf));
    }

    pub fn grab(&mut self, ctx: &GpuContext, index: usize, target: Option<Vec3>) {
        self.solver.as_dyn().grab(index, target);
        if let AnySolver::Cpu(s) = &self.solver {
            self.cloth.upload(&ctx.queue, s.x());
        }
    }

    /// Übernimmt geänderte Pins und eingefrorene Teile in die laufende Simulation.
    pub fn sync_fixed(&mut self, project: &Project, ctx: &GpuContext) {
        let new = fixed_map(project, &self.prep);
        let x = self.solver.as_dyn().positions();
        let solver = self.solver.as_dyn();
        for (&v, &old) in &self.fixed {
            if !new.contains_key(&v) {
                solver.set_fixed(v as usize, None);
            } else if new[&v] != old && new[&v].is_none() {
                // Pin entfernt, Teil bleibt eingefroren: an der aktuellen Lage halten
                solver.set_fixed(v as usize, Some(Vec3::from_slice(&x[v as usize])));
            }
        }
        for (&v, &target) in &new {
            if self.fixed.get(&v) != Some(&target)
                && (target.is_some() || !self.fixed.contains_key(&v))
            {
                let at = target.unwrap_or_else(|| Vec3::from_slice(&x[v as usize]));
                solver.set_fixed(v as usize, Some(at));
            }
        }
        self.fixed = new;
        if let AnySolver::Cpu(s) = &self.solver {
            self.cloth.upload(&ctx.queue, s.x());
        }
    }

    /// Übernimmt geändertes Zubehör, wenn nur seine Darstellung betroffen ist.
    pub fn sync_trims(&mut self, project: &Project, ctx: &GpuContext, renderer: &Renderer) {
        if project.trims == self.trims_from {
            return;
        }
        self.trims = TrimGpu::new(
            renderer,
            &ctx.device,
            &self.cloth,
            &build_trim_mesh(project, &self.prep.mesh),
        );
        self.trims_from = project.trims.clone();
        self.built_from.trims = project.trims.clone();
    }

    pub fn positions(&mut self) -> Vec<[f32; 4]> {
        self.solver.as_dyn().positions()
    }

    pub fn time(&mut self) -> f32 {
        self.solver.as_dyn().time()
    }
}
