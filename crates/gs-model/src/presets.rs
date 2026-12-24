//! Vorlagen: Stoffe, ein T-Shirt aus vier Teilen und ein Rock mit Bund.

use crate::types::*;

/// Netzweite neuer Teile (mm). Gemessen auf einer RTX 2070 Super: 10 mm mit 60
/// Teilschritten braucht 2,7 ms je Bild und hält die größte Dehnung bei 30 %
/// (16 mm mit 20 Teilschritten: 1,1 ms, aber 84 %).
pub const DEFAULT_RESOLUTION: f64 = 10.0;
/// Teilschritte je Bild, siehe [`DEFAULT_RESOLUTION`].
pub const DEFAULT_SUBSTEPS: u32 = 60;

/// Qualitätsstufen: Name, Netzweite (mm), Teilschritte je Bild. Feinere Netze geben
/// schmalere Falten, brauchen aber mehr Rechenzeit (etwa quadratisch zur Feinheit).
pub const QUALITY_LEVELS: [(&str, f64, u32); 4] = [
    ("Entwurf", 16.0, 20),
    ("Standard", DEFAULT_RESOLUTION, DEFAULT_SUBSTEPS),
    ("Fein", 6.0, 80),
    ("Sehr fein", 4.0, 100),
];

/// Eine Zeile der Stoffbibliothek.
struct Row {
    id: &'static str,
    name: &'static str,
    /// g/m²
    g: f64,
    /// Zug Kette, Schuss, Schub (N/m)
    warp: f64,
    weft: f64,
    shear: f64,
    /// Biegung Kette, Schuss (µN·m), Schrägbiegung rechts/links als Anteil am Mittel
    bw: f64,
    bf: f64,
    bias: [f64; 2],
    /// Knicken Kette, Schuss, schräg
    buck: [f64; 3],
    /// Dehngrenze (Anteil) und Versteifung darüber
    limit: f64,
    stiff: f64,
    damping: f64,
    friction: f64,
    /// mm
    thick: f64,
    /// Fallkoeffizient, an dem die Biegung geeicht ist (Fallversuch nach Cusick,
    /// Probe 30 cm, Teller 18 cm). Referenzabgleich oder Mitte veröffentlichter Werte.
    drape: f64,
}

#[rustfmt::skip]
const LIBRARY: &[Row] = &[
    // Die ersten zwölf behalten ihre Reihenfolge (ältere Projekte und Tests).
    Row { id: "jersey", name: "Baumwolljersey", g: 180.0, warp: 900.0, weft: 350.0, shear: 60.0, bw: 0.9, bf: 0.6, bias: [1.0, 1.0], buck: [0.5, 0.5, 0.6], limit: 0.35, stiff: 3.0, damping: 0.15, friction: 0.4, thick: 3.0, drape: 0.25 },
    Row { id: "denim", name: "Denim (12 oz)", g: 400.0, warp: 40000.0, weft: 25000.0, shear: 1500.0, bw: 33.0, bf: 22.0, bias: [0.85, 0.7], buck: [0.3, 0.3, 0.4], limit: 0.04, stiff: 8.0, damping: 0.2, friction: 0.5, thick: 4.0, drape: 0.66 },
    Row { id: "silk", name: "Seide (Habotai)", g: 70.0, warp: 5000.0, weft: 4000.0, shear: 100.0, bw: 0.6, bf: 0.5, bias: [1.0, 1.0], buck: [0.6, 0.6, 0.7], limit: 0.05, stiff: 6.0, damping: 0.05, friction: 0.25, thick: 2.0, drape: 0.32 },
    Row { id: "poplin", name: "Baumwollpopeline", g: 120.0, warp: 15000.0, weft: 10000.0, shear: 400.0, bw: 6.8, bf: 5.1, bias: [0.9, 0.9], buck: [0.4, 0.4, 0.5], limit: 0.04, stiff: 8.0, damping: 0.1, friction: 0.4, thick: 2.5, drape: 0.61 },
    Row { id: "linen", name: "Leinen", g: 180.0, warp: 25000.0, weft: 20000.0, shear: 900.0, bw: 22.3, bf: 17.8, bias: [0.9, 0.9], buck: [0.3, 0.3, 0.4], limit: 0.03, stiff: 10.0, damping: 0.12, friction: 0.45, thick: 3.0, drape: 0.8 },
    Row { id: "wool", name: "Wollflanell", g: 280.0, warp: 8000.0, weft: 6000.0, shear: 350.0, bw: 17.2, bf: 13.8, bias: [1.0, 1.0], buck: [0.5, 0.5, 0.6], limit: 0.06, stiff: 5.0, damping: 0.2, friction: 0.5, thick: 3.5, drape: 0.7 },
    Row { id: "chiffon", name: "Chiffon", g: 50.0, warp: 3000.0, weft: 2500.0, shear: 60.0, bw: 0.182, bf: 0.182, bias: [1.0, 1.0], buck: [0.7, 0.7, 0.8], limit: 0.06, stiff: 5.0, damping: 0.05, friction: 0.3, thick: 2.0, drape: 0.29 },
    Row { id: "rib", name: "Rippstrick", g: 250.0, warp: 250.0, weft: 90.0, shear: 25.0, bw: 5.0, bf: 4.0, bias: [1.0, 1.0], buck: [0.6, 0.6, 0.6], limit: 0.5, stiff: 3.0, damping: 0.15, friction: 0.5, thick: 3.0, drape: 0.41 },
    Row { id: "fleece", name: "Fleece", g: 280.0, warp: 1500.0, weft: 900.0, shear: 150.0, bw: 24.8, bf: 20.7, bias: [1.0, 1.0], buck: [0.6, 0.6, 0.6], limit: 0.3, stiff: 3.0, damping: 0.3, friction: 0.6, thick: 4.0, drape: 0.78 },
    Row { id: "leather", name: "Nappaleder", g: 650.0, warp: 60000.0, weft: 55000.0, shear: 12000.0, bw: 300.0, bf: 280.0, bias: [1.0, 1.0], buck: [0.2, 0.2, 0.2], limit: 0.08, stiff: 3.0, damping: 0.3, friction: 0.6, thick: 4.0, drape: 0.97 },
    Row { id: "neoprene", name: "Neopren", g: 550.0, warp: 2500.0, weft: 2500.0, shear: 600.0, bw: 250.0, bf: 250.0, bias: [1.0, 1.0], buck: [0.8, 0.8, 0.8], limit: 0.5, stiff: 2.0, damping: 0.3, friction: 0.6, thick: 5.0, drape: 0.97 },
    Row { id: "satin", name: "Polyestersatin", g: 110.0, warp: 12000.0, weft: 9000.0, shear: 250.0, bw: 2.0, bf: 1.6, bias: [1.0, 1.0], buck: [0.5, 0.5, 0.6], limit: 0.05, stiff: 6.0, damping: 0.08, friction: 0.2, thick: 2.0, drape: 0.36 },
    // Gewebe, leicht
    Row { id: "georgette", name: "Georgette", g: 70.0, warp: 3500.0, weft: 3000.0, shear: 70.0, bw: 0.432, bf: 0.389, bias: [1.0, 1.0], buck: [0.7, 0.7, 0.8], limit: 0.08, stiff: 4.0, damping: 0.05, friction: 0.35, thick: 2.0, drape: 0.32 },
    Row { id: "crepe-de-chine", name: "Crêpe de Chine", g: 85.0, warp: 5000.0, weft: 4200.0, shear: 90.0, bw: 1.32, bf: 1.15, bias: [1.0, 1.0], buck: [0.6, 0.6, 0.7], limit: 0.06, stiff: 5.0, damping: 0.06, friction: 0.3, thick: 2.0, drape: 0.37 },
    Row { id: "voile", name: "Baumwollvoile", g: 70.0, warp: 8000.0, weft: 6000.0, shear: 150.0, bw: 2.0, bf: 1.6, bias: [0.9, 0.9], buck: [0.5, 0.5, 0.6], limit: 0.05, stiff: 6.0, damping: 0.08, friction: 0.35, thick: 2.0, drape: 0.48 },
    Row { id: "batiste", name: "Batist", g: 90.0, warp: 10000.0, weft: 8000.0, shear: 250.0, bw: 3.25, bf: 2.79, bias: [0.9, 0.9], buck: [0.45, 0.45, 0.55], limit: 0.05, stiff: 6.0, damping: 0.08, friction: 0.35, thick: 2.0, drape: 0.52 },
    Row { id: "challis", name: "Viskose-Challis", g: 120.0, warp: 6000.0, weft: 4500.0, shear: 120.0, bw: 1.39, bf: 1.16, bias: [1.0, 1.0], buck: [0.6, 0.6, 0.7], limit: 0.06, stiff: 5.0, damping: 0.06, friction: 0.3, thick: 2.0, drape: 0.35 },
    Row { id: "organza", name: "Organza", g: 45.0, warp: 9000.0, weft: 8000.0, shear: 400.0, bw: 4.12, bf: 3.63, bias: [0.9, 0.9], buck: [0.3, 0.3, 0.4], limit: 0.04, stiff: 8.0, damping: 0.08, friction: 0.3, thick: 1.5, drape: 0.7 },
    Row { id: "taffeta", name: "Taft", g: 90.0, warp: 14000.0, weft: 12000.0, shear: 600.0, bw: 8.78, bf: 7.68, bias: [0.9, 0.9], buck: [0.3, 0.3, 0.4], limit: 0.04, stiff: 8.0, damping: 0.1, friction: 0.25, thick: 2.0, drape: 0.75 },
    Row { id: "ripstop", name: "Nylon-Ripstop", g: 60.0, warp: 15000.0, weft: 15000.0, shear: 800.0, bw: 4.01, bf: 4.01, bias: [0.9, 0.9], buck: [0.35, 0.35, 0.45], limit: 0.04, stiff: 8.0, damping: 0.1, friction: 0.25, thick: 1.5, drape: 0.65 },
    // Gewebe, mittel bis schwer
    Row { id: "oxford", name: "Oxford-Hemdenstoff", g: 140.0, warp: 18000.0, weft: 12000.0, shear: 500.0, bw: 12.8, bf: 9.13, bias: [0.9, 0.9], buck: [0.4, 0.4, 0.5], limit: 0.04, stiff: 8.0, damping: 0.1, friction: 0.4, thick: 2.5, drape: 0.74 },
    Row { id: "chambray", name: "Chambray", g: 130.0, warp: 16000.0, weft: 11000.0, shear: 450.0, bw: 9.31, bf: 7.45, bias: [0.9, 0.9], buck: [0.4, 0.4, 0.5], limit: 0.04, stiff: 8.0, damping: 0.1, friction: 0.4, thick: 2.5, drape: 0.68 },
    Row { id: "wool-crepe", name: "Wollcrêpe", g: 220.0, warp: 6000.0, weft: 4500.0, shear: 200.0, bw: 6.0, bf: 5.0, bias: [1.0, 1.0], buck: [0.55, 0.55, 0.65], limit: 0.08, stiff: 4.0, damping: 0.15, friction: 0.45, thick: 3.0, drape: 0.5 },
    Row { id: "gabardine", name: "Wollgabardine", g: 240.0, warp: 20000.0, weft: 14000.0, shear: 700.0, bw: 18.0, bf: 13.0, bias: [0.9, 0.7], buck: [0.4, 0.4, 0.5], limit: 0.04, stiff: 7.0, damping: 0.15, friction: 0.45, thick: 3.0, drape: 0.65 },
    Row { id: "tweed", name: "Tweed", g: 380.0, warp: 15000.0, weft: 11000.0, shear: 900.0, bw: 41.7, bf: 34.8, bias: [0.9, 0.9], buck: [0.4, 0.4, 0.5], limit: 0.05, stiff: 6.0, damping: 0.25, friction: 0.6, thick: 4.0, drape: 0.8 },
    Row { id: "corduroy", name: "Cord", g: 320.0, warp: 20000.0, weft: 12000.0, shear: 800.0, bw: 33.3, bf: 18.5, bias: [0.9, 0.9], buck: [0.4, 0.35, 0.5], limit: 0.04, stiff: 7.0, damping: 0.2, friction: 0.5, thick: 4.0, drape: 0.75 },
    Row { id: "denim-light", name: "Denim leicht (8 oz)", g: 270.0, warp: 30000.0, weft: 18000.0, shear: 1000.0, bw: 20.0, bf: 13.3, bias: [0.85, 0.7], buck: [0.3, 0.3, 0.4], limit: 0.04, stiff: 8.0, damping: 0.18, friction: 0.5, thick: 3.5, drape: 0.6 },
    Row { id: "canvas", name: "Canvas", g: 380.0, warp: 50000.0, weft: 40000.0, shear: 2500.0, bw: 86.7, bf: 72.2, bias: [0.9, 0.9], buck: [0.25, 0.25, 0.35], limit: 0.03, stiff: 10.0, damping: 0.25, friction: 0.55, thick: 4.0, drape: 0.9 },
    Row { id: "velvet", name: "Samt", g: 300.0, warp: 9000.0, weft: 7000.0, shear: 300.0, bw: 6.86, bf: 6.0, bias: [1.0, 1.0], buck: [0.6, 0.6, 0.7], limit: 0.06, stiff: 5.0, damping: 0.2, friction: 0.6, thick: 3.5, drape: 0.5 },
    // Maschenware
    Row { id: "viscose-jersey", name: "Viskosejersey", g: 170.0, warp: 500.0, weft: 200.0, shear: 40.0, bw: 0.4, bf: 0.3, bias: [1.0, 1.0], buck: [0.6, 0.6, 0.6], limit: 0.35, stiff: 3.0, damping: 0.1, friction: 0.35, thick: 2.5, drape: 0.22 },
    Row { id: "interlock", name: "Interlock", g: 220.0, warp: 1000.0, weft: 450.0, shear: 80.0, bw: 4.11, bf: 3.08, bias: [1.0, 1.0], buck: [0.55, 0.55, 0.55], limit: 0.3, stiff: 3.0, damping: 0.15, friction: 0.45, thick: 3.0, drape: 0.4 },
    Row { id: "french-terry", name: "Sweat (French Terry)", g: 300.0, warp: 1500.0, weft: 700.0, shear: 120.0, bw: 10.1, bf: 7.56, bias: [1.0, 1.0], buck: [0.55, 0.55, 0.55], limit: 0.3, stiff: 3.0, damping: 0.2, friction: 0.5, thick: 3.5, drape: 0.55 },
    Row { id: "coarse-knit", name: "Grobstrick", g: 450.0, warp: 400.0, weft: 250.0, shear: 40.0, bw: 15.0, bf: 12.5, bias: [1.0, 1.0], buck: [0.6, 0.6, 0.6], limit: 0.5, stiff: 3.0, damping: 0.25, friction: 0.6, thick: 6.0, drape: 0.55 },
    Row { id: "tricot", name: "Elastan-Tricot", g: 190.0, warp: 300.0, weft: 150.0, shear: 30.0, bw: 0.6, bf: 0.5, bias: [1.0, 1.0], buck: [0.6, 0.6, 0.6], limit: 0.5, stiff: 4.0, damping: 0.1, friction: 0.3, thick: 2.0, drape: 0.25 },
    Row { id: "tulle", name: "Tüll", g: 30.0, warp: 600.0, weft: 400.0, shear: 30.0, bw: 0.947, bf: 0.947, bias: [1.0, 1.0], buck: [0.5, 0.5, 0.5], limit: 0.2, stiff: 4.0, damping: 0.08, friction: 0.3, thick: 1.5, drape: 0.5 },
    // Leder und Beschichtetes
    Row { id: "faux-leather", name: "Kunstleder", g: 420.0, warp: 30000.0, weft: 15000.0, shear: 3000.0, bw: 93.9, bf: 78.3, bias: [1.0, 1.0], buck: [0.25, 0.25, 0.3], limit: 0.1, stiff: 3.0, damping: 0.3, friction: 0.55, thick: 3.0, drape: 0.9 },
    Row { id: "suede", name: "Veloursleder", g: 550.0, warp: 40000.0, weft: 35000.0, shear: 6000.0, bw: 85.3, bf: 76.8, bias: [1.0, 1.0], buck: [0.3, 0.3, 0.3], limit: 0.08, stiff: 3.0, damping: 0.3, friction: 0.65, thick: 3.5, drape: 0.85 },
];

/// Stoffbibliothek. Die Kennwerte liegen in der Größenordnung veröffentlichter
/// Messungen (Zugversuch, KES-Biegeprüfung) für diese Stoffarten. Die Biegung jedes
/// Stoffs ist am Fallversuch auf [`fabric_drape_target`] geeicht; Jersey, Satin,
/// Popeline, Denim und Leder an einem Referenz-Fallversuch
/// (Abgleich 2026-12-03, siehe `docs/referenz-abgleich.md`), die übrigen an der Mitte
/// veröffentlichter Fallkoeffizienten.
pub fn fabrics() -> Vec<Fabric> {
    LIBRARY
        .iter()
        .map(|r| {
            let mean = 0.5 * (r.bw + r.bf);
            Fabric {
                id: r.id.into(),
                name: r.name.into(),
                density: r.g,
                stretch_warp: r.warp,
                stretch_weft: r.weft,
                shear: r.shear,
                bend_warp: r.bw,
                bend_weft: r.bf,
                bend_bias_right: Some(round3(mean * r.bias[0])),
                bend_bias_left: Some(round3(mean * r.bias[1])),
                buckling: r.buck[0],
                buckling_weft: Some(r.buck[1]),
                buckling_bias: Some(r.buck[2]),
                stretch_limit: r.limit,
                stretch_stiffening: r.stiff,
                damping: r.damping,
                friction: r.friction,
                thickness: r.thick,
                tear_strain: None,
            }
        })
        .collect()
}

/// Fallkoeffizient, auf den die Biegung eines Bibliotheksstoffs geeicht ist.
pub fn fabric_drape_target(id: &str) -> Option<f64> {
    LIBRARY.iter().find(|r| r.id == id).map(|r| r.drape)
}

fn round3(v: f64) -> f64 {
    let m = 10f64.powi(2 - v.abs().log10().floor() as i32);
    (v * m).round() / m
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
        Op::corner(190.0, 650.0).with_in([-28.0, -80.0]),
        Op::corner(85.0, 690.0).with_out([-neck_drop / 5.0, -neck_drop * 14.0 / 25.0]),
        Op::smooth(0.0, 690.0 - neck_drop),
        Op::corner(-85.0, 690.0).with_in([neck_drop / 5.0, -neck_drop * 14.0 / 25.0]),
        Op::corner(-190.0, 650.0).with_out([28.0, -80.0]),
        Op::corner(-270.0, 450.0).with_in([55.0, 15.0]),
    ]
}

/// Ärmel: 0 Saum, 1 Unterarm rechts, 2 Kugel rechts, 3 Kugel links, 4 Unterarm links.
fn sleeve_outline() -> Vec<OutlinePoint> {
    vec![
        Op::corner(-170.0, 0.0),
        Op::corner(170.0, 0.0),
        Op::corner(190.0, 170.0).with_out([-45.0, 55.0]),
        Op::smooth(0.0, 295.0),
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
        steams: vec![],
        distresses: Vec::new(),
        filling: None,
        uv: None,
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
        tearing: false,
    }
}

pub fn tshirt_project() -> Project {
    let pieces = vec![
        piece(
            "front",
            "Vorderteil",
            body_outline(95.0),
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
        design: Default::default(),
        measures: vec![],
        colorways: vec![],
        animation: vec![],
        bom_prices: Default::default(),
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

/// Enges T-Shirt für die Auswertungskarten: Vorder- und Rückenteil quer zum
/// Fadenlauf auf `factor` der Breite verkleinert (0,8 = 20 % schmaler), Ärmel
/// unverändert.
pub fn tight_tshirt(factor: f64) -> Project {
    let mut p = tshirt_project();
    p.name = format!("T-Shirt eng ({:.0} % Weite)", factor * 100.0);
    for pc in p
        .pieces
        .iter_mut()
        .filter(|pc| !pc.id.starts_with("sleeve"))
    {
        for pt in &mut pc.outline {
            pt.x *= factor;
            for h in [&mut pt.handle_in, &mut pt.handle_out]
                .into_iter()
                .flatten()
            {
                h[0] *= factor;
            }
        }
    }
    p
}

/// Zwei T-Shirts übereinander für den Lagentest: innen die Grundgröße 38 aus dem
/// Vorlagenstoff (Lage 0), außen dasselbe Shirt gradiert auf `outer_size` (etwa
/// „42“) aus `outer_fabric` (Lage `outer_layer`). Das äußere Shirt wächst wie
/// echte Konfektionsgrößen in Weite und Länge; Schulter und Armloch bleiben an
/// ihrer Stelle, statt wie beim bloßen Hochskalieren mitzuwandern.
pub fn layered_tshirts(outer_fabric: &str, outer_size: &str, outer_layer: u32) -> Project {
    let graded = tshirt_graded();
    let g = graded.grading.as_ref().expect("Größensatz");
    let size = g
        .index_of(outer_size)
        .unwrap_or_else(|| panic!("Größe {outer_size} fehlt im Größensatz"));
    let mut p = crate::grading::graded(&graded, g.base);
    let outer_p = crate::grading::graded(&graded, size);
    p.name = format!("Zwei T-Shirts (38 innen, {outer_size} außen)");
    if p.fabric(outer_fabric).is_none() {
        let f = fabrics()
            .into_iter()
            .find(|f| f.id == outer_fabric)
            .unwrap_or_else(|| panic!("Stoff {outer_fabric} fehlt"));
        p.fabrics.push(f);
    }
    let mut outer = outer_p.pieces;
    for pc in &mut outer {
        pc.id = format!("{}-2", pc.id);
        pc.name = format!("{} außen", pc.name);
        pc.fabric_id = outer_fabric.into();
        pc.layer = outer_layer;
    }
    let mut seams = p.seams.clone();
    for s in &mut seams {
        s.id = format!("{}-2", s.id);
        for side in s.a.iter_mut().chain(s.b.iter_mut()) {
            side.piece_id = format!("{}-2", side.piece_id);
        }
    }
    p.pieces.extend(outer);
    p.seams.extend(seams);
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
        steams: vec![],
        distresses: Vec::new(),
        filling: None,
        uv: None,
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
            Op::corner(-85.0, 690.0).with_in([neck_drop / 5.0, -neck_drop * 14.0 / 25.0]),
            Op::corner(-190.0, 650.0).with_out([28.0, -80.0]),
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
            Op::corner(190.0, 650.0).with_in([-28.0, -80.0]),
            Op::corner(85.0, 690.0).with_out([-neck_drop / 5.0, -neck_drop * 14.0 / 25.0]),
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

/// Spiegelt eine Kontur an der y-Achse. Die Punktfolge wird umgedreht, damit die
/// Kontur weiter gegen den Uhrzeigersinn läuft; Kante `k` des Originals wird zur
/// Kante `(n - 2 - k) mod n` (in umgekehrter Richtung).
fn mirror_outline(outline: &[OutlinePoint]) -> Vec<OutlinePoint> {
    let flip = |h: Option<Vec2>| h.map(|h| [-h[0], h[1]]);
    outline
        .iter()
        .rev()
        .map(|p| OutlinePoint {
            x: -p.x,
            y: p.y,
            handle_in: flip(p.handle_out),
            handle_out: flip(p.handle_in),
            ..p.clone()
        })
        .collect()
}

fn hem_elastic(id: &str, edge: usize, ratio: f64, force: f64) -> Elastic {
    Elastic {
        id: id.into(),
        along: Along::Edge {
            edge,
            from: 0.0,
            to: 1.0,
        },
        kind: ElasticKind::Elastic,
        ratio,
        force,
    }
}

/// Langer Ärmel (Kanten wie beim T-Shirt-Ärmel: 0 Saum, 1 Unterarm rechts,
/// 2 Kugel rechts, 3 Kugel links, 4 Unterarm links). 545 mm von der Kugel bis
/// zum Saum, am Saum 320 mm weit; das Bündchen rafft ihn auf etwa 19 cm. So weit
/// ist der Saum auch, damit sich der Ärmel beim Anlegen ganz um den Arm legt: eine
/// offene Unterarmnaht müsste beim Nähen quer durch den Unterarm gezogen werden.
fn long_sleeve_outline() -> Vec<OutlinePoint> {
    vec![
        Op::corner(-160.0, 0.0),
        Op::corner(160.0, 0.0),
        Op::corner(190.0, 420.0).with_out([-45.0, 55.0]),
        Op::smooth(0.0, 545.0),
        Op::corner(-190.0, 420.0).with_in([45.0, 55.0]),
    ]
}

/// Kapuzenpullover aus Sweat: Rumpf wie beim T-Shirt, lange Ärmel, zweiteilige
/// Kapuze und Kängurutasche. Saum und Ärmelsaum ziehen wie Rippbündchen zusammen
/// (Gummizug), die Tasche ist mit Heftstichen oben, unten und an den Seiten
/// aufgesetzt; die schrägen Seiten bleiben als Eingriffe offen.
///
/// Kapuze (linke Hälfte, Kanten): 0 Halsausschnitt von vorn nach hinten,
/// 1 hintere Mitte unten, 2 hintere Mitte über den Scheitel, 3 Gesichtskante.
/// Die rechte Hälfte ist gespiegelt: 0 Halsausschnitt von hinten nach vorn,
/// 1 Gesichtskante, 2 Scheitel, 3 hintere Mitte unten.
pub fn hoodie_project() -> Project {
    let mut p = tshirt_project();
    p.name = "Kapuzenpullover".into();
    for pc in &mut p.pieces {
        if pc.id.starts_with("sleeve") {
            pc.outline = long_sleeve_outline();
            pc.placement.offset = [0.0, -530.0];
            pc.elastics.push(hem_elastic("buendchen", 0, 0.6, 10.0));
        } else {
            pc.elastics.push(hem_elastic("saumbund", 0, 0.88, 12.0));
        }
    }
    // halber Halsausschnitt: hinten von der Mitte zur Schulter, vorn von der
    // Schulter zur Mitte (Figur links)
    let len =
        |id: &str, e: usize| crate::geometry::edge_length(&p.piece(id).expect("Teil").outline, e);
    let neck = len("back", 5) + len("front", 4);
    let x0 = (neck * neck - 25.0 * 25.0).max(1.0).sqrt();
    let hood_l = vec![
        Op::corner(-x0, 0.0),
        Op::corner(0.0, 25.0).with_out([30.0, 110.0]),
        Op::smooth(-40.0, 345.0)
            .with_in([60.0, -40.0])
            .with_out([-60.0, 40.0]),
        Op::corner(-x0 + 10.0, 355.0),
    ];
    let hood_r = {
        // gespiegelt beginnt die Kontur am Scheitel; auf den Halsausschnitt drehen
        let mut m = mirror_outline(&hood_l);
        m.rotate_left(2);
        m
    };
    let mut hl = piece(
        "hoodL",
        "Kapuze links",
        hood_l,
        PlacementSlot::Back,
        [0.0, 45.0],
        [-320.0, 760.0],
    );
    let mut hr = piece(
        "hoodR",
        "Kapuze rechts",
        hood_r,
        PlacementSlot::Back,
        [0.0, 45.0],
        [320.0, 760.0],
    );
    for h in [&mut hl, &mut hr] {
        h.placement.distance = -90.0;
    }
    // Kängurutasche in Koordinaten des Vorderteils
    let pocket_outline = vec![
        Op::corner(-190.0, 90.0),
        Op::corner(190.0, 90.0),
        Op::corner(190.0, 120.0),
        Op::corner(130.0, 300.0).with_in([20.0, -70.0]),
        Op::corner(-130.0, 300.0),
        Op::corner(-190.0, 120.0).with_out([20.0, 70.0]),
    ];
    let mut pocket = piece(
        "pocket",
        "Kängurutasche",
        pocket_outline,
        PlacementSlot::Front,
        [0.0, -600.0],
        [-320.0, -380.0],
    );
    pocket.placement.distance = 6.0;
    pocket.layer = 1;
    let mut tacks = Vec::new();
    let mut tack = |x: f64, y: f64| {
        let id = format!("tasche{}", tacks.len() + 1);
        tacks.push(crate::trims::Tack::new(
            &id,
            "pocket",
            [x, y],
            "front",
            [x, y],
        ));
    };
    for k in 0..=8 {
        tack(-180.0 + 45.0 * k as f64, 95.0);
    }
    for k in 0..=5 {
        tack(-120.0 + 48.0 * k as f64, 295.0);
    }
    for x in [-185.0, 185.0] {
        tack(x, 115.0);
    }
    p.trims.tacks.extend(tacks);
    p.pieces.extend([hl, hr, pocket]);
    let part = |id: &str, edge: usize, from: f64, to: f64| SeamSide {
        piece_id: id.into(),
        edge,
        from,
        to,
    };
    p.seams.extend([
        seam("hood-cb", ("hoodL", 1), ("hoodR", 3)),
        seam("hood-top", ("hoodL", 2), ("hoodR", 2)),
        // linke Hälfte von vorn nach hinten: Vorderteil Kante 4 rückwärts, Rücken Kante 5 rückwärts
        Seam {
            id: "hood-neck-l".into(),
            a: vec![SeamSide::whole("hoodL", 0)],
            b: vec![part("front", 4, 1.0, 0.0), part("back", 5, 1.0, 0.0)],
            direction: SeamDirection::Same,
        },
        // rechte Hälfte von hinten nach vorn: Rücken Kante 4 rückwärts, Vorderteil Kante 5 rückwärts
        Seam {
            id: "hood-neck-r".into(),
            a: vec![SeamSide::whole("hoodR", 0)],
            b: vec![part("back", 4, 1.0, 0.0), part("front", 5, 1.0, 0.0)],
            direction: SeamDirection::Same,
        },
    ]);
    for pc in &mut p.pieces {
        pc.fabric_id = "french-terry".into();
    }
    p
}

/// Lange Hose aus Denim mit vier Teilen (je Bein Vorder- und Hinterhose), Größe 38:
/// Bundweite 80 cm, Hüftweite 96 cm, Saumweite 36 cm, Schrittlänge 68 cm, Leibhöhe 28 cm. Der Bund
/// zieht mit einem Gummizug leicht zusammen.
///
/// Kanten der linken Vorderhose: 0 Saum, 1 Seitennaht unten, 2 Seitennaht oben,
/// 3 Bund, 4 vordere Mitte, 5 Schrittrundung, 6 Innennaht. Linke Hinterhose:
/// 0 Saum, 1 Innennaht, 2 Schrittrundung, 3 hintere Mitte, 4 Bund, 5 Seitennaht
/// oben, 6 Seitennaht unten. Die rechten Teile sind gespiegelt und so gedreht, dass
/// Kante 0 der Saum ist; Kante `k` links entspricht dort Kante `(7 - k) mod 7`.
pub fn trousers_project() -> Project {
    let front_l = vec![
        Op::corner(-80.0, 40.0),
        Op::corner(90.0, 40.0),
        Op::corner(125.0, 820.0).with_in([0.0, -300.0]),
        Op::corner(105.0, 1000.0).with_in([12.0, -80.0]),
        Op::corner(-85.0, 995.0),
        Op::corner(-95.0, 800.0).with_out([0.0, -45.0]),
        Op::corner(-140.0, 720.0).with_in([28.0, 8.0]),
    ];
    let back_l = vec![
        Op::corner(-100.0, 40.0),
        Op::corner(90.0, 40.0),
        Op::corner(230.0, 720.0),
        Op::corner(120.0, 830.0).with_in([20.0, -55.0]),
        Op::corner(100.0, 1025.0),
        Op::corner(-110.0, 1000.0),
        Op::corner(-140.0, 820.0).with_in([-12.0, 80.0]),
        // Seitennaht unten läuft vom Hüftpunkt gerade zum Saum
    ];
    let mirrored = |o: &[OutlinePoint]| {
        let mut m = mirror_outline(o);
        m.rotate_left(5);
        m
    };
    // Schritt etwas unter der Körperhöhe des Schritts, Bund an der Taille
    let offset = [0.0, -837.0];
    let mut pieces = vec![
        piece(
            "frontL",
            "Vorderhose links",
            front_l.clone(),
            PlacementSlot::LegLeftFront,
            offset,
            [-260.0, 0.0],
        ),
        piece(
            "backL",
            "Hinterhose links",
            back_l.clone(),
            PlacementSlot::LegLeftBack,
            offset,
            [-700.0, 0.0],
        ),
        piece(
            "frontR",
            "Vorderhose rechts",
            mirrored(&front_l),
            PlacementSlot::LegRightFront,
            offset,
            [260.0, 0.0],
        ),
        piece(
            "backR",
            "Hinterhose rechts",
            mirrored(&back_l),
            PlacementSlot::LegRightBack,
            offset,
            [700.0, 0.0],
        ),
    ];
    for (id, edge) in [("frontL", 3), ("frontR", 4), ("backL", 4), ("backR", 3)] {
        let pc = pieces.iter_mut().find(|p| p.id == id).expect("Teil");
        pc.elastics.push(hem_elastic("bund", edge, 0.93, 15.0));
    }
    for pc in &mut pieces {
        pc.fabric_id = "denim".into();
    }
    let seams = vec![
        seam("innen-l", ("frontL", 6), ("backL", 1)),
        seam("seite-unten-l", ("frontL", 1), ("backL", 6)),
        seam("seite-oben-l", ("frontL", 2), ("backL", 5)),
        seam("innen-r", ("frontR", 1), ("backR", 6)),
        seam("seite-unten-r", ("frontR", 6), ("backR", 1)),
        seam("seite-oben-r", ("frontR", 5), ("backR", 2)),
        seam("vorn-mitte", ("frontL", 4), ("frontR", 3)),
        seam("vorn-schritt", ("frontL", 5), ("frontR", 2)),
        seam("hinten-mitte", ("backL", 3), ("backR", 4)),
        seam("hinten-schritt", ("backL", 2), ("backR", 5)),
    ];
    Project {
        name: "Hose".into(),
        pieces,
        seams,
        grading: None,
        ..tshirt_project()
    }
}
