//! Zubehör als Dreiecksnetz, das auf dem Stoff sitzt.
//!
//! Jedes Stück (ein Stich, ein Knopf, ein Zahn des Reißverschlusses) hängt an
//! einer Stelle des Stoffnetzes: einem Dreieck mit baryzentrischen Gewichten.
//! Seine Punkte sind in einem örtlichen Rahmen angegeben (2D-x und 2D-y des
//! Schnittteils, dazu die Außennormale) und werden in jedem Bild aus den
//! aktuellen Stoffpositionen in den Raum gesetzt: auf der CPU mit
//! [`TrimMesh::evaluate`], in der Darstellung mit demselben Rechenweg im Shader.
//! So bleiben Knöpfe starr, liegen aber immer auf dem Stoff.

use crate::GarmentMesh;
use gs_model::geometry::P2;
use gs_model::trims::{ButtonStyle, Rgb, inward, side_polyline, stitches, topstitch_rows};
use gs_model::{Button, Buttonhole, HookLoop, Lacing, Piece, Piping, Project, Zipper};

/// Stelle im Stoffnetz: Dreieck, baryzentrische Gewichte und deren Ableitung
/// nach 2D-x und 2D-y (je mm). Σ gx·X ist die Richtung von 2D-x im Raum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub tri: [u32; 3],
    pub bary: [f32; 3],
    pub gx: [f32; 3],
    pub gy: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrimVertex {
    pub anchor: Anchor,
    /// Lage im örtlichen Rahmen (m): 2D-x, 2D-y, Außennormale
    pub offset: [f32; 3],
    /// Normale im örtlichen Rahmen
    pub normal: [f32; 3],
    /// sRGB, Alpha 0
    pub color: [u8; 4],
    /// glänzendes Metall
    pub metal: bool,
}

/// Alles Zubehör eines Projekts als ein Netz.
#[derive(Clone, Debug, Default)]
pub struct TrimMesh {
    pub vertices: Vec<TrimVertex>,
    pub indices: Vec<u32>,
}

/// Örtlicher Rahmen an einer Stelle: Ursprung, 2D-x, 2D-y, Außennormale.
pub fn frame_at(a: &Anchor, x: &[[f32; 4]]) -> ([f32; 3], [[f32; 3]; 3]) {
    let mut o = [0f32; 3];
    let mut tx = [0f32; 3];
    let mut ty = [0f32; 3];
    for k in 0..3 {
        let p = x[a.tri[k] as usize];
        for d in 0..3 {
            o[d] += a.bary[k] * p[d];
            tx[d] += a.gx[k] * p[d];
            ty[d] += a.gy[k] * p[d];
        }
    }
    let e1 = normalize(tx);
    let d = dot(ty, e1);
    let e2 = normalize([ty[0] - e1[0] * d, ty[1] - e1[1] * d, ty[2] - e1[2] * d]);
    let n = cross(e1, e2);
    (o, [e1, e2, n])
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = dot(v, v).sqrt();
    if l > 1e-12 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [1.0, 0.0, 0.0]
    }
}

impl TrimMesh {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Positionen und Normalen im Raum aus den Stoffpositionen (x, y, z, w).
    pub fn evaluate(&self, x: &[[f32; 4]]) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
        let mut pos = Vec::with_capacity(self.vertices.len());
        let mut nrm = Vec::with_capacity(self.vertices.len());
        for v in &self.vertices {
            let (o, f) = frame_at(&v.anchor, x);
            let mut p = o;
            let mut n = [0f32; 3];
            for k in 0..3 {
                for d in 0..3 {
                    p[d] += f[k][d] * v.offset[k];
                    n[d] += f[k][d] * v.normal[k];
                }
            }
            pos.push(p);
            nrm.push(normalize(n));
        }
        (pos, nrm)
    }
}

/// Sucht zu einer Stelle im Teil das Dreieck (Raster über die Dreiecke).
struct Locator<'a> {
    mesh: &'a GarmentMesh,
    tris: Vec<u32>,
    min: P2,
    cell: f64,
    nx: usize,
    ny: usize,
    cells: Vec<Vec<u32>>,
}

impl<'a> Locator<'a> {
    fn new(mesh: &'a GarmentMesh, piece_id: &str) -> Option<Self> {
        let info = mesh.piece(piece_id)?;
        let tris: Vec<u32> = (info.tri_start..info.tri_start + info.tri_count)
            .map(|t| t as u32)
            .collect();
        if tris.is_empty() {
            return None;
        }
        let r = &mesh.rest2d;
        let (mut min, mut max) = ([f64::MAX; 2], [f64::MIN; 2]);
        for v in info.vertex_start..info.vertex_start + info.vertex_count {
            for d in 0..2 {
                min[d] = min[d].min(r[v][d]);
                max[d] = max[d].max(r[v][d]);
            }
        }
        let area = (max[0] - min[0]).max(1.0) * (max[1] - min[1]).max(1.0);
        let cell = (area / tris.len() as f64).sqrt().max(1.0) * 2.0;
        let nx = (((max[0] - min[0]) / cell).ceil() as usize).max(1);
        let ny = (((max[1] - min[1]) / cell).ceil() as usize).max(1);
        let mut cells = vec![Vec::new(); nx * ny];
        let clampi = |v: f64, n: usize| (v.floor().max(0.0) as usize).min(n - 1);
        for &t in &tris {
            let tri = mesh.triangles[t as usize];
            let ps = tri.map(|i| r[i as usize]);
            let lo = [
                ps.iter().map(|p| p[0]).fold(f64::MAX, f64::min),
                ps.iter().map(|p| p[1]).fold(f64::MAX, f64::min),
            ];
            let hi = [
                ps.iter().map(|p| p[0]).fold(f64::MIN, f64::max),
                ps.iter().map(|p| p[1]).fold(f64::MIN, f64::max),
            ];
            for cy in clampi((lo[1] - min[1]) / cell, ny)..=clampi((hi[1] - min[1]) / cell, ny) {
                for cx in clampi((lo[0] - min[0]) / cell, nx)..=clampi((hi[0] - min[0]) / cell, nx)
                {
                    cells[cy * nx + cx].push(t);
                }
            }
        }
        Some(Self {
            mesh,
            tris,
            min,
            cell,
            nx,
            ny,
            cells,
        })
    }

    /// Baryzentrische Koordinaten und ihr Gradient für Dreieck `t`.
    fn anchor_in(&self, t: u32, p: P2) -> (Anchor, f64) {
        let tri = self.mesh.triangles[t as usize];
        let [a, b, c] = tri.map(|i| self.mesh.rest2d[i as usize]);
        let (m00, m01, m10, m11) = (b[0] - a[0], c[0] - a[0], b[1] - a[1], c[1] - a[1]);
        let det = m00 * m11 - m01 * m10;
        let det = if det.abs() < 1e-12 { 1e-12 } else { det };
        // Inverse von [[m00, m01], [m10, m11]] (Spalten: b-a, c-a)
        let (i00, i01, i10, i11) = (m11 / det, -m01 / det, -m10 / det, m00 / det);
        let d = [p[0] - a[0], p[1] - a[1]];
        let l1 = i00 * d[0] + i01 * d[1];
        let l2 = i10 * d[0] + i11 * d[1];
        let bary = [1.0 - l1 - l2, l1, l2];
        // wie weit außerhalb (0 = im Dreieck)
        let outside = bary.iter().map(|w| (-w).max(0.0)).sum::<f64>();
        let anchor = Anchor {
            tri,
            bary: bary.map(|w| w as f32),
            gx: [-(i00 + i10) as f32, i00 as f32, i10 as f32],
            gy: [-(i01 + i11) as f32, i01 as f32, i11 as f32],
        };
        (anchor, outside)
    }

    fn locate(&self, p: P2) -> Anchor {
        let cx = ((p[0] - self.min[0]) / self.cell).floor() as i64;
        let cy = ((p[1] - self.min[1]) / self.cell).floor() as i64;
        let mut best: Option<(Anchor, f64)> = None;
        let consider = |best: &mut Option<(Anchor, f64)>, t: u32| {
            let (a, out) = self.anchor_in(t, p);
            if best.as_ref().is_none_or(|b| out < b.1) {
                *best = Some((a, out));
            }
        };
        for ring in 0..2i64 {
            for y in cy - ring..=cy + ring {
                for x in cx - ring..=cx + ring {
                    if x < 0 || y < 0 || x >= self.nx as i64 || y >= self.ny as i64 {
                        continue;
                    }
                    for &t in &self.cells[y as usize * self.nx + x as usize] {
                        consider(&mut best, t);
                    }
                }
            }
            if best.as_ref().is_some_and(|b| b.1 < 1e-9) {
                break;
            }
        }
        if best.as_ref().is_none_or(|b| b.1 > 0.5) {
            for &t in &self.tris {
                consider(&mut best, t);
            }
        }
        best.unwrap().0
    }
}

struct Locators<'a>(Vec<(String, Locator<'a>)>);

impl Locators<'_> {
    fn get(&self, id: &str) -> Option<&Locator<'_>> {
        self.0.iter().find(|(k, _)| k == id).map(|(_, l)| l)
    }
}

/// Schreibt Punkte und Dreiecke für ein Stück, das an `anchor` hängt.
struct Builder<'m> {
    out: &'m mut TrimMesh,
    anchor: Anchor,
    color: [u8; 4],
    metal: bool,
}

impl Builder<'_> {
    /// Punkt in mm im örtlichen Rahmen (2D-x, 2D-y, Höhe).
    fn vertex(&mut self, p: [f64; 3], n: [f64; 3]) -> u32 {
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
        self.out.vertices.push(TrimVertex {
            anchor: self.anchor,
            offset: p.map(|v| (v / 1000.0) as f32),
            normal: n.map(|v| (v / l) as f32),
            color: self.color,
            metal: self.metal,
        });
        (self.out.vertices.len() - 1) as u32
    }
    fn tri(&mut self, a: u32, b: u32, c: u32) {
        self.out.indices.extend([a, b, c]);
    }
    fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.tri(a, b, c);
        self.tri(a, c, d);
    }

    /// Quader um `c` (mm, örtlich), Länge entlang `dir`, Breite quer, von Höhe z0 bis z1.
    fn block(&mut self, c: P2, dir: P2, len: f64, wid: f64, z0: f64, z1: f64) {
        let side = [-dir[1], dir[0]];
        let p = |s: f64, t: f64, z: f64| {
            [
                c[0] + dir[0] * s * len / 2.0 + side[0] * t * wid / 2.0,
                c[1] + dir[1] * s * len / 2.0 + side[1] * t * wid / 2.0,
                z,
            ]
        };
        // oben
        let up = [0.0, 0.0, 1.0];
        let q = [
            self.vertex(p(-1.0, -1.0, z1), up),
            self.vertex(p(1.0, -1.0, z1), up),
            self.vertex(p(1.0, 1.0, z1), up),
            self.vertex(p(-1.0, 1.0, z1), up),
        ];
        self.quad(q[0], q[1], q[2], q[3]);
        // unten (sichtbar, wenn der Block auf der Innenseite sitzt)
        let down = [0.0, 0.0, -1.0];
        let u = [
            self.vertex(p(-1.0, -1.0, z0), down),
            self.vertex(p(1.0, -1.0, z0), down),
            self.vertex(p(1.0, 1.0, z0), down),
            self.vertex(p(-1.0, 1.0, z0), down),
        ];
        self.quad(u[0], u[3], u[2], u[1]);
        // vier Seiten
        for (s0, t0, s1, t1, n) in [
            (-1.0, -1.0, 1.0, -1.0, [-side[0], -side[1], 0.0]),
            (1.0, -1.0, 1.0, 1.0, [dir[0], dir[1], 0.0]),
            (1.0, 1.0, -1.0, 1.0, [side[0], side[1], 0.0]),
            (-1.0, 1.0, -1.0, -1.0, [-dir[0], -dir[1], 0.0]),
        ] {
            let a = self.vertex(p(s0, t0, z0), n);
            let b = self.vertex(p(s1, t1, z0), n);
            let c2 = self.vertex(p(s1, t1, z1), n);
            let d = self.vertex(p(s0, t0, z1), n);
            self.quad(a, b, c2, d);
        }
    }

    /// Fadenstück von `a` nach `b` (mm, örtlich): halbrunder Querschnitt,
    /// Enden spitz zulaufend.
    fn thread(&mut self, a: P2, b: P2, wid: f64, h: f64, z0: f64) {
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]).max(1e-6);
        let dir = [d[0] / len, d[1] / len];
        let side = [-dir[1], dir[0]];
        const SEG: usize = 5;
        let rings = [(0.0, 0.3), (0.18, 1.0), (0.82, 1.0), (1.0, 0.3)];
        let mut idx = Vec::new();
        for (k, &(s, scale)) in rings.iter().enumerate() {
            let mut ring = Vec::new();
            for j in 0..SEG {
                let th = std::f64::consts::PI * j as f64 / (SEG - 1) as f64;
                let (sn, cs) = th.sin_cos();
                let off = [
                    side[0] * cs * wid / 2.0 * scale,
                    side[1] * cs * wid / 2.0 * scale,
                ];
                let pos = [
                    a[0] + d[0] * s + off[0],
                    a[1] + d[1] * s + off[1],
                    z0 + sn * h * scale,
                ];
                let along = match k {
                    0 => -0.6,
                    3 => 0.6,
                    _ => 0.0,
                };
                let n = [
                    side[0] * cs + dir[0] * along,
                    side[1] * cs + dir[1] * along,
                    sn.max(0.15),
                ];
                ring.push(self.vertex(pos, n));
            }
            idx.push(ring);
        }
        for k in 0..rings.len() - 1 {
            for j in 0..SEG - 1 {
                let (r0, r1) = (&idx[k], &idx[k + 1]);
                let (a0, a1, b0, b1) = (r0[j], r0[j + 1], r1[j], r1[j + 1]);
                self.quad(a0, b0, b1, a1);
            }
        }
    }

    /// Drehkörper um `c` aus einem Profil (Radius, Höhe), von innen nach außen.
    fn revolve(&mut self, c: P2, profile: &[(f64, f64)], segs: usize) {
        let m = profile.len();
        // Profilnormalen aus den Nachbarpunkten
        let normals: Vec<(f64, f64)> = (0..m)
            .map(|i| {
                let (p0, p1) = (profile[i.saturating_sub(1)], profile[(i + 1).min(m - 1)]);
                let (dr, dz) = (p1.0 - p0.0, p1.1 - p0.1);
                // nach außen/oben für ein Profil, das außen herum nach unten läuft
                let (nr, nz) = (-dz, dr);
                let l = nr.hypot(nz).max(1e-12);
                (nr / l, nz / l)
            })
            .collect();
        let mut rings: Vec<Vec<u32>> = Vec::new();
        for (i, &(r, z)) in profile.iter().enumerate() {
            let (nr, nz) = normals[i];
            let ring: Vec<u32> = (0..segs)
                .map(|j| {
                    let a = std::f64::consts::TAU * j as f64 / segs as f64;
                    let (s, co) = a.sin_cos();
                    self.vertex([c[0] + r * co, c[1] + r * s, z], [nr * co, nr * s, nz])
                })
                .collect();
            rings.push(ring);
        }
        for i in 0..m - 1 {
            for j in 0..segs {
                let k = (j + 1) % segs;
                let (a, b, cc, d) = (rings[i][j], rings[i][k], rings[i + 1][k], rings[i + 1][j]);
                self.quad(a, d, cc, b);
            }
        }
    }

    /// Flache Scheibe in Höhe `z` nach oben.
    fn disc(&mut self, c: P2, r: f64, z: f64, segs: usize) {
        let mid = self.vertex([c[0], c[1], z], [0.0, 0.0, 1.0]);
        let ring: Vec<u32> = (0..segs)
            .map(|j| {
                let a = std::f64::consts::TAU * j as f64 / segs as f64;
                self.vertex([c[0] + r * a.cos(), c[1] + r * a.sin(), z], [0.0, 0.0, 1.0])
            })
            .collect();
        for j in 0..segs {
            self.tri(mid, ring[j], ring[(j + 1) % segs]);
        }
    }
}

fn rgba(c: Rgb) -> [u8; 4] {
    [c[0], c[1], c[2], 0]
}

fn shade(c: Rgb, f: f64) -> Rgb {
    c.map(|v| (v as f64 * f).round().clamp(0.0, 255.0) as u8)
}

/// Abstand über der Stoffoberfläche, damit nichts flimmert (mm).
const LIFT: f64 = 0.25;

fn add_topstitches(out: &mut TrimMesh, project: &Project, locs: &Locators) {
    for t in &project.trims.topstitches {
        let (Some(piece), Some(l)) = (project.piece(&t.side.piece_id), locs.get(&t.side.piece_id))
        else {
            continue;
        };
        for row in topstitch_rows(piece, t) {
            for [a, b] in stitches(&row, t.stitch_length) {
                let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                let mut bld = Builder {
                    out,
                    anchor: l.locate(m),
                    color: rgba(t.color),
                    metal: false,
                };
                let rel = |p: P2| [p[0] - m[0], p[1] - m[1]];
                bld.thread(rel(a), rel(b), t.thread, t.thread * 0.45, LIFT);
            }
        }
    }
}

/// Profil eines Knopfs (Radius, Höhe in mm), außen herum nach unten.
fn button_profile(b: &Button) -> Vec<(f64, f64)> {
    let (r, t) = (b.diameter / 2.0, b.thickness);
    match b.style {
        ButtonStyle::FourHole | ButtonStyle::TwoHole => vec![
            (0.0, 0.72 * t),
            (0.45 * r, 0.74 * t),
            (0.68 * r, 0.86 * t),
            (0.8 * r, 1.0 * t),
            (0.92 * r, 0.95 * t),
            (0.99 * r, 0.7 * t),
            (1.0 * r, 0.45 * t),
            (0.96 * r, 0.12 * t),
            (0.85 * r, 0.0),
        ],
        ButtonStyle::Shank => vec![
            (0.0, t),
            (0.35 * r, 0.96 * t),
            (0.65 * r, 0.84 * t),
            (0.88 * r, 0.6 * t),
            (0.99 * r, 0.3 * t),
            (0.95 * r, 0.06 * t),
            (0.8 * r, 0.0),
        ],
        ButtonStyle::Snap => vec![
            (0.0, t),
            (0.3 * r, 0.98 * t),
            (0.6 * r, 0.9 * t),
            (0.72 * r, 0.78 * t),
            (0.78 * r, 0.82 * t),
            (0.9 * r, 0.8 * t),
            (0.99 * r, 0.55 * t),
            (1.0 * r, 0.25 * t),
            (0.9 * r, 0.0),
        ],
    }
}

fn add_button(out: &mut TrimMesh, b: &Button, anchor: Anchor, base: f64) {
    let mut bld = Builder {
        out,
        anchor,
        color: rgba(b.color),
        metal: b.style.is_metal(),
    };
    let prof: Vec<(f64, f64)> = button_profile(b)
        .into_iter()
        .map(|(r, z)| (r, z + base))
        .collect();
    bld.revolve([0.0, 0.0], &prof, 28);
    let r = b.diameter / 2.0;
    let holes: &[P2] = match b.style {
        ButtonStyle::FourHole => &[[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]],
        ButtonStyle::TwoHole => &[[-1.0, 0.0], [1.0, 0.0]],
        _ => &[],
    };
    if holes.is_empty() {
        return;
    }
    let off = if holes.len() == 4 { 0.2 * r } else { 0.26 * r };
    let z = 0.74 * b.thickness + base + 0.04;
    let dark = rgba(shade(b.color, 0.35));
    let thread = rgba(shade(b.color, 0.75));
    let pts: Vec<P2> = holes.iter().map(|h| [h[0] * off, h[1] * off]).collect();
    bld.color = dark;
    bld.metal = false;
    for p in &pts {
        bld.disc(*p, 0.09 * b.diameter, z, 10);
    }
    // Faden über Kreuz (vier Löcher) oder quer (zwei Löcher)
    bld.color = thread;
    let pairs: &[(usize, usize)] = if pts.len() == 4 {
        &[(0, 2), (1, 3)]
    } else {
        &[(0, 1)]
    };
    for &(i, j) in pairs {
        bld.thread(pts[i], pts[j], 0.55, 0.35, z);
    }
}

fn add_buttonhole(out: &mut TrimMesh, h: &Buttonhole, anchor: Anchor) {
    let a = h.angle.to_radians();
    let dir = [a.cos(), a.sin()];
    let side = [-dir[1], dir[0]];
    let mut bld = Builder {
        out,
        anchor,
        color: rgba(shade(h.color, 0.15).map(|v| v.max(18))),
        metal: false,
    };
    let len = h.length;
    // Schlitz
    bld.block([0.0, 0.0], dir, len - 2.0, 0.6, LIFT - 0.1, LIFT + 0.05);
    // Raupen links und rechts
    bld.color = rgba(h.color);
    for s in [-1.0, 1.0] {
        let c = [side[0] * s * 1.15, side[1] * s * 1.15];
        bld.block(c, dir, len - 2.0, 1.5, LIFT, LIFT + 0.6);
    }
    // Riegel an den Enden
    for s in [-1.0, 1.0] {
        let c = [
            dir[0] * s * (len / 2.0 - 0.6),
            dir[1] * s * (len / 2.0 - 0.6),
        ];
        bld.block(c, dir, 1.3, 4.2, LIFT, LIFT + 0.75);
    }
}

/// Punkt und Richtungen eines Kantenabschnitts bei Anteil `t` (0..1 entlang
/// der Seite): Lage, Laufrichtung, Richtung nach außen (weg vom Teil).
fn side_frame(poly: &[P2], reversed: bool, t: f64) -> (P2, P2, P2) {
    let len: f64 = poly
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    let target = t.clamp(0.0, 1.0) * len;
    let mut acc = 0.0;
    for (k, w) in poly.windows(2).enumerate() {
        let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        if acc + l >= target || k == poly.len() - 2 {
            let f = if l > 0.0 {
                ((target - acc) / l).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let p = [
                w[0][0] + (w[1][0] - w[0][0]) * f,
                w[0][1] + (w[1][1] - w[0][1]) * f,
            ];
            let d = [
                (w[1][0] - w[0][0]) / l.max(1e-12),
                (w[1][1] - w[0][1]) / l.max(1e-12),
            ];
            let n = inward(poly, k, reversed);
            return (p, d, [-n[0], -n[1]]);
        }
        acc += l;
    }
    (poly[0], [1.0, 0.0], [0.0, -1.0])
}

/// Paspel: runde Kordel, die zu gut einem Drittel ihres Durchmessers über die
/// Kante hinausschaut, als Rohrstücke je ~3 mm, jedes am Stoff darunter verankert.
fn add_piping(out: &mut TrimMesh, project: &Project, x: &Piping, locs: &Locators) {
    let (Some(pc), Some(l)) = (project.piece(&x.side.piece_id), locs.get(&x.side.piece_id)) else {
        return;
    };
    let poly = side_polyline(pc, &x.side, 1.0);
    if poly.len() < 2 {
        return;
    }
    let rev = x.side.from > x.side.to;
    let len: f64 = poly
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    let r = x.diameter.clamp(1.0, 15.0) / 2.0;
    let n = ((len / 3.0).ceil() as usize).max(1);
    const SIDES: usize = 10;
    let color = rgba(x.color);
    for k in 0..n {
        let (t0, t1) = (k as f64 / n as f64, (k + 1) as f64 / n as f64);
        let (p0, _, o0) = side_frame(&poly, rev, t0);
        let (p1, _, o1) = side_frame(&poly, rev, t1);
        let m = [(p0[0] + p1[0]) / 2.0, (p0[1] + p1[1]) / 2.0];
        let mut bld = Builder {
            out,
            anchor: l.locate(m),
            color,
            metal: false,
        };
        // Mittelpunkte der Ringe: um 0,7 r nach außen versetzt
        let ring = |bld: &mut Builder, p: P2, o: P2| -> Vec<u32> {
            let c = [p[0] - m[0] + o[0] * 0.7 * r, p[1] - m[1] + o[1] * 0.7 * r];
            (0..SIDES)
                .map(|j| {
                    let th = std::f64::consts::TAU * j as f64 / SIDES as f64;
                    let (s, co) = th.sin_cos();
                    let nrm = [o[0] * co, o[1] * co, s];
                    bld.vertex([c[0] + nrm[0] * r, c[1] + nrm[1] * r, nrm[2] * r], nrm)
                })
                .collect()
        };
        let a = ring(&mut bld, p0, o0);
        let b = ring(&mut bld, p1, o1);
        for j in 0..SIDES {
            let jn = (j + 1) % SIDES;
            bld.quad(a[j], a[jn], b[jn], b[j]);
        }
        // Abschluss: Enden mit einer Kappe schließen
        let ends: Vec<(&Vec<u32>, P2, P2, bool)> =
            [(k == 0, &a, p0, o0, true), (k == n - 1, &b, p1, o1, false)]
                .into_iter()
                .filter(|e| e.0 && x.caps)
                .map(|e| (e.1, e.2, e.3, e.4))
                .collect();
        for (ringv, p, o, start) in ends {
            let d = [p1[0] - p0[0], p1[1] - p0[1]];
            let dl = d[0].hypot(d[1]).max(1e-9);
            let dir = if start {
                [-d[0] / dl, -d[1] / dl]
            } else {
                [d[0] / dl, d[1] / dl]
            };
            let c = [p[0] - m[0] + o[0] * 0.7 * r, p[1] - m[1] + o[1] * 0.7 * r];
            let tip = bld.vertex(
                [c[0] + dir[0] * r * 0.5, c[1] + dir[1] * r * 0.5, 0.0],
                [dir[0], dir[1], 0.0],
            );
            for j in 0..SIDES {
                let jn = (j + 1) % SIDES;
                if start {
                    bld.tri(ringv[jn], ringv[j], tip);
                } else {
                    bld.tri(ringv[j], ringv[jn], tip);
                }
            }
        }
    }
}

/// Stoffdicke an den Kanten: Ein Flächennetz hat keine Dicke, offene Kanten
/// sähen messerscharf aus und Nähte unsichtbar. Offene Kanten bekommen deshalb
/// einen runden Rand wie ein umgeschlagener Saum (Durchmesser zwei Stofflagen,
/// bei doppelt gelegtem Stoff wie Bündchen eine Bruchkante), Nähte einen
/// flachen Wulst, wie ihn die Nahtzugabe darunter aufwirft. Ausgefranste Teile
/// behalten ihre offene Schnittkante.
fn add_edge_rims(out: &mut TrimMesh, project: &Project, locs: &Locators) {
    const SIDES: usize = 8;
    const STEP: f64 = 4.0;
    for pc in &project.pieces {
        let Some(l) = locs.get(&pc.id) else {
            continue;
        };
        if pc
            .distresses
            .iter()
            .any(|d| d.kind == gs_model::distress::DistressKind::Fray)
        {
            continue;
        }
        let fabric = project.fabric(&pc.fabric_id);
        let t = fabric.map(|f| f.thickness).unwrap_or(1.0).clamp(0.3, 8.0);
        let doubled = pc.fabric_id.ends_with("doppelt");
        let base = project.design.color_of(&pc.id).unwrap_or([200, 200, 200]);
        for e in 0..pc.outline.len() {
            // Den Wulst trägt die kürzere Seite der Naht: die längere wird
            // eingehalten und kräuselt sich, ein Wulst darauf säße unruhig.
            let mut sewn = false;
            let mut first = false;
            for sm in &project.seams {
                let in_a = sm.a.iter().any(|x| x.piece_id == pc.id && x.edge == e);
                let in_b = sm.b.iter().any(|x| x.piece_id == pc.id && x.edge == e);
                if !(in_a || in_b) {
                    continue;
                }
                sewn = true;
                let len = |sides: &[gs_model::SeamSide]| -> f64 {
                    sides
                        .iter()
                        .filter_map(|x| {
                            let o = &project.piece(&x.piece_id)?.outline;
                            (x.edge < o.len()).then(|| {
                                gs_model::geometry::edge_length(o, x.edge) * (x.to - x.from).abs()
                            })
                        })
                        .sum()
                };
                let (la, lb) = (len(&sm.a), len(&sm.b));
                let a_owns = la <= lb * 1.02;
                // bei einer Naht des Teils mit sich selbst zählt nur eine Seite
                first |= if a_owns { in_a } else { in_b && !in_a };
            }
            if sewn && !first {
                continue;
            }
            // Die Stoffdicke im Projekt ist zugleich Kollisionsabstand und eher
            // reichlich; die sichtbaren Ränder sind deshalb begrenzt.
            let (r, inset, z, color) = if sewn {
                let r = (0.25 * t).clamp(0.4, 1.2);
                (r, 0.0, -0.5 * r, shade(base, 0.9))
            } else if doubled {
                let r = (0.35 * t).clamp(0.6, 2.2);
                (r, r, 0.0, base)
            } else {
                let r = (0.6 * t).clamp(0.6, 1.8);
                (r, r, 0.0, base)
            };
            let poly = side_polyline(pc, &gs_model::SeamSide::whole(&pc.id, e), 1.0);
            if poly.len() < 2 {
                continue;
            }
            let len: f64 = poly
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum();
            let n = ((len / STEP).ceil() as usize).max(1);
            for k in 0..n {
                let (t0, t1) = (k as f64 / n as f64, (k + 1) as f64 / n as f64);
                let (p0, _, o0) = side_frame(&poly, false, t0);
                let (p1, _, o1) = side_frame(&poly, false, t1);
                let m = [(p0[0] + p1[0]) / 2.0, (p0[1] + p1[1]) / 2.0];
                let mut bld = Builder {
                    out,
                    anchor: l.locate(m),
                    color: rgba(color),
                    metal: false,
                };
                let ring = |bld: &mut Builder, p: P2, o: P2| -> Vec<u32> {
                    let c = [p[0] - m[0] - o[0] * inset, p[1] - m[1] - o[1] * inset];
                    (0..SIDES)
                        .map(|j| {
                            let th = std::f64::consts::TAU * j as f64 / SIDES as f64;
                            let (sn, co) = th.sin_cos();
                            let nrm = [o[0] * co, o[1] * co, sn];
                            bld.vertex([c[0] + nrm[0] * r, c[1] + nrm[1] * r, z + nrm[2] * r], nrm)
                        })
                        .collect()
                };
                let a = ring(&mut bld, p0, o0);
                let b = ring(&mut bld, p1, o1);
                for j in 0..SIDES {
                    let jn = (j + 1) % SIDES;
                    bld.quad(a[j], a[jn], b[jn], b[j]);
                }
            }
        }
    }
}

/// Richtung (2D, Einheitsvektor) von `p` zum nächsten Punkt der Kontur.
fn toward_outline(pc: &Piece, p: P2) -> P2 {
    let poly = gs_model::geometry::outline_polygon(&pc.outline, 8);
    let mut best = (f64::INFINITY, [1.0, 0.0]);
    for k in 0..poly.len() {
        let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let l2 = (d[0] * d[0] + d[1] * d[1]).max(1e-12);
        let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0);
        let q = [a[0] + d[0] * t - p[0], a[1] + d[1] * t - p[1]];
        let dist = q[0].hypot(q[1]);
        if dist < best.0 && dist > 1e-9 {
            best = (dist, [q[0] / dist, q[1] / dist]);
        }
    }
    best.1
}

/// Schnürung: Ösen als Metallringe, die Schnur als Rohr von Öse zu Öse. Jedes
/// Rohrende hängt an seiner eigenen Öse, so folgt die Schnur beiden Teilen.
fn add_lacing(out: &mut TrimMesh, project: &Project, l: &Lacing, locs: &Locators) {
    let cord = l.cord.clamp(1.0, 12.0);
    let (ri, ro) = (cord * 0.6, cord * 0.6 + 2.0);
    let top = LIFT + 1.0;
    let mut anchors = Vec::new();
    for e in &l.eyelets {
        let (Some(pc), Some(loc)) = (project.piece(&e.piece_id), locs.get(&e.piece_id)) else {
            return;
        };
        let anchor = loc.locate(e.at);
        let mut bld = Builder {
            out,
            anchor,
            color: rgba(l.eyelet_color),
            metal: true,
        };
        bld.revolve(
            [0.0, 0.0],
            &[
                (ri, LIFT),
                (ri, top),
                (ri + 0.4 * (ro - ri), top + 0.25),
                (ro, top - 0.2),
                (ro, LIFT),
            ],
            16,
        );
        anchors.push((anchor, pc, e));
    }
    const SIDES: usize = 8;
    let r = cord / 2.0;
    let z = top + r * 0.6;
    for w in anchors.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        // Laufrichtung im jeweiligen Teil: auf demselben Teil zur anderen Öse,
        // sonst zur Kante hin (dort liegt die Gegenreihe)
        let (da, db) = if a.2.piece_id == b.2.piece_id {
            let d = [b.2.at[0] - a.2.at[0], b.2.at[1] - a.2.at[1]];
            let n = d[0].hypot(d[1]).max(1e-9);
            ([d[0] / n, d[1] / n], [d[0] / n, d[1] / n])
        } else {
            let da = toward_outline(a.1, a.2.at);
            let db = toward_outline(b.1, b.2.at);
            (da, [-db[0], -db[1]])
        };
        let mut bld = Builder {
            out,
            anchor: a.0,
            color: rgba(l.color),
            metal: false,
        };
        let ring = |bld: &mut Builder, d: P2| -> Vec<u32> {
            let side = [-d[1], d[0]];
            (0..SIDES)
                .map(|j| {
                    let th = std::f64::consts::TAU * j as f64 / SIDES as f64;
                    let (s, co) = th.sin_cos();
                    let n = [side[0] * co, side[1] * co, s];
                    bld.vertex([n[0] * r, n[1] * r, z + n[2] * r], n)
                })
                .collect()
        };
        let ra = ring(&mut bld, da);
        bld.anchor = b.0;
        let rb = ring(&mut bld, db);
        for j in 0..SIDES {
            let jn = (j + 1) % SIDES;
            bld.quad(ra[j], ra[jn], rb[jn], rb[j]);
        }
    }
}

/// Klettbänder als flache Streifen auf dem Stoff (Haken dunkel innen, Flausch
/// heller außen).
fn add_hook_loop(out: &mut TrimMesh, h: &HookLoop, locs: &Locators) {
    let w = h.width.clamp(10.0, 100.0);
    for (k, (pid, a, b)) in h.strips().into_iter().enumerate() {
        let Some(l) = locs.get(pid) else { continue };
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]);
        if len < 1.0 {
            continue;
        }
        let dir = [d[0] / len, d[1] / len];
        let color = if k == 0 { h.color } else { shade(h.color, 1.6) };
        // in Stücken von ~10 mm, damit das Band der Stoffkrümmung folgt
        let n = ((len / 10.0).ceil() as usize).max(1);
        for s in 0..n {
            let c = [
                a[0] + d[0] * (s as f64 + 0.5) / n as f64,
                a[1] + d[1] * (s as f64 + 0.5) / n as f64,
            ];
            let mut bld = Builder {
                out,
                anchor: l.locate(c),
                color: rgba(color),
                metal: false,
            };
            // Haken auf der Innenseite des oberen Teils, Flausch außen auf dem unteren
            if k == 0 {
                bld.block([0.0, 0.0], dir, len / n as f64, w, -LIFT - 1.2, -LIFT);
            } else {
                bld.block([0.0, 0.0], dir, len / n as f64, w, LIFT, LIFT + 1.2);
            }
        }
    }
}

fn add_zipper(out: &mut TrimMesh, project: &Project, z: &Zipper, locs: &Locators) {
    let sides: Vec<(&Piece, &Locator, Vec<P2>, bool)> = z
        .sides()
        .iter()
        .enumerate()
        .filter_map(|(k, s)| {
            let pc = project.piece(&s.piece_id)?;
            let l = locs.get(&s.piece_id)?;
            let mut poly = side_polyline(pc, s, 1.0);
            let mut rev = s.from > s.to;
            // gegenläufig: Seite b von ihrem Ende her lesen, damit t auf beiden Seiten gleich ist
            if k == 1 && z.direction == gs_model::SeamDirection::Opposite {
                poly.reverse();
                rev = !rev;
            }
            (poly.len() >= 2).then_some((pc, l, poly, rev))
        })
        .collect();
    if sides.len() != 2 {
        return;
    }
    let w = z.width;
    let pitch = (0.62 * w).max(1.5);
    let teeth = rgba(z.teeth_color);
    let tape = rgba(z.tape_color);
    let lens: Vec<f64> = sides
        .iter()
        .map(|s| {
            s.2.windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum()
        })
        .collect();
    let len = lens[0].min(lens[1]).max(1.0);
    let n = (len / pitch).floor().max(1.0) as usize;
    let closed = z.closed.clamp(0.0, 1.0);
    for (k, (_, l, poly, rev)) in sides.iter().enumerate() {
        let phase = if k == 0 { 0.25 } else { 0.75 };
        let mut bld = Builder {
            out,
            anchor: l.locate(poly[0]),
            color: teeth,
            metal: z.metal,
        };
        for i in 0..n {
            let t = (i as f64 + phase) / n as f64;
            let (p, d, o) = side_frame(poly, *rev, t);
            // geschlossen: über die Mitte verzahnt; offen: halbe Kette am eigenen Rand
            let (c, across) = if t <= closed {
                (0.0, w)
            } else {
                (w * 0.28, w * 0.56)
            };
            let at = [p[0] + o[0] * c, p[1] + o[1] * c];
            bld.anchor = l.locate(p);
            bld.color = teeth;
            bld.metal = z.metal;
            let rel = [at[0] - p[0], at[1] - p[1]];
            bld.block(rel, o, across, pitch * 0.48, LIFT + 0.2, LIFT + 1.4);
            // Band unter den Zähnen, nach innen
            let tp = [-o[0] * w * 0.45, -o[1] * w * 0.45];
            bld.color = tape;
            bld.metal = false;
            bld.block(tp, d, len / n as f64 * 1.02, w * 0.9, LIFT, LIFT + 0.3);
        }
    }
    // Schieber mit Zuglasche an der Grenze zwischen offen und geschlossen
    let (_, l, poly, rev) = &sides[0];
    let (p, d, o) = side_frame(poly, *rev, closed);
    let mut bld = Builder {
        out,
        anchor: l.locate(p),
        color: rgba(shade(z.teeth_color, 0.95)),
        metal: true,
    };
    // Schieber sitzt mittig über der Kette (auf der Seite a um eine halbe Breite außen)
    let c = if closed >= 1.0 - 1e-6 {
        [0.0, 0.0]
    } else {
        [o[0] * w * 0.2, o[1] * w * 0.2]
    };
    let back = [c[0] - d[0] * w * 0.9, c[1] - d[1] * w * 0.9];
    bld.block(back, d, w * 2.6, w * 1.5, LIFT + 0.5, LIFT + 3.0);
    // Lasche hängt in Richtung des geschlossenen Teils
    let tab = [back[0] - d[0] * w * 2.4, back[1] - d[1] * w * 2.4];
    bld.block(tab, d, w * 3.2, w * 1.1, LIFT + 3.0, LIFT + 3.7);
}

/// Punkte einer Messstrecke auf dem Stoff im Raum (m), dicht abgetastet, damit
/// die Länge der Oberfläche folgt (wie ein Maßband auf dem Kleidungsstück).
pub fn measure_points_3d(
    project: &Project,
    mesh: &GarmentMesh,
    x: &[[f32; 4]],
    m: &gs_model::Measure,
) -> Vec<[f32; 3]> {
    let Some(loc) = Locator::new(mesh, &m.a.piece_id) else {
        return vec![];
    };
    let path = m.path(project, 5.0);
    let mut dense: Vec<P2> = Vec::new();
    for w in path.windows(2) {
        let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        let k = ((l / 5.0).ceil() as usize).max(1);
        for i in 0..k {
            let f = i as f64 / k as f64;
            dense.push([
                w[0][0] + (w[1][0] - w[0][0]) * f,
                w[0][1] + (w[1][1] - w[0][1]) * f,
            ]);
        }
    }
    dense.extend(path.last().copied());
    dense
        .iter()
        .map(|p| frame_at(&loc.locate(*p), x).0)
        .collect()
}

/// Länge einer Messstrecke auf dem drapierten Stoff (mm).
pub fn measure_length_3d(
    project: &Project,
    mesh: &GarmentMesh,
    x: &[[f32; 4]],
    m: &gs_model::Measure,
) -> Option<f64> {
    let pts = measure_points_3d(project, mesh, x, m);
    (pts.len() >= 2).then(|| {
        pts.windows(2)
            .map(|w| {
                let d = [w[1][0] - w[0][0], w[1][1] - w[0][1], w[1][2] - w[0][2]];
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() as f64 * 1000.0
            })
            .sum()
    })
}

/// Baut das Netz für alles Zubehör. `project` ist das simulierte Projekt
/// (gleiche Größe wie `mesh`).
pub fn build_trim_mesh(project: &Project, mesh: &GarmentMesh) -> TrimMesh {
    build(project, mesh, false)
}

/// Wie [`build_trim_mesh`], dazu die Stoffdicke an Kanten und Nähten (runde
/// Saumkanten, Nahtwülste) für die Darstellung. Für den Export ins Spiel bleibt
/// sie weg: sie ist nur ein Bild der Dicke und würde das Netz stark vergrößern.
pub fn build_display_trim_mesh(project: &Project, mesh: &GarmentMesh) -> TrimMesh {
    build(project, mesh, true)
}

fn build(project: &Project, mesh: &GarmentMesh, rims: bool) -> TrimMesh {
    let mut out = TrimMesh::default();
    if project.trims.is_empty() && !rims {
        return out;
    }
    let locs = Locators(
        mesh.pieces
            .iter()
            .filter_map(|p| Some((p.piece_id.clone(), Locator::new(mesh, &p.piece_id)?)))
            .collect(),
    );
    if rims {
        add_edge_rims(&mut out, project, &locs);
    }
    if project.trims.is_empty() {
        return out;
    }
    let loc = |id: &str| locs.get(id);
    add_topstitches(&mut out, project, &locs);
    for h in &project.trims.buttonholes {
        if let Some(l) = loc(&h.piece_id) {
            add_buttonhole(&mut out, h, l.locate(h.at));
        }
    }
    for b in &project.trims.buttons {
        // zugeknöpft: der Knopf sitzt auf dem Teil mit dem Knopfloch
        let hole = project
            .trims
            .buttonholes
            .iter()
            .find(|h| h.button.as_deref() == Some(b.id.as_str()));
        let place = match hole {
            Some(h) => loc(&h.piece_id).map(|l| (l.locate(h.at), LIFT + 0.9)),
            None => None,
        }
        .or_else(|| loc(&b.piece_id).map(|l| (l.locate(b.at), LIFT)));
        if let Some((a, base)) = place {
            add_button(&mut out, b, a, base);
        }
    }
    for z in &project.trims.zippers {
        add_zipper(&mut out, project, z, &locs);
    }
    for x in &project.trims.pipings {
        add_piping(&mut out, project, x, &locs);
    }
    for h in &project.trims.hook_loops {
        add_hook_loop(&mut out, h, &locs);
    }
    for l in &project.trims.lacings {
        add_lacing(&mut out, project, l, &locs);
    }
    out
}
