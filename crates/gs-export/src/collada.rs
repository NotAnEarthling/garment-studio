//! COLLADA (`.dae`) lesen: Dreiecks- und Vieleck-Netze aus `library_geometries`
//! mit der Lage aus `visual_scene` (Matrizen, Verschiebung, Drehung, Skalierung),
//! Einheit (`unit meter`) und Hochachse (`up_axis`). Ergebnis in Metern, y oben.

use crate::obj::ObjMesh;
use glam::{DMat4, DVec3};

// --------------------------------------------------- kleines XML

#[derive(Clone, Debug, Default)]
struct El {
    name: String,
    attrs: Vec<(String, String)>,
    text: String,
    kids: Vec<El>,
}

impl El {
    fn attr(&self, k: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(a, _)| a == k)
            .map(|(_, v)| v.as_str())
    }
    fn kid(&self, n: &str) -> Option<&El> {
        self.kids.iter().find(|k| k.name == n)
    }
    fn kids_named<'a>(&'a self, n: &'a str) -> impl Iterator<Item = &'a El> + 'a {
        self.kids.iter().filter(move |k| k.name == n)
    }
    fn nums(&self) -> Vec<f64> {
        self.text
            .split_whitespace()
            .filter_map(|w| w.parse().ok())
            .collect()
    }
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn parse_xml(s: &str) -> Result<El, String> {
    let b = s.as_bytes();
    let mut stack = vec![El::default()];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'<' {
            if s[i..].starts_with("<!--") {
                i = s[i..].find("-->").map_or(b.len(), |e| i + e + 3);
                continue;
            }
            if s[i..].starts_with("<![CDATA[") {
                let e = s[i..].find("]]>").map_or(b.len(), |e| i + e);
                stack.last_mut().unwrap().text.push_str(&s[i + 9..e]);
                i = e + 3;
                continue;
            }
            if s[i..].starts_with("<?") || s[i..].starts_with("<!") {
                i = s[i..].find('>').map_or(b.len(), |e| i + e + 1);
                continue;
            }
            let end = s[i..].find('>').map(|e| i + e).ok_or("XML: offenes Tag")?;
            let tag = &s[i + 1..end];
            i = end + 1;
            if let Some(name) = tag.strip_prefix('/') {
                let el = stack.pop().ok_or("XML: zu viele schließende Tags")?;
                if local(name.trim()) != el.name {
                    return Err(format!(
                        "XML: </{}> passt nicht zu <{}>",
                        name.trim(),
                        el.name
                    ));
                }
                stack
                    .last_mut()
                    .ok_or("XML: zu viele schließende Tags")?
                    .kids
                    .push(el);
                continue;
            }
            let selfclose = tag.ends_with('/');
            let tag = tag.trim_end_matches('/');
            let (name, rest) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
            let mut el = El {
                name: local(name).to_string(),
                ..Default::default()
            };
            // Attribute name="wert"
            let mut r = rest;
            while let Some(eq) = r.find('=') {
                let key = r[..eq].trim().to_string();
                let after = r[eq + 1..].trim_start();
                let q = after.chars().next().unwrap_or('"');
                let body = &after[1..];
                let close = body.find(q).unwrap_or(body.len());
                el.attrs
                    .push((local(&key).to_string(), body[..close].to_string()));
                r = &body[(close + 1).min(body.len())..];
            }
            if selfclose {
                stack.last_mut().unwrap().kids.push(el);
            } else {
                stack.push(el);
            }
        } else {
            let e = s[i..].find('<').map_or(b.len(), |e| i + e);
            stack.last_mut().unwrap().text.push_str(&s[i..e]);
            i = e;
        }
    }
    if stack.len() != 1 {
        return Err("XML: nicht alle Tags geschlossen".into());
    }
    Ok(stack.pop().unwrap())
}

// --------------------------------------------------- COLLADA

fn node_matrix(n: &El) -> DMat4 {
    let mut m = DMat4::IDENTITY;
    for k in &n.kids {
        let v = k.nums();
        let t = match k.name.as_str() {
            "matrix" if v.len() >= 16 => {
                // zeilenweise gespeichert
                DMat4::from_cols_array(&[
                    v[0], v[4], v[8], v[12], v[1], v[5], v[9], v[13], v[2], v[6], v[10], v[14],
                    v[3], v[7], v[11], v[15],
                ])
            }
            "translate" if v.len() >= 3 => DMat4::from_translation(DVec3::new(v[0], v[1], v[2])),
            "scale" if v.len() >= 3 => DMat4::from_scale(DVec3::new(v[0], v[1], v[2])),
            "rotate" if v.len() >= 4 => DMat4::from_axis_angle(
                DVec3::new(v[0], v[1], v[2]).normalize_or(DVec3::Z),
                v[3].to_radians(),
            ),
            _ => continue,
        };
        m *= t;
    }
    m
}

/// Punkte eines Netzes (`<mesh>`) und seine Dreiecke (Indizes in die Punkte).
fn mesh_of(mesh: &El) -> Option<(Vec<DVec3>, Vec<u32>)> {
    let sources: Vec<&El> = mesh.kids_named("source").collect();
    let src = |id: &str| -> Option<Vec<f64>> {
        let id = id.trim_start_matches('#');
        let s = sources.iter().find(|s| s.attr("id") == Some(id))?;
        Some(s.kid("float_array")?.nums())
    };
    // <vertices id> → POSITION-Quelle
    let verts = mesh.kid("vertices")?;
    let pos_src = verts
        .kids_named("input")
        .find(|i| i.attr("semantic") == Some("POSITION"))?
        .attr("source")?;
    let raw = src(pos_src)?;
    let positions: Vec<DVec3> = raw
        .chunks_exact(3)
        .map(|c| DVec3::new(c[0], c[1], c[2]))
        .collect();
    let mut tris = Vec::new();
    for prim in &mesh.kids {
        let kind = prim.name.as_str();
        if !matches!(kind, "triangles" | "polylist" | "polygons") {
            continue;
        }
        let inputs: Vec<&El> = prim.kids_named("input").collect();
        let stride = inputs
            .iter()
            .filter_map(|i| i.attr("offset")?.parse::<usize>().ok())
            .max()
            .map_or(1, |m| m + 1);
        let voff = inputs
            .iter()
            .find(|i| i.attr("semantic") == Some("VERTEX"))
            .and_then(|i| i.attr("offset")?.parse::<usize>().ok())
            .unwrap_or(0);
        let polys: Vec<Vec<u32>> = match kind {
            "triangles" => {
                let p = prim.kid("p")?.nums();
                p.chunks_exact(stride * 3)
                    .map(|c| (0..3).map(|k| c[k * stride + voff] as u32).collect())
                    .collect()
            }
            "polylist" => {
                let counts = prim.kid("vcount")?.nums();
                let p = prim.kid("p")?.nums();
                let mut at = 0;
                counts
                    .iter()
                    .map(|&n| {
                        let n = n as usize;
                        let f = (0..n)
                            .filter_map(|k| p.get(at + k * stride + voff).map(|v| *v as u32))
                            .collect();
                        at += n * stride;
                        f
                    })
                    .collect()
            }
            _ => prim
                .kids_named("p")
                .map(|pe| {
                    let p = pe.nums();
                    p.chunks_exact(stride).map(|c| c[voff] as u32).collect()
                })
                .collect(),
        };
        for f in polys {
            for k in 1..f.len().saturating_sub(1) {
                tris.extend([f[0], f[k], f[k + 1]]);
            }
        }
    }
    if tris.iter().any(|&i| i as usize >= positions.len()) {
        return None;
    }
    Some((positions, tris))
}

/// Liest eine COLLADA-Datei.
pub fn read_collada(text: &str) -> Result<ObjMesh, String> {
    let root = parse_xml(text)?;
    let doc = root.kid("COLLADA").ok_or("Keine COLLADA-Datei")?;
    let asset = doc.kid("asset");
    let meter = asset
        .and_then(|a| a.kid("unit"))
        .and_then(|u| u.attr("meter"))
        .and_then(|m| m.parse::<f64>().ok())
        .unwrap_or(1.0);
    let up = asset
        .and_then(|a| a.kid("up_axis"))
        .map_or("Y_UP", |u| u.text.trim());
    let axes = match up {
        // z oben → y oben: (x, y, z) → (x, z, −y)
        "Z_UP" => DMat4::from_cols_array(&[
            1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ]),
        "X_UP" => DMat4::from_cols_array(&[
            0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ]),
        _ => DMat4::IDENTITY,
    };
    let to_ours = axes * DMat4::from_scale(DVec3::splat(meter));
    let geoms: Vec<&El> = doc
        .kid("library_geometries")
        .map(|l| l.kids_named("geometry").collect())
        .unwrap_or_default();
    let mut out = ObjMesh::default();
    let add = |name: String, g: &El, m: DMat4, out: &mut ObjMesh| {
        let Some((pts, tris)) = g.kid("mesh").and_then(mesh_of) else {
            return;
        };
        let base = out.positions.len() as u32;
        out.positions
            .extend(pts.iter().map(|p| m.transform_point3(*p).as_vec3()));
        let start = out.indices.len();
        out.indices.extend(tris.iter().map(|i| i + base));
        if out.indices.len() > start {
            out.groups.push((name, start..out.indices.len()));
        }
    };
    // Szene durchlaufen (Knoten mit instance_geometry)
    fn walk(n: &El, parent: DMat4, hits: &mut Vec<(String, String, DMat4)>) {
        let m = parent * node_matrix(n);
        for ig in n.kids_named("instance_geometry") {
            if let Some(url) = ig.attr("url") {
                let name = n
                    .attr("name")
                    .or(n.attr("id"))
                    .unwrap_or("Netz")
                    .to_string();
                hits.push((url.trim_start_matches('#').to_string(), name, m));
            }
        }
        for c in n.kids_named("node") {
            walk(c, m, hits);
        }
    }
    let mut hits = Vec::new();
    if let Some(scenes) = doc.kid("library_visual_scenes") {
        for s in scenes.kids_named("visual_scene") {
            for n in s.kids_named("node") {
                walk(n, DMat4::IDENTITY, &mut hits);
            }
        }
    }
    if hits.is_empty() {
        for g in &geoms {
            let name = g
                .attr("name")
                .or(g.attr("id"))
                .unwrap_or("Netz")
                .to_string();
            add(name, g, to_ours, &mut out);
        }
    } else {
        for (url, name, m) in hits {
            if let Some(g) = geoms.iter().find(|g| g.attr("id") == Some(url.as_str())) {
                add(name, g, to_ours * m, &mut out);
            }
        }
    }
    if out.indices.is_empty() {
        return Err("Die COLLADA-Datei enthält kein Netz".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liest_polylist_mit_z_oben_und_zentimetern() {
        let t = r##"<?xml version="1.0" encoding="utf-8"?>
<COLLADA xmlns="http://www.collada.org/2005/11/COLLADASchema" version="1.4.1">
  <asset><unit name="centimeter" meter="0.01"/><up_axis>Z_UP</up_axis></asset>
  <!-- ein Quadrat -->
  <library_geometries>
    <geometry id="q" name="Quad"><mesh>
      <source id="q-pos"><float_array id="q-pos-a" count="12">0 0 0 100 0 0 100 0 100 0 0 100</float_array></source>
      <source id="q-n"><float_array id="q-n-a" count="3">0 -1 0</float_array></source>
      <vertices id="q-v"><input semantic="POSITION" source="#q-pos"/></vertices>
      <polylist count="1"><input semantic="VERTEX" source="#q-v" offset="0"/><input semantic="NORMAL" source="#q-n" offset="1"/>
        <vcount>4</vcount><p>0 0 1 0 2 0 3 0</p></polylist>
    </mesh></geometry>
  </library_geometries>
  <library_visual_scenes><visual_scene id="s">
    <node name="Hemd"><translate>0 0 50</translate><instance_geometry url="#q"/></node>
  </visual_scene></library_visual_scenes>
</COLLADA>"##;
        let m = read_collada(t).unwrap();
        assert_eq!(m.indices, vec![0, 1, 2, 0, 2, 3]);
        assert_eq!(m.groups[0].0, "Hemd");
        let top = m.positions.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        assert!((top - 1.5).abs() < 1e-6, "{top}");
    }
}
