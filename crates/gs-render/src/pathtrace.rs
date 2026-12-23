//! Fotorealistisches Rendern durch Pfadverfolgung auf der CPU.
//!
//! Licht wird physikalisch verfolgt: Himmel (Verlauf vom Horizont zum Zenit), eine
//! Hauptlichtquelle als Scheibe mit endlichem Winkel (weiche Schatten) und beliebig viele
//! Abprallungen zwischen Stoff, Figur und Boden. Stoff und Haut streuen nach Lambert, Stoff
//! bekommt dazu einen Samtglanz (Charlie-Verteilung), Metall spiegelt unscharf. Jeder
//! Bildpunkt wird so lange abgetastet, bis sein relativer Standardfehler unter der
//! Rauschschwelle liegt. Danach bildet Reinhard die Helligkeit auf den Bildschirm ab.
//!
//! Alle Größen sind linear und relativ: Himmelsleuchtdichte 1 entspricht dem Weiß eines
//! idealen Spiegels in den Himmel. Die Zufallsfolge hängt nur vom Bildpunkt ab, daher ist
//! das Ergebnis unabhängig von der Zahl der Rechenkerne bitgleich.

use crate::OrbitCamera;
use glam::{Mat4, Vec2, Vec3};
use image::RgbaImage;
use rayon::prelude::*;
use std::sync::Arc;

/// Wie eine Oberfläche Licht streut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Material {
    /// Stumpf (Lambert): Haut, Puppe, Boden
    Matte,
    /// Stoff: Lambert plus Samtglanz der Stärke `sheen` (0 … 1) mit Rauheit `roughness`,
    /// dazu ein Glanz wie bei Satin oder Leder: `gloss` (0 … 1) schwächt die
    /// Fresnel-Spiegelung eines Dielektrikums (n ≈ 1,5), `gloss_roughness` macht sie unscharf
    Fabric {
        sheen: f32,
        roughness: f32,
        gloss: f32,
        gloss_roughness: f32,
    },
    /// Metall: Spiegelung, gefärbt mit der Albedo, unscharf mit `roughness` (0 … 1)
    Metal { roughness: f32 },
}

/// Textur einer Oberfläche (sRGB-Bild und Texturkoordinaten je Punkt).
#[derive(Clone, Debug)]
pub struct PtTexture {
    pub image: Arc<RgbaImage>,
    pub uv: Vec<[f32; 2]>,
}

/// Ein Netz für die Pfadverfolgung.
#[derive(Clone, Debug)]
pub struct PtMesh {
    pub positions: Vec<Vec3>,
    /// Normalen je Punkt; leer = aus den Dreiecken gemittelt
    pub normals: Vec<Vec3>,
    /// Albedo je Punkt (linear, 0 … 1)
    pub albedo: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
    pub material: Material,
    /// ersetzt die Albedo, wenn gesetzt
    pub texture: Option<PtTexture>,
}

impl PtMesh {
    /// Netz mit einheitlicher Farbe (sRGB) und gemittelten Normalen.
    pub fn uniform(
        positions: Vec<Vec3>,
        triangles: Vec<[u32; 3]>,
        srgb: [u8; 3],
        material: Material,
    ) -> Self {
        let a = srgb_to_linear3(srgb);
        let n = positions.len();
        let mut m = PtMesh {
            positions,
            normals: Vec::new(),
            albedo: vec![a; n],
            triangles,
            material,
            texture: None,
        };
        m.normals = m.smooth_normals(&[]);
        m
    }

    /// Flächengewichtete Normalen je Punkt; `weld` legt Punktpaare zusammen (Nähte).
    pub fn smooth_normals(&self, weld: &[[u32; 2]]) -> Vec<Vec3> {
        let mut n = vec![Vec3::ZERO; self.positions.len()];
        for t in &self.triangles {
            let [a, b, c] = t.map(|i| self.positions[i as usize]);
            let f = (b - a).cross(c - a);
            for &i in t {
                n[i as usize] += f;
            }
        }
        for &[a, b] in weld {
            let s = n[a as usize] + n[b as usize];
            // nur gleich ausgerichtete Seiten mitteln (umgeschlagene Kanten bleiben scharf)
            if n[a as usize].dot(n[b as usize]) > 0.0 {
                n[a as usize] = s;
                n[b as usize] = s;
            }
        }
        n.into_iter().map(|v| v.normalize_or(Vec3::Y)).collect()
    }
}

/// Licht der Szene.
#[derive(Clone, Copy, Debug)]
pub struct Lighting {
    /// Richtung zur Lichtquelle
    pub sun_dir: Vec3,
    /// Bestrahlungsstärke der Lichtquelle senkrecht zum Strahl, in Einheiten der
    /// Himmelsleuchtdichte (ein Himmel der Leuchtdichte 1 bestrahlt eine waagrechte Fläche mit π)
    pub sun_irradiance: Vec3,
    /// halber Öffnungswinkel der Lichtscheibe (Bogenmaß); größer = weichere Schatten
    pub sun_radius: f32,
    pub sky_zenith: Vec3,
    pub sky_horizon: Vec3,
    /// Himmel unter dem Horizont (wenn kein Boden da ist)
    pub sky_below: Vec3,
}

impl Lighting {
    /// Fotostudio: helles, fast gleichmäßiges Umgebungslicht und ein großes Hauptlicht
    /// schräg von vorn oben (Softbox, 6° Halbwinkel).
    pub fn studio() -> Self {
        Lighting {
            sun_dir: Vec3::new(-0.45, 0.75, 0.6).normalize(),
            sun_irradiance: Vec3::splat(2.2),
            sun_radius: 6f32.to_radians(),
            sky_zenith: Vec3::splat(0.95),
            sky_horizon: Vec3::splat(0.85),
            sky_below: Vec3::splat(0.5),
        }
    }

    /// Draußen bei Sonne (Sonne 40° hoch, klarer Tag): Direktstrahlung etwa achtmal so stark
    /// wie das Himmelslicht auf eine waagrechte Fläche (≈ 800 zu 100 W/m²), Sonnenscheibe 0,27°.
    pub fn daylight() -> Self {
        Lighting {
            sun_dir: Vec3::new(-0.5, 0.64, 0.58).normalize(),
            sun_irradiance: Vec3::new(1.0, 0.96, 0.88) * 5.0,
            sun_radius: 0.267f32.to_radians(),
            sky_zenith: Vec3::new(0.10, 0.16, 0.30),
            sky_horizon: Vec3::new(0.28, 0.32, 0.38),
            sky_below: Vec3::splat(0.1),
        }
    }

    fn solid_angle(&self) -> f32 {
        std::f32::consts::TAU * (1.0 - self.sun_radius.cos())
    }

    /// Himmel in Richtung `d`, mit Lichtscheibe wenn `with_sun`.
    fn sky(&self, d: Vec3, with_sun: bool) -> Vec3 {
        let mut c = if d.y >= 0.0 {
            let t = d.y.sqrt();
            self.sky_horizon * (1.0 - t) + self.sky_zenith * t
        } else {
            self.sky_below
        };
        if with_sun && self.sun_radius > 0.0 && d.dot(self.sun_dir) >= self.sun_radius.cos() {
            c += self.sun_irradiance / self.solid_angle();
        }
        c
    }
}

/// Was gerendert wird.
#[derive(Clone, Debug)]
pub struct PtScene {
    pub meshes: Vec<PtMesh>,
    /// Höhe eines unendlichen Bodens (m) und seine Albedo (linear); `None` = kein Boden
    pub floor: Option<(f32, Vec3)>,
    pub lighting: Lighting,
}

/// Einstellungen der Pfadverfolgung.
#[derive(Clone, Copy, Debug)]
pub struct PtSettings {
    /// Rauschschwelle: relativer Standardfehler der Helligkeit, bei dem ein Bildpunkt fertig ist
    pub noise_threshold: f32,
    pub min_samples: u32,
    pub max_samples: u32,
    /// höchstens so viele Abprallungen
    pub max_bounces: u32,
    /// Belichtung (Faktor vor der Tonabbildung)
    pub exposure: f32,
    /// Hintergrund durchsichtig (Alpha 0 wo kein Netz getroffen wird)
    pub transparent: bool,
    pub seed: u32,
}

impl Default for PtSettings {
    fn default() -> Self {
        PtSettings {
            noise_threshold: 0.05,
            min_samples: 32,
            max_samples: 1024,
            max_bounces: 8,
            exposure: 1.6,
            transparent: false,
            seed: 1,
        }
    }
}

/// Ergebnis: lineare Leuchtdichte je Bildpunkt, Deckung und verbrauchte Abtastungen.
#[derive(Clone, Debug)]
pub struct PtImage {
    pub width: u32,
    pub height: u32,
    pub radiance: Vec<Vec3>,
    pub alpha: Vec<f32>,
    pub samples: Vec<u32>,
}

impl PtImage {
    /// Reinhard-Tonabbildung auf die Helligkeit (Farbton bleibt), dann sRGB.
    pub fn to_rgba8(&self, exposure: f32) -> RgbaImage {
        let mut img = RgbaImage::new(self.width, self.height);
        for (i, px) in img.pixels_mut().enumerate() {
            let c = self.radiance[i] * exposure;
            let l = luminance(c);
            let mapped = if l > 0.0 { c * (1.0 / (1.0 + l)) } else { c };
            let a = self.alpha[i];
            // durchsichtig: Farbe ohne vorgemischtes Alpha
            let c = if a > 0.0 && a < 1.0 {
                mapped / a
            } else {
                mapped
            };
            let s = |v: f32| (linear_to_srgb(v.clamp(0.0, 1.0)) * 255.0 + 0.5) as u8;
            px.0 = [
                s(c.x),
                s(c.y),
                s(c.z),
                (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
            ];
        }
        img
    }

    /// Mittlere Abtastungen je Bildpunkt.
    pub fn mean_samples(&self) -> f32 {
        self.samples.iter().map(|&s| s as f64).sum::<f64>() as f32
            / self.samples.len().max(1) as f32
    }
}

pub fn luminance(c: Vec3) -> f32 {
    0.2126 * c.x + 0.7152 * c.y + 0.0722 * c.z
}

pub fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

pub fn srgb_to_linear3(c: [u8; 3]) -> Vec3 {
    Vec3::new(
        srgb_to_linear(c[0] as f32 / 255.0),
        srgb_to_linear(c[1] as f32 / 255.0),
        srgb_to_linear(c[2] as f32 / 255.0),
    )
}

// ---------------------------------------------------------------------------
// Zufall: PCG-Hash je Bildpunkt und Abtastung

struct Rng(u32);

impl Rng {
    fn new(a: u32, b: u32, seed: u32) -> Self {
        Rng(pcg(a ^ pcg(b ^ pcg(seed))))
    }
    fn next(&mut self) -> f32 {
        self.0 = pcg(self.0);
        (self.0 >> 8) as f32 * (1.0 / 16_777_216.0)
    }
}

fn pcg(v: u32) -> u32 {
    let state = v.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277_803_737);
    (word >> 22) ^ word
}

/// Orthonormalbasis um `n` (Duff et al. 2017).
fn basis(n: Vec3) -> (Vec3, Vec3) {
    let s = 1f32.copysign(n.z);
    let a = -1.0 / (s + n.z);
    let b = n.x * n.y * a;
    (
        Vec3::new(1.0 + s * n.x * n.x * a, s * b, -s * n.x),
        Vec3::new(b, s + n.y * n.y * a, -n.y),
    )
}

fn cosine_sample(n: Vec3, u1: f32, u2: f32) -> Vec3 {
    let r = u1.sqrt();
    let phi = std::f32::consts::TAU * u2;
    let (t, b) = basis(n);
    (t * (r * phi.cos()) + b * (r * phi.sin()) + n * (1.0 - u1).max(0.0).sqrt()).normalize()
}

/// Gleichverteilt im Kegel mit Halbwinkel `cos_max` um `axis`.
fn cone_sample(axis: Vec3, cos_max: f32, u1: f32, u2: f32) -> Vec3 {
    let c = 1.0 - u1 * (1.0 - cos_max);
    let s = (1.0 - c * c).max(0.0).sqrt();
    let phi = std::f32::consts::TAU * u2;
    let (t, b) = basis(axis);
    (t * (s * phi.cos()) + b * (s * phi.sin()) + axis * c).normalize()
}

// ---------------------------------------------------------------------------
// Hüllkörperbaum (BVH) mit Flächenheuristik

#[derive(Clone, Copy)]
struct Tri {
    v0: Vec3,
    e1: Vec3,
    e2: Vec3,
    mesh: u32,
    prim: u32,
}

#[derive(Clone, Copy)]
struct Node {
    min: Vec3,
    max: Vec3,
    /// Blatt: erstes Dreieck; sonst: linkes Kind (das rechte steht in `right`)
    first: u32,
    count: u32,
    right: u32,
}

struct Bvh {
    nodes: Vec<Node>,
    tris: Vec<Tri>,
}

#[derive(Clone, Copy)]
struct Aabb {
    min: Vec3,
    max: Vec3,
}

impl Aabb {
    fn empty() -> Self {
        Aabb {
            min: Vec3::splat(f32::MAX),
            max: Vec3::splat(f32::MIN),
        }
    }
    fn grow(&mut self, p: Vec3) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
    }
    fn merge(&mut self, o: &Aabb) {
        self.min = self.min.min(o.min);
        self.max = self.max.max(o.max);
    }
    fn area(&self) -> f32 {
        let d = (self.max - self.min).max(Vec3::ZERO);
        2.0 * (d.x * d.y + d.y * d.z + d.z * d.x)
    }
}

impl Bvh {
    fn build(meshes: &[PtMesh]) -> Self {
        let mut tris = Vec::new();
        for (mi, m) in meshes.iter().enumerate() {
            for (pi, t) in m.triangles.iter().enumerate() {
                let [a, b, c] = t.map(|i| m.positions[i as usize]);
                if !(a.is_finite() && b.is_finite() && c.is_finite()) {
                    continue;
                }
                tris.push(Tri {
                    v0: a,
                    e1: b - a,
                    e2: c - a,
                    mesh: mi as u32,
                    prim: pi as u32,
                });
            }
        }
        let mut bvh = Bvh {
            nodes: Vec::with_capacity(tris.len() / 2 + 1),
            tris,
        };
        let n = bvh.tris.len();
        let centroids: Vec<Vec3> = bvh
            .tris
            .iter()
            .map(|t| t.v0 + (t.e1 + t.e2) * (1.0 / 3.0))
            .collect();
        let mut order: Vec<u32> = (0..n as u32).collect();
        bvh.nodes.push(Node {
            min: Vec3::ZERO,
            max: Vec3::ZERO,
            first: 0,
            count: 0,
            right: 0,
        });
        bvh.split(0, 0, n, &mut order, &centroids);
        let tris = order.iter().map(|&i| bvh.tris[i as usize]).collect();
        bvh.tris = tris;
        bvh
    }

    fn tri_box(t: &Tri) -> Aabb {
        let mut b = Aabb::empty();
        b.grow(t.v0);
        b.grow(t.v0 + t.e1);
        b.grow(t.v0 + t.e2);
        b
    }

    fn split(&mut self, node: usize, start: usize, end: usize, order: &mut [u32], cen: &[Vec3]) {
        let mut bounds = Aabb::empty();
        let mut cb = Aabb::empty();
        for &i in &order[start..end] {
            bounds.merge(&Self::tri_box(&self.tris[i as usize]));
            cb.grow(cen[i as usize]);
        }
        self.nodes[node].min = bounds.min;
        self.nodes[node].max = bounds.max;
        let count = end - start;
        let leaf = |s: &mut Self| {
            s.nodes[node].first = start as u32;
            s.nodes[node].count = count as u32;
        };
        if count <= 4 {
            return leaf(self);
        }
        // Flächenheuristik über 16 Fächer je Achse
        const BINS: usize = 16;
        let ext = cb.max - cb.min;
        let mut best = (f32::MAX, 0usize, 0usize);
        for axis in 0..3 {
            if ext[axis] <= 1e-9 {
                continue;
            }
            let mut bins = [(Aabb::empty(), 0usize); BINS];
            let scale = BINS as f32 / ext[axis];
            for &i in &order[start..end] {
                let b = (((cen[i as usize][axis] - cb.min[axis]) * scale) as usize).min(BINS - 1);
                bins[b].0.merge(&Self::tri_box(&self.tris[i as usize]));
                bins[b].1 += 1;
            }
            let mut left_area = [0f32; BINS];
            let mut left_count = [0usize; BINS];
            let mut acc = Aabb::empty();
            let mut c = 0;
            for k in 0..BINS - 1 {
                acc.merge(&bins[k].0);
                c += bins[k].1;
                left_area[k] = acc.area();
                left_count[k] = c;
            }
            let mut acc = Aabb::empty();
            let mut c = 0;
            for k in (1..BINS).rev() {
                acc.merge(&bins[k].0);
                c += bins[k].1;
                let lc = left_count[k - 1];
                if lc == 0 || c == 0 {
                    continue;
                }
                let cost = left_area[k - 1] * lc as f32 + acc.area() * c as f32;
                if cost < best.0 {
                    best = (cost, axis, k);
                }
            }
        }
        if best.0 >= bounds.area() * count as f32 {
            return leaf(self);
        }
        let (axis, k) = (best.1, best.2);
        let scale = BINS as f32 / ext[axis];
        let slice = &mut order[start..end];
        let mut mid = 0;
        for j in 0..slice.len() {
            let b =
                (((cen[slice[j] as usize][axis] - cb.min[axis]) * scale) as usize).min(BINS - 1);
            if b < k {
                slice.swap(j, mid);
                mid += 1;
            }
        }
        if mid == 0 || mid == count {
            return leaf(self);
        }
        let left = self.nodes.len();
        self.nodes.push(self.nodes[node]);
        let right = self.nodes.len();
        self.nodes.push(self.nodes[node]);
        self.nodes[node].first = left as u32;
        self.nodes[node].right = right as u32;
        self.nodes[node].count = 0;
        self.split(left, start, start + mid, order, cen);
        self.split(right, start + mid, end, order, cen);
    }

    /// Nächster Treffer: (t, Dreieck, u, v).
    fn intersect(
        &self,
        o: Vec3,
        d: Vec3,
        t_max: f32,
        any: bool,
        accept: &dyn Fn(usize, f32, f32) -> bool,
    ) -> Option<(f32, usize, f32, f32)> {
        if self.tris.is_empty() {
            return None;
        }
        let inv = Vec3::ONE / d;
        let mut best: Option<(f32, usize, f32, f32)> = None;
        let mut t_best = t_max;
        let mut stack = [0u32; 64];
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let n = &self.nodes[stack[sp] as usize];
            if n.count > 0 {
                for ti in n.first as usize..(n.first + n.count) as usize {
                    let t = &self.tris[ti];
                    // Möller–Trumbore
                    let p = d.cross(t.e2);
                    let det = t.e1.dot(p);
                    if det.abs() < 1e-14 {
                        continue;
                    }
                    let id = 1.0 / det;
                    let s = o - t.v0;
                    let u = s.dot(p) * id;
                    if !(0.0..=1.0).contains(&u) {
                        continue;
                    }
                    let q = s.cross(t.e1);
                    let v = d.dot(q) * id;
                    if v < 0.0 || u + v > 1.0 {
                        continue;
                    }
                    let tt = t.e2.dot(q) * id;
                    if tt > 0.0 && tt < t_best && accept(ti, u, v) {
                        t_best = tt;
                        best = Some((tt, ti, u, v));
                        if any {
                            return best;
                        }
                    }
                }
                continue;
            }
            let l = &self.nodes[n.first as usize];
            let r = &self.nodes[n.right as usize];
            let tl = slab(l, o, inv, t_best);
            let tr = slab(r, o, inv, t_best);
            match (tl, tr) {
                (Some(a), Some(b)) => {
                    // näheres Kind zuerst
                    let (near, far) = if a <= b {
                        (n.first, n.right)
                    } else {
                        (n.right, n.first)
                    };
                    stack[sp] = far;
                    stack[sp + 1] = near;
                    sp += 2;
                }
                (Some(_), None) => {
                    stack[sp] = n.first;
                    sp += 1;
                }
                (None, Some(_)) => {
                    stack[sp] = n.right;
                    sp += 1;
                }
                (None, None) => {}
            }
        }
        best
    }
}

fn slab(n: &Node, o: Vec3, inv: Vec3, t_max: f32) -> Option<f32> {
    let t0 = (n.min - o) * inv;
    let t1 = (n.max - o) * inv;
    let lo = t0.min(t1).max_element().max(0.0);
    let hi = t0.max(t1).min_element().min(t_max);
    (lo <= hi).then_some(lo)
}

// ---------------------------------------------------------------------------
// Pfadverfolgung

struct Hit {
    p: Vec3,
    /// geometrische Normale, zum Betrachter gedreht
    ng: Vec3,
    /// Schattierungsnormale, auf derselben Seite wie `ng`
    ns: Vec3,
    albedo: Vec3,
    material: Material,
    on_mesh: bool,
}

struct Tracer<'a> {
    scene: &'a PtScene,
    bvh: Bvh,
    /// Normalen je Netz (gegeben oder gemittelt)
    normals: Vec<std::borrow::Cow<'a, [Vec3]>>,
    /// Szenengröße für Abstände (Versatz gegen Selbsttreffer)
    eps: f32,
}

impl<'a> Tracer<'a> {
    fn new(scene: &'a PtScene) -> Self {
        let bvh = Bvh::build(&scene.meshes);
        let normals = scene
            .meshes
            .iter()
            .map(|m| {
                if m.normals.len() == m.positions.len() {
                    std::borrow::Cow::Borrowed(m.normals.as_slice())
                } else {
                    std::borrow::Cow::Owned(m.smooth_normals(&[]))
                }
            })
            .collect();
        let extent = bvh
            .nodes
            .first()
            .filter(|_| !bvh.tris.is_empty())
            .map_or(1.0, |n| (n.max - n.min).max_element());
        Tracer {
            scene,
            bvh,
            normals,
            eps: (extent * 2e-5).max(1e-5),
        }
    }

    /// Deckt der Stoff an dieser Stelle? Lücken im Distressing (Alpha der Oberfläche)
    /// lassen Strahlen durch.
    fn opaque(&self, ti: usize, u: f32, v: f32) -> bool {
        let tri = &self.bvh.tris[ti];
        let m = &self.scene.meshes[tri.mesh as usize];
        let Some(tex) = m
            .texture
            .as_ref()
            .filter(|t| t.uv.len() == m.positions.len())
        else {
            return true;
        };
        let idx = m.triangles[tri.prim as usize];
        let w = 1.0 - u - v;
        let uv = Vec2::from(tex.uv[idx[0] as usize]) * w
            + Vec2::from(tex.uv[idx[1] as usize]) * u
            + Vec2::from(tex.uv[idx[2] as usize]) * v;
        sample_alpha(&tex.image, uv) >= 0.5
    }

    fn trace(&self, o: Vec3, d: Vec3, t_max: f32) -> Option<Hit> {
        let mesh_hit = self
            .bvh
            .intersect(o, d, t_max, false, &|ti, u, v| self.opaque(ti, u, v));
        let mut t_floor = f32::MAX;
        if let Some((y, _)) = self.scene.floor
            && d.y < -1e-6
        {
            let t = (y - o.y) / d.y;
            if t > 0.0 && t < t_max {
                t_floor = t;
            }
        }
        match mesh_hit {
            Some((t, ti, u, v)) if t < t_floor => {
                let tri = &self.bvh.tris[ti];
                let m = &self.scene.meshes[tri.mesh as usize];
                let idx = m.triangles[tri.prim as usize];
                let w = 1.0 - u - v;
                let nrm = &self.normals[tri.mesh as usize];
                let mut ng = tri.e1.cross(tri.e2).normalize_or(Vec3::Y);
                let mut ns = (nrm[idx[0] as usize] * w
                    + nrm[idx[1] as usize] * u
                    + nrm[idx[2] as usize] * v)
                    .normalize_or(ng);
                if ng.dot(d) > 0.0 {
                    ng = -ng;
                }
                if ns.dot(ng) < 0.0 {
                    ns = -ns;
                }
                let albedo = match &m.texture {
                    Some(tex) if tex.uv.len() == m.positions.len() => {
                        let uv = Vec2::from(tex.uv[idx[0] as usize]) * w
                            + Vec2::from(tex.uv[idx[1] as usize]) * u
                            + Vec2::from(tex.uv[idx[2] as usize]) * v;
                        sample_texture(&tex.image, uv)
                    }
                    _ => {
                        m.albedo[idx[0] as usize] * w
                            + m.albedo[idx[1] as usize] * u
                            + m.albedo[idx[2] as usize] * v
                    }
                };
                Some(Hit {
                    p: o + d * t,
                    ng,
                    ns,
                    albedo,
                    material: m.material,
                    on_mesh: true,
                })
            }
            _ if t_floor < f32::MAX => Some(Hit {
                p: o + d * t_floor,
                ng: Vec3::Y,
                ns: Vec3::Y,
                albedo: self.scene.floor.map_or(Vec3::ZERO, |f| f.1),
                material: Material::Matte,
                on_mesh: false,
            }),
            _ => None,
        }
    }

    fn occluded(&self, o: Vec3, d: Vec3) -> bool {
        if let Some((y, _)) = self.scene.floor
            && d.y < 0.0
            && o.y > y
        {
            return true;
        }
        self.bvh
            .intersect(o, d, f32::MAX, true, &|ti, u, v| self.opaque(ti, u, v))
            .is_some()
    }

    /// Ein Pfad: Leuchtdichte und ob der Kamerastrahl etwas getroffen hat.
    fn radiance(&self, mut o: Vec3, mut d: Vec3, s: &PtSettings, rng: &mut Rng) -> (Vec3, bool) {
        let light = &self.scene.lighting;
        let cos_sun = light.sun_radius.cos();
        let mut l = Vec3::ZERO;
        let mut thr = Vec3::ONE;
        let mut specular = true;
        let mut covered = false;
        for bounce in 0..s.max_bounces {
            let Some(h) = self.trace(o, d, f32::MAX) else {
                l += thr * light.sky(d, specular);
                break;
            };
            if bounce == 0 {
                covered = h.on_mesh || !s.transparent;
                if s.transparent && !h.on_mesh {
                    // Boden zählt im durchsichtigen Bild nicht
                    return (Vec3::ZERO, false);
                }
            }
            let v = -d;
            let origin = h.p + h.ng * self.eps;
            match h.material {
                Material::Metal { roughness } => {
                    let (nd, a) = glossy_sample(d, h.ns, roughness, rng);
                    if nd.dot(h.ng) <= 0.0 {
                        break;
                    }
                    let f0 = h.albedo;
                    let cos_v = v.dot(h.ns).clamp(0.0, 1.0);
                    let f = f0 + (Vec3::ONE - f0) * (1.0 - cos_v).powi(5);
                    thr *= f;
                    d = nd;
                    specular = a < 0.2;
                }
                Material::Matte | Material::Fabric { .. } => {
                    let (sheen, alpha, gloss, gloss_rough) = match h.material {
                        Material::Fabric {
                            sheen,
                            roughness,
                            gloss,
                            gloss_roughness,
                        } => (
                            sheen.clamp(0.0, 1.0),
                            roughness.clamp(0.07, 1.0),
                            gloss.clamp(0.0, 1.0),
                            gloss_roughness,
                        ),
                        _ => (0.0, 1.0, 0.0, 1.0),
                    };
                    // Glanzschicht: Fresnel nach Schlick (F0 = 0,04), mit dieser Wahrscheinlichkeit
                    // wird gespiegelt, sonst gestreut (beide Gewichte heben sich dann auf)
                    let fspec = if gloss > 0.0 {
                        let cv = v.dot(h.ns).clamp(0.0, 1.0);
                        gloss * (0.04 + 0.96 * (1.0 - cv).powi(5))
                    } else {
                        0.0
                    };
                    if fspec > 0.0 && rng.next() < fspec {
                        let (nd, a) = glossy_sample(d, h.ns, gloss_rough, rng);
                        if nd.dot(h.ng) <= 0.0 {
                            break;
                        }
                        d = nd;
                        specular = a < 0.5;
                        o = origin;
                        continue;
                    }
                    let sheen_color = (h.albedo * 0.5 + Vec3::splat(0.5)) * sheen;
                    // Energieausgleich: Samtglanz nimmt dem Lambert-Anteil höchstens 20 % weg
                    let kd = h.albedo * (1.0 - 0.2 * sheen);
                    let brdf = |wl: Vec3| -> Vec3 {
                        let mut f = kd * std::f32::consts::FRAC_1_PI;
                        if sheen > 0.0 {
                            f += sheen_color * charlie(h.ns, v, wl, alpha);
                        }
                        f
                    };
                    // Lichtquelle direkt abtasten
                    if light.sun_radius > 0.0 && luminance(light.sun_irradiance) > 0.0 {
                        let wl = cone_sample(light.sun_dir, cos_sun, rng.next(), rng.next());
                        let cn = wl.dot(h.ns);
                        if cn > 0.0 && wl.dot(h.ng) > 0.0 && !self.occluded(origin, wl) {
                            // L · Ω (Pdf 1/Ω) = E
                            l += thr * brdf(wl) * light.sun_irradiance * cn;
                        }
                    }
                    let wl = cosine_sample(h.ns, rng.next(), rng.next());
                    if wl.dot(h.ng) <= 0.0 {
                        break;
                    }
                    // f · cos / pdf mit pdf = cos/π
                    thr *= brdf(wl) * std::f32::consts::PI;
                    d = wl;
                    specular = false;
                }
            }
            o = origin;
            // russisches Roulette ab der dritten Abprallung
            if bounce >= 2 {
                let q = thr.max_element().min(0.95);
                if rng.next() >= q {
                    break;
                }
                thr /= q;
            }
        }
        (l, covered)
    }
}

/// Unscharfe Spiegelrichtung: Phong-Keule passend zur Rauheit (Exponent 2/α² − 2).
fn glossy_sample(d: Vec3, n: Vec3, roughness: f32, rng: &mut Rng) -> (Vec3, f32) {
    let r = (d - 2.0 * d.dot(n) * n).normalize();
    let a = roughness.clamp(0.02, 1.0);
    let e = (2.0 / (a * a) - 2.0).max(1.0);
    let u1 = rng.next();
    let u2 = rng.next();
    let c = u1.powf(1.0 / (e + 1.0));
    let sn = (1.0 - c * c).max(0.0).sqrt();
    let phi = std::f32::consts::TAU * u2;
    let (t, b) = basis(r);
    (
        (t * (sn * phi.cos()) + b * (sn * phi.sin()) + r * c).normalize(),
        a,
    )
}

/// Charlie-Verteilung (Estevez & Kulla 2017) mit Sichtbarkeit nach Neubelt.
fn charlie(n: Vec3, v: Vec3, l: Vec3, alpha: f32) -> f32 {
    let h = (v + l).normalize_or(n);
    let nh = n.dot(h).clamp(0.0, 1.0);
    let sin2 = (1.0 - nh * nh).max(0.0);
    let inv = 1.0 / alpha;
    let dist = (2.0 + inv) * sin2.powf(inv * 0.5) / std::f32::consts::TAU;
    let nl = n.dot(l).clamp(1e-4, 1.0);
    let nv = n.dot(v).clamp(1e-4, 1.0);
    let vis = 1.0 / (4.0 * (nl + nv - nl * nv));
    dist * vis
}

fn sample_alpha(img: &RgbaImage, uv: Vec2) -> f32 {
    let (w, h) = (img.width() as i64, img.height() as i64);
    if w == 0 || h == 0 {
        return 1.0;
    }
    let x = uv.x * w as f32 - 0.5;
    let y = uv.y * h as f32 - 0.5;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let px = |xi: i64, yi: i64| {
        img.get_pixel(xi.clamp(0, w - 1) as u32, yi.clamp(0, h - 1) as u32)
            .0[3] as f32
            / 255.0
    };
    let (x0, y0) = (x0 as i64, y0 as i64);
    let a = px(x0, y0) * (1.0 - fx) + px(x0 + 1, y0) * fx;
    let b = px(x0, y0 + 1) * (1.0 - fx) + px(x0 + 1, y0 + 1) * fx;
    a * (1.0 - fy) + b * fy
}

fn sample_texture(img: &RgbaImage, uv: Vec2) -> Vec3 {
    let (w, h) = (img.width() as i64, img.height() as i64);
    if w == 0 || h == 0 {
        return Vec3::splat(0.5);
    }
    let x = uv.x * w as f32 - 0.5;
    let y = uv.y * h as f32 - 0.5;
    let x0 = x.floor();
    let y0 = y.floor();
    let fx = x - x0;
    let fy = y - y0;
    let px = |xi: i64, yi: i64| {
        let p = img
            .get_pixel(xi.clamp(0, w - 1) as u32, yi.clamp(0, h - 1) as u32)
            .0;
        srgb_to_linear3([p[0], p[1], p[2]])
    };
    let (x0, y0) = (x0 as i64, y0 as i64);
    let a = px(x0, y0) * (1.0 - fx) + px(x0 + 1, y0) * fx;
    let b = px(x0, y0 + 1) * (1.0 - fx) + px(x0 + 1, y0 + 1) * fx;
    a * (1.0 - fy) + b * fy
}

/// Rendert die Szene aus Sicht der Kamera.
pub fn render(scene: &PtScene, camera: &OrbitCamera, size: [u32; 2], s: &PtSettings) -> PtImage {
    render_with_progress(scene, camera, size, s, |_| {})
}

/// Wie [`render`], meldet nach jeder fertigen Zeile den Anteil (0 … 1).
pub fn render_with_progress(
    scene: &PtScene,
    camera: &OrbitCamera,
    size: [u32; 2],
    s: &PtSettings,
    progress: impl Fn(f32) + Sync,
) -> PtImage {
    let [w, h] = [size[0].max(1), size[1].max(1)];
    let tracer = Tracer::new(scene);
    let aspect = w as f32 / h as f32;
    let inv: Mat4 = camera.view_proj(aspect).inverse();
    let done = std::sync::atomic::AtomicU32::new(0);
    let rows: Vec<Vec<(Vec3, f32, u32)>> = (0..h)
        .into_par_iter()
        .map(|y| {
            let row = (0..w)
                .map(|x| {
                    let mut rng = Rng::new(x.wrapping_mul(9781) ^ y.wrapping_mul(6271), y, s.seed);
                    let (mut sum, mut sum2, mut lsum) = (0f64, 0f64, Vec3::ZERO);
                    let mut hits = 0u32;
                    let mut n = 0u32;
                    let batch = s.min_samples.clamp(1, 64);
                    loop {
                        for _ in 0..batch {
                            let u = (x as f32 + rng.next()) / w as f32;
                            let v = (y as f32 + rng.next()) / h as f32;
                            let ndc = Vec2::new(u * 2.0 - 1.0, 1.0 - v * 2.0);
                            let near = inv.project_point3(ndc.extend(0.0));
                            let far = inv.project_point3(ndc.extend(1.0));
                            let (c, cov) =
                                tracer.radiance(near, (far - near).normalize(), s, &mut rng);
                            let c = if c.is_finite() { c } else { Vec3::ZERO };
                            // Rauschen auf der abgebildeten Helligkeit messen (wie das Auge)
                            let lum = luminance(c * s.exposure);
                            let m = (lum / (1.0 + lum)) as f64;
                            sum += m;
                            sum2 += m * m;
                            lsum += c;
                            hits += cov as u32;
                            n += 1;
                        }
                        if n >= s.max_samples {
                            break;
                        }
                        if n >= s.min_samples {
                            let mean = sum / n as f64;
                            let var = (sum2 / n as f64 - mean * mean).max(0.0);
                            let err = (var / n as f64).sqrt() / mean.max(0.05);
                            if err < s.noise_threshold as f64 {
                                break;
                            }
                        }
                    }
                    (lsum / n as f32, hits as f32 / n as f32, n)
                })
                .collect();
            let k = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            progress(k as f32 / h as f32);
            row
        })
        .collect();
    let mut img = PtImage {
        width: w,
        height: h,
        radiance: Vec::with_capacity((w * h) as usize),
        alpha: Vec::with_capacity((w * h) as usize),
        samples: Vec::with_capacity((w * h) as usize),
    };
    for row in rows {
        for (c, a, n) in row {
            img.radiance.push(c);
            img.alpha.push(if s.transparent { a } else { 1.0 });
            img.samples.push(n);
        }
    }
    img
}

// ---------------------------------------------------------------------------
// Szene aus Kleidung, Zubehör und Figur

/// Streuverhalten eines Bibliotheksstoffs: Maschenware und angeraute Stoffe mit Samtglanz,
/// glatte Filamentgewebe (Satin, Seide, Taft) und Leder mit Glanz.
pub fn fabric_material(fabric_id: &str) -> Material {
    let f = |sheen, roughness, gloss, gloss_roughness| Material::Fabric {
        sheen,
        roughness,
        gloss,
        gloss_roughness,
    };
    match fabric_id {
        "satin" => f(0.1, 0.4, 0.9, 0.22),
        "silk" | "crepe-de-chine" | "challis" => f(0.25, 0.4, 0.5, 0.35),
        "taffeta" | "organza" => f(0.1, 0.4, 0.6, 0.3),
        "ripstop" => f(0.1, 0.5, 0.45, 0.35),
        "leather" => f(0.0, 0.5, 0.7, 0.45),
        "neoprene" => f(0.1, 0.5, 0.3, 0.55),
        "fleece" => f(0.7, 0.35, 0.0, 1.0),
        "jersey" | "rib" | "wool" => f(0.25, 0.45, 0.0, 1.0),
        _ => f(0.2, 0.5, 0.0, 1.0),
    }
}

/// Baut die Szene: Stoff je Stoffart ein Netz (mit gebackener Oberfläche, wenn gegeben),
/// Zubehör (Metall glänzt), Figur stumpf, Boden unter dem tiefsten Punkt.
#[allow(clippy::too_many_arguments)]
pub fn garment_scene(
    project: &gs_model::Project,
    mesh: &gs_mesh::GarmentMesh,
    cloth: &[[f32; 4]],
    bake: Option<&crate::SurfaceBake>,
    trims: Option<&gs_mesh::TrimMesh>,
    avatar: Option<&gs_avatar::AvatarData>,
    lighting: Lighting,
    floor: bool,
) -> PtScene {
    let mut meshes = Vec::new();
    let positions: Vec<Vec3> = cloth.iter().map(|p| Vec3::new(p[0], p[1], p[2])).collect();
    if positions.len() == mesh.vertex_count() && !mesh.triangles.is_empty() {
        let albedo: Vec<Vec3> = match bake {
            Some(b) if b.colors.len() == positions.len() => b
                .colors
                .iter()
                .map(|c| srgb_to_linear3([c[0], c[1], c[2]]))
                .collect(),
            _ => {
                let mut a = vec![Vec3::splat(0.5); positions.len()];
                for info in &mesh.pieces {
                    let c = crate::piece_color(info.piece_index);
                    for v in &mut a[info.vertex_start..info.vertex_start + info.vertex_count] {
                        *v = srgb_to_linear3([c[0], c[1], c[2]]);
                    }
                }
                a
            }
        };
        let texture = bake
            .filter(|b| b.uv.len() == positions.len())
            .map(|b| PtTexture {
                image: Arc::new(b.atlas.clone()),
                uv: b.uv.clone(),
            });
        let whole = PtMesh {
            positions,
            normals: Vec::new(),
            albedo,
            triangles: Vec::new(),
            material: Material::Matte,
            texture,
        };
        let weld = mesh.weld_pairs();
        // Normalen über das ganze Kleidungsstück, damit Nähte glatt erscheinen
        let normals = {
            let mut all = whole.clone();
            all.triangles = mesh.triangles.clone();
            all.smooth_normals(&weld)
        };
        // Dreiecke nach Stoffart trennen
        let mut groups: Vec<(Material, Vec<[u32; 3]>)> = Vec::new();
        for info in &mesh.pieces {
            let fabric = project
                .pieces
                .get(info.piece_index)
                .map_or("", |p| p.fabric_id.as_str());
            let mat = fabric_material(fabric);
            let tris = &mesh.triangles[info.tri_start..info.tri_start + info.tri_count];
            match groups.iter_mut().find(|g| g.0 == mat) {
                Some(g) => g.1.extend_from_slice(tris),
                None => groups.push((mat, tris.to_vec())),
            }
        }
        for (material, triangles) in groups {
            meshes.push(PtMesh {
                normals: normals.clone(),
                triangles,
                material,
                ..whole.clone()
            });
        }
    }
    if let Some(t) = trims.filter(|t| !t.is_empty()) {
        let (pos, nrm) = t.evaluate(cloth);
        let positions: Vec<Vec3> = pos.iter().map(|p| Vec3::from(*p)).collect();
        let normals: Vec<Vec3> = nrm
            .iter()
            .map(|n| Vec3::from(*n).normalize_or(Vec3::Y))
            .collect();
        let albedo: Vec<Vec3> = t
            .vertices
            .iter()
            .map(|v| srgb_to_linear3([v.color[0], v.color[1], v.color[2]]))
            .collect();
        for metal in [false, true] {
            let triangles: Vec<[u32; 3]> = t
                .indices
                .chunks_exact(3)
                .filter(|c| t.vertices[c[0] as usize].metal == metal)
                .map(|c| [c[0], c[1], c[2]])
                .collect();
            if triangles.is_empty() {
                continue;
            }
            meshes.push(PtMesh {
                positions: positions.clone(),
                normals: normals.clone(),
                albedo: albedo.clone(),
                triangles,
                material: if metal {
                    Material::Metal { roughness: 0.25 }
                } else {
                    Material::Fabric {
                        sheen: 0.1,
                        roughness: 0.5,
                        gloss: 0.3,
                        gloss_roughness: 0.4,
                    }
                },
                texture: None,
            });
        }
    }
    if let Some(a) = avatar {
        let colors = a.colors.as_ref().filter(|c| c.len() == a.positions.len());
        let albedo = (0..a.positions.len())
            .map(|i| {
                let c = colors.map_or([214, 206, 196, 0], |c| c[i]);
                srgb_to_linear3([c[0], c[1], c[2]])
            })
            .collect();
        meshes.push(PtMesh {
            positions: a.positions.clone(),
            normals: a.normals(),
            albedo,
            triangles: a
                .indices
                .chunks_exact(3)
                .map(|c| [c[0], c[1], c[2]])
                .collect(),
            material: Material::Matte,
            texture: None,
        });
    }
    let floor = floor.then(|| {
        let y = meshes
            .iter()
            .flat_map(|m| m.positions.iter())
            .filter(|p| p.is_finite())
            .map(|p| p.y)
            .fold(f32::MAX, f32::min);
        // heller Studioboden (Albedo 0,8), knapp unter dem tiefsten Punkt
        (if y < f32::MAX { y - 0.001 } else { 0.0 }, Vec3::splat(0.8))
    });
    PtScene {
        meshes,
        floor,
        lighting,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kugel aus Dreiecken (UV-Kugel).
    fn sphere(c: Vec3, r: f32, n: u32) -> (Vec<Vec3>, Vec<[u32; 3]>) {
        let mut p = Vec::new();
        for i in 0..=n {
            let th = std::f32::consts::PI * i as f32 / n as f32;
            for j in 0..2 * n {
                let ph = std::f32::consts::PI * j as f32 / n as f32;
                p.push(c + Vec3::new(th.sin() * ph.cos(), th.cos(), th.sin() * ph.sin()) * r);
            }
        }
        let mut t = Vec::new();
        let m = 2 * n;
        for i in 0..n {
            for j in 0..m {
                let a = i * m + j;
                let b = i * m + (j + 1) % m;
                let c2 = (i + 1) * m + j;
                let d = (i + 1) * m + (j + 1) % m;
                t.push([a, c2, b]);
                t.push([b, c2, d]);
            }
        }
        (p, t)
    }

    fn quad(y: f32, half: f32) -> (Vec<Vec3>, Vec<[u32; 3]>) {
        (
            vec![
                Vec3::new(-half, y, -half),
                Vec3::new(half, y, -half),
                Vec3::new(half, y, half),
                Vec3::new(-half, y, half),
            ],
            vec![[0, 2, 1], [0, 3, 2]],
        )
    }

    fn mesh(p: Vec<Vec3>, t: Vec<[u32; 3]>, albedo: f32, material: Material) -> PtMesh {
        let n = p.len();
        let mut m = PtMesh {
            positions: p,
            normals: Vec::new(),
            albedo: vec![Vec3::splat(albedo); n],
            triangles: t,
            material,
            texture: None,
        };
        m.normals = m.smooth_normals(&[]);
        m
    }

    fn dark() -> Lighting {
        Lighting {
            sun_dir: Vec3::Y,
            sun_irradiance: Vec3::ZERO,
            sun_radius: 0.0,
            sky_zenith: Vec3::ZERO,
            sky_horizon: Vec3::ZERO,
            sky_below: Vec3::ZERO,
        }
    }

    fn center_mean(img: &PtImage, r: u32) -> Vec3 {
        let (cx, cy) = (img.width / 2, img.height / 2);
        let mut s = Vec3::ZERO;
        let mut k = 0;
        for y in cy - r..=cy + r {
            for x in cx - r..=cx + r {
                s += img.radiance[(y * img.width + x) as usize];
                k += 1;
            }
        }
        s / k as f32
    }

    /// Ofentest: eine konvexe graue Kugel in einem gleichmäßig leuchtenden Himmel
    /// strahlt genau Albedo × Himmel zurück, egal wie oft das Licht abprallt.
    #[test]
    fn ofentest_kugel_im_gleichmaessigen_himmel() {
        let (p, t) = sphere(Vec3::ZERO, 0.5, 48);
        for albedo in [0.5f32, 0.9] {
            let scene = PtScene {
                meshes: vec![mesh(p.clone(), t.clone(), albedo, Material::Matte)],
                floor: None,
                lighting: Lighting {
                    sky_zenith: Vec3::ONE,
                    sky_horizon: Vec3::ONE,
                    sky_below: Vec3::ONE,
                    ..dark()
                },
            };
            let cam = OrbitCamera {
                target: Vec3::ZERO,
                distance: 3.0,
                pitch: 0.0,
                ..OrbitCamera::default()
            };
            let s = PtSettings {
                min_samples: 256,
                max_samples: 256,
                ..PtSettings::default()
            };
            let img = render(&scene, &cam, [48, 48], &s);
            let c = center_mean(&img, 6);
            assert!((c.x - albedo).abs() < 0.02, "Albedo {albedo}: {c}");
        }
    }

    /// Eine weiße Fläche unter der Lichtquelle allein: L = ρ · E · cos θ / π.
    #[test]
    fn lambertflaeche_unter_licht_folgt_dem_kosinus() {
        let (p, t) = quad(0.0, 5.0);
        for deg in [0f32, 60.0] {
            let th = deg.to_radians();
            let scene = PtScene {
                meshes: vec![mesh(p.clone(), t.clone(), 0.8, Material::Matte)],
                floor: None,
                lighting: Lighting {
                    sun_dir: Vec3::new(th.sin(), th.cos(), 0.0),
                    sun_irradiance: Vec3::splat(3.0),
                    sun_radius: 0.5f32.to_radians(),
                    ..dark()
                },
            };
            let cam = OrbitCamera {
                target: Vec3::ZERO,
                distance: 2.0,
                pitch: 1.2,
                ..OrbitCamera::default()
            };
            let s = PtSettings {
                min_samples: 16,
                max_samples: 16,
                ..PtSettings::default()
            };
            let img = render(&scene, &cam, [32, 32], &s);
            let c = center_mean(&img, 4);
            let want = 0.8 * 3.0 * th.cos() / std::f32::consts::PI;
            assert!(
                (c.x - want).abs() < 0.01 * want.max(0.1),
                "{deg}°: {c} statt {want}"
            );
        }
    }

    /// Eine Kugel über dem Boden wirft unter dem Licht einen Schatten: direkt darunter
    /// kommt nur Himmel an, daneben Himmel und Licht.
    #[test]
    fn kugel_wirft_schatten_auf_den_boden() {
        let (p, t) = sphere(Vec3::new(0.0, 0.6, 0.0), 0.3, 24);
        let scene = PtScene {
            meshes: vec![mesh(p, t, 0.5, Material::Matte)],
            floor: Some((0.0, Vec3::splat(0.5))),
            lighting: Lighting {
                sun_dir: Vec3::Y,
                sun_irradiance: Vec3::splat(3.0),
                sun_radius: 0.5f32.to_radians(),
                sky_zenith: Vec3::splat(0.2),
                sky_horizon: Vec3::splat(0.2),
                sky_below: Vec3::ZERO,
            },
        };
        let tracer = Tracer::new(&scene);
        let mut rng = Rng::new(1, 2, 3);
        let s = PtSettings::default();
        let probe = |x: f32, rng: &mut Rng| {
            let mut acc = Vec3::ZERO;
            for _ in 0..2000 {
                acc += tracer
                    .radiance(Vec3::new(x, 0.25, 0.0), Vec3::NEG_Y, &s, rng)
                    .0;
            }
            acc / 2000.0
        };
        let shadow = probe(0.0, &mut rng).x;
        let lit = probe(1.5, &mut rng).x;
        // im Licht mindestens ρ·E/π = 0,48 dazu
        assert!(lit - shadow > 0.4, "Schatten {shadow}, Licht {lit}");
        assert!(shadow > 0.02, "Himmel hellt den Schatten auf: {shadow}");
    }

    /// Bitgleich bei gleichem Startwert; feinere Rauschschwelle braucht mehr Abtastungen.
    #[test]
    fn wiederholbar_und_rauschschwelle_steuert_den_aufwand() {
        let (p, t) = sphere(Vec3::new(0.0, 0.5, 0.0), 0.4, 16);
        let scene = PtScene {
            meshes: vec![mesh(
                p,
                t,
                0.6,
                Material::Fabric {
                    sheen: 0.5,
                    roughness: 0.5,
                    gloss: 0.5,
                    gloss_roughness: 0.3,
                },
            )],
            floor: Some((0.0, Vec3::splat(0.6))),
            lighting: Lighting::studio(),
        };
        let cam = OrbitCamera {
            target: Vec3::new(0.0, 0.5, 0.0),
            distance: 2.0,
            ..OrbitCamera::default()
        };
        let coarse = PtSettings {
            noise_threshold: 0.1,
            ..PtSettings::default()
        };
        let fine = PtSettings {
            noise_threshold: 0.02,
            ..PtSettings::default()
        };
        let a = render(&scene, &cam, [24, 24], &coarse);
        let b = render(&scene, &cam, [24, 24], &coarse);
        assert_eq!(a.radiance, b.radiance);
        let c = render(&scene, &cam, [24, 24], &fine);
        assert!(
            c.mean_samples() > 2.0 * a.mean_samples(),
            "{} / {}",
            c.mean_samples(),
            a.mean_samples()
        );
        let px = a.to_rgba8(1.0);
        assert_eq!(px.dimensions(), (24, 24));
    }

    /// Samtglanz hellt flache Blickwinkel auf (Rand einer Stoffkugel heller als matt).
    #[test]
    fn samtglanz_hellt_den_rand_auf() {
        let n = Vec3::Y;
        let v = Vec3::new(0.99, 0.141, 0.0).normalize();
        let l = Vec3::new(-0.6, 0.8, 0.0);
        let grazing = charlie(n, v, l, 0.4);
        let head_on = charlie(n, Vec3::Y, l, 0.4);
        assert!(grazing > 1.5 * head_on, "{grazing} / {head_on}");
    }
}
