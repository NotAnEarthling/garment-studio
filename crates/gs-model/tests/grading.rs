use gs_model::geometry::{bounds, edge_length, outline_polygon};
use gs_model::grading::{active, graded};
use gs_model::presets::{tshirt_graded, tshirt_project};
use gs_model::{Command, Grading, History, parse_project, serialize_project};

fn width(p: &gs_model::Project, id: &str) -> f64 {
    let b = bounds(&outline_polygon(&p.piece(id).unwrap().outline, 16));
    b.max_x - b.min_x
}

fn height(p: &gs_model::Project, id: &str) -> f64 {
    let b = bounds(&outline_polygon(&p.piece(id).unwrap().outline, 16));
    b.max_y - b.min_y
}

#[test]
fn groessensatz_waechst_je_groesse_um_die_regel() {
    let p = tshirt_graded();
    let g = p.grading.clone().unwrap();
    assert_eq!(g.base_name(), "38");
    let base = graded(&p, g.base);
    assert!((width(&base, "front") - width(&tshirt_project(), "front")).abs() < 1e-9);
    // 40: eine Größe größer, 20 mm breiter, 6 mm länger
    let s40 = graded(&p, g.index_of("40").unwrap());
    assert!((width(&s40, "front") - width(&base, "front") - 20.0).abs() < 0.2);
    assert!((height(&s40, "front") - height(&base, "front") - 6.0).abs() < 0.2);
    // 34: zwei Größen kleiner
    let s34 = graded(&p, g.index_of("34").unwrap());
    assert!((width(&base, "front") - width(&s34, "front") - 40.0).abs() < 0.3);
    // 46 springt um 1,5 Schritte gegenüber 44
    let s44 = graded(&p, g.index_of("44").unwrap());
    let s46 = graded(&p, g.index_of("46").unwrap());
    assert!((width(&s46, "front") - width(&s44, "front") - 30.0).abs() < 0.3);
    // Oberkante (Schulter) bleibt stehen, der Saum wandert nach unten
    let top = |p: &gs_model::Project| {
        bounds(&outline_polygon(&p.piece("front").unwrap().outline, 16)).max_y
    };
    assert!((top(&s46) - top(&base)).abs() < 1e-6);
    assert!(s46.grading.is_none());
}

#[test]
fn naehte_bleiben_in_jeder_groesse_gleich_lang() {
    let p = tshirt_graded();
    let g = p.grading.clone().unwrap();
    for i in 0..g.sizes.len() {
        let q = graded(&p, i);
        // Seitennaht vorn/hinten und Schulternaht
        for (a, ea, b, eb) in [("front", 1, "back", 8), ("front", 3, "back", 6)] {
            let la = edge_length(&q.piece(a).unwrap().outline, ea);
            let lb = edge_length(&q.piece(b).unwrap().outline, eb);
            assert!(
                (la - lb).abs() < 0.5,
                "Größe {}: {la} gegen {lb}",
                g.sizes[i].name
            );
        }
    }
}

#[test]
fn aktive_groesse_wird_simuliert_und_gespeichert() {
    let mut h = History::new(tshirt_graded());
    let i42 = h
        .present()
        .grading
        .as_ref()
        .unwrap()
        .index_of("42")
        .unwrap();
    h.apply(&Command::SetActiveSize(i42)).unwrap();
    let a = active(h.present());
    assert!((width(&a, "front") - width(h.present(), "front") - 40.0).abs() < 0.3);
    let back = parse_project(&serialize_project(h.present())).unwrap();
    assert_eq!(back.grading.as_ref().unwrap().active, i42);
    assert_eq!(&back, h.present());
    assert!(h.apply(&Command::SetActiveSize(99)).is_err());
}

#[test]
fn regel_einzeln_setzen_und_einfuegen_mittelt() {
    let mut h = History::new(tshirt_project());
    h.apply(&Command::SetGrading(Some(Grading::even(
        &["S", "M", "L"],
        1,
    ))))
    .unwrap();
    h.apply(&Command::SetGrade {
        id: "front".into(),
        index: 0,
        grade: Some([-10.0, -4.0]),
    })
    .unwrap();
    h.apply(&Command::SetGrade {
        id: "front".into(),
        index: 1,
        grade: Some([10.0, -4.0]),
    })
    .unwrap();
    // Punkt in der Mitte der Saumkante bekommt die gemittelte Regel
    h.apply(&Command::InsertPoint {
        id: "front".into(),
        edge: 0,
        x: 0.0,
        y: 0.0,
        fraction: 0.5,
    })
    .unwrap();
    let pt = &h.present().piece("front").unwrap().outline[1];
    assert_eq!(pt.grade, Some([0.0, -4.0]));
    let l = graded(h.present(), 2);
    let hem = &l.piece("front").unwrap().outline;
    assert!((hem[0].x - (-280.0)).abs() < 1e-9 && (hem[0].y - (-4.0)).abs() < 1e-9);
    // Spiegeln dreht die Regel mit
    h.apply(&Command::MirrorPiece {
        id: "front".into(),
        axis: gs_model::MirrorAxis::Vertical,
    })
    .unwrap();
    let m = graded(h.present(), 2);
    assert!((width(&m, "front") - width(h.present(), "front") - 20.0).abs() < 0.2);
}

#[test]
fn innenlinien_und_pins_folgen_der_kontur() {
    let mut p = tshirt_graded();
    p.pieces[0].internal_lines.push(gs_model::InternalLine {
        id: "l1".into(),
        points: vec![[-270.0, 0.0], [270.0, 0.0]],
        fold_angle: 180.0,
    });
    p.pins.push(gs_model::Pin {
        id: "pin1".into(),
        piece_id: "front".into(),
        at: [270.0, 0.0],
        target: [0.0, 1.0, 0.2],
    });
    let i46 = p.grading.as_ref().unwrap().index_of("46").unwrap();
    let q = graded(&p, i46);
    let corner = q.pieces[0].outline[1].pos();
    let line = &q.pieces[0].internal_lines[0].points;
    assert!((line[1][0] - corner[0]).abs() < 1e-9 && (line[1][1] - corner[1]).abs() < 1e-9);
    assert!((q.pins[0].at[0] - corner[0]).abs() < 1e-9);
}

#[test]
fn lagentest_aeusseres_shirt_ist_gradiert_nicht_skaliert() {
    let p = gs_model::presets::layered_tshirts("denim-light", "44", 1);
    assert_eq!(p.pieces.len(), 8);
    assert_eq!(p.seams.len(), 20);
    assert!(p.fabric("denim-light").is_some());
    for id in ["front", "back", "sleeveL", "sleeveR"] {
        let outer = p.piece(&format!("{id}-2")).unwrap();
        assert_eq!(outer.layer, 1);
        assert_eq!(p.piece(id).unwrap().layer, 0);
        // drei Größen größer: Rumpf 3 × 20 mm, Ärmel 3 × 8 mm weiter
        let grow = if id.starts_with("sleeve") { 24.0 } else { 60.0 };
        let w = width(&p, &format!("{id}-2")) - width(&p, id);
        assert!((w - grow).abs() < 0.5, "{id}: {w}");
    }
    // Schulter bleibt stehen (beim Hochskalieren wanderte sie 10 % nach oben)
    let top = |id: &str| bounds(&outline_polygon(&p.piece(id).unwrap().outline, 16)).max_y;
    assert!((top("front-2") - top("front")).abs() < 1e-6);
    assert!(p.grading.is_none());
}
