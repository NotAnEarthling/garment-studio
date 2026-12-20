//! Nachzeichnen einer Fläche als neues Teil.

use gs_model::geometry::{area, bounds, outline_polygon};
use gs_model::presets::tshirt_project;
use gs_model::{Command, InternalLine, InternalShape, OutlinePoint, Project};

/// Vorderteil mit einer eingezeichneten Tasche: drei Linien, die mit der
/// Saumkante ein Rechteck bilden (Tasche sitzt am Saum, wie eine Kängurutasche).
fn pocket_project() -> (Project, [f64; 4]) {
    let mut p = tshirt_project();
    let pc = &mut p.pieces[0];
    let poly = outline_polygon(&pc.outline, 16);
    let b = bounds(&poly);
    let cx = (b.min_x + b.max_x) / 2.0;
    let (x0, x1) = (cx - 80.0, cx + 80.0);
    let h = 150.0;
    let (y_hem, y_top) = (b.min_y, b.min_y + h);
    pc.internal_lines.push(InternalLine {
        id: "l1".into(),
        points: vec![[x0, y_hem], [x0, y_top]],
        fold_angle: 180.0,
    });
    pc.internal_lines.push(InternalLine {
        id: "l2".into(),
        points: vec![[x1, y_hem], [x1, y_top]],
        fold_angle: 180.0,
    });
    // Obere Taschenkante als Linie quer über das ganze Teil
    pc.internal_lines.push(InternalLine {
        id: "l3".into(),
        points: vec![[b.min_x - 10.0, y_top], [b.max_x + 10.0, y_top]],
        fold_angle: 180.0,
    });
    (p, [x0, x1, y_hem, y_top])
}

#[test]
fn eingezeichnete_flaeche_wird_eigenes_teil() {
    let (p, [x0, x1, y0, y1]) = pocket_project();
    let q = Command::TraceArea {
        id: "front".into(),
        at: [(x0 + x1) / 2.0, (y0 + y1) / 2.0],
        new_id: "tasche".into(),
    }
    .apply(&p)
    .unwrap();
    // Ausgangsteil unverändert
    assert_eq!(q.piece("front"), p.piece("front"));
    let t = q.piece("tasche").unwrap();
    let b = bounds(&outline_polygon(&t.outline, 16));
    assert!(
        (b.min_x - x0).abs() < 1.0 && (b.max_x - x1).abs() < 1.0,
        "{b:?}"
    );
    assert!((b.max_y - y1).abs() < 1.0, "{b:?}");
    let a = area(&t.outline);
    let expect = (x1 - x0) * (y1 - y0);
    assert!((a - expect).abs() / expect < 0.03, "{a} vs {expect}");
    assert_eq!(t.layer, p.piece("front").unwrap().layer + 1);
    assert!(q.seams.len() == p.seams.len());
}

#[test]
fn innenform_wird_als_teil_nachgezeichnet() {
    let mut p = tshirt_project();
    let pc = &mut p.pieces[0];
    let b = bounds(&outline_polygon(&pc.outline, 16));
    let (cx, cy) = ((b.min_x + b.max_x) / 2.0, (b.min_y + b.max_y) / 2.0);
    let shape: Vec<_> = [[-40.0, -30.0], [40.0, -30.0], [40.0, 30.0], [-40.0, 30.0]]
        .iter()
        .map(|d| OutlinePoint::corner(cx + d[0], cy + d[1]))
        .collect();
    pc.internal_shapes.push(InternalShape {
        id: "form".into(),
        outline: shape.clone(),
        hole: false,
    });
    let q = Command::TraceArea {
        id: "front".into(),
        at: [cx, cy],
        new_id: "flicken".into(),
    }
    .apply(&p)
    .unwrap();
    assert_eq!(q.piece("flicken").unwrap().outline, shape);
}

#[test]
fn ohne_begrenzende_linie_gibt_es_nichts_nachzuzeichnen() {
    let p = tshirt_project();
    let b = bounds(&outline_polygon(&p.pieces[0].outline, 16));
    let err = Command::TraceArea {
        id: "front".into(),
        at: [(b.min_x + b.max_x) / 2.0, (b.min_y + b.max_y) / 2.0],
        new_id: "x".into(),
    }
    .apply(&p)
    .unwrap_err();
    assert!(err.contains("Innenlinie"), "{err}");
}

/// Linienmodus: drei Innenlinien bilden ein Dreieck; daraus wird ein Teil bzw. eine
/// Innenform. Eine offene Auswahl ergibt nichts.
#[test]
fn linienmodus_verkettet_gewaehlte_linien_zu_einer_flaeche() {
    let mut p = tshirt_project();
    let pc = &mut p.pieces[0];
    let b = bounds(&outline_polygon(&pc.outline, 16));
    let cx = (b.min_x + b.max_x) / 2.0;
    let cy = (b.min_y + b.max_y) / 2.0;
    let (a, bb, c) = ([cx - 60.0, cy], [cx + 60.0, cy], [cx, cy + 90.0]);
    for (id, from, to) in [("t1", a, bb), ("t2", c, bb), ("t3", c, a)] {
        pc.internal_lines.push(InternalLine {
            id: id.into(),
            points: vec![from, to],
            fold_angle: 180.0,
        });
    }
    let lines: Vec<String> = ["t1", "t2", "t3"].map(String::from).to_vec();
    let cmd = |as_shape: bool, lines: Vec<String>| Command::TraceLines {
        id: "front".into(),
        edges: vec![],
        lines,
        new_id: "dreieck".into(),
        as_shape,
    };
    let q = cmd(false, lines.clone()).apply(&p).unwrap();
    let t = q.piece("dreieck").unwrap();
    assert!((area(&t.outline).abs() - 0.5 * 120.0 * 90.0).abs() < 0.5);
    assert_eq!(t.outline.len(), 3);
    let q = cmd(true, lines.clone()).apply(&p).unwrap();
    let sh: &InternalShape = q.piece("front").unwrap().internal_shapes.last().unwrap();
    assert_eq!(sh.id, "dreieck");
    assert!((area(&sh.outline).abs() - 5400.0).abs() < 0.5);
    assert!(cmd(false, lines[..2].to_vec()).apply(&p).is_err());
    // die ganze Kontur über ihre Kanten nachgezeichnet: gleiche Fläche wie das Teil
    let n = p.pieces[0].outline.len();
    let q = Command::TraceLines {
        id: "front".into(),
        edges: (0..n).rev().collect(),
        lines: vec![],
        new_id: "kopie".into(),
        as_shape: false,
    }
    .apply(&p)
    .unwrap();
    let a0 = area(&p.pieces[0].outline).abs();
    let a1 = area(&q.piece("kopie").unwrap().outline).abs();
    assert!((a1 - a0).abs() / a0 < 0.01, "{a1} vs {a0}");
    let _ = OutlinePoint::corner(0.0, 0.0);
}
