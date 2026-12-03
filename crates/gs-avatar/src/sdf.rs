//! Vorzeichenbehaftetes Abstandsfeld (SDF) eines Dreiecksnetzes auf einem
//! regelmäßigen Gitter. Positiv außen, negativ innen, Meter.
//!
//! Verfahren: exakte Abstände in einem schmalen Band um jedes Dreieck, dann
//! Flutfüllung von außen, um innen und außen zu unterscheiden. Mehrere sich
//! überschneidende geschlossene Teile (Rumpf, Arme, ...) sind erlaubt.

use glam::{DVec3, Vec3};

#[derive(Clone, Debug)]
pub struct Sdf {
    pub origin: [f32; 3],
    pub dims: [u32; 3],
    pub cell: f32,
    pub data: Vec<f32>,
    /// Zuschlag, um den die Fläche gegenüber dem Körper nach außen versetzt ist (m), siehe
    /// [`Sdf::inflated`]; der echte Körper liegt bei `value(p) == -skin`.
    pub skin: f32,
}

fn closest_on_triangle(p: DVec3, a: DVec3, b: DVec3, c: DVec3) -> DVec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return b + (c - b) * ((d4 - d3) / (d4 - d3 + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

/// Lage und Auflösung eines Abstandsfeldes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SdfGrid {
    pub origin: [f32; 3],
    pub dims: [u32; 3],
    pub cell: f32,
}

impl SdfGrid {
    /// Gitter um alle Punkte aller `shapes` mit `margin` Rand.
    pub fn around(shapes: &[&[Vec3]], cell: f32, margin: f32) -> SdfGrid {
        let (mut min, mut max) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for p in shapes.iter().flat_map(|s| s.iter()) {
            min = min.min(*p);
            max = max.max(*p);
        }
        // Ursprung auf ein festes Raster (Vielfache von `cell`), damit Felder verschiedener
        // Größe an gemeinsamen Gitterpunkten dieselben Werte haben.
        let origin = ((min - Vec3::splat(margin)) / cell).floor() * cell;
        let size = max + Vec3::splat(margin) - origin;
        SdfGrid {
            origin: origin.into(),
            dims: [
                (size.x / cell).ceil() as u32 + 1,
                (size.y / cell).ceil() as u32 + 1,
                (size.z / cell).ceil() as u32 + 1,
            ],
            cell,
        }
    }
}

/// Backt das Abstandsfeld; `cell` Zellgröße, `margin` Rand um die Figur, `band` Zellen exakter Abstand.
pub fn bake_sdf(positions: &[Vec3], indices: &[u32], cell: f32, margin: f32, band: f32) -> Sdf {
    bake_sdf_on(
        &SdfGrid::around(&[positions], cell, margin),
        positions,
        indices,
        band,
    )
}

/// Backt das Abstandsfeld auf ein vorgegebenes Gitter (etwa ein gemeinsames für mehrere
/// Zwischenformen einer Figur, damit der Solver nur die Werte tauschen muss).
pub fn bake_sdf_on(grid: &SdfGrid, positions: &[Vec3], indices: &[u32], band: f32) -> Sdf {
    let cell = grid.cell;
    let origin = Vec3::from(grid.origin);
    let [nx, ny, nz] = grid.dims.map(|d| d as usize);
    let total = nx * ny * nz;
    let mut dist = vec![f64::INFINITY; total];
    let mut sign = vec![0i8; total];
    let cell_d = cell as f64;
    let band_dist = band as f64 * cell_d;
    let o = origin.as_dvec3();

    for t in indices.as_chunks::<3>().0 {
        let (a, b, c) = (
            positions[t[0] as usize].as_dvec3(),
            positions[t[1] as usize].as_dvec3(),
            positions[t[2] as usize].as_dvec3(),
        );
        let n = (b - a).cross(c - a);
        if n == DVec3::ZERO {
            continue;
        }
        let lo = ((a.min(b).min(c) - DVec3::splat(band_dist) - o) / cell_d)
            .floor()
            .max(DVec3::ZERO);
        let hi = ((a.max(b).max(c) + DVec3::splat(band_dist) - o) / cell_d).ceil();
        let (i0, j0, k0) = (lo.x as usize, lo.y as usize, lo.z as usize);
        let (i1, j1, k1) = (
            (hi.x as usize).min(nx - 1),
            (hi.y as usize).min(ny - 1),
            (hi.z as usize).min(nz - 1),
        );
        for k in k0..=k1 {
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let p = o + DVec3::new(i as f64, j as f64, k as f64) * cell_d;
                    let d = p - closest_on_triangle(p, a, b, c);
                    let len = d.length();
                    let idx = i + nx * (j + ny * k);
                    if len < dist[idx] {
                        dist[idx] = len;
                        sign[idx] = if d.dot(n) >= 0.0 { 1 } else { -1 };
                    }
                }
            }
        }
    }

    // Flutfüllung von außen durch alle Zellen, die nicht an der Oberfläche liegen.
    let surface = cell_d * 0.9;
    let mut outside = vec![false; total];
    let mut stack: Vec<usize> = Vec::new();
    let push_if = |idx: usize, outside: &mut Vec<bool>, stack: &mut Vec<usize>| {
        if !outside[idx] && dist[idx] > surface {
            outside[idx] = true;
            stack.push(idx);
        }
    };
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                if i == 0 || j == 0 || k == 0 || i == nx - 1 || j == ny - 1 || k == nz - 1 {
                    push_if(i + nx * (j + ny * k), &mut outside, &mut stack);
                }
            }
        }
    }
    while let Some(idx) = stack.pop() {
        let (i, j, k) = (idx % nx, (idx / nx) % ny, idx / (nx * ny));
        if i > 0 {
            push_if(idx - 1, &mut outside, &mut stack);
        }
        if i < nx - 1 {
            push_if(idx + 1, &mut outside, &mut stack);
        }
        if j > 0 {
            push_if(idx - nx, &mut outside, &mut stack);
        }
        if j < ny - 1 {
            push_if(idx + nx, &mut outside, &mut stack);
        }
        if k > 0 {
            push_if(idx - nx * ny, &mut outside, &mut stack);
        }
        if k < nz - 1 {
            push_if(idx + nx * ny, &mut outside, &mut stack);
        }
    }

    let data = (0..total)
        .map(|i| {
            let d = dist[i].min(band_dist);
            let v = if dist[i] <= surface {
                sign[i] as f64 * d
            } else if outside[i] {
                d
            } else {
                -d
            };
            v as f32
        })
        .collect();
    Sdf {
        origin: grid.origin,
        dims: grid.dims,
        cell,
        data,
        skin: 0.0,
    }
}

impl Sdf {
    /// Standardfeld für einen Avatar: 8 mm Zellen, 12 cm Rand, 3 Zellen Band.
    pub fn for_avatar(avatar: &crate::AvatarData) -> Sdf {
        bake_sdf(
            &avatar.positions,
            &avatar.indices,
            Self::AVATAR_CELL,
            Self::AVATAR_MARGIN,
            Self::AVATAR_BAND,
        )
        .inflated(Self::AVATAR_SKIN)
    }

    /// Fläche um `d` nach außen versetzt (alle Abstände um `d` kleiner).
    pub fn inflated(mut self, d: f32) -> Sdf {
        for v in &mut self.data {
            *v -= d;
        }
        self.skin += d;
        self
    }

    /// Zuschlag auf die Körperoberfläche für den Stoff (m). Das Feld ist auf einem
    /// 8-mm-Gitter abgetastet und der Stoff liegt mit geraden Dreiecken auf gewölbten
    /// Stellen (Knie, Schulterblatt, Achsel); ohne Zuschlag schauen dort einzelne
    /// Körperpunkte durch.
    pub const AVATAR_SKIN: f32 = 0.003;

    pub const AVATAR_CELL: f32 = 0.008;
    pub const AVATAR_MARGIN: f32 = 0.12;
    pub const AVATAR_BAND: f32 = 3.0;

    pub fn grid(&self) -> SdfGrid {
        SdfGrid {
            origin: self.origin,
            dims: self.dims,
            cell: self.cell,
        }
    }

    /// Ein Feld auf `grid` ohne Figur (überall 1 m Abstand), etwa als Platzhalter, bis das
    /// richtige Feld gebacken ist.
    pub fn far(grid: &SdfGrid) -> Sdf {
        let [nx, ny, nz] = grid.dims;
        Sdf {
            origin: grid.origin,
            dims: grid.dims,
            cell: grid.cell,
            data: vec![1.0; (nx * ny * nz) as usize],
            skin: 0.0,
        }
    }

    /// Ein Feld ohne Figur (alles weit weg), z. B. für ein frei hängendes Tuch.
    pub fn empty() -> Sdf {
        Sdf {
            origin: [100.0; 3],
            dims: [2, 2, 2],
            cell: 1.0,
            data: vec![1.0; 8],
            skin: 0.0,
        }
    }

    /// Trilineare Abfrage wie im Shader; außerhalb des Gitters gilt die Figur als 1 m entfernt.
    pub fn value(&self, p: Vec3) -> f32 {
        let f = (p - Vec3::from(self.origin)) / self.cell;
        let [nx, ny, nz] = self.dims;
        if f.x < 0.0
            || f.y < 0.0
            || f.z < 0.0
            || f.x >= (nx - 1) as f32
            || f.y >= (ny - 1) as f32
            || f.z >= (nz - 1) as f32
        {
            return 1.0;
        }
        let c = f.floor();
        let (u, v, w) = (f.x - c.x, f.y - c.y, f.z - c.z);
        let (nx, ny) = (nx as usize, ny as usize);
        let b = c.x as usize + nx * (c.y as usize + ny * c.z as usize);
        let (sy, sz) = (nx, nx * ny);
        let d = &self.data;
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let c00 = lerp(d[b], d[b + 1], u);
        let c10 = lerp(d[b + sy], d[b + sy + 1], u);
        let c01 = lerp(d[b + sz], d[b + sz + 1], u);
        let c11 = lerp(d[b + sy + sz], d[b + sy + sz + 1], u);
        lerp(lerp(c00, c10, v), lerp(c01, c11, v), w)
    }

    /// Normierter Gradient über zentrale Differenzen (halbe Zelle).
    pub fn gradient(&self, p: Vec3) -> Vec3 {
        let h = self.cell * 0.5;
        let g = Vec3::new(
            self.value(p + Vec3::X * h) - self.value(p - Vec3::X * h),
            self.value(p + Vec3::Y * h) - self.value(p - Vec3::Y * h),
            self.value(p + Vec3::Z * h) - self.value(p - Vec3::Z * h),
        );
        let l = g.length();
        if l == 0.0 { g } else { g / l }
    }
}
