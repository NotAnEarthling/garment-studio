//! Farbvarianten und Stückliste.
use gs_model::bom::bill_of_materials;
use gs_model::presets::{empty_project, rectangle_piece, shirt_project};
use gs_model::*;

#[test]
fn stueckliste_zaehlt_stoff_zubehoer_und_gewicht() {
    let mut p = empty_project();
    p.pieces = vec![rectangle_piece("a", "A", 1000.0, 500.0, 0.0, 0.0)];
    let jersey = p.fabric(&p.pieces[0].fabric_id).unwrap().clone();
    p.trims.buttons.push(Button::new("k1", "a", [0.0, 100.0]));
    p.trims.buttons.push(Button::new("k2", "a", [0.0, 200.0]));
    p.trims
        .pipings
        .push(Piping::new("p", SeamSide::whole("a", 0)));
    let bom = bill_of_materials(&p);
    let stoff = bom.lines.iter().find(|l| l.group == "Stoff").unwrap();
    assert!((stoff.quantity - 0.5).abs() < 1e-9);
    assert!((stoff.grams - 0.5 * jersey.density).abs() < 1e-6);
    let knopf = bom
        .lines
        .iter()
        .find(|l| l.item.starts_with("Knopf"))
        .unwrap();
    assert_eq!(knopf.quantity, 2.0);
    let paspel = bom.lines.iter().find(|l| l.item == "Paspel").unwrap();
    assert!(
        (paspel.quantity - 1.0).abs() < 1e-9 && (paspel.grams - 7.94).abs() < 0.05,
        "{paspel:?}"
    );
    let sum: f64 = bom.lines.iter().map(|l| l.grams).sum();
    assert!((bom.total_grams() - sum).abs() < 1e-9);
    let csv = bom.to_csv();
    assert!(csv.starts_with("Gruppe;Teil;Menge;Einheit;Gewicht (g)\n"));
    assert!(
        csv.contains("Stoff;") && csv.contains(";0,500;m²;"),
        "{csv}"
    );
    assert_eq!(csv.lines().count(), bom.lines.len() + 2);
}

#[test]
fn farbvariante_speichern_und_wieder_uebernehmen() {
    let p = shirt_project();
    let id = p.pieces[0].id.clone();
    let rot = Design {
        colors: vec![PieceColor {
            piece_id: id.clone(),
            rgb: [200, 20, 30],
        }],
        ..Default::default()
    };
    let p = Command::SetDesign(rot.clone()).apply(&p).unwrap();
    let p = Command::SaveColorway {
        id: "rot".into(),
        name: "Rot".into(),
    }
    .apply(&p)
    .unwrap();
    let blau = Design {
        colors: vec![PieceColor {
            piece_id: id,
            rgb: [20, 40, 200],
        }],
        ..Default::default()
    };
    let p = Command::SetDesign(blau.clone()).apply(&p).unwrap();
    let p = Command::SaveColorway {
        id: "blau".into(),
        name: "Blau".into(),
    }
    .apply(&p)
    .unwrap();
    assert_eq!(p.colorways.len(), 2);
    let back = Command::ApplyColorway("rot".into()).apply(&p).unwrap();
    assert_eq!(back.design, rot);
    assert_eq!(back.pieces, p.pieces);
    assert_eq!(
        parse_project(&serialize_project(&p)).unwrap().colorways,
        p.colorways
    );
    assert!(
        Command::ApplyColorway("gibtsnicht".into())
            .apply(&p)
            .is_err()
    );
    assert_eq!(
        Command::RemoveColorway("rot".into())
            .apply(&p)
            .unwrap()
            .colorways
            .len(),
        1
    );
}

#[test]
fn animation_prueft_zeiten_und_haltungen() {
    use gs_model::{AnimationKey, Command, parse_project, serialize_project};
    let p = gs_model::presets::tshirt_project();
    let key = |time: f64, pose: &str| AnimationKey {
        time,
        pose: pose.into(),
    };
    let ok = Command::SetAnimation(vec![key(0.0, "APose"), key(1.5, "HandsOnHips")])
        .apply(&p)
        .unwrap();
    assert_eq!(ok.animation.len(), 2);
    assert_eq!(
        parse_project(&serialize_project(&ok)).unwrap().animation,
        ok.animation
    );
    assert!(
        Command::SetAnimation(vec![key(1.0, "APose"), key(0.5, "TPose")])
            .apply(&p)
            .is_err()
    );
    assert!(
        Command::SetAnimation(vec![key(0.0, "Sitting")])
            .apply(&p)
            .is_err()
    );
    // Farben und Animation ändern den Schnitt nicht
    assert_eq!(ok.pieces, p.pieces);
}
