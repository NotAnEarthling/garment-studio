//! Das Binärformat der Schnittdaten ist ein Baum aus benannten Werten.
//!
//! Aufbau (alle Zahlen Little Endian), aus eigenen Exporten abgeleitet:
//!
//! * **Tabelle** (Typ 0x16): `n: u8`, dann `n` Namenslängen (`u8`), `n`
//!   Typkennungen (`u8`), `n` Wertlängen (`u32`), danach je Eintrag Name und
//!   Wert hintereinander. Die ganze Datei ist eine solche Tabelle.
//! * **Liste** (Typ 0x14): `n: u32`; bei `n > 0` eine Typkennung für alle
//!   Elemente (`u8`), `n` Längen (`u32`) und die Werte.
//! * Alles andere ist ein Blattwert fester Bedeutung: 0x01 Wahrheitswert,
//!   0x04 `i32`, 0x05 `u32`, 0x06 `f32`, 0x0A/0x0B/0x0C Vektor aus 2/3/4 `f32`,
//!   0x0D/0x0E 3×3-/4×4-Matrix, 0x0F Text oder Bytes, 0x15 Feld fester
//!   Elementgröße (`n: u32`, Typ `u8`, Werte).
//!
//! Die Namen tragen ihren Typ als Vorsilbe (`f…`, `ui…`, `v2…`, `map…`,
//! `list…`). Texte stehen meist doppelt: als Latin-1 (`qsName`) und als UTF-8
//! (`qsNameUTF8`).

/// Typkennung einer Tabelle.
pub const MAP: u8 = 0x16;
/// Typkennung einer Liste.
pub const LIST: u8 = 0x14;

/// Knoten des Baums.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Map(Vec<(String, Node)>),
    List(u8, Vec<Node>),
    Value(u8, Vec<u8>),
}

/// Tiefe, ab der der Baum als beschädigt gilt.
const MAX_DEPTH: usize = 96;

/// Liest eine ganze Datei (oberste Ebene ist eine Tabelle).
pub fn parse(b: &[u8]) -> Result<Node, String> {
    parse_map(b, 0)
}

fn take<'a>(b: &'a [u8], o: &mut usize, n: usize) -> Result<&'a [u8], String> {
    let s = b
        .get(*o..o.checked_add(n).ok_or("Längenangabe zu groß")?)
        .ok_or("Daten abgeschnitten")?;
    *o += n;
    Ok(s)
}

fn u32s(b: &[u8], o: &mut usize, n: usize) -> Result<Vec<usize>, String> {
    let raw = take(b, o, n.checked_mul(4).ok_or("Längenangabe zu groß")?)?;
    Ok(raw
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize)
        .collect())
}

fn parse_map(b: &[u8], depth: usize) -> Result<Node, String> {
    if depth > MAX_DEPTH {
        return Err("Baum zu tief verschachtelt".into());
    }
    let mut o = 0;
    let n = *take(b, &mut o, 1)?.first().unwrap_or(&0) as usize;
    let lens = take(b, &mut o, n)?.to_vec();
    let types = take(b, &mut o, n)?.to_vec();
    let sizes = u32s(b, &mut o, n)?;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let name = String::from_utf8_lossy(take(b, &mut o, lens[i] as usize)?).into_owned();
        let v = take(b, &mut o, sizes[i])?;
        out.push((name, parse_value(types[i], v, depth + 1)?));
    }
    if o != b.len() {
        return Err("Tabelle hat überzählige Daten".into());
    }
    Ok(Node::Map(out))
}

fn parse_list(b: &[u8], depth: usize) -> Result<Node, String> {
    let mut o = 0;
    let n = u32s(b, &mut o, 1)?[0];
    if n == 0 {
        return Ok(Node::List(0, vec![]));
    }
    if n > b.len() {
        return Err("Liste mit unmöglicher Länge".into());
    }
    let t = take(b, &mut o, 1)?[0];
    let sizes = u32s(b, &mut o, n)?;
    let mut out = Vec::with_capacity(n);
    for s in sizes {
        out.push(parse_value(t, take(b, &mut o, s)?, depth + 1)?);
    }
    if o != b.len() {
        return Err("Liste hat überzählige Daten".into());
    }
    Ok(Node::List(t, out))
}

fn parse_value(t: u8, v: &[u8], depth: usize) -> Result<Node, String> {
    match t {
        MAP => parse_map(v, depth),
        LIST => parse_list(v, depth),
        _ => Ok(Node::Value(t, v.to_vec())),
    }
}

/// Schreibt einen Baum im selben Format (für Tests und spätere Ausgabe).
pub fn encode(n: &Node) -> Vec<u8> {
    match n {
        Node::Map(items) => {
            let mut head = vec![items.len() as u8];
            head.extend(items.iter().map(|(k, _)| k.len() as u8));
            head.extend(items.iter().map(|(_, v)| v.type_id()));
            let bodies: Vec<Vec<u8>> = items.iter().map(|(_, v)| encode(v)).collect();
            for b in &bodies {
                head.extend((b.len() as u32).to_le_bytes());
            }
            for ((k, _), b) in items.iter().zip(&bodies) {
                head.extend(k.as_bytes());
                head.extend(b);
            }
            head
        }
        Node::List(t, items) => {
            let mut head = (items.len() as u32).to_le_bytes().to_vec();
            if items.is_empty() {
                return head;
            }
            head.push(*t);
            let bodies: Vec<Vec<u8>> = items.iter().map(encode).collect();
            for b in &bodies {
                head.extend((b.len() as u32).to_le_bytes());
            }
            for b in bodies {
                head.extend(b);
            }
            head
        }
        Node::Value(_, v) => v.clone(),
    }
}

impl Node {
    pub fn type_id(&self) -> u8 {
        match self {
            Node::Map(_) => MAP,
            Node::List(..) => LIST,
            Node::Value(t, _) => *t,
        }
    }

    /// Wert unter `key` in einer Tabelle.
    pub fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Map(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// Weg durch mehrere Tabellen.
    pub fn path(&self, keys: &[&str]) -> Option<&Node> {
        keys.iter().try_fold(self, |n, k| n.get(k))
    }

    /// Elemente einer Liste (leer, wenn keine Liste).
    pub fn items(&self) -> &[Node] {
        match self {
            Node::List(_, v) => v,
            _ => &[],
        }
    }

    fn bytes(&self) -> Option<&[u8]> {
        match self {
            Node::Value(_, v) => Some(v),
            _ => None,
        }
    }

    fn f32s<const N: usize>(&self) -> Option<[f32; N]> {
        let b = self.bytes()?;
        if b.len() != 4 * N {
            return None;
        }
        let mut out = [0.0; N];
        for (o, c) in out.iter_mut().zip(b.chunks_exact(4)) {
            *o = f32::from_le_bytes([c[0], c[1], c[2], c[3]]);
        }
        Some(out)
    }

    pub fn as_f32(&self) -> Option<f32> {
        self.f32s::<1>().map(|v| v[0])
    }
    pub fn as_u32(&self) -> Option<u32> {
        let b: [u8; 4] = self.bytes()?.try_into().ok()?;
        Some(u32::from_le_bytes(b))
    }
    pub fn as_i32(&self) -> Option<i32> {
        self.as_u32().map(|v| v as i32)
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self.bytes()? {
            [b] => Some(*b != 0),
            _ => None,
        }
    }
    pub fn as_vec2(&self) -> Option<[f32; 2]> {
        self.f32s()
    }
    pub fn as_mat3(&self) -> Option<[f32; 9]> {
        self.f32s()
    }
    /// Packed `f32`-Folge (z. B. Netzpunkte).
    pub fn as_f32_array(&self) -> Option<Vec<f32>> {
        let b = self.bytes()?;
        (b.len() % 4 == 0).then(|| {
            b.chunks_exact(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect()
        })
    }
    /// Packed `u32`-Folge (z. B. Dreiecke).
    pub fn as_u32_array(&self) -> Option<Vec<u32>> {
        let b = self.bytes()?;
        (b.len() % 4 == 0).then(|| {
            b.chunks_exact(4)
                .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect()
        })
    }

    /// Text unter `key`: bevorzugt die UTF-8-Fassung `keyUTF8`, sonst Latin-1.
    pub fn text(&self, key: &str) -> Option<String> {
        if let Some(b) = self.get(&format!("{key}UTF8")).and_then(Node::bytes) {
            return Some(String::from_utf8_lossy(b).into_owned());
        }
        self.get(key)
            .and_then(Node::bytes)
            .map(|b| b.iter().map(|&c| c as char).collect())
    }
}

/// Bequeme Blattwerte zum Aufbauen von Bäumen.
pub mod build {
    use super::Node;

    pub fn map(items: Vec<(&str, Node)>) -> Node {
        Node::Map(items.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }
    pub fn list(t: u8, items: Vec<Node>) -> Node {
        Node::List(t, items)
    }
    pub fn maps(items: Vec<Node>) -> Node {
        Node::List(super::MAP, items)
    }
    pub fn boolean(v: bool) -> Node {
        Node::Value(0x01, vec![v as u8])
    }
    pub fn int(v: i32) -> Node {
        Node::Value(0x04, v.to_le_bytes().to_vec())
    }
    pub fn uint(v: u32) -> Node {
        Node::Value(0x05, v.to_le_bytes().to_vec())
    }
    pub fn float(v: f32) -> Node {
        Node::Value(0x06, v.to_le_bytes().to_vec())
    }
    pub fn vec2(v: [f32; 2]) -> Node {
        Node::Value(0x0A, v.iter().flat_map(|x| x.to_le_bytes()).collect())
    }
    pub fn mat3(v: [f32; 9]) -> Node {
        Node::Value(0x0D, v.iter().flat_map(|x| x.to_le_bytes()).collect())
    }
    pub fn text(v: &str) -> Node {
        Node::Value(0x0F, v.as_bytes().to_vec())
    }
    pub fn floats(v: &[f32]) -> Node {
        Node::Value(0x0F, v.iter().flat_map(|x| x.to_le_bytes()).collect())
    }
    pub fn uints(v: &[u32]) -> Node {
        Node::Value(0x0F, v.iter().flat_map(|x| x.to_le_bytes()).collect())
    }
}
