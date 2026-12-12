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

/// Starre Lage eines angenähten Teils neben dem Teil eines Motivs: `home = R·p + t`
/// (Teil an der Naht aufgeklappt, wie ein Schnittbild, das an der Naht zusammenhängt).
#[derive(Clone, Copy, Debug)]
struct Unfold {
    cos: f64,
    sin: f64,
    t: [f64; 2],
}

impl Unfold {
    fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        [
            self.cos * p[0] - self.sin * p[1] + self.t[0],
            self.sin * p[0] + self.cos * p[1] + self.t[1],
        ]
    }
    fn invert(&self, h: [f64; 2]) -> [f64; 2] {
        let d = [h[0] - self.t[0], h[1] - self.t[1]];
        [
            self.cos * d[0] + self.sin * d[1],
            -self.sin * d[0] + self.cos * d[1],
        ]
    }
}

/// Eine Naht zwischen dem Teil des Motivs und einem anderen. Ein Punkt des anderen Teils
/// wird vom nächsten Nahtstück aus übertragen: gleicher Abstand zur Naht, gleiche Stelle
/// entlang der Naht (so schließt das Motiv auch an gebogenen Nähten wie der Armkugel ohne
/// Lücke und Überlappung an). `unfold` ist die grobe starre Lage (für die Bildgrenzen).
struct SeamUnfold {
    /// Naht im Projekt
    seam: usize,
    unfold: Unfold,
    /// Nahtpunkte: (Punkt im anderen Teil, Punkt im Teil des Motivs, Drehwinkel)
    points: Vec<([f64; 2], [f64; 2], f64)>,
    /// Stück k verbindet `points[k]` und `points[k + 1]`
    segments: Vec<usize>,
}

impl SeamUnfold {
    fn new(seam: usize, unfold: Unfold, pairs: &[([f64; 2], [f64; 2])]) -> Self {
        let step = (pairs.len() / 48).max(1);
        let mut pts: Vec<([f64; 2], [f64; 2])> = pairs.iter().step_by(step).copied().collect();
        if let Some(last) = pairs.last()
            && pts.last() != Some(last)
        {
            pts.push(*last);
        }
        let dist = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let mut gaps: Vec<f64> = pts.windows(2).map(|w| dist(w[0].0, w[1].0)).collect();
        gaps.sort_by(f64::total_cmp);
        let typical = gaps.get(gaps.len() / 2).copied().unwrap_or(0.0).max(1.0);
        let segments: Vec<usize> = (0..pts.len().saturating_sub(1))
            .filter(|&k| dist(pts[k].0, pts[k + 1].0) <= 3.0 * typical)
            .collect();
        let base = unfold.sin.atan2(unfold.cos);
        let n = pts.len();
        let points = (0..n)
            .map(|k| {
                let (a, b) = (k.saturating_sub(1), (k + 1).min(n - 1));
                let to = [pts[b].0[0] - pts[a].0[0], pts[b].0[1] - pts[a].0[1]];
                let th = [pts[b].1[0] - pts[a].1[0], pts[b].1[1] - pts[a].1[1]];
                // Drehung, die die Nahtrichtung des anderen Teils auf die des Motivteils legt,
                // nahe an der starren Lage (Richtungssinn aus den Paaren)
                let mut ang = th[1].atan2(th[0]) - to[1].atan2(to[0]);
                if to[0].hypot(to[1]) < 1e-9 || th[0].hypot(th[1]) < 1e-9 {
                    ang = base;
                }
                let pi = std::f64::consts::PI;
                let d = (ang - base + pi).rem_euclid(2.0 * pi) - pi;
                (pts[k].0, pts[k].1, base + d.clamp(-0.6, 0.6))
            })
            .collect();
        Self {
            seam,
            unfold,
            points,
            segments,
        }
    }

    /// Abstand² zum nächsten Nahtstück und der übertragene Punkt.
    fn map(&self, q: [f64; 2]) -> (f64, [f64; 2]) {
        let mut best = (f64::MAX, q);
        let mut try_at = |o: [f64; 2], h: [f64; 2], ang: f64| {
            let d = [q[0] - o[0], q[1] - o[1]];
            let d2 = d[0] * d[0] + d[1] * d[1];
            if d2 < best.0 {
                let (s, c) = ang.sin_cos();
                best = (d2, [h[0] + c * d[0] - s * d[1], h[1] + s * d[0] + c * d[1]]);
            }
        };
        if self.segments.is_empty() {
            for &(o, h, a) in &self.points {
                try_at(o, h, a);
            }
            return best;
        }
        for &k in &self.segments {
            let (o0, h0, a0) = self.points[k];
            let (o1, h1, a1) = self.points[k + 1];
            let e = [o1[0] - o0[0], o1[1] - o0[1]];
            let l2 = (e[0] * e[0] + e[1] * e[1]).max(1e-12);
            let t = (((q[0] - o0[0]) * e[0] + (q[1] - o0[1]) * e[1]) / l2).clamp(0.0, 1.0);
            let lerp =
                |a: [f64; 2], b: [f64; 2]| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            try_at(lerp(o0, o1), lerp(h0, h1), a0 + (a1 - a0) * t);
        }
        best
    }
}

/// Aufklappungen aller Nähte vom Teil `home` (Projektindex) zu anderen Teilen, deren
/// Nahtlinie das Motiv (Mitte, Radius in mm) berührt. Schlüssel: Projektindex des Teils.
fn seam_unfolds(
    mesh: &GarmentMesh,
    home: usize,
    center: [f64; 2],
    radius: f64,
) -> (HashMap<usize, Vec<SeamUnfold>>, HomeSeams) {
    // Paare je (Naht, anderes Teil): (Punkt im anderen Teil, Punkt im Teil des Motivs)
    let mut groups: HashMap<(usize, usize), Vec<([f64; 2], [f64; 2])>> = HashMap::new();
    for (pair, &seam) in mesh.seam_pairs.iter().zip(&mesh.seam_of_pair) {
        if seam == gs_mesh::BUTTON_PAIR {
            continue;
        }
        let [a, b] = pair.map(|v| v as usize);
        let (pa, pb) = (mesh.piece_of[a] as usize, mesh.piece_of[b] as usize);
        let (h, o, other) = match (pa == home, pb == home) {
            (true, false) => (a, b, pb),
            (false, true) => (b, a, pa),
            _ => continue,
        };
        groups
            .entry((seam, other))
            .or_default()
            .push((mesh.rest2d[o], mesh.rest2d[h]));
    }
    let mut keys: Vec<_> = groups.keys().copied().collect();
    keys.sort_unstable();
    let home_seams = HomeSeams(
        keys.iter()
            .map(|k| (k.0, groups[k].iter().map(|(_, h)| *h).collect()))
            .collect(),
    );
    let mut out: HashMap<usize, Vec<SeamUnfold>> = HashMap::new();
    for key in keys {
        let pairs = &groups[&key];
        if pairs.len() < 2 {
            continue;
        }
        // berührt das Motiv die Naht?
        let touches = pairs
            .iter()
            .any(|(_, h)| (h[0] - center[0]).hypot(h[1] - center[1]) <= radius + PAD_MM);
        if !touches {
            continue;
        }
        let Some(unfold) = fit_rigid(pairs) else {
            continue;
        };
        out.entry(key.1)
            .or_default()
            .push(SeamUnfold::new(key.0, unfold, pairs));
    }
    (out, home_seams)
}

/// Nahtpunkte aller Nähte am Teil des Motivs (Naht, Punkte im Teil des Motivs).
struct HomeSeams(Vec<(usize, Vec<[f64; 2]>)>);

impl HomeSeams {
    /// Naht, die einem Punkt jenseits des Motivteils am nächsten liegt: über sie gehört er
    /// zum angenähten Teil (an der Achsel etwa trennt das die Seitennaht von der Armkugel).
    fn nearest(&self, h: [f64; 2]) -> Option<usize> {
        self.0
            .iter()
            .map(|(seam, pts)| {
                let d = pts
                    .iter()
                    .map(|p| (p[0] - h[0]).powi(2) + (p[1] - h[1]).powi(2))
                    .fold(f64::MAX, f64::min);
                (d, *seam)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| x.1)
    }
}

/// Grobe Rastermaske eines Teils in seiner 2D-Ruhelage (2 mm), um Punkte zu erkennen, die
/// schon auf dem Teil selbst liegen.
struct PieceMask {
    min: [f64; 2],
    w: usize,
    h: usize,
    bits: Vec<bool>,
}

impl PieceMask {
    const CELL: f64 = 2.0;

    fn new(mesh: &GarmentMesh, piece: usize) -> Self {
        let tris: Vec<[[f64; 2]; 3]> = mesh
            .triangles
            .iter()
            .filter(|t| mesh.piece_of[t[0] as usize] as usize == piece)
            .map(|t| t.map(|v| mesh.rest2d[v as usize]))
            .collect();
        let mut min = [f64::MAX; 2];
        let mut max = [f64::MIN; 2];
        for p in tris.iter().flatten() {
            for a in 0..2 {
                min[a] = min[a].min(p[a]);
                max[a] = max[a].max(p[a]);
            }
        }
        if tris.is_empty() {
            return Self {
                min: [0.0; 2],
                w: 0,
                h: 0,
                bits: Vec::new(),
            };
        }
        let w = ((max[0] - min[0]) / Self::CELL).ceil() as usize + 1;
        let h = ((max[1] - min[1]) / Self::CELL).ceil() as usize + 1;
        let mut bits = vec![false; w * h];
        for t in &tris {
            let lo = |a: usize| {
                ((t.iter().map(|p| p[a]).fold(f64::MAX, f64::min) - min[a]) / Self::CELL)
                    .floor()
                    .max(0.0) as usize
            };
            let hi = |a: usize| {
                ((t.iter().map(|p| p[a]).fold(f64::MIN, f64::max) - min[a]) / Self::CELL).ceil()
                    as usize
            };
            for y in lo(1)..=hi(1).min(h - 1) {
                for x in lo(0)..=hi(0).min(w - 1) {
                    let q = [
                        min[0] + (x as f64 + 0.5) * Self::CELL,
                        min[1] + (y as f64 + 0.5) * Self::CELL,
                    ];
                    if in_triangle(q, t) {
                        bits[y * w + x] = true;
                    }
                }
            }
        }
        Self { min, w, h, bits }
    }

    fn contains(&self, q: [f64; 2]) -> bool {
        let x = ((q[0] - self.min[0]) / Self::CELL).floor();
        let y = ((q[1] - self.min[1]) / Self::CELL).floor();
        if x < 0.0 || y < 0.0 || x as usize >= self.w || y as usize >= self.h {
            return false;
        }
        self.bits[y as usize * self.w + x as usize]
    }
}

fn in_triangle(q: [f64; 2], t: &[[f64; 2]; 3]) -> bool {
    let side =
        |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
    let (d0, d1, d2) = (side(t[0], t[1]), side(t[1], t[2]), side(t[2], t[0]));
    let neg = d0 < 0.0 || d1 < 0.0 || d2 < 0.0;
    let pos = d0 > 0.0 || d1 > 0.0 || d2 > 0.0;
    !(neg && pos)
}

/// Starre 2D-Lage (Drehung und Verschiebung, ohne Spiegelung), die die Punkte `p` auf `h`
/// legt. `None`, wenn die Naht zu kurz ist oder die Teile nicht zusammenpassen (Abweichung
/// über einem Viertel der Nahtlänge).
fn fit_rigid(pairs: &[([f64; 2], [f64; 2])]) -> Option<Unfold> {
    let n = pairs.len() as f64;
    let mean = |f: &dyn Fn(&([f64; 2], [f64; 2])) -> [f64; 2]| {
        let s = pairs
            .iter()
            .map(f)
            .fold([0.0, 0.0], |a, b| [a[0] + b[0], a[1] + b[1]]);
        [s[0] / n, s[1] / n]
    };
    let pc = mean(&|x| x.0);
    let hc = mean(&|x| x.1);
    let (mut dot, mut cross, mut len) = (0.0, 0.0, 0.0f64);
    for (p, h) in pairs {
        let a = [p[0] - pc[0], p[1] - pc[1]];
        let b = [h[0] - hc[0], h[1] - hc[1]];
        dot += a[0] * b[0] + a[1] * b[1];
        cross += a[0] * b[1] - a[1] * b[0];
        len = len.max(a[0].hypot(a[1]) * 2.0);
    }
    if len < 1.0 {
        return None;
    }
    let ang = cross.atan2(dot);
    let (sin, cos) = ang.sin_cos();
    let t = [
        hc[0] - (cos * pc[0] - sin * pc[1]),
        hc[1] - (sin * pc[0] + cos * pc[1]),
    ];
    let u = Unfold { cos, sin, t };
    let rms = (pairs
        .iter()
        .map(|(p, h)| {
            let q = u.apply(*p);
            (q[0] - h[0]).powi(2) + (q[1] - h[1]).powi(2)
        })
        .sum::<f64>()
        / n)
        .sqrt();
    (rms <= 0.25 * len).then_some(u)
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
    // Wohin jedes Motiv über Nähte reicht: Motiv → (Projektindex des Teils → Nähte)
    let mut reach: HashMap<String, HashMap<usize, Vec<SeamUnfold>>> = HashMap::new();
    let mut masks: HashMap<String, (PieceMask, HomeSeams)> = HashMap::new();
    for pr in project.design.prints.iter().filter(|p| !p.clip) {
        let (Some(home), Some(src)) = (
            project.pieces.iter().position(|p| p.id == pr.piece_id),
            images.get(&pr.image),
        ) else {
            continue;
        };
        let aspect = src.height() as f64 / src.width().max(1) as f64;
        let radius = 0.5 * pr.width * (1.0 + aspect * aspect).sqrt();
        let (u, seams) = seam_unfolds(mesh, home, pr.center, radius);
        if !u.is_empty() {
            reach.insert(pr.id.clone(), u);
            masks.insert(pr.id.clone(), (PieceMask::new(mesh, home), seams));
        }
    }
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
        // Motive: auf ihrem Teil und über Nähte hinweg auf angenähten Teilen
        for (pr, unfolds) in project.design.prints.iter().filter_map(|pr| {
            if pr.piece_id == piece.id {
                return Some((pr, None));
            }
            reach
                .get(&pr.id)
                .and_then(|m| m.get(&info.piece_index))
                .map(|u| (pr, Some(u)))
        }) {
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
            // Ecken des Motivs in den Koordinaten dieses Teils
            let corners = print_corners(pr, aspect);
            let local: Vec<[f64; 2]> = match unfolds {
                None => corners.to_vec(),
                Some(us) => {
                    // grobe Lage, um den halben Motivumfang erweitert (die Übertragung
                    // folgt der Naht und weicht von der starren Lage ab)
                    let m = 0.5 * pr.width * (1.0 + aspect);
                    us.iter()
                        .flat_map(|u| corners.map(|c| u.unfold.invert(c)))
                        .flat_map(|c| [[c[0] - m, c[1] - m], [c[0] + m, c[1] + m]])
                        .collect()
                }
            };
            // Punkt dieses Teils in Koordinaten des Motivteils über die nächste Naht;
            // `None`, wenn er dort auf das Motivteil selbst fiele (da ist das Motiv schon
            // gedruckt) oder näher an einer anderen Naht läge (gehört zu einem anderen Teil)
            let mask = masks.get(&pr.id);
            let to_home = |q: [f64; 2]| -> Option<[f64; 2]> {
                let Some(us) = unfolds else {
                    return Some(q);
                };
                let (_, h, seam) = us
                    .iter()
                    .map(|u| {
                        let (d, h) = u.map(q);
                        (d, h, u.seam)
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))?;
                let Some((m, seams)) = mask else {
                    return Some(h);
                };
                (!m.contains(h) && seams.nearest(h) == Some(seam)).then_some(h)
            };
            let to_px = |q: [f64; 2]| {
                [
                    r.at[0] as f64 + (q[0] - r.min[0]) * scale,
                    r.at[1] as f64 + (r.max[1] - q[1]) * scale,
                ]
            };
            let pc: Vec<[f64; 2]> = local.iter().map(|&q| to_px(q)).collect();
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
                    let Some(h) = to_home(q) else {
                        continue;
                    };
                    let t = pr.uv(h, aspect);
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
    fn motiv_laeuft_ueber_die_naht_auf_den_aermel() {
        let p0 = tshirt_project();
        let mesh = build_garment_mesh(&p0);
        let front = p0.pieces.iter().position(|p| p.id == "front").unwrap();
        let sleeve = p0.pieces.iter().position(|p| p.id == "sleeveL").unwrap();
        // ein Nahtpaar Vorderteil–Ärmel aus der Mitte der Naht
        let pairs: Vec<[usize; 2]> = mesh
            .seam_pairs
            .iter()
            .map(|q| q.map(|v| v as usize))
            .filter_map(|[a, b]| {
                let (pa, pb) = (mesh.piece_of[a] as usize, mesh.piece_of[b] as usize);
                (pa == front && pb == sleeve)
                    .then_some([a, b])
                    .or((pa == sleeve && pb == front).then_some([b, a]))
            })
            .collect();
        assert!(pairs.len() > 4, "Naht Vorderteil–Ärmel fehlt");
        let [a, b] = pairs[pairs.len() / 2];
        // Ärmelpunkt 2–4 cm von der Naht ins Ärmelinnere
        let sl = mesh.piece("sleeveL").unwrap();
        let sc = {
            let r = sl.vertex_start..sl.vertex_start + sl.vertex_count;
            let n = r.len() as f64;
            let s = r.fold([0.0, 0.0], |s, v| {
                [s[0] + mesh.rest2d[v][0], s[1] + mesh.rest2d[v][1]]
            });
            [s[0] / n, s[1] / n]
        };
        let target = {
            let d = [sc[0] - mesh.rest2d[b][0], sc[1] - mesh.rest2d[b][1]];
            let l = d[0].hypot(d[1]);
            [
                mesh.rest2d[b][0] + d[0] / l * 30.0,
                mesh.rest2d[b][1] + d[1] / l * 30.0,
            ]
        };
        let inside = (sl.vertex_start..sl.vertex_start + sl.vertex_count)
            .min_by(|&u, &v| {
                let d = |w: usize| {
                    (mesh.rest2d[w][0] - target[0]).powi(2)
                        + (mesh.rest2d[w][1] - target[1]).powi(2)
                };
                d(u).total_cmp(&d(v))
            })
            .unwrap();
        let mut images = HashMap::new();
        images.insert(
            "rot".to_string(),
            RgbaImage::from_pixel(4, 4, Rgba([255, 0, 0, 255])),
        );
        let color_at = |clip: bool| {
            let mut p = p0.clone();
            p.design.prints.push(Print {
                id: "schrift".into(),
                piece_id: "front".into(),
                image: "rot".into(),
                center: mesh.rest2d[a],
                width: 160.0,
                rotation: 0.0,
                opacity: 1.0,
                clip,
            });
            let bake = bake_surface(&p, &mesh, &images, |_| [128, 128, 128], 1.0, 4096);
            let [u, w] = bake.uv[inside];
            let x = ((u * bake.atlas.width() as f32) as u32).min(bake.atlas.width() - 1);
            let y = ((w * bake.atlas.height() as f32) as u32).min(bake.atlas.height() - 1);
            bake.atlas.get_pixel(x, y).0
        };
        assert_eq!(
            color_at(false),
            [255, 0, 0, 255],
            "Motiv reicht nicht auf den Ärmel"
        );
        assert_eq!(
            color_at(true),
            [128, 128, 128, 255],
            "abgeschnittenes Motiv auf dem Ärmel"
        );
    }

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
            clip: false,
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
