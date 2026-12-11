//! Avatar: Figur in Ruhelage (Meter, y nach oben, Blick in +z), Skelett,
//! Bezugspunkte zum Platzieren und das Abstandsfeld für die Kollision.

mod body;
pub mod human;
mod import;
mod mannequin;
pub mod props;
mod sdf;

pub use body::{BodyFrames, BodyRing, Limb, body_frames};
pub use import::{estimate_landmarks, load_avatar_glb, load_avatar_gltf};
pub use mannequin::build_mannequin;
pub use sdf::{Sdf, SdfGrid, bake_sdf, bake_sdf_on};

use glam::Vec3;

#[derive(Clone, Debug)]
pub struct Bone {
    pub name: String,
    /// Index des Elternknochens, `None` für Wurzeln
    pub parent: Option<usize>,
    /// lokale Ruhelage relativ zum Elternknochen
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    /// inverse Bindematrix, spaltenweise (glTF-Konvention)
    pub inverse_bind: [f32; 16],
}

#[derive(Clone, Debug)]
pub struct Skin {
    pub bones: Vec<Bone>,
    /// 4 Knochenindizes je Punkt
    pub joints: Vec<[u16; 4]>,
    /// 4 Gewichte je Punkt, Summe 1
    pub weights: Vec<[f32; 4]>,
}

#[derive(Clone, Copy, Debug)]
pub struct Arm {
    pub shoulder: Vec3,
    pub elbow: Vec3,
}

/// Bezugspunkte zum Platzieren der Schnittteile.
#[derive(Clone, Copy, Debug)]
pub struct Landmarks {
    /// Höhe der Schulteroberkante (m)
    pub shoulder_y: f32,
    /// Mittelachse des Rumpfes in x und z
    pub torso_center: [f32; 2],
    /// Radius des Zylinders, um den Rumpfteile gelegt werden
    pub torso_radius: f32,
    pub arm_left: Arm,
    pub arm_right: Arm,
    pub arm_radius: f32,
}

/// Art einer Oberfläche für die Darstellung.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceKind {
    /// schlichte Puppe ohne Hautdarstellung
    Plain,
    Skin,
    Eye,
}

/// Bereich der Dreiecksliste mit einer Oberflächenart.
#[derive(Clone, Copy, Debug)]
pub struct SurfacePart {
    pub kind: SurfaceKind,
    pub first_index: u32,
    pub index_count: u32,
}

/// Figur in Ruhelage.
#[derive(Clone, Debug)]
pub struct AvatarData {
    pub name: String,
    pub positions: Vec<Vec3>,
    pub indices: Vec<u32>,
    pub skin: Option<Skin>,
    pub landmarks: Landmarks,
    /// Farbe je Punkt (sRGB). Alpha kennzeichnet das Material für den Shader:
    /// 0 schlichte Puppe, 1…127 Haut (Wert−1)/126 = Umgebungsverdeckung, 128…254 Auge.
    /// `None`: einheitliche Puppenfarbe.
    pub colors: Option<Vec<[u8; 4]>>,
    /// Oberflächenbereiche; leer bedeutet: alles [`SurfaceKind::Plain`]
    pub parts: Vec<SurfacePart>,
    /// je Punkt Abstand (m) zum Rand der aufgemalten Unterwäsche, positiv = bedeckt
    pub overlay: Option<Vec<f32>>,
}

impl AvatarData {
    /// Glatte Normalen je Punkt (für die Darstellung).
    pub fn normals(&self) -> Vec<Vec3> {
        let mut n = vec![Vec3::ZERO; self.positions.len()];
        for t in self.indices.as_chunks::<3>().0 {
            let (a, b, c) = (
                self.positions[t[0] as usize],
                self.positions[t[1] as usize],
                self.positions[t[2] as usize],
            );
            let f = (b - a).cross(c - a);
            for &i in t {
                n[i as usize] += f;
            }
        }
        n.iter().map(|v| v.normalize_or_zero()).collect()
    }
}
