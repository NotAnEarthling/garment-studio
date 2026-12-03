//! PDF 1:1: entweder auf A4-Kacheln zum Zusammenkleben oder als ein großes
//! Blatt für den Plotter. Die Zeichnung steht einmal als Form-XObject in der
//! Datei; jede Kachel zeigt ihren Ausschnitt davon.

use super::{PatternSheet, cp1252, size_rgb};
use gs_model::geometry::P2;
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfPaper {
    /// A4 hochkant, 10 mm Rand, Kacheln mit Passmarken.
    A4Tiles,
    /// Ein Blatt in Größe der Anordnung (Plotter, Copyshop).
    Plotter,
}

const PT: f64 = 72.0 / 25.4;
/// Höhe des Kopfstreifens über der Anordnung (Titel, Legende, Prüfquadrat), mm.
const HEADER: f64 = 70.0;

fn text_op(s: &mut Vec<u8>, at: P2, size: f64, text: &str, center: bool) {
    let w = if center {
        0.5 * size * text.chars().count() as f64
    } else {
        0.0
    };
    s.extend_from_slice(
        format!(
            "BT /F1 {size:.2} Tf {:.2} {:.2} Td (",
            at[0] - w / 2.0,
            at[1]
        )
        .as_bytes(),
    );
    for b in cp1252(text) {
        match b {
            b'(' | b')' | b'\\' => {
                s.push(b'\\');
                s.push(b);
            }
            0x20..=0x7e => s.push(b),
            _ => s.extend_from_slice(format!("\\{b:03o}").as_bytes()),
        }
    }
    s.extend_from_slice(b") Tj ET\n");
}

fn poly_op(s: &mut String, pts: &[P2], closed: bool) {
    for (i, p) in pts.iter().enumerate() {
        let _ = write!(
            s,
            "{:.2} {:.2} {} ",
            p[0],
            p[1],
            if i == 0 { "m" } else { "l" }
        );
    }
    s.push_str(if closed { "h S\n" } else { "S\n" });
}

fn rgb_op(c: [u8; 3]) -> String {
    format!(
        "{:.3} {:.3} {:.3} RG\n",
        c[0] as f64 / 255.0,
        c[1] as f64 / 255.0,
        c[2] as f64 / 255.0
    )
}

/// Zeichnung in mm (Ursprung unten links, Kopfstreifen oben).
fn drawing(sheet: &PatternSheet) -> (Vec<u8>, f64, f64) {
    let (w, h) = (sheet.width.max(200.0), sheet.height + HEADER);
    let count = sheet.size_names.len();
    let mut s = String::new();
    s.push_str("1 J 1 j\n");
    // Füllung der größten Größe
    s.push_str("0.953 0.937 0.902 rg\n");
    for pc in &sheet.pieces {
        if let Some(big) = pc.sizes.iter().max_by(|a, b| {
            let area = |d: &super::DrawnSize| gs_model::geometry::signed_area(&d.cut).abs();
            area(a).partial_cmp(&area(b)).unwrap()
        }) {
            for (i, p) in big.cut.iter().enumerate() {
                let _ = write!(
                    s,
                    "{:.2} {:.2} {} ",
                    p[0],
                    p[1],
                    if i == 0 { "m" } else { "l" }
                );
            }
            s.push_str("h f\n");
        }
    }
    for pc in &sheet.pieces {
        for d in &pc.sizes {
            s.push_str(&rgb_op(size_rgb(d.color, count)));
            s.push_str("0.45 w [] 0 d\n");
            poly_op(&mut s, &d.cut, true);
            if !d.sew.is_empty() {
                s.push_str("0.25 w [2.5 1.2] 0 d\n");
                poly_op(&mut s, &d.sew, true);
            }
            s.push_str("0.3 w [6 2 1 2] 0 d\n");
            for l in &d.internal_lines {
                poly_op(&mut s, l, false);
            }
            s.push_str("0.35 w [] 0 d\n");
            for (sh, _) in &d.shapes {
                poly_op(&mut s, sh, true);
            }
            s.push_str("0.6 w\n");
            for n in &d.notches {
                poly_op(&mut s, &[n.at, n.to], false);
            }
        }
        // Fadenlauf
        s.push_str("0.13 0.13 0.13 RG 0.35 w [] 0 d\n");
        let (a, b) = (pc.grain[0], pc.grain[1]);
        poly_op(&mut s, &[a, b], false);
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = d[0].hypot(d[1]).max(1e-9);
        let (u, v) = ([d[0] / l, d[1] / l], [-d[1] / l, d[0] / l]);
        for (tip, sg) in [(b, 1.0), (a, -1.0)] {
            poly_op(
                &mut s,
                &[
                    [
                        tip[0] - sg * 8.0 * u[0] + 3.0 * v[0],
                        tip[1] - sg * 8.0 * u[1] + 3.0 * v[1],
                    ],
                    tip,
                    [
                        tip[0] - sg * 8.0 * u[0] - 3.0 * v[0],
                        tip[1] - sg * 8.0 * u[1] - 3.0 * v[1],
                    ],
                ],
                false,
            );
        }
    }
    let mut out = s.into_bytes();
    out.extend_from_slice(b"0.13 0.13 0.13 rg\n");
    let sizes = if count > 1 {
        format!("Gr. {}", sheet.size_names.join(" / "))
    } else if !sheet.size_names[0].is_empty() {
        format!("Gr. {}", sheet.size_names[0])
    } else {
        String::new()
    };
    for pc in &sheet.pieces {
        text_op(&mut out, pc.label, 7.0, &pc.name, true);
        text_op(
            &mut out,
            [pc.label[0], pc.label[1] - 7.0],
            4.0,
            &if sizes.is_empty() {
                pc.fabric.clone()
            } else {
                format!("{} - {}", pc.fabric, sizes)
            },
            true,
        );
    }
    // Kopfstreifen: Titel, Größenlegende, Prüfquadrat 5 cm
    let top = sheet.height;
    text_op(&mut out, [10.0, top + 52.0], 8.0, &sheet.name, false);
    text_op(
        &mut out,
        [10.0, top + 42.0],
        4.0,
        "Garment Studio - Maßstab 1:1 - Ohne Skalierung drucken (100 %) und das Prüfquadrat messen.",
        false,
    );
    let mut s = String::new();
    s.push_str("0.13 0.13 0.13 RG 0.4 w [] 0 d\n");
    let sq = [w - 70.0, top + 8.0];
    poly_op(
        &mut s,
        &[
            sq,
            [sq[0] + 50.0, sq[1]],
            [sq[0] + 50.0, sq[1] + 50.0],
            [sq[0], sq[1] + 50.0],
        ],
        true,
    );
    if count > 1 {
        for (c, _) in sheet.size_names.iter().enumerate() {
            s.push_str(&rgb_op(size_rgb(c, count)));
            s.push_str("1.2 w\n");
            let x = 10.0 + 24.0 * c as f64;
            poly_op(&mut s, &[[x, top + 30.0], [x + 9.0, top + 30.0]], false);
        }
    }
    out.extend_from_slice(s.as_bytes());
    text_op(&mut out, [sq[0] + 25.0, sq[1] + 23.0], 5.0, "5 cm", true);
    if count > 1 {
        for (c, n) in sheet.size_names.iter().enumerate() {
            let x = 10.0 + 24.0 * c as f64;
            text_op(&mut out, [x + 11.0, top + 28.6], 4.0, n, false);
        }
    }
    (out, w, h)
}

struct Writer {
    buf: Vec<u8>,
    offsets: Vec<usize>,
}

impl Writer {
    fn obj(&mut self, id: usize, body: &[u8]) {
        if self.offsets.len() <= id {
            self.offsets.resize(id + 1, 0);
        }
        self.offsets[id] = self.buf.len();
        self.buf
            .extend_from_slice(format!("{id} 0 obj\n").as_bytes());
        self.buf.extend_from_slice(body);
        self.buf.extend_from_slice(b"\nendobj\n");
    }
    fn stream(&mut self, id: usize, dict: &str, data: &[u8]) {
        let mut body = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
        body.extend_from_slice(data);
        body.extend_from_slice(b"\nendstream");
        self.obj(id, &body);
    }
}

/// Schreibt den Schnitt als PDF.
pub fn write_pdf(sheet: &PatternSheet, paper: PdfPaper) -> Vec<u8> {
    let (draw, w, h) = drawing(sheet);
    let mut form = format!("{PT:.6} 0 0 {PT:.6} 0 0 cm\n").into_bytes();
    form.extend_from_slice(&draw);

    // Seiten: (Seitengröße mm, Versatz der Zeichnung mm, Kachelrahmen, Beschriftung)
    struct Page {
        size: P2,
        offset: P2,
        frame: Option<[f64; 4]>,
        label: Option<String>,
    }
    let mut pages = Vec::new();
    match paper {
        PdfPaper::Plotter => pages.push(Page {
            size: [w + 20.0, h + 20.0],
            offset: [10.0, 10.0],
            frame: None,
            label: None,
        }),
        PdfPaper::A4Tiles => {
            let (pw, ph, m) = (210.0, 297.0, 10.0);
            let (tw, th) = (pw - 2.0 * m, ph - 2.0 * m - 6.0);
            let cols = (w / tw).ceil().max(1.0) as usize;
            let rows = (h / th).ceil().max(1.0) as usize;
            // Kacheln ohne Inhalt weglassen
            let used = |x0: f64, y0: f64| {
                let (x1, y1) = (x0 + tw, y0 + th);
                y1 > sheet.height
                    || sheet
                        .pieces
                        .iter()
                        .any(|p| p.min[0] < x1 && p.max[0] > x0 && p.min[1] < y1 && p.max[1] > y0)
            };
            for r in 0..rows {
                for c in 0..cols {
                    // Reihe A ist oben
                    let (x0, y0) = (c as f64 * tw, h - (r + 1) as f64 * th);
                    if !used(x0, y0) {
                        continue;
                    }
                    let row = (b'A' + (r % 26) as u8) as char;
                    pages.push(Page {
                        size: [pw, ph],
                        offset: [m - x0, m - y0],
                        frame: Some([m, m, tw, th]),
                        label: Some(format!(
                            "{} - Blatt {row}{} ({rows} Reihen x {cols} Spalten)",
                            sheet.name,
                            c + 1
                        )),
                    });
                }
            }
        }
    }

    let mut wr = Writer {
        buf: b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec(),
        offsets: vec![0],
    };
    let n = pages.len();
    // 1 Katalog, 2 Seitenbaum, 3 Schrift, 4 Zeichnung, dann je Seite Seite + Inhalt
    wr.obj(1, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 5 + 2 * i)).collect();
    wr.obj(
        2,
        format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).as_bytes(),
    );
    wr.obj(
        3,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
    );
    wr.stream(
        4,
        &format!(
            "/Type /XObject /Subtype /Form /BBox [0 0 {:.2} {:.2}] /Resources << /Font << /F1 3 0 R >> >>",
            w * PT,
            h * PT
        ),
        &form,
    );
    for (i, p) in pages.iter().enumerate() {
        let (pid, cid) = (5 + 2 * i, 6 + 2 * i);
        let mut c = Vec::new();
        c.extend_from_slice(b"q\n");
        if let Some([x, y, fw, fh]) = p.frame {
            c.extend_from_slice(
                format!(
                    "{:.3} {:.3} {:.3} {:.3} re W n\n",
                    x * PT,
                    y * PT,
                    fw * PT,
                    fh * PT
                )
                .as_bytes(),
            );
        }
        c.extend_from_slice(
            format!(
                "1 0 0 1 {:.3} {:.3} cm /Fm0 Do\nQ\n",
                p.offset[0] * PT,
                p.offset[1] * PT
            )
            .as_bytes(),
        );
        if let Some([x, y, fw, fh]) = p.frame {
            // Rahmen und Passkreuze
            let mut s = format!("{PT:.6} 0 0 {PT:.6} 0 0 cm\n0.6 0.6 0.6 RG 0.15 w [1 1] 0 d\n");
            poly_op(
                &mut s,
                &[[x, y], [x + fw, y], [x + fw, y + fh], [x, y + fh]],
                true,
            );
            s.push_str("0.2 0.2 0.2 RG 0.3 w [] 0 d\n");
            for (cx, cy) in [(x, y), (x + fw, y), (x + fw, y + fh), (x, y + fh)] {
                poly_op(&mut s, &[[cx - 5.0, cy], [cx + 5.0, cy]], false);
                poly_op(&mut s, &[[cx, cy - 5.0], [cx, cy + 5.0]], false);
            }
            c.extend_from_slice(b"q\n");
            c.extend_from_slice(s.as_bytes());
            c.extend_from_slice(b"0.2 0.2 0.2 rg\n");
            if let Some(l) = &p.label {
                text_op(&mut c, [x + 8.0, y + fh + 2.5], 3.2, l, false);
            }
            c.extend_from_slice(b"Q\n");
        }
        wr.stream(cid, "", &c);
        wr.obj(
            pid,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /XObject << /Fm0 4 0 R >> /Font << /F1 3 0 R >> >> /Contents {cid} 0 R >>",
                p.size[0] * PT,
                p.size[1] * PT
            )
            .as_bytes(),
        );
    }
    let xref = wr.buf.len();
    let count = wr.offsets.len();
    let mut tail = format!("xref\n0 {count}\n0000000000 65535 f \n");
    for off in &wr.offsets[1..] {
        let _ = writeln!(tail, "{off:010} 00000 n ");
    }
    let _ = write!(
        tail,
        "trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    );
    wr.buf.extend_from_slice(tail.as_bytes());
    wr.buf
}
