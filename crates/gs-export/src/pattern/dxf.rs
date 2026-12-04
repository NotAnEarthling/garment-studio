//! DXF (ASCII, R12) mit den Ebenennummern aus ASTM D6673 / AAMA, die
//! Schnitt- und Zuschnittprogramme beim Einlesen erwarten:
//! 1 Schnittkante, 4 Knipse, 7 Fadenlauf, 8 Innenlinien, 11 Innenausschnitte,
//! 14 Nählinie, 15 Beschriftung, dazu 2 Eckpunkte und 3 Kurvenpunkte.

use super::{DrawnPiece, PatternSheet, cp1252};
use crate::pattern_import::{correspond, turn_angle};
use crate::rul::{RuleTable, write_rul};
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
    fn point(&mut self, layer: &str, at: P2) {
        self.pair(0, "POINT");
        self.pair(8, layer);
        self.num(10, at[0]);
        self.num(20, at[1]);
        self.num(30, 0.0);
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

/// Schreibt den Schnitt als DXF (Millimeter), Größensatz verschachtelt: ein
/// Block je Teil und Größe, alle Größen am gemeinsamen Ursprung (ASTM-Art).
pub fn write_dxf(sheet: &PatternSheet) -> Vec<u8> {
    write(sheet, None)
}

/// Schreibt den Schnitt nach AAMA: nur die Grundgröße als Zeichnung, jeder
/// Punkt der Schnittkante trägt eine Gradierregel („# n“); die Regeln stehen in
/// der zurückgegebenen Gradiertabelle (Inhalt der `.rul`-Datei).
/// `table` ist der Name der Gradiertabelle (üblich: Dateiname der `.rul`).
pub fn write_dxf_aama(sheet: &PatternSheet, table: &str) -> (Vec<u8>, String) {
    let mut rules = RuleTable {
        name: table.to_string(),
        sizes: sheet.size_names.clone(),
        sample: sheet.sample.map(|i| sheet.size_names[i].clone()),
        rules: vec![],
    };
    let dxf = write(sheet, Some(&mut rules));
    (dxf, write_rul(&rules))
}

/// Eckpunkte einer geschlossenen Kante (Knick über 30°).
fn turn_points(poly: &[P2]) -> Vec<bool> {
    let n = if poly.len() > 2 && poly[0] == poly[poly.len() - 1] {
        poly.len() - 1
    } else {
        poly.len()
    };
    let p = &poly[..n];
    (0..n).map(|i| turn_angle(p, i) > 30.0).collect()
}

fn write(sheet: &PatternSheet, mut aama: Option<&mut RuleTable>) -> Vec<u8> {
    let mut d = Dxf(Vec::new());
    let count = sheet.size_names.len();
    let base = sheet.sample.unwrap_or(0);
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
    let layers: [(&str, i64); 9] = [
        ("1", 7),
        ("2", 7),
        ("3", 7),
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
        for (si, s) in pc.sizes.iter().enumerate() {
            if aama.is_some() && si != base.min(pc.sizes.len() - 1) {
                continue;
            }
            let name = if aama.is_some() {
                block_name(&pc.name, "", k)
            } else {
                block_name(&pc.name, &s.size, k)
            };
            let o = pc.origin;
            let rel = |p: &P2| [p[0] - o[0], p[1] - o[1]];
            let relv = |v: &[P2]| v.iter().map(rel).collect::<Vec<_>>();
            let col = if aama.is_some() {
                None
            } else {
                aci(s.color, count)
            };
            d.pair(0, "BLOCK");
            d.pair(8, "0");
            d.pair(2, &name);
            d.int(70, 0);
            d.num(10, 0.0);
            d.num(20, 0.0);
            d.num(30, 0.0);
            d.pair(3, &name);
            let cut = relv(&s.cut);
            d.polyline("1", &cut, true, col);
            // Eck- und Kurvenpunkte der Schnittkante
            let turns = turn_points(&cut);
            let marks: Vec<Option<u32>> = match aama.as_deref_mut() {
                Some(t) => grade_rules(pc, si, t),
                None => vec![None; turns.len()],
            };
            for (i, turn) in turns.iter().enumerate() {
                if *turn || marks[i].is_some() {
                    d.point(if *turn { "2" } else { "3" }, cut[i]);
                }
                if let Some(r) = marks[i] {
                    d.text("1", cut[i], 2.0, &format!("# {r}"));
                }
            }
            if !s.sew.is_empty() {
                let sew = relv(&s.sew);
                d.polyline("14", &sew, true, col);
                // Regeln auch an der Nählinie, damit sie exakt mitwandert
                if let Some(t) = aama.as_deref_mut() {
                    let marks = grade_rules_of(pc, si, t, |s| &s.sew);
                    let sew = if sew.len() > 2 && sew[0] == sew[sew.len() - 1] {
                        &sew[..sew.len() - 1]
                    } else {
                        &sew[..]
                    };
                    for (p, r) in sew.iter().zip(marks) {
                        if let Some(r) = r {
                            d.text("14", *p, 2.0, &format!("# {r}"));
                        }
                    }
                }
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
            if !s.size.is_empty() && aama.is_none() {
                d.text("1", [l[0], l[1] - 18.0], 12.0, &format!("Size: {}", s.size));
            }
            d.text(
                "1",
                [l[0], l[1] - 36.0],
                12.0,
                &format!("Material: {}", pc.fabric),
            );
            d.text("1", [l[0], l[1] - 54.0], 12.0, "Quantity: 1");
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
    // Kopfangaben als Text (AAMA/ASTM)
    let mut y = sheet.height + 20.0;
    let mut head = |d: &mut Dxf, s: String| {
        d.text("1", [30.0, y], 8.0, &s);
        y += 12.0;
    };
    head(&mut d, "Units: METRIC".into());
    if let Some(t) = aama.as_deref() {
        head(&mut d, format!("Grade Rule Table: {}", t.name));
    }
    if (count > 1 || sheet.sample.is_some())
        && let Some(name) = sheet.size_names.get(base)
    {
        head(&mut d, format!("Sample Size: {name}"));
    }
    head(&mut d, "Author: Garment Studio".into());
    head(&mut d, format!("Style Name: {}", sheet.name));
    d.text("15", [30.0, y + 8.0], 20.0, &sheet.name);
    d.pair(0, "ENDSEC");
    d.pair(0, "EOF");
    d.0
}

/// Regelnummer je Punkt der Schnittkante der Grundgröße `si`: Verschiebung zu
/// jeder anderen Größe; gleiche Verschiebungen teilen sich eine Regel.
fn grade_rules(pc: &DrawnPiece, si: usize, t: &mut RuleTable) -> Vec<Option<u32>> {
    grade_rules_of(pc, si, t, |s| &s.cut)
}

fn grade_rules_of(
    pc: &DrawnPiece,
    si: usize,
    t: &mut RuleTable,
    line: impl Fn(&super::DrawnSize) -> &Vec<P2>,
) -> Vec<Option<u32>> {
    let strip = |v: &[P2]| -> Vec<P2> {
        let mut v = v.to_vec();
        if v.len() > 2 && v[0] == v[v.len() - 1] {
            v.pop();
        }
        v
    };
    let base = strip(line(&pc.sizes[si]));
    let others: Vec<Vec<P2>> = pc
        .sizes
        .iter()
        .map(|s| correspond(&base, &strip(line(s))))
        .collect();
    let mut out = Vec::with_capacity(base.len());
    for (i, b) in base.iter().enumerate() {
        let delta: Vec<[f64; 2]> = others
            .iter()
            .map(|o| {
                let d = [o[i][0] - b[0], o[i][1] - b[1]];
                [
                    (d[0] * 1000.0).round() / 1000.0,
                    (d[1] * 1000.0).round() / 1000.0,
                ]
            })
            .collect();
        let n = match t.rules.iter().find(|(_, v)| *v == delta) {
            Some((n, _)) => *n,
            None => {
                let n = t.rules.len() as u32 + 1;
                t.rules.push((n, delta));
                n
            }
        };
        out.push(Some(n));
    }
    out
}
