//! Jede Figur-Endung, die Garment Studio anbietet, lässt sich wirklich laden:
//! direkt über „Avatar laden“ und aus einem eingehängten Bibliotheksordner.

use std::fs;
use std::path::{Path, PathBuf};

use gs_avatar::{AvatarData, build_mannequin};
use gs_export::avatar_file::{
    AVATAR_EXTENSIONS, AVATAR_FORMATS, avatar_dialog_extensions, avatar_format_of, load_avatar_file,
};
use gs_library::{Asset, AssetKind, Library, LibraryConfig, LibraryRoot};

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("gs-figurformate-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn height(a: &AvatarData) -> f32 {
    let ys = a.positions.iter().map(|p| p.y);
    ys.clone().fold(f32::MIN, f32::max) - ys.fold(f32::MAX, f32::min)
}

/// glTF-JSON und Binärpuffer für ein einfaches Netz.
fn gltf_parts(a: &AvatarData, uri: Option<&str>, vrm: bool) -> (serde_json::Value, Vec<u8>) {
    let mut bin = Vec::new();
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &a.positions {
        for (k, v) in [p.x, p.y, p.z].into_iter().enumerate() {
            bin.extend_from_slice(&v.to_le_bytes());
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    let pos_len = bin.len();
    for i in &a.indices {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    let mut buffer = serde_json::json!({ "byteLength": bin.len() });
    if let Some(u) = uri {
        buffer["uri"] = u.into();
    }
    let mut doc = serde_json::json!({
        "asset": { "version": "2.0" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "name": "Figur", "mesh": 0 }],
        "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "indices": 1 }] }],
        "buffers": [buffer],
        "bufferViews": [
            { "buffer": 0, "byteOffset": 0, "byteLength": pos_len, "target": 34962 },
            { "buffer": 0, "byteOffset": pos_len, "byteLength": bin.len() - pos_len, "target": 34963 }
        ],
        "accessors": [
            { "bufferView": 0, "componentType": 5126, "count": a.positions.len(), "type": "VEC3", "min": lo, "max": hi },
            { "bufferView": 1, "componentType": 5125, "count": a.indices.len(), "type": "SCALAR" }
        ]
    });
    if vrm {
        doc["extensionsUsed"] = serde_json::json!(["VRMC_vrm"]);
        doc["extensions"] = serde_json::json!({ "VRMC_vrm": { "specVersion": "1.0" } });
    }
    (doc, bin)
}

fn glb(a: &AvatarData, vrm: bool) -> Vec<u8> {
    let (doc, mut bin) = gltf_parts(a, None, vrm);
    let mut json = serde_json::to_vec(&doc).unwrap();
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let total = 12 + 8 + json.len() + 8 + bin.len();
    let mut out = Vec::new();
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    out
}

/// OBJ in Zentimetern, wie viele Figurprogramme es ausgeben.
fn obj(a: &AvatarData) -> String {
    let mut t = String::new();
    for p in &a.positions {
        t.push_str(&format!(
            "v {} {} {}\n",
            p.x * 100.0,
            p.y * 100.0,
            p.z * 100.0
        ));
    }
    for c in a.indices.chunks(3) {
        t.push_str(&format!("f {} {} {}\n", c[0] + 1, c[1] + 1, c[2] + 1));
    }
    t
}

/// ASCII-FBX in Zentimetern, y oben.
fn fbx(a: &AvatarData) -> String {
    let v: Vec<String> = a
        .positions
        .iter()
        .flat_map(|p| [p.x * 100.0, p.y * 100.0, p.z * 100.0])
        .map(|x| x.to_string())
        .collect();
    let idx: Vec<String> = a
        .indices
        .chunks(3)
        .flat_map(|c| [c[0] as i64, c[1] as i64, -(c[2] as i64) - 1])
        .map(|i| i.to_string())
        .collect();
    format!(
        "; FBX 7.4.0 project file\nFBXHeaderExtension:  {{\n\tFBXVersion: 7400\n}}\n\
GlobalSettings:  {{\n\tProperties70:  {{\n\t\tP: \"UnitScaleFactor\", \"double\", \"Number\", \"\",1\n\t}}\n}}\n\
Objects:  {{\n\tGeometry: 10, \"Geometry::Figur\", \"Mesh\" {{\n\t\tVertices: *{} {{\n\t\t\ta: {}\n\t\t}}\n\
\t\tPolygonVertexIndex: *{} {{\n\t\t\ta: {}\n\t\t}}\n\t}}\n\tModel: 20, \"Model::Figur\", \"Mesh\" {{\n\t}}\n}}\n\
Connections:  {{\n\tC: \"OO\",20,0\n\tC: \"OO\",10,20\n}}\n",
        v.len(),
        v.join(","),
        idx.len(),
        idx.join(",")
    )
}

/// COLLADA in Metern, y oben.
fn dae(a: &AvatarData) -> String {
    let v: Vec<String> = a
        .positions
        .iter()
        .flat_map(|p| [p.x, p.y, p.z])
        .map(|x| x.to_string())
        .collect();
    let idx: Vec<String> = a.indices.iter().map(|i| i.to_string()).collect();
    format!(
        r##"<?xml version="1.0" encoding="utf-8"?>
<COLLADA xmlns="http://www.collada.org/2005/11/COLLADASchema" version="1.4.1">
  <asset><unit name="meter" meter="1"/><up_axis>Y_UP</up_axis></asset>
  <library_geometries><geometry id="f" name="Figur"><mesh>
    <source id="f-pos"><float_array id="f-pos-a" count="{}">{}</float_array></source>
    <vertices id="f-v"><input semantic="POSITION" source="#f-pos"/></vertices>
    <triangles count="{}"><input semantic="VERTEX" source="#f-v" offset="0"/><p>{}</p></triangles>
  </mesh></geometry></library_geometries>
  <library_visual_scenes><visual_scene id="s"><node name="Figur"><instance_geometry url="#f"/></node></visual_scene></library_visual_scenes>
</COLLADA>"##,
        v.len(),
        v.join(" "),
        a.indices.len() / 3,
        idx.join(" ")
    )
}

/// Schreibt die Figur in jedem Format nach `dir`; Dateinamen teils groß
/// geschrieben, wie sie aus Windows-Programmen kommen.
fn write_all(a: &AvatarData, dir: &Path) -> Vec<PathBuf> {
    let (doc, bin) = gltf_parts(a, Some("figur-text.bin"), false);
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("figur.glb", glb(a, false)),
        ("figur-text.gltf", serde_json::to_vec_pretty(&doc).unwrap()),
        ("figur-text.bin", bin),
        ("figur.vrm", glb(a, true)),
        ("Figur.FBX", fbx(a).into_bytes()),
        ("figur.dae", dae(a).into_bytes()),
        ("Figur.OBJ", obj(a).into_bytes()),
    ];
    let mut out = Vec::new();
    for (name, bytes) in files {
        let p = dir.join(name);
        fs::write(&p, bytes).unwrap();
        if !name.ends_with(".bin") {
            out.push(p);
        }
    }
    out
}

#[test]
fn endungsliste_und_formate_stimmen_ueberein() {
    let from_formats: Vec<&str> = AVATAR_FORMATS
        .iter()
        .flat_map(|f| f.extensions.iter().copied())
        .collect();
    assert_eq!(from_formats, AVATAR_EXTENSIONS);
    let dialog = avatar_dialog_extensions();
    for e in AVATAR_EXTENSIONS {
        assert!(dialog.contains(&e.to_string()) && dialog.contains(&e.to_ascii_uppercase()));
    }
    assert!(avatar_format_of(Path::new("x.GlB")).is_some());
    assert!(avatar_format_of(Path::new("x.zprj")).is_none());
}

#[test]
fn jede_figur_endung_laesst_sich_laden() {
    let src = build_mannequin();
    let dir = tmpdir("direkt");
    let files = write_all(&src, &dir);
    let mut seen = Vec::new();
    for p in &files {
        let l = load_avatar_file(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert_eq!(
            l.avatar.positions.len(),
            src.positions.len(),
            "{}",
            p.display()
        );
        assert_eq!(l.avatar.indices.len(), src.indices.len(), "{}", p.display());
        assert!(
            (height(&l.avatar) - height(&src)).abs() < 1e-3,
            "{}: {} statt {}",
            p.display(),
            height(&l.avatar),
            height(&src)
        );
        println!("{}", l.info);
        let ext = p
            .extension()
            .unwrap()
            .to_string_lossy()
            .to_ascii_lowercase();
        seen.push(ext);
    }
    seen.sort();
    let mut all: Vec<String> = AVATAR_EXTENSIONS.iter().map(|e| e.to_string()).collect();
    all.sort();
    assert_eq!(seen, all, "jede angebotene Endung wird geprüft");
}

#[test]
fn bibliothek_findet_und_laedt_alle_figurformate() {
    let src = build_mannequin();
    let dir = tmpdir("bibliothek");
    write_all(&src, &dir);
    let mut lib = Library::new();
    lib.rebuild(&LibraryConfig {
        roots: vec![LibraryRoot {
            name: "figuren".into(),
            path: dir.clone(),
            enabled: true,
        }],
    });
    let mine: Vec<_> = lib
        .entries_of(AssetKind::Avatar)
        .filter(|e| e.source == "figuren")
        .collect();
    assert_eq!(mine.len(), AVATAR_EXTENSIONS.len(), "{mine:?}");
    for e in mine {
        match lib.load(e) {
            Ok(Asset::Avatar(a)) => assert_eq!(a.positions.len(), src.positions.len()),
            Ok(_) => panic!("{}: keine Figur", e.id),
            Err(err) => panic!("{}: {err:?}", e.id),
        }
    }
}
