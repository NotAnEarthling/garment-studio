//! Kopf + ZIP-Archiv. Der Kopf (Kennung, Vorschaubilder) wird unverändert
//! durchgereicht; die Einträge sind normales ZIP (gespeichert oder Deflate).

use crate::LibraryError;

pub struct Entry {
    pub name: String,
    method: u16,
    comp_size: usize,
    size: usize,
    local_offset: usize,
}

pub struct Archive<'a> {
    bytes: &'a [u8],
    /// Alles vor dem ersten ZIP-Eintrag (Kopf mit Vorschaubildern).
    pub prefix: &'a [u8],
    base: usize,
    pub entries: Vec<Entry>,
}

fn err(m: &str) -> LibraryError {
    LibraryError::new(format!("ZIP: {m}"))
}
fn u16_at(b: &[u8], p: usize) -> Result<u16, LibraryError> {
    b.get(p..p + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| err("abgeschnitten"))
}
fn u32_at(b: &[u8], p: usize) -> Result<u32, LibraryError> {
    b.get(p..p + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| err("abgeschnitten"))
}

impl<'a> Archive<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, LibraryError> {
        let min = bytes.len().saturating_sub(22 + 0xFFFF);
        let eocd = (min..=bytes.len().saturating_sub(22))
            .rev()
            .find(|&p| bytes[p..p + 4] == [0x50, 0x4b, 0x05, 0x06])
            .ok_or_else(|| err("kein Verzeichnisende"))?;
        let count = u16_at(bytes, eocd + 10)? as usize;
        let cd_size = u32_at(bytes, eocd + 12)? as usize;
        let cd_off = u32_at(bytes, eocd + 16)? as usize;
        if cd_off == 0xFFFF_FFFF {
            return Err(err("ZIP64 wird nicht unterstützt"));
        }
        // Mit vorangestelltem Kopf sind die Versätze relativ zum Archivbeginn.
        let cd_start = eocd
            .checked_sub(cd_size)
            .ok_or_else(|| err("Verzeichnis"))?;
        let base = cd_start.checked_sub(cd_off).ok_or_else(|| err("Versatz"))?;
        let mut entries = Vec::with_capacity(count);
        let mut p = cd_start;
        for _ in 0..count {
            if u32_at(bytes, p)? != 0x0201_4b50 {
                return Err(err("Verzeichniseintrag"));
            }
            let method = u16_at(bytes, p + 10)?;
            let comp_size = u32_at(bytes, p + 20)? as usize;
            let size = u32_at(bytes, p + 24)? as usize;
            let nlen = u16_at(bytes, p + 28)? as usize;
            let elen = u16_at(bytes, p + 30)? as usize;
            let clen = u16_at(bytes, p + 32)? as usize;
            let local = u32_at(bytes, p + 42)? as usize;
            let name = bytes
                .get(p + 46..p + 46 + nlen)
                .ok_or_else(|| err("Name"))?;
            entries.push(Entry {
                name: String::from_utf8_lossy(name).into_owned(),
                method,
                comp_size,
                size,
                local_offset: base + local,
            });
            p += 46 + nlen + elen + clen;
        }
        let first = entries.iter().map(|e| e.local_offset).min().unwrap_or(base);
        Ok(Archive {
            bytes,
            prefix: &bytes[..first],
            base,
            entries,
        })
    }

    pub fn read(&self, e: &Entry) -> Result<Vec<u8>, LibraryError> {
        let p = e.local_offset;
        if u32_at(self.bytes, p)? != 0x0403_4b50 {
            return Err(err("Eintragskopf"));
        }
        let start =
            p + 30 + u16_at(self.bytes, p + 26)? as usize + u16_at(self.bytes, p + 28)? as usize;
        let data = self
            .bytes
            .get(start..start + e.comp_size)
            .ok_or_else(|| err("Eintrag abgeschnitten"))?;
        let out = match e.method {
            0 => data.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, e.size.max(1) * 2)
                .map_err(|_| err(&format!("{}: entpacken fehlgeschlagen", e.name)))?,
            m => return Err(err(&format!("{}: Verfahren {m} nicht unterstützt", e.name))),
        };
        if out.len() != e.size {
            return Err(err(&format!("{}: Größe stimmt nicht", e.name)));
        }
        let _ = self.base;
        Ok(out)
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                (c >> 1) ^ 0xEDB8_8320
            } else {
                c >> 1
            };
        }
    }
    !c
}

/// Schreibt Kopf + ZIP (Deflate), Versätze relativ zum Archivbeginn wie im Original.
pub fn write(prefix: &[u8], files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = prefix.to_vec();
    let base = out.len();
    let mut central = Vec::new();
    for (name, data) in files {
        let comp = miniz_oxide::deflate::compress_to_vec(data, 6);
        let crc = crc32(data);
        let off = (out.len() - base) as u32;
        let n = name.as_bytes();
        let head = |v: &mut Vec<u8>, central: bool| {
            v.extend_from_slice(if central {
                &[0x50, 0x4b, 1, 2, 20, 0]
            } else {
                &[0x50, 0x4b, 3, 4]
            });
            v.extend_from_slice(&[20, 0, 0, 0, 8, 0, 0, 0, 0x21, 0]);
            v.extend_from_slice(&crc.to_le_bytes());
            v.extend_from_slice(&(comp.len() as u32).to_le_bytes());
            v.extend_from_slice(&(data.len() as u32).to_le_bytes());
            v.extend_from_slice(&(n.len() as u16).to_le_bytes());
            v.extend_from_slice(&[0, 0]);
        };
        head(&mut out, false);
        out.extend_from_slice(n);
        out.extend_from_slice(&comp);
        head(&mut central, true);
        // Kommentarlänge, Datenträger, interne und externe Attribute
        central.extend_from_slice(&[0; 10]);
        central.extend_from_slice(&off.to_le_bytes());
        central.extend_from_slice(n);
    }
    let cd_off = (out.len() - base) as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&[0x50, 0x4b, 5, 6, 0, 0, 0, 0]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}
