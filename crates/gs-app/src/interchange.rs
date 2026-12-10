//! Austausch mit anderen Programmen über offene Formate: Schnitt als DXF
//! (ASTM/AAMA, mit Gradiertabelle), Kleidung als OBJ, Figur aus OBJ.

use crate::app::GarmentApp;
use gs_export::cache::{write_mdd, write_pc2};
use gs_export::collada::read_collada;
use gs_export::dxf_read::read_dxf;
use gs_export::fbx::{read_fbx, write_garment_fbx};
use gs_export::obj::{ObjUnit, avatar_from_mesh, avatar_from_obj, write_garment_obj};
use gs_export::pattern::{hpgl_to_dxf, pdf_to_dxf};
use gs_export::pattern_import::project_from_pattern;
use gs_export::ref_project::project_from_ref;
use gs_export::rul::read_rul;
use gs_export::usd::{write_garment_usda, write_usdz};

impl GarmentApp {
    /// Schnitt aus einer DXF-Datei als neues Projekt; eine gleichnamige
    /// `.rul`-Datei daneben wird als Gradiertabelle gelesen.
    pub fn import_pattern_dxf(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "Schnitt (DXF-AAMA/ASTM, PLT, PDF, AI, Projektdatei des Referenzprogramms)",
                &[
                    "dxf", "DXF", "plt", "PLT", "hpgl", "HPGL", "pdf", "PDF", "ai", "AI", "zprj",
                    "ZPRJ", "zpac", "ZPAC",
                ],
            )
            .pick_file()
        else {
            return;
        };
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zprj") || e.eq_ignore_ascii_case("zpac"))
        {
            self.import_ref_project(&path);
            return;
        }
        let pat = match std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|b| {
                let plt = path.extension().is_some_and(|e| {
                    e.eq_ignore_ascii_case("plt") || e.eq_ignore_ascii_case("hpgl")
                });
                let pdf = path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf") || e.eq_ignore_ascii_case("ai"));
                if plt {
                    hpgl_to_dxf(&String::from_utf8_lossy(&b)).and_then(|d| read_dxf(&d))
                } else if pdf {
                    pdf_to_dxf(&b).and_then(|d| read_dxf(&d))
                } else {
                    read_dxf(&b)
                }
            }) {
            Ok(p) => p,
            Err(e) => {
                self.status = format!("Schnitt lässt sich nicht lesen: {e}");
                return;
            }
        };
        let rul_path = ["rul", "RUL"]
            .iter()
            .map(|e| path.with_extension(e))
            .find(|p| p.exists());
        let rul = match rul_path.as_ref().map(std::fs::read) {
            Some(Ok(b)) => match read_rul(&String::from_utf8_lossy(&b)) {
                Ok(t) => Some(t),
                Err(e) => {
                    self.status = format!("Gradiertabelle übergangen: {e}");
                    None
                }
            },
            _ => None,
        };
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let (project, notes) = project_from_pattern(&pat, rul.as_ref(), &name);
        let sizes = project.grading.as_ref().map_or(1, |g| g.sizes.len());
        let mut status = format!(
            "Schnitt importiert: {} Teile, {} Größe{}{}",
            project.pieces.len(),
            sizes,
            if sizes == 1 { "" } else { "n" },
            if rul.is_some() { " (mit .rul)" } else { "" }
        );
        if !notes.is_empty() {
            status.push_str(" – ");
            status.push_str(&notes.join("; "));
        }
        self.history.replace(project);
        self.reset_sim();
        self.selected_piece = None;
        self.selected_point = None;
        self.selected_trim = None;
        self.file_path = None;
        self.status = status;
    }

    /// Projektdatei des Referenzprogramms als neues Projekt (Schnittteile,
    /// Nähte, Lagen, Stoffnamen).
    pub fn import_ref_project(&mut self, path: &std::path::Path) {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let (project, notes) = match std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| project_from_ref(&b, &name))
        {
            Ok(r) => r,
            Err(e) => {
                self.status = format!("Projektdatei lässt sich nicht lesen: {e}");
                return;
            }
        };
        let mut status = format!(
            "Projektdatei importiert: {} Teile, {} Nähte",
            project.pieces.len(),
            project.seams.len()
        );
        if !notes.is_empty() {
            status.push_str(" – ");
            status.push_str(&notes.join("; "));
        }
        self.history.replace(project);
        self.reset_sim();
        self.selected_piece = None;
        self.selected_point = None;
        self.selected_trim = None;
        self.file_path = None;
        self.status = status;
    }

    /// Simuliertes Kleidungsstück als OBJ mit Materialdatei (mm).
    pub fn export_obj(&mut self) {
        let Some(sim) = self.sim.as_mut() else {
            self.status = "Erst simulieren, dann als OBJ ausgeben".into();
            return;
        };
        let pos = sim.positions();
        let project = sim.built_from.clone();
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Wavefront OBJ", &["obj"])
            .set_file_name(format!("{}.obj", project.name))
            .save_file()
        else {
            return;
        };
        let mtl_path = path.with_extension("mtl");
        let mtl_name = mtl_path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "kleidung.mtl".into());
        let f = write_garment_obj(
            &project,
            &sim.prep.mesh,
            &pos,
            ObjUnit::Millimeter,
            &mtl_name,
        );
        self.status =
            match std::fs::write(&path, &f.obj).and_then(|()| std::fs::write(&mtl_path, &f.mtl)) {
                Ok(()) => format!(
                    "Exportiert: {} ({} KB, Millimeter)",
                    path.display(),
                    f.obj.len() / 1024
                ),
                Err(e) => format!("Export fehlgeschlagen: {e}"),
            };
    }

    /// Simuliertes Kleidungsstück als FBX (ASCII 7.4, mm).
    pub fn export_fbx(&mut self) {
        let Some(sim) = self.sim.as_mut() else {
            self.status = "Erst simulieren, dann als FBX ausgeben".into();
            return;
        };
        let pos = sim.positions();
        let project = sim.built_from.clone();
        let Some(path) = rfd::FileDialog::new()
            .add_filter("FBX", &["fbx"])
            .set_file_name(format!("{}.fbx", project.name))
            .save_file()
        else {
            return;
        };
        let text = write_garment_fbx(&project, &sim.prep.mesh, &pos, ObjUnit::Millimeter);
        self.status = match std::fs::write(&path, &text) {
            Ok(()) => format!("Exportiert: {} ({} KB)", path.display(), text.len() / 1024),
            Err(e) => format!("Export fehlgeschlagen: {e}"),
        };
    }

    /// Simuliertes Kleidungsstück als USD: `.usda` (Text) oder `.usdz` (Paket), mm.
    pub fn export_usd(&mut self) {
        let Some(sim) = self.sim.as_mut() else {
            self.status = "Erst simulieren, dann als USD ausgeben".into();
            return;
        };
        let pos = sim.positions();
        let project = sim.built_from.clone();
        let Some(path) = rfd::FileDialog::new()
            .add_filter("USD-Paket", &["usdz"])
            .add_filter("USD-Text", &["usda"])
            .set_file_name(format!("{}.usdz", project.name))
            .save_file()
        else {
            return;
        };
        let usda = write_garment_usda(&project, &sim.prep.mesh, &[pos], 30.0, ObjUnit::Millimeter);
        let zipped = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("usdz"));
        let data = if zipped {
            write_usdz(&[("kleidung.usda", usda.as_bytes())])
        } else {
            usda.into_bytes()
        };
        self.status = match std::fs::write(&path, &data) {
            Ok(()) => format!("Exportiert: {} ({} KB)", path.display(), data.len() / 1024),
            Err(e) => format!("Export fehlgeschlagen: {e}"),
        };
    }

    /// Aufnahme der laufenden Simulation beginnen oder beenden.
    pub fn toggle_recording(&mut self) {
        let Some(sim) = self.sim.as_mut() else {
            self.status = "Erst simulieren, dann aufnehmen".into();
            return;
        };
        match sim.recording.take() {
            Some(r) => {
                self.status = format!("Aufnahme beendet: {} Bilder", r.len());
                self.recorded = Some(r);
            }
            None => {
                sim.recording = Some(vec![sim.positions()]);
                sim.running = true;
                self.status = "Aufnahme läuft (30 Bilder/s)".into();
            }
        }
    }

    /// Aufnahme als OBJ-Folge, MDD, PC2 oder USD; zu MDD und PC2 kommt das
    /// Netz als OBJ mit gleichem Namen dazu.
    pub fn export_recording(&mut self) {
        let (Some(frames), Some(sim)) = (self.recorded.clone(), self.sim.as_ref()) else {
            self.status = "Keine Aufnahme vorhanden".into();
            return;
        };
        let project = sim.built_from.clone();
        let mesh = &sim.prep.mesh;
        if frames.first().is_none_or(|f| f.len() < mesh.vertex_count()) {
            self.status = "Die Aufnahme passt nicht mehr zum Schnitt".into();
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("MDD", &["mdd"])
            .add_filter("PC2", &["pc2"])
            .add_filter("OBJ-Folge", &["obj"])
            .add_filter("USD-Paket", &["usdz"])
            .add_filter("USD-Text", &["usda"])
            .set_file_name(format!("{}.mdd", project.name))
            .save_file()
        else {
            return;
        };
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let unit = ObjUnit::Millimeter;
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let mtl = format!("{stem}.mtl");
        let write_obj = |p: &std::path::Path, f: &Vec<[f32; 4]>| {
            let o = write_garment_obj(&project, mesh, f, unit, &mtl);
            std::fs::write(p, o.obj)?;
            std::fs::write(p.with_file_name(&mtl), o.mtl)
        };
        let res: std::io::Result<()> = match ext.as_str() {
            "mdd" | "pc2" => {
                let data = if ext == "mdd" {
                    write_mdd(mesh, &frames, 30.0, unit)
                } else {
                    write_pc2(mesh, &frames, unit)
                };
                std::fs::write(&path, data)
                    .and_then(|()| write_obj(&path.with_extension("obj"), &frames[0]))
            }
            "obj" => frames.iter().enumerate().try_for_each(|(k, f)| {
                write_obj(&path.with_file_name(format!("{stem}_{:04}.obj", k + 1)), f)
            }),
            _ => {
                let usda = write_garment_usda(&project, mesh, &frames, 30.0, unit);
                if ext == "usdz" {
                    std::fs::write(&path, write_usdz(&[("kleidung.usda", usda.as_bytes())]))
                } else {
                    std::fs::write(&path, usda)
                }
            }
        };
        self.status = match res {
            Ok(()) => format!(
                "Aufnahme ausgegeben: {} ({} Bilder)",
                path.display(),
                frames.len()
            ),
            Err(e) => format!("Ausgabe fehlgeschlagen: {e}"),
        };
    }

    /// Figur aus FBX oder COLLADA (Netz in Ruhelage, Knochen nur für die Bezugspunkte).
    pub fn load_avatar_scene(&mut self, path: &std::path::Path) {
        let dae = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dae"));
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let res = std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| {
                if dae {
                    read_collada(&String::from_utf8_lossy(&b)).map(|m| (m, vec![]))
                } else {
                    read_fbx(&b).map(|sc| (sc.mesh, sc.bones))
                }
            })
            .and_then(|(m, bones)| avatar_from_mesh(&m, &bones, &name));
        match res {
            Ok(a) => {
                let h = a.positions.iter().map(|p| p.y).fold(0.0f32, f32::max);
                self.status = format!(
                    "Avatar {}: {} Punkte, {:.2} m ({}, ohne Skelett)",
                    a.name,
                    a.positions.len(),
                    h,
                    if dae { "COLLADA" } else { "FBX" }
                );
                self.set_avatar(a, None);
            }
            Err(e) => self.status = e,
        }
    }

    /// Figur aus einer OBJ-Datei (ohne Skelett). Die Einheit wird an der
    /// Körpergröße erkannt.
    pub fn load_avatar_obj(&mut self, path: &std::path::Path) {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let text = match std::fs::read(path) {
            Ok(b) => String::from_utf8_lossy(&b).to_string(),
            Err(e) => {
                self.status = e.to_string();
                return;
            }
        };
        // Einheit, bei der die Figur zwischen 1 und 2,3 m groß ist
        let mut last_err = String::new();
        for unit in ObjUnit::ALL {
            match avatar_from_obj(&text, unit, &name) {
                Ok(a) => {
                    let h = a.positions.iter().map(|p| p.y).fold(0.0f32, f32::max);
                    if (1.0..=2.3).contains(&h) {
                        self.status = format!(
                            "Avatar {}: {} Punkte, {:.2} m (OBJ in {}, ohne Skelett)",
                            a.name,
                            a.positions.len(),
                            h,
                            unit.label()
                        );
                        self.set_avatar(a, None);
                        return;
                    }
                }
                Err(e) => last_err = e,
            }
        }
        self.status = if last_err.is_empty() {
            "Die Figur hat in keiner Einheit eine menschliche Größe".into()
        } else {
            last_err
        };
    }
}
