//! Maßpunkte: Länge am Schnitt, je Größe und nach Kantenänderungen.
use gs_model::grading::{Grading, graded, proportional_rules};
use gs_model::presets::{empty_project, rectangle_piece};
use gs_model::*;

fn project() -> Project {
    let mut p = empty_project();
    p.pieces = vec![rectangle_piece("a", "A", 100.0, 80.0, 0.0, 0.0)];
    p
}

fn pt(edge: usize, t: f64) -> MeasurePoint {
    MeasurePoint {
        piece_id: "a".into(),
        edge,
        t,
    }
}

fn measure(id: &str, a: MeasurePoint, b: MeasurePoint, kind: MeasureKind) -> Measure {
    Measure {
        id: id.into(),
        name: id.into(),
        a,
        b,
        kind,
    }
}

#[test]
fn masspunkte_messen_gerade_und_entlang_der_kontur() {
    let p = project();
    // Unterkante ganz: 100 mm; gerade von unten links nach oben links: 80 mm
    let along = measure("breite", pt(0, 0.0), pt(0, 1.0), MeasureKind::Along);
    let height = measure("hoehe", pt(0, 0.0), pt(2, 1.0), MeasureKind::Straight);
    // entlang über drei Kanten: 100 + 80 + 100 = 280 mm
    let u = measure("u", pt(0, 0.0), pt(2, 1.0), MeasureKind::Along);
    let mut p = Command::SetMeasure(along.clone()).apply(&p).unwrap();
    p = Command::SetMeasure(height.clone()).apply(&p).unwrap();
    p = Command::SetMeasure(u.clone()).apply(&p).unwrap();
    assert!((along.length(&p).unwrap() - 100.0).abs() < 1e-6);
    assert!((height.length(&p).unwrap() - 80.0).abs() < 1e-6);
    assert!((u.length(&p).unwrap() - 280.0).abs() < 1e-6);
    assert_eq!(
        parse_project(&serialize_project(&p)).unwrap().measures,
        p.measures
    );
    // ohne Länge oder auf fehlender Kante: abgelehnt
    let zero = measure("z", pt(0, 0.5), pt(0, 0.5), MeasureKind::Straight);
    assert!(Command::SetMeasure(zero).apply(&p).is_err());
    assert!(
        Command::SetMeasure(measure("k", pt(9, 0.0), pt(0, 1.0), MeasureKind::Straight))
            .apply(&p)
            .is_err()
    );
    assert!(
        Command::RemoveMeasure("hoehe".into())
            .apply(&p)
            .unwrap()
            .measures
            .len()
            == 2
    );
    assert!(
        Command::RemovePiece("a".into())
            .apply(&p)
            .unwrap()
            .measures
            .is_empty()
    );
}

#[test]
fn masspunkte_folgen_der_groesse_und_neuen_punkten() {
    let mut p = project();
    p.pieces[0] = proportional_rules(&p.pieces[0], 10.0, 0.0);
    p.grading = Some(Grading::even(&["S", "M", "L"], 1));
    let along = measure("breite", pt(0, 0.0), pt(0, 1.0), MeasureKind::Along);
    p = Command::SetMeasure(along.clone()).apply(&p).unwrap();
    let sizes: Vec<f64> = (0..3)
        .map(|k| along.length(&graded(&p, k)).unwrap())
        .collect();
    assert!(
        (sizes[0] - 90.0).abs() < 0.5
            && (sizes[1] - 100.0).abs() < 1e-6
            && (sizes[2] - 110.0).abs() < 0.5,
        "{sizes:?}"
    );
    // Punkt in die Unterkante einfügen: Maßpunkt misst weiter die ganze Kante
    let q = Command::InsertPoint {
        id: "a".into(),
        edge: 0,
        x: 0.0,
        y: 0.0,
        fraction: 0.5,
    }
    .apply(&p)
    .unwrap();
    let m = &q.measures[0];
    assert!((m.length(&q).unwrap() - 100.0).abs() < 1e-6, "{m:?}");
}
