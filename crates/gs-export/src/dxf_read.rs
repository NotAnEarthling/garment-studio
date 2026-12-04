//! Einlesen von Schnitt-DXF-Dateien nach ASTM D6673 / AAMA (Ebenen 1 Schnittkante,
//! 2 Eckpunkte, 3 Kurvenpunkte, 4 Knipse, 6 Spiegelachse, 7 Fadenlauf,
//! 8 Innenlinien, 11 Innenausschnitte, 13 Bohrlöcher, 14 Nählinie).
//!
//! Gelesen werden ASCII-DXF aller Versionen (R12 bis R2018). Ein Teil ist ein
//! Block, der in `ENTITIES` eingefügt wird; Dateien ohne Blöcke werden über
//! geschlossene Linien auf Ebene 1 in Teile zerlegt. Gradierte Schnitte kommen
//! in zwei Formen vor: mehrere Schnittkanten in einem Block (verschachtelter
//! Größensatz) oder ein Block je Größe mit gleicher Teilbezeichnung.

use gs_model::geometry::{P2, point_in_polygon, signed_area};

/// Eine Größe eines eingelesenen Teils (mm, Blattkoordinaten).
#[derive(Clone, Debug, Default)]
pub struct DxfSize {
    /// Größenname; leer, wenn die Datei keinen nennt.
    pub size: String,
    /// Schnittkante (Ebene 1), gegen den Uhrzeigersinn, ohne doppelten Endpunkt.
    pub cut: Vec<P2>,
    /// Nählinie (Ebene 14), falls vorhanden.
    pub sew: Option<Vec<P2>>,
}

/// Ein eingelesenes Teil.
#[derive(Clone, Debug, Default)]
pub struct DxfPiece {
    pub name: String,
    pub material: String,
    pub quantity: u32,
    /// Größen, in der Reihenfolge der Datei (bei Größensätzen: klein nach groß).
    pub sizes: Vec<DxfSize>,
    pub grain: Option<[P2; 2]>,
    pub mirror: Option<[P2; 2]>,
    pub notches: Vec<[P2; 2]>,
    pub internal_lines: Vec<Vec<P2>>,
    pub cutouts: Vec<Vec<P2>>,
    pub drill_holes: Vec<P2>,
    /// Eckpunkte (Ebene 2).
    pub turn_points: Vec<P2>,
    /// Kurvenpunkte (Ebene 3).
    pub curve_points: Vec<P2>,
    /// Gradierregel-Nummern an Punkten („# 12“).
    pub rule_marks: Vec<(P2, u32)>,
}

/// Inhalt einer Schnitt-DXF-Datei.
#[derive(Clone, Debug, Default)]
pub struct DxfPattern {
    pub style: String,
    /// Grundgröße („Sample Size:“), falls angegeben.
    pub sample_size: Option<String>,
    /// Name der Gradiertabelle („Grade Rule Table:“), falls angegeben.
    pub rule_table: Option<String>,
    pub pieces: Vec<DxfPiece>,
    /// Hinweise zu Dingen, die nicht übernommen wurden.
    pub warnings: Vec<String>,
}

// ---------------------------------------------------------------- Rohdaten

#[derive(Clone, Debug)]
enum Ent {
    Poly {
        layer: String,
        pts: Vec<P2>,
        closed: bool,
    },
    Line {
        layer: String,
        a: P2,
        b: P2,
    },
    Point {
        layer: String,
        at: P2,
    },
    Text {
        layer: String,
        at: P2,
        text: String,
    },
    Insert {
        name: String,
        at: P2,
        scale: P2,
        rot: f64,
    },
}

impl Ent {
    fn layer(&self) -> &str {
        match self {
            Ent::Poly { layer, .. }
            | Ent::Line { layer, .. }
            | Ent::Point { layer, .. }
            | Ent::Text { layer, .. } => layer,
            Ent::Insert { .. } => "0",
        }
    }
    fn map(&self, f: &dyn Fn(P2) -> P2) -> Ent {
        match self {
            Ent::Poly { layer, pts, closed } => Ent::Poly {
                layer: layer.clone(),
                pts: pts.iter().map(|p| f(*p)).collect(),
                closed: *closed,
            },
            Ent::Line { layer, a, b } => Ent::Line {
                layer: layer.clone(),
                a: f(*a),
                b: f(*b),
            },
            Ent::Point { layer, at } => Ent::Point {
                layer: layer.clone(),
                at: f(*at),
            },
            Ent::Text { layer, at, text } => Ent::Text {
                layer: layer.clone(),
                at: f(*at),
                text: text.clone(),
            },
            e @ Ent::Insert { .. } => e.clone(),
        }
    }
}

struct Block {
    name: String,
    base: P2,
    ents: Vec<Ent>,
}

/// Text der Datei: UTF-8, sonst Windows-1252.
fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes
            .iter()
            .map(|&b| match b {
                0x80 => '€',
                0x84 => '„',
                0x85 => '…',
                0x93 => '“',
                0x94 => '”',
                0x96 => '–',
                0x97 => '—',
                b => b as char,
            })
            .collect(),
    }
}

fn pairs(text: &str) -> Result<Vec<(i32, String)>, String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::with_capacity(lines.len() / 2);
    let mut i = 0;
    while i + 1 < lines.len() {
        let code = lines[i].trim();
        if code.is_empty() && out.is_empty() {
            i += 1;
            continue;
        }
        let code: i32 = code
            .parse()
            .map_err(|_| format!("Keine ASCII-DXF-Datei (Zeile {}: „{}“)", i + 1, code))?;
        out.push((code, lines[i + 1].trim_end_matches('\r').to_string()));
        i += 2;
    }
    Ok(out)
}

fn num(v: &str) -> f64 {
    v.trim().parse().unwrap_or(0.0)
}

/// MTEXT-Formatierung entfernen (\P Absatz, {\f…; …}, \A1; usw.).
fn plain_mtext(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' | '}' => {}
            '\\' => match chars.next() {
                Some('P') | Some('n') => out.push('\n'),
                Some('~') => out.push(' '),
                Some('\\') => out.push('\\'),
                Some('{') => out.push('{'),
                Some('}') => out.push('}'),
                Some(_) => {
                    // Steuerfolge bis zum Semikolon überspringen
                    for d in chars.by_ref() {
                        if d == ';' {
                            break;
                        }
                    }
                }
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

/// Bogen zwischen zwei Polylinienpunkten (DXF-„bulge“ = tan(Winkel/4)).
fn push_bulge(out: &mut Vec<P2>, a: P2, b: P2, bulge: f64) {
    if bulge.abs() < 1e-9 {
        return;
    }
    let theta = 4.0 * bulge.atan();
    let chord = [b[0] - a[0], b[1] - a[1]];
    let c = chord[0].hypot(chord[1]);
    if c < 1e-9 {
        return;
    }
    let r = c / (2.0 * (theta / 2.0).sin());
    let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let h = r * (theta / 2.0).cos();
    let n = [-chord[1] / c, chord[0] / c];
    let center = [m[0] + n[0] * h, m[1] + n[1] * h];
    let a0 = (a[1] - center[1]).atan2(a[0] - center[0]);
    let steps = ((theta.abs() / (std::f64::consts::PI / 24.0)).ceil() as usize).max(2);
    for k in 1..steps {
        let t = a0 + theta * k as f64 / steps as f64;
        out.push([center[0] + r.abs() * t.cos(), center[1] + r.abs() * t.sin()]);
    }
}

fn with_bulges(pts: &[P2], bulges: &[f64], closed: bool) -> Vec<P2> {
    if bulges.iter().all(|b| b.abs() < 1e-9) {
        return pts.to_vec();
    }
    let mut out = Vec::new();
    let n = pts.len();
    for i in 0..n {
        out.push(pts[i]);
        if i + 1 < n || closed {
            push_bulge(&mut out, pts[i], pts[(i + 1) % n], bulges[i]);
        }
    }
    out
}

/// Liest die Objekte ab `i` bis ENDSEC oder ENDBLK.
fn read_entities(p: &[(i32, String)], i: &mut usize, warn: &mut Vec<String>) -> Vec<Ent> {
    let mut ents = Vec::new();
    while *i < p.len() {
        let (code, val) = (&p[*i].0, p[*i].1.trim());
        if *code != 0 {
            *i += 1;
            continue;
        }
        if val == "ENDSEC" || val == "ENDBLK" {
            break;
        }
        let kind = val.to_string();
        *i += 1;
        // Gruppen dieses Objekts
        let start = *i;
        while *i < p.len() && p[*i].0 != 0 {
            *i += 1;
        }
        let g = &p[start..*i];
        let get = |c: i32| g.iter().find(|(k, _)| *k == c).map(|(_, v)| v.as_str());
        let f = |c: i32| get(c).map(num).unwrap_or(0.0);
        let layer = get(8).unwrap_or("0").trim().to_string();
        match kind.as_str() {
            "POLYLINE" => {
                let flags = f(70) as i64;
                let mut pts = Vec::new();
                let mut bulges = Vec::new();
                while *i < p.len() && p[*i].0 == 0 && p[*i].1.trim() == "VERTEX" {
                    *i += 1;
                    let s = *i;
                    while *i < p.len() && p[*i].0 != 0 {
                        *i += 1;
                    }
                    let v = &p[s..*i];
                    let vg = |c: i32| v.iter().find(|(k, _)| *k == c).map(|(_, x)| num(x));
                    pts.push([vg(10).unwrap_or(0.0), vg(20).unwrap_or(0.0)]);
                    bulges.push(vg(42).unwrap_or(0.0));
                }
                if *i < p.len() && p[*i].1.trim() == "SEQEND" {
                    *i += 1;
                    while *i < p.len() && p[*i].0 != 0 {
                        *i += 1;
                    }
                }
                let closed = flags & 1 != 0;
                ents.push(Ent::Poly {
                    layer,
                    pts: with_bulges(&pts, &bulges, closed),
                    closed,
                });
            }
            "LWPOLYLINE" => {
                let mut pts: Vec<P2> = Vec::new();
                let mut bulges = Vec::new();
                for (k, v) in g {
                    match k {
                        10 => {
                            pts.push([num(v), 0.0]);
                            bulges.push(0.0);
                        }
                        20 => {
                            if let Some(last) = pts.last_mut() {
                                last[1] = num(v);
                            }
                        }
                        42 => {
                            if let Some(last) = bulges.last_mut() {
                                *last = num(v);
                            }
                        }
                        _ => {}
                    }
                }
                let closed = (f(70) as i64) & 1 != 0;
                ents.push(Ent::Poly {
                    layer,
                    pts: with_bulges(&pts, &bulges, closed),
                    closed,
                });
            }
            "LINE" => ents.push(Ent::Line {
                layer,
                a: [f(10), f(20)],
                b: [f(11), f(21)],
            }),
            "POINT" => ents.push(Ent::Point {
                layer,
                at: [f(10), f(20)],
            }),
            "TEXT" | "ATTRIB" | "ATTDEF" => {
                let text = get(1).unwrap_or("").to_string();
                ents.push(Ent::Text {
                    layer,
                    at: [f(10), f(20)],
                    text,
                });
            }
            "MTEXT" => {
                let mut s = String::new();
                for (k, v) in g {
                    if *k == 3 || *k == 1 {
                        s.push_str(v);
                    }
                }
                for line in plain_mtext(&s).lines() {
                    ents.push(Ent::Text {
                        layer: layer.clone(),
                        at: [f(10), f(20)],
                        text: line.to_string(),
                    });
                }
            }
            "CIRCLE" => {
                let (c, r) = ([f(10), f(20)], f(40));
                let pts = (0..32)
                    .map(|k| {
                        let a = std::f64::consts::TAU * k as f64 / 32.0;
                        [c[0] + r * a.cos(), c[1] + r * a.sin()]
                    })
                    .collect();
                ents.push(Ent::Poly {
                    layer,
                    pts,
                    closed: true,
                });
            }
            "ARC" => {
                let (c, r) = ([f(10), f(20)], f(40));
                let (a0, mut a1) = (f(50).to_radians(), f(51).to_radians());
                if a1 <= a0 {
                    a1 += std::f64::consts::TAU;
                }
                let steps = (((a1 - a0) / (std::f64::consts::PI / 24.0)).ceil() as usize).max(2);
                let pts = (0..=steps)
                    .map(|k| {
                        let a = a0 + (a1 - a0) * k as f64 / steps as f64;
                        [c[0] + r * a.cos(), c[1] + r * a.sin()]
                    })
                    .collect();
                ents.push(Ent::Poly {
                    layer,
                    pts,
                    closed: false,
                });
            }
            "INSERT" => ents.push(Ent::Insert {
                name: get(2).unwrap_or("").to_string(),
                at: [f(10), f(20)],
                scale: [
                    get(41).map(num).unwrap_or(1.0),
                    get(42).map(num).unwrap_or(1.0),
                ],
                rot: f(50),
            }),
            "SEQEND" | "VERTEX" => {}
            other => {
                let w = format!("DXF-Objekt {other} wird übergangen");
                if !warn.contains(&w) {
                    warn.push(w);
                }
            }
        }
    }
    ents
}

/// Text nach „Schlüssel:“ (ohne Groß-/Kleinschreibung), z. B. „Piece Name: Front“.
fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let t = text.trim();
    let (k, v) = t.split_once(':')?;
    k.trim().eq_ignore_ascii_case(key).then(|| v.trim())
}

fn rule_mark(text: &str) -> Option<u32> {
    let t = text.trim().strip_prefix('#')?;
    t.trim().parse().ok()
}

fn ccw(mut pts: Vec<P2>) -> Vec<P2> {
    if pts.len() > 2 && pts[0] == pts[pts.len() - 1] {
        pts.pop();
    }
    if signed_area(&pts) < 0.0 {
        pts.reverse();
    }
    pts
}

fn closed_or_ring(pts: &[P2], closed: bool) -> bool {
    closed
        || (pts.len() > 3 && {
            let (a, b) = (pts[0], pts[pts.len() - 1]);
            (a[0] - b[0]).hypot(a[1] - b[1]) < 0.01
        })
}

fn centroid(poly: &[P2]) -> P2 {
    let n = poly.len().max(1) as f64;
    let s = poly
        .iter()
        .fold([0.0, 0.0], |a, p| [a[0] + p[0], a[1] + p[1]]);
    [s[0] / n, s[1] / n]
}

/// Ordnet die Objekte eines Blocks (oder einer Teilgruppe) einem Teil zu.
fn piece_from(ents: &[Ent], scale: f64) -> Option<DxfPiece> {
    let sc = |p: P2| [p[0] * scale, p[1] * scale];
    let mut pc = DxfPiece {
        quantity: 1,
        ..Default::default()
    };
    let mut cuts: Vec<Vec<P2>> = Vec::new();
    let mut sews: Vec<Vec<P2>> = Vec::new();
    let mut size_texts: Vec<String> = Vec::new();
    for e in ents {
        let layer = e.layer();
        match e {
            Ent::Poly { pts, closed, .. } => {
                let pts: Vec<P2> = pts.iter().map(|p| sc(*p)).collect();
                let ring = closed_or_ring(&pts, *closed);
                match layer {
                    "1" if ring => cuts.push(ccw(pts)),
                    "14" if ring => sews.push(ccw(pts)),
                    "14" | "8" | "1" => pc.internal_lines.push(pts),
                    "11" if ring => pc.cutouts.push(ccw(pts)),
                    "7" if pts.len() >= 2 => {
                        pc.grain = Some([pts[0], pts[pts.len() - 1]]);
                    }
                    "6" if pts.len() >= 2 => {
                        pc.mirror = Some([pts[0], pts[pts.len() - 1]]);
                    }
                    "4" if pts.len() >= 2 => pc.notches.push([pts[0], pts[1]]),
                    _ => {}
                }
            }
            Ent::Line { a, b, .. } => {
                let (a, b) = (sc(*a), sc(*b));
                match layer {
                    "4" => pc.notches.push([a, b]),
                    "7" => pc.grain = Some([a, b]),
                    "6" => pc.mirror = Some([a, b]),
                    "8" | "14" | "1" => pc.internal_lines.push(vec![a, b]),
                    _ => {}
                }
            }
            Ent::Point { at, .. } => {
                let at = sc(*at);
                match layer {
                    "2" => pc.turn_points.push(at),
                    "3" => pc.curve_points.push(at),
                    "13" => pc.drill_holes.push(at),
                    _ => {}
                }
            }
            Ent::Text { at, text, .. } => {
                if let Some(v) = field(text, "Piece Name") {
                    pc.name = v.to_string();
                } else if let Some(v) = field(text, "Size") {
                    size_texts.push(v.to_string());
                } else if let Some(v) = field(text, "Material") {
                    pc.material = v.to_string();
                } else if let Some(v) = field(text, "Quantity") {
                    pc.quantity = v.parse().unwrap_or(1).max(1);
                } else if let Some(n) = rule_mark(text) {
                    pc.rule_marks.push((sc(*at), n));
                }
            }
            Ent::Insert { .. } => {}
        }
    }
    if cuts.is_empty() {
        // Ohne Schnittkante: die Nählinie ist die Kontur
        if sews.is_empty() {
            return None;
        }
        cuts = std::mem::take(&mut sews);
    }
    // Größen: jede Schnittkante ist eine Größe, klein nach groß; Nählinie je
    // Größe ist die größte, die innerhalb liegt.
    let area = |p: &Vec<P2>| signed_area(p).abs();
    cuts.sort_by(|a, b| area(a).total_cmp(&area(b)));
    sews.sort_by(|a, b| area(a).total_cmp(&area(b)));
    let mut used = vec![false; sews.len()];
    for (k, cut) in cuts.iter().enumerate() {
        let sew = if sews.len() == cuts.len() {
            used[k] = true;
            Some(sews[k].clone())
        } else {
            let mut best: Option<usize> = None;
            for (j, s) in sews.iter().enumerate() {
                if used[j] || area(s) > area(cut) + 1e-6 {
                    continue;
                }
                if !point_in_polygon(centroid(s), cut) {
                    continue;
                }
                if best.is_none_or(|b| area(s) > area(&sews[b])) {
                    best = Some(j);
                }
            }
            best.map(|j| {
                used[j] = true;
                sews[j].clone()
            })
        };
        pc.sizes.push(DxfSize {
            size: String::new(),
            cut: cut.clone(),
            sew,
        });
    }
    // Größennamen: so viele „Size:“-Texte wie Kanten → der Reihe nach
    if size_texts.len() == pc.sizes.len() {
        for (s, n) in pc.sizes.iter_mut().zip(size_texts) {
            s.size = n;
        }
    } else if pc.sizes.len() == 1
        && let Some(n) = size_texts.first()
    {
        pc.sizes[0].size = n.clone();
    }
    Some(pc)
}

/// Einheitenfaktor nach mm aus Kopf und Beschriftung.
fn unit_scale(p: &[(i32, String)], texts: &[String]) -> f64 {
    for t in texts {
        if let Some(v) = field(t, "Units") {
            let v = v.to_ascii_uppercase();
            if v.starts_with("ENGLISH") || v.starts_with("INCH") {
                return 25.4;
            }
            if v.starts_with("METRIC") || v.starts_with("MM") {
                return 1.0;
            }
            if v.starts_with("CM") {
                return 10.0;
            }
        }
    }
    // $INSUNITS: 1 Zoll, 4 mm, 5 cm
    for w in p.windows(2) {
        if w[0].0 == 9 && w[0].1.trim() == "$INSUNITS" && w[1].0 == 70 {
            return match w[1].1.trim() {
                "1" => 25.4,
                "5" => 10.0,
                "6" => 1000.0,
                _ => 1.0,
            };
        }
    }
    1.0
}

fn transform(e: &Ent, base: P2, at: P2, scale: P2, rot: f64) -> Ent {
    let (s, c) = rot.to_radians().sin_cos();
    e.map(&move |p| {
        let x = (p[0] - base[0]) * scale[0];
        let y = (p[1] - base[1]) * scale[1];
        [at[0] + c * x - s * y, at[1] + s * x + c * y]
    })
}

/// Liest eine Schnitt-DXF-Datei.
pub fn read_dxf(bytes: &[u8]) -> Result<DxfPattern, String> {
    if bytes.starts_with(b"AutoCAD Binary DXF") {
        return Err(
            "Binäre DXF-Dateien werden nicht gelesen; bitte als ASCII-DXF speichern".into(),
        );
    }
    let text = decode(bytes);
    let p = pairs(&text)?;
    let mut out = DxfPattern::default();
    let mut blocks: Vec<Block> = Vec::new();
    let mut entities: Vec<Ent> = Vec::new();
    let mut i = 0;
    while i < p.len() {
        if p[i].0 == 0 && p[i].1.trim() == "SECTION" && i + 1 < p.len() {
            let name = p[i + 1].1.trim().to_string();
            i += 2;
            match name.as_str() {
                "BLOCKS" => {
                    while i < p.len() && !(p[i].0 == 0 && p[i].1.trim() == "ENDSEC") {
                        if p[i].0 == 0 && p[i].1.trim() == "BLOCK" {
                            i += 1;
                            let s = i;
                            while i < p.len() && p[i].0 != 0 {
                                i += 1;
                            }
                            let g = &p[s..i];
                            let get =
                                |c: i32| g.iter().find(|(k, _)| *k == c).map(|(_, v)| v.trim());
                            let name = get(2).unwrap_or("").to_string();
                            let base = [
                                get(10).map(num).unwrap_or(0.0),
                                get(20).map(num).unwrap_or(0.0),
                            ];
                            let ents = read_entities(&p, &mut i, &mut out.warnings);
                            // ENDBLK überspringen
                            i += 1;
                            blocks.push(Block { name, base, ents });
                        } else {
                            i += 1;
                        }
                    }
                }
                "ENTITIES" => {
                    entities = read_entities(&p, &mut i, &mut out.warnings);
                }
                _ => {
                    while i < p.len() && !(p[i].0 == 0 && p[i].1.trim() == "ENDSEC") {
                        i += 1;
                    }
                }
            }
        }
        i += 1;
    }
    if entities.is_empty() && blocks.is_empty() {
        return Err("Die Datei enthält keine Zeichnung".into());
    }
    // Kopfangaben stehen als Text in ENTITIES (manche Programme auch in Blöcken)
    let texts: Vec<String> = entities
        .iter()
        .chain(blocks.iter().flat_map(|b| b.ents.iter()))
        .filter_map(|e| match e {
            Ent::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    for t in &texts {
        if let Some(v) = field(t, "Style Name") {
            out.style = v.to_string();
        } else if let Some(v) = field(t, "Sample Size") {
            out.sample_size = Some(v.to_string());
        } else if let Some(v) = field(t, "Grade Rule Table") {
            out.rule_table = Some(v.to_string());
        }
    }
    let scale = unit_scale(&p, &texts);

    // Teile aus eingefügten Blöcken
    let mut groups: Vec<Vec<Ent>> = Vec::new();
    let mut inserted = false;
    for e in &entities {
        if let Ent::Insert {
            name,
            at,
            scale: s,
            rot,
        } = e
            && let Some(b) = blocks.iter().find(|b| &b.name == name)
        {
            inserted = true;
            if b.name.starts_with('*') {
                continue;
            }
            groups.push(
                b.ents
                    .iter()
                    .filter(|e| !matches!(e, Ent::Insert { .. }))
                    .map(|e| transform(e, b.base, *at, *s, *rot))
                    .collect(),
            );
        }
    }
    if !inserted {
        // Blöcke ohne Einfügung: an Ort und Stelle
        for b in blocks.iter().filter(|b| !b.name.starts_with('*')) {
            if b.ents.iter().any(|e| matches!(e, Ent::Poly { .. })) {
                groups.push(b.ents.clone());
            }
        }
    }
    // Lose Objekte: geschlossene Kanten auf Ebene 1 bilden Teile, der Rest
    // gehört zu dem Teil, in dem er liegt.
    let loose: Vec<&Ent> = entities
        .iter()
        .filter(|e| !matches!(e, Ent::Insert { .. }))
        .collect();
    let mut outlines: Vec<Vec<P2>> = loose
        .iter()
        .filter_map(|e| match e {
            Ent::Poly { layer, pts, closed } if layer == "1" && closed_or_ring(pts, *closed) => {
                Some(pts.clone())
            }
            _ => None,
        })
        .collect();
    // ineinanderliegende Kanten (Größensatz) zum größten Umriss
    outlines.sort_by(|a, b| signed_area(b).abs().total_cmp(&signed_area(a).abs()));
    let mut roots: Vec<Vec<P2>> = Vec::new();
    for o in outlines {
        if !roots.iter().any(|r| point_in_polygon(centroid(&o), r)) {
            roots.push(o);
        }
    }
    let first_loose = groups.len();
    groups.extend(roots.iter().map(|_| Vec::new()));
    for e in loose {
        let anchor = match e {
            Ent::Poly { pts, .. } => centroid(pts),
            Ent::Line { a, b, .. } => [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
            Ent::Point { at, .. } | Ent::Text { at, .. } => *at,
            Ent::Insert { .. } => continue,
        };
        // Punkte auf der Kante gelten als innen
        let hit = roots.iter().position(|r| {
            point_in_polygon(anchor, r) || gs_model::geometry::dist_to_polygon(anchor, r) < 0.5
        });
        if let Some(k) = hit {
            groups[first_loose + k].push(e.clone());
        }
    }

    let mut pieces: Vec<DxfPiece> = groups.iter().filter_map(|g| piece_from(g, scale)).collect();
    // Ein Block je Größe: gleiche Teilbezeichnung zusammenführen
    let mut merged: Vec<DxfPiece> = Vec::new();
    for pc in pieces.drain(..) {
        let same = merged.iter_mut().find(|m| {
            !pc.name.is_empty()
                && m.name == pc.name
                && pc.sizes.len() == 1
                && !pc.sizes[0].size.is_empty()
                && !m.sizes.iter().any(|s| s.size == pc.sizes[0].size)
        });
        match same {
            Some(m) => m.sizes.extend(pc.sizes),
            None => merged.push(pc),
        }
    }
    for (k, pc) in merged.iter_mut().enumerate() {
        if pc.name.is_empty() {
            pc.name = format!("Teil {}", k + 1);
        }
    }
    out.pieces = merged;
    if out.pieces.is_empty() {
        return Err("Keine Schnittteile gefunden (keine geschlossene Kante auf Ebene 1)".into());
    }
    Ok(out)
}
