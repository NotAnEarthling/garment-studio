//! Kleiner ZIP-Leser für Projektdateien. Die Dateien tragen vor dem
//! eigentlichen Archiv einen Vorspann; alle Versätze im Archiv zählen ab dessen
//! Anfang. Der Leser findet das Archiv über das Verzeichnisende und rechnet den
//! Vorspann heraus. Gelesen werden nur ungepackte und Deflate-Einträge.

/// Ein Eintrag des Archivs.
#[derive(Clone, Debug)]
pub struct ZipEntry {
    pub name: String,
    method: u16,
    crc: u32,
    packed: usize,
    size: usize,
    local: usize,
    data_at: usize,
}

/// Größte Datei, die entpackt wird (Schutz gegen kaputte Größenangaben).
const MAX_ENTRY: usize = 512 << 20;

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// Inhaltsverzeichnis eines Archivs (mit oder ohne Vorspann).
pub fn entries(b: &[u8]) -> Result<Vec<ZipEntry>, String> {
    const EOCD: u32 = 0x0605_4b50;
    // Verzeichnisende: 22 Byte plus Kommentar bis 65535 Byte
    let lo = b.len().saturating_sub(22 + 0xFFFF);
    let eocd = (lo..=b.len().saturating_sub(22))
        .rev()
        .find(|&i| u32_at(b, i) == Some(EOCD))
        .ok_or("kein ZIP-Archiv (Verzeichnisende fehlt)")?;
    let count = u16_at(b, eocd + 10).unwrap_or(0) as usize;
    let cd_len = u32_at(b, eocd + 12).unwrap_or(0) as usize;
    let cd_off = u32_at(b, eocd + 16).unwrap_or(0) as usize;
    let cd_start = eocd
        .checked_sub(cd_len)
        .ok_or("ZIP-Verzeichnis passt nicht in die Datei")?;
    // Vorspann = tatsächliche Lage des Verzeichnisses minus angegebene
    let shift = cd_start
        .checked_sub(cd_off)
        .ok_or("ZIP-Verzeichnis liegt vor dem Archivanfang")?;
    let mut out = Vec::with_capacity(count);
    let mut o = cd_start;
    for _ in 0..count {
        if u32_at(b, o) != Some(0x0201_4b50) {
            return Err("ZIP-Verzeichnis beschädigt".into());
        }
        let field = |k: usize| u32_at(b, o + k).unwrap_or(0) as usize;
        let method = u16_at(b, o + 10).unwrap_or(0);
        let crc = u32_at(b, o + 16).unwrap_or(0);
        let packed = field(20);
        let size = field(24);
        let name_len = u16_at(b, o + 28).unwrap_or(0) as usize;
        let extra_len = u16_at(b, o + 30).unwrap_or(0) as usize;
        let comment_len = u16_at(b, o + 32).unwrap_or(0) as usize;
        let local = field(42) + shift;
        let name = b
            .get(o + 46..o + 46 + name_len)
            .ok_or("ZIP-Verzeichnis abgeschnitten")?;
        let name = String::from_utf8_lossy(name).into_owned();
        if u32_at(b, local) != Some(0x0403_4b50) {
            return Err(format!("ZIP-Eintrag {name}: Kopf fehlt"));
        }
        let data_at = local
            + 30
            + u16_at(b, local + 26).unwrap_or(0) as usize
            + u16_at(b, local + 28).unwrap_or(0) as usize;
        out.push(ZipEntry {
            name,
            method,
            crc,
            packed,
            size,
            local,
            data_at,
        });
        o += 46 + name_len + extra_len + comment_len;
    }
    Ok(out)
}

/// Entpackt einen Eintrag und prüft die Prüfsumme.
pub fn read(b: &[u8], e: &ZipEntry) -> Result<Vec<u8>, String> {
    if e.size > MAX_ENTRY {
        return Err(format!("{}: zu groß ({} Byte)", e.name, e.size));
    }
    let raw = b
        .get(e.data_at..e.data_at + e.packed)
        .ok_or_else(|| format!("{}: Daten abgeschnitten", e.name))?;
    let data = match e.method {
        0 => raw.to_vec(),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(raw, e.size.max(1))
            .map_err(|_| format!("{}: lässt sich nicht entpacken", e.name))?,
        m => return Err(format!("{}: Packverfahren {m} nicht unterstützt", e.name)),
    };
    if data.len() != e.size || crate::usd::crc32(&data) != e.crc {
        return Err(format!("{}: Prüfsumme falsch", e.name));
    }
    Ok(data)
}

/// Erster Eintrag, dessen Name auf `suffix` endet (Groß-/Kleinschreibung egal).
pub fn find<'a>(list: &'a [ZipEntry], suffix: &str) -> Option<&'a ZipEntry> {
    let suffix = suffix.to_ascii_lowercase();
    list.iter()
        .find(|e| e.name.to_ascii_lowercase().ends_with(&suffix))
}

/// Vorspann vor dem ersten Eintrag (Kopf mit Vorschaubildern).
pub fn prefix<'a>(b: &'a [u8], list: &[ZipEntry]) -> &'a [u8] {
    let first = list.iter().map(|e| e.local).min().unwrap_or(0);
    &b[..first.min(b.len())]
}

/// Schreibt Vorspann + ZIP (Deflate); Versätze zählen wie im Original ab dem
/// Archivanfang hinter dem Vorspann.
pub fn write(prefix: &[u8], files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = prefix.to_vec();
    let base = out.len();
    let mut central = Vec::new();
    for (name, data) in files {
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        let crc = crate::usd::crc32(data);
        let offset = (out.len() - base) as u32;
        let n = name.as_bytes();
        let head = |v: &mut Vec<u8>, central: bool| {
            if central {
                v.extend(0x0201_4b50u32.to_le_bytes());
                v.extend(20u16.to_le_bytes());
            } else {
                v.extend(0x0403_4b50u32.to_le_bytes());
            }
            // Version, Flags (UTF-8-Namen), Deflate, Zeit, Datum
            v.extend(20u16.to_le_bytes());
            v.extend(0x0800u16.to_le_bytes());
            v.extend(8u16.to_le_bytes());
            v.extend([0, 0, 0x21, 0]);
            v.extend(crc.to_le_bytes());
            v.extend((packed.len() as u32).to_le_bytes());
            v.extend((data.len() as u32).to_le_bytes());
            v.extend((n.len() as u16).to_le_bytes());
            v.extend([0, 0]);
        };
        head(&mut out, false);
        out.extend(n);
        out.extend(&packed);
        head(&mut central, true);
        // Kommentarlänge, Datenträger, interne und externe Attribute
        central.extend([0; 10]);
        central.extend(offset.to_le_bytes());
        central.extend(n);
    }
    let cd_off = (out.len() - base) as u32;
    out.extend(&central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0; 4]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(cd_off.to_le_bytes());
    out.extend([0, 0]);
    out
}
