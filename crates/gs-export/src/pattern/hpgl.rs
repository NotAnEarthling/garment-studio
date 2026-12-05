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
    lines_to_dxf(&lines, &labels)
}

/// Linien (mm) zu einer DXF mit AAMA-Ebenen: äußerste geschlossene Linie =
/// Schnittkante (1), eine knapp darin umlaufende = Nählinie (14), sonst
/// Innenlinie (8). Texte werden Teilbezeichnungen.
pub(crate) fn lines_to_dxf(lines: &[Vec<P2>], labels: &[(P2, String)]) -> Result<Vec<u8>, String> {
    let closed = |l: &Vec<P2>| l.len() > 3 && gs_model::geometry::dist(l[0], l[l.len() - 1]) < 0.5;
    let area = |l: &Vec<P2>| signed_area(l).abs();
    let mut loops: Vec<usize> = (0..lines.len()).filter(|&k| closed(&lines[k])).collect();
    if loops.is_empty() {
        return Err("Keine geschlossenen Linien in der Plotterdatei".into());
    }
    loops.sort_by(|&a, &b| area(&lines[b]).total_cmp(&area(&lines[a])));
    // doppelt gezeichnete Linien (Füllung und Kontur) nur einmal
    let bb = |l: &Vec<P2>| {
        let b = gs_model::geometry::bounds(l);
        [b.min_x, b.min_y, b.max_x, b.max_y]
    };
    let mut dup = vec![false; lines.len()];
    for (x, &a) in loops.iter().enumerate() {
        for &b in &loops[..x] {
            let (ba, bbx) = (bb(&lines[a]), bb(&lines[b]));
            if !dup[b]
                && (0..4).all(|i| (ba[i] - bbx[i]).abs() < 0.2)
                && (area(&lines[a]) - area(&lines[b])).abs() < 1e-3 * area(&lines[b]).max(1.0)
            {
                dup[a] = true;
                break;
            }
        }
    }
    loops.retain(|&k| !dup[k]);
    let mut layer = vec!["8"; lines.len()];
    let mut outer: Vec<usize> = Vec::new();
    let mut has_sew = vec![false; lines.len()];
    for &k in &loops {
        let c = lines[k][0];
        let inside = outer.iter().copied().find(|&o| {
            point_in_polygon(c, &lines[o])
                || gs_model::geometry::dist_to_polygon(c, &lines[o]) < 0.5
        });
        match inside {
            None => {
                outer.push(k);
                layer[k] = "1";
            }
            // Nählinie: läuft rundum in kurzem Abstand zur Schnittkante
            Some(o)
                if !has_sew[o]
                    && area(&lines[k]) > 0.4 * area(&lines[o])
                    && lines[k]
                        .iter()
                        .all(|p| gs_model::geometry::dist_to_polygon(*p, &lines[o]) < 60.0) =>
            {
                has_sew[o] = true;
                layer[k] = "14";
            }
            Some(_) => layer[k] = "8",
        }
    }
    // als einfache DXF ausgeben
    let mut d = String::from("0\nSECTION\n2\nENTITIES\n");
    d.push_str("0\nTEXT\n8\n1\n10\n0\n20\n0\n1\nUnits: METRIC\n");
    for (k, l) in lines.iter().enumerate() {
        if dup[k] {
            continue;
        }
        let is_closed = closed(l);
        let _ = write!(
            d,
            "0\nPOLYLINE\n8\n{}\n66\n1\n70\n{}\n",
            layer[k],
            if is_closed { 1 } else { 0 }
        );
        for p in l {
            let _ = write!(
                d,
                "0\nVERTEX\n8\n{}\n10\n{}\n20\n{}\n",
                layer[k], p[0], p[1]
            );
        }
        d.push_str("0\nSEQEND\n");
    }
    for (p, t) in labels.iter() {
        let t = t.trim();
        if t.is_empty() {
            continue;
        }
        let text = if t.contains(':') {
            t.to_string()
        } else {
            format!("Piece Name: {t}")
        };
        let _ = write!(
            d,
            "0\nTEXT\n8\n1\n10\n{}\n20\n{}\n1\n{}\n",
            p[0], p[1], text
        );
    }
    d.push_str("0\nENDSEC\n0\nEOF\n");
    Ok(d.into_bytes())
}
