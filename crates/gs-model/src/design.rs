//! Oberfläche für den schnellen Entwurf: Stofffarben je Teil und Druckmotive, die auf
//! dem Schnittteil liegen (wie ein echter Druck auf dem Stoff). Sie ändern nichts an der
//! Simulation, nur an der Darstellung und an Bild- und Videoausgaben.

use crate::Vec2;
use serde::{Deserialize, Serialize};

/// Farbe eines Teils (sRGB).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PieceColor {
    pub piece_id: String,
    pub rgb: [u8; 3],
}

/// Druckmotiv auf einem Schnittteil. Lage im Koordinatensystem des Teils (mm,
/// y nach oben, von außen betrachtet); das Bild steht aufrecht, wenn `rotation` 0 ist.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Print {
    pub id: String,
    pub piece_id: String,
    /// Bilddatei (PNG/JPEG, Transparenz wird beachtet), absolut oder relativ zur Projektdatei.
    pub image: String,
    /// Mitte des Motivs (mm)
    pub center: Vec2,
    /// Breite des Motivs (mm); die Höhe folgt dem Seitenverhältnis des Bilds.
    pub width: f64,
    /// Drehung gegen den Uhrzeigersinn (Grad)
    #[serde(default)]
    pub rotation: f64,
    /// Deckkraft 0…1
    #[serde(default = "one")]
    pub opacity: f64,
    /// An den Kanten des Teils abschneiden; sonst läuft das Motiv über Nähte auf die
    /// angenähten Teile weiter (Schriftzug von der Brust auf den Ärmel).
    #[serde(default, skip_serializing_if = "is_false")]
    pub clip: bool,
}

fn one() -> f64 {
    1.0
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Print {
    /// Bildkoordinaten (0…1, v nach unten) eines Punkts im Teil; außerhalb des
    /// Motivs liegen sie außerhalb von 0…1. `aspect` ist Höhe / Breite des Bilds.
    pub fn uv(&self, p: Vec2, aspect: f64) -> [f64; 2] {
        let (s, c) = self.rotation.to_radians().sin_cos();
        let d = [p[0] - self.center[0], p[1] - self.center[1]];
        // in das gedrehte Motiv zurückdrehen
        let x = c * d[0] + s * d[1];
        let y = -s * d[0] + c * d[1];
        let w = self.width.max(1e-6);
        let h = w * aspect.max(1e-6);
        [x / w + 0.5, 0.5 - y / h]
    }
}

/// Allover-Muster: ein Bild, das sich als Kachel über ganze Teile wiederholt, wie bei
/// bedrucktem Stoff vor dem Zuschnitt. Es folgt dem Fadenlauf des Teils; an Nähten
/// läuft es (wie in echt) nicht durch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FabricPattern {
    /// Bilddatei, absolut oder relativ zur Projektdatei
    pub image: String,
    /// Breite einer Kachel (mm)
    pub tile: f64,
    /// Drehung gegen den Fadenlauf (Grad)
    #[serde(default)]
    pub rotation: f64,
    /// Verschiebung der Kacheln (mm)
    #[serde(default)]
    pub offset: Vec2,
    /// Deckkraft 0…1
    #[serde(default = "one")]
    pub opacity: f64,
    /// Teile mit dem Muster; leer = alle
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pieces: Vec<String>,
}

impl FabricPattern {
    pub fn covers(&self, piece_id: &str) -> bool {
        self.pieces.is_empty() || self.pieces.iter().any(|p| p == piece_id)
    }

    /// Kachelkoordinaten (0…1, v nach unten) eines Punkts im Teil mit Fadenlauf `grain`
    /// (Grad). `aspect` ist Höhe / Breite des Bilds.
    pub fn uv(&self, p: Vec2, grain: f64, aspect: f64) -> [f64; 2] {
        let (s, c) = (self.rotation + grain).to_radians().sin_cos();
        let d = [p[0] - self.offset[0], p[1] - self.offset[1]];
        let x = c * d[0] + s * d[1];
        let y = -s * d[0] + c * d[1];
        let w = self.tile.max(1.0);
        let h = w * aspect.max(1e-6);
        [(x / w).rem_euclid(1.0), (-y / h).rem_euclid(1.0)]
    }
}

/// Farben und Motive eines Entwurfs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Design {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<PieceColor>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prints: Vec<Print>,
    /// Allover-Muster unter den Motiven (das letzte liegt oben)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patterns: Vec<FabricPattern>,
}

/// Farbvariante: ein benannter Stand der Oberfläche (Farben, Muster, Motive).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Colorway {
    pub id: String,
    pub name: String,
    pub design: Design,
}

impl Design {
    pub fn is_empty(&self) -> bool {
        self.colors.is_empty() && self.prints.is_empty() && self.patterns.is_empty()
    }

    /// Eigene Farbe eines Teils, falls gesetzt.
    pub fn color_of(&self, piece_id: &str) -> Option<[u8; 3]> {
        self.colors
            .iter()
            .find(|c| c.piece_id == piece_id)
            .map(|c| c.rgb)
    }

    /// Setzt die Farbe eines Teils (`None` nimmt sie zurück).
    pub fn set_color(&mut self, piece_id: &str, rgb: Option<[u8; 3]>) {
        self.colors.retain(|c| c.piece_id != piece_id);
        if let Some(rgb) = rgb {
            self.colors.push(PieceColor {
                piece_id: piece_id.into(),
                rgb,
            });
        }
    }

    /// Neue, noch freie Kennung für ein Motiv.
    pub fn fresh_print_id(&self) -> String {
        (1..)
            .map(|i| format!("print{i}"))
            .find(|id| !self.prints.iter().any(|p| &p.id == id))
            .expect("freie Kennung")
    }
}

/// Vorschlag für ein neues Motiv auf einem Teil: Mitte (mm) und Breite (mm). Es sitzt
/// mittig in der Breite, etwas oberhalb der halben Höhe (Brust oder Rücken), und
/// nimmt höchstens die Hälfte der Teilbreite ein.
pub fn suggested_placement(piece: &crate::Piece) -> (Vec2, f64) {
    let b = crate::geometry::bounds(&crate::geometry::outline_polygon(&piece.outline, 12));
    let w = (b.max_x - b.min_x).max(10.0);
    let h = (b.max_y - b.min_y).max(10.0);
    let center = [(b.min_x + b.max_x) / 2.0, b.min_y + h * 0.62];
    (center, (w * 0.5).min(280.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motiv_mitte_und_ecken() {
        let p = Print {
            id: "p".into(),
            piece_id: "front".into(),
            image: "x.png".into(),
            center: [0.0, 400.0],
            width: 200.0,
            rotation: 0.0,
            opacity: 1.0,
            clip: false,
        };
        assert_eq!(p.uv([0.0, 400.0], 0.5), [0.5, 0.5]);
        // links oben im Teil = links oben im Bild
        let tl = p.uv([-100.0, 450.0], 0.5);
        assert!((tl[0]).abs() < 1e-9 && tl[1].abs() < 1e-9, "{tl:?}");
        // um 90° gedreht: oben im Bild zeigt nach links (−x)
        let m = FabricPattern {
            image: "m.png".into(),
            tile: 100.0,
            rotation: 0.0,
            offset: [0.0, 0.0],
            opacity: 1.0,
            pieces: vec![],
        };
        // Kacheln wiederholen sich alle 100 mm
        let a = m.uv([30.0, -20.0], 0.0, 1.0);
        let b = m.uv([130.0, 80.0], 0.0, 1.0);
        assert!((a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
        assert!(m.covers("front"));
        let r = Print {
            rotation: 90.0,
            ..p
        };
        let top = r.uv([-50.0, 400.0], 0.5);
        assert!(
            (top[0] - 0.5).abs() < 1e-9 && top[1].abs() < 1e-9,
            "{top:?}"
        );
    }
}
