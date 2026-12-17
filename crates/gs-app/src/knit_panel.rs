//! Fenster „Strickstoff“: Maschenprobe bearbeiten und als Stoff anlegen.

use crate::app::GarmentApp;
use gs_model::Command;
use gs_model::knit::Stitch;

fn num(v: f64, d: usize) -> String {
    format!("{v:.d$}").replace('.', ",")
}

impl GarmentApp {
    pub fn knit_window(&mut self, ctx: &egui::Context) {
        let Some(mut s) = self.knit.clone() else {
            return;
        };
        let mut open = true;
        let mut create = false;
        egui::Window::new("Strickstoff aus Maschenprobe")
            .open(&mut open)
            .default_width(380.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Vorlage:");
                    use Stitch::*;
                    for (name, rows) in [
                        ("Jersey", vec![vec![Front; 2]; 2]),
                        ("Rippe 1:1", vec![vec![Front, Back]; 2]),
                        ("Rippe 2:2", vec![vec![Front, Front, Back, Back]; 2]),
                        ("Links-Links", vec![vec![Front; 2], vec![Back; 2]]),
                        ("Perlfang", vec![vec![Front, Tuck], vec![Tuck, Front]]),
                    ] {
                        if ui.small_button(name).clicked() {
                            s.stitches = rows;
                        }
                    }
                });
                let (mut rows, mut cols) =
                    (s.stitches.len(), s.stitches.first().map_or(1, |r| r.len()));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut cols)
                            .range(1..=12)
                            .prefix("Stäbchen "),
                    );
                    ui.add(
                        egui::DragValue::new(&mut rows)
                            .range(1..=12)
                            .prefix("Reihen "),
                    );
                });
                s.stitches.resize(rows, vec![Stitch::Front; cols]);
                for r in &mut s.stitches {
                    r.resize(cols, Stitch::Front);
                }
                ui.weak("Feld anklicken wechselt: V rechts · – links · T Fang · · Flottung");
                egui::Grid::new("maschen")
                    .spacing([2.0, 2.0])
                    .show(ui, |ui| {
                        for r in &mut s.stitches {
                            for st in r.iter_mut() {
                                if ui
                                    .add_sized([22.0, 22.0], egui::Button::new(st.symbol()))
                                    .on_hover_text(st.label())
                                    .clicked()
                                {
                                    let k = Stitch::ALL.iter().position(|x| x == st).unwrap_or(0);
                                    *st = Stitch::ALL[(k + 1) % Stitch::ALL.len()];
                                }
                            }
                            ui.end_row();
                        }
                    });
                ui.add(egui::Slider::new(&mut s.yarn_mm, 0.1..=4.0).text("Garn (mm)"));
                ui.add(
                    egui::Slider::new(&mut s.gauge, 3.0..=40.0).text("Teilung (Nadeln je Zoll)"),
                );
                ui.add(egui::Slider::new(&mut s.tightness, 0.0..=1.0).text("Festigkeit"));
                let r = s.fabric("vorschau", "Vorschau");
                let f = &r.fabric;
                ui.separator();
                ui.label(format!(
                    "{} tex · Maschenlänge {} mm · {} Stäbchen und {} Reihen je cm",
                    num(r.tex, 0),
                    num(r.loop_mm, 1),
                    num(r.wales_per_cm, 1),
                    num(r.courses_per_cm, 1)
                ));
                ui.label(format!(
                    "{} g/m² · Dicke {} mm · Zug längs {} / quer {} N/m · Biegung {} µN·m",
                    num(f.density, 0),
                    num(f.thickness, 1),
                    num(f.stretch_warp, 0),
                    num(f.stretch_weft, 0),
                    num(f.bend_warp, 2)
                ));
                ui.weak("Geschätzt aus der Maschengeometrie, ausgehend vom Baumwolljersey.");
                create = ui.button("Als Stoff anlegen").clicked();
            });
        if create {
            let project = self.history.present().clone();
            let id = project.fresh_id("strick");
            let n = project
                .fabrics
                .iter()
                .filter(|f| f.id.starts_with("strick"))
                .count()
                + 1;
            let f = s.fabric(&id, &format!("Strickstoff {n}")).fabric;
            if self.run(Command::AddFabric(f)) {
                self.status = format!("Strickstoff {n} angelegt; im Stoffmenü des Teils wählbar.");
            }
        }
        self.knit = open.then_some(s);
    }
}
