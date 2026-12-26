//! XPBD-Stoffsimulation mit vielen Teilschritten und Graphfärbung.
//!
//! [`CpuSolver`] ist die Referenz und der Rückfallweg (Farbgruppen parallel auf
//! allen Kernen), [`GpuSolver`] rechnet dieselben Schritte über wgpu
//! (DirectX 12, Vulkan, Metal) mit dem WGSL-Shader aus der Web-Fassung.

pub mod autofit;
mod cpu;
pub mod drape;
pub mod finishing;
mod gpu;
pub mod maps;
mod placement;
pub mod refit;
pub mod selfcol;
mod setup;
pub mod transfer;
pub mod wind;

pub use cpu::CpuSolver;
pub use gpu::{GpuContext, GpuSolver};
pub use placement::{SlotFrame, place_garment, slot_frame, wrap_point};
pub use setup::{
    BUCKLE_ANGLE_DEG, ConstraintKind, DAMPING_TAU, SETTLE_DAMPING, SETTLE_FADE, SETTLE_HOLD,
    SimSetup, build_sim_setup, color_constraints, color_hinges, fixed_vertices, folded_distance,
    grain_angle_of, gravity_scale, hinge_measure_at, hinge_weights, membrane_rest, pinned_vertices,
    seam_scale, settle_damping, visible_torn, weld_groups, weld_strength,
};
pub use wind::{Wind, wind_at};

use glam::Vec3;
use gs_avatar::{AvatarData, BodyFrames, Sdf, body_frames};
use gs_mesh::{GarmentMesh, build_garment_mesh};
use gs_model::Project;

/// Höchstgeschwindigkeit (m/s), verhindert Ausreißer bei groben Eingriffen.
pub const MAX_SPEED: f32 = 8.0;

/// Anteil der Geschwindigkeit, der bleibt, wenn ein Punkt die Richtung umkehrt.
/// Der Körperkontakt facht sonst ein dauerhaftes Zittern an, das sich über den
/// Stoff bis zum Saum fortpflanzt. Die Bremse wirkt nur bei genähter Kleidung und
/// erst, wenn fertig genäht und verschweißt ist: Fallen und Anziehen bleiben
/// unverändert, einzelne Stoffstücke (Fallversuch, Eichung) ebenso.
pub const REVERSAL_KEEP: f32 = 0.2;

/// Die Bremse wirkt nur unter dieser Geschwindigkeit (m/s): auf Zittern, nicht auf
/// echte Bewegung wie Fallen, Gleiten oder das Mitführen beim Figurwechsel.
pub const REVERSAL_SPEED: f32 = 0.1;

/// Gemeinsame Schnittstelle von CPU- und GPU-Solver.
pub trait Solver {
    fn kind(&self) -> &'static str;
    fn count(&self) -> usize;
    /// simulierte Zeit in Sekunden
    fn time(&self) -> f32;
    /// Rechnet `frames` Bilder zu je `frame_dt` Sekunden.
    fn step(&mut self, frames: usize, frame_dt: f32);
    /// Aktuelle Positionen (x, y, z, inverse Masse je Punkt). Der GPU-Solver liest dafür zurück.
    fn positions(&mut self) -> Vec<[f32; 4]>;
    /// Hält Punkt `index` an `target` fest (Ziehen mit der Maus); `None` lässt los.
    fn grab(&mut self, index: usize, target: Option<Vec3>);
    /// Hält Punkt `index` dauerhaft an `at` fest (Pin, Einfrieren); `None` gibt ihn frei.
    fn set_fixed(&mut self, index: usize, at: Option<Vec3>);
    /// Ersetzt die Positionen (x, y, z; die inverse Masse des Solvers bleibt) und setzt die
    /// Geschwindigkeiten auf null.
    fn set_positions(&mut self, x: &[[f32; 4]]);
    /// Tauscht das Abstandsfeld der Figur. Der GPU-Solver kann das nur bei gleichem Gitter
    /// und liefert sonst `false` (dann neu aufbauen).
    fn set_body(&mut self, sdf: &Sdf) -> bool;
    /// Setzt die simulierte Zeit (z. B. nach dem Nähen, damit die Nähte geschlossen bleiben).
    fn set_time(&mut self, t: f32);
    /// Wind für die Vorschau (Vorgabe: windstill).
    fn set_wind(&mut self, wind: Wind);
    /// Gerissene Dreiecke (je Dreieck des Netzes); leer, wenn nichts reißen kann.
    fn torn(&mut self) -> Vec<bool> {
        Vec::new()
    }
}

/// Datenmodell -> Netz -> Ausgangslage -> Solver-Eingabe.
pub struct Prepared {
    pub mesh: GarmentMesh,
    pub body: BodyFrames,
    pub initial: Vec<Vec3>,
    pub setup: SimSetup,
}

pub fn prepare_simulation(project: &Project, avatar: &AvatarData) -> Prepared {
    prepare_simulation_at(project, avatar, None)
}

/// Wie [`prepare_simulation`], aber mit vorgegebener Ausgangslage (etwa dem schon
/// simulierten Stoff), wenn sie zum Netz passt.
pub fn prepare_simulation_at(
    project: &Project,
    avatar: &AvatarData,
    start: Option<&[Vec3]>,
) -> Prepared {
    let mesh = build_garment_mesh(project);
    let body = body_frames(avatar);
    let mut initial = match start {
        Some(s) if s.len() == mesh.vertex_count() => s.to_vec(),
        _ => place_garment(project, &mesh, &body),
    };
    for (v, target) in pinned_vertices(project, &mesh) {
        initial[v as usize] = target;
    }
    let setup = build_sim_setup(project, &mesh, &initial);
    Prepared {
        mesh,
        body,
        initial,
        setup,
    }
}

/// Kennzahlen eines Simulationsstands (für Tests und die Statusleiste).
#[derive(Clone, Copy, Debug, Default)]
pub struct Metrics {
    /// mittlerer und größter Abstand der Nahtpaare (m)
    pub seam_mean: f32,
    pub seam_max: f32,
    /// mittlere und größte relative Dehnung entlang der Fäden (Kette, Schuss; bei
    /// Kantenfedern entlang der Kante)
    pub strain_mean: f32,
    pub strain_max: f32,
    /// Punkte innerhalb der Figur und kleinster Abstand zur Figur (m)
    pub inside: usize,
    pub min_body_dist: f32,
    pub min_y: f32,
}

pub fn metrics(setup: &SimSetup, x: &[[f32; 4]], sdf: &Sdf) -> Metrics {
    let mut m = Metrics {
        min_body_dist: f32::INFINITY,
        min_y: f32::INFINITY,
        ..Default::default()
    };
    let (mut n_seam, mut n_stretch) = (0, 0);
    for (k, [a, b]) in setup.pairs.iter().enumerate() {
        let (pa, pb) = (
            Vec3::from_slice(&x[*a as usize]),
            Vec3::from_slice(&x[*b as usize]),
        );
        let d = pa.distance(pb);
        let prm = setup.params[k];
        match ConstraintKind::from_f32(prm[2]) {
            ConstraintKind::Seam => {
                m.seam_max = m.seam_max.max(d);
                m.seam_mean += d;
                n_seam += 1;
            }
            ConstraintKind::Stretch => {
                // Kantenfedern (Gummizug, Kräuseln)
                let s = (d - prm[0]).abs() / prm[0];
                m.strain_max = m.strain_max.max(s);
                m.strain_mean += s;
                n_stretch += 1;
            }
            ConstraintKind::Bend
            | ConstraintKind::Spread
            | ConstraintKind::Fill
            | ConstraintKind::Cord => {}
        }
    }
    // Membran: Dehnung entlang der Fäden (Kette und Schuss); Schub ist keine Dehnung
    for (t, d) in setup.membranes.iter().zip(&setup.membrane_inv) {
        let p = |v: u32| Vec3::from_slice(&x[v as usize]);
        let (e1, e2) = (p(t[1]) - p(t[0]), p(t[2]) - p(t[0]));
        for f in [e1 * d[0] + e2 * d[2], e1 * d[1] + e2 * d[3]] {
            let s = (f.length() - 1.0).abs();
            m.strain_max = m.strain_max.max(s);
            m.strain_mean += s;
            n_stretch += 1;
        }
    }
    m.seam_mean /= n_seam.max(1) as f32;
    m.strain_mean /= n_stretch.max(1) as f32;
    for p in x {
        let d = sdf.value(Vec3::from_slice(p));
        m.min_body_dist = m.min_body_dist.min(d + sdf.skin);
        // „in der Figur“ heißt im echten Körper, nicht nur im Zuschlag darüber
        if d < -sdf.skin {
            m.inside += 1;
        }
        m.min_y = m.min_y.min(p[1]);
    }
    m
}
