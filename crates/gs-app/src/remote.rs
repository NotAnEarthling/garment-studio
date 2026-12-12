//! Steuerung durch KI-Assistenten: Die MCP-Werkzeuge aus `gs-mcp` wirken über den lokalen
//! Steuerkanal direkt auf das offene Programm. Jede Änderung ist sofort im Fenster zu sehen
//! und lässt sich wie eine eigene mit Strg+Z zurücknehmen.

use crate::app::GarmentApp;
use crate::sim::{AnySolver, Backend};
use gs_avatar::human::HumanParams;
use gs_mcp::{FigureInfo, Host, SimSnapshot, View};
use gs_model::{Command, History, Project};
use gs_render::Scene;
use std::path::{Path, PathBuf};

/// Beantwortet wartende Aufrufe aus dem Steuerkanal (einmal je Bild).
pub fn serve(app: &mut GarmentApp) {
    let Some(server) = &app.remote else { return };
    let mut pending = Vec::new();
    while let Some(r) = server.try_next() {
        pending.push(r);
    }
    for req in pending {
        let result = gs_mcp::tools::call(app, &req.name, &req.arguments);
        app.status = if result.is_error {
            format!("KI: {} fehlgeschlagen", req.name)
        } else {
            format!("KI: {}", req.name)
        };
        let _ = req.reply.send(result.to_value());
    }
}

impl Host for GarmentApp {
    fn mode(&self) -> &'static str {
        "App"
    }

    fn history(&self) -> &History {
        &self.history
    }

    fn apply(&mut self, cmd: &Command) -> Result<(), String> {
        self.history.apply(cmd)
    }

    fn undo(&mut self) -> bool {
        let can = self.history.can_undo();
        self.history.undo();
        can
    }

    fn redo(&mut self) -> bool {
        let can = self.history.can_redo();
        self.history.redo();
        can
    }

    fn open(&mut self, project: Project, path: Option<PathBuf>) {
        self.open_template(project);
        self.file_path = path;
    }

    fn file_path(&self) -> Option<PathBuf> {
        self.file_path.clone()
    }

    fn set_file_path(&mut self, path: PathBuf) {
        self.file_path = Some(path);
    }

    fn set_figure(&mut self, params: HumanParams, with_prop: bool) -> Result<String, String> {
        let (avatar, prop) = self.avatar_panel.apply_params(params, with_prop);
        let mut msg = format!("Figur: {}", avatar.name);
        if let Some(p) = &prop {
            msg.push_str(&format!(" mit {}", p.kind.label()));
        }
        self.set_avatar(avatar, prop);
        Ok(msg)
    }

    fn load_figure(&mut self, path: &Path) -> Result<String, String> {
        let l = gs_export::avatar_file::load_avatar_file(path)?;
        self.set_avatar(l.avatar, None);
        Ok(l.info)
    }

    fn figure(&self) -> FigureInfo {
        let dressing = self.pose_after_dressing.is_some();
        let prop = self
            .pose_after_dressing
            .as_ref()
            .and_then(|(_, p)| p.as_ref())
            .or(self.prop.as_ref());
        FigureInfo {
            name: self.avatar.name.clone(),
            params: self
                .avatar_panel
                .is_human(&self.avatar)
                .then(|| self.avatar_panel.params().clone()),
            prop: prop.map(|p| p.kind.label().to_string()),
            dressing,
        }
    }

    fn set_backend(&mut self, gpu: bool) -> Result<String, String> {
        let want = if gpu { Backend::Gpu } else { Backend::Cpu };
        if self.backend != want {
            self.backend = want;
            self.reset_sim();
        }
        Ok(if gpu {
            format!(
                "Rechnet auf der GPU ({}); Stoff neu angelegt",
                self.ctx.adapter_name
            )
        } else {
            "Rechnet auf der CPU (bitgleich wiederholbar); Stoff neu angelegt".into()
        })
    }

    fn step(&mut self, frames: usize) -> Result<(), String> {
        for _ in 0..frames {
            self.sync_sim();
            self.pose_when_dressed();
            let Some(s) = self.sim.as_mut() else {
                return Err(self.status.clone());
            };
            let was = s.running;
            s.running = true;
            self.advance_frame();
            if let Some(s) = self.sim.as_mut()
                && s.refit.is_none()
            {
                s.running = was;
            }
        }
        if let Some(s) = self.sim.as_mut() {
            s.update_metrics(&self.sdf);
        }
        Ok(())
    }

    fn reset_simulation(&mut self) {
        self.reset_sim();
    }

    fn snapshot(&mut self) -> Result<SimSnapshot<'_>, String> {
        if self.sim.is_none() {
            self.sync_sim();
        }
        let current = self.sim.is_some() && !self.stale();
        let Some(sim) = self.sim.as_mut() else {
            return Err(self.status.clone());
        };
        let x = sim.positions();
        let time = sim.time();
        let backend = match sim.solver {
            AnySolver::Gpu(_) => "GPU",
            AnySolver::Cpu(_) => "CPU",
        };
        Ok(SimSnapshot {
            project: &sim.built_from,
            mesh: &sim.prep.mesh,
            setup: &sim.prep.setup,
            sdf: &self.sdf,
            avatar: &self.avatar,
            x,
            time,
            backend,
            current,
        })
    }

    fn render(&mut self, view: &View) -> Result<image::RgbaImage, String> {
        if self.sim.is_none() {
            self.sync_sim();
        }
        let Some(sim) = self.sim.as_ref() else {
            return Err(self.status.clone());
        };
        let q = &self.ctx.queue;
        if let Some(paint) = &view.paint {
            sim.cloth.set_colors(q, paint.cloth.as_deref());
            sim.cloth.set_overlay(q, None);
            sim.cloth.set_ghost(paint.ghost);
            match &paint.body_pressure {
                Some((p, max)) => {
                    let c = gs_sim::maps::body_pressure_colors(
                        self.avatar_gpu.base_colors(),
                        self.avatar.overlay.as_deref(),
                        p,
                        *max,
                    );
                    self.avatar_gpu.set_colors(q, Some(&c));
                    self.avatar_gpu.show_overlay(q, false);
                }
                None => {
                    self.avatar_gpu.set_colors(q, None);
                    self.avatar_gpu.show_overlay(q, true);
                }
            }
        }
        let ghost = view.paint.as_ref().is_some_and(|p| p.ghost);
        let img = self.renderer.capture(
            &self.ctx,
            view.size,
            &view.camera,
            &Scene {
                avatar: Some(&self.avatar_gpu),
                prop: self.prop_gpu.as_ref(),
                cloth: Some(&sim.cloth),
                trims: (!ghost).then_some(&sim.trims),
                show_avatar: view.show_avatar,
            },
        );
        if view.paint.is_some() {
            // eigene Darstellung wiederherstellen; eine im Fenster gewählte Karte setzt
            // ihre Farben beim nächsten Bild neu
            sim.cloth.set_colors(q, None);
            sim.cloth.set_ghost(false);
            self.avatar_gpu.set_colors(q, None);
            self.avatar_gpu.show_overlay(q, true);
            self.maps.invalidate();
        }
        Ok(img)
    }
}
