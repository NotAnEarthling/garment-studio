use super::pac::{T_BOOL, T_F32, T_I32, T_LIST, T_MAP, T_MAT3, T_STRING, T_U32, T_VEC2, Value};
use super::*;

fn s(v: &str) -> Value {
    Value::Raw(T_STRING, v.as_bytes().to_vec())
}
fn u(v: u32) -> Value {
    Value::Raw(T_U32, v.to_le_bytes().to_vec())
}
fn f(v: f32) -> Value {
    Value::Raw(T_F32, v.to_le_bytes().to_vec())
}
fn v2(x: f32, y: f32) -> Value {
    Value::Raw(T_VEC2, [x.to_le_bytes(), y.to_le_bytes()].concat())
}
fn map(e: Vec<(&str, Value)>) -> Value {
    Value::Map(e.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}
fn list(items: Vec<Value>) -> Value {
    let t = items.first().map(Value::type_id).unwrap_or(0);
    Value::List(t, items)
}

fn rect(name: &str, w: f32, h: f32, tx: f32, ty: f32) -> Value {
    let pts = [
        [-w / 2.0, -h / 2.0],
        [w / 2.0, -h / 2.0],
        [w / 2.0, h / 2.0],
        [-w / 2.0, h / 2.0],
    ];
    let m: Vec<u8> = [1.0f32, 0.0, 0.0, 0.0, 1.0, 0.0, tx, ty, 1.0]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    map(vec![
        (
            "mapElement",
            map(vec![
                ("qsName", s(name)),
                ("qsNameUTF8", s(name)),
                ("bVisible", Value::Raw(T_BOOL, vec![1])),
            ]),
        ),
        (
            "mapFabricShape2D",
            map(vec![(
                "iFabricIndex",
                Value::Raw(T_I32, 0i32.to_le_bytes().to_vec()),
            )]),
        ),
        (
            "mapShape2D",
            map(vec![
                (
                    "listPoint",
                    list(
                        pts.iter()
                            .map(|p| map(vec![("v2Position", v2(p[0], p[1]))]))
                            .collect(),
                    ),
                ),
                (
                    "listLine",
                    list(
                        (0..4u32)
                            .map(|k| {
                                map(vec![
                                    ("uiStartPointIndex", u(k)),
                                    ("uiEndPointIndex", u((k + 1) % 4)),
                                    ("iLineType", Value::Raw(T_I32, vec![0; 4])),
                                ])
                            })
                            .collect(),
                    ),
                ),
                (
                    "mapTransformer2D",
                    map(vec![("m3Matrix", Value::Raw(T_MAT3, m))]),
                ),
            ]),
        ),
    ])
}

fn param(piece: u32, line: u32, a: f32, b: f32) -> Value {
    map(vec![
        ("uiSelfIndex", u(piece)),
        ("uiStartIndex", u(line)),
        ("uiEndIndex", u(line)),
        ("fRatioStart", f(a)),
        ("fRatioEnd", f(b)),
    ])
}

/// Dokument wie in den untersuchten Dateien: zwei Rechtecke, eine Naht, ein Stoff.
fn sample_doc() -> Value {
    map(vec![
        ("uiVersion", u(13)),
        (
            "listFabric",
            list(vec![map(vec![
                ("qsFabricNameUTF8", s("Baumwolle")),
                (
                    "mapPhysical",
                    map(vec![
                        ("fThickness", f(0.8)),
                        ("fDensity", f(0.00053)),
                        ("fFriction", f(0.03)),
                    ]),
                ),
            ])]),
        ),
        (
            "mapPatternEditor",
            map(vec![
                (
                    "mapPatternList",
                    map(vec![(
                        "listPattern",
                        list(vec![
                            rect("Oben", 500.0, 300.0, 670.0, 539.5),
                            rect("Unten", 500.0, 300.0, 670.0, 65.7),
                        ]),
                    )]),
                ),
                (
                    "mapSeamLinePairGroup",
                    map(vec![(
                        "listSeamLinePairGroup",
                        list(vec![map(vec![
                            ("listParamLineGroup0", list(vec![param(0, 0, 1.0, 0.0)])),
                            ("listParamLineGroup1", list(vec![param(1, 2, 1.0, 0.0)])),
                        ])]),
                    )]),
                ),
                ("listEmpty", Value::List(0, vec![])),
            ]),
        ),
    ])
}

fn sample_file(doc: &Value) -> Vec<u8> {
    let zpac = container::write(
        b" ZPAC       KOPF",
        &[
            ("x.pac".into(), pac::write(doc).unwrap()),
            ("bild.png".into(), vec![7; 50]),
        ],
    );
    container::write(
        b" ZPRJ       KOPF",
        &[("x.xml".into(), b"<a/>".to_vec()), ("x.zpac".into(), zpac)],
    )
}

#[test]
fn dokument_rundlauf_ist_bytegenau() {
    let doc = sample_doc();
    let bytes = pac::write(&doc).unwrap();
    let back = pac::parse(&bytes).unwrap();
    assert_eq!(back, doc);
    assert_eq!(pac::write(&back).unwrap(), bytes);
    assert_eq!(doc.type_id(), T_MAP);
    assert_eq!(doc.get("listFabric").unwrap().type_id(), T_LIST);
}

#[test]
fn kaputte_dokumente_werden_abgelehnt() {
    let bytes = pac::write(&sample_doc()).unwrap();
    assert!(pac::parse(&bytes[..bytes.len() - 3]).is_err());
    let mut more = bytes.clone();
    more.push(0);
    assert!(pac::parse(&more).is_err());
    assert!(read_document(b"kein zip").is_err());
}

#[test]
fn projekt_wird_uebernommen() {
    let file = sample_file(&sample_doc());
    let (p, rep) = to_project(&read_document(&file).unwrap(), "probe").unwrap();
    assert_eq!(rep, ImportReport::default());
    assert_eq!(p.pieces.len(), 2);
    assert_eq!(p.pieces[0].name, "Oben");
    assert_eq!(p.pieces[0].outline.len(), 4);
    assert_eq!(
        (p.pieces[0].outline[1].x, p.pieces[0].outline[1].y),
        (250.0, -150.0)
    );
    assert_eq!(p.pieces[1].sheet, Some([670.0, 65.69999694824219]));
    let fab = &p.fabrics[0];
    assert_eq!(fab.name, "Baumwolle");
    assert!((fab.thickness - 0.8).abs() < 1e-6);
    assert!((fab.density - 530.0).abs() < 0.01);
    assert_eq!(p.pieces[1].fabric_id, fab.id);
    assert_eq!(p.seams.len(), 1);
    let sm = &p.seams[0];
    assert_eq!((sm.a[0].piece_id.as_str(), sm.a[0].edge), ("teil-1", 0));
    assert_eq!((sm.b[0].piece_id.as_str(), sm.b[0].edge), ("teil-2", 2));
    assert_eq!((sm.a[0].from, sm.a[0].to), (0.0, 1.0));
    // beide Seiten rückwärts → gleiche Richtung (in der Datei über Kreuz genäht)
    assert_eq!(sm.direction, gs_model::SeamDirection::Same);
    // gültig für Garment Studio
    let json = gs_model::serialize_project(&p);
    let back = gs_model::parse_project(&json).unwrap();
    assert_eq!(back.pieces, p.pieces);
    assert_eq!(back.seams, p.seams);
}

#[test]
fn dokument_ersetzen_laesst_den_rest_stehen() {
    let file = sample_file(&sample_doc());
    let mut doc = read_document(&file).unwrap();
    let ph = doc.get_mut("listFabric").unwrap();
    let Value::List(_, items) = ph else { panic!() };
    *items[0]
        .get_mut("mapPhysical")
        .unwrap()
        .get_mut("fThickness")
        .unwrap() = Value::from_f32(1.5);
    let out = write_document(&file, &doc).unwrap();
    assert!(out.starts_with(b" ZPRJ       KOPF"));
    let back = read_document(&out).unwrap();
    assert_eq!(back, doc);
    let outer = container::Archive::parse(&out).unwrap();
    let xml = outer.entries.iter().find(|e| e.name == "x.xml").unwrap();
    assert_eq!(outer.read(xml).unwrap(), b"<a/>");
}

#[test]
fn bibliothek_listet_vorlage_und_stoffe() {
    let d = std::env::temp_dir().join(format!("gs-refproj-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("probe.zprj"), sample_file(&sample_doc())).unwrap();
    let mut lib = crate::Library::new();
    lib.rebuild(&crate::LibraryConfig {
        roots: vec![crate::LibraryRoot {
            name: "r".into(),
            path: d.clone(),
            enabled: true,
        }],
    });
    let t = lib.find("r/probe.zprj#0").expect("Vorlage");
    assert!(matches!(lib.load(t).unwrap(), crate::Asset::Template(_)));
    let st = lib.find("r/probe.zprj#1").expect("Stoff");
    assert_eq!(st.kind, crate::AssetKind::Fabric);
    assert!(matches!(lib.load(st).unwrap(), crate::Asset::Fabric(_)));
    let _ = std::fs::remove_dir_all(&d);
}

/// Prüft echte, selbst gespeicherte Dateien aus einem lokalen Ordner
/// (`GS_REFPROJ_DIR`). Die Dateien liegen nicht im Repository.
#[test]
#[ignore]
fn echte_dateien() {
    let dir = std::env::var("GS_REFPROJ_DIR").expect("GS_REFPROJ_DIR setzen");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let path = e.unwrap().path();
        if path.extension().is_none_or(|x| x != "zprj") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let doc = read_document(&bytes).unwrap();
        // Byte-genau: neu geschriebenes Dokument = Original
        let outer = container::Archive::parse(&bytes).unwrap();
        let zpac = outer
            .entries
            .iter()
            .find(|e| e.name.ends_with(".zpac"))
            .map(|e| outer.read(e).unwrap());
        if let Some(zpac) = zpac {
            let inner = container::Archive::parse(&zpac).unwrap();
            let pe = inner
                .entries
                .iter()
                .find(|e| e.name.ends_with(".pac"))
                .unwrap();
            assert_eq!(
                pac::write(&doc).unwrap(),
                inner.read(pe).unwrap(),
                "{}",
                path.display()
            );
        }
        let (p, rep) = to_project(&doc, "x").unwrap();
        eprintln!(
            "{}: {} Teile, {} Nähte, {:?}",
            path.display(),
            p.pieces.len(),
            p.seams.len(),
            rep
        );
        let again = read_document(&write_document(&bytes, &doc).unwrap()).unwrap();
        assert_eq!(again, doc);
        n += 1;
    }
    assert!(n > 0);
}

#[test]
fn naht_ueber_mehrere_linien_rueckwaerts() {
    let mut doc = sample_doc();
    let g = doc
        .get_mut("mapPatternEditor")
        .and_then(|v| v.get_mut("mapSeamLinePairGroup"))
        .and_then(|v| v.get_mut("listSeamLinePairGroup"))
        .unwrap();
    let Value::List(_, groups) = g else { panic!() };
    // Seite A: Linien 3 → 1 rückwärts (3 ganz, 2 ganz, 1 ab der Hälfte),
    // Seite B: Linie 0 vorwärts.
    let mut a = param(0, 3, 1.0, 0.5);
    *a.get_mut("uiEndIndex").unwrap() = u(1);
    if let Value::Map(e) = &mut a {
        e.push(("bDirection".into(), Value::Raw(T_BOOL, vec![0])));
    }
    groups[0] = map(vec![
        ("listParamLineGroup0", list(vec![a])),
        ("listParamLineGroup1", list(vec![param(1, 0, 0.0, 1.0)])),
    ]);
    let (p, rep) = to_project(&doc, "x").unwrap();
    assert_eq!(rep.skipped_seams, 0);
    let sides: Vec<_> = p.seams[0]
        .a
        .iter()
        .map(|s| (s.edge, s.from, s.to))
        .collect();
    assert_eq!(sides, [(1, 0.5, 1.0), (2, 0.0, 1.0), (3, 0.0, 1.0)]);
    assert_eq!(p.seams[0].direction, gs_model::SeamDirection::Opposite);
}
