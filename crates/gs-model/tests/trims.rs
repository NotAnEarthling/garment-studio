use gs_model::presets::{jacket_project, shirt_project, skirt_zipper_project};
use gs_model::trims::{stitches, topstitch_rows};
use gs_model::*;

#[test]
fn zubehoer_ueberlebt_speichern_und_laden() {
    for p in [shirt_project(), jacket_project(), skirt_zipper_project()] {
        let back = parse_project(&serialize_project(&p)).unwrap();
        assert_eq!(back.trims, p.trims, "{}", p.name);
        assert!(!p.trims.is_empty());
    }
}

#[test]
fn knopf_entfernen_knoepft_auf() {
    let p = shirt_project();
    let next = Command::RemoveTrim("knopf1".into()).apply(&p).unwrap();
    let hole = next
        .trims
        .buttonholes
        .iter()
        .find(|h| h.id == "knopfloch1")
        .unwrap();
    assert_eq!(hole.button, None);
    assert!(Command::RemoveTrim("gibtsnicht".into()).apply(&p).is_err());
}

#[test]
fn knopfloch_braucht_knopf_auf_anderem_teil() {
    let p = shirt_project();
    let mut h = p.trims.buttonholes[0].clone();
    h.piece_id = "frontR".into();
    assert!(Command::SetTrim(Trim::Buttonhole(h)).apply(&p).is_err());
}

#[test]
fn ein_knopf_steckt_nur_in_einem_loch() {
    let p = shirt_project();
    let mut h = p.trims.buttonholes[1].clone();
    h.button = Some("knopf1".into());
    let next = Command::SetTrim(Trim::Buttonhole(h)).apply(&p).unwrap();
    let with: Vec<_> = next
        .trims
        .buttonholes
        .iter()
        .filter(|h| h.button.as_deref() == Some("knopf1"))
        .collect();
    assert_eq!(with.len(), 1);
    assert_eq!(with[0].id, "knopfloch2");
}

#[test]
fn steppnaht_wandert_mit_beim_punkt_einfuegen() {
    let p = shirt_project();
    let before = p
        .trims
        .topstitches
        .iter()
        .find(|t| t.id == "stepp-leiste")
        .unwrap()
        .side
        .edge;
    let next = Command::InsertPoint {
        id: "frontL".into(),
        edge: 0,
        x: 100.0,
        y: 0.0,
        fraction: 0.4,
    }
    .apply(&p)
    .unwrap();
    let after = next
        .trims
        .topstitches
        .iter()
        .find(|t| t.id == "stepp-leiste")
        .unwrap()
        .side
        .edge;
    assert_eq!(after, before + 1);
}

#[test]
fn spiegeln_nimmt_knoepfe_mit() {
    let p = shirt_project();
    let next = Command::MirrorPiece {
        id: "frontR".into(),
        axis: MirrorAxis::Vertical,
    }
    .apply(&p)
    .unwrap();
    let (a, b) = (&p.trims.buttons[0], &next.trims.buttons[0]);
    assert!((a.at[0] - b.at[0]).abs() > 10.0, "{:?} {:?}", a.at, b.at);
    assert_eq!(a.at[1], b.at[1]);
}

#[test]
fn teil_loeschen_entfernt_sein_zubehoer() {
    let p = shirt_project();
    let next = Command::RemovePiece("frontL".into()).apply(&p).unwrap();
    assert!(next.trims.buttonholes.is_empty());
    assert!(
        next.trims
            .topstitches
            .iter()
            .all(|t| t.side.piece_id != "frontL")
    );
    assert_eq!(next.trims.buttons.len(), 5);
}

#[test]
fn steppnaht_liegt_im_teil_mit_gleichmaessigen_stichen() {
    let p = shirt_project();
    let t = p
        .trims
        .topstitches
        .iter()
        .find(|t| t.id == "stepp-leiste")
        .unwrap();
    let pc = p.piece("frontL").unwrap();
    let rows = topstitch_rows(pc, t);
    assert_eq!(rows.len(), 2);
    // vordere Kante liegt bei x = -18; Reihen 3 mm und 33 mm innen
    for (row, x) in rows.iter().zip([-15.0, 15.0]) {
        for q in row {
            assert!((q[0] - x).abs() < 0.5, "{q:?}");
        }
        let st = stitches(row, t.stitch_length);
        assert!(st.len() > 100);
        for [a, b] in &st {
            let l = (b[0] - a[0]).hypot(b[1] - a[1]);
            assert!((l - 0.75 * t.stitch_length).abs() < 0.3, "{l}");
        }
    }
}

#[test]
fn reissverschluss_offen_und_zu_wird_geklemmt() {
    let p = jacket_project();
    let mut z = p.trims.zippers[0].clone();
    z.closed = 3.0;
    let next = Command::SetTrim(Trim::Zipper(z.clone())).apply(&p).unwrap();
    assert_eq!(next.trims.zippers[0].closed, 1.0);
    z.b = z.a.clone();
    assert!(Command::SetTrim(Trim::Zipper(z)).apply(&p).is_err());
}

#[test]
fn knoepfe_wandern_beim_gradieren_mit() {
    let mut p = shirt_project();
    for pc in &mut p.pieces {
        *pc = gs_model::grading::proportional_rules(pc, 20.0, 6.0);
    }
    p.grading = Some(Grading::women());
    let big = gs_model::grading::graded(&p, p.grading.as_ref().unwrap().sizes.len() - 1);
    let (a, b) = (&p.trims.buttons[4], &big.trims.buttons[4]);
    // die Knopfleiste wird länger (Saum wandert nach unten): der Knopf wandert mit
    assert!(b.at[1] < a.at[1], "{:?} {:?}", a.at, b.at);
}

#[test]
fn klett_wird_geprueft_und_gespeichert() {
    let mut p = presets::empty_project();
    p.pieces = vec![
        presets::rectangle_piece("a", "A", 100.0, 150.0, 0.0, 0.0),
        presets::rectangle_piece("b", "B", 100.0, 150.0, 0.0, 0.0),
    ];
    let h = HookLoop::new(
        "k",
        "a",
        [[-40.0, 15.0], [40.0, 15.0]],
        "b",
        [[-40.0, 135.0], [40.0, 135.0]],
    );
    let next = Command::SetTrim(Trim::HookLoop(h.clone()))
        .apply(&p)
        .unwrap();
    assert_eq!(next.trims.hook_loops, vec![h.clone()]);
    let back = parse_project(&serialize_project(&next)).unwrap();
    assert_eq!(back.trims, next.trims);
    // Band außerhalb des Teils oder zu kurz
    let out = HookLoop {
        hook_end: [80.0, 15.0],
        ..h.clone()
    };
    assert!(Command::SetTrim(Trim::HookLoop(out)).apply(&p).is_err());
    let short = HookLoop {
        hook_end: [-38.0, 15.0],
        ..h.clone()
    };
    assert!(Command::SetTrim(Trim::HookLoop(short)).apply(&p).is_err());
    // Teil weg: Klett weg
    let gone = Command::RemovePiece("b".into()).apply(&next).unwrap();
    assert!(gone.trims.hook_loops.is_empty());
}

#[test]
fn schnuerung_berechnet_die_schnurstuecke() {
    let mut p = presets::empty_project();
    p.pieces = vec![
        presets::rectangle_piece("a", "A", 100.0, 200.0, 0.0, 0.0),
        presets::rectangle_piece("b", "B", 100.0, 200.0, 0.0, 0.0),
    ];
    let e = |pid: &str, x: f64, y: f64| Eyelet {
        piece_id: pid.into(),
        at: [x, y],
    };
    let l = Lacing {
        gap: 20.0,
        ..Lacing::new(
            "s",
            vec![
                e("a", 40.0, 30.0),
                e("b", -40.0, 30.0),
                e("a", 40.0, 80.0),
                e("b", -40.0, 80.0),
            ],
        )
    };
    // quer 20 mm, schräg √(20² + 50²), auf demselben Teil der Abstand im Teil
    let t = l.segment_targets();
    assert!(
        (t[0] - 20.0).abs() < 1e-9
            && (t[1] - 20f64.hypot(50.0)).abs() < 1e-9
            && (t[2] - 20.0).abs() < 1e-9,
        "{t:?}"
    );
    let same = Lacing::new("s2", vec![e("a", 40.0, 30.0), e("a", 40.0, 80.0)]);
    assert!((same.segment_targets()[0] - 50.0).abs() < 1e-9);
    let next = Command::SetTrim(Trim::Lacing(l.clone())).apply(&p).unwrap();
    assert_eq!(
        parse_project(&serialize_project(&next)).unwrap().trims,
        next.trims
    );
    // nur eine Öse oder Öse außerhalb: abgelehnt
    let one = Lacing::new("s3", vec![e("a", 40.0, 30.0)]);
    assert!(Command::SetTrim(Trim::Lacing(one)).apply(&p).is_err());
    let out = Lacing::new("s4", vec![e("a", 80.0, 30.0), e("b", -40.0, 30.0)]);
    assert!(Command::SetTrim(Trim::Lacing(out)).apply(&p).is_err());
    assert!(
        Command::RemovePiece("a".into())
            .apply(&next)
            .unwrap()
            .trims
            .lacings
            .is_empty()
    );
    // 4-mm-Schnur wiegt um 7,5 g/m
    assert!(
        (l.cord_grams_per_m() - 7.54).abs() < 0.05,
        "{}",
        l.cord_grams_per_m()
    );
}
