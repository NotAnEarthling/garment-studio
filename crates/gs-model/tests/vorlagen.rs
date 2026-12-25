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
        // Bündchen und Saumbund halten den Sweat absichtlich ein
        for s in p
            .seams
            .iter()
            .filter(|s| !s.id.starts_with("cuff-") || s.id.ends_with("-side"))
        {
            if s.id == "band-front" || s.id == "band-back" {
                continue;
            }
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
    let near_side = [88.0, 110.0];
    let (d_all, _) = distress::nearest_edge_dir(&poly, near_side);
    let (d_free, dir) = distress::nearest_free_edge_dir(&poly, &free, near_side);
    assert!(d_all < 5.0, "{d_all}");
    assert!((d_free - 20.0).abs() < 1.0, "{d_free}");
    assert!(dir[1].abs() < 1e-9, "Saum läuft waagerecht: {dir:?}");
}

#[test]
fn buendchen_sind_enger_als_der_saum() {
    let p = hoodie_project();
    let len = |id: &str, e: usize| edge_length(&p.piece(id).unwrap().outline, e);
    let r = len("cuffbandL", 2) / len("sleeveL", 0);
    assert!((0.55..0.75).contains(&r), "Bündchen/Ärmelsaum {r}");
    let r = len("frontband", 2) / len("front", 0);
    assert!((0.8..0.92).contains(&r), "Saumbund/Rumpf {r}");
    assert!(p.fabric("rib-doppelt").is_some());
    assert_eq!(p.piece("cuffbandL").unwrap().fabric_id, "rib-doppelt");
}

#[test]
fn heftpunkte_der_hose_liegen_in_beiden_teilen() {
    let p = trousers_project();
    let inside = |id: &str, q: [f64; 2]| {
        let pc = p.piece(id).unwrap();
        geometry::point_in_polygon(q, &geometry::outline_polygon(&pc.outline, 16))
    };
    assert!(p.trims.tacks.len() >= 30);
    for t in &p.trims.tacks {
        assert!(inside(&t.a_piece, t.a_at), "{} in {}", t.id, t.a_piece);
        assert!(inside(&t.b_piece, t.b_at), "{} in {}", t.id, t.b_piece);
    }
}

#[test]
fn jede_kante_liegt_in_hoechstens_einer_naht() {
    // überlappende Abschnitte derselben Kante verwirft der Netzaufbau
    for p in [hoodie_project(), trousers_project()] {
        let mut seen = std::collections::HashMap::new();
        for s in &p.seams {
            for x in s.a.iter().chain(&s.b) {
                let key = (x.piece_id.clone(), x.edge);
                let (lo, hi) = (x.from.min(x.to), x.from.max(x.to));
                let list: &mut Vec<(f64, f64, String)> = seen.entry(key).or_default();
                for (l, h, other) in list.iter() {
                    assert!(
                        hi <= *l + 1e-9 || lo >= *h - 1e-9,
                        "{}: Kante {} {} in {} und {}",
                        p.name,
                        x.piece_id,
                        x.edge,
                        other,
                        s.id
                    );
                }
                list.push((lo, hi, s.id.clone()));
            }
        }
    }
}
