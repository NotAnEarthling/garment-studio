//! Werkzeug `karte`: Auswertungskarten (Dehnung, Spannung, Passform, Druck) als Zahlen
//! gesamt und je Teil, auf Wunsch mit eingefärbtem Bild. Rechnet mit denselben Funktionen
//! wie die Karten im Programm (`gs_sim::maps`).

use crate::host::{Host, MapPaint};
use crate::tools::{ToolResult, image_result, view_from_args};
use gs_sim::maps::{MapKind, MapSettings, cloth_colors, evaluate, pressure_on_body};
use serde_json::{Value, json};

/// Umkreis, in dem der Druck vom Stoff auf die Figur übertragen wird (m), wie im Programm.
const BODY_RADIUS: f32 = 0.015;

fn round(x: f32, digits: i32) -> f64 {
    let f = 10f64.powi(digits);
    (x as f64 * f).round() / f
}

/// Flächengewichtetes Mittel und Größtwert je Teil und gesamt.
#[derive(Clone, Copy, Default)]
struct Stat {
    sum: f64,
    weight: f64,
    max: f32,
    over: f64,
}

impl Stat {
    fn add(&mut self, v: f32, w: f32, over: bool) {
        self.sum += (v * w) as f64;
        self.weight += w as f64;
        self.max = self.max.max(v);
        if over {
            self.over += w as f64;
        }
    }
    fn mean(&self) -> f32 {
        if self.weight > 0.0 {
            (self.sum / self.weight) as f32
        } else {
            0.0
        }
    }
    fn share(&self) -> f32 {
        if self.weight > 0.0 {
            (self.over / self.weight) as f32
        } else {
            0.0
        }
    }
}

pub fn map_tool(host: &mut dyn Host, a: &Value) -> Result<ToolResult, String> {
    let art = a.get("art").and_then(Value::as_str).ok_or("`art` fehlt")?;
    let mut s = MapSettings {
        kind: match art {
            "dehnung" => MapKind::Strain,
            "spannung" => MapKind::Stress,
            "passform" => MapKind::Fit,
            "druck" => MapKind::Pressure,
            _ => return Err(format!("Unbekannte Karte „{art}“")),
        },
        stepped: a.get("stufen").and_then(Value::as_bool).unwrap_or(false),
        ..Default::default()
    };
    if let Some(list) = a.get("richtungen").and_then(Value::as_array) {
        let mut d = [false; 4];
        for v in list {
            let k = match v.as_str().unwrap_or_default() {
                "kette" => 0,
                "schuss" => 1,
                "schraeg_rechts" => 2,
                "schraeg_links" => 3,
                o => return Err(format!("Unbekannte Fadenrichtung „{o}“")),
            };
            d[k] = true;
        }
        if d.iter().any(|x| *x) {
            s.directions = d;
        }
    }
    if let Some(m) = a.get("skala_max").and_then(Value::as_f64) {
        let m = m as f32;
        match s.kind {
            MapKind::Strain => s.strain_range = 1.0 + (m / 100.0).max(0.001),
            MapKind::Stress => s.stress_max = m.max(0.1),
            MapKind::Pressure => s.pressure_max = m.max(0.01),
            _ => {}
        }
    }
    let want_image = a.get("bild").and_then(Value::as_bool).unwrap_or(true);

    let snap = host.snapshot()?;
    let setup = snap.setup;
    let ev = evaluate(setup, &snap.x, snap.sdf, snap.project.sim.gravity as f32);
    let fit = ev.fit(setup, &s.fit);
    let piece_of = |tri: [u32; 3]| snap.mesh.piece_of[tri[0] as usize] as usize;
    let names: Vec<String> = snap.project.pieces.iter().map(|p| p.id.clone()).collect();
    let mut per = vec![Stat::default(); names.len()];
    let mut all = Stat::default();
    let mut add = |pc: usize, v: f32, w: f32, over: bool| {
        if let Some(st) = per.get_mut(pc) {
            st.add(v, w, over);
        }
        all.add(v, w, over);
    };
    let mut out = json!({ "karte": art, "zeit_s": round(snap.time, 2), "aktuell": snap.current });
    match s.kind {
        MapKind::Strain => {
            for (t, tri) in setup.triangles.iter().enumerate() {
                let pct = (ev.strain_of(t, s.directions) - 1.0) * 100.0;
                let over = pct > ev.strain_limit[t] * 100.0;
                add(piece_of(*tri), pct, ev.area[t], over);
            }
        }
        MapKind::Stress => {
            for (t, tri) in setup.triangles.iter().enumerate() {
                add(
                    piece_of(*tri),
                    ev.stress[t],
                    ev.area[t],
                    ev.stress[t] > s.stress_max,
                );
            }
        }
        MapKind::Fit => {
            for (t, tri) in setup.triangles.iter().enumerate() {
                let bad = matches!(
                    fit.class[t],
                    Some(gs_sim::maps::Fit::Tight | gs_sim::maps::Fit::CantWear)
                );
                add(piece_of(*tri), if bad { 1.0 } else { 0.0 }, ev.area[t], bad);
            }
            out["eng_anteil_prozent"] = json!(round(fit.tight_share * 100.0, 1));
            out["eng_stellen"] = json!(fit.tight_spots);
            out["nicht_tragbar_anteil_prozent"] = json!(round(fit.cant_share * 100.0, 1));
            out["nicht_tragbar_stellen"] = json!(fit.cant_spots);
            out["schwellen"] = json!({
                "eng_kpa": s.fit.tight_pressure, "nicht_tragbar_kpa": s.fit.cant_pressure,
                "eng_spannung_kpa": s.fit.tight_stress, "nicht_tragbar_spannung_kpa": s.fit.cant_stress,
            });
        }
        MapKind::Pressure => {
            for (v, &p) in ev.pressure.iter().enumerate() {
                if ev.contact[v] {
                    add(
                        snap.mesh.piece_of[v] as usize,
                        p,
                        1.0,
                        p > s.fit.tight_pressure,
                    );
                }
            }
        }
        MapKind::None => {}
    }
    let (unit, over_label) = match s.kind {
        MapKind::Strain => ("prozent", "ueber_dehngrenze_prozent"),
        MapKind::Stress => ("kpa", "ueber_skala_prozent"),
        MapKind::Pressure => ("kpa", "ueber_2kpa_anteil_der_anliegenden_punkte_prozent"),
        _ => ("", "eng_oder_nicht_tragbar_prozent"),
    };
    let stat = |st: &Stat| {
        if s.kind == MapKind::Fit {
            json!({ over_label: round(st.share() * 100.0, 1) })
        } else {
            json!({
                format!("mittel_{unit}"): round(st.mean(), 2),
                format!("max_{unit}"): round(st.max, 2),
                over_label: round(st.share() * 100.0, 1),
            })
        }
    };
    out["gesamt"] = stat(&all);
    out["teile"] = json!(
        names
            .iter()
            .zip(&per)
            .filter(|(_, st)| st.weight > 0.0)
            .map(|(n, st)| {
                let mut v = stat(st);
                v["teil"] = json!(n);
                v
            })
            .collect::<Vec<_>>()
    );
    if !want_image {
        return Ok(ToolResult::json(&out));
    }
    // Farben wie im Programm
    let paint = match cloth_colors(setup, &ev, Some(&fit), &s) {
        Some(c) => MapPaint {
            cloth: Some(c),
            body_pressure: None,
            ghost: false,
        },
        None => {
            let p = pressure_on_body(&snap.avatar.positions, &snap.x, &ev, BODY_RADIUS);
            MapPaint {
                cloth: Some(vec![[236, 236, 234]; setup.count]),
                body_pressure: Some((p, s.pressure_max)),
                ghost: true,
            }
        }
    };
    let mut view = view_from_args(a)?;
    view.paint = Some(paint);
    let text = serde_json::to_string_pretty(&out).unwrap_or_default();
    image_result(host, &view, a.get("pfad").and_then(Value::as_str), text)
}
