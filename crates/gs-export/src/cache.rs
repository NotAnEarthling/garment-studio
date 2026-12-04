//! Punkt-Caches für Animationen: MDD (Lightwave/Modo/Maya-Art, big-endian),
//! PC2 (Point Cache 2, little-endian). Die Punktreihenfolge entspricht dem
//! OBJ-/FBX-Export desselben Netzes, so dass ein Programm das Netz einmal lädt
//! und den Cache darauf abspielt. Längen in der gewählten Einheit, y oben.

use crate::finalize_geometry;
use crate::obj::ObjUnit;
use gs_mesh::GarmentMesh;

/// Punktlagen je Bild (verschweißte Nähte wie im Netzexport).
fn welded(mesh: &GarmentMesh, frames: &[Vec<[f32; 4]>], unit: ObjUnit) -> Vec<Vec<[f32; 3]>> {
    let s = unit.per_meter();
    frames
        .iter()
        .map(|f| {
            finalize_geometry(mesh, f)
                .0
                .iter()
                .map(|p| [p.x * s, p.y * s, p.z * s])
                .collect()
        })
        .collect()
}

/// MDD: Bildzahl, Punktzahl, Zeiten (s), dann je Bild alle Punkte; big-endian.
pub fn write_mdd(mesh: &GarmentMesh, frames: &[Vec<[f32; 4]>], fps: f32, unit: ObjUnit) -> Vec<u8> {
    let pts = welded(mesh, frames, unit);
    let n = mesh.vertex_count();
    let mut o = Vec::with_capacity(8 + frames.len() * (4 + n * 12));
    o.extend_from_slice(&(frames.len() as i32).to_be_bytes());
    o.extend_from_slice(&(n as i32).to_be_bytes());
    for k in 0..frames.len() {
        o.extend_from_slice(&(k as f32 / fps).to_be_bytes());
    }
    for f in &pts {
        for p in f {
            for c in p {
                o.extend_from_slice(&c.to_be_bytes());
            }
        }
    }
    o
}

/// PC2: Kopf „POINTCACHE2“, Version 1, Punktzahl, Startbild, Bildabstand,
/// Bildzahl, dann je Bild alle Punkte; little-endian.
pub fn write_pc2(mesh: &GarmentMesh, frames: &[Vec<[f32; 4]>], unit: ObjUnit) -> Vec<u8> {
    let pts = welded(mesh, frames, unit);
    let n = mesh.vertex_count();
    let mut o = Vec::with_capacity(32 + frames.len() * n * 12);
    o.extend_from_slice(b"POINTCACHE2\0");
    o.extend_from_slice(&1i32.to_le_bytes());
    o.extend_from_slice(&(n as i32).to_le_bytes());
    o.extend_from_slice(&0f32.to_le_bytes());
    o.extend_from_slice(&1f32.to_le_bytes());
    o.extend_from_slice(&(frames.len() as i32).to_le_bytes());
    for f in &pts {
        for p in f {
            for c in p {
                o.extend_from_slice(&c.to_le_bytes());
            }
        }
    }
    o
}
