//! Das Dokumentformat `.pac`: Tabellen aus Schlüssel und typisiertem Wert.
//!
//! Tabelle: `n: u8`, `n` Schlüssellängen (u8), `n` Typkennungen (u8),
//! `n` Wertlängen (u32 LE), dann je Eintrag Schlüssel und Wert hintereinander.
//! Liste: `n: u32`, bei `n > 0` eine Typkennung (u8) für alle Elemente,
//! `n` Längen (u32), dann die Elemente. Alle übrigen Typen werden als Bytes
//! durchgereicht, damit Schreiben genau das Gelesene ergibt.

use crate::LibraryError;

pub const T_BOOL: u8 = 1;
pub const T_I32: u8 = 4;
pub const T_U32: u8 = 5;
pub const T_F32: u8 = 6;
pub const T_VEC2: u8 = 10;
pub const T_VEC3: u8 = 11;
pub const T_VEC4: u8 = 12;
pub const T_MAT3: u8 = 13;
pub const T_STRING: u8 = 15;
pub const T_LIST: u8 = 20;
pub const T_MAP: u8 = 22;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Map(Vec<(String, Value)>),
    /// Elementtyp (bei leerer Liste 0) und Elemente
    List(u8, Vec<Value>),
    /// Jeder andere Typ: Kennung und Rohbytes
    Raw(u8, Vec<u8>),
}

fn err(m: &str) -> LibraryError {
    LibraryError::new(format!("Dokument: {m}"))
}

pub fn parse(b: &[u8]) -> Result<Value, LibraryError> {
    parse_typed(T_MAP, b)
}

fn parse_typed(t: u8, b: &[u8]) -> Result<Value, LibraryError> {
    match t {
        T_MAP => parse_map(b),
        T_LIST => parse_list(b),
        _ => Ok(Value::Raw(t, b.to_vec())),
    }
}

fn take<'a>(b: &'a [u8], p: &mut usize, n: usize) -> Result<&'a [u8], LibraryError> {
    let s = b.get(*p..*p + n).ok_or_else(|| err("abgeschnitten"))?;
    *p += n;
    Ok(s)
}

fn parse_map(b: &[u8]) -> Result<Value, LibraryError> {
    let mut p = 0;
    let n = *b.first().ok_or_else(|| err("leere Tabelle"))? as usize;
    p += 1;
    let klen = take(b, &mut p, n)?.to_vec();
    let types = take(b, &mut p, n)?.to_vec();
    let mut sizes = Vec::with_capacity(n);
    for _ in 0..n {
        let s = take(b, &mut p, 4)?;
        sizes.push(u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize);
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let k = take(b, &mut p, klen[i] as usize)?;
        let key = String::from_utf8_lossy(k).into_owned();
        let v = take(b, &mut p, sizes[i])?;
        out.push((key, parse_typed(types[i], v)?));
    }
    if p != b.len() {
        return Err(err("Tabelle mit Restbytes"));
    }
    Ok(Value::Map(out))
}

fn parse_list(b: &[u8]) -> Result<Value, LibraryError> {
    let mut p = 0;
    let s = take(b, &mut p, 4)?;
    let n = u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize;
    if n == 0 {
        return if b.len() == 4 {
            Ok(Value::List(0, vec![]))
        } else {
            Err(err("leere Liste mit Restbytes"))
        };
    }
    let t = take(b, &mut p, 1)?[0];
    let mut sizes = Vec::with_capacity(n.min(1 << 20));
    for _ in 0..n {
        let s = take(b, &mut p, 4)?;
        sizes.push(u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize);
    }
    let mut out = Vec::with_capacity(n.min(1 << 20));
    for s in sizes {
        out.push(parse_typed(t, take(b, &mut p, s)?)?);
    }
    if p != b.len() {
        return Err(err("Liste mit Restbytes"));
    }
    Ok(Value::List(t, out))
}

pub fn write(v: &Value) -> Result<Vec<u8>, LibraryError> {
    let mut out = Vec::new();
    write_into(v, &mut out)?;
    Ok(out)
}

fn write_into(v: &Value, out: &mut Vec<u8>) -> Result<(), LibraryError> {
    match v {
        Value::Raw(_, b) => out.extend_from_slice(b),
        Value::Map(entries) => {
            if entries.len() > 255 {
                return Err(err("Tabelle mit mehr als 255 Einträgen"));
            }
            let vals: Vec<Vec<u8>> = entries
                .iter()
                .map(|(_, v)| write(v))
                .collect::<Result<_, _>>()?;
            out.push(entries.len() as u8);
            for (k, _) in entries {
                out.push(u8::try_from(k.len()).map_err(|_| err("Schlüssel zu lang"))?);
            }
            for (_, v) in entries {
                out.push(v.type_id());
            }
            for b in &vals {
                out.extend_from_slice(&(b.len() as u32).to_le_bytes());
            }
            for ((k, _), b) in entries.iter().zip(&vals) {
                out.extend_from_slice(k.as_bytes());
                out.extend_from_slice(b);
            }
        }
        Value::List(t, items) => {
            out.extend_from_slice(&(items.len() as u32).to_le_bytes());
            if items.is_empty() {
                return Ok(());
            }
            let vals: Vec<Vec<u8>> = items.iter().map(write).collect::<Result<_, _>>()?;
            out.push(*t);
            for b in &vals {
                out.extend_from_slice(&(b.len() as u32).to_le_bytes());
            }
            for b in &vals {
                out.extend_from_slice(b);
            }
        }
    }
    Ok(())
}

impl Value {
    pub fn type_id(&self) -> u8 {
        match self {
            Value::Map(_) => T_MAP,
            Value::List(..) => T_LIST,
            Value::Raw(t, _) => *t,
        }
    }
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Map(e) => e.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        match self {
            Value::Map(e) => e.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    /// Pfad aus Schlüsseln, z. B. `["mapPatternEditor", "mapPatternList"]`.
    pub fn at(&self, path: &[&str]) -> Option<&Value> {
        path.iter().try_fold(self, |v, k| v.get(k))
    }
    pub fn items(&self) -> &[Value] {
        match self {
            Value::List(_, i) => i,
            _ => &[],
        }
    }
    fn floats(&self, t: u8, n: usize) -> Option<Vec<f32>> {
        match self {
            Value::Raw(tt, b) if *tt == t && b.len() == 4 * n => Some(
                b.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| f32::from_le_bytes(*c))
                    .collect(),
            ),
            _ => None,
        }
    }
    pub fn f32(&self) -> Option<f32> {
        self.floats(T_F32, 1).map(|v| v[0])
    }
    pub fn vec2(&self) -> Option<[f32; 2]> {
        self.floats(T_VEC2, 2).map(|v| [v[0], v[1]])
    }
    pub fn mat3(&self) -> Option<[f32; 9]> {
        self.floats(T_MAT3, 9)
            .map(|v| v.try_into().expect("9 Werte"))
    }
    pub fn u32(&self) -> Option<u32> {
        match self {
            Value::Raw(T_U32 | T_I32, b) if b.len() == 4 => {
                Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            }
            _ => None,
        }
    }
    pub fn i32(&self) -> Option<i32> {
        self.u32().map(|u| u as i32)
    }
    pub fn bool(&self) -> Option<bool> {
        match self {
            Value::Raw(T_BOOL, b) if b.len() == 1 => Some(b[0] != 0),
            _ => None,
        }
    }
    pub fn str(&self) -> Option<String> {
        match self {
            Value::Raw(T_STRING, b) => Some(String::from_utf8_lossy(b).into_owned()),
            _ => None,
        }
    }
    pub fn from_f32(v: f32) -> Value {
        Value::Raw(T_F32, v.to_le_bytes().to_vec())
    }
}
