//! Falten einlegen und Fülle (Schlitzen und Spreizen).

use gs_model::commands::seam_length;
use gs_model::geometry::{area, bounds, edge_length, outline_polygon};
use gs_model::presets::{rectangle_piece, tshirt_project};
use gs_model::{Command, Project, Seam, SeamDirection, SeamSide};

/// Rechteck 400 × 600 mm (x −200…200, y 0…600) mit Naht an der rechten Kante.
fn rect() -> Project {
    let mut p = tshirt_project();
    p.pieces = vec![
        rectangle_piece("r", "Rock", 400.0, 600.0, 0.0, 0.0),
        rectangle_piece("s", "Nachbar", 100.0, 600.0, 400.0, 0.0),
    ];
    p.seams = vec![Seam::simple(
        "rechts",
        SeamSide::whole("r", 1),
        SeamSide::whole("s", 3),
        SeamDirection::Opposite,
    )];
    p.pins.clear();
    p
}

fn pleats(p: &Project, tack: bool) -> Project {
    Command::AddPleats {
        id: "r".into(),
        start: [-100.0, 600.0],
        end: [-100.0, 0.0],
        left: true,
        count: 4,
        depth: 30.0,
        spacing: 30.0,
        tack_start: tack,
        boxed: false,
    }
    .apply(p)
    .unwrap()
}

#[test]
fn vier_falten_machen_das_teil_um_vier_mal_zwei_tiefen_breiter() {
    let p = rect();
    let q = pleats(&p, false);
    let pc = q.piece("r").unwrap();
    let b = bounds(&outline_polygon(&pc.outline, 8));
    // wie im Referenzprogramm: 4 Falten × 2 × 3 cm = 24 cm breiter
    assert!((b.max_x - b.min_x - 640.0).abs() < 0.01, "{b:?}");
    assert!((area(&pc.outline) - 640.0 * 600.0).abs() < 1.0);
    // je Falte Innen- und Außenbruch
    let lines = &pc.internal_lines;
    assert_eq!(lines.len(), 8);
    assert_eq!(lines.iter().filter(|l| l.fold_angle == 360.0).count(), 4);
    assert_eq!(lines.iter().filter(|l| l.fold_angle == 0.0).count(), 4);
    // Außenbrüche liegen bei −100 + 60, −100 + 60 + 30 + 60, …
    let mut outer: Vec<f64> = lines
        .iter()
        .filter(|l| l.fold_angle == 0.0)
        .map(|l| l.points[0][0])
        .collect();
    outer.sort_by(f64::total_cmp);
    for (k, x) in outer.iter().enumerate() {
        let expect = -100.0 + 60.0 + k as f64 * 90.0;
        assert!((x - expect).abs() < 0.01, "{outer:?}");
    }
    // Naht an der rechten Kante bleibt ganz erhalten
    let s = &q.seams[0];
    assert!((seam_length(&q, &s.a) - 600.0).abs() < 0.01);
    assert!(s.a[0].edge < pc.outline.len());
    let e = s.a[0].edge;
    assert!((edge_length(&pc.outline, e) - 600.0).abs() < 0.01);
    assert!(
        (pc.outline[e].x - 440.0).abs() < 0.01,
        "{:?}",
        pc.outline[e]
    );
}

#[test]
fn zugeheftete_falten_schliessen_oben_auf_die_alte_breite() {
    let q = pleats(&rect(), true);
    let tacks: Vec<_> = q
        .seams
        .iter()
        .filter(|s| s.id.starts_with("faltennaht"))
        .collect();
    assert_eq!(tacks.len(), 4);
    for s in tacks {
        // je Hälfte der 60-mm-Lücke an der Oberkante
        assert!((seam_length(&q, &s.a) - 30.0).abs() < 0.01);
        let pc = q.piece("r").unwrap();
        let e = s.a[0].edge;
        assert!((pc.outline[e].y - 600.0).abs() < 0.01, "Lücke oben");
    }
}

#[test]
fn fuelle_faechert_oben_auf_und_laesst_unten_gleich() {
    let p = rect();
    let q = Command::SpreadFan {
        id: "r".into(),
        start: [0.0, 600.0],
        end: [0.0, 0.0],
        left: true,
        amount: 100.0,
    }
    .apply(&p)
    .unwrap();
    let pc = q.piece("r").unwrap();
    // unten: ein Drehpunkt ohne Lücke; beide Hälften der Unterkante behalten 200 mm
    let n = pc.outline.len();
    let pivot: Vec<usize> = (0..n)
        .filter(|&i| pc.outline[i].x.abs() < 0.01 && pc.outline[i].y.abs() < 0.01)
        .collect();
    assert_eq!(pivot.len(), 1);
    let i = pivot[0];
    let (before, after) = (
        edge_length(&pc.outline, (i + n - 1) % n),
        edge_length(&pc.outline, i),
    );
    assert!((before - 200.0).abs() < 0.01 && (after - 200.0).abs() < 0.01);
    // oben öffnet sich eine Lücke von 100 mm (Sehne)
    let gap = (0..pc.outline.len())
        .map(|e| edge_length(&pc.outline, e))
        .any(|l| (l - 100.0).abs() < 0.01);
    assert!(gap, "{:?}", pc.outline);
    // Fläche wächst um das Dreieck der Lücke (½ · 100 · 600 · cos(½ Winkel))
    let half = (50.0f64 / 600.0).asin();
    let tri = 0.5 * 100.0 * 600.0 * half.cos();
    let grow = area(&pc.outline) - area(&p.pieces[0].outline);
    assert!((grow - tri).abs() < 1.0, "{grow} vs {tri}");
    // Naht rechts wandert mit und bleibt 600 mm lang
    assert!((seam_length(&q, &q.seams[0].a) - 600.0).abs() < 0.01);
}

#[test]
fn kellerfalten_machen_das_teil_um_vier_tiefen_je_falte_breiter() {
    let p = rect();
    let q = Command::AddPleats {
        id: "r".into(),
        start: [-100.0, 600.0],
        end: [-100.0, 0.0],
        left: true,
        count: 2,
        depth: 25.0,
        spacing: 60.0,
        tack_start: true,
        boxed: true,
    }
    .apply(&p)
    .unwrap();
    let pc = q.piece("r").unwrap();
    let b = bounds(&outline_polygon(&pc.outline, 8));
    // 2 Falten × 4 × 2,5 cm = 20 cm breiter
    assert!((b.max_x - b.min_x - 600.0).abs() < 0.01, "{b:?}");
    let lines = &pc.internal_lines;
    assert_eq!(lines.len(), 8);
    // sichtbare Brüche an den Lückenkanten (−100 und −100 + 100), verdeckte bei d und 3d
    let mut xs: Vec<(f64, f64)> = lines
        .iter()
        .map(|l| (l.points[0][0], l.fold_angle))
        .collect();
    xs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let expect = [
        (-100.0, 360.0),
        (-75.0, 0.0),
        (-25.0, 0.0),
        (0.0, 360.0),
        (60.0, 360.0),
        (85.0, 0.0),
        (135.0, 0.0),
        (160.0, 360.0),
    ];
    for (got, want) in xs.iter().zip(expect) {
        assert!((got.0 - want.0).abs() < 0.01 && got.1 == want.1, "{xs:?}");
    }
    // zugeheftet: je Falte eine Naht, die die Lückenkante auf sich selbst faltet
    assert_eq!(q.seams.len(), 1 + 2);
}
