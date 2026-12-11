//! Tests mit selbst gebauten Dateien im Aufbau der Projektdateien. Echte
//! Dateien liegen nicht im Repository; mit `GS_REF_DIR=<Ordner>` liest
//! `eigene_dateien_aus_ordner` alle `.zprj`/`.zpac` dort zusätzlich ein.

use super::tree::{Node, build::*, encode, parse};
use super::*;
use gs_model::geometry::edge_length;

fn point(x: f32, y: f32) -> Node {
    map(vec![
        ("v2Position", vec2([x, y])),
        ("bVisible", boolean(true)),
    ])
}

fn line(a: u32, b: u32, controls: &[[f32; 2]]) -> Node {
    let mut items = vec![("uiStartPointIndex", uint(a)), ("uiEndPointIndex", uint(b))];
    if !controls.is_empty() {
        items.push(("uiCtrlPointCnt", uint(23)));
        items.push((
            "listPoint",
            maps(controls.iter().map(|c| point(c[0], c[1])).collect()),
        ));
    }
    map(items)
}

/// Teil mit Kontur `pts` (Linien i → i+1) an Blattposition `at`.
fn piece(
    name: &str,
    pts: &[[f32; 2]],
    at: [f32; 2],
    layer: i32,
    curve: Option<(usize, [f32; 2])>,
) -> Node {
    let n = pts.len() as u32;
    let lines = (0..n)
        .map(|i| {
            let c: Vec<[f32; 2]> = curve
                .filter(|(k, _)| *k == i as usize)
                .map(|(_, c)| vec![c])
                .unwrap_or_default();
            line(i, (i + 1) % n, &c)
        })
        .collect();
    map(vec![
        (
            "mapElement",
            map(vec![("qsName", text("?")), ("qsNameUTF8", text(name))]),
        ),
        (
            "mapFabricShape2D",
            map(vec![
                ("iFabricIndex", uint(0)),
                (
                    "listGrainLineInfo",
                    maps(vec![map(vec![("fAngle", float(0.0))])]),
                ),
            ]),
        ),
        ("mapPatternDynamics", map(vec![("iLayer", int(layer))])),
        ("bDraped", boolean(false)),
        (
            "mapShape2D",
            map(vec![
                (
                    "mapTransformer2D",
                    map(vec![(
                        "m3Matrix",
                        mat3([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, at[0], at[1], 1.0]),
                    )]),
                ),
                (
                    "listPoint",
                    maps(pts.iter().map(|p| point(p[0], p[1])).collect()),
                ),
                ("listLine", maps(lines)),
            ]),
        ),
    ])
}

fn side(piece: u32, start: u32, end: u32, forward: bool, rs: f32, re: f32) -> Node {
    maps(vec![map(vec![
        ("uiSelfIndex", uint(piece)),
        ("uiStartIndex", uint(start)),
        ("uiEndIndex", uint(end)),
        ("bDirection", boolean(forward)),
        ("fRatioStart", float(rs)),
        ("fRatioEnd", float(re)),
        ("uiDepth", uint(1)),
    ])])
}

fn seam(a: Node, b: Node) -> Node {
    map(vec![("listParamLineGroup0", a), ("listParamLineGroup1", b)])
}

/// Zwei Teile: A gegen den Uhrzeigersinn, B im Uhrzeigersinn (wird beim
/// Einlesen umgedreht), zweite Lage für B, eine Kurve an A.
fn sample_tree() -> Node {
    let a = piece(
        "Vorderteil",
        &[
            [-100.0, -50.0],
            [100.0, -50.0],
            [100.0, 50.0],
            [0.0, 80.0],
            [-100.0, 50.0],
        ],
        [500.0, 400.0],
        0,
        Some((2, [60.0, 80.0])),
    );
    let b = piece(
        "Rückenteil",
        &[
            [-100.0, -50.0],
            [-100.0, 50.0],
            [100.0, 50.0],
            [100.0, -50.0],
        ],
        [200.0, 400.0],
        1,
        None,
    );
    map(vec![
        ("uiVersion", uint(1)),
        (
            "listFabric",
            maps(vec![map(vec![
                ("qsName", text("FABRIC 1")),
                ("mapPhysical", map(vec![("fDensity", float(0.00018))])),
            ])]),
        ),
        (
            "mapPatternEditor",
            map(vec![
                (
                    "mapPatternList",
                    map(vec![("listPattern", maps(vec![a, b]))]),
                ),
                (
                    "mapSeamLinePairGroup",
                    map(vec![(
                        "listSeamLinePairGroup",
                        maps(vec![
                            // A: Linie 1 ganz, vorwärts; B: Linie 0 rückwärts
                            seam(
                                side(0, 1, 1, true, 0.0, 1.0),
                                side(1, 0, 0, false, 1.0, 0.0),
                            ),
                            // A: Linien 2..3 vorwärts; B: Linien 2..1 rückwärts, halb
                            seam(
                                side(0, 2, 3, true, 0.0, 1.0),
                                side(1, 2, 1, false, 1.0, 0.5),
                            ),
                        ]),
                    )]),
                ),
            ]),
        ),
    ])
}

#[test]
fn baum_rundreise() {
    let t = sample_tree();
    let bytes = encode(&t);
    assert_eq!(parse(&bytes).unwrap(), t);
    assert_eq!(t.text("missing"), None);
    let fab = &t.get("listFabric").unwrap().items()[0];
    assert_eq!(fab.text("qsName").as_deref(), Some("FABRIC 1"));
}

#[test]
fn kaputte_daten_geben_fehler_statt_absturz() {
    let bytes = encode(&sample_tree());
    for cut in [1, 7, bytes.len() / 2, bytes.len() - 1] {
        assert!(parse(&bytes[..cut]).is_err(), "abgeschnitten bei {cut}");
    }
    assert!(read_ref_project(b"kein archiv").is_err());
}

/// ZIP mit Deflate-Eintrag (so packt das Referenzprogramm).
fn deflate_zip(name: &str, data: &[u8]) -> Vec<u8> {
    let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
    let crc = crate::usd::crc32(data);
    let mut out = Vec::new();
    let le16 = |v: u16| v.to_le_bytes();
    let le32 = |v: u32| v.to_le_bytes();
    out.extend(le32(0x0403_4b50));
    out.extend(le16(20));
    out.extend(le16(0));
    out.extend(le16(8));
    out.extend([0; 4]);
    out.extend(le32(crc));
    out.extend(le32(packed.len() as u32));
    out.extend(le32(data.len() as u32));
    out.extend(le16(name.len() as u16));
    out.extend(le16(0));
    out.extend(name.as_bytes());
    out.extend(&packed);
    let cd_off = out.len() as u32;
    let mut cd = Vec::new();
    cd.extend(le32(0x0201_4b50));
    cd.extend(le16(20));
    cd.extend(le16(20));
    cd.extend(le16(0));
    cd.extend(le16(8));
    cd.extend([0; 4]);
    cd.extend(le32(crc));
    cd.extend(le32(packed.len() as u32));
    cd.extend(le32(data.len() as u32));
    cd.extend(le16(name.len() as u16));
    cd.extend([0; 12]);
    cd.extend(le32(0));
    cd.extend(name.as_bytes());
    out.extend(&cd);
    out.extend(le32(0x0605_4b50));
    out.extend([0; 4]);
    out.extend(le16(1));
    out.extend(le16(1));
    out.extend(le32(cd.len() as u32));
    out.extend(le32(cd_off));
    out.extend([0; 2]);
    out
}

/// Vorspann wie in echten Dateien: ein paar Kopfbytes vor dem Archiv.
fn with_prefix(zip: Vec<u8>) -> Vec<u8> {
    let mut v = b" HEAD   prefix  ".to_vec();
    v.extend([7u8; 50]);
    v.extend(zip);
    v
}

fn sample_zpac() -> Vec<u8> {
    let pac = encode(&sample_tree());
    with_prefix(deflate_zip("muster.pac", &pac))
}

#[test]
fn zpac_und_verschachtelte_zprj_lesen() {
    let zpac = sample_zpac();
    let a = read_ref_project(&zpac).unwrap();
    let zprj = with_prefix(crate::usd::write_usdz(&[
        ("muster.xml", b"<x/>"),
        ("muster.zpac", &zpac),
    ]));
    let b = read_ref_project(&zprj).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.pieces.len(), 2);
    assert_eq!(a.seams.len(), 2);
    assert_eq!(a.pieces[0].name, "Vorderteil");
    assert_eq!(a.pieces[1].layer, 1);
    assert_eq!(a.fabrics[0].density, Some(180.0));
}

#[test]
fn dokument_ersetzen_laesst_den_rest_stehen() {
    let zpac = sample_zpac();
    let zprj = with_prefix(crate::usd::write_usdz(&[
        ("muster.xml", b"<x/>"),
        ("muster.zpac", &zpac),
    ]));
    let mut doc = read_document(&zprj).unwrap();
    let Node::Map(items) = &mut doc else { panic!() };
    items.retain(|(k, _)| k != "uiVersion");
    items.push(("uiVersion".into(), uint(7)));
    let out = write_document(&zprj, &doc).unwrap();
    assert!(out.starts_with(b" HEAD   prefix  "));
    assert_eq!(read_document(&out).unwrap(), doc);
    let list = zip::entries(&out).unwrap();
    let xml = zip::find(&list, ".xml").unwrap();
    assert_eq!(zip::read(&out, xml).unwrap(), b"<x/>");
    // innere .zpac behält ihren Vorspann
    let inner = zip::read(&out, zip::find(&list, ".zpac").unwrap()).unwrap();
    assert!(inner.starts_with(b" HEAD   prefix  "));
    // ohne Änderung bleiben Teile und Nähte gleich
    let same = write_document(&zprj, &read_document(&zprj).unwrap()).unwrap();
    assert_eq!(
        read_ref_project(&same).unwrap(),
        read_ref_project(&zprj).unwrap()
    );
}

#[test]
fn falsche_pruefsumme_wird_erkannt() {
    let mut zpac = sample_zpac();
    // ein Byte der gepackten Daten verändern
    let at = 16 + 50 + 30 + "muster.pac".len() + 10;
    zpac[at] ^= 0x55;
    assert!(read_ref_project(&zpac).is_err());
}

#[test]
fn teile_naehte_und_stoffe_umwandeln() {
    let (p, notes) = project_from_ref(&sample_zpac(), "Muster").unwrap();
    assert_eq!(p.pieces.len(), 2);
    let a = &p.pieces[0];
    let b = &p.pieces[1];
    // Ursprung Mitte unten, Lage auf dem Blatt erhalten
    assert_eq!(a.outline[0].pos(), [-100.0, 0.0]);
    assert_eq!(a.sheet, Some([500.0, 350.0]));
    assert_eq!(a.placement.slot, PlacementSlot::Front);
    assert_eq!(b.placement.slot, PlacementSlot::Back);
    assert_eq!(b.layer, 1);
    // B war im Uhrzeigersinn und ist jetzt gegen den Uhrzeigersinn
    let poly: Vec<[f64; 2]> = b.outline.iter().map(|q| q.pos()).collect();
    assert!(signed_area(&poly) > 0.0);
    assert_eq!(poly[0], [-100.0, 0.0]);
    assert_eq!(poly[1], [100.0, 0.0]);
    // Kurve an Linie 2 von A: als Bézierkurve übernommen
    assert!(
        a.outline
            .iter()
            .any(|q| q.handle_in.is_some() || q.handle_out.is_some())
    );
    assert!(notes.iter().any(|n| n.contains("genähert")));
    // Stoff mit Flächengewicht aus der Datei, Rest vom Jersey
    let f = p.fabric(&a.fabric_id).unwrap();
    assert_eq!((f.name.as_str(), f.density), ("FABRIC 1", 180.0));
    for s in &p.seams {
        assert_eq!(s.direction, SeamDirection::Same);
    }
    // Anfang und Ende jeder Seite (Teilkoordinaten der Datei, Ursprung Mitte unten)
    let ends = |sides: &[SeamSide]| -> ([f64; 2], [f64; 2]) {
        let pt = |x: &SeamSide, at: f64| {
            let pc = p.piece(&x.piece_id).unwrap();
            let k = if at < 0.5 {
                x.edge
            } else {
                (x.edge + 1) % pc.outline.len()
            };
            pc.outline[k].pos()
        };
        let (f, l) = (&sides[0], &sides[sides.len() - 1]);
        (pt(f, f.from), pt(l, l.to))
    };
    // Naht 1: A Linie 1 = rechte Kante aufwärts; B Linie 0 rückwärts = linke Kante abwärts
    assert_eq!(ends(&p.seams[0].a), ([100.0, 0.0], [100.0, 100.0]));
    assert_eq!(ends(&p.seams[0].b), ([-100.0, 100.0], [-100.0, 0.0]));
    // Naht 2: A von (100, 100) über die Kurve bis (-100, 100); B von (100, 0)
    // rückwärts über die rechte Kante bis zur Mitte der oberen
    assert_eq!(ends(&p.seams[1].a), ([100.0, 100.0], [-100.0, 100.0]));
    assert_eq!(ends(&p.seams[1].b), ([100.0, 0.0], [0.0, 100.0]));
    // Längen der Seiten aus den Kanten
    let len = |sides: &[SeamSide]| -> f64 {
        sides
            .iter()
            .map(|x| {
                let pc = p.piece(&x.piece_id).unwrap();
                edge_length(&pc.outline, x.edge) * (x.to - x.from).abs()
            })
            .sum()
    };
    assert!((len(&p.seams[0].a) - 100.0).abs() < 1e-6);
    assert!((len(&p.seams[0].b) - 100.0).abs() < 1e-6);
    assert!((len(&p.seams[1].b) - 200.0).abs() < 1e-6);
    // Kurve P2 → P3 plus Gerade P3 → P4: länger als die Sehnen
    assert!(len(&p.seams[1].a) > 100.0f64.hypot(30.0) + 100.0f64.hypot(30.0));
}

#[test]
fn simulierte_lage_bestimmt_anordnung() {
    let mut f = read_ref_project(&sample_zpac()).unwrap();
    // beide Teile als drapiert markieren: A seitlich links (Arm), B hinten
    let mesh = |x: f32, z: f32| RefMesh {
        positions: vec![[x, 1300.0, z]; 3],
        rest: vec![[0.0; 2]; 3],
        triangles: vec![[0, 1, 2]],
    };
    f.pieces[0].is_draped = true;
    f.pieces[0].mesh = Some(mesh(230.0, -50.0));
    f.pieces[1].is_draped = true;
    f.pieces[1].mesh = Some(mesh(0.0, -100.0));
    let s = slots(&f);
    assert_eq!(s, vec![PlacementSlot::ArmLeft, PlacementSlot::Front]);
    f.pieces[0].mesh = Some(mesh(-230.0, -50.0));
    assert_eq!(slots(&f)[0], PlacementSlot::ArmRight);
}

/// Eigene Dateien der Person (nicht im Repository): `GS_REF_DIR=<Ordner>`.
#[test]
fn eigene_dateien_aus_ordner() {
    let Some(dir) = std::env::var_os("GS_REF_DIR") else {
        return;
    };
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("zprj") || e.eq_ignore_ascii_case("zpac"))
        })
        .collect();
    files.sort();
    assert!(!files.is_empty(), "keine Dateien in {dir:?}");
    for path in files {
        let bytes = std::fs::read(&path).unwrap();
        // Schnittdaten byte-genau: Lesen und wieder Schreiben ergibt dieselben Bytes
        let list = zip::entries(&bytes).unwrap();
        let mut pac_bytes = bytes.clone();
        if let Some(e) = zip::find(&list, ".zpac") {
            pac_bytes = zip::read(&bytes, e).unwrap();
        }
        let inner = zip::entries(&pac_bytes).unwrap();
        let Some(pac_entry) = zip::find(&inner, ".pac") else {
            // leeres Projekt ohne Schnitt: sauberer Fehler statt Absturz
            assert!(read_ref_project(&bytes).is_err(), "{path:?}");
            continue;
        };
        let pac = zip::read(&pac_bytes, pac_entry).unwrap();
        assert_eq!(
            encode(&parse(&pac).unwrap()),
            pac,
            "{path:?}: nicht byte-genau"
        );
        let rewritten = write_document(&bytes, &read_document(&bytes).unwrap()).unwrap();
        assert_eq!(
            read_document(&rewritten).unwrap(),
            read_document(&bytes).unwrap()
        );
        let raw = read_ref_project(&bytes).unwrap();
        let (p, notes) = project_from_ref(&bytes, "eigen").unwrap();
        assert_eq!(p.pieces.len(), raw.pieces.len(), "{path:?}: {notes:?}");
        // Nähte an Innenformen (Abnäher im Teil) werden noch nicht übernommen
        let outline_seams = raw
            .seams
            .iter()
            .filter(|s| s.a.shape.is_none() && s.b.shape.is_none())
            .count();
        assert_eq!(p.seams.len(), outline_seams, "{path:?}: {notes:?}");
        let inner: usize = raw.pieces.iter().map(|pc| pc.inner.len()).sum();
        let shapes: usize = p.pieces.iter().map(|pc| pc.internal_shapes.len()).sum();
        assert_eq!(shapes, inner, "{path:?}: {notes:?}");
        // beide Seiten jeder Naht gleich lang (± 5 %, Ärmelkugel hat Mehrweite)
        for s in &p.seams {
            let len = |sides: &[SeamSide]| -> f64 {
                sides
                    .iter()
                    .map(|x| {
                        let pc = p.piece(&x.piece_id).unwrap();
                        edge_length(&pc.outline, x.edge) * (x.to - x.from).abs()
                    })
                    .sum()
            };
            let (la, lb) = (len(&s.a), len(&s.b));
            assert!(
                (la - lb).abs() <= 0.05 * la.max(lb),
                "{path:?} {}: {la} / {lb}",
                s.id
            );
        }
        // simulierte Lage: Anfangs- und Endpunkte jeder Naht fallen zusammen
        for s in &raw.seams {
            let (Some(ma), Some(mb)) = (
                raw.pieces[s.a.piece].draped(),
                raw.pieces[s.b.piece].draped(),
            ) else {
                continue;
            };
            let at = |side: &RefSeamSide, m: &RefMesh, first: bool| -> [f32; 3] {
                let pc = &raw.pieces[side.piece];
                let l = &pc.lines[if first {
                    side.start_line
                } else {
                    side.end_line
                }];
                let r = if first {
                    side.ratio_start
                } else {
                    side.ratio_end
                };
                let p = pc.points[if r < 0.5 { l.start } else { l.end }];
                let t = pc.transform;
                let q = [p[0] + t[6], p[1] + t[7]];
                let j = (0..m.rest.len())
                    .min_by(|&i, &k| {
                        let d =
                            |v: [f32; 2]| (f64::from(v[0]) - q[0]).hypot(f64::from(v[1]) - q[1]);
                        d(m.rest[i]).total_cmp(&d(m.rest[k]))
                    })
                    .unwrap();
                m.positions[j]
            };
            for first in [true, false] {
                let (pa, pb) = (at(&s.a, ma, first), at(&s.b, mb, first));
                let gap =
                    ((pa[0] - pb[0]).powi(2) + (pa[1] - pb[1]).powi(2) + (pa[2] - pb[2]).powi(2))
                        .sqrt();
                assert!(gap < 5.0, "{path:?}: Nahtende {gap} mm auseinander");
            }
        }
        println!(
            "{:?}: {} Teile, {} Nähte, Hinweise: {notes:?}",
            path.file_name().unwrap(),
            p.pieces.len(),
            p.seams.len()
        );
        for pc in &p.pieces {
            let lens: Vec<String> = (0..pc.outline.len())
                .map(|e| format!("{:.1}", edge_length(&pc.outline, e)))
                .collect();
            println!("  {}: Kanten {}", pc.name, lens.join(" / "));
        }
    }
}

/// Quadrat 200 × 200 mm mit Linie `curve` als Kurve (`controls`) und einer
/// Raute als Innenform; optional Netzpunkte für die Kurvenlinie.
fn curved_piece(curve_controls: &[[f32; 2]], mesh_line: Option<&[[f32; 2]]>) -> Node {
    let pts = [
        [-100.0, -100.0],
        [100.0, -100.0],
        [100.0, 100.0],
        [-100.0, 100.0],
    ];
    let at = [300.0, 300.0];
    let mut lines: Vec<Node> = (0..4u32)
        .map(|i| line(i, (i + 1) % 4, if i == 1 { curve_controls } else { &[] }))
        .collect();
    let mut extra: Vec<(&str, Node)> = vec![];
    if let Some(ml) = mesh_line {
        // Netzpunkte in Blattkoordinaten, Indizes in der Reihenfolge Ende → Anfang
        let rest: Vec<f32> = ml
            .iter()
            .flat_map(|q| [q[0] + at[0], q[1] + at[1]])
            .collect();
        let n = ml.len() as u32;
        let Node::Map(items) = &mut lines[1] else {
            panic!()
        };
        items.push((
            "listMeshPoint".into(),
            maps(
                (0..n)
                    .rev()
                    .map(|i| map(vec![("uiMeshPointIndex", uint(i))]))
                    .collect(),
            ),
        ));
        extra.push(("baPosition3D", floats(&vec![0.0; 3 * n as usize])));
        extra.push((
            "mapFabricShape2D",
            map(vec![
                ("iFabricIndex", uint(0)),
                (
                    "mapMesh2D",
                    map(vec![
                        ("baRest", floats(&rest)),
                        ("baTri", uints(&[0, 1, 2])),
                    ]),
                ),
            ]),
        ));
    } else {
        extra.push(("mapFabricShape2D", map(vec![("iFabricIndex", uint(0))])));
    }
    let diamond = [[0.0, -40.0], [-10.0, 0.0], [0.0, 40.0], [10.0, 0.0]];
    let inner = map(vec![
        ("qsInnerShapeName", text("Abnäher")),
        ("bHole", boolean(true)),
        (
            "mapTransformer2D",
            map(vec![(
                "m3Matrix",
                mat3([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, -30.0, 10.0, 1.0]),
            )]),
        ),
        (
            "listPoint",
            maps(diamond.iter().map(|p| point(p[0], p[1])).collect()),
        ),
        (
            "listLine",
            maps((0..4u32).map(|i| line(i, (i + 1) % 4, &[])).collect()),
        ),
    ]);
    let mut items = vec![
        ("mapElement", map(vec![("qsNameUTF8", text("Vorderteil"))])),
        (
            "mapShape2D",
            map(vec![
                (
                    "mapTransformer2D",
                    map(vec![(
                        "m3Matrix",
                        mat3([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, at[0], at[1], 1.0]),
                    )]),
                ),
                (
                    "listPoint",
                    maps(pts.iter().map(|p| point(p[0], p[1])).collect()),
                ),
                ("listLine", maps(lines)),
            ]),
        ),
        ("listInnerShape", maps(vec![inner])),
    ];
    items.extend(extra);
    map(items)
}

fn curved_file(piece: Node) -> Vec<u8> {
    let dart_side = |start: u32, forward: bool| {
        maps(vec![map(vec![
            ("uiSelfIndex", uint(0)),
            ("uiStartIndex", uint(start)),
            ("uiEndIndex", uint(start)),
            ("bDirection", boolean(forward)),
            ("fRatioStart", float(0.0)),
            ("fRatioEnd", float(1.0)),
            ("uiDepth", uint(2)),
            ("uiShapeIndex", uint(0)),
        ])])
    };
    let tree = map(vec![(
        "mapPatternEditor",
        map(vec![
            (
                "mapPatternList",
                map(vec![("listPattern", maps(vec![piece]))]),
            ),
            (
                "mapSeamLinePairGroup",
                map(vec![(
                    "listSeamLinePairGroup",
                    maps(vec![seam(dart_side(0, true), dart_side(3, false))]),
                )]),
            ),
        ]),
    )]);
    with_prefix(deflate_zip("kurve.pac", &encode(&tree)))
}

#[test]
fn zwei_kurvenpunkte_sind_bezier_griffe() {
    let bytes = curved_file(curved_piece(&[[130.0, -40.0], [130.0, 40.0]], None));
    let file = read_ref_project(&bytes).unwrap();
    let pc = &file.pieces[0];
    assert_eq!(pc.lines[1].controls, vec![[130.0, -40.0], [130.0, 40.0]]);
    assert_eq!(pc.inner.len(), 1);
    assert_eq!(pc.inner[0].points[0], [-30.0, -30.0]);
    assert_eq!(file.seams[0].a.shape, Some(0));

    let (p, notes) = project_from_ref(&bytes, "Kurve").unwrap();
    let a = &p.pieces[0];
    // Griffe (relativ zum Punkt) treffen die Kurvenpunkte; die Kontur wird wie
    // beim DXF-Import neu angepasst, daher auf 0,5 mm genau
    let start = a
        .outline
        .iter()
        .position(|q| q.handle_out.is_some())
        .expect("Kurve mit Griffen");
    let q0 = a.outline[start].pos();
    let h = a.outline[start].handle_out.unwrap();
    assert_eq!(q0, [100.0, 0.0]);
    assert!(
        (h[0] - 30.0).abs() < 0.5 && (h[1] - 60.0).abs() < 0.5,
        "{h:?}"
    );
    // Abnäher: als Innenform da, Naht nicht, kein Loch (wird ja vernäht)
    assert_eq!(a.internal_shapes.len(), 1);
    assert!(!a.internal_shapes[0].hole);
    assert_eq!(a.internal_shapes[0].outline.len(), 4);
    assert!(p.seams.is_empty());
    assert!(notes.iter().any(|n| n.contains("Abnäher")), "{notes:?}");
    assert!(!notes.iter().any(|n| n.contains("genähert")));
}

#[test]
fn ein_kurvenpunkt_nimmt_die_netzpunkte() {
    // Halbkreis-artige Linie nach außen, Netz der Datei als Polylinie
    let ml: Vec<[f32; 2]> = (0..=10)
        .map(|i| {
            let t = i as f32 / 10.0;
            let y = -100.0 + 200.0 * t;
            [100.0 + 40.0 * (std::f32::consts::PI * t).sin(), y]
        })
        .collect();
    let bytes = curved_file(curved_piece(&[[140.0, 0.0]], Some(&ml)));
    let file = read_ref_project(&bytes).unwrap();
    let got = &file.pieces[0].lines[1].mesh_points;
    assert_eq!(got.len(), 11);
    assert!((got[0][1] + 100.0).abs() < 1e-4, "{got:?}");

    let (p, notes) = project_from_ref(&bytes, "Kurve").unwrap();
    assert!(!notes.iter().any(|n| n.contains("genähert")), "{notes:?}");
    let want: f64 = ml
        .windows(2)
        .map(|w| f64::from((w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])))
        .sum();
    let total: f64 = (0..p.pieces[0].outline.len())
        .map(|e| edge_length(&p.pieces[0].outline, e))
        .sum();
    // drei gerade Seiten à 200 mm plus Kurve
    assert!((total - (600.0 + want)).abs() < 1.0, "{total} {want}");
}
