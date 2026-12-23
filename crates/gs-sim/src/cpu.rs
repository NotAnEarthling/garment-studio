//! XPBD-Referenzsolver auf der CPU. Rechnet dieselben Schritte in derselben
//! Reihenfolge wie der GPU-Solver (Farben nacheinander). Innerhalb einer Farbe
//! laufen die Bedingungen parallel auf allen Kernen; weil sie keinen Punkt
//! teilen, ist das Ergebnis unabhängig von der Kernzahl.

use crate::selfcol::{SelfGrid, self_active, self_collide};
use crate::setup::{
    ConstraintKind, SimSetup, gravity_scale, seam_scale, settle_damping, weld_strength,
};
use crate::{MAX_SPEED, REVERSAL_KEEP, REVERSAL_SPEED, Solver};
use glam::Vec3;
use gs_avatar::Sdf;
use rayon::prelude::*;

/// Schreibzugriff auf disjunkte Punkte aus mehreren Threads.
#[derive(Clone, Copy)]
struct Shared(*mut [f32; 4]);
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}
impl Shared {
    /// Sicherheit: Aufrufer garantiert, dass kein anderer Thread gleichzeitig `i` benutzt.
    #[allow(clippy::mut_from_ref)]
    unsafe fn at(&self, i: usize) -> &mut [f32; 4] {
        unsafe { &mut *self.0.add(i) }
    }
}

/// Ab dieser Größe lohnt sich die Verteilung auf Threads.
const PAR_MIN: usize = 2048;

pub struct CpuSolver {
    setup: SimSetup,
    sdf: Sdf,
    x: Vec<[f32; 4]>,
    prev: Vec<[f32; 4]>,
    v: Vec<[f32; 4]>,
    inv_mass: Vec<f32>,
    grabbed: Option<(usize, Vec3)>,
    time: f32,
    grid: SelfGrid,
    /// verschiedene Lagen stoßen schon beim Nähen aneinander
    layered: bool,
    /// je Punkt: Bezugslage für die Körperreibung, solange verschweißt wird (bei
    /// Nahtpunkten die mittlere vorige Lage ihrer Gruppe, w = 1), sonst w = 0
    weld_ref: Vec<[f32; 4]>,
    /// Beruhigung nach dem Nähen möglich; endet, sobald die Figur wechselt
    settling: bool,
    wind: crate::Wind,
    /// gerissene Dreiecke (Index in `setup.triangles`)
    torn: Vec<std::sync::atomic::AtomicBool>,
    /// mindestens ein Dreieck kann reißen
    tears: bool,
}

impl CpuSolver {
    pub fn new(setup: SimSetup, sdf: Sdf) -> Self {
        let n = setup.count;
        let x = setup.particles.clone();
        let inv_mass = x.iter().map(|p| p[3]).collect();
        let grid = SelfGrid::new(&setup.self_col, n);
        let layered = setup.self_col.cell > 0.0 && crate::selfcol::has_layers(&setup);
        let mut s = Self {
            weld_ref: vec![[0.0; 4]; n],
            torn: (0..setup.triangles.len())
                .map(|_| std::sync::atomic::AtomicBool::new(false))
                .collect(),
            tears: setup.membrane_limits.iter().any(|l| l[2] > 0.0),
            settling: true,
            wind: Default::default(),
            layered,
            setup,
            sdf,
            prev: x.clone(),
            x,
            v: vec![[0.0; 4]; n],
            inv_mass,
            grabbed: None,
            time: 0.0,
            grid,
        };
        // Punkte, die anfangs in der Figur liegen, ohne Geschwindigkeit hinausschieben.
        s.collide(0.0, false);
        s
    }

    pub fn setup(&self) -> &SimSetup {
        &self.setup
    }

    /// Positionen ohne Kopie.
    pub fn x(&self) -> &[[f32; 4]] {
        &self.x
    }

    fn frame(&mut self, frame_dt: f32) {
        let s = &self.setup.settings;
        let n = s.substeps.max(1);
        let dt = frame_dt / n as f32;
        let (gravity, sew_time, damping) = (s.gravity as f32, s.sew_time as f32, s.damping as f32);
        for _ in 0..n {
            let sew = seam_scale(self.time, sew_time);
            // Während des Nähens wirkt die Schwerkraft erst allmählich, damit die
            // Teile nicht vom Körper rutschen, bevor die Nähte geschlossen sind.
            self.predict(dt, gravity * gravity_scale(sew), gravity_scale(sew));
            self.solve_constraints(dt, sew);
            self.weld(weld_strength(self.time, sew_time));
            if self_active(sew) {
                self_collide(
                    &self.setup,
                    &mut self.grid,
                    &mut self.x,
                    &mut self.prev,
                    false,
                    weld_strength(self.time, sew_time) >= 1.0,
                );
            } else if self.layered {
                self_collide(
                    &self.setup,
                    &mut self.grid,
                    &mut self.x,
                    &mut self.prev,
                    true,
                    false,
                );
            }
            self.collide(1.0 - sew, weld_strength(self.time, sew_time) > 0.0);
            // Umkehrbremse nur für genähte Kleidung, sobald verschweißt ist
            let sewn = self.setup.weld_offsets.len() > 1;
            let brake = sewn && weld_strength(self.time, sew_time) >= 1.0;
            let damping = damping + settle_damping(self.time, sew_time, sewn && self.settling);
            self.update_velocity(dt, damping, brake);
            self.time += dt;
        }
    }

    /// `wind_scale`: Anteil des Winds (während des Nähens wie die Schwerkraft gedämpft).
    fn predict(&mut self, dt: f32, gravity: f32, wind_scale: f32) {
        if let Some((i, t)) = self.grabbed {
            self.x[i] = [t.x, t.y, t.z, 0.0];
        }
        let (wind, time) = (self.wind, self.time);
        let windy = !wind.is_calm() && wind_scale > 0.0;
        let wind = crate::Wind {
            velocity: wind.velocity.map(|c| c * wind_scale),
            gust: wind.gust,
        };
        let body = |(x, (prev, v)): (&mut [f32; 4], (&mut [f32; 4], &mut [f32; 4]))| {
            prev[0] = x[0];
            prev[1] = x[1];
            prev[2] = x[2];
            if x[3] == 0.0 {
                return;
            }
            v[1] -= gravity * dt;
            if windy {
                let air = crate::wind::wind_at(&wind, Vec3::new(x[0], x[1], x[2]), time);
                let k = (crate::wind::WIND_DRAG * dt).min(1.0);
                v[0] += (air.x - v[0]) * k;
                v[1] += (air.y - v[1]) * k;
                v[2] += (air.z - v[2]) * k;
            }
            x[0] += v[0] * dt;
            x[1] += v[1] * dt;
            x[2] += v[2] * dt;
        };
        if self.x.len() >= PAR_MIN {
            self.x
                .par_iter_mut()
                .zip(self.prev.par_iter_mut().zip(self.v.par_iter_mut()))
                .for_each(body);
        } else {
            self.x
                .iter_mut()
                .zip(self.prev.iter_mut().zip(self.v.iter_mut()))
                .for_each(body);
        }
    }

    fn solve_constraints(&mut self, dt: f32, scale: f32) {
        let inv = 1.0 / (dt * dt);
        let x = Shared(self.x.as_mut_ptr());
        let prev = &self.prev;
        // Membran: Kette, Schuss und Schub je Dreieck
        let setup = &self.setup;
        let torn = &self.torn;
        let membrane = |k: usize| {
            let t = setup.membranes[k];
            let lim = setup.membrane_limits[k];
            if lim[2] > 0.0 {
                use std::sync::atomic::Ordering::Relaxed;
                let flag = &torn[t[3] as usize];
                if flag.load(Relaxed) {
                    return;
                }
                let (s0, s1) = membrane_strain(
                    [
                        Vec3::from_slice(unsafe { x.at(t[0] as usize) }),
                        Vec3::from_slice(unsafe { x.at(t[1] as usize) }),
                        Vec3::from_slice(unsafe { x.at(t[2] as usize) }),
                    ],
                    setup.membrane_inv[k],
                );
                if s0 > lim[2] || s1 > lim[2] {
                    flag.store(true, Relaxed);
                    return;
                }
            }
            // Sicherheit: innerhalb einer Farbe berührt jedes Dreieck eigene Punkte.
            let p = unsafe {
                [
                    x.at(t[0] as usize),
                    x.at(t[1] as usize),
                    x.at(t[2] as usize),
                ]
            };
            let q = [
                Vec3::from_slice(&prev[t[0] as usize]),
                Vec3::from_slice(&prev[t[1] as usize]),
                Vec3::from_slice(&prev[t[2] as usize]),
            ];
            solve_membrane(
                p,
                q,
                setup.membrane_inv[k],
                setup.membrane_params[k],
                setup.membrane_limits[k],
                dt,
            );
        };
        for c in self.setup.membrane_color_offsets.windows(2) {
            let range = c[0] as usize..c[1] as usize;
            if range.len() >= PAR_MIN {
                range.into_par_iter().with_min_len(512).for_each(membrane);
            } else {
                range.for_each(membrane);
            }
        }
        let (pairs, params) = (&self.setup.pairs, &self.setup.params);
        let one = |k: usize| {
            let [ia, ib] = pairs[k];
            // Sicherheit: innerhalb einer Farbe berührt jede Bedingung eigene Punkte.
            let (a, b) = unsafe { (x.at(ia as usize), x.at(ib as usize)) };
            let wsum = a[3] + b[3];
            if wsum == 0.0 {
                return;
            }
            let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
            let len = (dx * dx + dy * dy + dz * dz).sqrt();
            if len < 1e-9 {
                return;
            }
            let prm = params[k];
            let kind = ConstraintKind::from_f32(prm[2]);
            let mut compliance = prm[1];
            let rest = if kind == ConstraintKind::Seam {
                (prm[0] * scale).max(prm[3])
            } else if kind == ConstraintKind::Spread {
                if len >= prm[0] {
                    return;
                }
                prm[0]
            } else if kind == ConstraintKind::Cord {
                let r = (prm[0] * scale).max(prm[3]);
                if len <= r {
                    return;
                }
                r
            } else if kind == ConstraintKind::Fill {
                if len > prm[0] {
                    compliance = prm[3];
                }
                prm[0]
            } else {
                // Gummizug/Kräuseln: zieht sich in der ersten Hälfte der Nähzeit
                // zusammen, damit weite Teile nicht vorher abrutschen
                prm[0] * (1.0 - prm[3] * (2.0 * (1.0 - scale)).min(1.0))
            };
            let alpha = compliance * inv;
            let dl = -(len - rest) / (wsum + alpha) / len;
            let (wa, wb) = (a[3] * dl, b[3] * dl);
            a[0] += wa * dx;
            a[1] += wa * dy;
            a[2] += wa * dz;
            b[0] -= wb * dx;
            b[1] -= wb * dy;
            b[2] -= wb * dz;
        };
        for c in self.setup.color_offsets.windows(2) {
            let range = c[0] as usize..c[1] as usize;
            if range.len() >= PAR_MIN {
                range.into_par_iter().with_min_len(512).for_each(one);
            } else {
                range.for_each(one);
            }
        }
        // Biegung: Scharniere mit vier Punkten, ebenfalls nach Farben
        let (hinges, hk, hp) = (
            &self.setup.hinges,
            &self.setup.hinge_k,
            &self.setup.hinge_params,
        );
        let torn = &self.torn;
        let tearing = self.tears;
        let hinge_tris = &self.setup.hinge_tris;
        let bend = |k: usize| {
            if tearing
                && hinge_tris.get(k).is_some_and(|t| {
                    use std::sync::atomic::Ordering::Relaxed;
                    torn[t[0] as usize].load(Relaxed) || torn[t[1] as usize].load(Relaxed)
                })
            {
                return;
            }
            let h = hinges[k];
            let w4 = hk[k];
            // Sicherheit: innerhalb einer Farbe berührt jedes Scharnier eigene Punkte.
            let p = unsafe {
                [
                    x.at(h[0] as usize),
                    x.at(h[1] as usize),
                    x.at(h[2] as usize),
                    x.at(h[3] as usize),
                ]
            };
            let mut c = Vec3::ZERO;
            let mut dc = Vec3::ZERO;
            let mut wsum = 0.0;
            for q in 0..4 {
                let pq = Vec3::from_slice(&p[q][..3]);
                c += pq * w4[q];
                dc += (pq - Vec3::from_slice(&prev[h[q] as usize])) * w4[q];
                wsum += p[q][3] * w4[q] * w4[q];
            }
            if wsum == 0.0 {
                return;
            }
            let prm = hp[k];
            // geknickt: nur noch der Restanteil der Steifigkeit, stetig
            // übergeblendet zwischen Schwelle und 1,5-facher Schwelle
            let t = ((c.length() - prm[1]) / (0.5 * prm[1])).clamp(0.0, 1.0);
            let compliance = prm[0] * (1.0 + t * (1.0 / prm[2] - 1.0));
            // innere Dämpfung (XPBD): bremst die Krümmungsänderung
            let gamma = prm[3] / dt;
            let dl = -(c + dc * gamma) / ((1.0 + gamma) * wsum + compliance * inv);
            for q in 0..4 {
                let s = p[q][3] * w4[q];
                p[q][0] += s * dl.x;
                p[q][1] += s * dl.y;
                p[q][2] += s * dl.z;
            }
        };
        for c in self.setup.hinge_color_offsets.windows(2) {
            let range = c[0] as usize..c[1] as usize;
            if range.len() >= PAR_MIN {
                range.into_par_iter().with_min_len(512).for_each(bend);
            } else {
                range.for_each(bend);
            }
        }
    }

    /// Zieht die Punkte jeder Nahtgruppe auf ihren Mittelpunkt (verschweißte Naht).
    fn weld(&mut self, beta: f32) {
        if beta <= 0.0 {
            return;
        }
        let (m, off) = (&self.setup.weld_members, &self.setup.weld_offsets);
        let x = &mut self.x;
        for g in off.windows(2) {
            let members = &m[g[0] as usize..g[1] as usize];
            let mut c = Vec3::ZERO;
            let mut cp = Vec3::ZERO;
            let mut pinned = None;
            for &i in members {
                let p = x[i as usize];
                if p[3] == 0.0 {
                    pinned = Some(Vec3::from_slice(&p));
                }
                c += Vec3::from_slice(&p);
                cp += Vec3::from_slice(&self.prev[i as usize]);
            }
            // Eine verschweißte Naht reibt am Körper wie ein Punkt: Bezug ist die mittlere
            // vorige Lage der Gruppe. Mit der eigenen vorigen Lage zöge die Reibung jede
            // Nahtseite an ihre alte Stelle zurück (Naht über dem Arm: Lücke bis 28 mm).
            let cp = cp / members.len() as f32;
            for &i in members {
                self.weld_ref[i as usize] = [cp.x, cp.y, cp.z, 1.0];
            }
            let c = pinned.unwrap_or(c / members.len() as f32);
            for &i in members {
                let p = &mut x[i as usize];
                if p[3] == 0.0 {
                    continue;
                }
                p[0] += beta * (c.x - p[0]);
                p[1] += beta * (c.y - p[1]);
                p[2] += beta * (c.z - p[2]);
            }
        }
    }

    /// Körperkontakt über das Abstandsfeld, mit Reibung (Faktor 0 bis 1, beim Nähen kleiner).
    /// `welding`: Nähte werden verschweißt, Nahtpunkte reiben gegen die Lage ihrer Gruppe.
    fn collide(&mut self, friction_scale: f32, welding: bool) {
        let (sdf, contact, weld_ref) = (&self.sdf, &self.setup.contact, &self.weld_ref);
        let body = |(i, (x, prev)): (usize, (&mut [f32; 4], &[f32; 4]))| {
            if x[3] == 0.0 {
                return;
            }
            let p = Vec3::from_slice(x);
            let d = sdf.value(p) - contact[i][0] - contact[i][2];
            if d >= 0.0 {
                return;
            }
            let g = sdf.gradient(p);
            let mut np = p - g * d;
            if friction_scale > 0.0 {
                let r = if welding && weld_ref[i][3] > 0.0 {
                    &weld_ref[i]
                } else {
                    prev
                };
                let m = np - Vec3::from_slice(r);
                let t = m - g * m.dot(g);
                let tl = t.length();
                if tl > 1e-12 {
                    np -= t * (friction_scale * contact[i][1] * -d / tl).min(1.0);
                }
            }
            x[0] = np.x;
            x[1] = np.y;
            x[2] = np.z;
        };
        if self.x.len() >= PAR_MIN {
            self.x
                .par_iter_mut()
                .zip(self.prev.par_iter())
                .enumerate()
                .for_each(body);
        } else {
            self.x
                .iter_mut()
                .zip(self.prev.iter())
                .enumerate()
                .for_each(body);
        }
    }

    fn update_velocity(&mut self, dt: f32, damping: f32, brake: bool) {
        let keep = (1.0 - damping * dt).max(0.0);
        let body = |(x, (prev, v)): (&[f32; 4], (&[f32; 4], &mut [f32; 4]))| {
            if x[3] == 0.0 {
                *v = [0.0; 4];
                return;
            }
            let mut vel = (Vec3::from_slice(x) - Vec3::from_slice(prev)) / dt * keep;
            // Kehrt ein langsamer Punkt um, bremst ihn das zusätzlich: Hin- und Herzittern
            // klingt so schnell ab, gleichgerichtete Bewegung bleibt ungebremst.
            if brake && vel.dot(Vec3::from_slice(v)) < 0.0 && vel.length() < REVERSAL_SPEED {
                vel *= REVERSAL_KEEP;
            }
            let sp = vel.length();
            if sp > MAX_SPEED {
                vel *= MAX_SPEED / sp;
            }
            *v = [vel.x, vel.y, vel.z, 0.0];
        };
        if self.x.len() >= PAR_MIN {
            self.x
                .par_iter()
                .zip(self.prev.par_iter().zip(self.v.par_iter_mut()))
                .for_each(body);
        } else {
            self.x
                .iter()
                .zip(self.prev.iter().zip(self.v.iter_mut()))
                .for_each(body);
        }
    }
}

impl Solver for CpuSolver {
    fn torn(&mut self) -> Vec<bool> {
        if !self.tears {
            return Vec::new();
        }
        self.torn
            .iter()
            .map(|t| t.load(std::sync::atomic::Ordering::Relaxed))
            .collect()
    }
    fn kind(&self) -> &'static str {
        "CPU"
    }
    fn count(&self) -> usize {
        self.setup.count
    }
    fn time(&self) -> f32 {
        self.time
    }
    fn step(&mut self, frames: usize, frame_dt: f32) {
        for _ in 0..frames {
            self.frame(frame_dt);
        }
    }
    fn positions(&mut self) -> Vec<[f32; 4]> {
        self.x.clone()
    }
    fn grab(&mut self, index: usize, target: Option<Vec3>) {
        if let Some((i, _)) = self.grabbed.take() {
            self.x[i][3] = self.inv_mass[i];
        }
        if let Some(t) = target
            && index < self.setup.count
        {
            self.grabbed = Some((index, t));
            self.x[index][3] = 0.0;
        }
    }
    fn set_positions(&mut self, x: &[[f32; 4]]) {
        for (i, p) in x.iter().enumerate().take(self.setup.count) {
            self.x[i][..3].copy_from_slice(&p[..3]);
            self.prev[i] = self.x[i];
            self.v[i] = [0.0; 4];
        }
        if let Some((i, t)) = self.grabbed {
            self.x[i] = [t.x, t.y, t.z, 0.0];
        }
        self.collide(0.0, false);
    }
    fn set_body(&mut self, sdf: &Sdf) -> bool {
        // Folgt der Stoff einer neuen Figur, darf ihn die Beruhigung nicht ausbremsen.
        self.settling = false;
        self.sdf = sdf.clone();
        true
    }
    fn set_time(&mut self, t: f32) {
        self.time = t;
    }
    fn set_wind(&mut self, wind: crate::Wind) {
        self.wind = wind;
    }
    fn set_fixed(&mut self, index: usize, at: Option<Vec3>) {
        if index >= self.setup.count {
            return;
        }
        let w = match at {
            Some(p) => {
                self.x[index][..3].copy_from_slice(&p.to_array());
                self.prev[index][..3].copy_from_slice(&p.to_array());
                self.v[index] = [0.0; 4];
                0.0
            }
            None => self.setup.free_inv_mass[index],
        };
        self.inv_mass[index] = w;
        self.setup.particles[index][3] = w;
        if self.grabbed.is_none_or(|(i, _)| i != index) {
            self.x[index][3] = w;
        }
    }
}

/// Eine Membranbedingung (Dreieck) in drei Gauss-Seidel-Schritten: Dehnung in Kette,
/// Dehnung in Schuss, Schub. `q` ist die Lage zu Beginn des Teilschritts (Dämpfung).
/// Dehnung eines Membrandreiecks in Kette und Schuss (0 = Ruhelage), wie in xpbd.wgsl.
pub(crate) fn membrane_strain(x: [Vec3; 3], d: [f32; 4]) -> (f32, f32) {
    let (e1, e2) = (x[1] - x[0], x[2] - x[0]);
    let f0 = e1 * d[0] + e2 * d[2];
    let f1 = e1 * d[1] + e2 * d[3];
    (f0.length() - 1.0, f1.length() - 1.0)
}

/// Gleiche Rechnung wie `membrane` in xpbd.wgsl.
pub(crate) fn solve_membrane(
    p: [&mut [f32; 4]; 3],
    q: [Vec3; 3],
    d: [f32; 4],
    prm: [f32; 4],
    lim: [f32; 4],
    dt: f32,
) {
    let w = [p[0][3], p[1][3], p[2][3]];
    if w[0] + w[1] + w[2] == 0.0 {
        return;
    }
    let inv = 1.0 / (dt * dt);
    let gamma = prm[3] / dt;
    let mut x = [
        Vec3::from_slice(&p[0][..3]),
        Vec3::from_slice(&p[1][..3]),
        Vec3::from_slice(&p[2][..3]),
    ];
    for part in 0..3 {
        let (e1, e2) = (x[1] - x[0], x[2] - x[0]);
        let f0 = e1 * d[0] + e2 * d[2];
        let f1 = e1 * d[1] + e2 * d[3];
        let (l0, l1) = (f0.length(), f1.length());
        if l0 < 1e-9 || l1 < 1e-9 {
            return;
        }
        let (n0, n1) = (f0 / l0, f1 / l1);
        // Ableitungen nach f0 und f1
        let (c, g0, g1, mut alpha) = match part {
            0 => (l0 - 1.0, n0, Vec3::ZERO, prm[0]),
            1 => (l1 - 1.0, Vec3::ZERO, n1, prm[1]),
            _ => {
                let cs = n0.dot(n1);
                (cs, (n1 - n0 * cs) / l0, (n0 - n1 * cs) / l1, prm[2])
            }
        };
        if part < 2 && c > lim[0] {
            // über der Dehngrenze versteift der Stoff (stetig in 50 % der Grenze)
            let t = ((c - lim[0]) / (0.5 * lim[0])).clamp(0.0, 1.0);
            alpha /= 1.0 + t * (lim[1] - 1.0);
        }
        let gb = g0 * d[0] + g1 * d[1];
        let gc = g0 * d[2] + g1 * d[3];
        let ga = -(gb + gc);
        let grad = [ga, gb, gc];
        let wsum =
            w[0] * ga.length_squared() + w[1] * gb.length_squared() + w[2] * gc.length_squared();
        if wsum < 1e-20 {
            continue;
        }
        // Dämpfung nur auf den Schub: auf der steifen Dehnung bremste sie das Ausgleichen
        // (mehr Restdehnung bei gleich vielen Teilschritten)
        let g = if part == 2 { gamma } else { 0.0 };
        let dc = (0..3).map(|i| grad[i].dot(x[i] - q[i])).sum::<f32>();
        let dl = -(c + g * dc) / ((1.0 + g) * wsum + alpha * inv);
        for i in 0..3 {
            x[i] += grad[i] * (w[i] * dl);
        }
    }
    for i in 0..3 {
        p[i][0] = x[i].x;
        p[i][1] = x[i].y;
        p[i][2] = x[i].z;
    }
}
