//! Neue Vorlagen: Nähte passen in der Länge zusammen und überstehen Speichern/Laden.

use gs_model::geometry::edge_length;
use gs_model::presets::{hoodie_project, trousers_project};
use gs_model::*;

fn side_len(p: &Project, s: &SeamSide) -> f64 {
    let pc = p.piece(&s.piece_id).expect("Teil der Naht");
    assert!(
        s.edge < pc.outline.len(),
        "Kante {} von {}",
        s.edge,
        s.piece_id
    );
    edge_length(&pc.outline, s.edge) * (s.to - s.from).abs()
}

#[test]
fn naehte_der_neuen_vorlagen_sind_gleich_lang() {
    for p in [hoodie_project(), trousers_project()] {
        for s in &p.seams {
            let a: f64 = s.a.iter().map(|x| side_len(&p, x)).sum();
            let b: f64 = s.b.iter().map(|x| side_len(&p, x)).sum();
            // Ärmelkugel und Hinterhose haben etwas Mehrweite, mehr nicht
            let rel = (a - b).abs() / a.max(b);
            assert!(
                rel < 0.06,
                "{}: Naht {} {a:.1} gegen {b:.1} mm",
                p.name,
                s.id
            );
        }
    }
}

#[test]
fn neue_vorlagen_ueberstehen_speichern_und_laden() {
    for p in [hoodie_project(), trousers_project()] {
        let back = parse_project(&serialize_project(&p)).unwrap();
        assert_eq!(back, p, "{}", p.name);
    }
}

#[test]
fn kapuzentasche_ist_angeheftet() {
    let p = hoodie_project();
    let pocket = p.piece("pocket").unwrap();
    assert_eq!(pocket.layer, 1);
    let tacks: Vec<_> = p
        .trims
        .tacks
        .iter()
        .filter(|t| t.a_piece == "pocket")
        .collect();
    assert!(tacks.len() >= 10);
    for t in tacks {
        assert_eq!(t.b_piece, "front");
        assert!(geometry::point_in_polygon(
            t.a_at,
            &geometry::outline_polygon(&pocket.outline, 16)
        ));
    }
}

#[test]
fn fransen_nur_an_offenen_kanten() {
    let p = trousers_project();
    let pc = p.piece("frontL").unwrap();
    let (poly, free) = distress::free_outline(&p, pc);
    // knapp über dem Saum an der Seitennaht: die nächste offene Kante ist der Saum
    let near_side = [88.0, 60.0];
    let (d_all, _) = distress::nearest_edge_dir(&poly, near_side);
    let (d_free, dir) = distress::nearest_free_edge_dir(&poly, &free, near_side);
    assert!(d_all < 5.0, "{d_all}");
    assert!((d_free - 20.0).abs() < 1.0, "{d_free}");
    assert!(dir[1].abs() < 1e-9, "Saum läuft waagerecht: {dir:?}");
}
