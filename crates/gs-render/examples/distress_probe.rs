//! Stoffprobe mit allen Abnutzungsarten flach als Bild (ohne Simulation), zum Prüfen der
//! Darstellung: `cargo run --release -p gs-render --example distress_probe -- probe.png [denim|jersey]`

use gs_model::distress::{Distress, DistressKind};
use gs_render::distress::{PieceDistress, Texel, UNDYED};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).map(String::as_str).unwrap_or("probe.png");
    let denim = args.get(2).is_none_or(|s| s == "denim");
    let base: [f32; 3] = if denim {
        [0.18, 0.29, 0.47]
    } else {
        [0.17, 0.17, 0.18]
    };
    let mut list = Vec::new();
    let mut add = |kind, at: [f64; 2], size: [f64; 2], runs: f64| {
        let mut d = Distress::new(&format!("d{}", list.len()), kind, at, list.len() as u32 + 3);
        d.size = size;
        d.runs = runs;
        list.push(d);
    };
    add(DistressKind::Destroyed, [-150.0, 80.0], [120.0, 45.0], 0.0);
    add(DistressKind::Abrasion, [80.0, 70.0], [170.0, 140.0], 0.0);
    add(DistressKind::Hole, [-150.0, -60.0], [35.0, 28.0], 60.0);
    add(DistressKind::Ladder, [20.0, -70.0], [2.0, 90.0], 0.0);
    add(DistressKind::Fray, [0.0, -150.0], [500.0, 14.0], 0.0);
    let px_per_mm: f64 = std::env::args()
        .nth(3)
        .and_then(|a| a.parse().ok())
        .unwrap_or(4.0);
    let pd = PieceDistress {
        list: &list,
        grain: 0.0,
        outline: vec![
            [-250.0, -150.0],
            [250.0, -150.0],
            [250.0, 150.0],
            [-250.0, 150.0],
        ],
        weft: denim.then_some(UNDYED),
        free: Vec::new(),
        texel: 1.0 / px_per_mm,
    };
    let (w, h) = ((500.0 * px_per_mm) as u32, (320.0 * px_per_mm) as u32);
    let mut img = image::RgbImage::new(w, h);
    let skin = [0.86, 0.68, 0.56];
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0f32; 3];
            for s in 0..4 {
                let q = [
                    -250.0 + (x as f64 + 0.25 + 0.5 * (s % 2) as f64) / px_per_mm,
                    160.0 - (y as f64 + 0.25 + 0.5 * (s / 2) as f64) / px_per_mm,
                ];
                let inside = q[1] >= -150.0;
                let t = if inside {
                    pd.shade(
                        q,
                        Texel {
                            rgb: base,
                            alpha: 1.0,
                        },
                    )
                } else {
                    Texel {
                        rgb: skin,
                        alpha: 0.0,
                    }
                };
                for k in 0..3 {
                    sum[k] += t.rgb[k] * t.alpha + skin[k] * (1.0 - t.alpha);
                }
            }
            img.put_pixel(x, y, image::Rgb(sum.map(|v| (v / 4.0 * 255.0) as u8)));
        }
    }
    img.save(out).expect("Bild speichern");
}
