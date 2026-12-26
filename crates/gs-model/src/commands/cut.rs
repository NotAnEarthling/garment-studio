//! Schneiden (und Nähen) an einer Innenlinie: das Teil wird entlang der Linie in
//! zwei Teile zerlegt; auf Wunsch verbindet eine neue Naht die Schnittkanten,
//! sodass das Kleidungsstück unverändert zusammenhält.

use super::{Command, freeze_handles, map_seam_sides};
use crate::geometry::{
    P2, dist_to_polygon, edge_table, nearest_edge, outline_polygon, point_in_polygon,
};
use crate::types::*;

/// Wie weit eine Linie höchstens bis zur Kontur verlängert wird (mm).
const MAX_EXTEND: f64 = 50.0;
/// Toleranz für „liegt auf der Kontur“ (mm).
const ON_EDGE: f64 = 0.5;

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// Schnitt der Geraden `o + t·d` mit der Strecke `a`–`b`: Parameter `t`.
fn ray_segment(o: P2, d: P2, a: P2, b: P2) -> Option<f64> {
    let e = sub(b, a);
    let den = cross(d, e);
    if den.abs() < 1e-12 {
        return None;
    }
    let ao = sub(a, o);
    let t = cross(ao, e) / den;
    let u = cross(ao, d) / den;
    (-1e-9..=1.0 + 1e-9).contains(&u).then_some(t)
}

/// Schneiden sich die Strecken `a`–`b` und `c`–`d` (ohne bloßes Berühren an den Enden)?
fn segments_cross(a: P2, b: P2, c: P2, d: P2) -> bool {
    let d1 = cross(sub(b, a), sub(c, a));
    let d2 = cross(sub(b, a), sub(d, a));
    let d3 = cross(sub(d, c), sub(a, c));
    let d4 = cross(sub(d, c), sub(b, c));
    d1 * d2 < 0.0 && d3 * d4 < 0.0
}

/// Punkt auf der Kontur, an dem das Linienende `end` (von `inner` kommend) die Kontur
/// trifft: das Endstück wird bis zur Kontur verlängert oder auf sie gekürzt.
pub(super) fn snap_end(outline: &[OutlinePoint], end: P2, inner: P2) -> Result<P2, String> {
    let d = sub(end, inner);
    let len = d[0].hypot(d[1]);
    if len < 1e-9 {
        return Err("Die Linie hat ein Stück ohne Länge".into());
    }
    let d = [d[0] / len, d[1] / len];
    // Parameter t ab `end`: negativ = Linie ragt über die Kontur hinaus
    let mut best: Option<f64> = None;
    for i in 0..outline.len() {
        let t = edge_table(outline, i, 48);
        for w in t.points.windows(2) {
            if let Some(s) = ray_segment(end, d, w[0], w[1])
                && s >= -len + 1e-6
                && s <= MAX_EXTEND
                && best.is_none_or(|b| s.abs() < b.abs())
            {
                best = Some(s);
            }
        }
    }
    let s = best.ok_or("Die Linie muss bis an die Kontur reichen (höchstens 5 cm davor)")?;
    Ok([end[0] + s * d[0], end[1] + s * d[1]])
}

/// Sorgt für einen Konturpunkt bei `at` und gibt seinen Index zurück.
pub(super) fn ensure_vertex(p: Project, id: &str, at: P2) -> Result<(Project, usize), String> {
    let pc = p.piece(id).unwrap();
    if let Some(i) = pc
        .outline
        .iter()
        .position(|q| (q.x - at[0]).hypot(q.y - at[1]) < ON_EDGE)
    {
        return Ok((p, i));
    }
    let hit = nearest_edge(&pc.outline, at);
    // Nahtabschnitte, die über den neuen Punkt laufen, vorher dort teilen: sonst
    // bliebe beim Einfügen nur die größere Hälfte erhalten.
    let mut p = p;
    let f = hit.fraction.clamp(0.001, 0.999);
    let split = |side: &[SeamSide]| -> Vec<SeamSide> {
        side.iter()
            .flat_map(|s| {
                let (lo, hi) = (s.from.min(s.to), s.from.max(s.to));
                if s.piece_id != id || s.edge != hit.edge || !(lo + 1e-3 < f && f < hi - 1e-3) {
                    return vec![s.clone()];
                }
                let first = SeamSide {
                    from: s.from,
                    to: f,
                    ..s.clone()
                };
                let second = SeamSide {
                    from: f,
                    to: s.to,
                    ..s.clone()
                };
                vec![first, second]
            })
            .collect()
    };
    for seam in &mut p.seams {
        seam.a = split(&seam.a);
        seam.b = split(&seam.b);
    }
    let next = Command::InsertPoint {
        id: id.into(),
        edge: hit.edge,
        x: at[0],
        y: at[1],
        fraction: hit.fraction,
    }
    .apply(&p)?;
    Ok((next, hit.edge + 1))
}

/// Liegt der Punkt in `poly` (Polygon der Kontur), Rand eingeschlossen?
fn inside(poly: &[P2], q: P2) -> bool {
    point_in_polygon(q, poly) || dist_to_polygon(q, poly) < ON_EDGE
}

pub(super) fn cut_piece(
    p: &Project,
    id: &str,
    line_id: &str,
    new_id: &str,
    seam_id: Option<&str>,
) -> Result<Project, String> {
    let pc = p
        .piece(id)
        .ok_or_else(|| format!("Schnittteil {id} gibt es nicht"))?;
    if p.piece(new_id).is_some() {
        return Err(format!("Schnittteil {new_id} gibt es schon"));
    }
    if let Some(s) = seam_id
        && p.seams.iter().any(|x| x.id == s)
    {
        return Err(format!("Naht {s} gibt es schon"));
    }
    let line = pc
        .internal_lines
        .iter()
        .find(|l| l.id == line_id)
        .ok_or_else(|| format!("Innenlinie {line_id} gibt es nicht"))?;
    let k = line.points.len();
    if k < 2 {
        return Err("Die Linie braucht mindestens zwei Punkte".into());
    }
    let mut pts: Vec<P2> = line.points.clone();
    pts[0] = snap_end(&pc.outline, pts[0], pts[1])?;
    pts[k - 1] = snap_end(&pc.outline, pts[k - 1], pts[k - 2])?;
    if (pts[0][0] - pts[k - 1][0]).hypot(pts[0][1] - pts[k - 1][1]) < 1.0 {
        return Err("Anfang und Ende der Linie fallen zusammen".into());
    }

    // Die Linie muss innen verlaufen und darf Löcher und Innenformen nicht berühren.
    let poly = outline_polygon(&pc.outline, 16);
    for w in pts.windows(2) {
        let m = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
        if !point_in_polygon(m, &poly) {
            return Err("Die Linie verläuft außerhalb des Teils".into());
        }
    }
    for q in &pts[1..k - 1] {
        if !point_in_polygon(*q, &poly) || dist_to_polygon(*q, &poly) < ON_EDGE {
            return Err("Die Linie berührt die Kontur nicht nur an ihren Enden".into());
        }
    }
    // Schnittpunkte mit der Kontur dürfen nur an den beiden Enden liegen.
    let n = poly.len();
    let ends = [pts[0], pts[k - 1]];
    for w in pts.windows(2) {
        let d = sub(w[1], w[0]);
        for e in 0..n {
            let (a, b) = (poly[e], poly[(e + 1) % n]);
            if !segments_cross(w[0], w[1], a, b) {
                continue;
            }
            let Some(t) = ray_segment(w[0], d, a, b) else {
                continue;
            };
            let x = [w[0][0] + t * d[0], w[0][1] + t * d[1]];
            if ends.iter().all(|q| (q[0] - x[0]).hypot(q[1] - x[1]) > 2.0) {
                return Err("Die Linie kreuzt die Kontur".into());
            }
        }
    }
    for sh in &pc.internal_shapes {
        let sp = outline_polygon(&sh.outline, 16);
        let touches = pts.windows(2).any(|w| {
            (0..sp.len()).any(|e| segments_cross(w[0], w[1], sp[e], sp[(e + 1) % sp.len()]))
        }) || pts.iter().any(|q| inside(&sp, *q));
        if touches {
            return Err(
                "Die Linie berührt ein Loch oder eine Innenform; so lässt sich das Teil nicht teilen"
                    .into(),
            );
        }
    }

    // Konturpunkte an beiden Enden, Kurven der übrigen Punkte festhalten
    let mut next = p.clone();
    {
        let idx = next.piece_index(id).unwrap();
        let pc = &mut next.pieces[idx];
        for i in 0..pc.outline.len() {
            freeze_handles(&mut pc.outline, i);
        }
    }
    let (next, _) = ensure_vertex(next, id, pts[0])?;
    let (mut next, _) = ensure_vertex(next, id, pts[k - 1])?;
    // Indizes erst nach beiden Einfügungen bestimmen (die zweite kann die erste verschieben)
    let find = |o: &[OutlinePoint], q: P2| {
        o.iter()
            .position(|x| (x.x - q[0]).hypot(x.y - q[1]) < ON_EDGE)
            .ok_or("Linienende liegt nicht auf der Kontur")
    };
    let i = find(&next.piece(id).unwrap().outline, pts[0])?;
    let j = find(&next.piece(id).unwrap().outline, pts[k - 1])?;
    let pc = next.piece(id).unwrap().clone();
    let o = &pc.outline;
    let n = o.len();
    if i == j {
        return Err("Anfang und Ende der Linie fallen zusammen".into());
    }
    let inner: Vec<P2> = pts[1..k - 1].to_vec();
    let corner_at = |q: P2| OutlinePoint::corner(q[0], q[1]);

    // Teil 1: Kontur von i bis j, dann die Linie rückwärts zurück zu i
    let c1 = (j + n - i) % n + 1;
    let mut out1: Vec<OutlinePoint> = (0..c1).map(|s| o[(i + s) % n].clone()).collect();
    out1.extend(inner.iter().rev().map(|q| corner_at(*q)));
    // Teil 2: Kontur von j bis i, dann die Linie vorwärts zurück zu j
    let c2 = (i + n - j) % n + 1;
    let mut out2: Vec<OutlinePoint> = (0..c2).map(|s| o[(j + s) % n].clone()).collect();
    out2.extend(inner.iter().map(|q| corner_at(*q)));
    for (out, c) in [(&mut out1, c1), (&mut out2, c2)] {
        let (first, last) = (0, c - 1);
        out[first].handle_in = None;
        out[first].kind = PointKind::Corner;
        out[last].handle_out = None;
        out[last].kind = PointKind::Corner;
        out[last].allowance = None;
        if out.len() < 3 {
            return Err("Ein Teil hätte nach dem Schnitt keine Fläche".into());
        }
    }
    let poly2 = outline_polygon(&out2, 16);
    let in2 = |q: P2| point_in_polygon(q, &poly2);

    // Nähte, Steppnähte und Reißverschlüsse an Kanten wandern mit
    let mut elastics = Vec::new();
    let mut interfacings = Vec::new();
    {
        let idx = next.piece_index(id).unwrap();
        let pcm = &mut next.pieces[idx];
        std::mem::swap(&mut elastics, &mut pcm.elastics);
        std::mem::swap(&mut interfacings, &mut pcm.interfacings);
    }
    let map_edge = |e: usize| -> (bool, usize) {
        let r1 = (e + n - i) % n;
        if r1 < c1 - 1 {
            (false, r1)
        } else {
            (true, (e + n - j) % n)
        }
    };
    map_seam_sides(&mut next, id, |s| {
        let (second, edge) = map_edge(s.edge);
        Some(SeamSide {
            piece_id: if second { new_id.into() } else { id.into() },
            edge,
            ..s.clone()
        })
    });

    let mut p1 = pc.clone();
    p1.outline = out1;
    p1.internal_lines.retain(|l| l.id != line_id);
    let mut p2 = Piece {
        id: new_id.into(),
        name: format!("{} 2", pc.name),
        outline: out2,
        internal_lines: Vec::new(),
        internal_shapes: Vec::new(),
        elastics: Vec::new(),
        interfacings: Vec::new(),
        steams: Vec::new(),
        distresses: Vec::new(),
        ..p1.clone()
    };
    for st in std::mem::take(&mut p1.steams) {
        if in2(st.at) { &mut p2 } else { &mut p1 }.steams.push(st);
    }
    for d in std::mem::take(&mut p1.distresses) {
        if in2(d.at) { &mut p2 } else { &mut p1 }.distresses.push(d);
    }
    let (lines, shapes): (Vec<_>, Vec<_>) = (
        std::mem::take(&mut p1.internal_lines),
        std::mem::take(&mut p1.internal_shapes),
    );
    for l in lines {
        // Mitte des mittleren Stücks: Endpunkte können genau auf dem Schnitt liegen
        let h = (l.points.len().max(2) - 1) / 2;
        let (u, v) = (l.points[h], l.points[(h + 1).min(l.points.len() - 1)]);
        let m = [(u[0] + v[0]) / 2.0, (u[1] + v[1]) / 2.0];
        if in2(m) { &mut p2 } else { &mut p1 }
            .internal_lines
            .push(l);
    }
    for sh in shapes {
        if in2(sh.outline[0].pos()) {
            p2.internal_shapes.push(sh);
        } else {
            p1.internal_shapes.push(sh);
        }
    }
    for mut el in elastics {
        let to2 = match &mut el.along {
            Along::Edge { edge, .. } => {
                let (second, e) = map_edge(*edge);
                *edge = e;
                second
            }
            Along::Line { line_id: l } => p2.internal_lines.iter().any(|x| &x.id == l),
        };
        if to2 { &mut p2 } else { &mut p1 }.elastics.push(el);
    }
    for mut it in interfacings {
        match &mut it.area {
            InterfacingArea::Piece => {
                let mut copy = it.clone();
                copy.id = format!("{}-{new_id}", it.id);
                p2.interfacings.push(copy);
                p1.interfacings.push(it);
            }
            InterfacingArea::Edge { edge, .. } => {
                let (second, e) = map_edge(*edge);
                *edge = e;
                if second { &mut p2 } else { &mut p1 }.interfacings.push(it);
            }
            InterfacingArea::Shape { shape_id } => {
                let to2 = p2.internal_shapes.iter().any(|x| &x.id == shape_id);
                if to2 { &mut p2 } else { &mut p1 }.interfacings.push(it);
            }
        }
    }

    // Pins, Knöpfe, Knopflöcher und Druckmotive nach ihrer Lage
    for pin in next.pins.iter_mut().filter(|x| x.piece_id == id) {
        if in2(pin.at) {
            pin.piece_id = new_id.into();
        }
    }
    for b in next.trims.buttons.iter_mut().filter(|x| x.piece_id == id) {
        if in2(b.at) {
            b.piece_id = new_id.into();
        }
    }
    for b in next
        .trims
        .buttonholes
        .iter_mut()
        .filter(|x| x.piece_id == id)
    {
        if in2(b.at) {
            b.piece_id = new_id.into();
        }
    }
    for t in &mut next.trims.tacks {
        if t.a_piece == id && in2(t.a_at) {
            t.a_piece = new_id.into();
        }
        if t.b_piece == id && in2(t.b_at) {
            t.b_piece = new_id.into();
        }
    }
    for h in &mut next.trims.hook_loops {
        let mid = |a: Vec2, b: Vec2| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        if h.hook_piece == id && in2(mid(h.hook_start, h.hook_end)) {
            h.hook_piece = new_id.into();
        }
        if h.loop_piece == id && in2(mid(h.loop_start, h.loop_end)) {
            h.loop_piece = new_id.into();
        }
    }
    for e in next
        .trims
        .lacings
        .iter_mut()
        .flat_map(|l| l.eyelets.iter_mut())
    {
        if e.piece_id == id && in2(e.at) {
            e.piece_id = new_id.into();
        }
    }
    for pr in next.design.prints.iter_mut().filter(|x| x.piece_id == id) {
        if in2(pr.center) {
            pr.piece_id = new_id.into();
        }
    }
    if let Some(rgb) = next.design.color_of(id) {
        next.design.set_color(new_id, Some(rgb));
    }

    let idx = next.piece_index(id).unwrap();
    next.pieces[idx] = p1;
    next.pieces.insert(idx + 1, p2);

    if let Some(seam_id) = seam_id {
        // Teil 1 läuft die Schnittkanten vom Linienende zum Anfang, Teil 2 umgekehrt.
        let segs = k - 1;
        let a = (0..segs).map(|s| SeamSide::whole(id, c1 - 1 + s)).collect();
        let b = (0..segs)
            .map(|s| SeamSide::whole(new_id, c2 - 1 + s))
            .collect();
        next.seams.push(Seam {
            id: seam_id.into(),
            a,
            b,
            direction: SeamDirection::Opposite,
        });
    }
    Ok(next)
}
