//! Nachzeichnen: eine Fläche eines Teils, die von Kontur, Innenlinien oder einer
//! Innenform begrenzt wird, als eigenes neues Teil anlegen (etwa eine Tasche, die
//! als Linien auf dem Vorderteil eingezeichnet ist). Das Ausgangsteil bleibt.

use super::cut::cut_piece;
use crate::geometry::{
    area, bezier, bounds, dist_to_polygon, edge_control_points, outline_polygon, point_in_polygon,
};
use crate::types::*;

/// Linienenden müssen so nah an der Kontur liegen, um als Begrenzung zu zählen (mm).
const ON_OUTLINE: f64 = 1.0;
/// Abstand des neuen Teils auf dem Zeichenblatt (mm).
const SHEET_GAP: f64 = 50.0;

/// Reicht die Linie mit beiden Enden an die Kontur (oder darüber hinaus)?
fn spans(pc: &Piece, l: &InternalLine) -> bool {
    let poly = outline_polygon(&pc.outline, 32);
    let (a, b) = (l.points[0], l.points[l.points.len() - 1]);
    // auf der Kontur oder darüber hinaus (wird beim Schneiden gekürzt)
    let reaches = |q: Vec2| dist_to_polygon(q, &poly) < ON_OUTLINE || !point_in_polygon(q, &poly);
    l.points.len() >= 2 && reaches(a) && reaches(b)
}

pub(super) fn trace_area(p: &Project, id: &str, at: Vec2, new_id: &str) -> Result<Project, String> {
    let pc = p
        .piece(id)
        .ok_or_else(|| format!("Schnittteil {id} gibt es nicht"))?;
    if p.piece(new_id).is_some() {
        return Err(format!("Schnittteil {new_id} gibt es schon"));
    }
    let poly = outline_polygon(&pc.outline, 16);
    if !point_in_polygon(at, &poly) {
        return Err("Der Punkt liegt nicht im Teil".into());
    }
    for sh in pc.internal_shapes.iter().filter(|s| s.hole) {
        if point_in_polygon(at, &outline_polygon(&sh.outline, 16)) {
            return Err("Der Punkt liegt in einem Loch".into());
        }
    }

    let mut traced = if let Some(sh) = pc
        .internal_shapes
        .iter()
        .find(|s| !s.hole && point_in_polygon(at, &outline_polygon(&s.outline, 16)))
    {
        // Innenform: ihre Kontur wird das neue Teil
        Piece {
            id: new_id.into(),
            outline: sh.outline.clone(),
            internal_lines: Vec::new(),
            internal_shapes: Vec::new(),
            elastics: Vec::new(),
            interfacings: Vec::new(),
            steams: Vec::new(),
            distresses: Vec::new(),
            ..pc.clone()
        }
    } else {
        // Kopie des Teils nacheinander an jeder durchgehenden Innenlinie teilen und
        // jeweils die Seite mit dem Punkt behalten.
        let mut work = Project {
            pieces: vec![Piece {
                id: "spur".into(),
                elastics: Vec::new(),
                interfacings: Vec::new(),
                ..pc.clone()
            }],
            seams: Vec::new(),
            pins: Vec::new(),
            trims: Default::default(),
            design: Default::default(),
            measures: vec![],
            colorways: vec![],
            animation: vec![],
            bom_prices: Default::default(),
            grading: None,
            ..p.clone()
        };
        let mut step = 0;
        loop {
            let cur = &work.pieces[0];
            let Some(line) = cur.internal_lines.iter().find(|l| spans(cur, l)).cloned() else {
                break;
            };
            step += 1;
            let other = format!("rest{step}");
            work = cut_piece(&work, "spur", &line.id, &other, None)?;
            let keep_other = {
                let o = work.piece(&other).unwrap();
                point_in_polygon(at, &outline_polygon(&o.outline, 16))
            };
            if keep_other {
                let mut o = work.piece(&other).unwrap().clone();
                o.id = "spur".into();
                work.pieces = vec![o];
            } else {
                work.pieces.retain(|x| x.id == "spur");
            }
        }
        if step == 0 {
            return Err(
                "Keine Innenlinie reicht von Kontur zu Kontur; nichts zum Nachzeichnen".into(),
            );
        }
        let mut t = work.pieces.remove(0);
        t.id = new_id.into();
        t.steams.clear();
        t.distresses.clear();
        t
    };
    traced.name = format!("{} (nachgezeichnet)", pc.name);
    traced.filling = None;
    // Neben das Ausgangsteil legen (ohne feste Lage legt die Ansicht selbst aus)
    // und außen darüber, wie eine aufgesetzte Tasche.
    traced.sheet = pc.sheet.map(|origin| {
        let b0 = bounds(&outline_polygon(&pc.outline, 16));
        let b1 = bounds(&outline_polygon(&traced.outline, 16));
        [origin[0] + (b0.max_x - b1.min_x) + SHEET_GAP, origin[1]]
    });
    traced.layer = pc.layer + 1;
    let mut next = p.clone();
    let idx = next.piece_index(id).unwrap();
    next.pieces.insert(idx + 1, traced);
    if let Some(rgb) = next.design.color_of(id) {
        next.design.set_color(new_id, Some(rgb));
    }
    Ok(next)
}

/// Endpunkte gelten bis zu diesem Abstand als verbunden (mm).
const JOIN: f64 = 1.0;

/// Linienmodus: gewählte Konturkanten `edges` und Innenlinien `lines` eines Teils werden
/// zu einer geschlossenen Kontur verkettet. Daraus entsteht ein neues Teil (`as_shape`
/// falsch) oder eine Innenform im selben Teil.
pub(super) fn trace_lines(
    p: &Project,
    id: &str,
    edges: &[usize],
    lines: &[String],
    new_id: &str,
    as_shape: bool,
) -> Result<Project, String> {
    let pc = p
        .piece(id)
        .ok_or_else(|| format!("Schnittteil {id} gibt es nicht"))?;
    let n = pc.outline.len();
    let mut segs: Vec<Vec<Vec2>> = Vec::new();
    for &e in edges {
        if e >= n {
            return Err(format!("Kante {e} gibt es nicht"));
        }
        let c = edge_control_points(&pc.outline, e);
        // gerade Kanten nur mit Endpunkten, Kurven abgetastet
        let straight = [c[1], c[2]].iter().all(|q| {
            let (dx, dy) = (c[3][0] - c[0][0], c[3][1] - c[0][1]);
            let len = dx.hypot(dy).max(1e-9);
            ((q[0] - c[0][0]) * dy - (q[1] - c[0][1]) * dx).abs() / len < 0.05
        });
        let steps = if straight { 1 } else { 12 };
        segs.push(
            (0..=steps)
                .map(|k| bezier(&c, k as f64 / steps as f64))
                .collect(),
        );
    }
    for lid in lines {
        let l = pc
            .internal_lines
            .iter()
            .find(|l| &l.id == lid)
            .ok_or_else(|| format!("Innenlinie {lid} gibt es nicht"))?;
        segs.push(l.points.clone());
    }
    if segs.len() < 2 && !segs.iter().any(|s| s.len() >= 3) {
        return Err("Mindestens zwei Linien wählen, die eine Fläche umschließen".into());
    }
    let close = |a: Vec2, b: Vec2| (a[0] - b[0]).hypot(a[1] - b[1]) < JOIN;
    // verketten: jeweils das Stück anhängen, dessen Anfang oder Ende am Kettenende liegt
    let mut chain = segs.remove(0);
    while !segs.is_empty() {
        let end = *chain.last().unwrap();
        let Some(k) = segs
            .iter()
            .position(|s| close(s[0], end) || close(*s.last().unwrap(), end))
        else {
            return Err("Die gewählten Linien hängen nicht aneinander".into());
        };
        let mut s = segs.remove(k);
        if !close(s[0], end) {
            s.reverse();
        }
        chain.extend_from_slice(&s[1..]);
    }
    if !close(chain[0], *chain.last().unwrap()) {
        return Err(
            "Die gewählten Linien umschließen keine Fläche (Kontur nicht geschlossen)".into(),
        );
    }
    chain.pop();
    // doppelte Punkte entfernen
    let mut pts: Vec<Vec2> = Vec::new();
    for q in chain {
        if pts.last().is_none_or(|l| !close(*l, q)) {
            pts.push(q);
        }
    }
    let outline: Vec<OutlinePoint> = pts
        .iter()
        .map(|q| OutlinePoint::corner(q[0], q[1]))
        .collect();
    if outline.len() < 3 || area(&outline).abs() < 1.0 {
        return Err("Die Fläche ist leer".into());
    }
    let mut next = p.clone();
    let idx = next.piece_index(id).unwrap();
    if as_shape {
        if next.pieces[idx]
            .internal_shapes
            .iter()
            .any(|s| s.id == new_id)
        {
            return Err(format!("Innenform {new_id} gibt es schon"));
        }
        next.pieces[idx].internal_shapes.push(InternalShape {
            id: new_id.into(),
            outline,
            hole: false,
        });
        return Ok(next);
    }
    if p.piece(new_id).is_some() {
        return Err(format!("Schnittteil {new_id} gibt es schon"));
    }
    let mut traced = Piece {
        id: new_id.into(),
        name: format!("{} (nachgezeichnet)", pc.name),
        outline,
        internal_lines: Vec::new(),
        internal_shapes: Vec::new(),
        elastics: Vec::new(),
        interfacings: Vec::new(),
        steams: Vec::new(),
        distresses: Vec::new(),
        filling: None,
        uv: None,
        ..pc.clone()
    };
    traced.sheet = pc.sheet.map(|origin| {
        let b0 = bounds(&outline_polygon(&pc.outline, 16));
        let b1 = bounds(&outline_polygon(&traced.outline, 16));
        [origin[0] + (b0.max_x - b1.min_x) + SHEET_GAP, origin[1]]
    });
    traced.layer = pc.layer + 1;
    next.pieces.insert(idx + 1, traced);
    if let Some(rgb) = next.design.color_of(id) {
        next.design.set_color(new_id, Some(rgb));
    }
    Ok(next)
}
