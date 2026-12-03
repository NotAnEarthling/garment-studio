//! Gummizug, Kräuseln und Einlagen im Datenmodell.

use gs_model::presets::{skirt_project, tshirt_project};
use gs_model::*;

fn waist_elastic() -> Elastic {
    Elastic {
        id: "gummi1".into(),
        along: Along::Edge {
            edge: 2,
            from: 0.0,
            to: 1.0,
        },
        kind: ElasticKind::Elastic,
        ratio: 0.7,
        force: ELASTIC_FORCE,
    }
}

#[test]
fn gummizug_und_einlage_werden_gespeichert_und_geladen() {
    let mut h = History::new(skirt_project());
    h.apply(&Command::AddElastic {
        piece_id: "front".into(),
        elastic: waist_elastic(),
    })
    .unwrap();
    h.apply(&Command::AddInterfacing {
        piece_id: "band".into(),
        interfacing: Interfacing::preset("einlage1", InterfacingArea::Piece, 1),
    })
    .unwrap();
    let p = h.present().clone();
    let json = serialize_project(&p);
    assert!(json.contains("\"ratio\": 0.7"), "{json}");
    assert_eq!(parse_project(&json).unwrap(), p);
    assert_eq!(
        p.piece("band").unwrap().interfacings[0].preset_name(),
        Some("Mittel")
    );
    // Projekte ohne Verarbeitung bleiben im JSON unverändert
    assert!(!serialize_project(&tshirt_project()).contains("elastics"));
}

#[test]
fn ungueltige_angaben_werden_abgelehnt() {
    let p = skirt_project();
    let bad_ratio = Elastic {
        ratio: 0.05,
        ..waist_elastic()
    };
    assert!(
        Command::AddElastic {
            piece_id: "front".into(),
            elastic: bad_ratio
        }
        .apply(&p)
        .is_err()
    );
    let bad_edge = Elastic {
        along: Along::Edge {
            edge: 9,
            from: 0.0,
            to: 1.0,
        },
        ..waist_elastic()
    };
    assert!(
        Command::AddElastic {
            piece_id: "front".into(),
            elastic: bad_edge
        }
        .apply(&p)
        .is_err()
    );
    let softer = Interfacing {
        bend: 0.5,
        ..Interfacing::preset("e", InterfacingArea::Piece, 0)
    };
    assert!(
        Command::AddInterfacing {
            piece_id: "front".into(),
            interfacing: softer
        }
        .apply(&p)
        .is_err()
    );
}

#[test]
fn gummizug_wandert_mit_wenn_punkte_eingefuegt_werden() {
    let p = Command::AddElastic {
        piece_id: "front".into(),
        elastic: waist_elastic(),
    }
    .apply(&skirt_project())
    .unwrap();
    let p = Command::AddInterfacing {
        piece_id: "front".into(),
        interfacing: Interfacing::preset(
            "einlage1",
            InterfacingArea::Edge {
                edge: 3,
                width: 30.0,
            },
            0,
        ),
    }
    .apply(&p)
    .unwrap();
    // Punkt auf Kante 0 einfügen: alles dahinter rutscht um eins
    let q = Command::InsertPoint {
        id: "front".into(),
        edge: 0,
        x: 0.0,
        y: 0.0,
        fraction: 0.5,
    }
    .apply(&p)
    .unwrap();
    let pc = q.piece("front").unwrap();
    assert_eq!(
        pc.elastics[0].along,
        Along::Edge {
            edge: 3,
            from: 0.0,
            to: 1.0
        }
    );
    assert!(matches!(
        pc.interfacings[0].area,
        InterfacingArea::Edge { edge: 4, .. }
    ));
    // Punkt am Ende der Gummizug-Kante löschen: der Gummizug fällt weg
    let r = Command::DeletePoint {
        id: "front".into(),
        index: 3,
    }
    .apply(&p)
    .unwrap();
    assert!(r.piece("front").unwrap().elastics.is_empty());
}

#[test]
fn gummizug_auf_innenlinie_verschwindet_mit_der_linie() {
    let p = skirt_project();
    let p = Command::AddElastic {
        piece_id: "front".into(),
        elastic: Elastic {
            along: Along::Line {
                line_id: "falte".into(),
            },
            kind: ElasticKind::Gather,
            ..waist_elastic()
        },
    }
    .apply(&p)
    .unwrap();
    assert_eq!(p.piece("front").unwrap().elastics.len(), 1);
    let q = Command::RemoveInternalLine {
        piece_id: "front".into(),
        id: "falte".into(),
    }
    .apply(&p)
    .unwrap();
    assert!(q.piece("front").unwrap().elastics.is_empty());
}

#[test]
fn gespiegelte_kopie_uebernimmt_gummizug_auf_der_gespiegelten_kante() {
    let p = Command::AddElastic {
        piece_id: "front".into(),
        elastic: Elastic {
            along: Along::Edge {
                edge: 1,
                from: 0.0,
                to: 0.5,
            },
            ..waist_elastic()
        },
    }
    .apply(&skirt_project())
    .unwrap();
    let q = Command::DuplicateMirrored {
        id: "front".into(),
        new_id: "front2".into(),
    }
    .apply(&p)
    .unwrap();
    let el = &q.piece("front2").unwrap().elastics[0];
    assert_eq!(
        el.along,
        Along::Edge {
            edge: 2,
            from: 1.0,
            to: 0.5
        }
    );
    assert_ne!(el.id, "gummi1");
    // gespiegelt an Ort und Stelle: gleiche Abbildung
    let m = Command::MirrorPiece {
        id: "front".into(),
        axis: MirrorAxis::Vertical,
    }
    .apply(&p)
    .unwrap();
    assert_eq!(m.piece("front").unwrap().elastics[0].along, el.along);
}

#[test]
fn abnaeher_teilt_den_gummizug() {
    let p = Command::AddElastic {
        piece_id: "front".into(),
        elastic: waist_elastic(),
    }
    .apply(&skirt_project())
    .unwrap();
    let q = Command::AddDart {
        id: "front".into(),
        edge: 2,
        fraction: 0.5,
        width: 20.0,
        depth: 80.0,
        seam_id: "abn".into(),
    }
    .apply(&p)
    .unwrap();
    let els = &q.piece("front").unwrap().elastics;
    assert_eq!(els.len(), 2);
    let edges: Vec<usize> = els
        .iter()
        .map(|e| match e.along {
            Along::Edge { edge, .. } => edge,
            _ => 99,
        })
        .collect();
    assert_eq!(edges, vec![2, 5]);
    assert_ne!(els[0].id, els[1].id);
}
