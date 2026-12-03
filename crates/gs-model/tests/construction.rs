//! Schnittkonstruktion: Kurven teilen, Nahtzugaben, Spiegeln, Aufklappen, Abnäher.

use gs_model::geometry::{
    allowance_outline, area, edge_length, outline_polygon, perimeter, signed_area,
};
use gs_model::presets::{rectangle_piece, skirt_project, tshirt_project};
use gs_model::{Command, MirrorAxis, OutlinePoint, Project, SeamDirection};

fn with_piece(p: &Project, f: impl FnOnce(&mut gs_model::Piece)) -> Project {
    let mut q = p.clone();
    f(&mut q.pieces[0]);
    q
}

fn rect_project(w: f64, h: f64) -> Project {
    let mut p = tshirt_project();
    p.pieces = vec![rectangle_piece("r", "Rechteck", w, h, 0.0, 0.0)];
    p.seams.clear();
    p.pins.clear();
    p
}

/// Größter Abstand zweier Polygone (je Punkt zum Rand des anderen).
fn hausdorff(a: &[[f64; 2]], b: &[[f64; 2]]) -> f64 {
    use gs_model::geometry::dist_to_polygon;
    a.iter()
        .map(|p| dist_to_polygon(*p, b))
        .chain(b.iter().map(|p| dist_to_polygon(*p, a)))
        .fold(0.0, f64::max)
}

#[test]
fn punkt_auf_kurve_einfuegen_behaelt_die_form() {
    let p = skirt_project();
    // Kante 1 (Seite) ist gebogen
    let before = outline_polygon(&p.pieces[0].outline, 64);
    let q = Command::InsertPoint {
        id: "front".into(),
        edge: 1,
        x: 0.0,
        y: 0.0,
        fraction: 0.4,
    };
    // Lage des Punkts auf der Kurve
    let t = gs_model::geometry::edge_table_default(&p.pieces[0].outline, 1);
    let at = gs_model::geometry::point_at_fraction(&t, 0.4);
    let q = match q {
        Command::InsertPoint {
            id, edge, fraction, ..
        } => Command::InsertPoint {
            id,
            edge,
            x: at[0],
            y: at[1],
            fraction,
        },
        _ => unreachable!(),
    };
    let r = q.apply(&p).unwrap();
    let after = outline_polygon(&r.pieces[0].outline, 64);
    assert!(
        hausdorff(&before, &after) < 0.5,
        "{} {:?}",
        hausdorff(&before, &after),
        r.pieces[0].outline
    );
    let l0 = edge_length(&p.pieces[0].outline, 1);
    let l1 = edge_length(&r.pieces[0].outline, 1) + edge_length(&r.pieces[0].outline, 2);
    assert!((l0 - l1).abs() < 0.5);
}

#[test]
fn nahtzugabe_vergroessert_das_rechteck_um_die_zugabe() {
    let p = rect_project(100.0, 200.0);
    let q = Command::SetSeamAllowance {
        id: "r".into(),
        width: 10.0,
    }
    .apply(&p)
    .unwrap();
    let pc = &q.pieces[0];
    assert_eq!(pc.allowance(2), 10.0);
    let cut = allowance_outline(&pc.outline, pc.seam_allowance);
    assert!((signed_area(&cut) - 120.0 * 220.0).abs() < 1e-6);
    // eine Kante ohne Zugabe (Stoffbruch)
    let q = Command::SetEdgeAllowance {
        id: "r".into(),
        edge: 1,
        width: Some(0.0),
    }
    .apply(&q)
    .unwrap();
    let pc = &q.pieces[0];
    let cut = allowance_outline(&pc.outline, pc.seam_allowance);
    assert!((signed_area(&cut) - 110.0 * 220.0).abs() < 1e-6);
    // Punkt einfügen übernimmt die Zugabe der geteilten Kante
    let q = Command::InsertPoint {
        id: "r".into(),
        edge: 1,
        x: 50.0,
        y: 100.0,
        fraction: 0.5,
    }
    .apply(&q)
    .unwrap();
    assert_eq!(q.pieces[0].outline[2].allowance, Some(0.0));
}

#[test]
fn zweimal_spiegeln_ergibt_das_original() {
    let p = tshirt_project();
    for axis in [MirrorAxis::Vertical, MirrorAxis::Horizontal] {
        let once = Command::MirrorPiece {
            id: "sleeveL".into(),
            axis,
        }
        .apply(&p)
        .unwrap();
        assert_ne!(once.pieces, p.pieces);
        let twice = Command::MirrorPiece {
            id: "sleeveL".into(),
            axis,
        }
        .apply(&once)
        .unwrap();
        for (a, b) in twice.pieces[2].outline.iter().zip(&p.pieces[2].outline) {
            assert!((a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9);
            assert_eq!(a.handle_in, b.handle_in);
        }
        assert_eq!(twice.seams, p.seams);
    }
}

#[test]
fn spiegeln_haelt_kontur_gegen_den_uhrzeigersinn_und_naehte_an_derselben_stelle() {
    let p = tshirt_project();
    let q = Command::MirrorPiece {
        id: "sleeveL".into(),
        axis: MirrorAxis::Horizontal,
    }
    .apply(&p)
    .unwrap();
    let pc = q.piece("sleeveL").unwrap();
    assert!(signed_area(&outline_polygon(&pc.outline, 16)) > 0.0);
    // Unterarmnaht 1 <-> 4 wird zu 3 <-> 0 (n = 5), Längen bleiben
    let s = q.seams.iter().find(|s| s.id == "arm-l-under").unwrap();
    assert_eq!((s.a[0].edge, s.b[0].edge), (3, 0));
    let old = p.piece("sleeveL").unwrap();
    assert!((edge_length(&old.outline, 1) - edge_length(&pc.outline, 3)).abs() < 1e-6);
}

#[test]
fn gespiegelte_kopie_liegt_auf_der_anderen_koerperseite() {
    let p = tshirt_project();
    let q = Command::DuplicateMirrored {
        id: "sleeveL".into(),
        new_id: "kopie".into(),
    }
    .apply(&p)
    .unwrap();
    let a = q.piece("sleeveL").unwrap();
    let b = q.piece("kopie").unwrap();
    assert_ne!(a.placement.slot, b.placement.slot);
    assert!((area(&a.outline) - area(&b.outline)).abs() < 1e-6);
    assert_eq!(q.seams.len(), p.seams.len());
}

#[test]
fn aufklappen_am_stoffbruch_verdoppelt_das_teil() {
    // halbes Vorderteil: Kante 1 (rechts, x = 0) ist der Stoffbruch
    let mut p = rect_project(100.0, 200.0);
    p.pieces[0].outline = vec![
        OutlinePoint::corner(-100.0, 0.0),
        OutlinePoint::corner(0.0, 0.0),
        OutlinePoint::corner(0.0, 200.0),
        OutlinePoint::corner(-60.0, 200.0).with_out([-10.0, -20.0]),
    ];
    let half = area(&p.pieces[0].outline);
    let q = Command::Unfold {
        id: "r".into(),
        edge: 1,
    }
    .apply(&p)
    .unwrap();
    let pc = &q.pieces[0];
    assert_eq!(pc.outline.len(), 6);
    assert!((area(&pc.outline) - 2.0 * half).abs() < 1.0);
    let poly = outline_polygon(&pc.outline, 32);
    assert!(signed_area(&poly) > 0.0);
    // symmetrisch zur Bruchkante
    for q in &poly {
        assert!(
            poly.iter()
                .any(|r| (r[0] + q[0]).abs() < 0.5 && (r[1] - q[1]).abs() < 0.5)
        );
    }
    // an gebogener Kante geht es nicht
    assert!(
        Command::Unfold {
            id: "r".into(),
            edge: 3
        }
        .apply(&p)
        .is_err()
    );
}

#[test]
fn aufklappen_verschiebt_naehte_der_anderen_kanten() {
    let p = tshirt_project();
    // Vorderteil hat keine gerade Mittelkante; Rechteck mit Naht an Kante 2 nehmen
    let mut q = rect_project(100.0, 200.0);
    q.pieces
        .push(rectangle_piece("s", "S", 100.0, 200.0, 0.0, 0.0));
    q = Command::AddSeam(gs_model::Seam::simple(
        "n",
        gs_model::SeamSide::whole("r", 2),
        gs_model::SeamSide::whole("s", 0),
        SeamDirection::Opposite,
    ))
    .apply(&q)
    .unwrap();
    let r = Command::Unfold {
        id: "r".into(),
        edge: 1,
    }
    .apply(&q)
    .unwrap();
    // Kante 2 lag direkt hinter der Bruchkante und ist jetzt Kante 0
    assert_eq!(r.seams[0].a[0].edge, 0);
    let _ = p;
}

#[test]
fn abnaeher_schneidet_einen_keil_und_vernaeht_die_schenkel() {
    let p = skirt_project();
    let pc = p.piece("front").unwrap();
    let waist_before = edge_length(&pc.outline, 2);
    let n = pc.outline.len();
    let q = Command::AddDart {
        id: "front".into(),
        edge: 2,
        fraction: 0.3,
        width: 20.0,
        depth: 100.0,
        seam_id: "abnaeher1".into(),
    }
    .apply(&p)
    .unwrap();
    let pc = q.piece("front").unwrap();
    assert_eq!(pc.outline.len(), n + 3);
    let dart = q.seams.iter().find(|s| s.id == "abnaeher1").unwrap();
    let (la, lb) = (
        edge_length(&pc.outline, dart.a[0].edge),
        edge_length(&pc.outline, dart.b[0].edge),
    );
    assert!((la - lb).abs() < 1.0, "Schenkel {la} / {lb}");
    assert!(la > 95.0 && la < 105.0);
    // Bund wird um die Öffnung kürzer
    let waist_after = edge_length(&pc.outline, 2) + edge_length(&pc.outline, 5);
    assert!((waist_before - waist_after - 20.0).abs() < 1.0);
    // die Bundnaht läuft jetzt über beide Hälften
    let bund = q
        .seams
        .iter()
        .find(|s| {
            s.sides()
                .any(|x| x.piece_id == "front" && (x.edge == 2 || x.edge == 5))
        })
        .unwrap();
    let parts: Vec<_> = bund
        .sides()
        .filter(|x| x.piece_id == "front")
        .map(|x| x.edge)
        .collect();
    assert!(parts.contains(&2) && parts.contains(&5), "{parts:?}");
    // Kontur bleibt gegen den Uhrzeigersinn, Spitze im Teil
    assert!(signed_area(&outline_polygon(&pc.outline, 16)) > 0.0);
    // Umfang wächst um die Schenkel minus die Öffnung
    assert!(perimeter(&pc.outline) > perimeter(&p.piece("front").unwrap().outline));
}

#[test]
fn griffe_setzen_und_rueckgaengig() {
    let p = rect_project(100.0, 200.0);
    let q = Command::SetHandles {
        id: "r".into(),
        index: 1,
        handle_in: None,
        handle_out: Some([30.0, 40.0]),
    }
    .apply(&p)
    .unwrap();
    assert!(edge_length(&q.pieces[0].outline, 1) > 200.0);
    let back = with_piece(&q, |pc| pc.outline[1].handle_out = None);
    assert_eq!(back, p);
}

#[test]
fn alte_dateien_ohne_nahtzugabe_bleiben_lesbar() {
    let p = rect_project(100.0, 200.0);
    let json = gs_model::serialize_project(&p);
    assert!(!json.contains("seamAllowance"));
    let back = gs_model::parse_project(&json).unwrap();
    assert_eq!(back.pieces[0].seam_allowance, 0.0);
    let t = tshirt_project();
    let back = gs_model::parse_project(&gs_model::serialize_project(&t)).unwrap();
    assert_eq!(back, t);
}
