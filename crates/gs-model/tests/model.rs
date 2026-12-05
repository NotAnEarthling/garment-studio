use gs_model::commands::seam_length;
use gs_model::geometry::{edge_length, nearest_edge};
use gs_model::presets::{rectangle_piece, tshirt_project};
use gs_model::*;

#[test]
fn speichern_und_laden_ergibt_dasselbe_dokument() {
    let p = tshirt_project();
    assert_eq!(parse_project(&serialize_project(&p)).unwrap(), p);
}

#[test]
fn laedt_eine_datei_aus_der_web_fassung() {
    let json = include_str!("fixtures/tshirt-web.garment.json");
    let p = parse_project(json).unwrap();
    // Die Web-Fassung rechnete gröber: 16 mm Netzweite, 20 Teilschritte.
    let mut expected = tshirt_project();
    // Nahtzugaben kennt die Web-Fassung nicht.
    for pc in &mut expected.pieces {
        pc.resolution = 16.0;
        pc.seam_allowance = 0.0;
    }
    expected.sim.substeps = 20;
    // Die Web-Datei hat drei Stoffe; sie bekommen die Kennwerte der Bibliothek,
    // nur das Gewicht stammt aus der Datei.
    assert_eq!(p.fabrics.len(), 3);
    for f in &p.fabrics {
        let lib = expected.fabric(&f.id).unwrap();
        assert_eq!(f.stretch_warp, lib.stretch_warp);
        assert_eq!(f.bend_weft, lib.bend_weft);
    }
    expected.fabrics = p.fabrics.clone();
    // Die Vorlage hat seither einen besseren Schnitt (Arm- und Halsloch rechtwinklig
    // zur Schulter); die Datei behält ihren alten.
    assert_eq!(p.pieces.len(), expected.pieces.len());
    for (a, b) in p.pieces.iter().zip(&mut expected.pieces) {
        assert_eq!(a.outline.len(), b.outline.len());
        b.outline = a.outline.clone();
    }
    assert_eq!(p, expected);
}

#[test]
fn meldet_kaputte_dateien_verstaendlich() {
    assert!(
        parse_project("{")
            .unwrap_err()
            .to_string()
            .contains("kein JSON")
    );
    let mut bad = tshirt_project();
    bad.seams = vec![Seam {
        id: "x".into(),
        a: vec![SeamSide::whole("nix", 0)],
        b: vec![SeamSide::whole("front", 0)],
        direction: SeamDirection::Opposite,
    }];
    assert!(
        parse_project(&serialize_project(&bad))
            .unwrap_err()
            .to_string()
            .contains("Teil nix fehlt")
    );
    let newer = Project {
        version: 99,
        ..tshirt_project()
    };
    assert!(
        parse_project(&serialize_project(&newer))
            .unwrap_err()
            .to_string()
            .contains("neuer als dieses Programm")
    );
}

#[test]
fn rueckgaengig_und_wiederholen() {
    let mut h = History::new(tshirt_project());
    let start = h.present().clone();
    h.apply(&Command::MovePoint {
        id: "front".into(),
        index: 0,
        x: -300.0,
        y: 0.0,
    })
    .unwrap();
    h.apply(&Command::TranslatePiece {
        id: "back".into(),
        dx: 10.0,
        dy: 0.0,
    })
    .unwrap();
    assert_eq!(h.present().pieces[0].outline[0].x, -300.0);
    h.undo();
    h.undo();
    assert_eq!(h.present(), &start);
    h.redo();
    assert_eq!(h.present().pieces[0].outline[0].x, -300.0);
}

#[test]
fn ziehen_mit_der_maus_ist_ein_einziger_schritt() {
    let mut h = History::new(tshirt_project());
    let start = h.present().clone();
    h.begin_gesture();
    for i in 0..20 {
        h.apply(&Command::MovePoint {
            id: "front".into(),
            index: 0,
            x: -270.0 - i as f64,
            y: 0.0,
        })
        .unwrap();
    }
    h.end_gesture();
    h.undo();
    assert_eq!(h.present(), &start);
    assert!(!h.can_undo());
}

#[test]
fn punkt_einfuegen_verschiebt_naehte_auf_spaetere_kanten() {
    let p = tshirt_project();
    let q = Command::InsertPoint {
        id: "front".into(),
        edge: 0,
        x: 0.0,
        y: 0.0,
        fraction: 0.5,
    }
    .apply(&p)
    .unwrap();
    let side = q.seams.iter().find(|s| s.id == "side-l").unwrap();
    assert_eq!(side.a[0].edge, 2);
    assert_eq!(q.pieces[0].outline.len(), p.pieces[0].outline.len() + 1);
}

#[test]
fn punkt_einfuegen_auf_einer_nahtkante_behaelt_die_naht_auf_der_groesseren_haelfte() {
    let p = tshirt_project();
    let q = Command::InsertPoint {
        id: "front".into(),
        edge: 1,
        x: 270.0,
        y: 100.0,
        fraction: 100.0 / 450.0,
    }
    .apply(&p)
    .unwrap();
    let side = q.seams.iter().find(|s| s.id == "side-l").unwrap();
    assert_eq!(side.a[0].edge, 2);
    assert!(side.a[0].from.abs() < 1e-6);
    assert!((side.a[0].to - 1.0).abs() < 1e-6);
}

#[test]
fn punkt_loeschen_entfernt_betroffene_naehte() {
    let p = tshirt_project();
    let q = Command::DeletePoint {
        id: "front".into(),
        index: 2,
    }
    .apply(&p)
    .unwrap();
    assert!(!q.seams.iter().any(|s| s.id == "side-l"));
    assert!(!q.seams.iter().any(|s| s.id == "arm-l-front"));
    assert_eq!(
        q.seams.iter().find(|s| s.id == "shoulder-l").unwrap().a[0].edge,
        2
    );
}

#[test]
fn teil_loeschen_entfernt_seine_naehte_und_naehte_pruefen_ihre_kanten() {
    let p = Command::RemovePiece("sleeveL".into())
        .apply(&tshirt_project())
        .unwrap();
    assert!(p.seams.iter().all(|s| !s.touches("sleeveL")));
    let r = Command::AddPiece(rectangle_piece("r", "Rechteck", 200.0, 100.0, 0.0, 0.0))
        .apply(&p)
        .unwrap();
    let err = Command::AddSeam(Seam {
        id: "x".into(),
        a: vec![SeamSide::whole("r", 9)],
        b: vec![SeamSide::whole("front", 0)],
        direction: SeamDirection::Opposite,
    })
    .apply(&r)
    .unwrap_err();
    assert!(err.contains("Kante 9"), "{err}");
}

#[test]
fn findet_die_naechste_kante_zu_einem_punkt() {
    let p = tshirt_project();
    let e = nearest_edge(&p.pieces[0].outline, [280.0, 225.0]);
    assert_eq!(e.edge, 1);
    assert!((e.fraction - 0.5).abs() < 0.01);
    assert!((edge_length(&p.pieces[0].outline, 0) - 540.0).abs() < 1e-6);
}

#[test]
fn nahtlaengen_des_tshirts_passen_zusammen() {
    let p = tshirt_project();
    for s in &p.seams {
        let (la, lb) = (seam_length(&p, &s.a), seam_length(&p, &s.b));
        assert!(
            (la - lb).abs() / la.max(lb) < 0.08,
            "{}: {la:.0} / {lb:.0}",
            s.id
        );
    }
}

#[test]
fn m_n_naht_wird_gespeichert_und_alte_einzelseiten_bleiben_objekte() {
    use gs_model::{Command, Seam, SeamDirection, SeamSide};
    let p = tshirt_project();
    // freie Naht (halbe Kante) gegen zwei Abschnitte
    let seam = Seam {
        id: "mn".into(),
        a: vec![SeamSide {
            from: 0.0,
            to: 0.5,
            ..SeamSide::whole("front", 0)
        }],
        b: vec![SeamSide::whole("back", 0), SeamSide::whole("sleeveL", 0)],
        direction: SeamDirection::Opposite,
    };
    let q = Command::AddSeam(seam.clone()).apply(&p).unwrap();
    let json = serialize_project(&q);
    assert_eq!(parse_project(&json).unwrap(), q);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let seams = v["seams"].as_array().unwrap();
    assert!(
        seams[0]["a"].is_object(),
        "1:1-Seiten bleiben Objekte wie in der Web-Fassung"
    );
    assert_eq!(seams.last().unwrap()["b"].as_array().unwrap().len(), 2);
    // Teil löschen entfernt nur den betroffenen Abschnitt, die Naht bleibt
    let r = Command::RemovePiece("sleeveL".into()).apply(&q).unwrap();
    assert!(
        !r.seams.iter().any(|s| s.id == "mn"),
        "Naht mit Teil verschwindet ganz"
    );
    // Punkt löschen entfernt nur Abschnitte auf den betroffenen Kanten
    let r = Command::DeletePoint {
        id: "sleeveL".into(),
        index: 2,
    }
    .apply(&q)
    .unwrap();
    let mn = r.seams.iter().find(|s| s.id == "mn").unwrap();
    assert_eq!(mn.b.len(), 2);
    let leer = Seam { b: vec![], ..seam };
    assert!(Command::AddSeam(leer).apply(&p).is_err());
}

#[test]
fn innenlinien_formen_pins_und_zustand() {
    use gs_model::{Command, InternalLine, InternalShape, OutlinePoint, PieceState, Pin};
    let p = tshirt_project();
    let line = InternalLine {
        id: "falte".into(),
        points: vec![[0.0, 100.0], [0.0, 400.0]],
        fold_angle: 180.0,
    };
    let q = Command::AddInternalLine {
        piece_id: "front".into(),
        line: line.clone(),
    }
    .apply(&p)
    .unwrap();
    let q = Command::SetFoldAngle {
        piece_id: "front".into(),
        id: "falte".into(),
        angle: 90.0,
    }
    .apply(&q)
    .unwrap();
    assert_eq!(q.piece("front").unwrap().internal_lines[0].fold_angle, 90.0);
    let draussen = InternalLine {
        points: vec![[0.0, 100.0], [5000.0, 100.0]],
        ..line
    };
    assert!(
        Command::AddInternalLine {
            piece_id: "front".into(),
            line: draussen
        }
        .apply(&p)
        .is_err()
    );
    let shape = InternalShape {
        id: "loch".into(),
        outline: vec![
            OutlinePoint::corner(-30.0, 200.0),
            OutlinePoint::corner(30.0, 200.0),
            OutlinePoint::corner(0.0, 250.0),
        ],
        hole: true,
    };
    let q = Command::AddInternalShape {
        piece_id: "front".into(),
        shape,
    }
    .apply(&q)
    .unwrap();
    let q = Command::SetPieceState {
        id: "back".into(),
        state: PieceState::Frozen,
    }
    .apply(&q)
    .unwrap();
    let pin = Pin {
        id: "pin1".into(),
        piece_id: "back".into(),
        at: [0.0, 300.0],
        target: [0.0, 1.2, -0.2],
    };
    let q = Command::AddPin(pin).apply(&q).unwrap();
    assert_eq!(parse_project(&serialize_project(&q)).unwrap(), q);
    let r = Command::RemovePiece("back".into()).apply(&q).unwrap();
    assert!(r.pins.is_empty());
    let r = Command::ClearPins(None).apply(&q).unwrap();
    assert!(r.pins.is_empty());
}

#[test]
fn stoffwerte_und_fadenlauf_aendern() {
    let p = tshirt_project();
    let id = p.pieces[0].id.clone();
    let mut f = p.fabric(&p.pieces[0].fabric_id).unwrap().clone();
    f.bend_warp = 50.0;
    f.friction = 7.0; // wird begrenzt
    let q = Command::SetFabric(f.clone()).apply(&p).unwrap();
    let g = q.fabric(&f.id).unwrap();
    assert_eq!(g.bend_warp, 50.0);
    assert_eq!(g.friction, 1.0);
    let q = Command::SetGrain {
        id: id.clone(),
        grain: -45.0,
    }
    .apply(&q)
    .unwrap();
    assert_eq!(q.pieces[0].grain, 315.0);
    let mut copy = f.clone();
    copy.id = "eigen".into();
    let q = Command::AddFabric(copy.clone()).apply(&q).unwrap();
    assert!(Command::AddFabric(copy).apply(&q).is_err());
    assert_eq!(parse_project(&serialize_project(&q)).unwrap(), q);
}
