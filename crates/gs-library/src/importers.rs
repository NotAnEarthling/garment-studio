//! Eingebaute Importer für Garment-Studio-eigene Formate.

use std::path::Path;

use crate::{Asset, AssetKind, Importer, LibraryError, PartInfo, file_stem};

fn utf8<'a>(path: &Path, bytes: &'a [u8]) -> Result<&'a str, LibraryError> {
    std::str::from_utf8(bytes)
        .map_err(|_| LibraryError::new(format!("{}: kein UTF-8", path.display())))
}

/// Stoff als JSON (`*.fabric.json`), Felder wie [`gs_model::Fabric`].
pub struct FabricJsonImporter;

impl Importer for FabricJsonImporter {
    fn id(&self) -> &'static str {
        "gs.fabric.json"
    }
    fn extensions(&self) -> &[&'static str] {
        &["fabric.json"]
    }
    fn default_kind(&self) -> AssetKind {
        AssetKind::Fabric
    }
    fn list(&self, path: &Path) -> Result<Vec<PartInfo>, LibraryError> {
        // Name aus der Datei, damit die Liste zeigt, was drinsteht.
        let bytes = std::fs::read(path)
            .map_err(|e| LibraryError::new(format!("{}: {e}", path.display())))?;
        let name = match self.load(path, &bytes, 0)? {
            Asset::Fabric(f) if !f.name.is_empty() => f.name,
            _ => file_stem(path),
        };
        Ok(vec![PartInfo {
            part: 0,
            kind: AssetKind::Fabric,
            name,
        }])
    }
    fn load(&self, path: &Path, bytes: &[u8], _part: u32) -> Result<Asset, LibraryError> {
        let f: gs_model::Fabric = serde_json::from_str(utf8(path, bytes)?)
            .map_err(|e| LibraryError::new(format!("{}: {e}", path.display())))?;
        Ok(Asset::Fabric(f.sanitized()))
    }
}

/// Vorlage = Garment-Studio-Projekt (`*.garment.json`).
pub struct TemplateJsonImporter;

impl Importer for TemplateJsonImporter {
    fn id(&self) -> &'static str {
        "gs.garment.json"
    }
    fn extensions(&self) -> &[&'static str] {
        &["garment.json"]
    }
    fn default_kind(&self) -> AssetKind {
        AssetKind::Template
    }
    fn load(&self, path: &Path, bytes: &[u8], _part: u32) -> Result<Asset, LibraryError> {
        let p = gs_model::parse_project(utf8(path, bytes)?)
            .map_err(|e| LibraryError::new(format!("{}: {e}", path.display())))?;
        Ok(Asset::Template(Box::new(p)))
    }
}

/// Figur als glTF-Binärdatei (`*.glb`), gelesen wie im Figurenfenster.
pub struct AvatarGlbImporter;

impl Importer for AvatarGlbImporter {
    fn id(&self) -> &'static str {
        "gs.avatar.glb"
    }
    fn extensions(&self) -> &[&'static str] {
        &["glb"]
    }
    fn default_kind(&self) -> AssetKind {
        AssetKind::Avatar
    }
    fn load(&self, path: &Path, bytes: &[u8], _part: u32) -> Result<Asset, LibraryError> {
        let a = gs_avatar::load_avatar_glb(bytes, &file_stem(path))
            .map_err(|e| LibraryError::new(format!("{}: {e}", path.display())))?;
        Ok(Asset::Avatar(Box::new(a)))
    }
}
