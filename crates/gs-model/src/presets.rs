//! Vorlagen: Stoffe, ein T-Shirt aus vier Teilen und ein Rock mit Bund.

use crate::types::*;

/// Netzweite neuer Teile (mm). Gemessen auf einer RTX 2070 Super: 10 mm mit 60
/// Teilschritten braucht 2,7 ms je Bild und hält die größte Dehnung bei 30 %
/// (16 mm mit 20 Teilschritten: 1,1 ms, aber 84 %).
pub const DEFAULT_RESOLUTION: f64 = 10.0;
/// Teilschritte je Bild, siehe [`DEFAULT_RESOLUTION`].
pub const DEFAULT_SUBSTEPS: u32 = 60;

/// Drei Voreinstellungen für Etappe 1. Kalibrierte Kennwerte folgen in Etappe 2.
/// Stoffbibliothek. Die Kennwerte liegen in der Größenordnung veröffentlichter
/// Messungen (Zugversuch, KES-Biegeprüfung) für diese Stoffarten. Die Biegung
/// von Jersey, Denim und Satin ist an einem Referenz-Fallversuch nachgestellt
/// (Abgleich 2026-12-03, siehe `docs/referenz-abgleich.md`).
pub fn fabrics() -> Vec<Fabric> {
    #[rustfmt::skip]
    let table: [(&str, &str, f64, f64, f64, f64, f64, f64, f64, f64, f64); 12] = [
        // id, Name, g/m², Kette N/m, Schuss N/m, Schub N/m, Biegung Kette µN·m, Schuss µN·m, Knicken, Reibung, Dicke mm
        ("jersey", "Baumwolljersey", 180.0, 900.0, 350.0, 60.0, 0.9, 0.6, 0.5, 0.4, 3.0),
        ("denim", "Denim", 400.0, 40000.0, 25000.0, 1500.0, 36.0, 24.0, 0.3, 0.5, 4.0),
        ("silk", "Seide", 70.0, 5000.0, 4000.0, 100.0, 0.6, 0.5, 0.6, 0.25, 2.0),
        ("poplin", "Baumwollpopeline", 120.0, 15000.0, 10000.0, 400.0, 8.0, 6.0, 0.4, 0.4, 2.5),
        ("linen", "Leinen", 180.0, 25000.0, 20000.0, 900.0, 25.0, 20.0, 0.3, 0.45, 3.0),
        ("wool", "Wollflanell", 280.0, 8000.0, 6000.0, 350.0, 20.0, 16.0, 0.5, 0.5, 3.5),
        ("chiffon", "Chiffon", 50.0, 3000.0, 2500.0, 60.0, 0.3, 0.3, 0.7, 0.3, 2.0),
        ("rib", "Rippstrick", 250.0, 250.0, 90.0, 25.0, 5.0, 4.0, 0.6, 0.5, 3.0),
        ("fleece", "Fleece", 280.0, 1500.0, 900.0, 150.0, 30.0, 25.0, 0.6, 0.6, 4.0),
        ("leather", "Nappaleder", 650.0, 60000.0, 55000.0, 12000.0, 300.0, 280.0, 0.2, 0.6, 4.0),
        ("neoprene", "Neopren", 550.0, 2500.0, 2500.0, 600.0, 250.0, 250.0, 0.8, 0.6, 5.0),
        ("satin", "Polyestersatin", 110.0, 12000.0, 9000.0, 250.0, 2.0, 1.6, 0.5, 0.2, 2.0),
    ];
    table
        .iter()
        .map(
            |&(id, name, density, warp, weft, shear, bw, bf, buckling, friction, thickness)| {
                Fabric {
                    id: id.into(),
                    name: name.into(),
                    density,
                    stretch_warp: warp,
                    stretch_weft: weft,
                    shear,
                    bend_warp: bw,
                    bend_weft: bf,
                    buckling,
                    friction,
                    thickness,
                }
            },
        )
        .collect()
}

type Op = OutlinePoint;

/// Rumpfteil eines T-Shirts, von außen betrachtet, Saum bei y = 0.
/// Kanten: 0 Saum, 1 Seite rechts, 2 Armloch rechts, 3 Schulter rechts,
/// 4 Halsloch rechts, 5 Halsloch links, 6 Schulter links, 7 Armloch links, 8 Seite links.
fn body_outline(neck_drop: f64) -> Vec<OutlinePoint> {
    vec![
        Op::corner(-270.0, 0.0),
        Op::corner(270.0, 0.0),
        Op::corner(270.0, 450.0).with_out([-55.0, 15.0]),
        Op::corner(190.0, 650.0).with_in([8.0, -85.0]),
        Op::corner(75.0, 690.0).with_out([0.0, -0.6 * neck_drop]),
        Op::smooth(0.0, 690.0 - neck_drop),
        Op::corner(-75.0, 690.0).with_in([0.0, -0.6 * neck_drop]),
        Op::corner(-190.0, 650.0).with_out([-8.0, -85.0]),
        Op::corner(-270.0, 450.0).with_in([55.0, 15.0]),
    ]
}

/// Ärmel: 0 Saum, 1 Unterarm rechts, 2 Kugel rechts, 3 Kugel links, 4 Unterarm links.
fn sleeve_outline() -> Vec<OutlinePoint> {
    vec![
        Op::corner(-170.0, 0.0),
        Op::corner(170.0, 0.0),
        Op::corner(190.0, 170.0).with_out([-45.0, 55.0]),
        Op::smooth(0.0, 285.0),
        Op::corner(-190.0, 170.0).with_in([45.0, 55.0]),
    ]
}

fn piece(
    id: &str,
    name: &str,
    outline: Vec<OutlinePoint>,
    slot: PlacementSlot,
    offset: Vec2,
    sheet: Vec2,
) -> Piece {
    Piece {
        id: id.into(),
        name: name.into(),
        outline,
        grain: 0.0,
        fabric_id: "jersey".into(),
        resolution: DEFAULT_RESOLUTION,
        placement: Placement {
            slot,
            offset,
            distance: 0.0,
        },
        sheet: Some(sheet),
        internal_lines: vec![],
        internal_shapes: vec![],
        state: PieceState::Active,
        seam_allowance: 10.0,
        layer: 0,
        elastics: vec![],
        interfacings: vec![],
    }
}

fn seam(id: &str, a: (&str, usize), b: (&str, usize)) -> Seam {
    Seam {
        id: id.into(),
        a: vec![SeamSide::whole(a.0, a.1)],
        b: vec![SeamSide::whole(b.0, b.1)],
        direction: SeamDirection::Opposite,
    }
}

pub fn default_sim() -> SimSettings {
    SimSettings {
        substeps: DEFAULT_SUBSTEPS,
        sew_time: 1.2,
        gravity: 9.81,
        damping: 0.6,
        self_collision: true,
    }
}

pub fn tshirt_project() -> Project {
    let pieces = vec![
        piece(
            "front",
            "Vorderteil",
            body_outline(80.0),
            PlacementSlot::Front,
            [0.0, -600.0],
            [-320.0, 0.0],
        ),
        piece(
            "back",
            "Rückenteil",
            body_outline(20.0),
            PlacementSlot::Back,
            [0.0, -600.0],
            [320.0, 0.0],
        ),
        // Ärmel links sitzt am linken Arm der Figur (+x). Seine 2D-Rechte zeigt dort nach hinten.
        piece(
            "sleeveL",
            "Ärmel links",
            sleeve_outline(),
            PlacementSlot::ArmLeft,
            [0.0, -280.0],
            [-850.0, 200.0],
        ),
        piece(
            "sleeveR",
            "Ärmel rechts",
            sleeve_outline(),
            PlacementSlot::ArmRight,
            [0.0, -280.0],
            [850.0, 200.0],
        ),
    ];
    // Von hinten betrachtet liegt die linke Kante des Rückenteils auf der +x-Seite.
    let seams = vec![
        seam("side-l", ("front", 1), ("back", 8)),
        seam("side-r", ("front", 8), ("back", 1)),
        seam("shoulder-l", ("front", 3), ("back", 6)),
        seam("shoulder-r", ("front", 6), ("back", 3)),
        seam("arm-l-back", ("sleeveL", 2), ("back", 7)),
        seam("arm-l-front", ("sleeveL", 3), ("front", 2)),
        seam("arm-l-under", ("sleeveL", 1), ("sleeveL", 4)),
        seam("arm-r-front", ("sleeveR", 2), ("front", 7)),
        seam("arm-r-back", ("sleeveR", 3), ("back", 2)),
        seam("arm-r-under", ("sleeveR", 1), ("sleeveR", 4)),
    ];
    Project {
        version: SCHEMA_VERSION,
        name: "T-Shirt".into(),
        pieces,
        seams,
        fabrics: fabrics(),
        avatar: AvatarRef {
            source: AvatarSource::Mannequin,
            name: "Schaufensterpuppe".into(),
        },
        sim: default_sim(),
        pins: vec![],
        grading: None,
        trims: Default::default(),
    }
}

/// T-Shirt mit Größensatz 34 bis 46 (Grundgröße 38): Vorder- und Rückenteil
/// werden je Größe 20 mm breiter (4 cm Umfang) und 6 mm länger, die Ärmel 8 mm
/// weiter und 5 mm länger.
pub fn tshirt_graded() -> Project {
    let mut p = tshirt_project();
    p.name = "T-Shirt (Größen 34–46)".into();
    for pc in &mut p.pieces {
        let (w, l) = if pc.id.starts_with("sleeve") {
            (8.0, 5.0)
        } else {
            (20.0, 6.0)
        };
        *pc = crate::grading::proportional_rules(pc, w, l);
    }
    p.grading = Some(crate::grading::Grading::women());
    p
}

/// Rock aus Vorder- und Rückenteil mit Bund. Der Bund ist eine M:N-Naht: seine
/// Unterkante läuft über die halbe Rückenkante, die Vorderkante und die andere
/// halbe Rückenkante. Das Vorderteil hat eine Falte (Innenlinie mit Faltwinkel),
/// das Rückenteil eine aufgesetzte Tasche als Innenform.
pub fn skirt_project() -> Project {
    // Kanten der Rockteile: 0 Saum, 1 rechts, 2 Bund (rechts nach links), 3 links
    let panel = || {
        vec![
            Op::corner(-330.0, 0.0).with_in([0.0, 300.0]),
            Op::corner(330.0, 0.0).with_out([0.0, 300.0]),
            Op::corner(190.0, 550.0).with_in([60.0, -60.0]),
            Op::corner(-190.0, 550.0).with_out([-60.0, -60.0]),
        ]
    };
    let mut front = piece(
        "front",
        "Rock vorne",
        panel(),
        PlacementSlot::Front,
        [0.0, -1015.0],
        [-380.0, 0.0],
    );
    front.internal_lines.push(InternalLine {
        id: "falte".into(),
        points: vec![[0.0, 0.0], [0.0, 320.0]],
        fold_angle: 120.0,
    });
    let mut back = piece(
        "back",
        "Rock hinten",
        panel(),
        PlacementSlot::Back,
        [0.0, -1015.0],
        [380.0, 0.0],
    );
    back.internal_shapes.push(InternalShape {
        id: "tasche".into(),
        outline: vec![
            Op::corner(50.0, 280.0),
            Op::corner(170.0, 280.0),
            Op::corner(170.0, 400.0),
            Op::corner(50.0, 400.0),
        ],
        hole: false,
    });
    let band = Piece {
        outline: vec![
            Op::corner(-380.0, 0.0),
            Op::corner(380.0, 0.0),
            Op::corner(380.0, 60.0),
            Op::corner(-380.0, 60.0),
        ],
        ..piece(
            "band",
            "Bund",
            vec![],
            PlacementSlot::Front,
            [0.0, -465.0],
            [0.0, 640.0],
        )
    };
    let part = |id: &str, edge: usize, from: f64, to: f64| SeamSide {
        piece_id: id.into(),
        edge,
        from,
        to,
    };
    let seams = vec![
        seam("side-l", ("front", 1), ("back", 3)),
        seam("side-r", ("front", 3), ("back", 1)),
        // Bund unten (Figur rechts hinten -> vorne -> links hinten) gegen drei Abschnitte
        Seam {
            id: "bund".into(),
            a: vec![SeamSide::whole("band", 0)],
            b: vec![
                part("back", 2, 0.5, 0.0),
                part("front", 2, 1.0, 0.0),
                part("back", 2, 1.0, 0.5),
            ],
            direction: SeamDirection::Same,
        },
        seam("bund-hinten", ("band", 1), ("band", 3)),
    ];
    let mut pieces = vec![front, back, band];
    for p in &mut pieces {
        p.fabric_id = "denim".into();
    }
    Project {
        name: "Rock".into(),
        pieces,
        seams,
        grading: None,
        ..tshirt_project()
    }
}

/// Rechteckrock aus zwei Bahnen (Kanten: 0 Saum, 1 rechts, 2 Bund, 3 links).
fn rect_skirt(width: f64) -> (Vec<Piece>, Vec<Seam>) {
    let panel = |id: &str, name: &str, slot: PlacementSlot, sheet: Vec2| {
        let mut p = piece(
            id,
            name,
            vec![
                Op::corner(-width / 2.0, 0.0),
                Op::corner(width / 2.0, 0.0),
                Op::corner(width / 2.0, 600.0),
                Op::corner(-width / 2.0, 600.0),
            ],
            slot,
            [0.0, -1005.0],
            sheet,
        );
        p.fabric_id = "poplin".into();
        p
    };
    let off = width / 2.0 + 30.0;
    (
        vec![
            panel("front", "Rock vorne", PlacementSlot::Front, [-off, 0.0]),
            panel("back", "Rock hinten", PlacementSlot::Back, [off, 0.0]),
        ],
        vec![
            seam("side-l", ("front", 1), ("back", 3)),
            seam("side-r", ("front", 3), ("back", 1)),
        ],
    )
}

/// Rechteckrock mit Gummizug im Bund: beide Bahnen sind oben auf 50 % gerafft.
pub fn elastic_skirt_project() -> Project {
    let (mut pieces, seams) = rect_skirt(640.0);
    for (k, p) in pieces.iter_mut().enumerate() {
        p.elastics.push(Elastic {
            id: format!("gummi{}", k + 1),
            along: Along::Edge {
                edge: 2,
                from: 0.0,
                to: 1.0,
            },
            kind: ElasticKind::Elastic,
            ratio: 0.5,
            force: 20.0,
        });
    }
    Project {
        name: "Gummizugrock".into(),
        pieces,
        seams,
        grading: None,
        ..tshirt_project()
    }
}

/// Gekräuselter Rock: zwei weite Bahnen an einen kurzen Bund genäht (die längere
/// Nahtseite wird automatisch gekräuselt), der Bund hat eine Einlage.
pub fn gathered_skirt_project() -> Project {
    let (mut pieces, mut seams) = rect_skirt(640.0);
    let mut band = Piece {
        outline: vec![
            Op::corner(-360.0, 0.0),
            Op::corner(360.0, 0.0),
            Op::corner(360.0, 50.0),
            Op::corner(-360.0, 50.0),
        ],
        ..piece(
            "band",
            "Bund",
            vec![],
            PlacementSlot::Front,
            [0.0, -405.0],
            [0.0, 680.0],
        )
    };
    band.fabric_id = "poplin".into();
    band.interfacings
        .push(Interfacing::preset("einlage1", InterfacingArea::Piece, 1));
    pieces.push(band);
    let part = |id: &str, edge: usize, from: f64, to: f64| SeamSide {
        piece_id: id.into(),
        edge,
        from,
        to,
    };
    seams.push(Seam {
        id: "bund".into(),
        a: vec![SeamSide::whole("band", 0)],
        b: vec![
            part("back", 2, 0.5, 0.0),
            part("front", 2, 1.0, 0.0),
            part("back", 2, 1.0, 0.5),
        ],
        direction: SeamDirection::Same,
    });
    seams.push(seam("bund-hinten", ("band", 1), ("band", 3)));
    Project {
        name: "Kräuselrock".into(),
        pieces,
        seams,
        grading: None,
        ..tshirt_project()
    }
}

pub fn empty_project() -> Project {
    Project {
        name: "Neues Projekt".into(),
        pieces: vec![],
        seams: vec![],
        ..tshirt_project()
    }
}

/// Rechteck als Startform für neue Teile.
pub fn rectangle_piece(id: &str, name: &str, w: f64, h: f64, x: f64, y: f64) -> Piece {
    Piece {
        id: id.into(),
        name: name.into(),
        grain: 0.0,
        fabric_id: "jersey".into(),
        resolution: DEFAULT_RESOLUTION,
        outline: vec![
            Op::corner(x - w / 2.0, y),
            Op::corner(x + w / 2.0, y),
            Op::corner(x + w / 2.0, y + h),
            Op::corner(x - w / 2.0, y + h),
        ],
        placement: Placement {
            slot: PlacementSlot::Front,
            offset: [0.0, -h],
            distance: 0.0,
        },
        sheet: None,
        internal_lines: vec![],
        internal_shapes: vec![],
        state: PieceState::Active,
        seam_allowance: 0.0,
        layer: 0,
        elastics: vec![],
        interfacings: vec![],
    }
}

/// Vorderteil des T-Shirts in zwei Hälften, die sich um `overlap` mm über die
/// vordere Mitte hinaus erstrecken. Die Hälfte auf der −x-Seite heißt „rechts“
/// (rechte Körperseite), Kanten: 0 Saum, 1 vordere Kante, 2 Halsloch,
/// 3 Schulter, 4 Armloch, 5 Seite. Die linke Hälfte: 0 Saum, 1 Seite,
/// 2 Armloch, 3 Schulter, 4 Halsloch, 5 vordere Kante (von oben nach unten).
fn split_front(p: &mut Project, overlap: f64, neck_drop: f64) {
    let Some(i) = p.piece_index("front") else {
        return;
    };
    let front = p.pieces.remove(i);
    let neck = 690.0 - neck_drop;
    let right = Piece {
        outline: vec![
            Op::corner(-270.0, 0.0),
            Op::corner(overlap, 0.0),
            Op::corner(overlap, neck).with_out([-30.0, 0.0]),
            Op::corner(-75.0, 690.0).with_in([0.0, -0.6 * neck_drop]),
            Op::corner(-190.0, 650.0).with_out([-8.0, -85.0]),
            Op::corner(-270.0, 450.0).with_in([55.0, 15.0]),
        ],
        id: "frontR".into(),
        name: "Vorderteil rechts".into(),
        sheet: front.sheet.map(|s| [s[0] - 40.0, s[1]]),
        ..front.clone()
    };
    let left = Piece {
        outline: vec![
            Op::corner(-overlap, 0.0),
            Op::corner(270.0, 0.0),
            Op::corner(270.0, 450.0).with_out([-55.0, 15.0]),
            Op::corner(190.0, 650.0).with_in([8.0, -85.0]),
            Op::corner(75.0, 690.0).with_out([0.0, -0.6 * neck_drop]),
            Op::corner(-overlap, neck).with_in([30.0, 0.0]),
        ],
        id: "frontL".into(),
        name: "Vorderteil links".into(),
        sheet: front.sheet.map(|s| [s[0] + 40.0, s[1]]),
        ..front
    };
    p.pieces.insert(i, left);
    p.pieces.insert(i, right);
    // Kanten des alten Vorderteils auf die Hälften verteilen
    let map = |e: usize| match e {
        1 => Some(("frontL", 1)),
        2 => Some(("frontL", 2)),
        3 => Some(("frontL", 3)),
        6 => Some(("frontR", 3)),
        7 => Some(("frontR", 4)),
        8 => Some(("frontR", 5)),
        _ => None,
    };
    for s in &mut p.seams {
        for side in s.a.iter_mut().chain(s.b.iter_mut()) {
            if side.piece_id == "front"
                && let Some((id, e)) = map(side.edge)
            {
                side.piece_id = id.into();
                side.edge = e;
            }
        }
    }
}

/// Hemd mit Knopfleiste: zwei Vorderteile aus Popeline, die sich um 36 mm
/// überlappen, fünf Knöpfe rechts, zugeknöpfte Knopflöcher links (oben),
/// Steppnähte an Knopfleiste und Saum.
pub fn shirt_project() -> Project {
    use crate::trims::{Button, Buttonhole, Topstitch};
    let mut p = tshirt_project();
    p.name = "Hemd mit Knopfleiste".into();
    split_front(&mut p, 18.0, 70.0);
    for pc in &mut p.pieces {
        pc.fabric_id = "poplin".into();
        if pc.id == "frontL" {
            // die Hälfte mit den Knopflöchern liegt oben
            pc.placement.distance = 6.0;
            pc.layer = 1;
        }
    }
    let ys = [110.0, 220.0, 330.0, 440.0, 550.0];
    for (k, y) in ys.iter().enumerate() {
        let b = format!("knopf{}", k + 1);
        p.trims.buttons.push(Button::new(&b, "frontR", [0.0, *y]));
        let mut h = Buttonhole::new(&format!("knopfloch{}", k + 1), "frontL", [0.0, *y]);
        h.angle = 90.0;
        h.button = Some(b);
        p.trims.buttonholes.push(h);
    }
    let mut stitch = |id: &str, piece: &str, edge: usize, inset: f64, rows: u32, gap: f64| {
        let mut t = Topstitch::new(id, SeamSide::whole(piece, edge));
        t.inset = inset;
        t.rows = rows;
        t.row_gap = gap;
        t.color = [250, 250, 246];
        p.trims.topstitches.push(t);
    };
    stitch("stepp-leiste", "frontL", 5, 3.0, 2, 30.0);
    stitch("stepp-saum-l", "frontL", 0, 10.0, 1, 6.0);
    stitch("stepp-saum-r", "frontR", 0, 10.0, 1, 6.0);
    stitch("stepp-saum-h", "back", 0, 10.0, 1, 6.0);
    p
}

/// Sweatjacke mit Reißverschluss vorn: zwei Vorderteile, die an der vorderen
/// Mitte aneinanderstoßen, dazwischen ein teilbarer Reißverschluss.
pub fn jacket_project() -> Project {
    use crate::trims::{Topstitch, Zipper};
    let mut p = tshirt_project();
    p.name = "Jacke mit Reißverschluss".into();
    split_front(&mut p, 0.0, 70.0);
    for pc in &mut p.pieces {
        pc.fabric_id = "fleece".into();
    }
    // beide Seiten von unten nach oben
    let mut z = Zipper::new(
        "reissverschluss",
        SeamSide::whole("frontR", 1),
        SeamSide {
            piece_id: "frontL".into(),
            edge: 5,
            from: 1.0,
            to: 0.0,
        },
        SeamDirection::Same,
    );
    z.width = 6.0;
    p.trims.zippers.push(z);
    for (id, piece, edge) in [
        ("stepp-rv-r", "frontR", 1),
        ("stepp-rv-l", "frontL", 5),
        ("stepp-saum-r", "frontR", 0),
        ("stepp-saum-l", "frontL", 0),
        ("stepp-saum-h", "back", 0),
    ] {
        let mut t = Topstitch::new(id, SeamSide::whole(piece, edge));
        t.inset = if id.contains("rv") { 8.0 } else { 15.0 };
        t.rows = if id.contains("saum") { 2 } else { 1 };
        t.row_gap = 6.0;
        t.color = [60, 62, 70];
        p.trims.topstitches.push(t);
    }
    p
}

/// Rock mit verdecktem Reißverschluss in der linken Seitennaht (obere 18 cm),
/// Steppnähten am Bund und am Saum.
pub fn skirt_zipper_project() -> Project {
    use crate::trims::{Topstitch, Zipper};
    let mut p = skirt_project();
    p.name = "Rock mit Reißverschluss".into();
    // Seitennaht „side-r“: Vorderteil Kante 3 läuft vom Bund (0) zum Saum (1),
    // Rückenteil Kante 1 vom Saum (0) zum Bund (1). Oben 18 cm Reißverschluss.
    let edge = crate::geometry::edge_length(&p.piece("front").unwrap().outline, 3);
    let z = (180.0 / edge).clamp(0.05, 0.8);
    if let Some(s) = p.seams.iter_mut().find(|s| s.id == "side-r") {
        s.a = vec![SeamSide {
            piece_id: "front".into(),
            edge: 3,
            from: z,
            to: 1.0,
        }];
        s.b = vec![SeamSide {
            piece_id: "back".into(),
            edge: 1,
            from: 0.0,
            to: 1.0 - z,
        }];
    }
    // schließt von unten nach oben
    let mut z = Zipper::new(
        "reissverschluss",
        SeamSide {
            piece_id: "front".into(),
            edge: 3,
            from: z,
            to: 0.0,
        },
        SeamSide {
            piece_id: "back".into(),
            edge: 1,
            from: 1.0 - z,
            to: 1.0,
        },
        SeamDirection::Same,
    );
    z.teeth_color = [30, 32, 38];
    z.tape_color = [30, 32, 38];
    z.metal = false;
    z.width = 4.0;
    z.closed = 1.0;
    p.trims.zippers.push(z);
    for (id, piece, edge, inset, rows) in [
        ("stepp-saum-v", "front", 0, 12.0, 2),
        ("stepp-saum-h", "back", 0, 12.0, 2),
        ("stepp-bund-o", "band", 2, 4.0, 1),
        ("stepp-bund-u", "band", 0, 4.0, 1),
    ] {
        let mut t = Topstitch::new(id, SeamSide::whole(piece, edge));
        t.inset = inset;
        t.rows = rows;
        t.row_gap = 6.0;
        t.color = [214, 150, 60];
        t.thread = 1.0;
        p.trims.topstitches.push(t);
    }
    p
}
