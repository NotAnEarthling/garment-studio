//! Stoffstruktur im Oberflächenbild: Rippen beim Rippstrick, Köpergrat und
//! ungleichmäßige Kettfäden beim Denim, feines Korn bei Maschenware.
//!
//! Nur die Helligkeit wird verändert, die Farbe des Teils bleibt. Strukturen,
//! die kleiner als wenige Pixel sind, werden ausgeblendet statt abgetastet,
//! damit nichts flimmert.

use gs_model::distress::{hash, value_noise, warp_dir};

/// Art der Struktur, aus der Stoffkennung abgeleitet
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Weave {
    /// Rippstrick (Bündchen): erhabene Maschenstäbchen quer zum Fadenlauf
    Rib,
    /// Denim: 3/1-Köper mit indigo Kette und hellem Schuss
    Denim,
    /// sonstige Maschenware (Jersey, Sweat): feines Korn
    Knit,
    /// glatt, keine Struktur
    None,
}

impl Weave {
    pub fn of(fabric_id: &str) -> Self {
        let id = fabric_id.to_lowercase();
        if id == "rib" || id.starts_with("rib-") || id.contains("ripp") {
            Weave::Rib
        } else if id.starts_with("denim") || id.contains("jeans") {
            Weave::Denim
        } else if id.contains("jersey") || id.contains("terry") || id.contains("sweat") {
            Weave::Knit
        } else {
            Weave::None
        }
    }
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Sichtbarkeit einer Struktur mit Wiederholung `period_mm` bei `texel` mm je Pixel
fn visible(period_mm: f64, texel: f64) -> f64 {
    smooth(2.5, 5.0, period_mm / texel.max(1e-6))
}

/// Helligkeitsfaktor und Anteil des hellen Schussgarns (0 bis 1) an der Stelle
/// `q` (mm im Teil, y oben) bei Fadenlauf `grain` (Grad).
pub fn shade(weave: Weave, q: [f64; 2], grain: f64, texel: f64) -> (f64, f64) {
    let w = warp_dir(grain);
    // along: in Kettrichtung, across: quer dazu
    let along = q[0] * w[0] + q[1] * w[1];
    let across = q[0] * w[1] - q[1] * w[0];
    match weave {
        Weave::Rib => {
            // 1×1-Rippe gedehnt: ein Rippenpaar etwa alle 2,4 mm
            const P: f64 = 2.4;
            let k = visible(P, texel);
            let c = (std::f64::consts::TAU * across / P).cos();
            // Rippen rund (oben hell, Tal schmal und dunkel)
            let ridge = c.max(0.0).powf(0.6) - 1.3 * (-c).max(0.0).powf(1.6);
            // Maschen in Stäbchenrichtung (0,9 mm), schwach
            let loops = (std::f64::consts::TAU * along / 0.9).cos() * visible(0.9, texel);
            let col = (across / P).floor() as i32 as u32;
            let jitter = hash(col, 7, 3) - 0.5;
            (
                1.0 + k * (0.09 * ridge + 0.025 * loops + 0.03 * jitter),
                0.0,
            )
        }
        Weave::Denim => {
            // Köpergrat: Linien etwa 1,4 mm auseinander, steigend nach rechts
            const T: f64 = 1.4;
            let s = (across + 0.55 * along) / T;
            let twill = (std::f64::consts::TAU * s).cos() * visible(T, texel);
            // Kettfäden unregelmäßig dick und gefärbt: Streifen in Kettrichtung
            let yarn = (across / 0.35).floor() as i32 as u32;
            let slub_len = 18.0 + 30.0 * hash(yarn, 11, 5);
            let slub = value_noise(along / slub_len, yarn as f64 * 0.37, 41) - 0.5;
            let streak = (hash(yarn, 13, 9) - 0.5) * visible(0.7, texel);
            // grobe Wolken (Färbung ungleich)
            let cloud = value_noise(across / 60.0, along / 140.0, 43) - 0.5;
            let light = 1.0 + 0.06 * twill + 0.10 * slub + 0.05 * streak + 0.06 * cloud;
            // heller Schuss zeigt sich in den Tälern des Grats
            let weft = (0.10 + 0.06 * (-twill).max(0.0)) * visible(T, texel).max(0.6);
            (light, weft)
        }
        Weave::Knit => {
            let k = visible(0.8, texel);
            let n = value_noise(across / 0.8, along / 0.6, 17) - 0.5;
            let heather = value_noise(across / 6.0, along / 20.0, 19) - 0.5;
            (1.0 + 0.04 * k * n + 0.025 * heather, 0.0)
        }
        Weave::None => (1.0, 0.0),
    }
}

/// Farbe eines Pixels mit Struktur
pub fn apply(rgb: [u8; 3], light: f64, weft: f64, weft_rgb: [u8; 3]) -> [u8; 3] {
    let mut out = [0u8; 3];
    for i in 0..3 {
        let base = rgb[i] as f64 * (1.0 - weft) + weft_rgb[i] as f64 * weft;
        out[i] = (base * light).round().clamp(0.0, 255.0) as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stoffe_werden_erkannt() {
        assert_eq!(Weave::of("rib"), Weave::Rib);
        assert_eq!(Weave::of("denim"), Weave::Denim);
        assert_eq!(Weave::of("french-terry"), Weave::Knit);
        assert_eq!(Weave::of("seide"), Weave::None);
    }

    #[test]
    fn rippen_quer_zum_fadenlauf_und_bei_kleiner_aufloesung_aus() {
        // fein aufgelöst: Helligkeit schwankt quer zum Fadenlauf
        let a = shade(Weave::Rib, [0.0, 0.0], 0.0, 0.1).0;
        let b = shade(Weave::Rib, [1.2, 0.0], 0.0, 0.1).0;
        assert!((a - b).abs() > 0.08, "{a} {b}");
        // grob (2 mm je Pixel): keine Rippen mehr, nur leichte Unterschiede
        let c = shade(Weave::Rib, [0.0, 0.0], 0.0, 2.0).0;
        let d = shade(Weave::Rib, [1.2, 0.0], 0.0, 2.0).0;
        assert!((c - d).abs() < 0.01, "{c} {d}");
    }
}
