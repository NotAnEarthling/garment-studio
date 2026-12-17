//! Kleidung folgt der Figur: Wechselt die Figur (Grundfigur, Maße, Körperbau, Pose), wird
//! der fertig simulierte Stoff nicht neu angelegt, sondern mit dem Körper mitgeführt.
//!
//! Verfahren:
//! 1. Jeder Stoffpunkt wird an den nächsten Punkt der Körperoberfläche gebunden
//!    (Dreieck, baryzentrische Lage, Versatz im Dreiecksrahmen).
//! 2. Die Figur wandert in Stufen von der alten zur neuen Form. Je Stufe werden die
//!    Bindungen auf die neue Zwischenform übertragen, die Verschiebung über das Stoffnetz
//!    geglättet (damit Stoff zwischen zwei Körperteilen nicht reißt), und der Solver rechnet
//!    einige Bilder mit dem Abstandsfeld der Zwischenform. So zieht der Körper den Stoff mit,
//!    statt durch ihn hindurchzuwachsen.
//! 3. Alle Zwischenfelder liegen auf einem gemeinsamen Gitter; der Solver tauscht nur die Werte.
//!
//! Voraussetzung: alte und neue Figur haben dasselbe Netz (gleiche Punktzahl und Dreiecke),
//! wie alle Menschenfiguren aus `gs_avatar::human`. Sonst wird der Stoff neu angelegt.

use crate::{SimSetup, Solver};
use glam::Vec3;
use gs_avatar::props::{Prop, bake_scene_on, scene_grid};
use gs_avatar::{AvatarData, Sdf, SdfGrid};
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

/// Haben beide Figuren dasselbe Netz, sodass Punkt i in beiden derselbe Körperpunkt ist?
pub fn same_body_topology(a: &AvatarData, b: &AvatarData) -> bool {
    a.positions.len() == b.positions.len() && a.indices == b.indices
}

/// Bindung der Stoffpunkte an die Körperoberfläche.
#[derive(Clone, Debug)]
pub struct BodyBinding {
    /// Bereich in `anchors` je Stoffpunkt (nächstes Körperteil zuerst)
    start: Vec<u32>,
    anchors: Vec<Anchor>,
}

/// Orthonormaler Rahmen eines Dreiecks: Kante a→b, quer dazu, Normale.
fn frame(a: Vec3, b: Vec3, c: Vec3) -> Option<[Vec3; 3]> {
    let e1 = (b - a).try_normalize()?;
    let n = (b - a).cross(c - a).try_normalize()?;
    Some([e1, n.cross(e1), n])
}

fn closest_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> (f32, f32) {
    // liefert (v, w) mit q = a + v (b - a) + w (c - a)
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (0.0, 0.0);
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (1.0, 0.0);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return (d1 / (d1 - d3), 0.0);
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (0.0, 1.0);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return (0.0, d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (1.0 - w, w);
    }
    let denom = 1.0 / (va + vb + vc);
    (vb * denom, vc * denom)
}

/// Raster der Körperdreiecke für die Suche nach dem nächsten Dreieck.
struct TriGrid {
    origin: Vec3,
    cell: f32,
    dims: [usize; 3],
    start: Vec<u32>,
    items: Vec<u32>,
}

impl TriGrid {
    fn new(pos: &[Vec3], tris: &[[u32; 3]], cell: f32) -> Self {
        let (mut min, mut max) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for p in pos {
            min = min.min(*p);
            max = max.max(*p);
        }
        let dims = ((max - min) / cell).ceil().as_uvec3().max(glam::UVec3::ONE);
        let dims = [dims.x as usize, dims.y as usize, dims.z as usize];
        let mut g = Self {
            origin: min,
            cell,
            dims,
            start: Vec::new(),
            items: Vec::new(),
        };
        let mut lists: Vec<Vec<u32>> = vec![Vec::new(); dims[0] * dims[1] * dims[2]];
        for (k, t) in tris.iter().enumerate() {
            let (a, b, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
            let lo = g.cell_of(a.min(b).min(c));
            let hi = g.cell_of(a.max(b).max(c));
            for z in lo[2]..=hi[2] {
                for y in lo[1]..=hi[1] {
                    for x in lo[0]..=hi[0] {
                        lists[x + dims[0] * (y + dims[1] * z)].push(k as u32);
                    }
                }
            }
        }
        g.start.push(0);
        for l in lists {
            g.items.extend(l);
            g.start.push(g.items.len() as u32);
        }
        g
    }

    fn cell_of(&self, p: Vec3) -> [usize; 3] {
        let f = ((p - self.origin) / self.cell).floor();
        [
            (f.x.max(0.0) as usize).min(self.dims[0] - 1),
            (f.y.max(0.0) as usize).min(self.dims[1] - 1),
            (f.z.max(0.0) as usize).min(self.dims[2] - 1),
        ]
    }

    /// Nächstes Dreieck je Körperteil (`group` je Dreieck) bis `reach` Meter hinter dem
    /// insgesamt nächsten: Ringe um die Zelle des Punktes absuchen, bis der Ring weiter weg
    /// ist. Ergebnis: (Dreieck, v, w, Abstand), nächstes zuerst.
    fn nearest(
        &self,
        p: Vec3,
        pos: &[Vec3],
        tris: &[[u32; 3]],
        group: &[u16],
        reach: f32,
    ) -> Vec<(u32, f32, f32, f32)> {
        let c = self.cell_of(p);
        // Abstand des Punktes vom Gitter (liegt er außerhalb, beginnt die Suche am Rand)
        let outside = (self.origin - p)
            .max(p - (self.origin + Vec3::from(self.dims.map(|d| d as f32)) * self.cell))
            .max(Vec3::ZERO)
            .length();
        // je Gruppe der beste Treffer (Abstand im Quadrat)
        let mut best: Vec<(u16, u32, f32, f32, f32)> = Vec::new();
        let max_r = self.dims.iter().copied().max().unwrap_or(1);
        for r in 0..=max_r {
            let lo = c.map(|v| v.saturating_sub(r));
            let hi = [0, 1, 2].map(|k| (c[k] + r).min(self.dims[k] - 1));
            for z in lo[2]..=hi[2] {
                for y in lo[1]..=hi[1] {
                    for x in lo[0]..=hi[0] {
                        // nur die Schale des Würfels
                        let shell = [x, y, z].iter().zip(c).any(|(&v, cv)| v.abs_diff(cv) == r);
                        if !shell {
                            continue;
                        }
                        let id = x + self.dims[0] * (y + self.dims[1] * z);
                        for &k in &self.items[self.start[id] as usize..self.start[id + 1] as usize]
                        {
                            let t = tris[k as usize];
                            let (a, b, cc) =
                                (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
                            let (v, w) = closest_on_triangle(p, a, b, cc);
                            let q = a + (b - a) * v + (cc - a) * w;
                            let d = (p - q).length_squared();
                            let g = group[k as usize];
                            match best.iter_mut().find(|e| e.0 == g) {
                                Some(e) if d < e.4 => *e = (g, k, v, w, d),
                                Some(_) => {}
                                None => best.push((g, k, v, w, d)),
                            }
                        }
                    }
                }
            }
            // Alles außerhalb des Würfels mit Radius r ist mindestens r Zellen entfernt.
            let dmin = best
                .iter()
                .map(|e| e.4)
                .fold(f32::INFINITY, f32::min)
                .sqrt();
            if dmin + reach <= outside + r as f32 * self.cell {
                break;
            }
        }
        let dmin = best
            .iter()
            .map(|e| e.4)
            .fold(f32::INFINITY, f32::min)
            .sqrt();
        let mut out: Vec<(u32, f32, f32, f32)> = best
            .into_iter()
            .map(|e| (e.1, e.2, e.3, e.4.sqrt()))
            .filter(|e| e.3 <= dmin + reach)
            .collect();
        out.sort_by(|a, b| a.3.total_cmp(&b.3));
        out.truncate(MAX_GROUPS);
        out
    }
}

/// Höchstzahl der Körperteile, an die ein Stoffpunkt gebunden wird.
const MAX_GROUPS: usize = 4;
/// Körperteile, die höchstens so viel weiter weg sind als das nächste, wirken mit (m).
const GROUP_REACH: f32 = 0.025;
/// Abfall des Gewichts mit dem Mehrabstand (m).
const GROUP_FALLOFF: f32 = 0.008;

/// Körperteil je Punkt: der Knochen mit dem größten Skin-Gewicht (ohne Skelett alles eins).
pub fn body_parts(avatar: &AvatarData) -> Vec<u16> {
    match &avatar.skin {
        Some(sk) if sk.joints.len() == avatar.positions.len() => sk
            .joints
            .iter()
            .zip(&sk.weights)
            .map(|(j, w)| {
                let k = (0..4).max_by(|&a, &b| w[a].total_cmp(&w[b])).unwrap_or(0);
                j[k]
            })
            .collect(),
        _ => vec![0; avatar.positions.len()],
    }
}

/// Eine Bindung: Dreieck, baryzentrische Lage (v, w), Versatz im Dreiecksrahmen, Gewicht.
#[derive(Clone, Copy, Debug)]
struct Anchor {
    tri: u32,
    coord: [f32; 5],
    weight: f32,
}

impl BodyBinding {
    /// Bindet die Punkte `cloth` an die Körperoberfläche (`body`, Dreiecke `indices`).
    /// `parts` (Körperteil je Körperpunkt, siehe [`body_parts`]): liegt ein Stoffpunkt
    /// zwischen zwei Körperteilen (Achsel, zwischen den Beinen), folgt er beiden gewichtet,
    /// statt an einem allein zu hängen und den Stoff zu zerreißen.
    pub fn bind(body: &[Vec3], indices: &[u32], parts: Option<&[u16]>, cloth: &[Vec3]) -> Self {
        let tris: Vec<[u32; 3]> = indices.as_chunks::<3>().0.to_vec();
        let group: Vec<u16> = match parts {
            Some(pt) => tris.iter().map(|t| pt[t[0] as usize]).collect(),
            None => vec![0; tris.len()],
        };
        let grid = TriGrid::new(body, &tris, 0.04);
        let found: Vec<Vec<Anchor>> = cloth
            .par_iter()
            .map(|&p| {
                let hits = grid.nearest(p, body, &tris, &group, GROUP_REACH);
                let dmin = hits.first().map_or(0.0, |h| h.3);
                hits.iter()
                    .map(|&(k, v, w, d)| {
                        let t = tris[k as usize];
                        let (a, b, c) = (
                            body[t[0] as usize],
                            body[t[1] as usize],
                            body[t[2] as usize],
                        );
                        let q = a + (b - a) * v + (c - a) * w;
                        let o = match frame(a, b, c) {
                            Some([e1, e2, n]) => [(p - q).dot(e1), (p - q).dot(e2), (p - q).dot(n)],
                            None => [0.0; 3],
                        };
                        Anchor {
                            tri: k,
                            coord: [v, w, o[0], o[1], o[2]],
                            weight: (-((d - dmin) / GROUP_FALLOFF).powi(2)).exp(),
                        }
                    })
                    .collect()
            })
            .collect();
        let mut start = vec![0u32];
        let mut anchors = Vec::new();
        for f in found {
            let sum: f32 = f.iter().map(|a| a.weight).sum();
            anchors.extend(f.into_iter().map(|a| Anchor {
                weight: a.weight / sum,
                ..a
            }));
            start.push(anchors.len() as u32);
        }
        Self { start, anchors }
    }

    /// Lage der gebundenen Punkte auf einer Figur mit demselben Netz.
    pub fn apply(&self, body: &[Vec3], indices: &[u32]) -> Vec<Vec3> {
        self.start
            .windows(2)
            .map(|r| {
                let mut sum = Vec3::ZERO;
                for an in &self.anchors[r[0] as usize..r[1] as usize] {
                    let k = an.tri as usize;
                    let c = an.coord;
                    let t = &indices[k * 3..k * 3 + 3];
                    let (a, b, cc) = (
                        body[t[0] as usize],
                        body[t[1] as usize],
                        body[t[2] as usize],
                    );
                    let q = a + (b - a) * c[0] + (cc - a) * c[1];
                    let p = match frame(a, b, cc) {
                        Some([e1, e2, n]) => q + e1 * c[2] + e2 * c[3] + n * c[4],
                        None => q,
                    };
                    sum += p * an.weight;
                }
                sum
            })
            .collect()
    }

    /// Abstand je Stoffpunkt zur Körperoberfläche beim Binden (m).
    pub fn distance(&self) -> Vec<f32> {
        self.start
            .windows(2)
            .map(|r| {
                let c = self.anchors[r[0] as usize].coord;
                Vec3::new(c[2], c[3], c[4]).length()
            })
            .collect()
    }
}

/// Glättet die Verschiebung `new - old` über die Kanten des Stoffnetzes. Punkte nahe am
/// Körper behalten ihre Verschiebung weitgehend, weiter entfernte (Stoff, der über eine
/// Lücke zwischen Körperteilen spannt) übernehmen mehr von ihren Nachbarn.
pub fn smooth_displacement(
    old: &[Vec3],
    new: &mut [Vec3],
    neighbors: &[Vec<u32>],
    distance: &[f32],
    iterations: usize,
) {
    let mut d: Vec<Vec3> = new.iter().zip(old).map(|(n, o)| *n - *o).collect();
    let pull: Vec<f32> = distance
        .iter()
        .map(|&s| (0.15 + s / 0.04).clamp(0.15, 0.9))
        .collect();
    for _ in 0..iterations {
        let prev = d.clone();
        for (i, nb) in neighbors.iter().enumerate() {
            if nb.is_empty() {
                continue;
            }
            let avg = nb.iter().map(|&j| prev[j as usize]).sum::<Vec3>() / nb.len() as f32;
            d[i] = prev[i] + (avg - prev[i]) * pull[i];
        }
    }
    for ((n, o), dd) in new.iter_mut().zip(old).zip(d) {
        *n = *o + dd;
    }
}

/// Nachbarn je Stoffpunkt aus allen Bedingungen (Kanten, Biegung, Nähte).
pub fn cloth_neighbors(setup: &SimSetup) -> Vec<Vec<u32>> {
    let mut nb = vec![Vec::new(); setup.count];
    for &[a, b] in setup.pairs.iter().chain(&setup.edges) {
        nb[a as usize].push(b);
        nb[b as usize].push(a);
    }
    for l in &mut nb {
        l.sort_unstable();
        l.dedup();
    }
    nb
}

/// Übergang von einer Figur zur anderen in Stufen.
#[derive(Clone, Debug)]
pub struct RefitPlan {
    pub indices: Vec<u32>,
    /// Körperteil je Körperpunkt
    pub parts: Vec<u16>,
    /// Körperform je Stufe; `bodies[0]` ist die alte, die letzte die neue Figur
    pub bodies: Vec<Vec<Vec3>>,
    /// gemeinsames Gitter der Abstandsfelder
    pub grid: SdfGrid,
    /// Requisit der neuen Figur (Stuhl, Fahrrad); erscheint nach den Körperstufen und
    /// wird in weiteren Stufen von unten in seine Lage gehoben
    pub prop: Option<Arc<Prop>>,
    /// Absenkung des Requisits je Hebestufe (m), zuletzt 0
    pub lifts: Vec<f32>,
}

/// Größte Bewegung eines Körperpunktes je Stufe (m).
pub const REFIT_STEP: f32 = 0.025;
/// Hebeschritt des Requisits (m): kleiner als die halbe Dicke von Sitzfläche und Sattel,
/// damit Stoff darüber nicht in die untere Hälfte gerät und nach unten gedrückt wird.
pub const PROP_STEP: f32 = 0.012;
/// Höchstzahl der Stufen.
pub const REFIT_MAX_STAGES: usize = 16;

impl RefitPlan {
    /// `None`, wenn die Figuren nicht dasselbe Netz haben.
    pub fn new(old: &AvatarData, new: &AvatarData) -> Option<Self> {
        if !same_body_topology(old, new) {
            return None;
        }
        Self::from_body(&old.positions, new)
    }

    /// Wie [`RefitPlan::new`], aber von einer Körperform `old` aus, die dasselbe Netz wie
    /// `new` hat (etwa eine Zwischenform eines laufenden Übergangs).
    pub fn from_body(old: &[Vec3], new: &AvatarData) -> Option<Self> {
        if old.len() != new.positions.len() {
            return None;
        }
        let max_move = old
            .iter()
            .zip(&new.positions)
            .map(|(a, b)| a.distance(*b))
            .fold(0.0f32, f32::max);
        let stages = ((max_move / REFIT_STEP).ceil() as usize).clamp(1, REFIT_MAX_STAGES);
        let bodies = (0..=stages)
            .map(|k| {
                let t = k as f32 / stages as f32;
                old.iter()
                    .zip(&new.positions)
                    .map(|(a, b)| a.lerp(*b, t))
                    .collect()
            })
            .collect();
        let grid = SdfGrid::around(&[old, &new.positions], Sdf::AVATAR_CELL, Sdf::AVATAR_MARGIN);
        Some(Self {
            indices: new.indices.clone(),
            parts: body_parts(new),
            bodies,
            grid,
            prop: None,
            lifts: Vec::new(),
        })
    }

    /// Gehzyklus: erst in Stufen von `from` zur ersten Phase von `cycle`, danach durch alle
    /// Phasen und zurück zur ersten. Liefert den Plan und die Stufe, ab der sich der Zyklus
    /// wiederholt (dort ist die Form gleich der letzten). `new` liefert Netz und Körperteile.
    pub fn cycle(from: &[Vec3], cycle: &[Vec<Vec3>], new: &AvatarData) -> Option<(Self, usize)> {
        Self::lead_into(from, cycle, new, true)
    }

    /// Animation: erst in Stufen von `from` zur ersten Form von `frames`, danach einmal
    /// durch alle Formen. Liefert den Plan und die Stufe, ab der die Animation läuft.
    pub fn sequence(
        from: &[Vec3],
        frames: &[Vec<Vec3>],
        new: &AvatarData,
    ) -> Option<(Self, usize)> {
        Self::lead_into(from, frames, new, false)
    }

    fn lead_into(
        from: &[Vec3],
        cycle: &[Vec<Vec3>],
        new: &AvatarData,
        close: bool,
    ) -> Option<(Self, usize)> {
        let first = cycle.first()?;
        if from.len() != first.len() || cycle.iter().any(|c| c.len() != first.len()) {
            return None;
        }
        let max_move = from
            .iter()
            .zip(first)
            .map(|(a, b)| a.distance(*b))
            .fold(0.0f32, f32::max);
        let lead = ((max_move / REFIT_STEP).ceil() as usize).clamp(1, REFIT_MAX_STAGES);
        let mut bodies: Vec<Vec<Vec3>> = (0..=lead)
            .map(|k| {
                let t = k as f32 / lead as f32;
                from.iter().zip(first).map(|(a, b)| a.lerp(*b, t)).collect()
            })
            .collect();
        bodies.extend(cycle[1..].iter().cloned());
        if close {
            bodies.push(first.clone());
        }
        let mut shapes: Vec<&[Vec3]> = vec![from];
        shapes.extend(cycle.iter().map(|c| c.as_slice()));
        let grid = SdfGrid::around(&shapes, Sdf::AVATAR_CELL, Sdf::AVATAR_MARGIN);
        Some((
            Self {
                indices: new.indices.clone(),
                parts: body_parts(new),
                bodies,
                grid,
                prop: None,
                lifts: Vec::new(),
            },
            lead,
        ))
    }

    /// Mit Requisit: nach den Körperstufen wird es um [`Prop::lift`] abgesenkt eingesetzt und
    /// in Schritten von [`PROP_STEP`] angehoben, so dass es den Stoff unter dem
    /// Körper nach oben drückt (wie beim Hinsetzen).
    pub fn with_prop(mut self, prop: Option<Prop>) -> Self {
        let Some(prop) = prop else {
            return self;
        };
        let lift = prop.lift();
        let n = (lift / PROP_STEP).ceil().max(1.0) as usize;
        self.lifts = (1..=n)
            .map(|i| lift * (1.0 - i as f32 / n as f32))
            .collect();
        let mut all: Vec<Vec3> = self.bodies[0].clone();
        all.extend(self.bodies.last().unwrap());
        self.grid = scene_grid(&all, Some(&prop), &[lift]);
        self.prop = Some(Arc::new(prop));
        self
    }

    /// Anzahl der Übergänge (Stufen nach der Ausgangsform).
    pub fn stages(&self) -> usize {
        self.bodies.len() - 1 + self.lifts.len()
    }

    /// Körperform in Stufe `k`.
    pub fn body_at(&self, k: usize) -> &[Vec3] {
        &self.bodies[k.min(self.bodies.len() - 1)]
    }

    /// Absenkung des Requisits in Stufe `k`; `None`: noch nicht da.
    pub fn prop_lift(&self, k: usize) -> Option<f32> {
        let body_stages = self.bodies.len() - 1;
        self.prop.as_ref()?;
        (k > body_stages).then(|| self.lifts[k - body_stages - 1])
    }

    /// Abstandsfeld der Form `k` auf dem gemeinsamen Gitter.
    pub fn sdf(&self, k: usize) -> Sdf {
        let prop = match (&self.prop, self.prop_lift(k)) {
            (Some(p), Some(l)) => Some((p.as_ref(), l)),
            _ => None,
        };
        bake_scene_on(&self.grid, self.body_at(k), &self.indices, prop)
    }

    /// Führt die Stoffpunkte `x` von Form `k - 1` zu Form `k` mit (inverse Massen bleiben,
    /// festgehaltene Punkte bleiben stehen).
    pub fn carry(&self, k: usize, x: &[[f32; 4]], neighbors: &[Vec<u32>]) -> Vec<[f32; 4]> {
        if k >= self.bodies.len() {
            // Hebestufe: der Körper bewegt sich nicht mehr
            return x.to_vec();
        }
        self.carry_between(&self.bodies[k - 1], &self.bodies[k], x, neighbors)
    }

    /// Führt die Stoffpunkte `x` von Körperform `from` zu `to` mit (beide mit dem Netz des
    /// Plans, etwa Zwischenformen zweier Stufen).
    pub fn carry_between(
        &self,
        from: &[Vec3],
        to: &[Vec3],
        x: &[[f32; 4]],
        neighbors: &[Vec<u32>],
    ) -> Vec<[f32; 4]> {
        let old: Vec<Vec3> = x.iter().map(|p| Vec3::from_slice(p)).collect();
        let binding = BodyBinding::bind(from, &self.indices, Some(&self.parts), &old);
        let mut new = binding.apply(to, &self.indices);
        smooth_displacement(&old, &mut new, neighbors, &binding.distance(), 12);
        // Festgehaltene Punkte (Pins, eingefrorene Teile) bleiben stehen.
        new.iter()
            .zip(x)
            .map(|(p, o)| {
                if o[3] == 0.0 {
                    *o
                } else {
                    [p.x, p.y, p.z, o[3]]
                }
            })
            .collect()
    }
}

/// Was der Aufrufer in diesem Bild tun soll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefitStep {
    /// Abstandsfeld noch nicht fertig: nicht rechnen
    Wait,
    /// ein Bild rechnen
    Step,
    /// Figur ist jetzt bei Stufe `k` (Darstellung erneuern), dann ein Bild rechnen
    Stage(usize),
    /// Übergang fertig
    Done,
}

/// Laufender Übergang: die Abstandsfelder werden im Hintergrund gebacken, je Bild fragt
/// der Aufrufer mit [`RefitRun::tick`], was zu tun ist. Der Solver muss auf dem Gitter des
/// Plans aufgebaut sein (etwa mit [`Sdf::far`] als Platzhalter).
pub struct RefitRun {
    pub plan: Arc<RefitPlan>,
    rx: Receiver<(usize, Sdf)>,
    ready: BTreeMap<usize, Sdf>,
    neighbors: Vec<Vec<u32>>,
    /// nächste Stufe (0: Feld der Ausgangsform setzen)
    next: usize,
    frames_left: usize,
    settle_left: usize,
    frames_per_stage: usize,
    /// Wiederholung (Gehzyklus): nach der letzten Stufe weiter ab dieser Stufe; die Felder
    /// des Zyklus bleiben dafür erhalten
    looping: Option<usize>,
    /// Animation: ab dieser Stufe bewegt sich der Körper stetig (wie im Zyklus), einmal
    animate_from: Option<usize>,
    /// im Zyklus: aktuelle Stufe, deren Bilder den Körper schrittweise bewegen
    walking_stage: Option<usize>,
    /// gezeigte Zwischenform des Körpers im Zyklus
    shown: Option<Vec<Vec3>>,
}

impl RefitRun {
    pub fn start(
        plan: RefitPlan,
        setup: &SimSetup,
        frames_per_stage: usize,
        settle_frames: usize,
    ) -> Self {
        let plan = Arc::new(plan);
        let (tx, rx) = channel();
        let p = plan.clone();
        std::thread::spawn(move || {
            (0..=p.stages()).into_par_iter().for_each_with(tx, |tx, k| {
                // Empfänger weg: Übergang abgebrochen, Ergebnis verwerfen
                let _ = tx.send((k, p.sdf(k)));
            });
        });
        Self {
            plan,
            rx,
            ready: BTreeMap::new(),
            neighbors: cloth_neighbors(setup),
            next: 0,
            frames_left: 0,
            settle_left: settle_frames,
            frames_per_stage: frames_per_stage.max(1),
            looping: None,
            animate_from: None,
            walking_stage: None,
            shown: None,
        }
    }

    /// Endloser Durchlauf eines Plans aus [`RefitPlan::cycle`] (Stufe `loop_from` hat die
    /// Form der letzten Stufe).
    pub fn looping(
        plan: RefitPlan,
        setup: &SimSetup,
        frames_per_stage: usize,
        loop_from: usize,
    ) -> Self {
        let mut run = Self::start(plan, setup, frames_per_stage, 0);
        run.looping = Some(loop_from.min(run.plan.stages().saturating_sub(1)));
        run
    }

    /// Einmal ablaufende Animation aus [`RefitPlan::sequence`]: bis `start` wird der Stoff
    /// wie beim Figurwechsel mitgeführt, danach bewegt sich der Körper stetig und der Stoff
    /// folgt allein durch Kollision und Trägheit. Danach bleibt die Figur in der letzten
    /// Haltung stehen ([`RefitStep::Step`]), bis der Aufrufer den Lauf beendet.
    pub fn animate(
        plan: RefitPlan,
        setup: &SimSetup,
        frames_per_stage: usize,
        start: usize,
        settle_frames: usize,
    ) -> Self {
        let mut run = Self::start(plan, setup, frames_per_stage, settle_frames);
        run.animate_from = Some(start.min(run.plan.stages()));
        run
    }

    /// Läuft eine Animation (einmal, mit Ende)?
    pub fn is_animation(&self) -> bool {
        self.animate_from.is_some()
    }

    /// Läuft ein Zyklus (statt eines Übergangs mit Ende)?
    pub fn is_looping(&self) -> bool {
        self.looping.is_some()
    }

    /// Körperform der aktuellen Stufe.
    pub fn body(&self) -> &[Vec3] {
        match &self.shown {
            Some(b) => b,
            None => self.plan.body_at(self.next.saturating_sub(1)),
        }
    }

    /// Im Zyklus: Körper in Stufe `k` auf Bild `j` (von `frames_per_stage`) stellen. Der
    /// Stoff wird dabei nicht verschoben: das Abstandsfeld wandert stetig zwischen den
    /// Formen der Stufe (lineare Mischung der Felder), und der Stoff folgt allein durch
    /// Kollision, Reibung und seine eigene Trägheit, wie bei einer echten Bewegung.
    /// (Jedes Bild mitgeschobener Stoff bekam Beulen.)
    fn sub_move(&mut self, solver: &mut dyn Solver, k: usize, j: usize) {
        let t = j as f32 / self.frames_per_stage as f32;
        let (Some(a), Some(b)) = (self.ready.get(&(k - 1)), self.ready.get(&k)) else {
            return;
        };
        let mut sdf = a.clone();
        for (x, y) in sdf.data.iter_mut().zip(&b.data) {
            *x += (*y - *x) * t;
        }
        solver.set_body(&sdf);
        self.shown = Some(
            self.plan
                .body_at(k - 1)
                .iter()
                .zip(self.plan.body_at(k))
                .map(|(p, q)| p.lerp(*q, t))
                .collect(),
        );
    }

    /// Absenkung des Requisits in der aktuellen Stufe (`None`: noch nicht da).
    pub fn prop_lift(&self) -> Option<f32> {
        self.plan.prop_lift(self.next.saturating_sub(1))
    }

    /// (erreichte Stufe, Stufen insgesamt)
    pub fn progress(&self) -> (usize, usize) {
        (self.next.saturating_sub(1), self.plan.stages())
    }

    /// Wartet, bis das Feld der Stufe `k` gebacken ist (ohne Fenster).
    fn wait_for(&mut self, k: usize) {
        while !self.ready.contains_key(&k) {
            match self.rx.recv() {
                Ok((i, sdf)) => {
                    self.ready.insert(i, sdf);
                }
                Err(_) => return,
            }
        }
    }

    pub fn tick(&mut self, solver: &mut dyn Solver) -> RefitStep {
        while let Ok((k, sdf)) = self.rx.try_recv() {
            self.ready.insert(k, sdf);
        }
        if self.next == 0 {
            let Some(sdf) = self.ready.remove(&0) else {
                return RefitStep::Wait;
            };
            solver.set_body(&sdf);
            self.next = 1;
        }
        if self.frames_left > 0 {
            self.frames_left -= 1;
            if let Some(k) = self.walking_stage {
                let j = self.frames_per_stage - self.frames_left;
                self.sub_move(solver, k, j);
                return RefitStep::Stage(k);
            }
            return RefitStep::Step;
        }
        if let Some(from) = self.looping
            && self.next > self.plan.stages()
        {
            self.next = from + 1;
        }
        let k = self.next;
        if k <= self.plan.stages() {
            let keep = self.looping.is_some_and(|from| k > from)
                || self.animate_from.is_some_and(|from| k > from);
            if keep && self.animate_from.is_some() && k >= 2 {
                // Feld zwei Stufen zurück wird nicht mehr gebraucht
                self.ready.remove(&(k - 2));
            }
            let Some(sdf) = self.ready.get(&k) else {
                return RefitStep::Wait;
            };
            if keep {
                // Körper über die Bilder der Stufe stetig bewegen
                self.walking_stage = Some(k);
                self.sub_move(solver, k, 1);
            } else {
                let x = solver.positions();
                let moved = self.plan.carry(k, &x, &self.neighbors);
                solver.set_body(sdf);
                solver.set_positions(&moved);
                // die erste Form des Zyklus braucht der Zyklus wieder
                if self.looping != Some(k) && self.animate_from != Some(k) {
                    self.ready.remove(&k);
                }
                self.walking_stage = None;
                self.shown = None;
            }
            self.frames_left = self.frames_per_stage - 1;
            self.next += 1;
            return RefitStep::Stage(k);
        }
        if self.settle_left > 0 {
            self.settle_left -= 1;
            return RefitStep::Step;
        }
        if self.animate_from.is_some() {
            // Animation zu Ende: Figur bleibt in der letzten Haltung, bis der Aufrufer endet
            return RefitStep::Step;
        }
        RefitStep::Done
    }
}

/// Führt den Stoff im Solver von `old` zu `new` mit (für Tests und Bilder ohne Fenster):
/// je Stufe mitführen, Feld tauschen, `frames_per_stage` Bilder rechnen, danach
/// `settle_frames` Bilder auf der neuen Figur. Liefert das Abstandsfeld der neuen Figur
/// (auf dem gemeinsamen Gitter) oder `None`, wenn die Netze nicht passen.
pub fn refit_solver(
    solver: &mut dyn Solver,
    setup: &SimSetup,
    old: &AvatarData,
    new: &AvatarData,
    frames_per_stage: usize,
    settle_frames: usize,
) -> Option<Sdf> {
    refit_solver_with(
        solver,
        setup,
        RefitPlan::new(old, new)?,
        frames_per_stage,
        settle_frames,
    )
}

/// Wie [`refit_solver`] mit fertigem Plan (etwa mit Requisit, [`RefitPlan::with_prop`]).
pub fn refit_solver_with(
    solver: &mut dyn Solver,
    setup: &SimSetup,
    plan: RefitPlan,
    frames_per_stage: usize,
    settle_frames: usize,
) -> Option<Sdf> {
    if !solver.set_body(&Sdf::far(&plan.grid)) {
        return None;
    }
    let last = plan.stages();
    let mut run = RefitRun::start(plan, setup, frames_per_stage, settle_frames);
    loop {
        match run.tick(solver) {
            RefitStep::Wait => run.wait_for(run.next),
            RefitStep::Step | RefitStep::Stage(_) => solver.step(1, 1.0 / 60.0),
            RefitStep::Done => break,
        }
    }
    Some(run.plan.sdf(last))
}

/// Körperpunkte, die durch den Stoff schauen: Punkte der Hautoberfläche, deren nächste
/// Stoffstelle (innerhalb von 2 cm) auf der Körperseite und ungefähr unter ihnen liegt,
/// also weiter innen als der Körperpunkt selbst. `margin` (m) ist die geduldete Tiefe.
pub fn body_through_cloth(
    avatar: &AvatarData,
    cloth: &[[f32; 4]],
    triangles: &[[u32; 3]],
    margin: f32,
) -> Vec<u32> {
    let pos: Vec<Vec3> = cloth.iter().map(|p| Vec3::from_slice(p)).collect();
    if triangles.is_empty() {
        return Vec::new();
    }
    let grid = TriGrid::new(&pos, triangles, 0.02);
    let normals = avatar.normals();
    let skin: Vec<bool> = {
        let mut s = vec![avatar.parts.is_empty(); avatar.positions.len()];
        for part in &avatar.parts {
            if part.kind != gs_avatar::SurfaceKind::Eye {
                let r = part.first_index as usize..(part.first_index + part.index_count) as usize;
                for &i in &avatar.indices[r] {
                    s[i as usize] = true;
                }
            }
        }
        s
    };
    (0..avatar.positions.len() as u32)
        .into_par_iter()
        .filter(|&i| {
            if !skin[i as usize] {
                return false;
            }
            let p = avatar.positions[i as usize];
            let n = normals[i as usize];
            let c = grid.cell_of(p);
            // (Abstand², Tiefe entlang n, seitlicher Versatz)
            let mut best: Option<(f32, f32, f32)> = None;
            for z in c[2].saturating_sub(1)..=(c[2] + 1).min(grid.dims[2] - 1) {
                for y in c[1].saturating_sub(1)..=(c[1] + 1).min(grid.dims[1] - 1) {
                    for x in c[0].saturating_sub(1)..=(c[0] + 1).min(grid.dims[0] - 1) {
                        let id = x + grid.dims[0] * (y + grid.dims[1] * z);
                        for &k in &grid.items[grid.start[id] as usize..grid.start[id + 1] as usize]
                        {
                            let t = triangles[k as usize];
                            let (a, b, cc) =
                                (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
                            let (v, w) = closest_on_triangle(p, a, b, cc);
                            let q = a + (b - a) * v + (cc - a) * w;
                            let d2 = (q - p).length_squared();
                            if d2 < 0.02 * 0.02 && best.is_none_or(|(bd, _, _)| d2 < bd) {
                                let depth = (q - p).dot(n);
                                let side = ((q - p) - n * depth).length();
                                best = Some((d2, depth, side));
                            }
                        }
                    }
                }
            }
            // Die nächste Stoffstelle muss unter dem Punkt liegen, nicht seitlich daneben:
            // an Saum, Ärmel- und Halsausschnitt liegt der Stoffrand sonst schräg hinter
            // unbedeckter Haut, ohne dass etwas durchschaut.
            best.is_some_and(|(_, depth, side)| depth < -margin && side < (-depth).max(0.004))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gehzyklus_kehrt_zur_ersten_phase_zurueck() {
        let a = gs_avatar::build_mannequin();
        let shift =
            |d: f32| -> Vec<Vec3> { a.positions.iter().map(|p| *p + Vec3::X * d).collect() };
        let cycle = vec![shift(0.04), shift(0.05), shift(0.06)];
        let (plan, from) = RefitPlan::cycle(&a.positions, &cycle, &a).unwrap();
        // Übergang in Stufen bis zur ersten Phase, dann die übrigen Phasen und zurück
        assert_eq!(from, 2);
        assert_eq!(plan.stages(), from + cycle.len());
        assert_eq!(plan.body_at(from), plan.body_at(plan.stages()));
        assert_eq!(plan.body_at(0), a.positions.as_slice());
        assert!(RefitPlan::cycle(&a.positions[1..], &cycle, &a).is_none());
    }
}
