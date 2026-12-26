//! Prüfung von Abnutzungsstellen (Distressing) beim Setzen.

use crate::Piece;
use crate::distress::{Distress, DistressKind};
use crate::geometry::{dist_to_polygon, outline_polygon, point_in_polygon};

/// Mindestabstand eines Lochs zur Schnittkante (mm): sonst entstünde ein Netz mit
/// fadendünnem Steg.
const HOLE_MARGIN: f64 = 2.0;

pub(super) fn check_distress(pc: &Piece, d: &Distress) -> Result<(), String> {
    let finite = d.at.iter().chain(&d.size).all(|v| v.is_finite())
        && d.rotation.is_finite()
        && d.amount.is_finite()
        && d.runs.is_finite();
    if !finite {
        return Err("Abnutzung: ungültige Zahl".into());
    }
    if !(0.0..=1.0).contains(&d.amount) {
        return Err("Abnutzung: Stärke 0 bis 100 %".into());
    }
    if d.size.iter().any(|&s| !(0.5..=3000.0).contains(&s)) {
        return Err("Abnutzung: Größe 0,5 bis 3000 mm".into());
    }
    if !(0.0..=2000.0).contains(&d.runs) {
        return Err("Laufmaschen: Länge 0 bis 2000 mm".into());
    }
    let poly = outline_polygon(&pc.outline, 16);
    let inside = point_in_polygon(d.at, &poly);
    let near = dist_to_polygon(d.at, &poly);
    match d.kind {
        DistressKind::Fray => {
            if !inside && near > 0.5 {
                return Err("Die ausgefranste Stelle muss am Rand des Teils liegen".into());
            }
            if near > d.size[0] / 2.0 + d.size[1] {
                return Err("Die ausgefranste Stelle reicht nicht bis an die Schnittkante".into());
            }
        }
        _ if !inside => return Err("Die Abnutzung muss im Teil liegen".into()),
        _ => {}
    }
    if !d.cuts_hole() {
        return Ok(());
    }
    let ring = d.outline(2.0);
    if ring
        .iter()
        .any(|q| !point_in_polygon(*q, &poly) || dist_to_polygon(*q, &poly) < HOLE_MARGIN)
    {
        return Err(format!(
            "Das Loch muss mindestens {HOLE_MARGIN} mm Abstand zur Schnittkante haben"
        ));
    }
    let overlaps = |other: &[[f64; 2]]| {
        ring.iter().any(|q| point_in_polygon(*q, other))
            || other.iter().any(|q| point_in_polygon(*q, &ring))
            || ring
                .iter()
                .any(|q| dist_to_polygon(*q, other) < HOLE_MARGIN)
    };
    for sh in pc.internal_shapes.iter() {
        if overlaps(&outline_polygon(&sh.outline, 16)) {
            return Err("Das Loch überschneidet eine Innenform".into());
        }
    }
    for o in pc
        .distresses
        .iter()
        .filter(|o| o.cuts_hole() && o.id != d.id)
    {
        if overlaps(&o.outline(2.0)) {
            return Err(format!("Das Loch überschneidet das Loch {}", o.id));
        }
    }
    Ok(())
}
