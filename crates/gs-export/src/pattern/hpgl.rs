//! HP-GL (`.plt`) für Schnittplotter: ausgeben und einlesen.
//!
//! Einheiten: 40 Plottereinheiten je Millimeter. Ausgegeben werden Schnittkante,
//! Nählinie, Innenlinien, Knipse, Fadenlauf und Beschriftung (LB). Beim Einlesen
//! werden die Linien zu Teilen gruppiert: äußerste geschlossene Linie =
//! Schnittkante, eine ähnlich große darin = Nählinie, der Rest Innenlinien.

use super::PatternSheet;
use gs_model::geometry::{P2, point_in_polygon, signed_area};
use std::fmt::Write as _;

const PER_MM: f64 = 40.0;

fn xy(p: P2) -> String {
    format!(
        "{},{}",
        (p[0] * PER_MM).round() as i64,
        (p[1] * PER_MM).round() as i64
    )
}

fn line(o: &mut String, pts: &[P2], closed: bool) {
    if pts.len() < 2 {
        return;
    }
    let _ = write!(o, "PU{};PD", xy(pts[0]));
    let mut all: Vec<String> = pts[1..].iter().map(|p| xy(*p)).collect();
    if closed && pts[0] != pts[pts.len() - 1] {
        all.push(xy(pts[0]));
    }
    o.push_str(&all.join(","));
    o.push_str(";\n");
}

/// Schnitt als HP-GL. Stift 1 Schnittkante, 2 Nählinie, 3 Innenlinien und Zeichen.
pub fn write_hpgl(sheet: &PatternSheet) -> String {
    let mut o = String::from("IN;DF;\n");
    for pc in &sheet.pieces {
        for s in &pc.sizes {
            o.push_str("SP1;\n");
            line(&mut o, &s.cut, true);
            if !s.sew.is_empty() {
                o.push_str("SP2;\n");
                line(&mut o, &s.sew, true);
            }
            o.push_str("SP3;\n");
            for l in &s.internal_lines {
                line(&mut o, l, false);
            }
            for (sh, _) in &s.shapes {
                line(&mut o, sh, true);
            }
            for n in &s.notches {
                line(&mut o, &[n.at, n.to], false);
            }
        }
        line(&mut o, &pc.grain, false);
        let _ = writeln!(o, "PU{};SI0.25,0.35;LB{}\u{3};", xy(pc.label), pc.name);
    }
    o.push_str("PU0,0;SP0;\n");
    o
}

/// Linien und Texte einer HP-GL-Datei (mm).
fn parse(text: &str) -> (Vec<Vec<P2>>, Vec<(P2, String)>) {
    let mut lines: Vec<Vec<P2>> = Vec::new();
    let mut labels = Vec::new();
    let mut cur: Vec<P2> = Vec::new();
    let mut pos: P2 = [0.0, 0.0];
    let mut absolute = true;
    let mut pen_down = false;
    let b: Vec<char> = text.chars().collect();
    let mut i = 0;
    let flush = |cur: &mut Vec<P2>, lines: &mut Vec<Vec<P2>>| {
        if cur.len() >= 2 {
            lines.push(std::mem::take(cur));
        } else {
            cur.clear();
        }
    };
    while i < b.len() {
        if !b[i].is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        if i + 1 >= b.len() {
            break;
        }
        let cmd: String = b[i..i + 2].iter().collect::<String>().to_ascii_uppercase();
        i += 2;
        if cmd == "LB" {
            let start = i;
            while i < b.len() && b[i] != '\u{3}' {
                i += 1;
            }
            labels.push((pos, b[start..i].iter().collect()));
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && !b[i].is_ascii_alphabetic() && b[i] != ';' {
            i += 1;
        }
        let args: Vec<f64> = b[start..i]
            .iter()
            .collect::<String>()
            .split([',', ' '])
            .filter_map(|w| w.trim().parse().ok())
            .collect();
        match cmd.as_str() {
            "PA" => absolute = true,
            "PR" => absolute = false,
            "PU" => {
                pen_down = false;
                flush(&mut cur, &mut lines);
            }
            "PD" => {
                if !pen_down {
                    cur = vec![pos];
                }
                pen_down = true;
            }
            "IN" => {
                absolute = true;
                pen_down = false;
                flush(&mut cur, &mut lines);
            }
            _ => continue,
        }
        for c in args.chunks_exact(2) {
            let p = [c[0] / PER_MM, c[1] / PER_MM];
            pos = if absolute {
                p
            } else {
                [pos[0] + p[0], pos[1] + p[1]]
            };
            if pen_down {
                cur.push(pos);
            }
        }
        if cmd == "PU" {
            cur.clear();
        }
    }
    flush(&mut cur, &mut lines);
    // Linien, die dort weitergehen, wo die vorige endete, zusammenfügen
    let mut joined: Vec<Vec<P2>> = Vec::new();
    for l in lines {
        if let Some(last) = joined.last_mut() {
            let e = last[last.len() - 1];
            let closed = gs_model::geometry::dist(last[0], e) < 0.05;
            if !closed && gs_model::geometry::dist(e, l[0]) < 0.05 {
                last.extend_from_slice(&l[1..]);
                continue;
            }
        }
        joined.push(l);
    }
    (joined, labels)
}

/// Wandelt HP-GL in eine DXF-Zeichnung mit AAMA-Ebenen, die dann wie jede
/// Schnitt-DXF eingelesen wird.
pub fn hpgl_to_dxf(text: &str) -> Result<Vec<u8>, String> {
    let (lines, labels) = parse(text);
    lines_to_dxf(&lines, &labels, false)
}

/// Linien (mm) zu einer DXF mit AAMA-Ebenen: äußerste geschlossene Linie =
/// Schnittkante (1), eine knapp darin umlaufende = Nählinie (14), sonst
/// Innenlinie (8). Texte werden Teilbezeichnungen.
/// Linien und Schleifen unter dieser Größe (mm) sind Schrift, keine Teile.
const SMALL: f64 = 15.0;

pub(crate) fn lines_to_dxf(
    lines: &[Vec<P2>],
    labels: &[(P2, String)],
    dedupe: bool,
) -> Result<Vec<u8>, String> {
    use gs_model::geometry::{bounds, dist, dist_to_polygon};
    let closed = |l: &Vec<P2>| l.len() > 3 && dist(l[0], l[l.len() - 1]) < 0.5;
    let area = |l: &Vec<P2>| signed_area(l).abs();
    let bb = |l: &Vec<P2>| {
        let b = bounds(l);
        [b.min_x, b.min_y, b.max_x, b.max_y]
    };
    let size = |l: &Vec<P2>| {
        let b = bb(l);
        (b[2] - b[0]).max(b[3] - b[1])
    };
    // weggelassen: doppelte Linien, Schrift (kleine Striche und Schleifen),
    // Blattrahmen
    let mut skip = vec![false; lines.len()];
    let mut loops: Vec<usize> = (0..lines.len())
        .filter(|&k| closed(&lines[k]) && size(&lines[k]) >= SMALL)
        .collect();
    if loops.is_empty() {
        return Err("Keine geschlossenen Linien in der Plotterdatei".into());
    }
    loops.sort_by(|&a, &b| area(&lines[b]).total_cmp(&area(&lines[a])));
    // Blattrahmen: größtes Rechteck mit einer Ecke im Ursprung
    let k0 = loops[0];
    let r = bb(&lines[k0]);
    let axis = lines[k0]
        .windows(2)
        .all(|w| (w[0][0] - w[1][0]).abs() < 0.01 || (w[0][1] - w[1][1]).abs() < 0.01);
    if loops.len() > 1 && lines[k0].len() <= 5 && axis && r[0].abs() < 0.01 && r[1].abs() < 0.01 {
        skip[k0] = true;
        loops.remove(0);
    }
    // doppelt gezeichnete Linien (Füllung und Kontur) nur einmal; in
    // Plotterdateien können gleiche Teile (linker und rechter Ärmel) genau
    // übereinander liegen und bleiben dann beide
    for (x, &a) in loops.iter().enumerate().filter(|_| dedupe) {
        for &b in &loops[..x] {
            let (ba, bbx) = (bb(&lines[a]), bb(&lines[b]));
            if !skip[b]
                && (0..4).all(|i| (ba[i] - bbx[i]).abs() < 1.0)
                && (area(&lines[a]) - area(&lines[b])).abs() < 1e-2 * area(&lines[b]).max(1.0)
                && lines[a]
                    .iter()
                    .all(|p| dist_to_polygon(*p, &lines[b]) < 1.0)
            {
                skip[a] = true;
                break;
            }
        }
    }
    loops.retain(|&k| !skip[k]);
    // `inner` läuft als Nählinie in fast gleichem Abstand innerhalb von `outer`
    let sew_of = |inner: usize, outer: usize| -> Option<f64> {
        if area(&lines[inner]) <= 0.4 * area(&lines[outer]) {
            return None;
        }
        let d: Vec<f64> = lines[inner]
            .iter()
            .map(|p| {
                let d = dist_to_polygon(*p, &lines[outer]);
                if point_in_polygon(*p, &lines[outer]) {
                    d
                } else {
                    -d
                }
            })
            .collect();
        let lo = d.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = d.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mut sorted = d.clone();
        sorted.sort_by(f64::total_cmp);
        let median = sorted[sorted.len() / 2];
        (lo > -0.5 && hi < 60.0 && median > 1.0).then_some(hi - lo)
    };
    let mut layer = vec!["8"; lines.len()];
    let mut outer: Vec<usize> = Vec::new();
    let mut has_sew = vec![false; lines.len()];
    // Teil, zu dem eine Linie gehört (Index in `outer`)
    let mut owner: Vec<Option<usize>> = vec![None; lines.len()];
    for (x, &k) in loops.iter().enumerate() {
        let c = lines[k][0];
        let containing: Vec<usize> = outer
            .iter()
            .copied()
            .filter(|&o| point_in_polygon(c, &lines[o]) || dist_to_polygon(c, &lines[o]) < 0.5)
            .collect();
        if containing.is_empty() {
            owner[k] = Some(outer.len());
            outer.push(k);
            layer[k] = "1";
            continue;
        }
        // Nählinie des am besten passenden Teils ohne Nählinie
        let best = containing
            .iter()
            .filter(|&&o| !has_sew[o])
            .filter_map(|&o| sew_of(k, o).map(|v| (o, v)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((o, _)) = best {
            has_sew[o] = true;
            layer[k] = "14";
            owner[k] = outer.iter().position(|&x| x == o);
            continue;
        }
        // eigenes Teil, das über einem anderen liegt: hat selbst eine Nählinie
        if loops[x + 1..].iter().any(|&j| sew_of(j, k).is_some()) {
            owner[k] = Some(outer.len());
            outer.push(k);
            layer[k] = "1";
            continue;
        }
        layer[k] = "8";
        // kleinstes umschließende Teil
        owner[k] = containing
            .iter()
            .min_by(|a, b| area(&lines[**a]).total_cmp(&area(&lines[**b])))
            .and_then(|o| outer.iter().position(|x| x == o));
    }
    // offene Linien: Schrift weglassen, Knipse an der Kante behalten
    let smallest_at = |p: P2| {
        outer
            .iter()
            .enumerate()
            .filter(|(_, o)| {
                point_in_polygon(p, &lines[**o]) || dist_to_polygon(p, &lines[**o]) < 1.0
            })
            .min_by(|a, b| area(&lines[*a.1]).total_cmp(&area(&lines[*b.1])))
            .map(|(i, _)| i)
    };
    for (k, l) in lines.iter().enumerate() {
        if closed(l) {
            if size(l) < SMALL {
                skip[k] = true;
            }
            continue;
        }
        if size(l) < SMALL {
            let touches = outer.iter().any(|&o| {
                dist_to_polygon(l[0], &lines[o]) < 1.0
                    || dist_to_polygon(l[l.len() - 1], &lines[o]) < 1.0
            });
            if !touches {
                skip[k] = true;
                continue;
            }
        }
        owner[k] = smallest_at(l[0]).or_else(|| smallest_at(l[l.len() - 1]));
    }
    // je Teil ein Block, damit übereinanderliegende Teile nicht als
    // Größensatz gelesen werden
    let mut d = String::from("0\nSECTION\n2\nBLOCKS\n");
    let mut names = Vec::new();
    for (i, &o) in outer.iter().enumerate() {
        let name = labels
            .iter()
            .filter(|(p, t)| !t.trim().is_empty() && smallest_at(*p) == Some(i))
            .map(|(_, t)| t.trim().to_string())
            .next()
            .unwrap_or_else(|| format!("Teil {}", i + 1));
        let piece = name
            .strip_prefix("Piece Name:")
            .map_or(name.as_str(), str::trim)
            .to_string();
        names.push(piece.clone());
        let _ = write!(d, "0\nBLOCK\n8\n1\n2\n{piece}\n70\n0\n10\n0\n20\n0\n");
        let _ = write!(d, "0\nTEXT\n8\n1\n10\n0\n20\n0\n1\nPiece Name: {piece}\n");
        for (k, l) in lines.iter().enumerate() {
            if skip[k] || owner[k] != Some(i) {
                continue;
            }
            let lay = if k == o {
                "1"
            } else if closed(l) {
                layer[k]
            } else {
                "8"
            };
            let _ = write!(
                d,
                "0\nPOLYLINE\n8\n{lay}\n66\n1\n70\n{}\n",
                if closed(l) { 1 } else { 0 }
            );
            for p in l {
                let _ = write!(d, "0\nVERTEX\n8\n{lay}\n10\n{}\n20\n{}\n", p[0], p[1]);
            }
            d.push_str("0\nSEQEND\n");
        }
        d.push_str("0\nENDBLK\n");
    }
    d.push_str("0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    d.push_str("0\nTEXT\n8\n1\n10\n0\n20\n0\n1\nUnits: METRIC\n");
    for n in &names {
        let _ = write!(d, "0\nINSERT\n8\n1\n2\n{n}\n10\n0\n20\n0\n");
    }
    d.push_str("0\nENDSEC\n0\nEOF\n");
    Ok(d.into_bytes())
}
