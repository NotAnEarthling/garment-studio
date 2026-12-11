//! Schnitte aus PDF und Illustrator-Dateien (PDF-kompatibles `.ai`) einlesen.
//!
//! Gelesen werden die Vektorpfade aller Inhaltsströme (`m l c v y h re`,
//! Transformation über `cm`, `q`/`Q`), auch in Objektströmen und mit
//! Flate-Kompression. Mehrere Seiten werden nebeneinander gelegt. Die Linien
//! gehen dann durch dieselbe Teileerkennung wie Plotterdateien. Kacheln, die
//! zum Zusammenkleben gedacht sind, werden nicht wieder zusammengesetzt; für den
//! Austausch eignet sich ein PDF mit einem großen Blatt.

use super::hpgl::lines_to_dxf;
use gs_model::geometry::P2;

const PT_MM: f64 = 25.4 / 72.0;

/// Wörterbuch-Text vor einem Strom und der (entpackte) Strominhalt.
fn streams(b: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(off) = find(&b[i..], b"stream") {
        let s = i + off;
        // „endstream“ selbst überspringen
        if s >= 3 && &b[s - 3..s] == b"end" {
            i = s + 6;
            continue;
        }
        // Wörterbuch: letztes „<<“ vor dem Strom bis „>>“
        let head_start = rfind(&b[..s], b"obj").map_or(0, |p| p + 3);
        let dict = String::from_utf8_lossy(&b[head_start..s]).to_string();
        let mut d = s + 6;
        if b.get(d) == Some(&b'\r') {
            d += 1;
        }
        if b.get(d) == Some(&b'\n') {
            d += 1;
        }
        let Some(e) = find(&b[d..], b"endstream") else {
            break;
        };
        let mut raw = &b[d..d + e];
        while raw.last().is_some_and(|c| *c == b'\n' || *c == b'\r') {
            raw = &raw[..raw.len() - 1];
        }
        let data = if dict.contains("/FlateDecode") {
            miniz_oxide::inflate::decompress_to_vec_zlib(raw).unwrap_or_default()
        } else if dict.contains("/Filter") {
            Vec::new()
        } else {
            raw.to_vec()
        };
        out.push((dict, data));
        i = d + e + 9;
    }
    out
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

fn rfind(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).rposition(|w| w == n)
}

#[derive(Clone, Copy)]
struct M([f64; 6]);

impl M {
    const ID: M = M([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    fn mul(self, o: M) -> M {
        // self danach o (PDF: neue CTM = m × alte CTM)
        let [a, b, c, d, e, f] = self.0;
        let [a2, b2, c2, d2, e2, f2] = o.0;
        M([
            a * a2 + b * c2,
            a * b2 + b * d2,
            c * a2 + d * c2,
            c * b2 + d * d2,
            e * a2 + f * c2 + e2,
            e * b2 + f * d2 + f2,
        ])
    }
    fn apply(self, p: P2) -> P2 {
        let [a, b, c, d, e, f] = self.0;
        [a * p[0] + c * p[1] + e, b * p[0] + d * p[1] + f]
    }
}

/// Pfade eines Inhaltsstroms in Punkten (pt), nach der Transformation.
#[cfg(test)]
fn paths(content: &[u8]) -> Vec<Vec<P2>> {
    paths_with(content, M::ID, &mut |_, _| Vec::new())
}

/// Wie [`paths`], beginnt mit `ctm0` und zeichnet bei `/Name Do` das, was
/// `on_do` für diesen Namen und die aktuelle Transformation liefert
/// (Formular-Objekte).
fn paths_with(
    content: &[u8],
    ctm0: M,
    on_do: &mut dyn FnMut(&str, M) -> Vec<Vec<P2>>,
) -> Vec<Vec<P2>> {
    let text = String::from_utf8_lossy(content);
    let mut out: Vec<Vec<P2>> = Vec::new();
    let mut stack: Vec<f64> = Vec::new();
    let mut last_name: Option<String> = None;
    let mut ctm = ctm0;
    let mut saved: Vec<M> = Vec::new();
    let mut sub: Vec<P2> = Vec::new();
    let mut subs: Vec<Vec<P2>> = Vec::new();
    let mut cur: P2 = [0.0, 0.0];
    let mut chars = text.char_indices().peekable();
    let bytes = text.as_bytes();
    let flush_sub = |sub: &mut Vec<P2>, subs: &mut Vec<Vec<P2>>| {
        if sub.len() >= 2 {
            subs.push(std::mem::take(sub));
        } else {
            sub.clear();
        }
    };
    while let Some((i, c)) = chars.next() {
        match c {
            '%' => {
                while chars.peek().is_some_and(|(_, c)| *c != '\n' && *c != '\r') {
                    chars.next();
                }
            }
            '(' => {
                // Zeichenkette überspringen (mit Klammerebenen und Escapes)
                let mut depth = 1;
                while let Some((_, c)) = chars.next() {
                    match c {
                        '\\' => {
                            chars.next();
                        }
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                stack.clear();
            }
            '[' | ']' | '<' | '>' | '{' | '}' | '/' => {
                if c == '/' {
                    let mut name = String::new();
                    while let Some((_, d)) = chars
                        .peek()
                        .filter(|(_, c)| !c.is_whitespace() && !"/[]()<>{}".contains(*c))
                    {
                        name.push(*d);
                        chars.next();
                    }
                    last_name = Some(name);
                }
                if c == '<' && chars.peek().is_some_and(|(_, c)| *c != '<') {
                    while chars.peek().is_some_and(|(_, c)| *c != '>') {
                        chars.next();
                    }
                }
            }
            c if c.is_whitespace() => {}
            _ => {
                let start = i;
                let mut end = i + c.len_utf8();
                while let Some((j, d)) = chars.peek() {
                    if d.is_whitespace() || "/[]()<>{}%".contains(*d) {
                        break;
                    }
                    end = *j + d.len_utf8();
                    chars.next();
                }
                let w = &text[start..end];
                if let Ok(v) = w.parse::<f64>() {
                    stack.push(v);
                    continue;
                }
                let _ = bytes;
                let n = stack.len();
                let arg = |k: usize| stack[n - k];
                match w {
                    "q" => saved.push(ctm),
                    "Q" => ctm = saved.pop().unwrap_or(ctm0),
                    "Do" => {
                        if let Some(name) = last_name.take() {
                            out.extend(on_do(&name, ctm));
                        }
                    }
                    "cm" if n >= 6 => {
                        let m = M([arg(6), arg(5), arg(4), arg(3), arg(2), arg(1)]);
                        ctm = m.mul(ctm);
                    }
                    "m" if n >= 2 => {
                        flush_sub(&mut sub, &mut subs);
                        cur = [arg(2), arg(1)];
                        sub.push(ctm.apply(cur));
                    }
                    "l" if n >= 2 => {
                        cur = [arg(2), arg(1)];
                        sub.push(ctm.apply(cur));
                    }
                    "c" | "v" | "y" => {
                        let (p1, p2, p3) = match (w, n) {
                            ("c", n) if n >= 6 => {
                                ([arg(6), arg(5)], [arg(4), arg(3)], [arg(2), arg(1)])
                            }
                            ("v", n) if n >= 4 => (cur, [arg(4), arg(3)], [arg(2), arg(1)]),
                            ("y", n) if n >= 4 => {
                                ([arg(4), arg(3)], [arg(2), arg(1)], [arg(2), arg(1)])
                            }
                            _ => {
                                stack.clear();
                                continue;
                            }
                        };
                        let p0 = cur;
                        for k in 1..=16 {
                            let t = k as f64 / 16.0;
                            let u = 1.0 - t;
                            let q = [
                                u * u * u * p0[0]
                                    + 3.0 * u * u * t * p1[0]
                                    + 3.0 * u * t * t * p2[0]
                                    + t * t * t * p3[0],
                                u * u * u * p0[1]
                                    + 3.0 * u * u * t * p1[1]
                                    + 3.0 * u * t * t * p2[1]
                                    + t * t * t * p3[1],
                            ];
                            sub.push(ctm.apply(q));
                        }
                        cur = p3;
                    }
                    "h" => {
                        if let Some(f) = sub.first().copied() {
                            sub.push(f);
                        }
                    }
                    "re" if n >= 4 => {
                        flush_sub(&mut sub, &mut subs);
                        let (x, y, w, h) = (arg(4), arg(3), arg(2), arg(1));
                        let r = [[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]];
                        subs.push(r.iter().map(|p| ctm.apply(*p)).collect());
                    }
                    "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
                        if (w == "s" || w == "b" || w == "b*") && !sub.is_empty() {
                            sub.push(sub[0]);
                        }
                        flush_sub(&mut sub, &mut subs);
                        out.append(&mut subs);
                    }
                    "n" => {
                        sub.clear();
                        subs.clear();
                    }
                    _ => {}
                }
                stack.clear();
            }
        }
    }
    out
}

/// Ersatzweg ohne Seitenbaum: jeder Zeichenstrom für sich, ohne
/// Formular-Objekte aufzulösen.
fn stream_drawings(bytes: &[u8]) -> Vec<Vec<Vec<P2>>> {
    streams(bytes)
        .into_iter()
        .filter(|(dict, data)| {
            !data.is_empty()
                && ![
                    "/Image",
                    "/XRef",
                    "/ObjStm",
                    "/FontFile",
                    "/Length1",
                    "/Type1C",
                    "/OpenType",
                    "/Metadata",
                ]
                .iter()
                .any(|k| dict.contains(k))
        })
        .map(|(_, data)| paths_with(&data, M::ID, &mut |_, _| Vec::new()))
        .collect()
}

/// Ein PDF-Objekt: Wörterbuch-Text und (entpackter) Strom.
struct Obj {
    dict: String,
    data: Vec<u8>,
}

/// Alle Objekte „n g obj … endobj“ der Datei (ohne Objektströme).
fn objects(b: &[u8]) -> std::collections::BTreeMap<u32, Obj> {
    let mut out = std::collections::BTreeMap::new();
    let mut i = 0;
    while let Some(off) = find(&b[i..], b" obj") {
        let at = i + off;
        i = at + 4;
        // Objektnummer und Generation davor
        let head = &b[at.saturating_sub(24)..at];
        let text = String::from_utf8_lossy(head);
        let mut nums = text.split_whitespace().rev();
        let (Some(_gen), Some(num)) = (nums.next(), nums.next()) else {
            continue;
        };
        let Ok(num) = num
            .trim_start_matches(|c: char| !c.is_ascii_digit())
            .parse::<u32>()
        else {
            continue;
        };
        let body = at + 4;
        let end_obj = find(&b[body..], b"endobj").map_or(b.len(), |e| body + e);
        let stream_at = find(&b[body..end_obj], b"stream").map(|s| body + s);
        let (dict, data, next) = match stream_at {
            Some(s) => {
                let dict = String::from_utf8_lossy(&b[body..s]).to_string();
                let mut d = s + 6;
                if b.get(d) == Some(&b'\r') {
                    d += 1;
                }
                if b.get(d) == Some(&b'\n') {
                    d += 1;
                }
                let e = find(&b[d..], b"endstream").map_or(b.len(), |e| d + e);
                let mut raw = &b[d..e];
                while raw.last().is_some_and(|c| *c == b'\n' || *c == b'\r') {
                    raw = &raw[..raw.len() - 1];
                }
                let data = if dict.contains("/FlateDecode") {
                    miniz_oxide::inflate::decompress_to_vec_zlib(raw).unwrap_or_default()
                } else if dict.contains("/Filter") {
                    Vec::new()
                } else {
                    raw.to_vec()
                };
                let next = find(&b[e..], b"endobj").map_or(b.len(), |x| e + x + 6);
                (dict, data, next)
            }
            None => (
                String::from_utf8_lossy(&b[body..end_obj]).to_string(),
                Vec::new(),
                end_obj + 6,
            ),
        };
        out.insert(num, Obj { dict, data });
        i = next.max(i);
    }
    out
}

/// Text nach `/Key` (ohne den Schlüssel), bis zum Ende des Wörterbuchs.
fn after_key<'a>(dict: &'a str, key: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(p) = dict[from..].find(key) {
        let s = from + p + key.len();
        // ganzer Name, nicht nur Anfang eines längeren
        if dict[s..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        {
            from = s;
            continue;
        }
        return Some(&dict[s..]);
    }
    None
}

/// Verweis „n 0 R“ am Anfang von `s`.
fn leading_ref(s: &str) -> Option<u32> {
    let mut it = s.split_whitespace();
    let n = it.next()?.parse().ok()?;
    it.next()?.parse::<u32>().ok()?;
    (it.next()?.starts_with('R')).then_some(n)
}

/// Alle Verweise in einem Feld „[a 0 R b 0 R]“ oder ein einzelner.
fn refs_at(s: &str) -> Vec<u32> {
    let s = s.trim_start();
    if let Some(rest) = s.strip_prefix('[') {
        let body = &rest[..rest.find(']').unwrap_or(rest.len())];
        let t: Vec<&str> = body.split_whitespace().collect();
        t.windows(3)
            .filter(|w| w[2] == "R")
            .filter_map(|w| w[0].parse().ok())
            .collect()
    } else {
        leading_ref(s).into_iter().collect()
    }
}

/// Unterwörterbuch „<< … >>“ am Anfang von `s` (mit Verschachtelung).
fn sub_dict(s: &str) -> Option<&str> {
    let s = s.trim_start();
    if !s.starts_with("<<") {
        return None;
    }
    let mut depth = 0;
    let b = s.as_bytes();
    let mut k = 0;
    while k + 1 < b.len() {
        if &b[k..k + 2] == b"<<" {
            depth += 1;
            k += 2;
        } else if &b[k..k + 2] == b">>" {
            depth -= 1;
            k += 2;
            if depth == 0 {
                return Some(&s[2..k - 2]);
            }
        } else {
            k += 1;
        }
    }
    None
}

/// Wörterbuch unter `key`: direkt oder über einen Verweis.
fn dict_at<'a>(
    dict: &'a str,
    key: &str,
    objs: &'a std::collections::BTreeMap<u32, Obj>,
) -> Option<&'a str> {
    let s = after_key(dict, key)?;
    if let Some(d) = sub_dict(s) {
        return Some(d);
    }
    let r = leading_ref(s)?;
    let o = objs.get(&r)?;
    sub_dict(&o.dict).or(Some(o.dict.as_str()))
}

/// Namen → Objektnummer aus einem /XObject-Wörterbuch.
fn xobjects(res: &str, objs: &std::collections::BTreeMap<u32, Obj>) -> Vec<(String, u32)> {
    let Some(x) = dict_at(res, "/XObject", objs) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for part in x.split('/').skip(1) {
        let name: String = part
            .chars()
            .take_while(|c| !c.is_whitespace() && !"<>[]()".contains(*c))
            .collect();
        if let Some(r) = leading_ref(&part[name.len()..]) {
            out.push((name, r));
        }
    }
    out
}

/// Zahlenfeld „[a b c d e f]“ als Matrix.
fn matrix_at(dict: &str) -> M {
    let Some(s) = after_key(dict, "/Matrix") else {
        return M::ID;
    };
    let s = s.trim_start();
    let Some(body) = s.strip_prefix('[').and_then(|r| r.split(']').next()) else {
        return M::ID;
    };
    let v: Vec<f64> = body
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    if v.len() == 6 {
        M([v[0], v[1], v[2], v[3], v[4], v[5]])
    } else {
        M::ID
    }
}

/// Zeichnet einen Inhaltsstrom und löst darin Formular-Objekte auf.
fn draw(
    content: &[u8],
    ctm: M,
    res: &str,
    objs: &std::collections::BTreeMap<u32, Obj>,
    depth: usize,
) -> Vec<Vec<P2>> {
    let names = xobjects(res, objs);
    paths_with(content, ctm, &mut |name, at| {
        if depth > 12 {
            return Vec::new();
        }
        let Some(o) = names
            .iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, r)| objs.get(r))
        else {
            return Vec::new();
        };
        if !o.dict.contains("/Form") {
            return Vec::new();
        }
        let own = dict_at(&o.dict, "/Resources", objs).unwrap_or(res);
        draw(&o.data, matrix_at(&o.dict).mul(at), own, objs, depth + 1)
    })
}

/// Zeichnungen aller Seiten in Seitenreihenfolge, mit Formular-Objekten.
/// `None`, wenn kein Seitenbaum lesbar ist (z. B. in Objektströmen).
fn page_drawings(bytes: &[u8]) -> Option<Vec<Vec<Vec<P2>>>> {
    let objs = objects(bytes);
    let is_type = |d: &str, t: &str| {
        after_key(d, "/Type").is_some_and(|s| {
            let s = s.trim_start();
            s.starts_with(t) && !s[t.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())
        })
    };
    // Wurzeln des Seitenbaums: /Pages ohne /Parent
    let roots: Vec<u32> = objs
        .iter()
        .filter(|(_, o)| is_type(&o.dict, "/Pages") && after_key(&o.dict, "/Parent").is_none())
        .map(|(n, _)| *n)
        .collect();
    let mut pages = Vec::new();
    let mut todo: Vec<(u32, String)> = roots
        .into_iter()
        .rev()
        .map(|r| (r, String::new()))
        .collect();
    let mut guard = 0;
    while let Some((n, inherited)) = todo.pop() {
        guard += 1;
        if guard > 100_000 {
            break;
        }
        let Some(o) = objs.get(&n) else { continue };
        let res = dict_at(&o.dict, "/Resources", &objs)
            .map(str::to_string)
            .unwrap_or(inherited);
        if is_type(&o.dict, "/Pages") {
            let kids = after_key(&o.dict, "/Kids").map(refs_at).unwrap_or_default();
            for k in kids.into_iter().rev() {
                todo.push((k, res.clone()));
            }
        } else if is_type(&o.dict, "/Page") {
            let mut content = Vec::new();
            for c in after_key(&o.dict, "/Contents")
                .map(refs_at)
                .unwrap_or_default()
            {
                if let Some(co) = objs.get(&c) {
                    content.extend_from_slice(&co.data);
                    content.push(b'\n');
                }
            }
            pages.push(draw(&content, M::ID, &res, &objs, 0));
        }
    }
    (!pages.is_empty() && pages.iter().any(|p| !p.is_empty())).then_some(pages)
}

/// Liest die Vektorpfade einer PDF-/AI-Datei als Schnitt-DXF (mm).
pub fn pdf_to_dxf(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if !bytes.starts_with(b"%PDF") {
        return Err(
            "Keine PDF-Datei (ältere Illustrator-Dateien bitte als PDF-kompatibel speichern)"
                .into(),
        );
    }
    let pages = page_drawings(bytes).unwrap_or_else(|| stream_drawings(bytes));
    let mut lines: Vec<Vec<P2>> = Vec::new();
    let mut x_off = 0.0;
    for ps in pages {
        if ps.is_empty() {
            continue;
        }
        // jede Zeichnung (Seite) rechts neben die vorige
        let min_x = ps
            .iter()
            .flatten()
            .map(|p| p[0])
            .fold(f64::INFINITY, f64::min);
        let max_x = ps
            .iter()
            .flatten()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max);
        for p in ps {
            lines.push(
                p.iter()
                    .map(|q| [(q[0] - min_x) * PT_MM + x_off, q[1] * PT_MM])
                    .collect(),
            );
        }
        x_off += (max_x - min_x) * PT_MM + 50.0;
    }
    if lines.is_empty() {
        return Err("Die PDF-Datei enthält keine Vektorlinien".into());
    }
    // Rahmen (Rechteck, das mehrere geschlossene Linien umschließt) weglassen
    let closed = |l: &Vec<P2>| l.len() > 3 && gs_model::geometry::dist(l[0], l[l.len() - 1]) < 0.5;
    let is_rect = |l: &Vec<P2>| {
        closed(l)
            && l.len() <= 5
            && l.windows(2)
                .all(|w| (w[0][0] - w[1][0]).abs() < 0.01 || (w[0][1] - w[1][1]).abs() < 0.01)
    };
    let frames: Vec<usize> = (0..lines.len())
        .filter(|&k| {
            is_rect(&lines[k])
                && lines
                    .iter()
                    .enumerate()
                    .filter(|(j, l)| {
                        *j != k
                            && closed(l)
                            && gs_model::geometry::point_in_polygon(l[0], &lines[k])
                    })
                    .count()
                    >= 2
        })
        .collect();
    // Prüfquadrate (1 und 2 Zoll, 5 und 10 cm) und kleine Farbfelder der Legende
    let marker = |l: &Vec<P2>| {
        if !is_rect(l) {
            return false;
        }
        let b = gs_model::geometry::bounds(l);
        let (w, h) = (b.max_x - b.min_x, b.max_y - b.min_y);
        let square = (w - h).abs() < 0.5
            && [25.4, 50.0, 50.8, 100.0, 101.6]
                .iter()
                .any(|s| (w - s).abs() < 0.5);
        square || (w < 15.0 && h < 15.0)
    };
    let kept: Vec<Vec<P2>> = lines
        .into_iter()
        .enumerate()
        .filter(|(k, l)| !frames.contains(k) && !marker(l))
        .map(|(_, l)| l)
        .collect();
    lines_to_dxf(&kept, &[], true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pfade_mit_transformation_und_kurven() {
        let c = b"q 2 0 0 2 10 20 cm 0 0 m 72 0 l 72 72 l 0 72 l h S Q\n0 0 m 0 10 10 10 10 0 c S";
        let p = paths(c);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0][0], [10.0, 20.0]);
        assert_eq!(p[0][2], [154.0, 164.0]);
        assert_eq!(p[0][4], [10.0, 20.0]);
        assert_eq!(p[1].len(), 17);
        assert_eq!(p[1][16], [10.0, 0.0]);
    }
}
