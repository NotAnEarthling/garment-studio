//! Fenster „Bibliothek“: Stoffe, Figuren und Vorlagen aus eingebauten Inhalten
//! und aus Ordnern, die der Nutzer selbst einhängt. Die Ordnerliste wird in
//! `library.json` im Einstellungsordner gespeichert.

use std::path::{Path, PathBuf};

use crate::app::GarmentApp;
use gs_library::{Asset, AssetKind, BUILTIN, Entry, Library, LibraryConfig, LibraryRoot};
use gs_model::{Command, Fabric, Project, serialize_project};

pub struct LibraryPanel {
    pub open: bool,
    lib: Library,
    config: LibraryConfig,
    config_path: Option<PathBuf>,
    tab: AssetKind,
    filter: String,
    selected: Option<String>,
    /// Zielordner für „In Bibliothek speichern“ (Index in `config.roots`)
    target: usize,
    message: String,
}

/// Projektdateien des Referenzprogramms (`.zprj`, `.zpac`): Teil 0 ist die
/// Vorlage (Schnittteile, Nähte), Teil 1… die Stoffe der Datei, siehe
/// [`gs_export::ref_project`].
struct RefProjectImporter;

impl RefProjectImporter {
    fn project(path: &Path, bytes: &[u8]) -> Result<Project, gs_library::LibraryError> {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        gs_export::ref_project::project_from_ref(bytes, &name)
            .map(|(p, _)| p)
            .map_err(|e| gs_library::LibraryError::new(format!("{}: {e}", path.display())))
    }

    /// Stoffe, die aus der Datei stammen (nicht die der leeren Vorlage).
    fn own_fabrics(p: &Project) -> Vec<&Fabric> {
        p.fabrics
            .iter()
            .filter(|f| f.id.starts_with(gs_export::ref_project::FABRIC_PREFIX))
            .collect()
    }
}

impl gs_library::Importer for RefProjectImporter {
    fn id(&self) -> &'static str {
        "ref.project"
    }
    fn extensions(&self) -> &[&'static str] {
        &["zprj", "zpac"]
    }
    fn default_kind(&self) -> AssetKind {
        AssetKind::Template
    }
    fn list(&self, path: &Path) -> Result<Vec<gs_library::PartInfo>, gs_library::LibraryError> {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut parts = vec![gs_library::PartInfo {
            part: 0,
            kind: AssetKind::Template,
            name: stem.clone(),
        }];
        // Unlesbare Dateien bleiben als Vorlage gelistet; Laden meldet den Fehler.
        if let Ok(p) = std::fs::read(path)
            .map_err(|e| gs_library::LibraryError::new(e.to_string()))
            .and_then(|b| Self::project(path, &b))
        {
            for (i, f) in Self::own_fabrics(&p).into_iter().enumerate() {
                parts.push(gs_library::PartInfo {
                    part: i as u32 + 1,
                    kind: AssetKind::Fabric,
                    name: format!("{} ({stem})", f.name),
                });
            }
        }
        Ok(parts)
    }
    fn load(
        &self,
        path: &Path,
        bytes: &[u8],
        part: u32,
    ) -> Result<Asset, gs_library::LibraryError> {
        let p = Self::project(path, bytes)?;
        if part == 0 {
            return Ok(Asset::Template(Box::new(p)));
        }
        Self::own_fabrics(&p)
            .get(part as usize - 1)
            .map(|f| Asset::Fabric(Box::new((*f).clone())))
            .ok_or_else(|| {
                gs_library::LibraryError::new(format!("{}: Stoff {part} fehlt", path.display()))
            })
    }
}

/// Einstellungsordner: `%APPDATA%\GarmentStudio`, sonst `$XDG_CONFIG_HOME/garment-studio`
/// bzw. `~/.config/garment-studio`.
pub fn settings_dir() -> Option<PathBuf> {
    let env = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if cfg!(windows) {
        env("APPDATA").map(|p| p.join("GarmentStudio"))
    } else {
        env("XDG_CONFIG_HOME")
            .or_else(|| env("HOME").map(|h| h.join(".config")))
            .map(|p| p.join("garment-studio"))
    }
}

impl LibraryPanel {
    pub fn new() -> Self {
        let config_path = settings_dir().map(|d| d.join("library.json"));
        let config = config_path
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| LibraryConfig::from_json(&s).ok())
            .unwrap_or_default();
        Self::with_config(config, config_path)
    }

    pub fn with_config(config: LibraryConfig, config_path: Option<PathBuf>) -> Self {
        let mut lib = Library::new();
        lib.register(Box::new(RefProjectImporter));
        lib.rebuild(&config);
        Self {
            open: false,
            lib,
            config,
            config_path,
            tab: AssetKind::Fabric,
            filter: String::new(),
            selected: None,
            target: 0,
            message: String::new(),
        }
    }

    pub fn library(&self) -> &Library {
        &self.lib
    }

    #[cfg(test)]
    pub fn config(&self) -> &LibraryConfig {
        &self.config
    }

    fn rescan(&mut self) {
        self.lib.rebuild(&self.config);
        let n = self
            .lib
            .entries()
            .iter()
            .filter(|e| e.source != BUILTIN)
            .count();
        self.message = format!("{n} Einträge aus eigenen Ordnern");
        if !self.lib.skipped().is_empty() {
            self.message += &format!(", {} Dateien nicht lesbar", self.lib.skipped().len());
        }
    }

    fn save_config(&mut self) {
        let Some(path) = &self.config_path else {
            return;
        };
        let res = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(path, self.config.to_json()));
        if let Err(e) = res {
            self.message = format!("Einstellungen nicht gespeichert: {e}");
        }
    }

    /// Hängt einen Ordner ein; der Name ist der Ordnername, bei Gleichstand mit Zähler.
    pub fn add_root(&mut self, path: PathBuf) {
        if self.config.roots.iter().any(|r| r.path == path) {
            self.message = "Ordner ist schon eingehängt".into();
            return;
        }
        let base = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Ordner".into());
        let mut name = base.clone();
        let mut k = 2;
        while name == BUILTIN || self.config.roots.iter().any(|r| r.name == name) {
            name = format!("{base} {k}");
            k += 1;
        }
        self.config.roots.push(LibraryRoot {
            name,
            path,
            enabled: true,
        });
        self.save_config();
        self.rescan();
    }

    fn enabled_targets(&self) -> Vec<usize> {
        (0..self.config.roots.len())
            .filter(|&i| self.config.roots[i].enabled)
            .collect()
    }

    /// Schreibt einen Stoff als `*.fabric.json` in den Zielordner.
    pub fn store_fabric(&mut self, f: &Fabric) -> Result<PathBuf, String> {
        let dir = self.target_dir()?;
        let json = serde_json::to_string_pretty(f).map_err(|e| e.to_string())?;
        let path = free_name(&dir, &slug(&f.name, &f.id), "fabric.json");
        std::fs::write(&path, json).map_err(|e| format!("{}: {e}", path.display()))?;
        self.rescan();
        Ok(path)
    }

    /// Schreibt ein Projekt als Vorlage (`*.garment.json`) in den Zielordner.
    pub fn store_template(&mut self, p: &Project) -> Result<PathBuf, String> {
        let dir = self.target_dir()?;
        let path = free_name(&dir, &slug(&p.name, "vorlage"), "garment.json");
        std::fs::write(&path, serialize_project(p))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        self.rescan();
        Ok(path)
    }

    fn target_dir(&self) -> Result<PathBuf, String> {
        let r = self
            .config
            .roots
            .get(self.target)
            .filter(|r| r.enabled)
            .ok_or("Erst einen eigenen Bibliotheksordner einhängen")?;
        Ok(r.path.clone())
    }
}

fn slug(name: &str, fallback: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() {
        fallback.to_string()
    } else {
        s
    }
}

fn free_name(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}.{ext}"));
    let mut k = 2;
    while p.exists() {
        p = dir.join(format!("{stem}-{k}.{ext}"));
        k += 1;
    }
    p
}

/// Fügt einen Stoff ins Projekt ein. Gibt es die Kennung schon mit anderen
/// Werten, bekommt der neue Stoff eine eigene. Liefert die verwendete Kennung.
pub fn fabric_into_project(project: &Project, mut f: Fabric) -> (Fabric, bool) {
    match project.fabric(&f.id) {
        Some(old) if *old == f => (f, false),
        None => (f, true),
        Some(_) => {
            let base = f.id.clone();
            let mut k = 2;
            while project.fabric(&format!("{base}-{k}")).is_some() {
                k += 1;
            }
            f.id = format!("{base}-{k}");
            (f, true)
        }
    }
}

enum Action {
    Use(Entry),
    StoreFabric,
    StoreTemplate,
}

impl GarmentApp {
    pub fn library_window(&mut self, ctx: &egui::Context) {
        if !self.library.open {
            return;
        }
        let mut open = true;
        let mut action = None;
        let selected_fabric = self
            .selected_piece
            .as_ref()
            .and_then(|id| self.history.present().piece(id))
            .and_then(|p| self.history.present().fabric(&p.fabric_id))
            .cloned();
        egui::Window::new("Bibliothek")
            .open(&mut open)
            .default_width(380.0)
            .default_height(480.0)
            .show(ctx, |ui| {
                let lp = &mut self.library;
                egui::CollapsingHeader::new("Ordner").default_open(lp.config.roots.is_empty()).show(ui, |ui| {
                    let mut remove = None;
                    let mut changed = false;
                    for (i, r) in lp.config.roots.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            changed |= ui.checkbox(&mut r.enabled, &r.name).changed();
                            ui.weak(r.path.display().to_string());
                            if ui.small_button("Entfernen").clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove {
                        lp.config.roots.remove(i);
                        changed = true;
                    }
                    if changed {
                        lp.save_config();
                        lp.rescan();
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Ordner einhängen …").clicked()
                            && let Some(dir) = rfd::FileDialog::new().pick_folder()
                        {
                            lp.add_root(dir);
                        }
                        if ui.button("Neu einlesen").clicked() {
                            lp.rescan();
                        }
                    });
                    ui.weak("Gelesen werden *.fabric.json (Stoffe), *.glb (Figuren) und *.garment.json (Vorlagen), auch in Unterordnern.");
                });
                ui.separator();
                ui.horizontal(|ui| {
                    for k in [AssetKind::Fabric, AssetKind::Avatar, AssetKind::Template] {
                        let n = lp.lib.entries_of(k).count();
                        ui.selectable_value(&mut lp.tab, k, format!("{} ({n})", plural(k)));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Suche");
                    ui.text_edit_singleline(&mut lp.filter);
                });
                let needle = lp.filter.to_lowercase();
                let entries: Vec<Entry> = lp
                    .lib
                    .entries_of(lp.tab)
                    .filter(|e| needle.is_empty() || e.name.to_lowercase().contains(&needle))
                    .cloned()
                    .collect();
                egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                    let mut source = "";
                    for e in &entries {
                        if e.source != source {
                            source = &e.source;
                            ui.strong(if source == BUILTIN { "Eingebaut" } else { source });
                        }
                        let sel = lp.selected.as_deref() == Some(e.id.as_str());
                        let r = ui.selectable_label(sel, &e.name).on_hover_text(&e.id);
                        if r.clicked() {
                            lp.selected = Some(e.id.clone());
                        }
                        if r.double_clicked() {
                            action = Some(Action::Use(e.clone()));
                        }
                    }
                    if entries.is_empty() {
                        ui.weak("Keine Einträge");
                    }
                });
                ui.separator();
                let chosen = lp.selected.as_ref().and_then(|id| lp.lib.find(id)).cloned();
                ui.horizontal(|ui| {
                    let label = match lp.tab {
                        AssetKind::Fabric => "Auf gewähltes Teil",
                        AssetKind::Avatar => "Als Figur verwenden",
                        AssetKind::Template => "Als Projekt öffnen",
                    };
                    if ui.add_enabled(chosen.is_some(), egui::Button::new(label)).clicked() {
                        action = chosen.clone().map(Action::Use);
                    }
                });
                let targets = lp.enabled_targets();
                if !targets.is_empty() {
                    if !targets.contains(&lp.target) {
                        lp.target = targets[0];
                    }
                    ui.horizontal(|ui| {
                        ui.label("Speichern in");
                        egui::ComboBox::from_id_salt("bibliothek-ziel")
                            .selected_text(&lp.config.roots[lp.target].name)
                            .show_ui(ui, |ui| {
                                for &i in &targets {
                                    ui.selectable_value(&mut lp.target, i, &lp.config.roots[i].name);
                                }
                            });
                    });
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(selected_fabric.is_some(), egui::Button::new("Stoff des Teils speichern"))
                            .clicked()
                        {
                            action = Some(Action::StoreFabric);
                        }
                        if ui.button("Projekt als Vorlage speichern").clicked() {
                            action = Some(Action::StoreTemplate);
                        }
                    });
                }
                if !lp.lib.skipped().is_empty() {
                    egui::CollapsingHeader::new(format!("Nicht lesbar ({})", lp.lib.skipped().len())).show(ui, |ui| {
                        for s in lp.lib.skipped() {
                            ui.weak(format!("{}: {}", s.path.display(), s.reason));
                        }
                    });
                }
                if !lp.message.is_empty() {
                    ui.weak(&lp.message);
                }
            });
        if !open {
            self.library.open = false;
        }
        match action {
            Some(Action::Use(e)) => self.use_library_entry(&e),
            Some(Action::StoreFabric) => {
                if let Some(f) = selected_fabric {
                    self.status = match self.library.store_fabric(&f) {
                        Ok(p) => format!("Stoff gespeichert: {}", p.display()),
                        Err(e) => e,
                    };
                }
            }
            Some(Action::StoreTemplate) => {
                let p = self.history.present().clone();
                self.status = match self.library.store_template(&p) {
                    Ok(p) => format!("Vorlage gespeichert: {}", p.display()),
                    Err(e) => e,
                };
            }
            None => {}
        }
    }

    fn use_library_entry(&mut self, e: &Entry) {
        let asset = match self.library.library().load(e) {
            Ok(a) => a,
            Err(err) => {
                self.status = err.0;
                return;
            }
        };
        match asset {
            Asset::Fabric(f) => {
                let Some(piece) = self.selected_piece.clone() else {
                    self.status = "Erst ein Schnittteil wählen".into();
                    return;
                };
                let (f, new) = fabric_into_project(self.history.present(), *f);
                let id = f.id.clone();
                let name = f.name.clone();
                if new && !self.run(Command::AddFabric(f)) {
                    return;
                }
                if self.run(Command::SetPieceFabric {
                    id: piece,
                    fabric_id: id,
                }) {
                    self.status = format!("Stoff: {name}");
                }
            }
            Asset::Avatar(a) => {
                self.status = format!("Avatar: {}", a.name);
                self.set_avatar(*a, None);
            }
            Asset::Template(p) => {
                self.status = format!("Vorlage geöffnet: {}", p.name);
                self.open_template(*p);
            }
        }
    }
}

fn plural(k: AssetKind) -> &'static str {
    match k {
        AssetKind::Fabric => "Stoffe",
        AssetKind::Avatar => "Figuren",
        AssetKind::Template => "Vorlagen",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gs-app-lib-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn ordner_einhaengen_speichern_und_wieder_lesen() {
        let d = tmp("rund");
        let lib_dir = d.join("Meine Stoffe");
        std::fs::create_dir_all(&lib_dir).unwrap();
        let cfg = d.join("cfg/library.json");
        let mut lp = LibraryPanel::with_config(LibraryConfig::default(), Some(cfg.clone()));
        lp.add_root(lib_dir.clone());
        lp.add_root(lib_dir.clone());
        assert_eq!(
            lp.config().roots.len(),
            1,
            "doppelt einhängen wird abgelehnt"
        );
        assert_eq!(lp.config().roots[0].name, "Meine Stoffe");

        let mut f = gs_model::presets::fabrics()[0].clone();
        f.name = "Jersey blau/grün".into();
        let p1 = lp.store_fabric(&f).unwrap();
        let p2 = lp.store_fabric(&f).unwrap();
        assert_ne!(p1, p2, "vorhandene Datei wird nicht überschrieben");
        assert!(
            p1.file_name()
                .unwrap()
                .to_string_lossy()
                .ends_with(".fabric.json")
        );
        lp.store_template(&gs_model::presets::skirt_project())
            .unwrap();

        // Neu starten: Einstellungen kommen aus library.json.
        let cfg2 = LibraryConfig::from_json(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
        let lp2 = LibraryPanel::with_config(cfg2, Some(cfg));
        let own: Vec<_> = lp2
            .library()
            .entries()
            .iter()
            .filter(|e| e.source == "Meine Stoffe")
            .collect();
        assert_eq!(
            own.iter().filter(|e| e.kind == AssetKind::Fabric).count(),
            2
        );
        assert_eq!(
            own.iter().filter(|e| e.kind == AssetKind::Template).count(),
            1
        );
        for e in own {
            assert_eq!(lp2.library().load(e).unwrap().kind(), e.kind);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn projektdateien_des_referenzprogramms_werden_als_vorlage_gelistet() {
        let d = tmp("ref");
        std::fs::create_dir_all(&d).unwrap();
        // kaputte Datei: wird gelistet, Laden meldet einen Fehler statt abzustürzen
        std::fs::write(d.join("muster.zprj"), b"kein archiv").unwrap();
        let mut cfg = LibraryConfig::default();
        cfg.roots.push(LibraryRoot {
            name: "Eigene".into(),
            path: d.clone(),
            enabled: true,
        });
        let lp = LibraryPanel::with_config(cfg, None);
        assert!(lp.library().importer_ids().contains(&"ref.project"));
        let e = lp
            .library()
            .entries()
            .iter()
            .find(|e| e.name == "muster")
            .expect("Eintrag");
        assert_eq!(e.kind, AssetKind::Template);
        assert!(lp.library().load(e).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn ohne_ordner_kein_speichern() {
        let mut lp = LibraryPanel::with_config(LibraryConfig::default(), None);
        assert!(
            lp.store_template(&gs_model::presets::empty_project())
                .is_err()
        );
    }

    #[test]
    fn stoff_mit_gleicher_kennung_aber_anderen_werten_bekommt_eigene() {
        let p = gs_model::presets::tshirt_project();
        let f = p.fabrics[0].clone();
        assert!(
            !fabric_into_project(&p, f.clone()).1,
            "gleicher Stoff wird wiederverwendet"
        );
        let mut g = f.clone();
        g.thickness += 1.0;
        let (g2, new) = fabric_into_project(&p, g);
        assert!(new);
        assert_ne!(g2.id, f.id);
    }
}
