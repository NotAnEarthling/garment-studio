//! USD: Kleidung als `usda` (Text) und `usdz` (ungepacktes Zip mit 64-Byte-
//! Ausrichtung). Ein Netz je Schnittteil mit Normalen, UV nach dem Schnitt und
//! einem UsdPreviewSurface-Material je Stoff. Mehrere Bilder werden als
//! `timeSamples` der Punkte geschrieben (Animation).

use crate::obj::ObjUnit;
use crate::{finalize_geometry, piece_uvs};
use gs_mesh::GarmentMesh;
use gs_model::Project;
use std::fmt::Write as _;

/// Gültiger USD-Name (Buchstaben, Ziffern, Unterstrich; nicht mit Ziffer beginnend).
pub(crate) fn ident(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'Ä' => out.push_str("Ae"),
            'Ö' => out.push_str("Oe"),
            'Ü' => out.push_str("Ue"),
            'ß' => out.push_str("ss"),
            c if c.is_ascii_alphanumeric() || c == '_' => out.push(c),
            _ => out.push('_'),
        }
    }
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

fn vec3s(o: &mut String, v: impl Iterator<Item = [f32; 3]>) {
    o.push('[');
    for (k, p) in v.enumerate() {
        if k > 0 {
            o.push_str(", ");
        }
        let _ = write!(o, "({}, {}, {})", p[0], p[1], p[2]);
    }
    o.push(']');
}

/// Kleidung als USDA. `frames` sind die Punktlagen je Bild (mindestens eins);
/// bei mehreren Bildern entsteht eine Animation mit `fps` Bildern je Sekunde.
pub fn write_garment_usda(
    project: &Project,
    mesh: &GarmentMesh,
    frames: &[Vec<[f32; 4]>],
    fps: f64,
    unit: ObjUnit,
) -> String {
    assert!(!frames.is_empty(), "mindestens ein Bild");
    let s = unit.per_meter();
    let geo: Vec<_> = frames.iter().map(|f| finalize_geometry(mesh, f)).collect();
    let uvs = piece_uvs(project, mesh);
    let root = ident(&project.name);
    let mut o = String::new();
    let _ = writeln!(o, "#usda 1.0\n(");
    let _ = writeln!(o, "    defaultPrim = \"{root}\"");
    let _ = writeln!(o, "    metersPerUnit = {}", 1.0 / s as f64);
    let _ = writeln!(o, "    upAxis = \"Y\"");
    let _ = writeln!(o, "    doc = \"Garment Studio\"");
    if frames.len() > 1 {
        let _ = writeln!(o, "    startTimeCode = 0");
        let _ = writeln!(o, "    endTimeCode = {}", frames.len() - 1);
        let _ = writeln!(o, "    timeCodesPerSecond = {fps}");
        let _ = writeln!(o, "    framesPerSecond = {fps}");
    }
    let _ = writeln!(
        o,
        ")\n\ndef Xform \"{root}\" (\n    kind = \"component\"\n)\n{{"
    );
    let mut fabrics: Vec<String> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for info in &mesh.pieces {
        let Some(pc) = project.pieces.get(info.piece_index) else {
            continue;
        };
        if !fabrics.contains(&pc.fabric_id) {
            fabrics.push(pc.fabric_id.clone());
        }
        let mut name = ident(&pc.name);
        while names.contains(&name) {
            name.push('_');
        }
        names.push(name.clone());
        let (v0, vn) = (info.vertex_start, info.vertex_count);
        let tris = &mesh.triangles[info.tri_start..info.tri_start + info.tri_count];
        let _ = writeln!(
            o,
            "    def Mesh \"{name}\" (\n        prepend apiSchemas = [\"MaterialBindingAPI\"]\n    )\n    {{"
        );
        let _ = writeln!(o, "        uniform bool doubleSided = 1");
        let _ = writeln!(o, "        uniform token subdivisionScheme = \"none\"");
        let _ = writeln!(o, "        uniform token orientation = \"rightHanded\"");
        o.push_str("        int[] faceVertexCounts = [");
        o.push_str(&vec!["3"; tris.len()].join(", "));
        o.push_str("]\n        int[] faceVertexIndices = [");
        let idx: Vec<String> = tris
            .iter()
            .flat_map(|t| t.iter().map(|&i| (i as usize - v0).to_string()))
            .collect();
        o.push_str(&idx.join(", "));
        o.push_str("]\n");
        let pts = |k: usize| {
            geo[k].0[v0..v0 + vn]
                .iter()
                .map(|p| [p.x * s, p.y * s, p.z * s])
                .collect::<Vec<_>>()
        };
        if frames.len() == 1 {
            o.push_str("        point3f[] points = ");
            vec3s(&mut o, pts(0).into_iter());
            o.push('\n');
            o.push_str("        normal3f[] normals = ");
            vec3s(&mut o, geo[0].1[v0..v0 + vn].iter().map(|n| n.to_array()));
            o.push_str(" (\n            interpolation = \"vertex\"\n        )\n");
        } else {
            o.push_str("        point3f[] points.timeSamples = {\n");
            for k in 0..frames.len() {
                let _ = write!(o, "            {k}: ");
                vec3s(&mut o, pts(k).into_iter());
                o.push_str(",\n");
            }
            o.push_str("        }\n");
        }
        o.push_str("        texCoord2f[] primvars:st = [");
        let st: Vec<String> = uvs[v0..v0 + vn]
            .iter()
            .map(|t| format!("({}, {})", t[0], t[1]))
            .collect();
        o.push_str(&st.join(", "));
        o.push_str("] (\n            interpolation = \"vertex\"\n        )\n");
        let _ = writeln!(
            o,
            "        rel material:binding = </{root}/Materialien/{}>\n    }}\n",
            ident(&pc.fabric_id)
        );
    }
    let _ = writeln!(o, "    def Scope \"Materialien\"\n    {{");
    for f in &fabrics {
        let id = ident(f);
        let label = project.fabric(f).map_or(f.clone(), |x| x.name.clone());
        let _ = writeln!(
            o,
            "        def Material \"{id}\" (\n            doc = \"{}\"\n        )\n        {{\n            token outputs:surface.connect = </{root}/Materialien/{id}/Oberflaeche.outputs:surface>\n\n            def Shader \"Oberflaeche\"\n            {{\n                uniform token info:id = \"UsdPreviewSurface\"\n                color3f inputs:diffuseColor = (0.24, 0.43, 0.71)\n                float inputs:roughness = 0.85\n                float inputs:metallic = 0\n                token outputs:surface\n            }}\n        }}",
            label.replace('"', "'")
        );
    }
    o.push_str("    }\n}\n");
    o
}

pub(crate) fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *t = c;
    }
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

/// USDZ-Paket: ungepacktes Zip, Daten jeder Datei auf 64 Byte ausgerichtet.
/// Die erste Datei muss die Szene sein (z. B. `kleidung.usda`).
pub fn write_usdz(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in files {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let header_len = 30 + name.len();
        // Polster im Extra-Feld (Kennung 0x1986), damit die Daten ausgerichtet sind
        let mut pad = (64 - (out.len() + header_len) % 64) % 64;
        if pad != 0 && pad < 4 {
            pad += 64;
        }
        let le16 = |v: u16| v.to_le_bytes();
        let le32 = |v: u32| v.to_le_bytes();
        out.extend_from_slice(&le32(0x0403_4b50));
        out.extend_from_slice(&le16(20));
        out.extend_from_slice(&le16(0));
        out.extend_from_slice(&le16(0));
        out.extend_from_slice(&le16(0));
        out.extend_from_slice(&le16(0x21));
        out.extend_from_slice(&le32(crc));
        out.extend_from_slice(&le32(data.len() as u32));
        out.extend_from_slice(&le32(data.len() as u32));
        out.extend_from_slice(&le16(name.len() as u16));
        out.extend_from_slice(&le16(pad as u16));
        out.extend_from_slice(name.as_bytes());
        if pad > 0 {
            out.extend_from_slice(&le16(0x1986));
            out.extend_from_slice(&le16((pad - 4) as u16));
            out.extend(std::iter::repeat_n(0u8, pad - 4));
        }
        debug_assert_eq!(out.len() % 64, 0);
        out.extend_from_slice(data);

        central.extend_from_slice(&le32(0x0201_4b50));
        central.extend_from_slice(&le16(20));
        central.extend_from_slice(&le16(20));
        central.extend_from_slice(&le16(0));
        central.extend_from_slice(&le16(0));
        central.extend_from_slice(&le16(0));
        central.extend_from_slice(&le16(0x21));
        central.extend_from_slice(&le32(crc));
        central.extend_from_slice(&le32(data.len() as u32));
        central.extend_from_slice(&le32(data.len() as u32));
        central.extend_from_slice(&le16(name.len() as u16));
        central.extend_from_slice(&[0; 2 + 2 + 2 + 2]);
        central.extend_from_slice(&le32(0));
        central.extend_from_slice(&le32(offset));
        central.extend_from_slice(name.as_bytes());
    }
    let cd_off = out.len() as u32;
    let cd_len = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&[0; 2]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namen_und_zip() {
        assert_eq!(ident("Ärmel links"), "Aermel_links");
        assert_eq!(ident("1_Teil"), "_1_Teil");
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let z = write_usdz(&[("a.usda", b"#usda 1.0\n"), ("b.png", &[1, 2, 3])]);
        // Daten liegen auf 64-Byte-Grenzen
        let first = z.windows(10).position(|w| w == b"#usda 1.0\n").unwrap();
        assert_eq!(first % 64, 0);
        assert_eq!(
            &z[z.len() - 22..z.len() - 18],
            &0x0605_4b50u32.to_le_bytes()
        );
    }
}
