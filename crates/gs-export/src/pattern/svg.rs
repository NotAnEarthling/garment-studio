//! SVG in Millimetern (1:1 beim Drucken mit 100 %).

use super::{PatternSheet, size_rgb};
use gs_model::geometry::P2;
use std::fmt::Write;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Schreibt den Schnitt als SVG. Die Blattgröße ist die Anordnung plus Rand
/// und Legende.
pub fn write_svg(sheet: &PatternSheet) -> String {
    let margin = 10.0;
    let legend = 22.0;
    let (w, h) = (
        sheet.width + 2.0 * margin,
        sheet.height + 2.0 * margin + legend,
    );
    // y zeigt in SVG nach unten
    let tr = |p: &P2| (p[0] + margin, h - margin - p[1]);
    let path = |pts: &[P2], closed: bool| {
        let mut s = String::new();
        for (i, p) in pts.iter().enumerate() {
            let (x, y) = tr(p);
            let _ = write!(s, "{}{x:.2},{y:.2} ", if i == 0 { "M" } else { "L" });
        }
        if closed {
            s.push('Z');
        }
        s
    };
    let count = sheet.size_names.len();
    let rgb = |c: usize| {
        let [r, g, b] = size_rgb(c, count);
        format!("#{r:02x}{g:02x}{b:02x}")
    };
    let mut o = String::new();
    let _ = writeln!(
        o,
        r##"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{w:.1}mm" height="{h:.1}mm" viewBox="0 0 {w:.2} {h:.2}">
<title>{}</title>
<rect width="100%" height="100%" fill="white"/>"##,
        esc(&sheet.name)
    );
    // Legende
    let _ = writeln!(
        o,
        r##"<text x="{margin}" y="{:.1}" font-family="Helvetica, Arial, sans-serif" font-size="7" fill="#222">{} · Maßstab 1:1 · mm</text>"##,
        margin + 8.0,
        esc(&sheet.name)
    );
    if count > 1 {
        let mut x = margin + 140.0;
        for (c, n) in sheet.size_names.iter().enumerate() {
            let _ = writeln!(
                o,
                r##"<line x1="{x:.1}" y1="{y:.1}" x2="{:.1}" y2="{y:.1}" stroke="{}" stroke-width="1.2"/><text x="{:.1}" y="{:.1}" font-family="Helvetica, Arial, sans-serif" font-size="6" fill="#222">{}</text>"##,
                x + 10.0,
                rgb(c),
                x + 12.0,
                margin + 8.0,
                esc(n),
                y = margin + 6.0
            );
            x += 28.0;
        }
    }
    // Teile
    for pc in &sheet.pieces {
        let _ = writeln!(o, r##"<g id="{}">"##, esc(&pc.name));
        if let Some(first) = pc.sizes.iter().max_by(|a, b| {
            let area = |s: &super::DrawnSize| gs_model::geometry::signed_area(&s.cut).abs();
            area(a).partial_cmp(&area(b)).unwrap()
        }) {
            let _ = writeln!(
                o,
                r##"<path d="{}" fill="#f3efe6" stroke="none"/>"##,
                path(&first.cut, true)
            );
        }
        for s in &pc.sizes {
            let col = rgb(s.color);
            let _ = writeln!(
                o,
                r##"<path d="{}" fill="none" stroke="{col}" stroke-width="0.5"/>"##,
                path(&s.cut, true)
            );
            if !s.sew.is_empty() {
                let _ = writeln!(
                    o,
                    r##"<path d="{}" fill="none" stroke="{col}" stroke-width="0.3" stroke-dasharray="3 1.5"/>"##,
                    path(&s.sew, true)
                );
            }
            for l in &s.internal_lines {
                let _ = writeln!(
                    o,
                    r##"<path d="{}" fill="none" stroke="{col}" stroke-width="0.35" stroke-dasharray="6 2 1 2"/>"##,
                    path(l, false)
                );
            }
            for (sh, hole) in &s.shapes {
                let _ = writeln!(
                    o,
                    r##"<path d="{}" fill="{}" stroke="{col}" stroke-width="0.4"/>"##,
                    path(sh, true),
                    if *hole { "white" } else { "none" }
                );
            }
            for n in &s.notches {
                let _ = writeln!(
                    o,
                    r##"<path d="{}" stroke="{col}" stroke-width="0.6"/>"##,
                    path(&[n.at, n.to], false)
                );
            }
        }
        // Fadenlauf mit Pfeilspitzen
        let (a, b) = (pc.grain[0], pc.grain[1]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = d[0].hypot(d[1]).max(1e-9);
        let (u, v) = ([d[0] / l, d[1] / l], [-d[1] / l, d[0] / l]);
        let head = |tip: P2, s: f64| {
            [
                [
                    tip[0] - s * 8.0 * u[0] + 3.0 * v[0],
                    tip[1] - s * 8.0 * u[1] + 3.0 * v[1],
                ],
                tip,
                [
                    tip[0] - s * 8.0 * u[0] - 3.0 * v[0],
                    tip[1] - s * 8.0 * u[1] - 3.0 * v[1],
                ],
            ]
        };
        let _ = writeln!(
            o,
            r##"<path d="{} {} {}" fill="none" stroke="#222" stroke-width="0.4"/>"##,
            path(&[a, b], false),
            path(&head(b, 1.0), false),
            path(&head(a, -1.0), false)
        );
        let (lx, ly) = tr(&pc.label);
        let sizes = if count > 1 {
            format!("Gr. {}", sheet.size_names.join(" · "))
        } else if !sheet.size_names[0].is_empty() {
            format!("Gr. {}", sheet.size_names[0])
        } else {
            String::new()
        };
        let _ = writeln!(
            o,
            r##"<text x="{lx:.1}" y="{ly:.1}" text-anchor="middle" font-family="Helvetica, Arial, sans-serif" font-size="9" fill="#222">{}</text><text x="{lx:.1}" y="{:.1}" text-anchor="middle" font-family="Helvetica, Arial, sans-serif" font-size="6" fill="#444">{}{}</text>"##,
            esc(&pc.name),
            ly + 9.0,
            esc(&pc.fabric),
            if sizes.is_empty() {
                String::new()
            } else {
                format!(" · {}", esc(&sizes))
            }
        );
        let _ = writeln!(o, "</g>");
    }
    o.push_str("</svg>\n");
    o
}
