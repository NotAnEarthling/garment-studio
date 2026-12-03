//! DXF (ASCII, R12) mit den Ebenennummern aus ASTM D6673 / AAMA, die
//! Schnitt- und Zuschnittprogramme beim Einlesen erwarten:
//! 1 Schnittkante, 4 Knipse, 7 Fadenlauf, 8 Innenlinien, 11 Innenausschnitte,
//! 14 Nählinie, 15 Beschriftung. Jedes Teil ist ein eigener Block je Größe.

use super::{PatternSheet, cp1252};
use gs_model::geometry::P2;

struct Dxf(Vec<u8>);

impl Dxf {
    fn pair(&mut self, code: i32, value: &str) {
        self.0
            .extend_from_slice(format!("{code:>3}\r\n").as_bytes());
        self.0.extend_from_slice(&cp1252(value));
        self.0.extend_from_slice(b"\r\n");
    }
    fn num(&mut self, code: i32, v: f64) {
        self.pair(code, &format!("{v:.3}"));
    }
    fn int(&mut self, code: i32, v: i64) {
        self.pair(code, &v.to_string());
    }
    fn polyline(&mut self, layer: &str, pts: &[P2], closed: bool, color: Option<i64>) {
        if pts.len() < 2 {
            return;
        }
        self.pair(0, "POLYLINE");
        self.pair(8, layer);
        if let Some(c) = color {
            self.int(62, c);
        }
        self.int(66, 1);
        self.num(10, 0.0);
        self.num(20, 0.0);
        self.num(30, 0.0);
        self.int(70, if closed { 1 } else { 0 });
        let n = if closed && pts.len() > 2 && pts[0] == pts[pts.len() - 1] {
            pts.len() - 1
        } else {
            pts.len()
        };
        for p in &pts[..n] {
            self.pair(0, "VERTEX");
            self.pair(8, layer);
            self.num(10, p[0]);
            self.num(20, p[1]);
            self.num(30, 0.0);
        }
        self.pair(0, "SEQEND");
        self.pair(8, layer);
    }
    fn line(&mut self, layer: &str, a: P2, b: P2, color: Option<i64>) {
        self.pair(0, "LINE");
        self.pair(8, layer);
        if let Some(c) = color {
            self.int(62, c);
        }
        self.num(10, a[0]);
        self.num(20, a[1]);
        self.num(30, 0.0);
        self.num(11, b[0]);
        self.num(21, b[1]);
        self.num(31, 0.0);
    }
    fn text(&mut self, layer: &str, at: P2, height: f64, s: &str) {
        self.pair(0, "TEXT");
        self.pair(8, layer);
        self.num(10, at[0]);
        self.num(20, at[1]);
        self.num(30, 0.0);
        self.num(40, height);
        self.pair(1, s);
    }
}

/// DXF-Farbnummer einer Größe (ACI): Grundton weiß/schwarz, sonst Farbkreis.
fn aci(color: usize, count: usize) -> Option<i64> {
    if count <= 1 {
        return None;
    }
    const ACI: [i64; 8] = [5, 3, 1, 6, 30, 4, 34, 221];
    Some(ACI[color % ACI.len()])
}

/// Blockname ohne Sonderzeichen (manche Programme lesen nur A–Z, 0–9, _ und -).
fn block_name(piece: &str, size: &str, k: usize) -> String {
    let clean = |s: &str| -> String {
        s.chars()
            .map(|c| match c {
                'ä' => 'a',
                'ö' => 'o',
                'ü' => 'u',
                'Ä' => 'A',
                'Ö' => 'O',
                'Ü' => 'U',
                'ß' => 's',
                c if c.is_ascii_alphanumeric() || c == '-' || c == '_' => c,
                _ => '_',
            })
            .collect()
    };
    if size.is_empty() {
        format!("{}_{}", k + 1, clean(piece))
    } else {
        format!("{}_{}_{}", k + 1, clean(piece), clean(size))
    }
}

/// Schreibt den Schnitt als DXF (Millimeter).
pub fn write_dxf(sheet: &PatternSheet) -> Vec<u8> {
    let mut d = Dxf(Vec::new());
    let count = sheet.size_names.len();
    // Kopf
    d.pair(0, "SECTION");
    d.pair(2, "HEADER");
    d.pair(9, "$ACADVER");
    d.pair(1, "AC1009");
    d.pair(9, "$DWGCODEPAGE");
    d.pair(3, "ANSI_1252");
    d.pair(9, "$INSBASE");
    d.num(10, 0.0);
    d.num(20, 0.0);
    d.num(30, 0.0);
    d.pair(9, "$EXTMIN");
    d.num(10, 0.0);
    d.num(20, 0.0);
    d.num(30, 0.0);
    d.pair(9, "$EXTMAX");
    d.num(10, sheet.width);
    d.num(20, sheet.height);
    d.num(30, 0.0);
    d.pair(9, "$MEASUREMENT");
    d.int(70, 1);
    d.pair(0, "ENDSEC");
    // Ebenen
    let layers: [(&str, i64); 7] = [
        ("1", 7),
        ("4", 1),
        ("7", 3),
        ("8", 4),
        ("11", 6),
        ("14", 8),
        ("15", 2),
    ];
    d.pair(0, "SECTION");
    d.pair(2, "TABLES");
    d.pair(0, "TABLE");
    d.pair(2, "LAYER");
    d.int(70, layers.len() as i64);
    for (name, color) in layers {
        d.pair(0, "LAYER");
        d.pair(2, name);
        d.int(70, 0);
        d.int(62, color);
        d.pair(6, "CONTINUOUS");
    }
    d.pair(0, "ENDTAB");
    d.pair(0, "ENDSEC");
    // Blöcke: ein Teil je Größe, Basispunkt = Ursprung des Teils auf dem Blatt
    d.pair(0, "SECTION");
    d.pair(2, "BLOCKS");
    let mut inserts = Vec::new();
    for (k, pc) in sheet.pieces.iter().enumerate() {
        for s in &pc.sizes {
            let name = block_name(&pc.name, &s.size, k);
            let o = pc.origin;
            let rel = |p: &P2| [p[0] - o[0], p[1] - o[1]];
            let relv = |v: &[P2]| v.iter().map(rel).collect::<Vec<_>>();
            let col = aci(s.color, count);
            d.pair(0, "BLOCK");
            d.pair(8, "0");
            d.pair(2, &name);
            d.int(70, 0);
            d.num(10, 0.0);
            d.num(20, 0.0);
            d.num(30, 0.0);
            d.pair(3, &name);
            d.polyline("1", &relv(&s.cut), true, col);
            if !s.sew.is_empty() {
                d.polyline("14", &relv(&s.sew), true, col);
            }
            for l in &s.internal_lines {
                d.polyline("8", &relv(l), false, col);
            }
            for (sh, hole) in &s.shapes {
                d.polyline(if *hole { "11" } else { "8" }, &relv(sh), true, col);
            }
            for n in &s.notches {
                d.line("4", rel(&n.at), rel(&n.to), col);
            }
            d.line("7", rel(&pc.grain[0]), rel(&pc.grain[1]), None);
            // Beschriftung nach AAMA-Art
            let l = rel(&pc.label);
            d.text("1", l, 12.0, &format!("Piece Name: {}", pc.name));
            if !s.size.is_empty() {
                d.text("1", [l[0], l[1] - 18.0], 12.0, &format!("Size: {}", s.size));
            }
            d.text(
                "1",
                [l[0], l[1] - 36.0],
                12.0,
                &format!("Material: {}", pc.fabric),
            );
            d.pair(0, "ENDBLK");
            d.pair(8, "0");
            inserts.push((name, o));
        }
    }
    d.pair(0, "ENDSEC");
    // Einfügungen
    d.pair(0, "SECTION");
    d.pair(2, "ENTITIES");
    for (name, o) in inserts {
        d.pair(0, "INSERT");
        d.pair(8, "0");
        d.pair(2, &name);
        d.num(10, o[0]);
        d.num(20, o[1]);
        d.num(30, 0.0);
    }
    d.text("15", [30.0, sheet.height + 20.0], 20.0, &sheet.name);
    d.pair(0, "ENDSEC");
    d.pair(0, "EOF");
    d.0
}
