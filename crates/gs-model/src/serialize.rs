//! Laden und Speichern als `.garment.json` mit verständlichen Fehlermeldungen.

use crate::types::*;

#[derive(Debug, Clone, PartialEq)]
pub struct ProjectError(pub String);

impl std::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Ungültige Projektdatei: {}", self.0)
    }
}

impl std::error::Error for ProjectError {}

pub fn serialize_project(p: &Project) -> String {
    serde_json::to_string_pretty(p).expect("Projekt lässt sich immer serialisieren")
}

fn check(cond: bool, msg: impl FnOnce() -> String) -> Result<(), ProjectError> {
    if cond {
        Ok(())
    } else {
        Err(ProjectError(msg()))
    }
}

/// Hebt ältere Dokumente auf die aktuelle Version. Version 1 ist die erste.
fn migrate(raw: serde_json::Value) -> Result<serde_json::Value, ProjectError> {
    let v = raw
        .get("version")
        .and_then(|v| v.as_f64())
        .ok_or_else(|| ProjectError("Versionsnummer fehlt".into()))?;
    check(v <= SCHEMA_VERSION as f64, || {
        format!("Version {v} ist neuer als dieses Programm ({SCHEMA_VERSION})")
    })?;
    Ok(migrate_fabrics(raw))
}

/// Stoffe aus Etappe 1 (und der Web-Fassung) hatten nur zwei Nachgiebigkeiten.
/// Bekannte Stoffe bekommen die Werte der Bibliothek, andere grob umgerechnete.
fn migrate_fabrics(mut raw: serde_json::Value) -> serde_json::Value {
    use serde_json::{Value, json};
    let library = crate::presets::fabrics();
    if let Some(list) = raw.get_mut("fabrics").and_then(Value::as_array_mut) {
        for f in list.iter_mut() {
            let Some(obj) = f.as_object_mut() else {
                continue;
            };
            if obj.contains_key("stretchWarp") {
                continue;
            }
            let id = obj.get("id").and_then(Value::as_str).unwrap_or_default();
            let known = library.iter().find(|l| l.id == id);
            let stretch = known
                .map(|l| (l.stretch_warp, l.stretch_weft, l.shear))
                .unwrap_or_else(|| {
                    let c = obj
                        .get("stretchCompliance")
                        .and_then(Value::as_f64)
                        .unwrap_or(1e-6);
                    let e = (0.866 / c.max(1e-12)).clamp(50.0, 200_000.0);
                    (e, e, e / 20.0)
                });
            let bend = known
                .map(|l| (l.bend_warp, l.bend_weft, l.buckling))
                .unwrap_or((5.0, 5.0, 0.5));
            obj.remove("stretchCompliance");
            obj.remove("bendCompliance");
            obj.insert("stretchWarp".into(), json!(stretch.0));
            obj.insert("stretchWeft".into(), json!(stretch.1));
            obj.insert("shear".into(), json!(stretch.2));
            obj.insert("bendWarp".into(), json!(bend.0));
            obj.insert("bendWeft".into(), json!(bend.1));
            obj.insert("buckling".into(), json!(bend.2));
        }
    }
    raw
}

/// Liest und prüft ein Projekt.
pub fn parse_project(json: &str) -> Result<Project, ProjectError> {
    let raw: serde_json::Value =
        serde_json::from_str(json).map_err(|_| ProjectError("kein JSON".into()))?;
    check(raw.is_object(), || "kein Objekt".into())?;
    let raw = migrate(raw)?;
    let p: Project = serde_json::from_value(raw).map_err(|e| ProjectError(format!("{e}")))?;
    check(!p.fabrics.is_empty(), || {
        "mindestens ein Stoff nötig".into()
    })?;
    let mut ids = std::collections::HashSet::new();
    for pc in &p.pieces {
        check(ids.insert(pc.id.as_str()), || {
            format!("Teil-ID doppelt ({})", pc.id)
        })?;
        check(pc.outline.len() >= 3, || {
            format!("{}: Kontur braucht 3 Punkte", pc.id)
        })?;
        for pt in &pc.outline {
            check(pt.x.is_finite() && pt.y.is_finite(), || {
                format!("{}: Punkt ohne Koordinaten", pc.id)
            })?;
        }
        check(pc.resolution.is_finite() && pc.resolution > 0.0, || {
            format!("{}: Auflösung", pc.id)
        })?;
        check(p.fabric(&pc.fabric_id).is_some(), || {
            format!("{}: Stoff {} fehlt", pc.id, pc.fabric_id)
        })?;
    }
    for s in &p.seams {
        check(!s.a.is_empty() && !s.b.is_empty(), || {
            format!("Naht {}: leere Seite", s.id)
        })?;
        for side in s.sides() {
            let pc = p.piece(&side.piece_id).ok_or_else(|| {
                ProjectError(format!("Naht {}: Teil {} fehlt", s.id, side.piece_id))
            })?;
            check(side.edge < pc.outline.len(), || {
                format!("Naht {}: Kante", s.id)
            })?;
            check(side.from.is_finite() && side.to.is_finite(), || {
                format!("Naht {}: Abschnitt", s.id)
            })?;
        }
    }
    for pin in &p.pins {
        check(p.piece(&pin.piece_id).is_some(), || {
            format!("Pin {}: Teil {} fehlt", pin.id, pin.piece_id)
        })?;
    }
    let t = &p.trims;
    let side_ok = |side: &SeamSide| {
        p.piece(&side.piece_id)
            .is_some_and(|pc| side.edge < pc.outline.len())
            && side.from.is_finite()
            && side.to.is_finite()
    };
    for x in &t.topstitches {
        check(side_ok(&x.side), || {
            format!("Steppnaht {}: Kante fehlt", x.id)
        })?;
    }
    for x in &t.pipings {
        check(side_ok(&x.side), || format!("Paspel {}: Kante fehlt", x.id))?;
    }
    for z in &t.zippers {
        check(side_ok(&z.a) && side_ok(&z.b), || {
            format!("Reißverschluss {}: Kante fehlt", z.id)
        })?;
    }
    for b in &t.buttons {
        check(p.piece(&b.piece_id).is_some(), || {
            format!("Knopf {}: Teil {} fehlt", b.id, b.piece_id)
        })?;
    }
    for h in &t.buttonholes {
        check(p.piece(&h.piece_id).is_some(), || {
            format!("Knopfloch {}: Teil {} fehlt", h.id, h.piece_id)
        })?;
        check(
            h.button.as_ref().is_none_or(|b| t.button(b).is_some()),
            || format!("Knopfloch {}: Knopf fehlt", h.id),
        )?;
    }
    if let Some(g) = &p.grading {
        check(
            !g.sizes.is_empty() && g.base < g.sizes.len() && g.active < g.sizes.len(),
            || "Größensatz: Grund- oder aktive Größe fehlt".into(),
        )?;
    }
    Ok(p)
}
