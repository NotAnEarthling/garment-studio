//! Auseinanderschneiden und Spreizen (Slash & Spread): ein Teil wird an einer
//! geraden Linie von Kante zu Kante aufgeschnitten und die eine Seite verschoben
//! (Falten: parallel, zusätzliche Stoffbahn) oder um das Linienende gedreht
//! (Fülle: der Schnitt fächert auf, z. B. vom geraden zum Glockenrock). Das Teil
//! bleibt ein Teil; die Lücke wird mit geraden Kanten geschlossen.

use super::cut::{ensure_vertex, snap_end};
use super::{freeze_handles, map_seam_sides};
use crate::geometry::P2;
use crate::types::*;

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}
fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn scale(a: P2, s: f64) -> P2 {
    [a[0] * s, a[1] * s]
}

/// Bewegung der Seite jenseits der Linie.
#[derive(Clone, Copy)]
enum Motion {
    /// Verschieben um einen Vektor.
    Shift(P2),
    /// Drehen um einen Punkt (Winkel im Bogenmaß).
    Turn(P2, f64),
}

impl Motion {
    fn point(self, q: P2) -> P2 {
        match self {
            Motion::Shift(v) => add(q, v),
            Motion::Turn(c, a) => add(c, self.vector(sub(q, c), a)),
        }
    }
    fn vec(self, v: P2) -> P2 {
        match self {
            Motion::Shift(_) => v,
            Motion::Turn(_, a) => self.vector(v, a),
        }
    }
    fn vector(self, v: P2, a: f64) -> P2 {
        let (s, c) = a.sin_cos();
        [c * v[0] - s * v[1], s * v[0] + c * v[1]]
    }
}

/// Ergebnis eines Spreizschritts: Kanten der Lücke (am Anfang und am Ende der Linie).
struct Gaps {
    at_start: Option<usize>,
    at_end: Option<usize>,
    /// Linienenden auf der Kontur
    start: P2,
    end: P2,
}

/// Schneidet das Teil an der Linie `a`→`b` auf und bewegt alles auf der Seite `n`
/// (Normale) mit `motion`. Gibt die Lückenkanten zurück.
fn spread_once(
    p: &Project,
    id: &str,
    a: P2,
    b: P2,
    n: P2,
    motion: Motion,
) -> Result<(Project, Gaps), String> {
    let pc = p
        .piece(id)
        .ok_or_else(|| format!("Schnittteil {id} gibt es nicht"))?;
    let a = snap_end(&pc.outline, a, b)?;
    let b = snap_end(&pc.outline, b, a)?;
    let mut next = p.clone();
    {
        let idx = next.piece_index(id).unwrap();
        let pc = &mut next.pieces[idx];
        for i in 0..pc.outline.len() {
            freeze_handles(&mut pc.outline, i);
        }
    }
    let (next, _) = ensure_vertex(next, id, a)?;
    let (mut next, _) = ensure_vertex(next, id, b)?;
    let idx = next.piece_index(id).unwrap();
    let o = next.pieces[idx].outline.clone();
    let m = o.len();
    let near =
        |q: P2| (q[0] - a[0]).hypot(q[1] - a[1]) < 0.5 || (q[0] - b[0]).hypot(q[1] - b[1]) < 0.5;
    let beyond = |q: P2| !near(q) && dot(sub(q, a), n) > 0.0;
    let moved = |q: &OutlinePoint| -> OutlinePoint {
        let r = motion.point(q.pos());
        OutlinePoint {
            x: r[0],
            y: r[1],
            handle_in: q.handle_in.map(|h| motion.vec(h)),
            handle_out: q.handle_out.map(|h| motion.vec(h)),
            grade: q.grade,
            ..q.clone()
        }
    };
    let stays = |q: P2| (motion.point(q)[0] - q[0]).hypot(motion.point(q)[1] - q[1]) < 1e-6;

    // Neue Kontur; `edge_from[e]` = neuer Index des Punkts, an dem die alte Kante e beginnt.
    let mut out: Vec<OutlinePoint> = Vec::with_capacity(m + 2);
    let mut edge_from = vec![0usize; m];
    let mut gaps = Gaps {
        at_start: None,
        at_end: None,
        start: a,
        end: b,
    };
    for j in 0..m {
        let q = &o[j];
        let (prev, nxt) = (&o[(j + m - 1) % m], &o[(j + 1) % m]);
        if beyond(q.pos()) {
            edge_from[j] = out.len();
            out.push(moved(q));
            continue;
        }
        if !near(q.pos()) || stays(q.pos()) {
            edge_from[j] = out.len();
            out.push(q.clone());
            continue;
        }
        // Schnittpunkt: verdoppeln, die Lücke dazwischen wird eine gerade Kante
        let gap_is_start = (q.x - a[0]).hypot(q.y - a[1]) < 0.5;
        let mut keep = q.clone();
        let mut copy = moved(q);
        keep.kind = PointKind::Corner;
        copy.kind = PointKind::Corner;
        let gap_index;
        if beyond(nxt.pos()) {
            // diesseits → jenseits: erst das Original, dann die Kopie
            keep.handle_out = None;
            copy.handle_in = None;
            gap_index = out.len();
            out.push(keep);
            edge_from[j] = out.len();
            out.push(copy);
        } else if beyond(prev.pos()) {
            copy.handle_out = None;
            keep.handle_in = None;
            gap_index = out.len();
            out.push(copy);
            edge_from[j] = out.len();
            out.push(keep);
        } else {
            return Err("Die Linie trennt das Teil nicht in zwei Seiten".into());
        }
        if gap_is_start {
            gaps.at_start = Some(gap_index);
        } else {
            gaps.at_end = Some(gap_index);
        }
    }
    map_seam_sides(&mut next, id, |s| {
        Some(SeamSide {
            edge: edge_from[s.edge],
            ..s.clone()
        })
    });
    let pc = &mut next.pieces[idx];
    pc.outline = out;
    let mv = |q: P2| if beyond(q) { motion.point(q) } else { q };
    for l in &mut pc.internal_lines {
        for q in &mut l.points {
            *q = mv(*q);
        }
    }
    for sh in &mut pc.internal_shapes {
        if beyond(sh.outline[0].pos()) {
            for q in &mut sh.outline {
                *q = moved(q);
            }
        }
    }
    for st in &mut pc.steams {
        st.at = mv(st.at);
    }
    for d in &mut pc.distresses {
        d.at = mv(d.at);
    }
    for pin in next.pins.iter_mut().filter(|x| x.piece_id == id) {
        pin.at = mv(pin.at);
    }
    next.trims.map_points(id, mv);
    for pr in next.design.prints.iter_mut().filter(|x| x.piece_id == id) {
        pr.center = mv(pr.center);
    }
    Ok((next, gaps))
}

/// Einheitsrichtung und Normale (zur gewählten Seite) der Linie.
fn frame(a: P2, b: P2, left: bool) -> Result<(P2, P2), String> {
    let d = sub(b, a);
    let len = d[0].hypot(d[1]);
    if len < 1.0 {
        return Err("Die Linie ist zu kurz".into());
    }
    let d = scale(d, 1.0 / len);
    let n = if left { [-d[1], d[0]] } else { [d[1], -d[0]] };
    Ok((d, n))
}

#[allow(clippy::too_many_arguments)]
/// Anzahl, Tiefe, Abstand und Art der Falten.
pub(super) struct PleatShape {
    pub count: u32,
    pub depth: f64,
    pub spacing: f64,
    pub tack_start: bool,
    pub boxed: bool,
}

pub(super) fn add_pleats(
    p: &Project,
    id: &str,
    start: P2,
    end: P2,
    left: bool,
    shape: PleatShape,
) -> Result<Project, String> {
    let PleatShape {
        count,
        depth,
        spacing,
        tack_start,
        boxed,
    } = shape;
    if !(1..=60).contains(&count) {
        return Err("Anzahl der Falten: 1 bis 60".into());
    }
    if !(depth.is_finite() && depth >= 2.0) {
        return Err("Faltentiefe mindestens 2 mm".into());
    }
    if !(spacing.is_finite() && spacing >= 0.0) {
        return Err("Faltenabstand darf nicht negativ sein".into());
    }
    let (_, n) = frame(start, end, left)?;
    let w = if boxed { 4.0 * depth } else { 2.0 * depth };
    // Brüche ab der Lückenkante: Messerfalte innen bei d (sichtbar), außen bei 2d;
    // Kellerfalte: sichtbare Brüche an beiden Lückenkanten (stoßen beim Legen in der
    // Mitte aneinander), verdeckte bei d und 3d (Unterlage)
    let folds: Vec<(f64, f64)> = if boxed {
        vec![(0.0, 360.0), (depth, 0.0), (3.0 * depth, 0.0), (w, 360.0)]
    } else {
        vec![(depth, 360.0), (w, 0.0)]
    };
    let mut next = p.clone();
    let mut pos = 0.0; // Lage der aktuellen Falte (aktuelle Koordinaten) längs n
    for _ in 0..count {
        let off = scale(n, pos);
        let (a, b) = (add(start, off), add(end, off));
        let (q, gaps) = spread_once(&next, id, a, b, n, Motion::Shift(scale(n, w)))?;
        next = q;
        let idx = next.piece_index(id).unwrap();
        for &(o, angle) in &folds {
            let line = InternalLine {
                id: next.fresh_id("falte"),
                points: vec![add(gaps.start, scale(n, o)), add(gaps.end, scale(n, o))],
                fold_angle: angle,
            };
            next.pieces[idx].internal_lines.push(line);
        }
        if tack_start && let Some(g) = gaps.at_start {
            // Falte oben zuheften: die Lückenkante wird auf sich selbst gefaltet
            let sid = next.fresh_id("faltennaht");
            let half = |from: f64, to: f64| SeamSide {
                piece_id: id.into(),
                edge: g,
                from,
                to,
            };
            next.seams.push(Seam {
                id: sid,
                a: vec![half(0.0, 0.5)],
                b: vec![half(0.5, 1.0)],
                direction: SeamDirection::Opposite,
            });
        }
        pos += w + spacing;
    }
    Ok(next)
}

/// Fächert das Teil an der Linie `start`→`end` auf: am Anfang öffnet sich eine
/// Lücke von `amount` mm, das Ende bleibt als Drehpunkt liegen.
pub(super) fn spread_fan(
    p: &Project,
    id: &str,
    start: P2,
    end: P2,
    left: bool,
    amount: f64,
) -> Result<Project, String> {
    if !(amount.is_finite() && amount > 0.0) {
        return Err("Die Öffnung muss größer als 0 sein".into());
    }
    let pc = p
        .piece(id)
        .ok_or_else(|| format!("Schnittteil {id} gibt es nicht"))?;
    let a = snap_end(&pc.outline, start, end)?;
    let b = snap_end(&pc.outline, end, start)?;
    let (_, n) = frame(a, b, left)?;
    let r = (a[0] - b[0]).hypot(a[1] - b[1]);
    if amount >= 2.0 * r {
        return Err("Die Öffnung ist größer als die Linie lang".into());
    }
    let angle = 2.0 * (amount / (2.0 * r)).asin();
    // Drehsinn so, dass sich der Linienanfang zur Seite n hin bewegt
    let turn = |s: f64| Motion::Turn(b, s * angle).point(a);
    let sign = if dot(sub(turn(1.0), a), n) > 0.0 {
        1.0
    } else {
        -1.0
    };
    let (next, _) = spread_once(p, id, a, b, n, Motion::Turn(b, sign * angle))?;
    Ok(next)
}
