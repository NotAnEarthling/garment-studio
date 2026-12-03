//! Minimaler GLB-Schreiber (glTF 2.0, binär) für ein Netz mit optionalem Skin.

use glam::Vec3;
use gs_avatar::Bone;
use serde_json::{Map, Value, json};

pub struct GlbMesh {
    pub name: String,
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<[u32; 3]>,
    pub joints: Option<Vec<[u16; 4]>>,
    pub weights: Option<Vec<[f32; 4]>>,
    pub color: [f32; 4],
    pub bones: Option<Vec<Bone>>,
    /// Zubehör (Knöpfe, Stiche, Reißverschluss) als zweite Primitive mit Punktfarben
    pub trims: Option<GlbTrims>,
}

pub struct GlbTrims {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    /// linear, RGBA
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub joints: Option<Vec<[u16; 4]>>,
    pub weights: Option<Vec<[f32; 4]>>,
}

const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;
const FLOAT: u32 = 5126;
const UNSIGNED_SHORT: u32 = 5123;
const UNSIGNED_INT: u32 = 5125;

struct Builder {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Builder {
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        let mut v = json!({ "buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len() });
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        self.views.push(v);
        self.bin.extend_from_slice(bytes);
        self.views.len() - 1
    }

    /// `data`: flache Komponenten als f64 (nur für min/max), `bytes`: Rohdaten.
    fn accessor(
        &mut self,
        bytes: &[u8],
        count: usize,
        component: u32,
        ty: &str,
        target: Option<u32>,
        minmax: Option<(Vec<f64>, Vec<f64>)>,
    ) -> usize {
        let view = self.view(bytes, target);
        let mut a =
            json!({ "bufferView": view, "componentType": component, "count": count, "type": ty });
        if let Some((min, max)) = minmax {
            a["min"] = json!(min);
            a["max"] = json!(max);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }
}

fn f32_bytes(v: impl IntoIterator<Item = f32>) -> Vec<u8> {
    v.into_iter().flat_map(f32::to_le_bytes).collect()
}

pub fn write_glb(mesh: &GlbMesh) -> Vec<u8> {
    let mut b = Builder {
        bin: vec![],
        views: vec![],
        accessors: vec![],
    };
    let n = mesh.positions.len();
    let (mut min, mut max) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    for p in &mesh.positions {
        min = min.min(*p);
        max = max.max(*p);
    }
    let mut attributes = Map::new();
    let pos = b.accessor(
        &f32_bytes(mesh.positions.iter().flat_map(|p| p.to_array())),
        n,
        FLOAT,
        "VEC3",
        Some(ARRAY_BUFFER),
        Some((
            min.to_array().map(f64::from).to_vec(),
            max.to_array().map(f64::from).to_vec(),
        )),
    );
    attributes.insert("POSITION".into(), json!(pos));
    let nor = b.accessor(
        &f32_bytes(mesh.normals.iter().flat_map(|p| p.to_array())),
        n,
        FLOAT,
        "VEC3",
        Some(ARRAY_BUFFER),
        None,
    );
    attributes.insert("NORMAL".into(), json!(nor));
    let uv = b.accessor(
        &f32_bytes(mesh.uvs.iter().flatten().copied()),
        n,
        FLOAT,
        "VEC2",
        Some(ARRAY_BUFFER),
        None,
    );
    attributes.insert("TEXCOORD_0".into(), json!(uv));
    let skinned = match (&mesh.bones, &mesh.joints, &mesh.weights) {
        (Some(bones), Some(j), Some(w)) if !bones.is_empty() => {
            let jb: Vec<u8> = j.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
            let ja = b.accessor(&jb, n, UNSIGNED_SHORT, "VEC4", Some(ARRAY_BUFFER), None);
            let wa = b.accessor(
                &f32_bytes(w.iter().flatten().copied()),
                n,
                FLOAT,
                "VEC4",
                Some(ARRAY_BUFFER),
                None,
            );
            attributes.insert("JOINTS_0".into(), json!(ja));
            attributes.insert("WEIGHTS_0".into(), json!(wa));
            Some(bones)
        }
        _ => None,
    };
    let flat: Vec<u32> = mesh.indices.iter().flatten().copied().collect();
    let imax = flat.iter().copied().max().unwrap_or(0);
    let imin = flat.iter().copied().min().unwrap_or(0);
    let ib: Vec<u8> = flat.iter().flat_map(|x| x.to_le_bytes()).collect();
    let indices = b.accessor(
        &ib,
        flat.len(),
        UNSIGNED_INT,
        "SCALAR",
        Some(ELEMENT_ARRAY_BUFFER),
        Some((vec![imin as f64], vec![imax as f64])),
    );

    let mut primitives =
        vec![json!({ "attributes": attributes, "indices": indices, "material": 0, "mode": 4 })];
    if let Some(t) = mesh.trims.as_ref().filter(|t| !t.indices.is_empty()) {
        let m = t.positions.len();
        let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for p in &t.positions {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        let mut a = Map::new();
        let pos = b.accessor(
            &f32_bytes(t.positions.iter().flat_map(|p| p.to_array())),
            m,
            FLOAT,
            "VEC3",
            Some(ARRAY_BUFFER),
            Some((
                lo.to_array().map(f64::from).to_vec(),
                hi.to_array().map(f64::from).to_vec(),
            )),
        );
        a.insert("POSITION".into(), json!(pos));
        let nor = b.accessor(
            &f32_bytes(t.normals.iter().flat_map(|p| p.to_array())),
            m,
            FLOAT,
            "VEC3",
            Some(ARRAY_BUFFER),
            None,
        );
        a.insert("NORMAL".into(), json!(nor));
        let col = b.accessor(
            &f32_bytes(t.colors.iter().flatten().copied()),
            m,
            FLOAT,
            "VEC4",
            Some(ARRAY_BUFFER),
            None,
        );
        a.insert("COLOR_0".into(), json!(col));
        if let (Some(_), Some(j), Some(w)) = (skinned, &t.joints, &t.weights) {
            let jb: Vec<u8> = j.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
            let ja = b.accessor(&jb, m, UNSIGNED_SHORT, "VEC4", Some(ARRAY_BUFFER), None);
            let wa = b.accessor(
                &f32_bytes(w.iter().flatten().copied()),
                m,
                FLOAT,
                "VEC4",
                Some(ARRAY_BUFFER),
                None,
            );
            a.insert("JOINTS_0".into(), json!(ja));
            a.insert("WEIGHTS_0".into(), json!(wa));
        }
        let ib: Vec<u8> = t.indices.iter().flat_map(|x| x.to_le_bytes()).collect();
        let idx = b.accessor(
            &ib,
            t.indices.len(),
            UNSIGNED_INT,
            "SCALAR",
            Some(ELEMENT_ARRAY_BUFFER),
            Some((
                vec![*t.indices.iter().min().unwrap() as f64],
                vec![*t.indices.iter().max().unwrap() as f64],
            )),
        );
        primitives.push(json!({ "attributes": a, "indices": idx, "material": 1, "mode": 4 }));
    }

    let mut nodes = vec![json!({ "name": mesh.name, "mesh": 0 })];
    let mut scene_nodes = vec![0usize];
    let mut skins = None;
    if let Some(bones) = skinned {
        let base = nodes.len();
        for bone in bones {
            let mut node = json!({ "name": bone.name, "translation": bone.translation });
            if bone.rotation != [0.0, 0.0, 0.0, 1.0] {
                node["rotation"] = json!(bone.rotation);
            }
            if bone.scale != [1.0; 3] {
                node["scale"] = json!(bone.scale);
            }
            nodes.push(node);
        }
        for (i, bone) in bones.iter().enumerate() {
            match bone.parent {
                Some(p) => {
                    let parent = &mut nodes[base + p];
                    if parent.get("children").is_none() {
                        parent["children"] = json!([]);
                    }
                    parent["children"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!(base + i));
                }
                None => scene_nodes.push(base + i),
            }
        }
        let ibm = f32_bytes(bones.iter().flat_map(|b| b.inverse_bind));
        let ibm_acc = b.accessor(&ibm, bones.len(), FLOAT, "MAT4", None, None);
        let roots: Vec<usize> = bones
            .iter()
            .enumerate()
            .filter(|(_, b)| b.parent.is_none())
            .map(|(i, _)| base + i)
            .collect();
        let mut skin = json!({ "name": "Skelett", "joints": (0..bones.len()).map(|i| base + i).collect::<Vec<_>>(), "inverseBindMatrices": ibm_acc });
        if roots.len() == 1 {
            skin["skeleton"] = json!(roots[0]);
        }
        skins = Some(json!([skin]));
        nodes[0]["skin"] = json!(0);
    }
    while !b.bin.len().is_multiple_of(4) {
        b.bin.push(0);
    }
    let mut doc = json!({
        "asset": { "version": "2.0", "generator": "Garment Studio" },
        "scene": 0,
        "scenes": [{ "name": "Szene", "nodes": scene_nodes }],
        "nodes": nodes,
        "meshes": [{ "name": mesh.name, "primitives": primitives }],
        "materials": [{
            "name": format!("{} Stoff", mesh.name),
            "doubleSided": true,
            "pbrMetallicRoughness": { "baseColorFactor": mesh.color, "metallicFactor": 0.0, "roughnessFactor": 0.9 }
        }, {
            "name": format!("{} Zubehör", mesh.name),
            "doubleSided": true,
            "pbrMetallicRoughness": { "baseColorFactor": [1.0, 1.0, 1.0, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.5 }
        }],
        "accessors": b.accessors,
        "bufferViews": b.views,
        "buffers": [{ "byteLength": b.bin.len() }],
    });
    if let Some(s) = skins {
        doc["skins"] = s;
    }
    let mut json_bytes = serde_json::to_vec(&doc).unwrap();
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    let total = 12 + 8 + json_bytes.len() + 8 + b.bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend(0x46546c67u32.to_le_bytes());
    out.extend(2u32.to_le_bytes());
    out.extend((total as u32).to_le_bytes());
    out.extend((json_bytes.len() as u32).to_le_bytes());
    out.extend(0x4e4f534au32.to_le_bytes());
    out.extend(&json_bytes);
    out.extend((b.bin.len() as u32).to_le_bytes());
    out.extend(0x004e4942u32.to_le_bytes());
    out.extend(&b.bin);
    out
}
