//! Maschenbild einer Strickprobe als kachelbare Textur: rechte Maschen als „V“ aus zwei
//! schrägen Schenkeln, linke als quer liegende Bögen, Fangmaschen mit zusätzlicher
//! gehaltener Schlinge, Flottungen als waagrechter Faden. Die Kachel ist genau ein Rapport
//! breit und hoch, im Seitenverhältnis von Stäbchen- zu Reihenabstand.

use gs_model::knit::{KnitSwatch, Stitch};
use image::{Rgba, RgbaImage};

/// Bildpunkte je Masche in der Breite.
pub const KNIT_PX_PER_WALE: u32 = 32;

/// Textur und Kachelbreite in mm (für [`gs_model::FabricPattern::tile`]).
pub fn knit_texture(swatch: &KnitSwatch, color: [u8; 3]) -> (RgbaImage, f64) {
    let res = swatch.fabric("strick", "Strick");
    let rows: Vec<&Vec<Stitch>> = swatch.stitches.iter().filter(|r| !r.is_empty()).collect();
    let n_rows = rows.len().max(1);
    let n_cols = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
    let wale_mm = 10.0 / res.wales_per_cm.max(0.1);
    let course_mm = 10.0 / res.courses_per_cm.max(0.1);
    let cw = KNIT_PX_PER_WALE;
    let ch = ((cw as f64 * course_mm / wale_mm).round() as u32).max(4);
    let (w, h) = (cw * n_cols as u32, ch * n_rows as u32);
    let base = [color[0] as f32, color[1] as f32, color[2] as f32];
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (r, c) = ((y / ch) as usize, (x / cw) as usize);
            let s = rows
                .get(r)
                .and_then(|row| row.get(c % row.len().max(1)))
                .copied();
            // Lage in der Zelle: u quer −1…1, v längs 0 (oben) … 1 (unten)
            let u = ((x % cw) as f32 + 0.5) / cw as f32 * 2.0 - 1.0;
            let v = ((y % ch) as f32 + 0.5) / ch as f32;
            let shade = cell_shade(s.unwrap_or(Stitch::Front), u, v);
            let px = base.map(|b| (b * shade).clamp(0.0, 255.0) as u8);
            img.put_pixel(x, y, Rgba([px[0], px[1], px[2], 255]));
        }
    }
    (img, wale_mm * n_cols as f64)
}

/// Helligkeit (0 … ~1,15) eines Garnstrangs mit Querschnitt: Mitte hell, Rand dunkel.
fn strand(dist: f32, half: f32) -> Option<f32> {
    (dist < half).then(|| {
        let t = dist / half;
        1.12 - 0.45 * t * t
    })
}

/// Abstand zum Segment (a → b) in Zellkoordinaten (u, v), v gestreckt wie die Zelle.
fn seg(u: f32, v: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = (((u - a.0) * dx + (v - a.1) * dy) / l2).clamp(0.0, 1.0);
    ((u - a.0 - t * dx).powi(2) + (v - a.1 - t * dy).powi(2)).sqrt()
}

fn cell_shade(s: Stitch, u: f32, v: f32) -> f32 {
    // Hintergrund zwischen den Strängen: Schatten (Maschen liegen dicht, daher nicht schwarz)
    let gap = 0.55;
    let leg = |u: f32, v: f32| {
        // zwei Schenkel des V, von oben außen bis unten Mitte; sie reichen über die Zelle
        // hinaus, damit sich die Maschen einer Säule ohne Lücke aneinanderreihen
        let l = seg(u, v * 2.0, (-0.95, -0.25), (-0.06, 2.25));
        let r = seg(u, v * 2.0, (0.95, -0.25), (0.06, 2.25));
        match (strand(l, 0.46), strand(r, 0.46)) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    };
    // linke Masche: Bogen („Perle“) quer über die ganze Zelle, an die Nachbarn anschließend
    let purl = |u: f32, v: f32| {
        // Bogen oben gewölbt; Abstand senkrecht zur Kurve (Steigung berücksichtigt)
        let curve = 0.62 - 0.36 * (1.0 - u * u);
        let slope = 0.72 * u;
        let d = (v - curve).abs() * 2.0 / (1.0 + slope * slope).sqrt();
        strand(d, 0.55).map(|b| b * 0.95)
    };
    match s {
        Stitch::Front => leg(u, v).unwrap_or(gap),
        Stitch::Back => purl(u, v).unwrap_or(gap * 0.92),
        Stitch::Tuck => {
            // V wie rechts, darüber die gehaltene Schlinge quer
            let hold = strand((v - 0.16).abs() * 2.0, 0.26).filter(|_| u.abs() < 0.9);
            hold.map(|b| b * 1.02).or(leg(u, v)).unwrap_or(gap)
        }
        Stitch::Miss => {
            // Flottung: waagrechter Faden in der Zellmitte, darunter Schatten
            strand((v - 0.5).abs() * 2.0, 0.34).unwrap_or(gap * 0.8)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rapport_ergibt_kachel_mit_masstreuem_seitenverhaeltnis() {
        let s = KnitSwatch::jersey();
        let r = s.fabric("x", "x");
        let (img, tile) = knit_texture(&s, [200, 60, 60]);
        assert_eq!(img.width(), 4 * KNIT_PX_PER_WALE);
        let want = 4.0 * 10.0 / r.wales_per_cm;
        assert!((tile - want).abs() < 1e-9);
        // Höhe/Breite wie Reihen- zu Stäbchenabstand (auf ganze Pixel gerundet)
        let aspect = img.height() as f64 / img.width() as f64;
        let expect = r.wales_per_cm / r.courses_per_cm;
        assert!((aspect - expect).abs() < 0.03, "{aspect} / {expect}");
        // Strang hell, Lücken dunkel: deutlicher Unterschied in der Helligkeit
        let lum: Vec<u32> = img.pixels().map(|p| p.0[0] as u32).collect();
        let (lo, hi) = (lum.iter().min().unwrap(), lum.iter().max().unwrap());
        assert!(hi - lo > 80, "{lo}…{hi}");
    }

    #[test]
    fn linke_maschen_sehen_anders_aus_als_rechte() {
        let mut s = KnitSwatch::jersey();
        let (a, _) = knit_texture(&s, [200, 200, 200]);
        s.stitches = vec![vec![Stitch::Back; 4]; 4];
        let (b, _) = knit_texture(&s, [200, 200, 200]);
        let diff = a
            .pixels()
            .zip(b.pixels())
            .filter(|(p, q)| p.0[0].abs_diff(q.0[0]) > 30)
            .count();
        assert!(diff > (a.width() * a.height() / 5) as usize, "{diff}");
    }
}
