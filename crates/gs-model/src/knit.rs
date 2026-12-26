//! Strickstoff aus einer Maschenprobe: Garn, Teilung, Festigkeit und Maschenbild
//! ergeben Flächengewicht, Dicke und Steifigkeiten eines [`Fabric`].
//!
//! Grundlage ist die Geometrie der Masche (Maschenlänge l, Maschenreihen und
//! -stäbchen je cm nach Munden: Stäbchen = 3,8 / l, Reihen = 5,0 / l, l in cm,
//! trocken entspannt). Die Steifigkeiten werden von unserem Baumwolljersey aus
//! skaliert: Biegesteifigkeit des Garns wächst mit d⁴ (∝ tex²), Zug quer über
//! die Maschen mit Garnbiegung / l⁴, Biegung des Stoffs mit Garnbiegung je
//! Stäbchen (∝ tex² / l). Die Faktoren für Rippe, Links-Links, Fang und Flottung
//! sind Schätzwerte aus der Stricktechnik (entspanntes Maschenbild).

use crate::Fabric;
use serde::{Deserialize, Serialize};

/// Masche einer Probe (wie auf der Strickmaschine).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Stitch {
    /// rechte Masche (vorn)
    Front,
    /// linke Masche (hinten)
    Back,
    /// Fangmasche
    Tuck,
    /// Flottung (Masche nicht gestrickt)
    Miss,
}

impl Stitch {
    pub const ALL: [Stitch; 4] = [Stitch::Front, Stitch::Back, Stitch::Tuck, Stitch::Miss];
    pub fn label(self) -> &'static str {
        match self {
            Stitch::Front => "rechts",
            Stitch::Back => "links",
            Stitch::Tuck => "Fang",
            Stitch::Miss => "Flottung",
        }
    }
    /// Kurzzeichen für das Rasterfeld
    pub fn symbol(self) -> &'static str {
        match self {
            Stitch::Front => "V",
            Stitch::Back => "–",
            Stitch::Tuck => "T",
            Stitch::Miss => "·",
        }
    }
    fn is_back(self) -> bool {
        self == Stitch::Back
    }
}

/// Maschenprobe: Rapport (Reihen × Stäbchen), Garn und Maschine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnitSwatch {
    /// Rapport, je Maschenreihe eine Zeile von Maschen
    pub stitches: Vec<Vec<Stitch>>,
    /// Garndurchmesser (mm)
    pub yarn_mm: f64,
    /// Teilung: Nadeln je Zoll
    pub gauge: f64,
    /// Festigkeit 0 (locker) … 1 (fest); 0,5 = übliche Maschenlänge
    pub tightness: f64,
}

/// Raumdichte des Garns für die Umrechnung Durchmesser ↔ Feinheit (g/cm³)
const YARN_DENSITY: f64 = 0.6;
/// Munden-Konstanten (trocken entspannt), Maschen je cm mal Maschenlänge in cm
const K_WALES: f64 = 3.8;
const K_COURSES: f64 = 5.0;
/// Bezug: unser Baumwolljersey (180 g/m²) als 28er Teilung, 32,6 tex
const REF_TEX: f64 = 32.6;
const REF_LOOP_MM: f64 = 10.0 * K_WALES / (28.0 / 2.54);

/// Eigenschaften eines Strickstoffs, wie sie die Probe ergibt.
#[derive(Clone, Debug, PartialEq)]
pub struct KnitResult {
    pub tex: f64,
    pub loop_mm: f64,
    pub wales_per_cm: f64,
    pub courses_per_cm: f64,
    pub fabric: Fabric,
}

impl KnitSwatch {
    pub fn jersey() -> Self {
        Self {
            stitches: vec![vec![Stitch::Front; 4]; 4],
            yarn_mm: 1.0,
            gauge: 7.0,
            tightness: 0.5,
        }
    }
    /// Garnfeinheit (tex = g je km) aus dem Durchmesser: d = 0,0357 · √(tex / ρ)
    pub fn tex(&self) -> f64 {
        YARN_DENSITY * (self.yarn_mm.clamp(0.05, 10.0) / 0.0357).powi(2)
    }

    /// Anteile im Rapport: Wechsel rechts/links innerhalb der Reihe (Rippe),
    /// zwischen den Reihen (Links-Links), Fang- und Flottungsmaschen.
    fn structure(&self) -> (f64, f64, f64, f64) {
        let rows: Vec<&Vec<Stitch>> = self.stitches.iter().filter(|r| !r.is_empty()).collect();
        if rows.is_empty() {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let n: usize = rows.iter().map(|r| r.len()).sum();
        let (mut aw, mut nw, mut ac, mut nc, mut tuck, mut miss) = (0, 0, 0, 0, 0, 0);
        for (i, r) in rows.iter().enumerate() {
            for (j, s) in r.iter().enumerate() {
                tuck += (*s == Stitch::Tuck) as usize;
                miss += (*s == Stitch::Miss) as usize;
                if r.len() > 1 {
                    nw += 1;
                    aw += (s.is_back() != r[(j + 1) % r.len()].is_back()) as usize;
                }
                if rows.len() > 1 {
                    let below = rows[(i + 1) % rows.len()];
                    if let Some(b) = below.get(j) {
                        nc += 1;
                        ac += (s.is_back() != b.is_back()) as usize;
                    }
                }
            }
        }
        let f = |a: usize, b: usize| if b == 0 { 0.0 } else { a as f64 / b as f64 };
        (f(aw, nw), f(ac, nc), f(tuck, n), f(miss, n))
    }

    /// Stoff aus der Probe (Kennung und Name vom Aufrufer).
    pub fn fabric(&self, id: &str, name: &str) -> KnitResult {
        let tex = self.tex();
        let gauge = self.gauge.clamp(1.0, 60.0);
        let t = self.tightness.clamp(0.0, 1.0);
        // Maschenlänge aus der Teilung, fester gestrickt = kürzer
        let loop_mm = 10.0 * K_WALES / (gauge / 2.54) * (1.15 - 0.3 * t);
        let l_cm = loop_mm / 10.0;
        let (wpc, cpc) = (K_WALES / l_cm, K_COURSES / l_cm);
        let (rib, purl, tuck, miss) = self.structure();
        // Flächengewicht: Maschen je m² · Maschenlänge · Garnmasse je m
        let base_g = wpc * cpc * 1e4 * (loop_mm / 1000.0) * (tex / 1000.0);
        let g_factor =
            (1.0 + 0.5 * rib) * (1.0 + 0.5 * purl) * (1.0 + 0.15 * tuck) * (1.0 + 0.05 * miss);
        let thick_factor = (1.0 + 0.5 * rib.max(purl)) * (1.0 + 0.15 * tuck);
        let warp_factor = (1.0 - 0.65 * purl) * (1.0 - 0.2 * rib) * (1.0 + 0.3 * miss);
        let weft_factor = (1.0 - 0.7 * rib) * (1.0 + 0.3 * tuck) * (1.0 + 0.8 * miss);
        let bend_factor = (1.0 + 0.5 * rib.max(purl)) * (1.0 + 0.2 * tuck);
        // Skalierung gegenüber unserem Baumwolljersey
        let jersey = crate::presets::fabrics()
            .into_iter()
            .find(|f| f.id == "jersey")
            .expect("Baumwolljersey in der Bibliothek");
        let yarn_bend = (tex / REF_TEX).powi(2);
        let stretch = yarn_bend * (REF_LOOP_MM / loop_mm).powi(4);
        let bend = yarn_bend * (REF_LOOP_MM / loop_mm);
        let fabric = Fabric {
            id: id.into(),
            name: name.into(),
            density: round(base_g * g_factor),
            stretch_warp: round(jersey.stretch_warp * stretch * warp_factor),
            stretch_weft: round(jersey.stretch_weft * stretch * weft_factor),
            shear: round(jersey.shear * stretch * (1.0 - 0.4 * rib.max(purl))),
            bend_warp: round(jersey.bend_warp * bend * bend_factor),
            bend_weft: round(jersey.bend_weft * bend * bend_factor),
            bend_bias_right: None,
            bend_bias_left: None,
            buckling: 0.6,
            buckling_weft: None,
            buckling_bias: None,
            // Maschen lassen sich weit ziehen, bevor das Garn gestreckt ist
            stretch_limit: 0.5,
            stretch_stiffening: 3.0,
            damping: 0.2,
            friction: 0.5,
            thickness: round((2.0 * self.yarn_mm * thick_factor).max(1.5)),
            tear_strain: None,
        };
        KnitResult {
            tex,
            loop_mm,
            wales_per_cm: wpc * (1.0 + 0.5 * rib),
            courses_per_cm: cpc * (1.0 + 0.5 * purl),
            fabric,
        }
    }
}

/// Auf drei gültige Stellen runden.
fn round(v: f64) -> f64 {
    if !v.is_finite() || v == 0.0 {
        return 0.0;
    }
    let m = 10f64.powi(2 - v.abs().log10().floor() as i32);
    (v * m).round() / m
}
