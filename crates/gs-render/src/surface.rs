//! Stoffoberfläche für den schnellen Entwurf: Farbe je Teil und Druckmotive werden in
//! eine Textur (Atlas) gebacken, die Punkte des Stoffs bekommen Texturkoordinaten aus
//! ihrer 2D-Ruhelage. So liegt ein Motiv genau wie ein echter Druck auf dem Schnittteil
//! und verzieht sich mit dem Stoff.

use gs_mesh::GarmentMesh;
use gs_model::{Print, Project};
use image::{Rgba, RgbaImage, imageops};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Gebackene Oberfläche: Atlas (sRGB) und Texturkoordinaten je Stoffpunkt.
#[derive(Clone, Debug)]
pub struct SurfaceBake {
    pub atlas: RgbaImage,
    pub uv: Vec<[f32; 2]>,
    /// Farbe je Stoffpunkt (für die Innenseite, ohne Motiv)
    pub colors: Vec<[u8; 4]>,
    /// Auflösung (Pixel je mm)
    pub px_per_mm: f32,
}

/// Rand um jedes Teil im Atlas (mm), damit die Kantenglättung keine Nachbarn anschneidet.
const PAD_MM: f64 = 6.0;

/// Lädt die Bilder aller Motive. Relative Pfade gelten ab `base` (Ordner der
/// Projektdatei). Liefert die Bilder je Pfadangabe und die Fehler.
pub fn load_print_images(
    project: &Project,
    base: Option<&Path>,
) -> (HashMap<String, RgbaImage>, Vec<String>) {
    let mut images = HashMap::new();
    let mut errors = Vec::new();
    let names = project
        .design
        .prints
        .iter()
        .map(|p| &p.image)
        .chain(project.design.patterns.iter().map(|m| &m.image));
    for name in names {
        if images.contains_key(name) {
            continue;
        }
        let mut path = PathBuf::from(name);
        if path.is_relative()
            && let Some(b) = base
        {
            path = b.join(path);
        }
        match image::open(&path) {
            Ok(img) => {
                images.insert(name.clone(), img.to_rgba8());
            }
            Err(e) => errors.push(format!("{}: {e}", path.display())),
        }
    }
    (images, errors)
}

struct Rect {
    piece: usize,
    min: [f64; 2],
    max: [f64; 2],
    at: [u32; 2],
    size: [u32; 2],
}

/// Packt die Teile zeilenweise in eine Breite `width` (Pixel); liefert die Höhe.
fn pack(rects: &mut [Rect], scale: f64, width: u32) -> u32 {
    let mut order: Vec<usize> = (0..rects.len()).collect();
    for r in rects.iter_mut() {
        r.size = [
            (((r.max[0] - r.min[0]) * scale).ceil() as u32).max(1),
            (((r.max[1] - r.min[1]) * scale).ceil() as u32).max(1),
        ];
    }
    // höchste zuerst, gleich hohe in fester Reihenfolge
    order.sort_by(|&a, &b| rects[b].size[1].cmp(&rects[a].size[1]).then(a.cmp(&b)));
    let (mut x, mut y, mut row) = (0u32, 0u32, 0u32);
    for i in order {
        let s = rects[i].size;
        if x + s[0] > width && x > 0 {
            y += row;
            x = 0;
            row = 0;
        }
        rects[i].at = [x, y];
        x += s[0];
        row = row.max(s[1]);
    }
    y + row
}

/// Bildpunkt (bilinear, Werte außerhalb des Bilds sind durchsichtig).
fn sample(img: &RgbaImage, u: f64, v: f64) -> [f32; 4] {
    let (w, h) = (img.width() as f64, img.height() as f64);
    let x = u * w - 0.5;
    let y = v * h - 0.5;
    let x0 = x.floor();
    let y0 = y.floor();
    let fx = (x - x0) as f32;
    let fy = (y - y0) as f32;
    let px = |xi: f64, yi: f64| -> [f32; 4] {
        if xi < 0.0 || yi < 0.0 || xi >= w || yi >= h {
            return [0.0; 4];
        }
        let p = img.get_pixel(xi as u32, yi as u32).0;
        // vormultipliziert, damit durchsichtige Ränder nicht dunkel auslaufen
        let a = p[3] as f32 / 255.0;
        [
            p[0] as f32 / 255.0 * a,
            p[1] as f32 / 255.0 * a,
            p[2] as f32 / 255.0 * a,
            a,
        ]
    };
    let (a, b, c, d) = (
        px(x0, y0),
        px(x0 + 1.0, y0),
        px(x0, y0 + 1.0),
        px(x0 + 1.0, y0 + 1.0),
    );
    let mut out = [0.0; 4];
    for k in 0..4 {
        let top = a[k] + (b[k] - a[k]) * fx;
        let bot = c[k] + (d[k] - c[k]) * fx;
        out[k] = top + (bot - top) * fy;
    }
    out
}

/// Bildpunkt (bilinear, wiederholt an den Rändern) für Kacheln; vormultipliziert.
fn sample_wrap(img: &RgbaImage, u: f64, v: f64) -> [f32; 4] {
    let (w, h) = (img.width() as i64, img.height() as i64);
    let x = u * w as f64 - 0.5;
    let y = v * h as f64 - 0.5;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = ((x - x0) as f32, (y - y0) as f32);
    let px = |xi: i64, yi: i64| -> [f32; 4] {
        let p = img
            .get_pixel(xi.rem_euclid(w) as u32, yi.rem_euclid(h) as u32)
            .0;
        let a = p[3] as f32 / 255.0;
        [
            p[0] as f32 / 255.0 * a,
            p[1] as f32 / 255.0 * a,
            p[2] as f32 / 255.0 * a,
            a,
        ]
    };
    let (xi, yi) = (x0 as i64, y0 as i64);
    let (a, b, c, d) = (
        px(xi, yi),
        px(xi + 1, yi),
        px(xi, yi + 1),
        px(xi + 1, yi + 1),
    );
    let mut out = [0.0; 4];
    for k in 0..4 {
        let top = a[k] + (b[k] - a[k]) * fx;
        let bot = c[k] + (d[k] - c[k]) * fx;
        out[k] = top + (bot - top) * fy;
    }
    out
}

/// Vormultiplizierte Farbe `s` mit Deckkraft über den Atlaspunkt legen (in sRGB-Werten,
/// das genügt für Drucke).
fn blend(d: &mut Rgba<u8>, s: [f32; 4], opacity: f32) {
    let a = s[3] * opacity;
    if a <= 0.0 {
        return;
    }
    for k in 0..3 {
        let under = d.0[k] as f32 / 255.0;
        let over = s[k] * opacity;
        d.0[k] = ((over + under * (1.0 - a)) * 255.0)
            .round()
            .clamp(0.0, 255.0) as u8;
    }
}

/// Ecken eines Motivs im Teil (mm).
fn print_corners(pr: &Print, aspect: f64) -> [[f64; 2]; 4] {
    let (s, c) = pr.rotation.to_radians().sin_cos();
    let hw = pr.width / 2.0;
    let hh = pr.width * aspect / 2.0;
    [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]]
        .map(|[x, y]| [pr.center[0] + c * x - s * y, pr.center[1] + s * x + c * y])
}

/// Backt Farben und Motive. `color_of(i)` liefert die Grundfarbe des Teils mit
/// Projektindex `i`, wenn der Entwurf keine eigene setzt. `max_size` begrenzt den
/// Atlas (Pixel je Seite), `px_per_mm` ist die gewünschte Auflösung.
pub fn bake_surface(
    project: &Project,
    mesh: &GarmentMesh,
    images: &HashMap<String, RgbaImage>,
    color_of: impl Fn(usize) -> [u8; 3],
    px_per_mm: f32,
    max_size: u32,
) -> SurfaceBake {
    let max_size = max_size.max(64);
    let mut rects: Vec<Rect> = mesh
        .pieces
        .iter()
        .enumerate()
        .map(|(k, info)| {
            let pts = &mesh.rest2d[info.vertex_start..info.vertex_start + info.vertex_count];
            let mut min = [f64::MAX; 2];
            let mut max = [f64::MIN; 2];
            for p in pts {
                for a in 0..2 {
                    min[a] = min[a].min(p[a]);
                    max[a] = max[a].max(p[a]);
                }
            }
            if pts.is_empty() {
                min = [0.0; 2];
                max = [1.0; 2];
            }
            Rect {
                piece: k,
                min: [min[0] - PAD_MM, min[1] - PAD_MM],
                max: [max[0] + PAD_MM, max[1] + PAD_MM],
                at: [0, 0],
                size: [1, 1],
            }
        })
        .collect();
    // Auflösung so weit senken, bis alles in den Atlas passt
    let mut scale = px_per_mm.max(0.05) as f64;
    let height = loop {
        let too_wide = rects
            .iter()
            .any(|r| (r.max[0] - r.min[0]) * scale > max_size as f64);
        let h = pack(&mut rects, scale, max_size);
        if (!too_wide && h <= max_size) || scale < 0.05 {
            break h.min(max_size);
        }
        scale *= 0.9;
    };
    let width = rects
        .iter()
        .map(|r| r.at[0] + r.size[0])
        .max()
        .unwrap_or(1)
        .clamp(1, max_size);
    let mut atlas = RgbaImage::from_pixel(width, height.max(1), Rgba([200, 200, 200, 255]));
    let mut uv = vec![[0.0f32; 2]; mesh.vertex_count()];
    let mut colors = vec![[200u8, 200, 200, 255]; mesh.vertex_count()];
    // Motive auf die Zielauflösung bringen (scharf verkleinert statt flimmernd abgetastet)
    let mut scaled: HashMap<(String, u32), RgbaImage> = HashMap::new();
    for r in &rects {
        let info = &mesh.pieces[r.piece];
        let piece = &project.pieces[info.piece_index];
        let rgb = project
            .design
            .color_of(&piece.id)
            .unwrap_or_else(|| color_of(info.piece_index));
        let fill = Rgba([rgb[0], rgb[1], rgb[2], 255]);
        for y in r.at[1]..(r.at[1] + r.size[1]).min(atlas.height()) {
            for x in r.at[0]..(r.at[0] + r.size[0]).min(atlas.width()) {
                atlas.put_pixel(x, y, fill);
            }
        }
        for v in info.vertex_start..info.vertex_start + info.vertex_count {
            let p = mesh.rest2d[v];
            uv[v] = [
                ((r.at[0] as f64 + (p[0] - r.min[0]) * scale) / width as f64) as f32,
                ((r.at[1] as f64 + (r.max[1] - p[1]) * scale) / atlas.height() as f64) as f32,
            ];
            colors[v] = fill.0;
        }
        // Allover-Muster über das ganze Teil
        for m in project
            .design
            .patterns
            .iter()
            .filter(|m| m.covers(&piece.id))
        {
            let Some(src) = images.get(&m.image) else {
                continue;
            };
            if src.width() == 0 || src.height() == 0 {
                continue;
            }
            let aspect = src.height() as f64 / src.width() as f64;
            let target_w = ((m.tile * scale).round() as u32).clamp(1, 4096);
            let img = if src.width() > target_w * 3 / 2 {
                scaled
                    .entry((m.image.clone(), target_w))
                    .or_insert_with(|| {
                        let th = ((target_w as f64 * aspect).round() as u32).max(1);
                        imageops::resize(src, target_w, th, imageops::FilterType::Lanczos3)
                    })
            } else {
                src
            };
            let opacity = m.opacity.clamp(0.0, 1.0) as f32;
            for y in r.at[1]..(r.at[1] + r.size[1]).min(atlas.height()) {
                for x in r.at[0]..(r.at[0] + r.size[0]).min(atlas.width()) {
                    let q = [
                        r.min[0] + (x as f64 + 0.5 - r.at[0] as f64) / scale,
                        r.max[1] - (y as f64 + 0.5 - r.at[1] as f64) / scale,
                    ];
                    let t = m.uv(q, piece.grain, aspect);
                    blend(
                        atlas.get_pixel_mut(x, y),
                        sample_wrap(img, t[0], t[1]),
                        opacity,
                    );
                }
            }
        }
        for pr in project
            .design
            .prints
            .iter()
            .filter(|p| p.piece_id == piece.id)
        {
            let Some(src) = images.get(&pr.image) else {
                continue;
            };
            if src.width() == 0 || src.height() == 0 {
                continue;
            }
            let aspect = src.height() as f64 / src.width() as f64;
            let target_w = ((pr.width * scale).round() as u32).clamp(1, 8192);
            let img = if src.width() > target_w * 3 / 2 {
                scaled
                    .entry((pr.image.clone(), target_w))
                    .or_insert_with(|| {
                        let th = ((target_w as f64 * aspect).round() as u32).max(1);
                        imageops::resize(src, target_w, th, imageops::FilterType::Lanczos3)
                    })
            } else {
                src
            };
            let corners = print_corners(pr, aspect);
            let to_px = |q: [f64; 2]| {
                [
                    r.at[0] as f64 + (q[0] - r.min[0]) * scale,
                    r.at[1] as f64 + (r.max[1] - q[1]) * scale,
                ]
            };
            let pc: Vec<[f64; 2]> = corners.iter().map(|&q| to_px(q)).collect();
            let lo = |a: usize, lim: u32| {
                (pc.iter()
                    .map(|q| q[a])
                    .fold(f64::MAX, f64::min)
                    .floor()
                    .max(0.0) as u32)
                    .max(if a == 0 { r.at[0] } else { r.at[1] })
                    .min(lim)
            };
            let hi = |a: usize, lim: u32| {
                (pc.iter()
                    .map(|q| q[a])
                    .fold(f64::MIN, f64::max)
                    .ceil()
                    .max(0.0) as u32)
                    .min(if a == 0 {
                        r.at[0] + r.size[0]
                    } else {
                        r.at[1] + r.size[1]
                    })
                    .min(lim)
            };
            let (x0, x1) = (lo(0, atlas.width()), hi(0, atlas.width()));
            let (y0, y1) = (lo(1, atlas.height()), hi(1, atlas.height()));
            let opacity = pr.opacity.clamp(0.0, 1.0) as f32;
            for y in y0..y1 {
                for x in x0..x1 {
                    let q = [
                        r.min[0] + (x as f64 + 0.5 - r.at[0] as f64) / scale,
                        r.max[1] - (y as f64 + 0.5 - r.at[1] as f64) / scale,
                    ];
                    let t = pr.uv(q, aspect);
                    if !(-0.01..=1.01).contains(&t[0]) || !(-0.01..=1.01).contains(&t[1]) {
                        continue;
                    }
                    blend(atlas.get_pixel_mut(x, y), sample(img, t[0], t[1]), opacity);
                }
            }
        }
    }
    SurfaceBake {
        atlas,
        uv,
        colors,
        px_per_mm: scale as f32,
    }
}

/// Mip-Stufen (halbiert bis 1×1) für die Textur.
pub(crate) fn mip_chain(img: &RgbaImage) -> Vec<RgbaImage> {
    let mut out = vec![img.clone()];
    while let Some(last) = out.last() {
        if last.width() == 1 && last.height() == 1 {
            break;
        }
        let w = (last.width() / 2).max(1);
        let h = (last.height() / 2).max(1);
        let next = imageops::resize(last, w, h, imageops::FilterType::Triangle);
        out.push(next);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use gs_mesh::build_garment_mesh;
    use gs_model::presets::tshirt_project;

    #[test]
    fn motiv_landet_auf_dem_vorderteil() {
        let mut p = tshirt_project();
        p.design.set_color("front", Some([10, 20, 30]));
        p.design.prints.push(Print {
            id: "print1".into(),
            piece_id: "front".into(),
            image: "rot".into(),
            center: [0.0, 400.0],
            width: 200.0,
            rotation: 0.0,
            opacity: 1.0,
        });
        let mesh = build_garment_mesh(&p);
        let mut images = HashMap::new();
        images.insert(
            "rot".to_string(),
            RgbaImage::from_pixel(4, 2, Rgba([255, 0, 0, 255])),
        );
        let bake = bake_surface(&p, &mesh, &images, |_| [128, 128, 128], 1.0, 2048);
        let front = mesh.piece("front").unwrap();
        // Punkt nahe der Motivmitte ist rot, Punkt am Saum hat die Teilfarbe
        let near = |at: [f64; 2]| {
            (front.vertex_start..front.vertex_start + front.vertex_count)
                .min_by(|&a, &b| {
                    let d = |v: usize| {
                        (mesh.rest2d[v][0] - at[0]).powi(2) + (mesh.rest2d[v][1] - at[1]).powi(2)
                    };
                    d(a).total_cmp(&d(b))
                })
                .unwrap()
        };
        let px = |v: usize| {
            let [u, w] = bake.uv[v];
            let x = (u * bake.atlas.width() as f32) as u32;
            let y = (w * bake.atlas.height() as f32) as u32;
            bake.atlas
                .get_pixel(
                    x.min(bake.atlas.width() - 1),
                    y.min(bake.atlas.height() - 1),
                )
                .0
        };
        assert_eq!(px(near([0.0, 400.0])), [255, 0, 0, 255]);
        assert_eq!(px(near([0.0, 20.0])), [10, 20, 30, 255]);
        // Ärmel ohne eigene Farbe: Grundfarbe
        let sl = mesh.piece("sleeveL").unwrap();
        assert_eq!(
            px(sl.vertex_start + sl.vertex_count / 2),
            [128, 128, 128, 255]
        );
        assert_eq!(bake.colors[front.vertex_start], [10, 20, 30, 255]);
    }

    #[test]
    fn muster_wiederholt_sich_auf_allen_teilen() {
        let mut p = tshirt_project();
        p.design.patterns.push(gs_model::FabricPattern {
            image: "k".into(),
            tile: 50.0,
            rotation: 0.0,
            offset: [0.0, 0.0],
            opacity: 1.0,
            pieces: vec![],
        });
        let mesh = build_garment_mesh(&p);
        // Kachel: linke Hälfte schwarz, rechte weiß
        let mut k = RgbaImage::from_pixel(2, 2, Rgba([0, 0, 0, 255]));
        k.put_pixel(1, 0, Rgba([255, 255, 255, 255]));
        k.put_pixel(1, 1, Rgba([255, 255, 255, 255]));
        let images = HashMap::from([("k".to_string(), k)]);
        let bake = bake_surface(&p, &mesh, &images, |_| [255, 0, 0], 2.0, 4096);
        // kein Rot mehr im Inneren der Teile: das Muster deckt alles
        for info in &mesh.pieces {
            let v = info.vertex_start + info.vertex_count / 2;
            let [u, w] = bake.uv[v];
            let px = bake.atlas.get_pixel(
                (u * bake.atlas.width() as f32) as u32,
                (w * bake.atlas.height() as f32) as u32,
            );
            assert!(
                px[0] == px[1] && px[1] == px[2],
                "{}: {px:?}",
                info.piece_id
            );
        }
    }

    #[test]
    fn atlas_bleibt_in_der_grenze() {
        let p = tshirt_project();
        let mesh = build_garment_mesh(&p);
        let bake = bake_surface(&p, &mesh, &HashMap::new(), |_| [1, 2, 3], 10.0, 512);
        assert!(bake.atlas.width() <= 512 && bake.atlas.height() <= 512);
        assert!(bake.px_per_mm < 1.0);
        assert!(
            bake.uv
                .iter()
                .all(|t| (0.0..=1.0).contains(&t[0]) && (0.0..=1.0).contains(&t[1]))
        );
    }
}
