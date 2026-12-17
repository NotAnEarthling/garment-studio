//! UV-Lage der Schnittteile.
use gs_model::geometry::{bounds, outline_polygon};
use gs_model::presets::tshirt_project;
use gs_model::uv::{auto_islands, uv_center};
use gs_model::*;

#[test]
fn automatische_uv_anordnung_passt_in_eine_kachel_ohne_ueberlappung() {
    let p = tshirt_project();
    let isl = auto_islands(&p, 20.0);
    assert_eq!(isl.len(), p.pieces.len());
    let scale = isl[0].1.scale;
    let mut boxes = vec![];
    for (id, u) in &isl {
        assert!((u.scale - scale).abs() < 1e-12, "gleicher Maßstab");
        let pc = p.piece(id).unwrap();
        let c = uv_center(pc);
        let poly: Vec<_> = outline_polygon(&pc.outline, 8)
            .iter()
            .map(|q| u.map(*q, c))
            .collect();
        let b = bounds(&poly);
        assert!(
            b.min_x >= 0.0 && b.min_y >= 0.0 && b.max_x <= 1.0 && b.max_y <= 1.0,
            "{id}: {b:?}"
        );
        boxes.push(b);
    }
    for i in 0..boxes.len() {
        for j in i + 1..boxes.len() {
            let (a, b) = (&boxes[i], &boxes[j]);
            let overlap =
                a.min_x < b.max_x && b.min_x < a.max_x && a.min_y < b.max_y && b.min_y < a.max_y;
            assert!(!overlap, "{i} und {j} überlappen");
        }
    }
}

#[test]
fn uv_lage_dreht_und_skaliert_um_die_teilmitte() {
    let u = UvIsland {
        offset: [0.5, 0.5],
        rotation: 90.0,
        scale: 2.0,
    };
    // 100 mm rechts der Mitte → 0,2 UV nach oben (gedreht, Maßstab 2)
    let q = u.map([100.0, 0.0], [0.0, 0.0]);
    assert!(
        (q[0] - 0.5).abs() < 1e-12 && (q[1] - 0.7).abs() < 1e-12,
        "{q:?}"
    );
    let p = tshirt_project();
    let id = p.pieces[0].id.clone();
    let q = Command::SetUv {
        piece_id: id.clone(),
        uv: Some(u.clone()),
    }
    .apply(&p)
    .unwrap();
    assert_eq!(q.piece(&id).unwrap().uv, Some(u.clone()));
    assert_eq!(parse_project(&serialize_project(&q)).unwrap(), q);
    let bad = UvIsland { scale: 0.0, ..u };
    assert!(
        Command::SetUv {
            piece_id: id,
            uv: Some(bad)
        }
        .apply(&p)
        .is_err()
    );
}
