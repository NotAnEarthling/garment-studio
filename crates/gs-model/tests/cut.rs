//! Schneiden und Nähen an einer Innenlinie.

use gs_model::commands::seam_length;
use gs_model::geometry::{area, bounds, outline_polygon, perimeter};
use gs_model::presets::tshirt_project;
use gs_model::{Command, InternalLine, InternalShape, OutlinePoint, Project};

/// Waagerechte Linie quer über das Vorderteil auf Anteil `t` der Höhe; die Enden
/// liegen etwas außerhalb (werden auf die Kontur gekürzt).
fn with_cut_line(t: f64, over: f64) -> (Project, f64) {
    let mut p = tshirt_project();
    let pc = &mut p.pieces[0];
    let b = bounds(&outline_polygon(&pc.outline, 16));
    let y = b.min_y + t * (b.max_y - b.min_y);
    pc.internal_lines.push(InternalLine {
        id: "schnitt".into(),
        points: vec![[b.min_x - over, y], [b.max_x + over, y]],
        fold_angle: 180.0,
    });
    (p, y)
}

fn cut(p: &Project, seam: bool) -> Result<Project, String> {
    Command::CutPiece {
        id: "front".into(),
        line_id: "schnitt".into(),
        new_id: "front2".into(),
        seam_id: seam.then(|| "schnittnaht".into()),
    }
    .apply(p)
}

#[test]
fn schneiden_und_naehen_teilt_flaeche_und_naht_schliesst_den_schnitt() {
    let (p, _) = with_cut_line(0.4, 10.0);
    let before = p.piece("front").unwrap().clone();
    let q = cut(&p, true).unwrap();
    assert_eq!(q.pieces.len(), p.pieces.len() + 1);
    let (a, b) = (q.piece("front").unwrap(), q.piece("front2").unwrap());
    // Fläche bleibt erhalten
    let sum = area(&a.outline) + area(&b.outline);
    let orig = area(&before.outline);
    assert!((sum - orig).abs() / orig < 2e-3, "{sum} vs {orig}");
    // Naht über die ganze Schnittlänge, beide Seiten gleich lang
    let s = q.seams.iter().find(|s| s.id == "schnittnaht").unwrap();
    let (la, lb) = (seam_length(&q, &s.a), seam_length(&q, &s.b));
    assert!((la - lb).abs() < 0.5, "{la} vs {lb}");
    // Umfang: alte Kontur plus zweimal die Schnittkante
    let per = perimeter(&a.outline) + perimeter(&b.outline);
    assert!((per - perimeter(&before.outline) - 2.0 * la).abs() < 1.0);
    // Die Innenlinie ist im Schnitt aufgegangen
    assert!(a.internal_lines.is_empty() && b.internal_lines.is_empty());
    // Beide Teile liegen an derselben Stelle an der Figur
    assert_eq!(a.placement, b.placement);
}

#[test]
fn seitennaehte_bleiben_ueber_beide_teile_vollstaendig() {
    let (p, _) = with_cut_line(0.4, 10.0);
    let q = cut(&p, true).unwrap();
    for id in ["side-l", "side-r"] {
        let s0 = p.seams.iter().find(|s| s.id == id).unwrap();
        let s1 = q.seams.iter().find(|s| s.id == id).unwrap();
        let (l0, l1) = (seam_length(&p, &s0.a), seam_length(&q, &s1.a));
        assert!((l0 - l1).abs() < 0.5, "{id}: {l0} vs {l1}");
        // die Vorderseite der Seitennaht liegt jetzt auf beiden Teilen
        let pieces: Vec<_> = s1.sides().map(|x| x.piece_id.as_str()).collect();
        assert!(
            pieces.contains(&"front") && pieces.contains(&"front2"),
            "{pieces:?}"
        );
    }
    // alle Nahtabschnitte zeigen auf vorhandene Kanten
    for s in &q.seams {
        for side in s.sides() {
            let pc = q.piece(&side.piece_id).unwrap();
            assert!(side.edge < pc.outline.len(), "{} {}", s.id, side.edge);
        }
    }
}

#[test]
fn nur_schneiden_legt_keine_naht_an() {
    let (p, _) = with_cut_line(0.4, 10.0);
    let q = cut(&p, false).unwrap();
    assert_eq!(q.seams.len(), p.seams.len());
    assert!(q.piece("front2").is_some());
}

#[test]
fn zu_kurze_linie_wird_bis_zur_kontur_verlaengert() {
    let (p, _) = with_cut_line(0.4, -20.0);
    let q = cut(&p, true).unwrap();
    let (a, b) = (q.piece("front").unwrap(), q.piece("front2").unwrap());
    let orig = area(&p.pieces[0].outline);
    assert!(((area(&a.outline) + area(&b.outline)) - orig).abs() / orig < 2e-3);
}

#[test]
fn linie_durch_ein_loch_wird_abgelehnt() {
    let (mut p, y) = with_cut_line(0.4, 10.0);
    let b = bounds(&outline_polygon(&p.pieces[0].outline, 16));
    let cx = (b.min_x + b.max_x) / 2.0;
    p.pieces[0].internal_shapes.push(InternalShape {
        id: "loch".into(),
        outline: vec![
            OutlinePoint::corner(cx - 20.0, y - 20.0),
            OutlinePoint::corner(cx + 20.0, y - 20.0),
            OutlinePoint::corner(cx + 20.0, y + 20.0),
            OutlinePoint::corner(cx - 20.0, y + 20.0),
        ],
        hole: true,
    });
    let err = cut(&p, true).unwrap_err();
    assert!(err.contains("Loch"), "{err}");
}

#[test]
fn rueckgaengig_liefert_das_alte_teil() {
    let (p, _) = with_cut_line(0.4, 10.0);
    let mut h = gs_model::History::new(p.clone());
    h.apply(&Command::CutPiece {
        id: "front".into(),
        line_id: "schnitt".into(),
        new_id: "front2".into(),
        seam_id: Some("schnittnaht".into()),
    })
    .unwrap();
    h.undo();
    assert_eq!(h.present(), &p);
}

/// Anfangs- und Endpunkt einer Nahtseite im Teil (mm).
fn side_ends(p: &Project, side: &[gs_model::SeamSide]) -> ([f64; 2], [f64; 2]) {
    use gs_model::trims::side_polyline;
    let first = side_polyline(p.piece(&side[0].piece_id).unwrap(), &side[0], 5.0);
    let last_side = side.last().unwrap();
    let last = side_polyline(p.piece(&last_side.piece_id).unwrap(), last_side, 5.0);
    (first[0], *last.last().unwrap())
}

#[test]
fn schnittnaht_verbindet_gleiche_stellen_auch_bei_geknickter_linie() {
    let mut p = tshirt_project();
    let pc = &mut p.pieces[0];
    let b = bounds(&outline_polygon(&pc.outline, 16));
    let (y0, y1) = (
        b.min_y + 0.35 * (b.max_y - b.min_y),
        b.min_y + 0.5 * (b.max_y - b.min_y),
    );
    let cx = (b.min_x + b.max_x) / 2.0;
    // V-förmige Passe mit Knick in der Mitte
    pc.internal_lines.push(InternalLine {
        id: "schnitt".into(),
        points: vec![[b.min_x - 5.0, y1], [cx, y0], [b.max_x + 5.0, y1]],
        fold_angle: 180.0,
    });
    let q = cut(&p, true).unwrap();
    let s = q.seams.iter().find(|s| s.id == "schnittnaht").unwrap();
    assert_eq!(s.a.len(), 2);
    assert_eq!(s.b.len(), 2);
    let (a0, a1) = side_ends(&q, &s.a);
    let (b0, b1) = side_ends(&q, &s.b);
    let d = |u: [f64; 2], v: [f64; 2]| (u[0] - v[0]).hypot(u[1] - v[1]);
    // gegenläufig: Anfang von a trifft Ende von b
    assert!(
        d(a0, b1) < 0.5 && d(a1, b0) < 0.5,
        "{a0:?} {a1:?} {b0:?} {b1:?}"
    );
    let orig = area(&p.pieces[0].outline);
    let sum = area(&q.piece("front").unwrap().outline) + area(&q.piece("front2").unwrap().outline);
    assert!((sum - orig).abs() / orig < 2e-3);
}

#[test]
fn schnitt_durch_eine_kurve_aendert_die_kurvenform_nicht() {
    // Ärmel: Armkugel ist gebogen; senkrechter Schnitt durch die Mitte
    let mut p = tshirt_project();
    let idx = p.piece_index("sleeveL").unwrap();
    let pc = &mut p.pieces[idx];
    let poly0 = outline_polygon(&pc.outline, 16);
    let b = bounds(&poly0);
    let cx = (b.min_x + b.max_x) / 2.0 + 7.0;
    pc.internal_lines.push(InternalLine {
        id: "schnitt".into(),
        points: vec![[cx, b.min_y - 5.0], [cx, b.max_y + 5.0]],
        fold_angle: 180.0,
    });
    let q = Command::CutPiece {
        id: "sleeveL".into(),
        line_id: "schnitt".into(),
        new_id: "sleeveL2".into(),
        seam_id: Some("n".into()),
    }
    .apply(&p)
    .unwrap();
    let (a, c) = (q.piece("sleeveL").unwrap(), q.piece("sleeveL2").unwrap());
    let orig = area(&p.pieces[idx].outline);
    let sum = area(&a.outline) + area(&c.outline);
    assert!((sum - orig).abs() / orig < 2e-3, "{sum} vs {orig}");
    // Jeder Punkt der neuen Konturen liegt auf der alten Kontur oder auf dem Schnitt
    use gs_model::geometry::dist_to_polygon;
    for pc in [a, c] {
        for q in outline_polygon(&pc.outline, 16) {
            let on_old = dist_to_polygon(q, &poly0) < 0.3;
            let on_cut = (q[0] - cx).abs() < 0.3;
            assert!(on_old || on_cut, "{q:?}");
        }
    }
}

#[test]
fn schnuerung_klett_und_masspunkte_wandern_mit_auf_ihr_teil() {
    use gs_model::geometry::point_in_polygon;
    use gs_model::{Eyelet, HookLoop, Lacing, Measure, MeasureKind, MeasurePoint, Trim};
    let (mut p, y) = with_cut_line(0.4, 10.0);
    let e = |dy: f64| Eyelet {
        piece_id: "front".into(),
        at: [0.0, y + dy],
    };
    p = Command::SetTrim(Trim::Lacing(Lacing::new("s", vec![e(-40.0), e(40.0)])))
        .apply(&p)
        .unwrap();
    let h = HookLoop::new(
        "k",
        "front",
        [[-30.0, y + 50.0], [30.0, y + 50.0]],
        "front",
        [[-30.0, y - 50.0], [30.0, y - 50.0]],
    );
    p = Command::SetTrim(Trim::HookLoop(h)).apply(&p).unwrap();
    // Saum (Kante 0) ganz: bleibt ein Maß über die ganze Kante
    let mp = |t| MeasurePoint {
        piece_id: "front".into(),
        edge: 0,
        t,
    };
    let m = Measure {
        id: "m".into(),
        name: "Saum".into(),
        a: mp(0.0),
        b: mp(1.0),
        kind: MeasureKind::Along,
    };
    let before = m.length(&p).unwrap();
    p = Command::SetMeasure(m).apply(&p).unwrap();
    let q = cut(&p, false).unwrap();
    let inside = |pid: &str, at: [f64; 2]| {
        point_in_polygon(at, &outline_polygon(&q.piece(pid).unwrap().outline, 16))
    };
    let l = &q.trims.lacings[0];
    assert_ne!(l.eyelets[0].piece_id, l.eyelets[1].piece_id);
    for e in &l.eyelets {
        assert!(inside(&e.piece_id, e.at), "{e:?}");
    }
    let h = &q.trims.hook_loops[0];
    assert_ne!(h.hook_piece, h.loop_piece);
    assert!(inside(&h.hook_piece, h.hook_start) && inside(&h.loop_piece, h.loop_start));
    let m = &q.measures[0];
    assert!((m.length(&q).unwrap() - before).abs() < 0.5, "{m:?}");
}
