//! Wavefront OBJ: Kleidungsstück schreiben (eine Gruppe je Schnittteil, UV nach
//! Schnitt, Normalen, Materialdatei) und Netze lesen (Avatar oder Requisit aus
//! anderen 3D-Programmen).
//!
//! OBJ kennt keine Einheit. Garment Studio rechnet in Metern; geschrieben und
//! gelesen wird mit einem wählbaren Faktor, voreingestellt Millimeter, weil
//! Kleidungsprogramme OBJ meist in mm austauschen.

use crate::{finalize_geometry, piece_uvs};
use glam::Vec3;
use gs_avatar::{AvatarData, estimate_landmarks};
use gs_mesh::GarmentMesh;
use gs_model::Project;
use std::fmt::Write as _;

/// Längeneinheit der OBJ-Datei.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ObjUnit {
    #[default]
    Millimeter,
    Centimeter,
    Meter,
    Inch,
}

impl ObjUnit {
    pub const ALL: [ObjUnit; 4] = [Self::Millimeter, Self::Centimeter, Self::Meter, Self::Inch];
    /// Einheiten je Meter.
    pub fn per_meter(self) -> f32 {
        match self {
            Self::Millimeter => 1000.0,
            Self::Centimeter => 100.0,
            Self::Meter => 1.0,
            Self::Inch => 1000.0 / 25.4,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Millimeter => "mm",
            Self::Centimeter => "cm",
            Self::Meter => "m",
            Self::Inch => "Zoll",
        }
    }
}

/// Fertige OBJ-Ausgabe: Geometrie und Materialdatei.
pub struct ObjFiles {
    pub obj: String,
    pub mtl: String,
}

fn clean_name(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_whitespace() { '_' } else { c })
        .collect()
}

/// Kleidungsstück als OBJ. `mtl_name` ist der Dateiname der Materialdatei,
/// auf den die OBJ-Datei verweist.
pub fn write_garment_obj(
    project: &Project,
    mesh: &GarmentMesh,
    pos: &[[f32; 4]],
    unit: ObjUnit,
    mtl_name: &str,
) -> ObjFiles {
    let (positions, normals) = finalize_geometry(mesh, pos);
    let uvs = piece_uvs(project, mesh);
    let s = unit.per_meter();
    let mut o = String::new();
    let _ = writeln!(o, "# Garment Studio – {}", project.name);
    let _ = writeln!(o, "# Einheit: {}", unit.label());
    let _ = writeln!(o, "mtllib {mtl_name}");
    for p in &positions {
        let _ = writeln!(o, "v {:.4} {:.4} {:.4}", p.x * s, p.y * s, p.z * s);
    }
    for t in &uvs {
        let _ = writeln!(o, "vt {:.6} {:.6}", t[0], t[1]);
    }
    for n in &normals {
        let _ = writeln!(o, "vn {:.5} {:.5} {:.5}", n.x, n.y, n.z);
    }
    // Dreiecke je Teil (Dreiecke eines Teils liegen nicht zwingend am Stück)
    let mut used_fabrics: Vec<String> = Vec::new();
    for info in &mesh.pieces {
        let Some(pc) = project.pieces.get(info.piece_index) else {
            continue;
        };
        let _ = writeln!(o, "o {}", clean_name(&pc.name));
        let _ = writeln!(o, "g {}", clean_name(&pc.name));
        let mat = clean_name(&pc.fabric_id);
        if !used_fabrics.contains(&mat) {
            used_fabrics.push(mat.clone());
        }
        let _ = writeln!(o, "usemtl {mat}");
        for t in &mesh.triangles[info.tri_start..info.tri_start + info.tri_count] {
            let (a, b, c) = (t[0] + 1, t[1] + 1, t[2] + 1);
            let _ = writeln!(o, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}");
        }
    }
    let mut m = String::new();
    let _ = writeln!(m, "# Garment Studio – Stoffe");
    for id in &used_fabrics {
        let f = project.fabrics.iter().find(|f| clean_name(&f.id) == *id);
        let c = [0.24, 0.43, 0.71];
        let _ = writeln!(m, "newmtl {id}");
        let _ = writeln!(m, "Kd {:.4} {:.4} {:.4}", c[0], c[1], c[2]);
        let _ = writeln!(m, "Ka 0 0 0");
        let _ = writeln!(m, "Ks 0.02 0.02 0.02");
        let _ = writeln!(m, "d 1");
        let _ = writeln!(m, "illum 2");
        if let Some(f) = f {
            let _ = writeln!(m, "# {}", f.name);
        }
    }
    ObjFiles { obj: o, mtl: m }
}

/// Gelesenes Netz (Meter, Dreiecke).
#[derive(Clone, Debug, Default)]
pub struct ObjMesh {
    pub positions: Vec<Vec3>,
    pub indices: Vec<u32>,
    /// Gruppen bzw. Objekte: Name und Bereich in `indices` (Dreiecke × 3).
    pub groups: Vec<(String, std::ops::Range<usize>)>,
}

fn index(tok: &str, n: usize) -> Option<usize> {
    let v: i64 = tok.split('/').next()?.parse().ok()?;
    let i = if v < 0 { n as i64 + v } else { v - 1 };
    (0..n as i64).contains(&i).then_some(i as usize)
}

/// Liest eine OBJ-Datei (Polygone werden als Fächer in Dreiecke zerlegt).
pub fn read_obj(text: &str, unit: ObjUnit) -> Result<ObjMesh, String> {
    let s = 1.0 / unit.per_meter();
    let mut m = ObjMesh::default();
    let mut group = String::from("Netz");
    let mut group_start = 0;
    let close = |m: &mut ObjMesh, name: &str, start: usize| {
        if m.indices.len() > start {
            m.groups.push((name.to_string(), start..m.indices.len()));
        }
    };
    for (ln, raw) in text.lines().enumerate() {
        let line = raw.trim();
        let mut it = line.split_whitespace();
        match it.next() {
            Some("v") => {
                let c: Vec<f32> = it.take(3).filter_map(|t| t.parse().ok()).collect();
                if c.len() < 3 {
                    return Err(format!("Zeile {}: Punkt mit weniger als 3 Zahlen", ln + 1));
                }
                m.positions.push(Vec3::new(c[0], c[1], c[2]) * s);
            }
            Some("f") => {
                let n = m.positions.len();
                let ix: Option<Vec<usize>> = it.map(|t| index(t, n)).collect();
                let ix = ix.ok_or_else(|| format!("Zeile {}: ungültige Fläche", ln + 1))?;
                for k in 1..ix.len().saturating_sub(1) {
                    m.indices
                        .extend([ix[0] as u32, ix[k] as u32, ix[k + 1] as u32]);
                }
            }
            Some("g") | Some("o") => {
                let name: String = it.collect::<Vec<_>>().join(" ");
                if !name.is_empty() && name != group {
                    close(&mut m, &group, group_start);
                    group = name;
                    group_start = m.indices.len();
                }
            }
            _ => {}
        }
    }
    close(&mut m, &group, group_start);
    if m.indices.is_empty() {
        return Err("Die OBJ-Datei enthält keine Flächen".into());
    }
    Ok(m)
}

/// Avatar (ohne Skelett) aus einem OBJ-Netz: Füße auf den Boden, Mitte in den
/// Ursprung, Bezugspunkte aus der Form geschätzt.
pub fn avatar_from_obj(text: &str, unit: ObjUnit, name: &str) -> Result<AvatarData, String> {
    avatar_from_mesh(&read_obj(text, unit)?, &[], name)
}

/// Avatar (ohne Skelett) aus einem Netz in Metern; `bones` (Name, Lage) hilft
/// beim Finden der Bezugspunkte.
pub fn avatar_from_mesh(
    m: &ObjMesh,
    bones: &[(String, Vec3)],
    name: &str,
) -> Result<AvatarData, String> {
    let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    for p in &m.positions {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    let h = hi.y - lo.y;
    if !(0.3..=3.0).contains(&h) {
        return Err(format!(
            "Die Figur wäre {h:.2} m groß – stimmt die Einheit?"
        ));
    }
    let shift = Vec3::new(-(lo.x + hi.x) / 2.0, -lo.y, -(lo.z + hi.z) / 2.0);
    // nur benutzte Punkte übernehmen
    let mut remap = vec![u32::MAX; m.positions.len()];
    let mut positions = Vec::new();
    let mut indices = Vec::with_capacity(m.indices.len());
    for &i in &m.indices {
        if remap[i as usize] == u32::MAX {
            remap[i as usize] = positions.len() as u32;
            positions.push(m.positions[i as usize] + shift);
        }
        indices.push(remap[i as usize]);
    }
    let bones: Vec<(String, Vec3)> = bones.iter().map(|(n, p)| (n.clone(), *p + shift)).collect();
    let landmarks = estimate_landmarks(&positions, &bones);
    Ok(AvatarData {
        name: name.to_string(),
        positions,
        indices,
        skin: None,
        landmarks,
        colors: None,
        parts: Vec::new(),
        overlay: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liest_vierecke_negative_indizes_und_gruppen() {
        let t = "v 0 0 0\nv 1000 0 0\nv 1000 1000 0\nv 0 1000 0\ng a\nf 1/1 2/2 3/3 4/4\ng b\nf -4 -2 -1\n";
        let m = read_obj(t, ObjUnit::Millimeter).unwrap();
        assert_eq!(m.positions[2], Vec3::new(1.0, 1.0, 0.0));
        assert_eq!(m.indices, vec![0, 1, 2, 0, 2, 3, 0, 2, 3]);
        assert_eq!(m.groups.len(), 2);
        assert_eq!(m.groups[1], ("b".to_string(), 6..9));
    }
}
