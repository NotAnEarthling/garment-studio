//! Fallversuch nach Cusick: eine runde Stoffprobe (30 cm) liegt mittig auf einem
//! Teller (18 cm) und fällt an den Seiten herab. Der Fallkoeffizient
//! (Schattenfläche − Tellerfläche) / (Probenfläche − Tellerfläche) und die Zahl
//! der Falten beschreiben, wie ein Stoff fällt; derselbe Versuch lässt sich in
//! anderen Programmen nachstellen und vergleichen.

use crate::{CpuSolver, Solver, build_sim_setup};
use glam::Vec3;
use gs_avatar::{Arm, AvatarData, Landmarks, Sdf, bake_sdf};
use gs_mesh::build_garment_mesh;
use gs_model::presets::{empty_project, rectangle_piece};
use gs_model::{Fabric, OutlinePoint, Project};

/// Probenradius und Tellerradius (m), Tellerhöhe (m).
pub const SAMPLE_RADIUS: f32 = 0.15;
pub const DISC_RADIUS: f32 = 0.09;
pub const DISC_HEIGHT: f32 = 0.5;

/// Säule mit Teller als Kollisionskörper.
pub fn drape_stand() -> AvatarData {
    let seg = 96;
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    for ring in 0..2 {
        let y = if ring == 0 { 0.0 } else { DISC_HEIGHT };
        for s in 0..seg {
            let t = std::f32::consts::TAU * s as f32 / seg as f32;
            positions.push(Vec3::new(DISC_RADIUS * t.cos(), y, DISC_RADIUS * t.sin()));
        }
    }
    let top = positions.len() as u32;
    positions.push(Vec3::new(0.0, DISC_HEIGHT, 0.0));
    let bottom = positions.len() as u32;
    positions.push(Vec3::ZERO);
    for s in 0..seg as u32 {
        let n = (s + 1) % seg as u32;
        let (a, b, c, d) = (s, n, s + seg as u32, n + seg as u32);
        indices.extend([a, c, b, b, c, d]);
        indices.extend([top, d, c]);
        indices.extend([bottom, a, b]);
    }
    let arm = Arm {
        shoulder: Vec3::new(0.0, DISC_HEIGHT, 0.0),
        elbow: Vec3::new(0.0, DISC_HEIGHT - 0.1, 0.0),
    };
    AvatarData {
        name: "Fallversuch".into(),
        positions,
        indices,
        skin: None,
        landmarks: Landmarks {
            shoulder_y: DISC_HEIGHT,
            torso_center: [0.0, 0.0],
            torso_radius: DISC_RADIUS,
            arm_left: arm,
            arm_right: arm,
            arm_radius: 0.02,
        },
        colors: None,
        parts: Vec::new(),
        overlay: None,
    }
}

/// Feines Abstandsfeld für den Teller (Kante auf wenige Millimeter genau).
pub fn drape_sdf(stand: &AvatarData) -> Sdf {
    bake_sdf(&stand.positions, &stand.indices, 0.003, 0.03, 3.0)
}

/// Projekt mit einer runden Probe aus `fabric` (Netzweite in mm).
pub fn drape_project(fabric: &Fabric, resolution: f64) -> Project {
    let mut p = empty_project();
    p.name = format!("Fallversuch {}", fabric.name);
    p.fabrics = vec![fabric.clone()];
    let mut piece = rectangle_piece("probe", "Probe", 1.0, 1.0, 0.0, 0.0);
    let r = SAMPLE_RADIUS as f64 * 1000.0;
    let n = 64;
    piece.outline = (0..n)
        .map(|k| {
            let t = std::f64::consts::TAU * k as f64 / n as f64;
            OutlinePoint::corner(r * t.cos(), r * t.sin())
        })
        .collect();
    piece.fabric_id = fabric.id.clone();
    piece.resolution = resolution;
    p.pieces.push(piece);
    p.sim.sew_time = 0.0;
    p
}

#[derive(Clone, Debug)]
pub struct DrapeResult {
    /// Fallkoeffizient 0 (hängt senkrecht) bis 1 (bleibt flach)
    pub coefficient: f32,
    /// Zahl der Falten (Wellenberge des Umrisses)
    pub nodes: usize,
    /// Radius des Schattens je 5°-Sektor (m)
    pub profile: Vec<f32>,
    pub positions: Vec<[f32; 4]>,
}

/// Schattenumriss: größter Abstand zur Achse je Sektor.
pub fn evaluate_drape(x: &[[f32; 4]]) -> DrapeResult {
    let bins = 72;
    let mut prof = vec![0f32; bins];
    for p in x {
        let a = p[2].atan2(p[0]).rem_euclid(std::f32::consts::TAU);
        let b = ((a / std::f32::consts::TAU * bins as f32) as usize).min(bins - 1);
        prof[b] = prof[b].max(p[0].hypot(p[2]));
    }
    // leere Sektoren aus den Nachbarn füllen
    for k in 0..bins {
        if prof[k] == 0.0 {
            prof[k] = prof[(k + bins - 1) % bins].max(prof[(k + 1) % bins]);
        }
    }
    let dt = std::f32::consts::TAU / bins as f32;
    let shadow: f32 = prof.iter().map(|r| 0.5 * r * r * dt).sum();
    let disc = std::f32::consts::PI * DISC_RADIUS * DISC_RADIUS;
    let sample = std::f32::consts::PI * SAMPLE_RADIUS * SAMPLE_RADIUS;
    let coefficient = ((shadow - disc) / (sample - disc)).clamp(0.0, 1.0);
    // Falten: Wellenberge im geglätteten Umriss, die deutlich herausragen
    let smooth: Vec<f32> = (0..bins)
        .map(|k| (prof[(k + bins - 1) % bins] + prof[k] + prof[(k + 1) % bins]) / 3.0)
        .collect();
    let mean = smooth.iter().sum::<f32>() / bins as f32;
    let nodes = (0..bins)
        .filter(|&k| {
            let (l, c, r) = (
                smooth[(k + bins - 1) % bins],
                smooth[k],
                smooth[(k + 1) % bins],
            );
            c > l && c >= r && c > mean + 0.003
        })
        .count();
    DrapeResult {
        coefficient,
        nodes,
        profile: prof,
        positions: x.to_vec(),
    }
}

/// Startlage: flach über dem Teller, leicht gedreht, damit die Falten nicht
/// vom Netz vorgegeben werden.
pub fn drape_initial(project: &Project) -> (gs_mesh::GarmentMesh, Vec<Vec3>) {
    let mesh = build_garment_mesh(project);
    let y0 = DISC_HEIGHT + project.fabrics[0].thickness as f32 / 1000.0 + 0.002;
    let initial = mesh
        .rest2d
        .iter()
        .map(|p| Vec3::new(p[0] as f32 / 1000.0, y0, -p[1] as f32 / 1000.0))
        .collect();
    (mesh, initial)
}

/// Fallversuch auf der CPU über `seconds` Sekunden.
pub fn run_drape_cpu(fabric: &Fabric, resolution: f64, seconds: f32) -> DrapeResult {
    let project = drape_project(fabric, resolution);
    let (mesh, initial) = drape_initial(&project);
    let setup = build_sim_setup(&project, &mesh, &initial);
    let stand = drape_stand();
    let mut solver = CpuSolver::new(setup, drape_sdf(&stand));
    solver.step((seconds * 60.0).round() as usize, 1.0 / 60.0);
    evaluate_drape(&solver.positions())
}
