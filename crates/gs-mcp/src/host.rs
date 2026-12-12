//! Was die Werkzeuge vom Programm brauchen: das eigene Studio ohne Fenster und die
//! laufende Desktop-App bieten beide diese Schnittstelle.

use gs_avatar::human::HumanParams;
use gs_avatar::{AvatarData, Sdf};
use gs_mesh::GarmentMesh;
use gs_model::{Command, History, Project};
use gs_render::OrbitCamera;
use gs_sim::SimSetup;
use std::path::{Path, PathBuf};

/// Kamera und Bildgröße für [`Host::render`].
#[derive(Clone, Debug)]
pub struct View {
    pub camera: OrbitCamera,
    pub size: [u32; 2],
    pub show_avatar: bool,
    /// Farben einer Auswertungskarte statt der Teilefarben
    pub paint: Option<MapPaint>,
}

/// Farben einer Auswertungskarte für ein Bild.
#[derive(Clone, Debug, Default)]
pub struct MapPaint {
    /// Farbe je Stoffpunkt (Dehnung, Spannung, Passform)
    pub cloth: Option<Vec<[u8; 3]>>,
    /// Druck je Figurpunkt (kPa) und oberes Ende der Skala; der Host färbt die Figur
    /// damit ein (`gs_sim::maps::body_pressure_colors`)
    pub body_pressure: Option<(Vec<f32>, f32)>,
    /// Stoff durchscheinend zeigen (Druck)
    pub ghost: bool,
}

/// Die aktuelle Figur.
#[derive(Clone, Debug)]
pub struct FigureInfo {
    pub name: String,
    /// Einstellungen der Menschenfigur (`None` bei einer geladenen Figurdatei)
    pub params: Option<HumanParams>,
    /// Stuhl oder Fahrrad als Kollisionskörper
    pub prop: Option<String>,
    /// Der Stoff wird noch in der A-Pose angezogen; danach wechselt die Figur in die Haltung.
    pub dressing: bool,
}

/// Stand der Simulation, gebaut aus [`SimSnapshot::project`] (der aktiven Größe).
pub struct SimSnapshot<'a> {
    pub project: &'a Project,
    pub mesh: &'a GarmentMesh,
    pub setup: &'a SimSetup,
    pub sdf: &'a Sdf,
    pub avatar: &'a AvatarData,
    /// Punktlagen (x, y, z, inverse Masse)
    pub x: Vec<[f32; 4]>,
    /// simulierte Zeit in Sekunden
    pub time: f32,
    /// „GPU“ oder „CPU“
    pub backend: &'static str,
    /// Die Simulation gehört zum aktuellen Projektstand (sonst wird sie beim nächsten
    /// Rechenschritt neu aufgebaut).
    pub current: bool,
}

pub trait Host {
    /// „ohne Fenster“ oder „App“
    fn mode(&self) -> &'static str;
    fn history(&self) -> &History;
    fn apply(&mut self, cmd: &Command) -> Result<(), String>;
    fn undo(&mut self) -> bool;
    fn redo(&mut self) -> bool;
    /// Ersetzt das Projekt (neue Simulation).
    fn open(&mut self, project: Project, path: Option<PathBuf>);
    fn file_path(&self) -> Option<PathBuf>;
    fn set_file_path(&mut self, path: PathBuf);
    /// Menschenfigur aus Einstellungen. Liegt schon simulierter Stoff auf der Figur,
    /// folgt er ihr.
    fn set_figure(&mut self, params: HumanParams, with_prop: bool) -> Result<String, String>;
    /// Figur aus einer Datei (OBJ, GLB, FBX, …).
    fn load_figure(&mut self, path: &Path) -> Result<String, String>;
    fn figure(&self) -> FigureInfo;
    /// Rechnet auf der GPU (`true`) oder CPU. Die CPU rechnet bitgleich wiederholbar.
    fn set_backend(&mut self, gpu: bool) -> Result<String, String>;
    /// Übernimmt Änderungen am Projekt und rechnet `frames` Bilder zu 1/60 s.
    fn step(&mut self, frames: usize) -> Result<(), String>;
    /// Verwirft die Simulation; der Stoff wird beim nächsten Schritt neu angelegt.
    fn reset_simulation(&mut self);
    /// Aktueller Stand (baut die Simulation bei Bedarf auf, rechnet aber nicht).
    fn snapshot(&mut self) -> Result<SimSnapshot<'_>, String>;
    fn render(&mut self, view: &View) -> Result<image::RgbaImage, String>;
}

/// Größte Verschiebung eines freien Punkts zwischen zwei Ständen (m).
pub fn rest_motion(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    a.iter()
        .zip(b)
        .filter(|(p, _)| p[3] > 0.0)
        .map(|(p, q)| {
            let d = [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
        })
        .fold(0.0, f32::max)
}
