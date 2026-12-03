//! Lesen der gepackten Figurdaten `assets/mpfb-human.bin` (erzeugt von
//! `tools/mpfb-import.py` aus den CC0-Assets von MakeHuman/MPFB).

use glam::Vec3;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

static PACKED: &[u8] = include_bytes!("../../assets/mpfb-human.bin");

#[derive(Deserialize)]
struct Field {
    offset: usize,
    count: usize,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct BoneJson {
    name: String,
    parent: Option<String>,
    head: String,
    tail: String,
    roll: f32,
}

#[derive(Deserialize)]
struct Header {
    vertex_count: usize,
    triangles: HashMap<String, [usize; 2]>,
    step: f32,
    targets: HashMap<String, String>,
    joint_targets: HashMap<String, String>,
    joints: HashMap<String, Vec<u32>>,
    bones: Vec<BoneJson>,
    fields: HashMap<String, Field>,
}

/// Verschiebungen eines Morph-Ziels, quantisiert (Einheit `Model::step`).
pub(crate) enum Target {
    Dense(Vec<[i16; 3]>),
    Sparse(Vec<u32>, Vec<[i16; 3]>),
}

impl Target {
    /// `out += w * Ziel`
    pub fn add_to(&self, out: &mut [Vec3], w: f32) {
        match self {
            Target::Dense(d) => {
                for (o, v) in out.iter_mut().zip(d) {
                    *o += Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32) * w;
                }
            }
            Target::Sparse(idx, d) => {
                for (&i, v) in idx.iter().zip(d) {
                    out[i as usize] += Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32) * w;
                }
            }
        }
    }
}

pub(crate) struct BoneDef {
    pub name: String,
    pub parent: Option<usize>,
    /// Gelenk (Mittelpunkt einer Punktgruppe) für Kopf und Spitze
    pub head: usize,
    pub tail: usize,
    /// Drehung um die eigene Achse wie in Blender (Bogenmaß)
    pub roll: f32,
}

/// Unveränderliche Grunddaten der Menschenfigur.
pub(crate) struct Model {
    pub base: Vec<Vec3>,
    pub indices: Vec<u32>,
    /// Dreiecksbereiche (erstes Dreieck, Anzahl)
    pub body_tris: [usize; 2],
    /// Punkte 0..body_vertex_count gehören zum Körper, danach folgen die Augen
    pub body_vertex_count: usize,
    pub eye_tris: [[usize; 2]; 2],
    pub step: f32,
    pub target_by_name: HashMap<String, usize>,
    pub targets: Vec<Target>,
    /// Gelenkpunkte (Hilfswürfel des Grundnetzes) in Ruhelage und ihre Morph-Anteile
    pub joint_base: Vec<Vec3>,
    pub joint_targets: Vec<Target>,
    /// Gelenke: Liste von Indizes in `joint_base`
    pub joints: Vec<Vec<u32>>,
    pub bones: Vec<BoneDef>,
    /// Bis zu 4 Knochen je Punkt, Gewichte normiert
    pub skin_joints: Vec<[u16; 4]>,
    pub skin_weights: Vec<[f32; 4]>,
    /// Knochen mit dem größten Gewicht je Punkt
    pub dominant: Vec<u16>,
}

impl Model {
    pub fn bone(&self, name: &str) -> usize {
        self.bones
            .iter()
            .position(|b| b.name == name)
            .unwrap_or_else(|| panic!("Knochen {name} fehlt"))
    }

    pub fn target(&self, name: &str) -> Option<usize> {
        self.target_by_name.get(name).copied()
    }
}

fn read<T: Copy, const N: usize>(
    blob: &[u8],
    f: &Field,
    size: usize,
    conv: fn(&[u8]) -> T,
) -> Vec<[T; N]> {
    let bytes = &blob[f.offset..f.offset + f.count * N * size];
    bytes
        .chunks_exact(N * size)
        .map(|c| std::array::from_fn(|k| conv(&c[k * size..(k + 1) * size])))
        .collect()
}

fn f32le(b: &[u8]) -> f32 {
    f32::from_le_bytes(b.try_into().unwrap())
}
fn u32le(b: &[u8]) -> u32 {
    u32::from_le_bytes(b.try_into().unwrap())
}
fn i16le(b: &[u8]) -> i16 {
    i16::from_le_bytes(b.try_into().unwrap())
}

fn read_target(blob: &[u8], f: &Field) -> Target {
    match f.kind.as_str() {
        "dense_i16x3" => Target::Dense(read::<i16, 3>(blob, f, 2, i16le)),
        "sparse_u32_i16x3" => {
            let idx: Vec<u32> = read::<u32, 1>(blob, f, 4, u32le)
                .into_iter()
                .map(|[i]| i)
                .collect();
            let g = Field {
                offset: f.offset + 4 * f.count,
                count: f.count,
                kind: String::new(),
            };
            Target::Sparse(idx, read::<i16, 3>(blob, &g, 2, i16le))
        }
        k => panic!("unbekannte Zielart {k}"),
    }
}

fn load() -> Model {
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(PACKED).expect("Figurdaten entpacken");
    assert_eq!(&raw[..8], b"GSHUMAN1", "Figurdaten: falsche Kennung");
    let hlen = u32le(&raw[8..12]) as usize;
    let h: Header = serde_json::from_slice(&raw[12..12 + hlen]).expect("Figurdaten: Kopf");
    let blob = &raw[12 + hlen..];
    let field = |n: &str| h.fields.get(n).unwrap_or_else(|| panic!("Feld {n} fehlt"));

    let base: Vec<Vec3> = read::<f32, 3>(blob, field("positions"), 4, f32le)
        .into_iter()
        .map(Vec3::from)
        .collect();
    assert_eq!(base.len(), h.vertex_count);
    let indices: Vec<u32> = read::<u32, 1>(blob, field("indices"), 4, u32le)
        .into_iter()
        .map(|[i]| i)
        .collect();

    // Eindeutige Ziele in fester Reihenfolge
    let mut keys: Vec<&String> = h.targets.values().collect();
    keys.sort_by_key(|k| k[1..].parse::<usize>().unwrap_or(0));
    keys.dedup();
    let key_index: HashMap<&String, usize> =
        keys.iter().enumerate().map(|(i, k)| (*k, i)).collect();
    let targets = keys.iter().map(|k| read_target(blob, field(k))).collect();
    let joint_targets = keys
        .iter()
        .map(|k| read_target(blob, field(&h.joint_targets[*k])))
        .collect();
    let target_by_name = h
        .targets
        .iter()
        .map(|(n, k)| (n.clone(), key_index[k]))
        .collect();

    let joint_base: Vec<Vec3> = read::<f32, 3>(blob, field("joint_positions"), 4, f32le)
        .into_iter()
        .map(Vec3::from)
        .collect();
    let mut joint_names: Vec<&String> = h.joints.keys().collect();
    joint_names.sort();
    let joints: Vec<Vec<u32>> = joint_names.iter().map(|n| h.joints[*n].clone()).collect();
    let joint_id = |n: &str| joint_names.iter().position(|j| *j == n).unwrap();
    let bones: Vec<BoneDef> = h
        .bones
        .iter()
        .map(|b| BoneDef {
            name: b.name.clone(),
            parent: b.parent.as_ref().map(|p| {
                h.bones
                    .iter()
                    .position(|q| &q.name == p)
                    .expect("Elternknochen")
            }),
            head: joint_id(&b.head),
            tail: joint_id(&b.tail),
            roll: b.roll,
        })
        .collect();

    // Gewichte: (Punkt, Knochen, Gewicht), sortiert nach Punkt
    let wf = field("weights");
    let mut per_vertex: Vec<Vec<(u16, f32)>> = vec![Vec::new(); base.len()];
    for c in blob[wf.offset..wf.offset + wf.count * 12].chunks_exact(12) {
        let v = u32le(&c[0..4]) as usize;
        let b = u16::from_le_bytes([c[4], c[5]]);
        per_vertex[v].push((b, f32le(&c[8..12])));
    }
    let mut skin_joints = Vec::with_capacity(base.len());
    let mut skin_weights = Vec::with_capacity(base.len());
    let mut dominant = Vec::with_capacity(base.len());
    for l in &mut per_vertex {
        l.sort_by(|a, b| b.1.total_cmp(&a.1));
        l.truncate(4);
        let sum: f32 = l.iter().map(|x| x.1).sum::<f32>().max(1e-12);
        let mut jj = [0u16; 4];
        let mut ww = [0f32; 4];
        for (k, (b, w)) in l.iter().enumerate() {
            jj[k] = *b;
            ww[k] = w / sum;
        }
        dominant.push(jj[0]);
        skin_joints.push(jj);
        skin_weights.push(ww);
    }
    let tri = |n: &str| h.triangles[n];
    let [bf, bc] = tri("body");
    let body_vertex_count = indices[bf * 3..(bf + bc) * 3]
        .iter()
        .max()
        .map_or(0, |&i| i as usize + 1);
    Model {
        body_vertex_count,
        base,
        indices,
        body_tris: tri("body"),
        eye_tris: [tri("helper-l-eye"), tri("helper-r-eye")],
        step: h.step,
        target_by_name,
        targets,
        joint_base,
        joint_targets,
        joints,
        bones,
        skin_joints,
        skin_weights,
        dominant,
    }
}

/// Grunddaten, beim ersten Zugriff entpackt (ca. 50 ms).
pub(crate) fn model() -> &'static Model {
    static M: OnceLock<Model> = OnceLock::new();
    M.get_or_init(load)
}
