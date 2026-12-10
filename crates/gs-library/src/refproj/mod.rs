//! Projektdateien des Referenzprogramms (`*.zprj`) lesen und schreiben.
//!
//! Aufbau (an eigenen, selbst gespeicherten Dateien ermittelt, siehe
//! `docs/projektdatei-referenz.md`):
//!
//! * Die Datei ist ein Kopf mit Vorschaubildern, dem ein ZIP-Archiv folgt
//!   ([`container`]). Darin liegt die Kleidung als `<name>.zpac`, die wieder
//!   Kopf + ZIP ist und das eigentliche Dokument `<name>.pac` enthält.
//! * `.pac` ist ein Baum aus Schlüssel-Wert-Tabellen mit Typkennung je Wert
//!   ([`pac`]). Lesen und Schreiben ist byte-genau umkehrbar.
//! * [`convert`] macht daraus ein Garment-Studio-Projekt: Schnittteile,
//!   Nähte und Stoffkennwerte. Figuren werden nicht übernommen.

pub mod container;
pub mod convert;
pub mod pac;

use std::path::Path;

use crate::{Asset, AssetKind, Importer, LibraryError, PartInfo, file_stem};

pub use convert::{ImportReport, to_project};

/// Liest das Dokument (`.pac`) aus einer Projektdatei (leer, wenn das
/// Projekt keine Kleidung enthält).
pub fn read_document(bytes: &[u8]) -> Result<pac::Value, LibraryError> {
    let outer = container::Archive::parse(bytes)?;
    // Ein leeres Projekt speichert keine Kleidung: leeres Dokument.
    let Some(zpac) = outer
        .entries
        .iter()
        .find(|e| e.name.to_ascii_lowercase().ends_with(".zpac"))
    else {
        return Ok(pac::Value::Map(vec![]));
    };
    let inner_bytes = outer.read(zpac)?;
    let inner = container::Archive::parse(&inner_bytes)?;
    let pac_entry = inner
        .entries
        .iter()
        .find(|e| e.name.to_ascii_lowercase().ends_with(".pac"))
        .ok_or_else(|| LibraryError::new("Kleidung enthält kein Dokument (.pac)"))?;
    pac::parse(&inner.read(pac_entry)?)
}

/// Ersetzt das Dokument in einer Projektdatei und lässt alles andere
/// unverändert (Kopf, Vorschaubilder, übrige Einträge).
pub fn write_document(bytes: &[u8], doc: &pac::Value) -> Result<Vec<u8>, LibraryError> {
    let outer = container::Archive::parse(bytes)?;
    let mut files = Vec::new();
    for e in &outer.entries {
        let mut data = outer.read(e)?;
        if e.name.to_ascii_lowercase().ends_with(".zpac") {
            let inner = container::Archive::parse(&data)?;
            let mut inner_files = Vec::new();
            for ie in &inner.entries {
                let d = if ie.name.to_ascii_lowercase().ends_with(".pac") {
                    pac::write(doc)?
                } else {
                    inner.read(ie)?
                };
                inner_files.push((ie.name.clone(), d));
            }
            data = container::write(inner.prefix, &inner_files);
        }
        files.push((e.name.clone(), data));
    }
    Ok(container::write(outer.prefix, &files))
}

/// Importer für die Bibliothek: Teil 0 ist die Vorlage, Teil 1… die Stoffe.
pub struct RefProjectImporter;

impl Importer for RefProjectImporter {
    fn id(&self) -> &'static str {
        "ref.project"
    }
    fn extensions(&self) -> &[&'static str] {
        &["zprj"]
    }
    fn default_kind(&self) -> AssetKind {
        AssetKind::Template
    }
    fn list(&self, path: &Path) -> Result<Vec<PartInfo>, LibraryError> {
        let bytes = std::fs::read(path)
            .map_err(|e| LibraryError::new(format!("{}: {e}", path.display())))?;
        let (p, _) = to_project(&read_document(&bytes)?, &file_stem(path))?;
        let mut parts = vec![PartInfo {
            part: 0,
            kind: AssetKind::Template,
            name: p.name.clone(),
        }];
        for (i, f) in p.fabrics.iter().enumerate() {
            parts.push(PartInfo {
                part: i as u32 + 1,
                kind: AssetKind::Fabric,
                name: format!("{} ({})", f.name, p.name),
            });
        }
        Ok(parts)
    }
    fn load(&self, path: &Path, bytes: &[u8], part: u32) -> Result<Asset, LibraryError> {
        let (p, _) = to_project(&read_document(bytes)?, &file_stem(path))
            .map_err(|e| LibraryError::new(format!("{}: {e}", path.display())))?;
        if part == 0 {
            return Ok(Asset::Template(Box::new(p)));
        }
        p.fabrics
            .get(part as usize - 1)
            .cloned()
            .map(Asset::Fabric)
            .ok_or_else(|| LibraryError::new(format!("{}: Stoff {part} fehlt", path.display())))
    }
}

#[cfg(test)]
mod tests;
