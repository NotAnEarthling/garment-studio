use gs_mesh::{build_garment_mesh, triangulate_polygon};
use gs_model::commands::seam_length;
use gs_model::geometry::{P2, outline_polygon, signed_area};
use gs_model::presets::{empty_project, rectangle_piece, tshirt_project};
use gs_model::{
    InternalLine, InternalShape, OutlinePoint, PieceState, Seam, SeamDirection, SeamSide,
};

fn min_angles(points: &[P2], tris: &[[u32; 3]]) -> Vec<f64> {
    tris.iter()
        .map(|t| {
            let v: Vec<P2> = t.iter().map(|&k| points[k as usize]).collect();
            (0..3)
                .map(|j| {
                    let (a, b, c) = (v[j], v[(j + 1) % 3], v[(j + 2) % 3]);
                    let (ux, uy, wx, wy) = (b[0] - a[0], b[1] - a[1], c[0] - a[0], c[1] - a[1]);
                    ((ux * wx + uy * wy) / ux.hypot(uy) / wx.hypot(wy))
                        .acos()
                        .to_degrees()
                })
                .fold(f64::INFINITY, f64::min)
        })
        .collect()
}

fn area(p: &[P2], t: &[u32; 3]) -> f64 {
    let (a, b, c) = (p[t[0] as usize], p[t[1] as usize], p[t[2] as usize]);
    ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) / 2.0
}

#[test]
fn erhaelt_die_flaeche_jedes_tshirt_teils() {
    let p = tshirt_project();
    let m = build_garment_mesh(&p);
    for info in &m.pieces {
        let pc = p.piece(&info.piece_id).unwrap();
        let target = signed_area(&outline_polygon(&pc.outline, 64));
        let a: f64 = m.triangles[info.tri_start..info.tri_start + info.tri_count]
            .iter()
            .map(|t| area(&m.rest2d, t))
            .sum();
        let dev = (a - target).abs() / target;
        println!(
            "{}: Fläche {:.0} cm², Abweichung {:.3} %",
            info.piece_id,
            a / 100.0,
            dev * 100.0
        );
        assert!(a > 0.0);
        assert!(dev < 0.01, "{}: {dev}", info.piece_id);
    }
}

#[test]
fn liefert_gut_geformte_dreiecke() {
    let m = build_garment_mesh(&tshirt_project());
    let angles = min_angles(&m.rest2d, &m.triangles);
    let worst = angles.iter().copied().fold(f64::INFINITY, f64::min);
    let below = angles.iter().filter(|&&a| a < 25.0).count() as f64 / angles.len() as f64;
    println!(
        "Dreiecke: {}, Punkte: {}, kleinster Winkel {worst:.1}°, Anteil < 25°: {:.2} %",
        angles.len(),
        m.vertex_count(),
        below * 100.0
    );
    assert!(worst > 20.0, "kleinster Winkel {worst}");
}

#[test]
fn erzeugt_vollstaendige_nahtpaare() {
    let p = tshirt_project();
    let m = build_garment_mesh(&p);
    for (si, s) in p.seams.iter().enumerate() {
        let n = m.seam_of_pair.iter().filter(|&&x| x == si).count();
        let (la, lb) = (seam_length(&p, &s.a), seam_length(&p, &s.b));
        println!("{}: {n} Paare, Längen {la:.0} / {lb:.0} mm", s.id);
        assert!(n > 5, "{}", s.id);
    }
}

#[test]
fn nahtpaare_liegen_auf_den_richtigen_kanten_und_laufen_gegeneinander() {
    let p = tshirt_project();
    let m = build_garment_mesh(&p);
    let si = p.seams.iter().position(|s| s.id == "side-l").unwrap();
    let pairs: Vec<[u32; 2]> = m
        .seam_pairs
        .iter()
        .zip(&m.seam_of_pair)
        .filter(|&(_, &s)| s == si)
        .map(|(p, _)| *p)
        .collect();
    assert!(!pairs.is_empty());
    for [a, b] in pairs {
        let (pa, pb) = (m.rest2d[a as usize], m.rest2d[b as usize]);
        assert!((pa[0] - 270.0).abs() < 1e-3);
        assert!((pb[0] + 270.0).abs() < 1e-3);
        assert!((pa[1] - pb[1]).abs() < 1e-3);
    }
}

#[test]
fn vernetzt_ein_rechteck_ohne_loecher() {
    let r = rectangle_piece("r", "R", 200.0, 100.0, 0.0, 0.0);
    let poly: Vec<P2> = r.outline.iter().map(|pt| [pt.x, pt.y]).collect();
    let mut ring = vec![];
    for i in 0..4 {
        let (a, b) = (poly[i], poly[(i + 1) % 4]);
        let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / 10.0).round() as usize;
        for j in 0..n {
            let f = j as f64 / n as f64;
            ring.push([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]);
        }
    }
    let m = triangulate_polygon(&ring, 10.0);
    let total: f64 = m.triangles.iter().map(|t| area(&m.points, t)).sum();
    assert!((total - 20000.0).abs() < 1e-3, "{total}");
}

fn square_shape(cx: f64, cy: f64, r: f64, hole: bool) -> InternalShape {
    InternalShape {
        id: "f1".into(),
        outline: vec![
            OutlinePoint::corner(cx - r, cy - r),
            OutlinePoint::corner(cx + r, cy - r),
            OutlinePoint::corner(cx + r, cy + r),
            OutlinePoint::corner(cx - r, cy + r),
        ],
        hole,
    }
}

#[test]
fn loch_wird_ausgeschnitten_innenform_bleibt_netz() {
    let mut p = empty_project();
    let mut r = rectangle_piece("r", "R", 200.0, 200.0, 0.0, 0.0);
    r.internal_shapes.push(square_shape(0.0, 100.0, 40.0, true));
    p.pieces.push(r);
    let m = build_garment_mesh(&p);
    let total: f64 = m.triangles.iter().map(|t| area(&m.rest2d, t)).sum();
    let expected = 200.0 * 200.0 - 80.0 * 80.0;
    assert!((total - expected).abs() < 1.0, "{total} statt {expected}");
    // kein Dreieck mit Schwerpunkt im Loch
    for t in &m.triangles {
        let c: Vec<f64> = (0..2)
            .map(|k| t.iter().map(|&i| m.rest2d[i as usize][k]).sum::<f64>() / 3.0)
            .collect();
        assert!(!(c[0].abs() < 39.0 && (c[1] - 100.0).abs() < 39.0));
    }

    p.pieces[0].internal_shapes[0].hole = false;
    let m = build_garment_mesh(&p);
    let total: f64 = m.triangles.iter().map(|t| area(&m.rest2d, t)).sum();
    assert!((total - 40000.0).abs() < 1.0, "{total}");
}

#[test]
fn innenlinie_wird_zu_netzkanten_mit_faltwinkel() {
    let mut p = empty_project();
    let mut r = rectangle_piece("r", "R", 200.0, 200.0, 0.0, 0.0);
    r.internal_lines.push(InternalLine {
        id: "l1".into(),
        points: vec![[0.0, 0.0], [0.0, 200.0]],
        fold_angle: 90.0,
    });
    p.pieces.push(r);
    let m = build_garment_mesh(&p);
    assert!(!m.fold_edges.is_empty());
    let mut len = 0.0;
    for f in &m.fold_edges {
        let (a, b) = (m.rest2d[f.edge[0] as usize], m.rest2d[f.edge[1] as usize]);
        assert!(a[0].abs() < 1e-6 && b[0].abs() < 1e-6, "{a:?} {b:?}");
        assert_eq!(f.angle, 90.0);
        len += (a[1] - b[1]).abs();
        // die Kante ist eine echte Netzkante
        assert!(
            m.triangles
                .iter()
                .any(|t| t.contains(&f.edge[0]) && t.contains(&f.edge[1]))
        );
    }
    assert!((len - 200.0).abs() < 1e-6, "{len}");
}

#[test]
fn m_n_naht_verbindet_eine_kante_mit_zwei_teilen() {
    let mut p = empty_project();
    p.pieces
        .push(rectangle_piece("a", "A", 200.0, 100.0, 0.0, 0.0));
    p.pieces
        .push(rectangle_piece("b", "B", 100.0, 100.0, -50.0, 200.0));
    p.pieces
        .push(rectangle_piece("c", "C", 100.0, 100.0, 50.0, 200.0));
    // A oben (läuft von rechts nach links) gegen B unten und C unten (links nach rechts)
    p.seams.push(Seam {
        id: "s1".into(),
        a: vec![SeamSide::whole("a", 2)],
        b: vec![SeamSide::whole("c", 0), SeamSide::whole("b", 0)],
        direction: SeamDirection::Same,
    });
    let m = build_garment_mesh(&p);
    assert!(m.seam_pairs.len() >= 20, "{}", m.seam_pairs.len());
    for [a, b] in &m.seam_pairs {
        let (pa, pb) = (m.rest2d[*a as usize], m.rest2d[*b as usize]);
        assert!((pa[1] - 100.0).abs() < 1e-6, "A-Punkt nicht oben: {pa:?}");
        assert!((pb[1] - 200.0).abs() < 1e-6, "B-Punkt nicht unten: {pb:?}");
        // Abschnitte von A rechts->links, B-Seite: erst C von links nach rechts, dann B
        let ta = (100.0 - pa[0]) / 200.0;
        let piece = m.piece_of[*b as usize];
        let tb = if piece == 2 {
            (pb[0]) / 200.0
        } else {
            (pb[0] + 100.0) / 200.0 + 0.5
        };
        assert!((ta - tb).abs() < 0.06, "ta {ta} tb {tb}");
    }
    // alle Randpunkte der unteren Kanten von B und C sind vernäht
    for id in ["b", "c"] {
        let info = m.piece(id).unwrap();
        for &v in &info.boundary {
            if (m.rest2d[v as usize][1] - 200.0).abs() < 1e-6 {
                assert!(m.seam_pairs.iter().any(|q| q[1] == v), "{id}: {v} frei");
            }
        }
    }
}

#[test]
fn deaktivierte_teile_und_ihre_naehte_fehlen() {
    let mut p = tshirt_project();
    let full = build_garment_mesh(&p);
    let id = p.pieces[1].id.clone();
    p.pieces[1].state = PieceState::Deactivated;
    let m = build_garment_mesh(&p);
    assert!(m.piece(&id).is_none());
    assert!(m.vertex_count() < full.vertex_count());
    assert!(m.piece_of.iter().all(|&i| i != 1));
    for (pair, &si) in m.seam_pairs.iter().zip(&m.seam_of_pair) {
        assert!(!p.seams[si].touches(&id));
        assert!(pair.iter().all(|&v| (v as usize) < m.vertex_count()));
    }
    p.pieces[1].state = PieceState::Frozen;
    assert_eq!(build_garment_mesh(&p).vertex_count(), full.vertex_count());
}

#[test]
fn schneiden_und_naehen_verbindet_die_schnittkanten_punktgenau() {
    use gs_model::geometry::bounds;
    let mut p = tshirt_project();
    let b = bounds(&outline_polygon(&p.pieces[0].outline, 16));
    let y = b.min_y + 0.4 * (b.max_y - b.min_y);
    p.pieces[0].internal_lines.push(InternalLine {
        id: "schnitt".into(),
        points: vec![[b.min_x - 5.0, y], [b.max_x + 5.0, y]],
        fold_angle: 180.0,
    });
    let q = gs_model::Command::CutPiece {
        id: "front".into(),
        line_id: "schnitt".into(),
        new_id: "front2".into(),
        seam_id: Some("schnittnaht".into()),
    }
    .apply(&p)
    .unwrap();
    let m = build_garment_mesh(&q);
    let si = q.seams.iter().position(|s| s.id == "schnittnaht").unwrap();
    let pairs: Vec<_> = m
        .seam_pairs
        .iter()
        .zip(&m.seam_of_pair)
        .filter(|&(_, &s)| s == si)
        .map(|(p, _)| *p)
        .collect();
    // ganze Breite belegt (Netzweite des Teils), Partner an derselben Stelle
    let width = seam_length(&q, &q.seams[si].a);
    assert!(
        pairs.len() as f64 >= width / q.pieces[0].resolution,
        "{}",
        pairs.len()
    );
    for [a, c] in pairs {
        let (pa, pc) = (m.rest2d[a as usize], m.rest2d[c as usize]);
        assert!((pa[1] - y).abs() < 0.5 && (pc[1] - y).abs() < 0.5);
        assert!((pa[0] - pc[0]).abs() < 0.5, "{pa:?} {pc:?}");
    }
    // Seitennähte hängen weiter an beiden Teilen des Vorderteils
    for id in ["side-l", "side-r"] {
        let si = q.seams.iter().position(|s| s.id == id).unwrap();
        let on: std::collections::BTreeSet<u16> = m
            .seam_pairs
            .iter()
            .zip(&m.seam_of_pair)
            .filter(|&(_, &s)| s == si)
            .flat_map(|(p, _)| p.iter().map(|&v| m.piece_of[v as usize]))
            .collect();
        assert_eq!(on.len(), 3, "{id}: {on:?}");
    }
}

#[test]
fn paspel_liegt_als_rundschnur_an_der_kante() {
    use gs_model::{Piping, SeamSide};
    let mut p = gs_model::presets::empty_project();
    p.pieces = vec![gs_model::presets::rectangle_piece(
        "a", "A", 100.0, 80.0, 0.0, 0.0,
    )];
    p.trims
        .pipings
        .push(Piping::new("p", SeamSide::whole("a", 0)));
    let mesh = build_garment_mesh(&p);
    // flach ausgelegt: Raum-x/y = 2D-x/y in m
    let x: Vec<[f32; 4]> = mesh
        .rest2d
        .iter()
        .map(|q| [q[0] as f32 / 1000.0, q[1] as f32 / 1000.0, 0.0, 1.0])
        .collect();
    let tm = gs_mesh::trims::build_trim_mesh(&p, &mesh);
    assert!(!tm.indices.is_empty());
    let (pos, _) = tm.evaluate(&x);
    let mm = |i: usize, k: usize| pos[i][k] * 1000.0;
    let (mut xmin, mut xmax, mut ymin, mut ymax, mut zmin, mut zmax) =
        (f32::MAX, f32::MIN, f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    // nur die Paspel, nicht die Stoffränder
    let c = p.trims.pipings[0].color;
    for i in (0..pos.len()).filter(|&i| tm.vertices[i].color[..3] == c[..]) {
        xmin = xmin.min(mm(i, 0));
        xmax = xmax.max(mm(i, 0));
        ymin = ymin.min(mm(i, 1));
        ymax = ymax.max(mm(i, 1));
        zmin = zmin.min(mm(i, 2));
        zmax = zmax.max(mm(i, 2));
    }
    println!("Paspel: x {xmin:.2}..{xmax:.2}, y {ymin:.2}..{ymax:.2}, z {zmin:.2}..{zmax:.2} mm");
    // Kante y = 0, außen ist −y; Ø 3 mm (zehneckig), Mitte 1,05 mm außerhalb
    assert!(
        (ymin + 2.55).abs() < 0.1 && (ymax - 0.45).abs() < 0.1,
        "{ymin} {ymax}"
    );
    assert!(
        (zmax - 1.5).abs() < 0.1 && (zmin + 1.5).abs() < 0.1,
        "{zmin} {zmax}"
    );
    assert!(
        (xmin + 50.75).abs() < 0.1 && (xmax - 50.75).abs() < 0.1,
        "{xmin} {xmax}"
    );
}

#[test]
fn masspunkt_misst_auf_dem_stoff_im_raum() {
    use gs_model::{Measure, MeasureKind, MeasurePoint};
    let mut p = empty_project();
    p.pieces = vec![rectangle_piece("a", "A", 100.0, 80.0, 0.0, 0.0)];
    let pt = |edge, t| MeasurePoint {
        piece_id: "a".into(),
        edge,
        t,
    };
    let m = Measure {
        id: "m".into(),
        name: "Breite Mitte".into(),
        a: pt(3, 0.5),
        b: pt(1, 0.5),
        kind: MeasureKind::Straight,
    };
    let mesh = build_garment_mesh(&p);
    // flach: 100 mm; quer zur Messstrecke um einen Halbzylinder gelegt (Umfang
    // bleibt): wieder 100 mm, obwohl die Enden nur 2r = 63,7 mm auseinander sind
    let flat: Vec<[f32; 4]> = mesh
        .rest2d
        .iter()
        .map(|q| [q[0] as f32 / 1000.0, q[1] as f32 / 1000.0, 0.0, 1.0])
        .collect();
    let r = 0.1 / std::f32::consts::PI;
    let bent: Vec<[f32; 4]> = mesh
        .rest2d
        .iter()
        .map(|q| {
            let th = (q[0] as f32 / 1000.0 + 0.05) / r;
            [-r * th.cos(), q[1] as f32 / 1000.0, r * th.sin(), 1.0]
        })
        .collect();
    let lf = gs_mesh::trims::measure_length_3d(&p, &mesh, &flat, &m).unwrap();
    let lb = gs_mesh::trims::measure_length_3d(&p, &mesh, &bent, &m).unwrap();
    println!("Maßpunkt flach {lf:.2} mm, gebogen {lb:.2} mm");
    assert!((lf - 100.0).abs() < 0.01, "{lf}");
    assert!((lb - 100.0).abs() < 1.0, "{lb}");
}

#[test]
fn offene_kanten_bekommen_einen_runden_rand_naehte_einen_wulst() {
    let mut p = tshirt_project();
    let c = [10, 200, 30];
    for id in ["front", "back", "sleeveL", "sleeveR"] {
        p.design.set_color(id, Some(c));
    }
    let mesh = build_garment_mesh(&p);
    let tm = gs_mesh::trims::build_display_trim_mesh(&p, &mesh);
    // Ränder in Stofffarbe, Nahtwülste etwas dunkler
    let rims = tm.vertices.iter().filter(|v| v.color[..3] == c[..]).count();
    let ridges = tm
        .vertices
        .iter()
        .filter(|v| v.color[..3] != c[..] && v.color[1] > 150)
        .count();
    assert!(rims > 1000, "Ränder {rims}");
    assert!(ridges > 1000, "Nahtwülste {ridges}");
    // ausgefranste Teile behalten die offene Schnittkante
    let mut d = gs_model::distress::Distress::new(
        "f",
        gs_model::distress::DistressKind::Fray,
        [0.0, 10.0],
        1,
    );
    d.size = [300.0, 15.0];
    p.pieces[0].distresses.push(d);
    let tm2 = gs_mesh::trims::build_display_trim_mesh(&p, &build_garment_mesh(&p));
    assert!(tm2.vertices.len() < tm.vertices.len());
}

#[test]
fn export_netz_ohne_stoffraender() {
    // ohne Zubehör bleibt das Zubehörnetz für den Export leer
    let p = tshirt_project();
    let mesh = build_garment_mesh(&p);
    assert!(gs_mesh::build_trim_mesh(&p, &mesh).is_empty());
    assert!(!gs_mesh::build_display_trim_mesh(&p, &mesh).is_empty());
}
