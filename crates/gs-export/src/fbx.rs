//! FBX: Netze lesen (binär 7.x und ASCII) und Kleidung schreiben (7.4).
//!
//! Gelesen werden alle `Geometry`-Netze mit der Lage ihrer `Model`-Knoten
//! (Verschiebung, Drehung XYZ, Skalierung entlang der Elternkette), dazu die
//! Achsen und die Einheit aus `GlobalSettings`. Ergebnis ist ein Netz in Metern,
//! y nach oben. Knochennamen und -lagen werden für die Bezugspunkte einer Figur
//! mitgeliefert.
//!
//! Geschrieben wird FBX 7.4 (binär oder ASCII) mit einem Netz je Schnittteil,
//! Normalen, UV nach dem Schnitt und einem Material je Stoff.

use crate::obj::{ObjMesh, ObjUnit};
use crate::usd::ident;
use crate::{finalize_geometry, piece_uvs};
use glam::{DMat4, DVec3, EulerRot, Vec3};
use gs_mesh::GarmentMesh;
use gs_model::Project;
use std::fmt::Write as _;

// ------------------------------------------------------------------ Baum

/// Eigenschaft eines FBX-Knotens.
#[derive(Clone, Debug, PartialEq)]
pub enum Prop {
    Int(i64),
    Float(f64),
    Str(String),
    Bytes(Vec<u8>),
    Ints(Vec<i64>),
    Floats(Vec<f64>),
}

impl Prop {
    fn as_f64(&self) -> Option<f64> {
        match self {
            Prop::Int(v) => Some(*v as f64),
            Prop::Float(v) => Some(*v),
            _ => None,
        }
    }
    fn as_i64(&self) -> Option<i64> {
        match self {
            Prop::Int(v) => Some(*v),
            Prop::Float(v) => Some(*v as i64),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Prop::Str(s) => Some(s),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Node {
    pub name: String,
    pub props: Vec<Prop>,
    pub children: Vec<Node>,
}

impl Node {
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }
    /// Zahlenfeld: als Feld-Eigenschaft (binär) oder als Kind `a` (ASCII).
    fn floats(&self) -> Vec<f64> {
        for p in &self.props {
            match p {
                Prop::Floats(v) => return v.clone(),
                Prop::Ints(v) => return v.iter().map(|x| *x as f64).collect(),
                _ => {}
            }
        }
        if let Some(a) = self.child("a") {
            return a.props.iter().filter_map(Prop::as_f64).collect();
        }
        self.props.iter().filter_map(Prop::as_f64).collect()
    }
    fn ints(&self) -> Vec<i64> {
        for p in &self.props {
            match p {
                Prop::Ints(v) => return v.clone(),
                Prop::Floats(v) => return v.iter().map(|x| *x as i64).collect(),
                _ => {}
            }
        }
        if let Some(a) = self.child("a") {
            return a.props.iter().filter_map(Prop::as_i64).collect();
        }
        self.props.iter().filter_map(Prop::as_i64).collect()
    }
    /// Wert aus `Properties70` (P: "Name", Typ, Typ2, Flags, Werte…).
    fn p70(&self, name: &str) -> Option<Vec<f64>> {
        let p = self.child("Properties70")?;
        let e = p
            .children_named("P")
            .find(|e| e.props.first().and_then(Prop::as_str) == Some(name))?;
        Some(e.props.iter().skip(4).filter_map(Prop::as_f64).collect())
    }
}

// ---------------------------------------------------------- binär lesen

struct Bin<'a> {
    b: &'a [u8],
    wide: bool,
}

fn rd_u32(b: &[u8], at: usize) -> Result<u32, String> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes(s.try_into().unwrap()))
        .ok_or_else(|| "FBX-Datei ist abgeschnitten".to_string())
}
fn rd_u64(b: &[u8], at: usize) -> Result<u64, String> {
    b.get(at..at + 8)
        .map(|s| u64::from_le_bytes(s.try_into().unwrap()))
        .ok_or_else(|| "FBX-Datei ist abgeschnitten".to_string())
}

impl Bin<'_> {
    /// Liest einen Knoten ab `at`; None beim Endmarker.
    fn node(&self, at: usize) -> Result<(Option<Node>, usize), String> {
        let (end, nprops, _plen, hdr) = if self.wide {
            (
                rd_u64(self.b, at)? as usize,
                rd_u64(self.b, at + 8)? as usize,
                rd_u64(self.b, at + 16)? as usize,
                24,
            )
        } else {
            (
                rd_u32(self.b, at)? as usize,
                rd_u32(self.b, at + 4)? as usize,
                rd_u32(self.b, at + 8)? as usize,
                12,
            )
        };
        if end == 0 {
            return Ok((None, at + hdr + 1));
        }
        if end > self.b.len() || end <= at {
            return Err("FBX-Datei ist beschädigt (Knotenende)".into());
        }
        let nl = self.b[at + hdr] as usize;
        let name = String::from_utf8_lossy(&self.b[at + hdr + 1..at + hdr + 1 + nl]).to_string();
        let mut p = at + hdr + 1 + nl;
        let mut props = Vec::with_capacity(nprops);
        for _ in 0..nprops {
            let (prop, next) = self.prop(p)?;
            props.push(prop);
            p = next;
        }
        let mut children = Vec::new();
        while p < end {
            let (n, next) = self.node(p)?;
            p = next;
            match n {
                Some(n) => children.push(n),
                None => break,
            }
        }
        Ok((
            Some(Node {
                name,
                props,
                children,
            }),
            end,
        ))
    }

    fn prop(&self, at: usize) -> Result<(Prop, usize), String> {
        let b = self.b;
        let t = *b.get(at).ok_or("FBX-Datei ist abgeschnitten")?;
        let p = at + 1;
        let slice = |n: usize| b.get(p..p + n).ok_or("FBX-Datei ist abgeschnitten");
        Ok(match t {
            b'Y' => (
                Prop::Int(i16::from_le_bytes(slice(2)?.try_into().unwrap()) as i64),
                p + 2,
            ),
            b'C' => (Prop::Int(slice(1)?[0] as i64), p + 1),
            b'I' => (
                Prop::Int(i32::from_le_bytes(slice(4)?.try_into().unwrap()) as i64),
                p + 4,
            ),
            b'L' => (
                Prop::Int(i64::from_le_bytes(slice(8)?.try_into().unwrap())),
                p + 8,
            ),
            b'F' => (
                Prop::Float(f32::from_le_bytes(slice(4)?.try_into().unwrap()) as f64),
                p + 4,
            ),
            b'D' => (
                Prop::Float(f64::from_le_bytes(slice(8)?.try_into().unwrap())),
                p + 8,
            ),
            b'S' | b'R' => {
                let n = rd_u32(b, p)? as usize;
                let data = b
                    .get(p + 4..p + 4 + n)
                    .ok_or("FBX-Datei ist abgeschnitten")?;
                let prop = if t == b'S' {
                    Prop::Str(String::from_utf8_lossy(data).to_string())
                } else {
                    Prop::Bytes(data.to_vec())
                };
                (prop, p + 4 + n)
            }
            b'f' | b'd' | b'l' | b'i' | b'b' => {
                let count = rd_u32(b, p)? as usize;
                let enc = rd_u32(b, p + 4)?;
                let clen = rd_u32(b, p + 8)? as usize;
                let raw = b
                    .get(p + 12..p + 12 + clen)
                    .ok_or("FBX-Datei ist abgeschnitten")?;
                let data = if enc == 1 {
                    miniz_oxide::inflate::decompress_to_vec_zlib(raw)
                        .map_err(|_| "FBX: gepacktes Feld lässt sich nicht entpacken".to_string())?
                } else {
                    raw.to_vec()
                };
                let size = match t {
                    b'f' | b'i' => 4,
                    b'd' | b'l' => 8,
                    _ => 1,
                };
                if data.len() < count * size {
                    return Err("FBX: Feld kürzer als angegeben".into());
                }
                let prop = match t {
                    b'f' => Prop::Floats(
                        data.chunks_exact(4)
                            .take(count)
                            .map(|c| f32::from_le_bytes(c.try_into().unwrap()) as f64)
                            .collect(),
                    ),
                    b'd' => Prop::Floats(
                        data.chunks_exact(8)
                            .take(count)
                            .map(|c| f64::from_le_bytes(c.try_into().unwrap()))
                            .collect(),
                    ),
                    b'i' => Prop::Ints(
                        data.chunks_exact(4)
                            .take(count)
                            .map(|c| i32::from_le_bytes(c.try_into().unwrap()) as i64)
                            .collect(),
                    ),
                    b'l' => Prop::Ints(
                        data.chunks_exact(8)
                            .take(count)
                            .map(|c| i64::from_le_bytes(c.try_into().unwrap()))
                            .collect(),
                    ),
                    _ => Prop::Ints(data.iter().take(count).map(|x| *x as i64).collect()),
                };
                (prop, p + 12 + clen)
            }
            other => {
                return Err(format!(
                    "FBX: unbekannter Eigenschaftstyp „{}“",
                    other as char
                ));
            }
        })
    }
}

const BIN_MAGIC: &[u8] = b"Kaydara FBX Binary  \0";

fn parse_binary(b: &[u8]) -> Result<Node, String> {
    let version = rd_u32(b, 23)?;
    let r = Bin {
        b,
        wide: version >= 7500,
    };
    let mut root = Node::default();
    let mut p = 27;
    while p < b.len() {
        let (n, next) = r.node(p)?;
        match n {
            Some(n) => root.children.push(n),
            None => break,
        }
        p = next;
    }
    Ok(root)
}

// ----------------------------------------------------------- ASCII lesen

#[derive(Debug, PartialEq)]
enum Tok {
    Key(String),
    Str(String),
    Num(f64, bool),
    Word(String),
    Open,
    Close,
    Comma,
    Star(usize),
}

fn tokenize(s: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        match ch {
            ';' => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            }
            '{' => {
                out.push(Tok::Open);
                i += 1;
            }
            '}' => {
                out.push(Tok::Close);
                i += 1;
            }
            ',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            '"' => {
                let mut j = i + 1;
                while j < c.len() && c[j] != '"' {
                    j += 1;
                }
                out.push(Tok::Str(c[i + 1..j.min(c.len())].iter().collect()));
                i = j + 1;
            }
            '*' => {
                let mut j = i + 1;
                while j < c.len() && c[j].is_ascii_digit() {
                    j += 1;
                }
                let n: String = c[i + 1..j].iter().collect();
                out.push(Tok::Star(n.parse().unwrap_or(0)));
                i = j;
            }
            c0 if c0.is_whitespace() => i += 1,
            _ => {
                let mut j = i;
                while j < c.len()
                    && !c[j].is_whitespace()
                    && !matches!(c[j], ',' | '{' | '}' | '"' | ';' | ':')
                {
                    j += 1;
                }
                let w: String = c[i..j].iter().collect();
                if j < c.len() && c[j] == ':' {
                    out.push(Tok::Key(w));
                    i = j + 1;
                } else {
                    if let Ok(v) = w.parse::<f64>() {
                        let int = !w.contains(['.', 'e', 'E']);
                        out.push(Tok::Num(v, int));
                    } else {
                        out.push(Tok::Word(w));
                    }
                    i = j.max(i + 1);
                }
            }
        }
    }
    out
}

fn parse_ascii(s: &str) -> Result<Node, String> {
    let toks = tokenize(s);
    let mut stack = vec![Node::default()];
    let mut i = 0;
    while i < toks.len() {
        match &toks[i] {
            Tok::Key(k) => {
                let mut n = Node {
                    name: k.clone(),
                    ..Default::default()
                };
                i += 1;
                // Werte bis zum nächsten Schlüssel, „{“ oder „}“
                while i < toks.len() {
                    match &toks[i] {
                        Tok::Str(s) => n.props.push(Prop::Str(s.clone())),
                        Tok::Num(v, int) => n.props.push(if *int {
                            Prop::Int(*v as i64)
                        } else {
                            Prop::Float(*v)
                        }),
                        Tok::Word(w) => n.props.push(Prop::Str(w.clone())),
                        Tok::Comma | Tok::Star(_) => {}
                        _ => break,
                    }
                    i += 1;
                }
                if i < toks.len() && toks[i] == Tok::Open {
                    stack.push(n);
                    i += 1;
                } else {
                    stack.last_mut().unwrap().children.push(n);
                }
            }
            Tok::Close => {
                if stack.len() < 2 {
                    return Err("FBX (ASCII): zu viele „}“".into());
                }
                let n = stack.pop().unwrap();
                stack.last_mut().unwrap().children.push(n);
                i += 1;
            }
            _ => i += 1,
        }
    }
    while stack.len() > 1 {
        let n = stack.pop().unwrap();
        stack.last_mut().unwrap().children.push(n);
    }
    Ok(stack.pop().unwrap())
}

/// Liest eine FBX-Datei (binär oder ASCII) in einen Knotenbaum.
pub fn parse_fbx(bytes: &[u8]) -> Result<Node, String> {
    if bytes.starts_with(BIN_MAGIC) {
        parse_binary(bytes)
    } else {
        let s = String::from_utf8_lossy(bytes);
        if !s.contains("FBXHeaderExtension") && !s.contains("Objects") {
            return Err("Keine FBX-Datei".into());
        }
        parse_ascii(&s)
    }
}

// --------------------------------------------------------- Netze daraus

/// Inhalt einer FBX-Datei: Netze (Meter, y oben) und Knochen.
#[derive(Clone, Debug, Default)]
pub struct FbxScene {
    pub mesh: ObjMesh,
    /// Knochen (LimbNode) mit Lage in Metern.
    pub bones: Vec<(String, Vec3)>,
}

fn obj_id(n: &Node) -> Option<i64> {
    n.props.first().and_then(Prop::as_i64)
}

fn obj_name(n: &Node) -> String {
    let raw = n.props.get(1).and_then(Prop::as_str).unwrap_or("");
    // binär: „Name\0\x01Model“, ASCII: „Model::Name“
    let s = raw.split('\0').next().unwrap_or(raw);
    s.rsplit("::").next().unwrap_or(s).to_string()
}

fn local_matrix(m: &Node) -> DMat4 {
    let v3 = |k: &str, d: f64| {
        m.p70(k)
            .filter(|v| v.len() >= 3)
            .map_or(DVec3::splat(d), |v| DVec3::new(v[0], v[1], v[2]))
    };
    let t = v3("Lcl Translation", 0.0);
    let r = v3("Lcl Rotation", 0.0);
    let s = v3("Lcl Scaling", 1.0);
    let pre = v3("PreRotation", 0.0);
    let rot = |e: DVec3| {
        glam::DQuat::from_euler(
            EulerRot::ZYX,
            e.z.to_radians(),
            e.y.to_radians(),
            e.x.to_radians(),
        )
    };
    DMat4::from_scale_rotation_translation(s, rot(pre) * rot(r), t)
}

/// Netze und Knochen einer FBX-Datei.
pub fn read_fbx(bytes: &[u8]) -> Result<FbxScene, String> {
    let root = parse_fbx(bytes)?;
    let objects = root.child("Objects").ok_or("FBX ohne Objects-Abschnitt")?;
    // Einheit (cm je Einheit) und Achsen
    let gs = root.child("GlobalSettings");
    let g = |k: &str, d: f64| {
        gs.and_then(|g| g.p70(k))
            .and_then(|v| v.first().copied())
            .unwrap_or(d)
    };
    let unit_m = g("UnitScaleFactor", 1.0) / 100.0;
    let up = g("UpAxis", 1.0) as i32;
    let up_sign = g("UpAxisSign", 1.0);
    let front = g("FrontAxis", 2.0) as i32;
    let front_sign = g("FrontAxisSign", 1.0);
    let axis = |i: i32| match i {
        0 => DVec3::X,
        1 => DVec3::Y,
        _ => DVec3::Z,
    };
    // Spalten: wohin zeigen x, y, z der Datei in unserem System (y oben, z vorn)
    let up_v = axis(up) * up_sign;
    let front_v = axis(front) * front_sign;
    let side_v = up_v.cross(front_v);
    let basis = glam::DMat3::from_cols(side_v, up_v, front_v).transpose();
    let to_ours = DMat4::from_mat3(basis) * DMat4::from_scale(DVec3::splat(unit_m));

    // Verbindungen: Kind → Eltern
    let mut parent: Vec<(i64, i64)> = Vec::new();
    if let Some(c) = root.child("Connections") {
        for e in c.children_named("C") {
            if e.props.first().and_then(Prop::as_str) == Some("OO")
                && let (Some(a), Some(b)) = (
                    e.props.get(1).and_then(Prop::as_i64),
                    e.props.get(2).and_then(Prop::as_i64),
                )
            {
                parent.push((a, b));
            }
        }
    }
    let models: Vec<&Node> = objects.children_named("Model").collect();
    let model_by_id = |id: i64| models.iter().find(|m| obj_id(m) == Some(id)).copied();
    let world = |mut id: i64| -> DMat4 {
        let mut m = DMat4::IDENTITY;
        let mut guard = 0;
        while let Some(node) = model_by_id(id) {
            m = local_matrix(node) * m;
            match parent.iter().find(|(c, _)| *c == id) {
                Some((_, p)) if *p != 0 && guard < 256 => id = *p,
                _ => break,
            }
            guard += 1;
        }
        m
    };

    let mut scene = FbxScene::default();
    for geo in objects.children_named("Geometry") {
        if geo.props.get(2).and_then(Prop::as_str) != Some("Mesh") {
            continue;
        }
        let Some(gid) = obj_id(geo) else { continue };
        let verts = geo.child("Vertices").map(Node::floats).unwrap_or_default();
        let poly = geo
            .child("PolygonVertexIndex")
            .map(Node::ints)
            .unwrap_or_default();
        if verts.len() < 9 || poly.len() < 3 {
            continue;
        }
        let model = parent
            .iter()
            .find(|(c, p)| *c == gid && model_by_id(*p).is_some())
            .map(|(_, p)| *p);
        let name = model
            .and_then(model_by_id)
            .map(obj_name)
            .unwrap_or_else(|| obj_name(geo));
        let m = to_ours * model.map_or(DMat4::IDENTITY, world);
        let base = scene.mesh.positions.len() as u32;
        for v in verts.chunks_exact(3) {
            let p = m.transform_point3(DVec3::new(v[0], v[1], v[2]));
            scene.mesh.positions.push(p.as_vec3());
        }
        let start = scene.mesh.indices.len();
        let mut face: Vec<u32> = Vec::new();
        for &i in &poly {
            let (idx, last) = if i < 0 { (!i, true) } else { (i, false) };
            face.push(base + idx as u32);
            if last {
                for k in 1..face.len().saturating_sub(1) {
                    scene.mesh.indices.extend([face[0], face[k], face[k + 1]]);
                }
                face.clear();
            }
        }
        let n = scene.mesh.positions.len() as u32;
        if scene.mesh.indices[start..].iter().any(|&i| i >= n) {
            return Err(format!("FBX: Netz „{name}“ verweist auf fehlende Punkte"));
        }
        if scene.mesh.indices.len() > start {
            scene
                .mesh
                .groups
                .push((name, start..scene.mesh.indices.len()));
        }
    }
    for m in &models {
        if m.props.get(2).and_then(Prop::as_str) == Some("LimbNode")
            && let Some(id) = obj_id(m)
        {
            let p = (to_ours * world(id)).transform_point3(DVec3::ZERO);
            scene.bones.push((obj_name(m), p.as_vec3()));
        }
    }
    if scene.mesh.indices.is_empty() {
        return Err("Die FBX-Datei enthält kein Netz".into());
    }
    Ok(scene)
}

// --------------------------------------------------------- schreiben

/// Eigenschaft eines zu schreibenden Knotens.
enum WP {
    C(bool),
    I(i32),
    L(i64),
    D(f64),
    S(String),
    /// Objektname mit Klasse: binär „Name\0\x01Klasse“, ASCII „Klasse::Name“.
    N(String, &'static str),
    R(Vec<u8>),
    Ds(Vec<f64>),
    Is(Vec<i32>),
}

/// Zu schreibender Knoten.
struct WN {
    name: &'static str,
    props: Vec<WP>,
    kids: Vec<WN>,
}

fn wn(name: &'static str, props: Vec<WP>, kids: Vec<WN>) -> WN {
    WN { name, props, kids }
}

fn leaf(name: &'static str, p: WP) -> WN {
    wn(name, vec![p], vec![])
}

fn s(v: &str) -> WP {
    WP::S(v.to_string())
}

/// `P`-Eintrag einer Properties70-Liste.
fn pp(name: &str, ty: &str, label: &str, flags: &str, vals: Vec<WP>) -> WN {
    let mut props = vec![s(name), s(ty), s(label), s(flags)];
    props.extend(vals);
    wn("P", props, vec![])
}

fn p70(entries: Vec<WN>) -> WN {
    wn("Properties70", vec![], entries)
}

/// Kopf ohne Zeitstempel-Abhängigkeit (Dateien bleiben bitgleich).
fn header_ext() -> WN {
    let ts = [
        ("Version", 1000),
        ("Year", 1970),
        ("Month", 1),
        ("Day", 1),
        ("Hour", 10),
        ("Minute", 0),
        ("Second", 0),
        ("Millisecond", 0),
    ];
    wn(
        "FBXHeaderExtension",
        vec![],
        vec![
            leaf("FBXHeaderVersion", WP::I(1003)),
            leaf("FBXVersion", WP::I(7400)),
            leaf("EncryptionType", WP::I(0)),
            wn(
                "CreationTimeStamp",
                vec![],
                ts.iter().map(|(k, v)| leaf(k, WP::I(*v))).collect(),
            ),
            leaf("Creator", s("Garment Studio")),
            wn(
                "SceneInfo",
                vec![WP::N("GlobalInfo".into(), "SceneInfo"), s("UserData")],
                vec![
                    leaf("Type", s("UserData")),
                    leaf("Version", WP::I(100)),
                    wn(
                        "MetaData",
                        vec![],
                        vec![
                            leaf("Version", WP::I(100)),
                            leaf("Title", s("")),
                            leaf("Subject", s("")),
                            leaf("Author", s("")),
                            leaf("Keywords", s("")),
                            leaf("Revision", s("")),
                            leaf("Comment", s("")),
                        ],
                    ),
                    p70(vec![]),
                ],
            ),
        ],
    )
}

/// Knotenbaum eines Kleidungsstücks: ein Netz je Schnittteil, ein Material
/// je Stoff, y oben. Namen nur in ASCII (Umlaute umschrieben), weil manche
/// Programme andere Zeichen in Knotennamen ablehnen.
fn garment_tree(project: &Project, mesh: &GarmentMesh, pos: &[[f32; 4]], unit: ObjUnit) -> Vec<WN> {
    let (positions, normals) = finalize_geometry(mesh, pos);
    let uvs = piece_uvs(project, mesh);
    let sc = unit.per_meter() as f64;
    // Zentimeter je Einheit
    let cm = 100.0 / sc;

    let mut gs = Vec::new();
    for (k, v) in [
        ("UpAxis", 1),
        ("UpAxisSign", 1),
        ("FrontAxis", 2),
        ("FrontAxisSign", 1),
        ("CoordAxis", 0),
        ("CoordAxisSign", 1),
        ("OriginalUpAxis", 1),
        ("OriginalUpAxisSign", 1),
    ] {
        gs.push(pp(k, "int", "Integer", "", vec![WP::I(v)]));
    }
    gs.push(pp(
        "UnitScaleFactor",
        "double",
        "Number",
        "",
        vec![WP::D(cm)],
    ));
    gs.push(pp(
        "OriginalUnitScaleFactor",
        "double",
        "Number",
        "",
        vec![WP::D(cm)],
    ));
    gs.push(pp("TimeMode", "enum", "", "", vec![WP::I(6)]));
    let global = wn(
        "GlobalSettings",
        vec![],
        vec![leaf("Version", WP::I(1000)), p70(gs)],
    );

    let documents = wn(
        "Documents",
        vec![],
        vec![
            leaf("Count", WP::I(1)),
            wn(
                "Document",
                vec![WP::L(4_000_000), s("Scene"), s("Scene")],
                vec![
                    p70(vec![
                        pp("SourceObject", "object", "", "", vec![]),
                        pp("ActiveAnimStackName", "KString", "", "", vec![s("")]),
                    ]),
                    leaf("RootNode", WP::L(0)),
                ],
            ),
        ],
    );

    let parts: Vec<_> = mesh
        .pieces
        .iter()
        .filter_map(|info| project.pieces.get(info.piece_index).map(|p| (info, p)))
        .collect();
    let mut fabrics: Vec<String> = Vec::new();
    for (_, p) in &parts {
        if !fabrics.contains(&p.fabric_id) {
            fabrics.push(p.fabric_id.clone());
        }
    }

    let otype = |name: &str, count: usize, template: Option<&str>| {
        let mut kids = vec![leaf("Count", WP::I(count as i32))];
        if let Some(t) = template {
            kids.push(wn("PropertyTemplate", vec![s(t)], vec![p70(vec![])]));
        }
        wn("ObjectType", vec![s(name)], kids)
    };
    let definitions = wn(
        "Definitions",
        vec![],
        vec![
            leaf("Version", WP::I(100)),
            leaf("Count", WP::I((1 + 2 * parts.len() + fabrics.len()) as i32)),
            otype("GlobalSettings", 1, None),
            otype("Model", parts.len(), Some("FbxNode")),
            otype("Geometry", parts.len(), Some("FbxMesh")),
            otype("Material", fabrics.len(), Some("FbxSurfacePhong")),
        ],
    );

    let mut objects = Vec::new();
    let mut conns = Vec::new();
    let conn = |a: i64, b: i64| wn("C", vec![s("OO"), WP::L(a), WP::L(b)], vec![]);
    for (k, f) in fabrics.iter().enumerate() {
        let id = 3_000_000 + k as i64;
        let name = project.fabric(f).map_or(f.clone(), |x| x.name.clone());
        objects.push(wn(
            "Material",
            vec![WP::L(id), WP::N(ident(&name), "Material"), s("")],
            vec![
                leaf("Version", WP::I(102)),
                leaf("ShadingModel", s("phong")),
                leaf("MultiLayer", WP::I(0)),
                p70(vec![pp(
                    "DiffuseColor",
                    "Color",
                    "",
                    "A",
                    vec![WP::D(0.24), WP::D(0.43), WP::D(0.71)],
                )]),
            ],
        ));
    }
    for (k, (info, pc)) in parts.iter().enumerate() {
        let gid = 1_000_000 + k as i64;
        let mid = 2_000_000 + k as i64;
        let (v0, vn) = (info.vertex_start, info.vertex_count);
        let tris = &mesh.triangles[info.tri_start..info.tri_start + info.tri_count];
        let verts: Vec<f64> = positions[v0..v0 + vn]
            .iter()
            .flat_map(|p| [p.x as f64 * sc, p.y as f64 * sc, p.z as f64 * sc])
            .collect();
        let local = |i: u32| (i as usize - v0) as i32;
        let idx: Vec<i32> = tris
            .iter()
            .flat_map(|t| [local(t[0]), local(t[1]), !local(t[2])])
            .collect();
        let nrm: Vec<f64> = tris
            .iter()
            .flat_map(|t| t.iter())
            .flat_map(|&i| {
                let n = normals[i as usize];
                [n.x as f64, n.y as f64, n.z as f64]
            })
            .collect();
        let uv: Vec<f64> = uvs[v0..v0 + vn]
            .iter()
            .flat_map(|t| [t[0] as f64, t[1] as f64])
            .collect();
        let uv_idx: Vec<i32> = tris
            .iter()
            .flat_map(|t| t.iter())
            .map(|&i| local(i))
            .collect();
        let layer = |name: &'static str, lname: &str, map: &str, refi: &str, data: Vec<WN>| {
            let mut kids = vec![
                leaf("Version", WP::I(101)),
                leaf("Name", s(lname)),
                leaf("MappingInformationType", s(map)),
                leaf("ReferenceInformationType", s(refi)),
            ];
            kids.extend(data);
            wn(name, vec![WP::I(0)], kids)
        };
        let layer_ref = |t: &str| {
            wn(
                "LayerElement",
                vec![],
                vec![leaf("Type", s(t)), leaf("TypedIndex", WP::I(0))],
            )
        };
        objects.push(wn(
            "Geometry",
            vec![WP::L(gid), WP::N(ident(&pc.name), "Geometry"), s("Mesh")],
            vec![
                leaf("Vertices", WP::Ds(verts)),
                leaf("PolygonVertexIndex", WP::Is(idx)),
                leaf("GeometryVersion", WP::I(124)),
                layer(
                    "LayerElementNormal",
                    "",
                    "ByPolygonVertex",
                    "Direct",
                    vec![leaf("Normals", WP::Ds(nrm))],
                ),
                layer(
                    "LayerElementUV",
                    "UVMap",
                    "ByPolygonVertex",
                    "IndexToDirect",
                    vec![leaf("UV", WP::Ds(uv)), leaf("UVIndex", WP::Is(uv_idx))],
                ),
                layer(
                    "LayerElementMaterial",
                    "",
                    "AllSame",
                    "IndexToDirect",
                    vec![leaf("Materials", WP::Is(vec![0]))],
                ),
                wn(
                    "Layer",
                    vec![WP::I(0)],
                    vec![
                        leaf("Version", WP::I(100)),
                        layer_ref("LayerElementNormal"),
                        layer_ref("LayerElementUV"),
                        layer_ref("LayerElementMaterial"),
                    ],
                ),
            ],
        ));
        objects.push(wn(
            "Model",
            vec![WP::L(mid), WP::N(ident(&pc.name), "Model"), s("Mesh")],
            vec![
                leaf("Version", WP::I(232)),
                p70(vec![pp(
                    "DefaultAttributeIndex",
                    "int",
                    "Integer",
                    "",
                    vec![WP::I(0)],
                )]),
                leaf("Shading", WP::C(true)),
                leaf("Culling", s("CullingOff")),
            ],
        ));
        let fid = 3_000_000 + fabrics.iter().position(|f| *f == pc.fabric_id).unwrap() as i64;
        conns.push(conn(mid, 0));
        conns.push(conn(gid, mid));
        conns.push(conn(fid, mid));
    }

    vec![
        header_ext(),
        global,
        documents,
        wn("References", vec![], vec![]),
        definitions,
        wn("Objects", vec![], objects),
        wn("Connections", vec![], conns),
        wn("Takes", vec![], vec![leaf("Current", s(""))]),
    ]
}

fn ascii_str(v: &str) -> String {
    format!("\"{}\"", v.replace('"', "'"))
}

fn ascii_node(o: &mut String, n: &WN, depth: usize) {
    let ind = "\t".repeat(depth);
    // Felder als eigener Block
    if let [one] = n.props.as_slice() {
        let arr = match one {
            WP::Ds(v) => Some((
                v.len(),
                v.iter().map(|x| format!("{x}")).collect::<Vec<_>>(),
            )),
            WP::Is(v) => Some((v.len(), v.iter().map(|x| x.to_string()).collect())),
            _ => None,
        };
        if let Some((len, items)) = arr {
            let _ = writeln!(o, "{ind}{}: *{len} {{", n.name);
            let _ = writeln!(o, "{ind}\ta: {}", items.join(","));
            let _ = writeln!(o, "{ind}}}");
            return;
        }
    }
    let props: Vec<String> = n
        .props
        .iter()
        .map(|p| match p {
            WP::C(b) => (if *b { "T" } else { "F" }).to_string(),
            WP::I(v) => v.to_string(),
            WP::L(v) => v.to_string(),
            WP::D(v) => format!("{v}"),
            WP::S(v) => ascii_str(v),
            WP::N(name, class) => ascii_str(&format!("{class}::{name}")),
            WP::R(_) | WP::Ds(_) | WP::Is(_) => "\"\"".to_string(),
        })
        .collect();
    let _ = write!(o, "{ind}{}: {}", n.name, props.join(", "));
    if n.kids.is_empty() && !n.props.is_empty() {
        o.push('\n');
        return;
    }
    o.push_str(" {\n");
    for k in &n.kids {
        ascii_node(o, k, depth + 1);
    }
    let _ = writeln!(o, "{ind}}}");
}

/// Kleidungsstück als ASCII-FBX 7.4 (Einheit wählbar, y oben).
pub fn write_garment_fbx(
    project: &Project,
    mesh: &GarmentMesh,
    pos: &[[f32; 4]],
    unit: ObjUnit,
) -> String {
    let mut o = String::new();
    let _ = writeln!(o, "; FBX 7.4.0 project file");
    let _ = writeln!(o, "; Garment Studio");
    let _ = writeln!(
        o,
        "; ----------------------------------------------------\n"
    );
    for n in garment_tree(project, mesh, pos, unit) {
        ascii_node(&mut o, &n, 0);
    }
    o
}

const BIN_FILE_ID: [u8; 16] = [
    0x28, 0xb3, 0x2a, 0xeb, 0xb6, 0x24, 0xcc, 0xc2, 0xbf, 0xc8, 0xb0, 0x2a, 0xa9, 0x2b, 0xfc, 0xf1,
];
const BIN_FOOT_ID: [u8; 16] = [
    0xfa, 0xbc, 0xab, 0x09, 0xd0, 0xc8, 0xd4, 0x66, 0xb1, 0x76, 0xfb, 0x83, 0x1c, 0xf7, 0x26, 0x7e,
];
const BIN_END_MAGIC: [u8; 16] = [
    0xf8, 0x5a, 0x8c, 0x6a, 0xde, 0xf5, 0xd9, 0x7e, 0xec, 0xe9, 0x0c, 0xe3, 0x75, 0x8f, 0x29, 0x0b,
];

fn bin_prop(b: &mut Vec<u8>, p: &WP) {
    let raw = |b: &mut Vec<u8>, t: u8, d: &[u8]| {
        b.push(t);
        b.extend_from_slice(&(d.len() as u32).to_le_bytes());
        b.extend_from_slice(d);
    };
    match p {
        WP::C(v) => {
            b.push(b'C');
            b.push(u8::from(*v));
        }
        WP::I(v) => {
            b.push(b'I');
            b.extend_from_slice(&v.to_le_bytes());
        }
        WP::L(v) => {
            b.push(b'L');
            b.extend_from_slice(&v.to_le_bytes());
        }
        WP::D(v) => {
            b.push(b'D');
            b.extend_from_slice(&v.to_le_bytes());
        }
        WP::S(v) => raw(b, b'S', v.as_bytes()),
        WP::N(name, class) => {
            let mut d = name.as_bytes().to_vec();
            d.extend_from_slice(b"\x00\x01");
            d.extend_from_slice(class.as_bytes());
            raw(b, b'S', &d);
        }
        WP::R(v) => raw(b, b'R', v),
        WP::Ds(v) => {
            b.push(b'd');
            b.extend_from_slice(&(v.len() as u32).to_le_bytes());
            b.extend_from_slice(&0u32.to_le_bytes());
            b.extend_from_slice(&((v.len() * 8) as u32).to_le_bytes());
            for x in v {
                b.extend_from_slice(&x.to_le_bytes());
            }
        }
        WP::Is(v) => {
            b.push(b'i');
            b.extend_from_slice(&(v.len() as u32).to_le_bytes());
            b.extend_from_slice(&0u32.to_le_bytes());
            b.extend_from_slice(&((v.len() * 4) as u32).to_le_bytes());
            for x in v {
                b.extend_from_slice(&x.to_le_bytes());
            }
        }
    }
}

/// Ein Knoten im Binärformat 7.4 (32-Bit-Versätze).
fn bin_node(b: &mut Vec<u8>, n: &WN, is_last: bool) {
    let start = b.len();
    b.extend_from_slice(&[0u8; 12]);
    b.push(n.name.len() as u8);
    b.extend_from_slice(n.name.as_bytes());
    let pstart = b.len();
    for p in &n.props {
        bin_prop(b, p);
    }
    let plen = (b.len() - pstart) as u32;
    if !n.kids.is_empty() {
        let last = n.kids.len() - 1;
        for (i, k) in n.kids.iter().enumerate() {
            bin_node(b, k, i == last);
        }
        b.extend_from_slice(&[0u8; 13]);
    } else if n.props.is_empty() && !is_last {
        b.extend_from_slice(&[0u8; 13]);
    }
    let end = b.len() as u32;
    b[start..start + 4].copy_from_slice(&end.to_le_bytes());
    b[start + 4..start + 8].copy_from_slice(&(n.props.len() as u32).to_le_bytes());
    b[start + 8..start + 12].copy_from_slice(&plen.to_le_bytes());
}

/// Kleidungsstück als binäres FBX 7.4 (Einheit wählbar, y oben). Diese Form
/// lesen alle gängigen Programme, auch solche ohne ASCII-Leser.
pub fn write_garment_fbx_binary(
    project: &Project,
    mesh: &GarmentMesh,
    pos: &[[f32; 4]],
    unit: ObjUnit,
) -> Vec<u8> {
    let mut nodes = garment_tree(project, mesh, pos, unit);
    // Kopfangaben der Binärform hinter FBXHeaderExtension
    nodes.insert(1, leaf("FileId", WP::R(BIN_FILE_ID.to_vec())));
    nodes.insert(2, leaf("CreationTime", s("1970-01-01 10:00:00:000")));
    nodes.insert(3, leaf("Creator", s("Garment Studio")));
    let mut b = Vec::new();
    b.extend_from_slice(b"Kaydara FBX Binary  \x00\x1a\x00");
    b.extend_from_slice(&7400u32.to_le_bytes());
    let last = nodes.len() - 1;
    for (i, n) in nodes.iter().enumerate() {
        bin_node(&mut b, n, i == last);
    }
    b.extend_from_slice(&[0u8; 13]);
    // Fußzeile
    b.extend_from_slice(&BIN_FOOT_ID);
    b.extend_from_slice(&[0u8; 4]);
    let pad = match b.len() % 16 {
        0 => 16,
        r => 16 - r,
    };
    b.extend(std::iter::repeat_n(0u8, pad));
    b.extend_from_slice(&7400u32.to_le_bytes());
    b.extend(std::iter::repeat_n(0u8, 120));
    b.extend_from_slice(&BIN_END_MAGIC);
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kleines binäres FBX 7.4 von Hand: ein Dreieck, Einheit cm, mit
    /// gepacktem Punktfeld.
    fn tiny_binary(version: u32) -> Vec<u8> {
        fn node(
            wide: bool,
            name: &str,
            props: &[u8],
            nprops: usize,
            kids: &[Vec<u8>],
            at: usize,
        ) -> Vec<u8> {
            let hdr = if wide { 24 } else { 12 };
            let mut body = Vec::new();
            body.extend_from_slice(props);
            let child_start = at + hdr + 1 + name.len() + props.len();
            let mut off = child_start;
            let mut kid_bytes = Vec::new();
            for k in kids {
                // Kinder sind schon mit absoluten Enden gebaut; Lage muss passen
                kid_bytes.extend_from_slice(k);
                off += k.len();
            }
            let sentinel = if kids.is_empty() { 0 } else { hdr + 1 };
            let end = off + sentinel;
            let mut out = Vec::new();
            if wide {
                out.extend_from_slice(&(end as u64).to_le_bytes());
                out.extend_from_slice(&(nprops as u64).to_le_bytes());
                out.extend_from_slice(&(props.len() as u64).to_le_bytes());
            } else {
                out.extend_from_slice(&(end as u32).to_le_bytes());
                out.extend_from_slice(&(nprops as u32).to_le_bytes());
                out.extend_from_slice(&(props.len() as u32).to_le_bytes());
            }
            out.push(name.len() as u8);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&body);
            out.extend_from_slice(&kid_bytes);
            out.extend(std::iter::repeat_n(0u8, sentinel));
            out
        }
        let wide = version >= 7500;
        let hdr = if wide { 24 } else { 12 };
        let mut b = BIN_MAGIC.to_vec();
        b.extend_from_slice(&[0x1a, 0x00]);
        b.extend_from_slice(&version.to_le_bytes());
        // Objects { Geometry(1, "Tri\0\x01Geometry", "Mesh") { Vertices, PolygonVertexIndex } }
        let objects_at = b.len();
        let geo_at = objects_at + hdr + 1 + "Objects".len();
        let mut gprops = Vec::new();
        gprops.push(b'L');
        gprops.extend_from_slice(&1i64.to_le_bytes());
        let nm = b"Tri\0\x01Geometry";
        gprops.push(b'S');
        gprops.extend_from_slice(&(nm.len() as u32).to_le_bytes());
        gprops.extend_from_slice(nm);
        gprops.push(b'S');
        gprops.extend_from_slice(&4u32.to_le_bytes());
        gprops.extend_from_slice(b"Mesh");
        let verts: Vec<u8> = [0.0f64, 0.0, 0.0, 100.0, 0.0, 0.0, 0.0, 100.0, 0.0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let packed = miniz_oxide::deflate::compress_to_vec_zlib(&verts, 6);
        let mut vprops = vec![b'd'];
        vprops.extend_from_slice(&9u32.to_le_bytes());
        vprops.extend_from_slice(&1u32.to_le_bytes());
        vprops.extend_from_slice(&(packed.len() as u32).to_le_bytes());
        vprops.extend_from_slice(&packed);
        let vert_at = geo_at + hdr + 1 + "Geometry".len() + gprops.len();
        let vnode = node(wide, "Vertices", &vprops, 1, &[], vert_at);
        let mut iprops = vec![b'i'];
        iprops.extend_from_slice(&3u32.to_le_bytes());
        iprops.extend_from_slice(&0u32.to_le_bytes());
        iprops.extend_from_slice(&12u32.to_le_bytes());
        for v in [0i32, 1, -3] {
            iprops.extend_from_slice(&v.to_le_bytes());
        }
        let inode = node(
            wide,
            "PolygonVertexIndex",
            &iprops,
            1,
            &[],
            vert_at + vnode.len(),
        );
        let gnode = node(wide, "Geometry", &gprops, 3, &[vnode, inode], geo_at);
        let onode = node(wide, "Objects", &[], 0, &[gnode], objects_at);
        b.extend_from_slice(&onode);
        b.extend(std::iter::repeat_n(0u8, hdr + 1));
        b
    }

    #[test]
    fn liest_binaer_7400_und_7500() {
        for v in [7400, 7500] {
            let s = read_fbx(&tiny_binary(v)).unwrap();
            assert_eq!(s.mesh.indices, vec![0, 1, 2]);
            // ohne GlobalSettings: 1 Einheit = 1 cm
            assert!((s.mesh.positions[1].x - 1.0).abs() < 1e-6, "{v}");
            assert_eq!(s.mesh.groups[0].0, "Tri");
        }
    }

    #[test]
    fn liest_ascii_mit_z_oben_und_mm() {
        let t = r#"; FBX 7.4.0 project file
FBXHeaderExtension:  {
	FBXVersion: 7400
}
GlobalSettings:  {
	Properties70:  {
		P: "UpAxis", "int", "Integer", "",2
		P: "UpAxisSign", "int", "Integer", "",1
		P: "FrontAxis", "int", "Integer", "",1
		P: "FrontAxisSign", "int", "Integer", "",-1
		P: "UnitScaleFactor", "double", "Number", "",0.1
	}
}
Objects:  {
	Geometry: 10, "Geometry::Quad", "Mesh" {
		Vertices: *12 {
			a: 0,0,0,1000,0,0,1000,0,1000,0,0,1000
		}
		PolygonVertexIndex: *4 {
			a: 0,1,2,-4
		}
	}
	Model: 20, "Model::Quad", "Mesh" {
		Properties70:  {
			P: "Lcl Translation", "Lcl Translation", "", "A",0,0,500
		}
	}
	Model: 30, "Model::Hips", "LimbNode" {
		Properties70:  {
			P: "Lcl Translation", "Lcl Translation", "", "A",0,0,1000
		}
	}
}
Connections:  {
	C: "OO",20,0
	C: "OO",10,20
	C: "OO",30,0
}
"#;
        let s = read_fbx(t.as_bytes()).unwrap();
        assert_eq!(s.mesh.indices.len(), 6);
        assert_eq!(s.mesh.groups[0].0, "Quad");
        // z oben in der Datei → y oben bei uns; 1000 mm + 500 mm Versatz
        let top = s
            .mesh
            .positions
            .iter()
            .map(|p| p.y)
            .fold(f32::MIN, f32::max);
        assert!((top - 1.5).abs() < 1e-5, "{top}");
        assert_eq!(s.bones[0].0, "Hips");
        assert!((s.bones[0].1.y - 1.0).abs() < 1e-5);
    }
}
