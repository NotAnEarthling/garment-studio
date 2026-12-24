//! Bibliotheken für Stoffe, Figuren und Vorlagen.
//!
//! Garment Studio liefert nur eigene Inhalte mit (Quelle [`BUILTIN`]). Alles
//! Weitere hängt der Nutzer selbst als Ordner ein ([`LibraryConfig`]). Was eine
//! Datei ist und wie sie gelesen wird, entscheidet ein [`Importer`]; eingebaut
//! sind nur Garment-Studio-eigene Formate. Weitere Importer (etwa für Formate
//! anderer Programme) werden zur Laufzeit mit [`Library::register`] eingehängt,
//! ohne dass sich an Bibliothek oder Oberfläche etwas ändert.
//!
//! Das Durchsuchen liest nur Dateinamen und -größen; Inhalte werden erst bei
//! [`Library::load`] gelesen. Reihenfolgen sind sortiert und damit unabhängig
//! vom Dateisystem.

mod importers;

use std::fmt;
use std::path::{Path, PathBuf};

use gs_avatar::AvatarData;
use gs_model::{Fabric, Project};
use serde::{Deserialize, Serialize};

pub use importers::{AvatarFileImporter, FabricJsonImporter, TemplateJsonImporter};

/// Kennung der eingebauten Quelle.
pub const BUILTIN: &str = "builtin";

/// Art eines Bibliothekseintrags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AssetKind {
    Fabric,
    Avatar,
    Template,
}

impl AssetKind {
    pub fn label(self) -> &'static str {
        match self {
            AssetKind::Fabric => "Stoff",
            AssetKind::Avatar => "Figur",
            AssetKind::Template => "Vorlage",
        }
    }
}

/// Geladener Inhalt.
#[derive(Clone, Debug)]
pub enum Asset {
    Fabric(Box<Fabric>),
    Avatar(Box<AvatarData>),
    Template(Box<Project>),
}

impl Asset {
    pub fn kind(&self) -> AssetKind {
        match self {
            Asset::Fabric(_) => AssetKind::Fabric,
            Asset::Avatar(_) => AssetKind::Avatar,
            Asset::Template(_) => AssetKind::Template,
        }
    }
}

/// Fehler beim Lesen oder Einhängen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryError(pub String);

impl fmt::Display for LibraryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LibraryError {}

impl LibraryError {
    pub fn new(msg: impl Into<String>) -> Self {
        LibraryError(msg.into())
    }
}

/// Liest eine Dateiart in ein [`Asset`].
///
/// Ein Importer darf mehrere Inhalte aus einer Datei liefern (etwa eine
/// Projektdatei mit Vorlage und Stoffen); dann gibt [`Importer::list`] mehrere
/// Teileinträge zurück und [`Importer::load`] bekommt deren `part`.
pub trait Importer: Send + Sync {
    /// eindeutige, stabile Kennung, z. B. `"gs.fabric.json"`
    fn id(&self) -> &'static str;
    /// Dateiendungen in Kleinbuchstaben ohne Punkt; zusammengesetzte wie
    /// `"fabric.json"` gehen vor einfachen
    fn extensions(&self) -> &[&'static str];
    /// Einträge, die die Datei liefert. Standard: ein Eintrag der Art
    /// [`Importer::default_kind`], benannt nach der Datei.
    fn list(&self, path: &Path) -> Result<Vec<PartInfo>, LibraryError> {
        Ok(vec![PartInfo {
            part: 0,
            kind: self.default_kind(),
            name: file_stem(path),
        }])
    }
    /// Art des Eintrags im Standardfall von [`Importer::list`]
    fn default_kind(&self) -> AssetKind;
    /// lädt einen Teil der Datei
    fn load(&self, path: &Path, bytes: &[u8], part: u32) -> Result<Asset, LibraryError>;
}

/// Teil einer Datei, wie ihn ein Importer meldet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartInfo {
    pub part: u32,
    pub kind: AssetKind,
    pub name: String,
}

/// Vom Nutzer eingehängte Ordner. Wird als JSON neben den Einstellungen
/// gespeichert.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryConfig {
    #[serde(default)]
    pub roots: Vec<LibraryRoot>,
}

/// Ein Bibliotheksordner.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryRoot {
    /// Anzeigename und Kennung der Quelle
    pub name: String,
    pub path: PathBuf,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

impl LibraryConfig {
    pub fn from_json(s: &str) -> Result<Self, LibraryError> {
        serde_json::from_str(s)
            .map_err(|e| LibraryError::new(format!("Bibliothekseinstellungen: {e}")))
    }
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("LibraryConfig ist immer serialisierbar")
    }
}

/// Wo ein Eintrag herkommt.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    /// eingebauter Inhalt, Index in die jeweilige Liste
    Builtin(usize),
    /// Datei in einem Bibliotheksordner
    File {
        path: PathBuf,
        importer: &'static str,
        part: u32,
    },
}

/// Ein Eintrag der Bibliothek (nur Beschreibung, Inhalt per [`Library::load`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// `quelle/relativer/pfad#teil` bzw. `builtin/art/kennung`
    pub id: String,
    pub source: String,
    pub kind: AssetKind,
    pub name: String,
    pub origin: Origin,
}

/// Datei, die kein Importer lesen konnte (für die Anzeige im Bibliotheksfenster).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub path: PathBuf,
    pub reason: String,
}

/// Bibliothek aus eingebauten Inhalten und eingehängten Ordnern.
pub struct Library {
    importers: Vec<Box<dyn Importer>>,
    entries: Vec<Entry>,
    skipped: Vec<Skipped>,
}

impl Default for Library {
    fn default() -> Self {
        Self::new()
    }
}

impl Library {
    /// Bibliothek mit den eingebauten Importern und Inhalten.
    pub fn new() -> Self {
        let mut lib = Library {
            importers: Vec::new(),
            entries: Vec::new(),
            skipped: Vec::new(),
        };
        lib.register(Box::new(FabricJsonImporter));
        lib.register(Box::new(TemplateJsonImporter));
        lib.register(Box::new(AvatarFileImporter));
        lib.rebuild(&LibraryConfig::default());
        lib
    }

    /// Hängt einen weiteren Importer ein. Gleiche Kennung ersetzt den alten.
    /// Danach [`Library::rebuild`] aufrufen.
    pub fn register(&mut self, imp: Box<dyn Importer>) {
        self.importers.retain(|i| i.id() != imp.id());
        self.importers.push(imp);
    }

    pub fn importer_ids(&self) -> Vec<&'static str> {
        self.importers.iter().map(|i| i.id()).collect()
    }

    /// Durchsucht eingebaute Inhalte und alle eingeschalteten Ordner neu.
    pub fn rebuild(&mut self, config: &LibraryConfig) {
        self.entries.clear();
        self.skipped.clear();
        for (i, f) in gs_model::presets::fabrics().iter().enumerate() {
            self.entries.push(Entry {
                id: format!("{BUILTIN}/fabric/{}", f.id),
                source: BUILTIN.into(),
                kind: AssetKind::Fabric,
                name: f.name.clone(),
                origin: Origin::Builtin(i),
            });
        }
        for (i, (key, p)) in builtin_templates().into_iter().enumerate() {
            self.entries.push(Entry {
                id: format!("{BUILTIN}/template/{key}"),
                source: BUILTIN.into(),
                kind: AssetKind::Template,
                name: p.name,
                origin: Origin::Builtin(i),
            });
        }
        for root in config.roots.iter().filter(|r| r.enabled) {
            let mut files = Vec::new();
            if let Err(e) = walk(&root.path, &mut files) {
                self.skipped.push(Skipped {
                    path: root.path.clone(),
                    reason: e,
                });
                continue;
            }
            files.sort();
            for path in files {
                let Some(imp) = importer_for(&self.importers, &path) else {
                    continue;
                };
                match imp.list(&path) {
                    Ok(parts) => {
                        let rel = path.strip_prefix(&root.path).unwrap_or(&path);
                        let rel = rel.to_string_lossy().replace('\\', "/");
                        let single = parts.len() == 1;
                        for p in parts {
                            let id = if single {
                                format!("{}/{rel}", root.name)
                            } else {
                                format!("{}/{rel}#{}", root.name, p.part)
                            };
                            self.entries.push(Entry {
                                id,
                                source: root.name.clone(),
                                kind: p.kind,
                                name: p.name,
                                origin: Origin::File {
                                    path: path.clone(),
                                    importer: imp.id(),
                                    part: p.part,
                                },
                            });
                        }
                    }
                    Err(e) => self.skipped.push(Skipped { path, reason: e.0 }),
                }
            }
        }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn entries_of(&self, kind: AssetKind) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(move |e| e.kind == kind)
    }

    pub fn find(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn skipped(&self) -> &[Skipped] {
        &self.skipped
    }

    /// Lädt den Inhalt eines Eintrags.
    pub fn load(&self, entry: &Entry) -> Result<Asset, LibraryError> {
        match &entry.origin {
            Origin::Builtin(i) => match entry.kind {
                AssetKind::Fabric => gs_model::presets::fabrics()
                    .into_iter()
                    .nth(*i)
                    .map(|f| Asset::Fabric(Box::new(f)))
                    .ok_or_else(|| LibraryError::new("eingebauter Stoff fehlt")),
                AssetKind::Template => builtin_templates()
                    .into_iter()
                    .nth(*i)
                    .map(|(_, p)| Asset::Template(Box::new(p)))
                    .ok_or_else(|| LibraryError::new("eingebaute Vorlage fehlt")),
                AssetKind::Avatar => Err(LibraryError::new(
                    "eingebaute Figuren kommen aus gs_avatar::human",
                )),
            },
            Origin::File {
                path,
                importer,
                part,
            } => {
                let imp = self
                    .importers
                    .iter()
                    .find(|i| i.id() == *importer)
                    .ok_or_else(|| {
                        LibraryError::new(format!("Importer {importer} ist nicht eingehängt"))
                    })?;
                let bytes = std::fs::read(path)
                    .map_err(|e| LibraryError::new(format!("{}: {e}", path.display())))?;
                let asset = imp.load(path, &bytes, *part)?;
                if asset.kind() != entry.kind {
                    return Err(LibraryError::new(format!(
                        "{}: {} geliefert, {} erwartet",
                        path.display(),
                        asset.kind().label(),
                        entry.kind.label()
                    )));
                }
                Ok(asset)
            }
        }
    }
}

/// Passender Importer nach Endung; die längste passende Endung gewinnt.
fn importer_for<'a>(importers: &'a [Box<dyn Importer>], path: &Path) -> Option<&'a dyn Importer> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let mut best: Option<(&dyn Importer, usize)> = None;
    for imp in importers {
        for ext in imp.extensions() {
            let dotted = format!(".{ext}");
            if name.ends_with(&dotted) && best.is_none_or(|(_, l)| dotted.len() > l) {
                best = Some((imp.as_ref(), dotted.len()));
            }
        }
    }
    best.map(|(i, _)| i)
}

fn builtin_templates() -> Vec<(&'static str, Project)> {
    use gs_model::presets as p;
    vec![
        ("tshirt", p::tshirt_project()),
        ("skirt", p::skirt_project()),
        ("shirt", p::shirt_project()),
        ("jacket", p::jacket_project()),
        ("hoodie", p::hoodie_project()),
        ("trousers", p::trousers_project()),
    ]
}

/// Sammelt Dateien rekursiv; versteckte Einträge und Verknüpfungen werden übergangen.
fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let rd = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for ent in rd.flatten() {
        let name = ent.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(ft) = ent.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        } else if ft.is_dir() {
            let _ = walk(&ent.path(), out);
        } else if ft.is_file() {
            out.push(ent.path());
        }
    }
    Ok(())
}

pub(crate) fn file_stem(path: &Path) -> String {
    let n = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match n.find('.') {
        Some(i) if i > 0 => n[..i].to_string(),
        _ => n,
    }
}

#[cfg(test)]
mod tests;
