//! Gradierung: aus der gezeichneten Grundgröße entsteht ein Größensatz.
//!
//! Jeder Konturpunkt trägt eine Gradierregel (Verschiebung in mm je
//! Größenschritt). Jede Größe hat einen Schrittwert gegenüber der Grundgröße,
//! etwa −2, −1, 0, 1, 2, 3, 4,5; ungleiche Sprünge (z. B. 6 statt 4 cm Umfang ab
//! Größe 44) ergeben sich über gebrochene Schrittwerte. Innenlinien und Pins
//! folgen der Kontur über eine abstandsgewichtete Mittelung.

use crate::geometry::{P2, bounds, outline_polygon};
use crate::types::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GradeSize {
    pub name: String,
    /// Größenschritte gegenüber der Grundgröße (Grundgröße = 0).
    pub step: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Grading {
    pub sizes: Vec<GradeSize>,
    /// Index der gezeichneten Größe.
    pub base: usize,
    /// Index der Größe, die simuliert und angezeigt wird.
    pub active: usize,
}

impl Grading {
    /// Gleichmäßige Schritte; `base` ist der Index der gezeichneten Größe.
    pub fn even(names: &[&str], base: usize) -> Self {
        Self {
            sizes: names
                .iter()
                .enumerate()
                .map(|(i, n)| GradeSize {
                    name: (*n).into(),
                    step: i as f64 - base as f64,
                })
                .collect(),
            base,
            active: base,
        }
    }

    /// Damengrößen 34 bis 46 mit Grundgröße 38. Bis 44 wächst der Oberweitenumfang
    /// um 4 cm je Größe, darüber um 6 cm (Schrittwert 1,5).
    pub fn women() -> Self {
        let mut g = Self::even(&["34", "36", "38", "40", "42", "44", "46"], 2);
        g.sizes[6].step = 4.5;
        g
    }

    pub fn base_name(&self) -> &str {
        self.sizes.get(self.base).map_or("", |s| &s.name)
    }

    pub fn active_name(&self) -> &str {
        self.sizes.get(self.active).map_or("", |s| &s.name)
    }

    pub fn step(&self, size: usize) -> f64 {
        self.sizes.get(size).map_or(0.0, |s| s.step)
    }

    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.sizes.iter().position(|s| s.name == name)
    }

    /// Indizes und Schritte in Ordnung bringen (nach dem Bearbeiten der Liste).
    pub fn sanitized(mut self) -> Option<Self> {
        if self.sizes.is_empty() {
            return None;
        }
        let n = self.sizes.len();
        self.base = self.base.min(n - 1);
        self.active = self.active.min(n - 1);
        let b = self.sizes[self.base].step;
        for s in &mut self.sizes {
            s.step = if s.step.is_finite() { s.step - b } else { 0.0 };
        }
        Some(self)
    }
}

fn shifted(p: &OutlinePoint, step: f64) -> OutlinePoint {
    let g = p.grade.unwrap_or([0.0; 2]);
    OutlinePoint {
        x: p.x + g[0] * step,
        y: p.y + g[1] * step,
        ..p.clone()
    }
}

/// Verschiebung an einer beliebigen Stelle des Teils: inverse Abstandsquadrate
/// über die Konturpunkte (exakt an einem Punkt).
pub fn displacement_at(pc: &Piece, at: P2, step: f64) -> P2 {
    let (mut sw, mut sx, mut sy) = (0.0, 0.0, 0.0);
    for p in &pc.outline {
        let g = p.grade.unwrap_or([0.0; 2]);
        let d2 = (p.x - at[0]).powi(2) + (p.y - at[1]).powi(2);
        if d2 < 1e-9 {
            return [g[0] * step, g[1] * step];
        }
        let w = 1.0 / d2;
        sw += w;
        sx += w * g[0];
        sy += w * g[1];
    }
    if sw == 0.0 {
        return [0.0; 2];
    }
    [sx / sw * step, sy / sw * step]
}

/// Teil in der Größe mit Schrittwert `step`.
pub fn graded_piece(pc: &Piece, step: f64) -> Piece {
    if step == 0.0 || !has_rules(pc) {
        return pc.clone();
    }
    let mut out = pc.clone();
    out.outline = pc.outline.iter().map(|p| shifted(p, step)).collect();
    for sh in &mut out.internal_shapes {
        // Innenformen ohne eigene Regeln wandern mit ihrer Mitte
        if sh.outline.iter().any(|p| p.grade.is_some()) {
            sh.outline = sh.outline.iter().map(|p| shifted(p, step)).collect();
        } else {
            let b = bounds(&outline_polygon(&sh.outline, 8));
            let d = displacement_at(
                pc,
                [(b.min_x + b.max_x) / 2.0, (b.min_y + b.max_y) / 2.0],
                step,
            );
            for p in &mut sh.outline {
                p.x += d[0];
                p.y += d[1];
            }
        }
    }
    for l in &mut out.internal_lines {
        for q in &mut l.points {
            let d = displacement_at(pc, *q, step);
            *q = [q[0] + d[0], q[1] + d[1]];
        }
    }
    out
}

/// Hat das Teil überhaupt Gradierregeln?
pub fn has_rules(pc: &Piece) -> bool {
    pc.outline.iter().any(|p| p.grade.is_some())
        || pc
            .internal_shapes
            .iter()
            .any(|s| s.outline.iter().any(|p| p.grade.is_some()))
}

/// Projekt in Größe `size` (Index in den Größensatz). Das Ergebnis hat keinen
/// Größensatz mehr: Es ist genau das, was simuliert oder ausgegeben wird.
pub fn graded(project: &Project, size: usize) -> Project {
    let mut out = project.clone();
    out.grading = None;
    let Some(g) = &project.grading else {
        return out;
    };
    let step = g.step(size);
    if step == 0.0 {
        return out;
    }
    for (pc, src) in out.pieces.iter_mut().zip(&project.pieces) {
        *pc = graded_piece(src, step);
    }
    for pin in &mut out.pins {
        if let Some(pc) = project.piece(&pin.piece_id) {
            let d = displacement_at(pc, pin.at, step);
            pin.at = [pin.at[0] + d[0], pin.at[1] + d[1]];
        }
    }
    // Knöpfe und Knopflöcher wandern mit dem Teil
    let moved = |piece_id: &str, at: crate::Vec2| match project.piece(piece_id) {
        Some(pc) => {
            let d = displacement_at(pc, at, step);
            [at[0] + d[0], at[1] + d[1]]
        }
        None => at,
    };
    for b in &mut out.trims.buttons {
        b.at = moved(&b.piece_id, b.at);
    }
    for h in &mut out.trims.buttonholes {
        h.at = moved(&h.piece_id, h.at);
    }
    out
}

/// Projekt in der eingestellten Größe (das, was simuliert wird).
pub fn active(project: &Project) -> Project {
    let size = project.grading.as_ref().map_or(0, |g| g.active);
    graded(project, size)
}

/// Proportionale Regeln für ein Teil: Die ganze Breite wächst um `width` mm je
/// Größe (symmetrisch zur Mitte), die Länge um `length` mm (die Oberkante bleibt
/// stehen, die Unterkante wandert). Innenformen bekommen dieselben Regeln.
pub fn proportional_rules(pc: &Piece, width: f64, length: f64) -> Piece {
    let b = bounds(&outline_polygon(&pc.outline, 16));
    let (w, h) = ((b.max_x - b.min_x).max(1.0), (b.max_y - b.min_y).max(1.0));
    let cx = (b.min_x + b.max_x) / 2.0;
    let rule = |p: &OutlinePoint| {
        let g = [(p.x - cx) / w * width, (p.y - b.max_y) / h * length];
        let r = |v: f64| (v * 100.0).round() / 100.0 + 0.0;
        Some([r(g[0]), r(g[1])])
    };
    let mut out = pc.clone();
    for p in &mut out.outline {
        p.grade = rule(p);
    }
    for sh in &mut out.internal_shapes {
        for p in &mut sh.outline {
            p.grade = rule(p);
        }
    }
    out
}
