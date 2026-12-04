//! Gradiertabelle im AAMA-Format (`.rul`, Textdatei neben der DXF-Datei).
//!
//! Aufbau: Kopfzeilen `UNITS:`, `GRADE RULE TABLE:`, `NUMBER OF SIZES:`,
//! `SIZE LIST:`, `SAMPLE SIZE:`, dann je Regel `RULE: DELTA n` mit einem
//! x,y-Paar je Größe (Verschiebung gegenüber der Grundgröße), Ende mit `END`.
//! In der DXF-Datei trägt ein Punkt seine Regel als Text `# n`.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuleTable {
    pub name: String,
    pub sizes: Vec<String>,
    pub sample: Option<String>,
    /// Regeln nach Nummer: je Größe (dx, dy) in mm gegenüber der Grundgröße.
    pub rules: Vec<(u32, Vec<[f64; 2]>)>,
}

impl RuleTable {
    pub fn rule(&self, n: u32) -> Option<&[[f64; 2]]> {
        self.rules
            .iter()
            .find(|(k, _)| *k == n)
            .map(|(_, v)| v.as_slice())
    }
    pub fn sample_index(&self) -> Option<usize> {
        let s = self.sample.as_ref()?;
        self.sizes.iter().position(|n| n == s)
    }
}

fn key<'a>(line: &'a str, k: &str) -> Option<&'a str> {
    let (a, b) = line.split_once(':')?;
    a.trim().eq_ignore_ascii_case(k).then(|| b.trim())
}

/// Liest eine Gradiertabelle; Einheiten werden nach mm umgerechnet.
pub fn read_rul(text: &str) -> Result<RuleTable, String> {
    let mut t = RuleTable::default();
    let mut scale = 1.0;
    let mut current: Option<(u32, Vec<f64>)> = None;
    let flush = |cur: &mut Option<(u32, Vec<f64>)>, t: &mut RuleTable, scale: f64| {
        if let Some((n, v)) = cur.take() {
            let pairs = v
                .chunks_exact(2)
                .map(|c| [c[0] * scale, c[1] * scale])
                .collect();
            t.rules.push((n, pairs));
        }
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(v) = key(line, "UNITS") {
            scale = if v.to_ascii_uppercase().starts_with("ENGLISH") {
                25.4
            } else {
                1.0
            };
        } else if let Some(v) = key(line, "GRADE RULE TABLE") {
            t.name = v.to_string();
        } else if let Some(v) = key(line, "SIZE LIST") {
            t.sizes = v.split_whitespace().map(str::to_string).collect();
        } else if let Some(v) = key(line, "SAMPLE SIZE") {
            t.sample = Some(v.to_string());
        } else if let Some(v) = key(line, "RULE") {
            flush(&mut current, &mut t, scale);
            let n = v
                .split_whitespace()
                .filter_map(|w| w.parse::<u32>().ok())
                .next_back()
                .ok_or_else(|| format!("Regel ohne Nummer: „{line}“"))?;
            current = Some((n, Vec::new()));
        } else if line.eq_ignore_ascii_case("END") {
            flush(&mut current, &mut t, scale);
        } else if let Some((_, vals)) = current.as_mut() {
            for w in line.split([',', ' ', '\t']).filter(|w| !w.is_empty()) {
                vals.push(
                    w.parse()
                        .map_err(|_| format!("Zahl erwartet in Regel: „{line}“"))?,
                );
            }
        }
    }
    flush(&mut current, &mut t, scale);
    if t.sizes.is_empty() && t.rules.is_empty() {
        return Err("Keine Gradiertabelle (SIZE LIST und RULE fehlen)".into());
    }
    if t.sizes.is_empty() {
        let n = t.rules.first().map_or(0, |r| r.1.len());
        t.sizes = (1..=n).map(|k| k.to_string()).collect();
    }
    Ok(t)
}

/// Schreibt eine Gradiertabelle (Millimeter).
pub fn write_rul(t: &RuleTable) -> String {
    let mut s = String::new();
    s.push_str("UNITS: METRIC\r\n");
    s.push_str(&format!("GRADE RULE TABLE: {}\r\n", t.name));
    s.push_str(&format!("NUMBER OF SIZES: {}\r\n", t.sizes.len()));
    s.push_str(&format!("SIZE LIST: {}\r\n", t.sizes.join(" ")));
    if let Some(sample) = &t.sample {
        s.push_str(&format!("SAMPLE SIZE: {sample}\r\n"));
    }
    for (n, d) in &t.rules {
        s.push_str(&format!("RULE: DELTA {n}\r\n"));
        let vals: Vec<String> = d
            .iter()
            .map(|v| format!("{:.3},{:.3}", v[0], v[1]))
            .collect();
        for chunk in vals.chunks(5) {
            s.push_str(&chunk.join(", "));
            s.push_str("\r\n");
        }
    }
    s.push_str("END\r\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hin_und_zurueck() {
        let t = RuleTable {
            name: "Test".into(),
            sizes: vec!["S".into(), "M".into(), "L".into()],
            sample: Some("M".into()),
            rules: vec![
                (1, vec![[-5.0, -2.5], [0.0, 0.0], [5.0, 2.5]]),
                (7, vec![[0.0, -3.0], [0.0, 0.0], [0.0, 3.25]]),
            ],
        };
        let r = read_rul(&write_rul(&t)).unwrap();
        assert_eq!(r, t);
        assert_eq!(r.sample_index(), Some(1));
    }
}
