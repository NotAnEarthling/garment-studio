//! Distressing: gewollte Abnutzung eines Schnittteils (Löcher, Destroyed-Stellen mit
//! stehengebliebenen Querfäden, Abrieb, Laufmaschen, ausgefranste Kanten).
//!
//! Alle Formen hängen nur von den Werten der Stelle und ihrem `seed` ab, damit Netz,
//! Simulation und Darstellung dieselbe Form sehen und das Ergebnis wiederholbar ist.
//! Längen in mm, Koordinaten des Teils (y oben). Der Fadenlauf des Teils bestimmt,
//! welche Fäden wo liegen: die Kette läuft in Fadenlaufrichtung, der Schuss quer dazu.

use crate::Vec2;
use crate::geometry::P2;
use serde::{Deserialize, Serialize};

/// Art der Abnutzung.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DistressKind {
    /// Durchgehendes Loch mit ausgefranstem Rand (im Netz ausgeschnitten).
    #[default]
    Hole,
    /// Destroyed: die Kettfäden sind durch, die Schussfäden bleiben als Querfäden stehen
    /// (typisch für Jeans am Knie).
    Destroyed,
    /// Abrieb / Used-Look: der Stoff ist ausgebleicht und dünner, aber geschlossen.
    Abrasion,
    /// Laufmasche: eine Maschenreihe ist aufgegangen, nur die Querfäden bleiben.
    Ladder,
    /// Ausgefranste Kante: am Schnittrand fehlen die kantenparallelen Fäden.
    Fray,
}

impl DistressKind {
    pub const ALL: [DistressKind; 5] = [
        Self::Hole,
        Self::Destroyed,
        Self::Abrasion,
        Self::Ladder,
        Self::Fray,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Hole => "Loch",
            Self::Destroyed => "Destroyed (Querfäden)",
            Self::Abrasion => "Abrieb / Used",
            Self::Ladder => "Laufmasche",
            Self::Fray => "Ausgefranste Kante",
        }
    }
    /// Übliche Größe (Breite, Höhe in mm) beim Setzen mit dem Werkzeug.
    pub fn default_size(self) -> Vec2 {
        match self {
            Self::Hole => [35.0, 28.0],
            Self::Destroyed => [110.0, 45.0],
            Self::Abrasion => [140.0, 110.0],
            Self::Ladder => [2.0, 120.0],
            Self::Fray => [160.0, 12.0],
        }
    }
}

/// Eine Abnutzungsstelle im Teil.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Distress {
    pub id: String,
    pub kind: DistressKind,
    /// Mitte (mm, Koordinaten des Teils)
    pub at: Vec2,
    /// Breite und Höhe der Stelle (mm). Laufmasche: Breite der offenen Reihe und Länge;
    /// Kante: Länge des betroffenen Randes und Tiefe der Fransen.
    pub size: Vec2,
    /// Drehung gegen den Uhrzeigersinn (Grad); Laufmaschen folgen immer der Kette.
    #[serde(default)]
    pub rotation: f64,
    /// Stärke 0 bis 1 (Abrieb: wie weit ausgebleicht; Loch und Destroyed: wie stark
    /// der Rand ausfranst)
    #[serde(default = "one")]
    pub amount: f64,
    /// Zufallszahl für Form und Fäden
    #[serde(default)]
    pub seed: u32,
    /// Nur Loch: Länge der Laufmaschen, die vom Loch ausgehen (mm, 0 = keine; bei
    /// Maschenware wie Feinstrumpf oder Jersey)
    #[serde(default, skip_serializing_if = "is_zero")]
    pub runs: f64,
}

fn one() -> f64 {
    1.0
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// Wie stark ein Stück Stoff durch Abnutzung geschwächt ist (Faktoren, 1 = unverändert).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weakening {
    /// Steifigkeit in Kettrichtung
    pub warp: f64,
    /// Steifigkeit in Schussrichtung
    pub weft: f64,
    pub shear: f64,
    pub bend: f64,
    /// Flächengewicht
    pub mass: f64,
}

impl Weakening {
    pub const NONE: Weakening = Weakening {
        warp: 1.0,
        weft: 1.0,
        shear: 1.0,
        bend: 1.0,
        mass: 1.0,
    };
    fn mul(self, o: Weakening) -> Weakening {
        Weakening {
            warp: self.warp * o.warp,
            weft: self.weft * o.weft,
            shear: self.shear * o.shear,
            bend: self.bend * o.bend,
            mass: self.mass * o.mass,
        }
    }
    /// Mischt zwischen unverändert (t = 0) und `self` (t = 1).
    fn toward(self, t: f64) -> Weakening {
        let t = t.clamp(0.0, 1.0);
        let m = |a: f64| 1.0 + (a - 1.0) * t;
        Weakening {
            warp: m(self.warp),
            weft: m(self.weft),
            shear: m(self.shear),
            bend: m(self.bend),
            mass: m(self.mass),
        }
    }
    fn average(list: &[Weakening]) -> Weakening {
        let n = list.len().max(1) as f64;
        let s = |f: fn(&Weakening) -> f64| list.iter().map(f).sum::<f64>() / n;
        Weakening {
            warp: s(|w| w.warp),
            weft: s(|w| w.weft),
            shear: s(|w| w.shear),
            bend: s(|w| w.bend),
            mass: s(|w| w.mass),
        }
    }
}

/// Destroyed: die Kette ist durch, vom Schuss bleibt gut die Hälfte stehen.
const DESTROYED: Weakening = Weakening {
    warp: 0.02,
    weft: 0.55,
    shear: 0.03,
    bend: 0.08,
    mass: 0.3,
};
/// Laufmasche: quer hält nur noch der lose Faden der aufgegangenen Reihe.
const LADDER: Weakening = Weakening {
    warp: 0.9,
    weft: 0.08,
    shear: 0.1,
    bend: 0.5,
    mass: 0.8,
};
/// Fransen: die kantenparallelen Fäden fehlen (wird je Richtung eingesetzt).
const FRAY_LOST: f64 = 0.03;

/// Gleichmäßig verteilte Zufallszahl 0..1 aus ganzen Zahlen (wiederholbar).
pub fn hash(a: u32, b: u32, c: u32) -> f64 {
    let mut h = a
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(b.wrapping_mul(0x85EB_CA77))
        .wrapping_add(c.wrapping_mul(0xC2B2_AE3D))
        ^ 0x27D4_EB2F;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    h as f64 / u32::MAX as f64
}

/// Weiches Rauschen (Wertrauschen, 0..1) über einer Fläche.
pub fn value_noise(x: f64, y: f64, seed: u32) -> f64 {
    let (xi, yi) = (x.floor(), y.floor());
    let (fx, fy) = (x - xi, y - yi);
    let s = |t: f64| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (s(fx), s(fy));
    let h = |dx: i64, dy: i64| hash((xi as i64 + dx) as u32, (yi as i64 + dy) as u32, seed);
    let a = h(0, 0) + (h(1, 0) - h(0, 0)) * sx;
    let b = h(0, 1) + (h(1, 1) - h(0, 1)) * sx;
    a + (b - a) * sy
}

/// Mehrere Oktaven Rauschen (0..1).
pub fn fbm(x: f64, y: f64, seed: u32) -> f64 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut f = 1.0;
    let mut norm = 0.0;
    for o in 0..4 {
        sum += amp * value_noise(x * f, y * f, seed.wrapping_add(o * 101));
        norm += amp;
        amp *= 0.5;
        f *= 2.03;
    }
    sum / norm
}

/// Kette (Einheitsvektor) eines Teils mit Fadenlauf `grain` (Grad, 0 = senkrecht).
pub fn warp_dir(grain: f64) -> P2 {
    let g = grain.to_radians();
    [g.sin(), g.cos()]
}

/// Lage eines Punkts zur Stelle.
#[derive(Clone, Copy, Debug)]
pub struct Local {
    /// Abstand vom Rand der Form (mm, negativ innen)
    pub edge: f64,
    /// relative Lage: 0 in der Mitte, 1 am Rand
    pub rho: f64,
}

impl Distress {
    pub fn new(id: &str, kind: DistressKind, at: Vec2, seed: u32) -> Self {
        Self {
            id: id.into(),
            kind,
            at,
            size: kind.default_size(),
            rotation: 0.0,
            amount: 1.0,
            seed,
            runs: 0.0,
        }
    }

    fn amount(&self) -> f64 {
        if self.amount.is_finite() {
            self.amount.clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    /// Halbachsen (mm), begrenzt auf sinnvolle Werte.
    fn half(&self) -> [f64; 2] {
        let c = |v: f64| {
            if v.is_finite() {
                v.clamp(0.5, 3000.0)
            } else {
                10.0
            }
        };
        [c(self.size[0]) / 2.0, c(self.size[1]) / 2.0]
    }

    /// Unruhe des Rands (Anteil des Radius): gerissene Löcher sind zackiger.
    fn roughness(&self) -> f64 {
        match self.kind {
            DistressKind::Hole => 0.2,
            DistressKind::Destroyed => 0.12,
            DistressKind::Abrasion => 0.25,
            _ => 0.0,
        }
    }

    /// Randfaktor in Richtung `t` (Winkel in der auf den Kreis normierten Form).
    fn edge_factor(&self, t: f64) -> f64 {
        let amp = self.roughness();
        if amp == 0.0 {
            return 1.0;
        }
        let mut s = 0.0;
        let mut norm = 0.0;
        for k in 2..9u32 {
            let ph = hash(self.seed, k, 7) * std::f64::consts::TAU;
            let a = hash(self.seed, k, 13) / k as f64;
            s += a * (k as f64 * t + ph).sin();
            norm += a;
        }
        1.0 + amp * s / norm.max(1e-9)
    }

    fn rot(&self) -> (f64, f64) {
        let r = if self.rotation.is_finite() {
            self.rotation.to_radians()
        } else {
            0.0
        };
        (r.cos(), r.sin())
    }

    /// Punkt in Koordinaten der Form (x entlang Breite, y entlang Höhe).
    fn to_local(&self, p: Vec2) -> P2 {
        let (c, s) = self.rot();
        let d = [p[0] - self.at[0], p[1] - self.at[1]];
        [d[0] * c + d[1] * s, -d[0] * s + d[1] * c]
    }

    fn local_to_piece(&self, l: P2) -> P2 {
        let (c, s) = self.rot();
        [
            self.at[0] + l[0] * c - l[1] * s,
            self.at[1] + l[0] * s + l[1] * c,
        ]
    }

    /// Lage eines Punkts zur (unregelmäßigen) Ellipse der Stelle.
    pub fn locate(&self, p: Vec2) -> Local {
        let [a, b] = self.half();
        let l = self.to_local(p);
        let (nx, ny) = (l[0] / a, l[1] / b);
        let r0 = nx.hypot(ny);
        let t = ny.atan2(nx);
        let e = self.edge_factor(t);
        let rho = r0 / e;
        // Radius der Form in Richtung des Punkts (mm)
        let len = l[0].hypot(l[1]);
        let edge_r = if r0 > 1e-9 { len / rho } else { a.min(b) * e };
        Local {
            edge: (rho - 1.0) * edge_r,
            rho,
        }
    }

    /// Rand der Form als Vieleck (Punkte etwa `step` mm auseinander), gegen den
    /// Uhrzeigersinn.
    pub fn outline(&self, step: f64) -> Vec<P2> {
        let [a, b] = self.half();
        let perim = std::f64::consts::PI * (3.0 * (a + b) - ((3.0 * a + b) * (a + 3.0 * b)).sqrt());
        let n = ((perim / step.max(0.5)).ceil() as usize).clamp(10, 400);
        (0..n)
            .map(|i| {
                let t = i as f64 / n as f64 * std::f64::consts::TAU;
                let e = self.edge_factor(t);
                self.local_to_piece([a * t.cos() * e, b * t.sin() * e])
            })
            .collect()
    }

    /// Schneidet die Stelle ein Loch ins Netz?
    pub fn cuts_hole(&self) -> bool {
        self.kind == DistressKind::Hole
    }

    /// Laufmaschen dieser Stelle: Startpunkt, Richtung (Einheitsvektor entlang der
    /// Kette), Länge und Breite (mm).
    pub fn ladders(&self, grain: f64) -> Vec<(P2, P2, f64, f64)> {
        let w = warp_dir(grain);
        match self.kind {
            DistressKind::Ladder => {
                let len = self.size[1].clamp(1.0, 3000.0);
                let width = self.size[0].clamp(0.5, 20.0);
                let start = [self.at[0] - w[0] * len / 2.0, self.at[1] - w[1] * len / 2.0];
                vec![(start, w, len, width)]
            }
            DistressKind::Hole if self.runs > 0.0 && self.runs.is_finite() => {
                // ein bis drei Maschen laufen nach oben und unten aus dem Loch
                let runs = self.runs.min(3000.0);
                let count = 1 + (hash(self.seed, 1, 99) * 2.99) as u32;
                let f = [w[1], -w[0]];
                let [a, b] = self.half();
                let across = a.min(b) * 0.7;
                let mut out = Vec::new();
                for k in 0..count {
                    let off = (hash(self.seed, k, 5) - 0.5) * 2.0 * across;
                    for (dir, salt) in [(1.0, 11), (-1.0, 23)] {
                        let len = runs * (0.45 + 0.55 * hash(self.seed, k, salt));
                        let d = [w[0] * dir, w[1] * dir];
                        let base = [self.at[0] + f[0] * off, self.at[1] + f[1] * off];
                        out.push((base, d, len, 1.4 + 0.6 * hash(self.seed, k, salt + 1)));
                    }
                }
                out
            }
            _ => Vec::new(),
        }
    }

    /// Lage eines Punkts zu den Laufmaschen: (Abstand quer zur Mitte der Masche in mm,
    /// Breite, Anteil der Länge 0..1), die nächstgelegene zuerst.
    pub fn ladder_hit(&self, p: Vec2, grain: f64) -> Option<(f64, f64, f64)> {
        let mut best: Option<(f64, f64, f64)> = None;
        for (start, d, len, width) in self.ladders(grain) {
            let q = [p[0] - start[0], p[1] - start[1]];
            let along = q[0] * d[0] + q[1] * d[1];
            if !(0.0..=len).contains(&along) {
                continue;
            }
            let across = (q[0] * d[1] - q[1] * d[0]).abs();
            if across <= width && best.is_none_or(|b| across < b.0) {
                best = Some((across, width, along / len));
            }
        }
        best
    }

    /// Schwächung des Stoffs an einem Punkt. `edge` liefert Abstand (mm) und Richtung
    /// (Einheitsvektor) der nächsten Schnittkante des Teils.
    pub fn weakening_at(&self, p: Vec2, grain: f64, edge: &dyn Fn(P2) -> (f64, P2)) -> Weakening {
        let amt = self.amount();
        match self.kind {
            DistressKind::Hole => match self.ladder_hit(p, grain) {
                Some((across, w, _)) if across < w / 2.0 => LADDER,
                _ => Weakening::NONE,
            },
            DistressKind::Ladder => match self.ladder_hit(p, grain) {
                Some((across, w, _)) if across < w / 2.0 => LADDER,
                _ => Weakening::NONE,
            },
            DistressKind::Destroyed => {
                let l = self.locate(p);
                // weicher Übergang über 2 mm am Rand
                let t = ((-l.edge + 1.0) / 2.0).clamp(0.0, 1.0);
                DESTROYED.toward(t)
            }
            DistressKind::Abrasion => {
                let l = self.locate(p);
                let t = ((1.0 - l.rho) / 0.35).clamp(0.0, 1.0) * amt;
                Weakening {
                    warp: 0.75,
                    weft: 0.75,
                    shear: 0.7,
                    bend: 0.55,
                    mass: 0.85,
                }
                .toward(t)
            }
            DistressKind::Fray => {
                let Some(depth) = self.fray_depth(p, edge) else {
                    return Weakening::NONE;
                };
                let (d, dir) = edge(p);
                if d > depth {
                    return Weakening::NONE;
                }
                let w = warp_dir(grain);
                let parallel_warp =
                    (dir[0] * w[0] + dir[1] * w[1]).abs() > std::f64::consts::FRAC_1_SQRT_2;
                let mut k = Weakening {
                    warp: 1.0,
                    weft: 1.0,
                    shear: 0.05,
                    bend: 0.3,
                    mass: 0.5,
                };
                if parallel_warp {
                    k.warp = FRAY_LOST;
                } else {
                    k.weft = FRAY_LOST;
                }
                k.toward(amt.max(0.2))
            }
        }
    }

    /// Fransentiefe am Punkt (mm), wenn er im betroffenen Randstück liegt.
    pub fn fray_depth(&self, p: Vec2, edge: &dyn Fn(P2) -> (f64, P2)) -> Option<f64> {
        if self.kind != DistressKind::Fray {
            return None;
        }
        let reach = self.size[0].clamp(1.0, 5000.0) / 2.0;
        let depth = self.size[1].clamp(0.5, 100.0);
        let d = (p[0] - self.at[0]).hypot(p[1] - self.at[1]);
        if d > reach + depth {
            return None;
        }
        let (e, _) = edge(p);
        if e > depth {
            return None;
        }
        // Tiefe schwankt je Stelle etwas und läuft an den Enden aus
        let fade = ((reach + depth - d) / depth.max(1.0)).clamp(0.0, 1.0);
        Some(depth * fade)
    }

    /// Grober Umkreis der Wirkung (Mitte, Radius in mm), für schnelle Vorauswahl.
    pub fn reach(&self, grain: f64) -> (P2, f64) {
        let [a, b] = self.half();
        let mut r = a.max(b) * (1.0 + self.roughness()) + 6.0;
        for (s, d, len, w) in self.ladders(grain) {
            let end = [s[0] + d[0] * len, s[1] + d[1] * len];
            for q in [s, end] {
                r = r.max((q[0] - self.at[0]).hypot(q[1] - self.at[1]) + w);
            }
        }
        if self.kind == DistressKind::Fray {
            r = self.size[0].clamp(1.0, 5000.0) / 2.0 + self.size[1].clamp(0.5, 100.0) + 1.0;
        }
        (self.at, r)
    }
}

/// Schwächung eines Dreiecks (Mittel über Punkte im Dreieck), damit auch schmale
/// Stellen wie Laufmaschen anteilig wirken.
pub fn triangle_weakening(
    list: &[Distress],
    tri: [P2; 3],
    grain: f64,
    edge: &dyn Fn(P2) -> (f64, P2),
) -> Weakening {
    if list.is_empty() {
        return Weakening::NONE;
    }
    let c = [
        (tri[0][0] + tri[1][0] + tri[2][0]) / 3.0,
        (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0,
    ];
    let rad = tri
        .iter()
        .map(|q| (q[0] - c[0]).hypot(q[1] - c[1]))
        .fold(0.0, f64::max);
    let near: Vec<&Distress> = list
        .iter()
        .filter(|d| {
            let (m, r) = d.reach(grain);
            (m[0] - c[0]).hypot(m[1] - c[1]) <= r + rad
        })
        .collect();
    if near.is_empty() {
        return Weakening::NONE;
    }
    // Rasterpunkte im Dreieck (Schwerpunktkoordinaten, Stufe 4: 15 Punkte)
    const N: usize = 4;
    let mut samples = Vec::with_capacity(15);
    for i in 0..=N {
        for j in 0..=N - i {
            let k = N - i - j;
            let (a, b, g) = (
                i as f64 / N as f64,
                j as f64 / N as f64,
                k as f64 / N as f64,
            );
            let p = [
                a * tri[0][0] + b * tri[1][0] + g * tri[2][0],
                a * tri[0][1] + b * tri[1][1] + g * tri[2][1],
            ];
            let w = near.iter().fold(Weakening::NONE, |acc, d| {
                acc.mul(d.weakening_at(p, grain, edge))
            });
            samples.push(w);
        }
    }
    Weakening::average(&samples)
}

/// Abstand und Richtung der nächsten Kante eines Vielecks.
pub fn nearest_edge_dir(poly: &[P2], p: P2) -> (f64, P2) {
    nearest_free_edge_dir(poly, &[], p)
}

/// Wie [`nearest_edge_dir`], aber nur über die offenen Abschnitte: `free[i]` gilt für
/// den Abschnitt, der an `poly[i]` endet. Leer = alle offen. Genähte Kanten fransen
/// nicht aus, die Naht hält die Fäden.
pub fn nearest_free_edge_dir(poly: &[P2], free: &[bool], p: P2) -> (f64, P2) {
    let n = poly.len();
    let all = free.len() != n || !free.iter().any(|&f| f);
    let mut best = (f64::INFINITY, [1.0, 0.0]);
    for i in 0..n {
        if !all && !free[i] {
            continue;
        }
        let a = poly[(i + n - 1) % n];
        let b = poly[i];
        let d = [b[0] - a[0], b[1] - a[1]];
        let l2 = d[0] * d[0] + d[1] * d[1];
        if l2 <= 1e-18 {
            continue;
        }
        let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0);
        let q = [a[0] + d[0] * t, a[1] + d[1] * t];
        let dist = (p[0] - q[0]).hypot(p[1] - q[1]);
        if dist < best.0 {
            let l = l2.sqrt();
            best = (dist, [d[0] / l, d[1] / l]);
        }
    }
    best
}

/// Feines Polygon der Kontur eines Teils und je Abschnitt, ob seine Kante offen ist
/// (keine Naht). Abschnitt `i` endet an Punkt `i`, wie in [`nearest_free_edge_dir`].
pub fn free_outline(project: &crate::Project, piece: &crate::Piece) -> (Vec<P2>, Vec<bool>) {
    let sewn: Vec<bool> = (0..piece.outline.len())
        .map(|e| {
            project.seams.iter().any(|s| {
                s.a.iter()
                    .chain(s.b.iter())
                    .any(|side| side.piece_id == piece.id && side.edge == e)
            })
        })
        .collect();
    let mut poly = Vec::new();
    let mut edge_of = Vec::new();
    for i in 0..piece.outline.len() {
        let c = crate::geometry::edge_control_points(&piece.outline, i);
        let k = if crate::geometry::is_straight(&c) {
            1
        } else {
            16
        };
        for s in 0..k {
            poly.push(crate::geometry::bezier(&c, s as f64 / k as f64));
            edge_of.push(i);
        }
    }
    let n = poly.len();
    // Abschnitt i läuft von Punkt i-1 nach i und gehört zur Kante von Punkt i-1
    let free = (0..n).map(|i| !sewn[edge_of[(i + n - 1) % n]]).collect();
    (poly, free)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rand_der_form_liegt_bei_rho_eins() {
        let d = Distress::new("d", DistressKind::Hole, [10.0, 20.0], 3);
        for q in d.outline(2.0) {
            let l = d.locate(q);
            assert!((l.rho - 1.0).abs() < 1e-6, "{}", l.rho);
            assert!(l.edge.abs() < 1e-6);
        }
        assert!(d.locate([10.0, 20.0]).edge < -5.0);
        assert!(d.locate([200.0, 20.0]).edge > 100.0);
    }

    #[test]
    fn destroyed_laesst_den_schuss_stehen() {
        let d = Distress::new("d", DistressKind::Destroyed, [0.0, 0.0], 1);
        let edge = |_: P2| (1000.0, [1.0, 0.0]);
        let w = d.weakening_at([0.0, 0.0], 0.0, &edge);
        assert!(w.warp < 0.05 && w.weft > 0.5);
        let out = d.weakening_at([500.0, 0.0], 0.0, &edge);
        assert_eq!(out, Weakening::NONE);
    }

    #[test]
    fn schmale_laufmasche_wirkt_anteilig() {
        let d = Distress::new("d", DistressKind::Ladder, [0.0, 0.0], 1);
        let edge = |_: P2| (1000.0, [1.0, 0.0]);
        let tri = [[-5.0, -5.0], [5.0, -5.0], [0.0, 5.0]];
        let w = triangle_weakening(&[d], tri, 0.0, &edge);
        assert!(w.weft < 1.0 && w.weft > LADDER.weft, "{w:?}");
    }

    #[test]
    fn ausfransen_nur_am_rand() {
        let mut d = Distress::new("d", DistressKind::Fray, [0.0, 0.0], 1);
        d.size = [100.0, 10.0];
        // Kante liegt waagerecht bei y = 0 (Saum), Kette senkrecht
        let edge = |p: P2| (p[1].abs(), [1.0, 0.0]);
        let at_hem = d.weakening_at([0.0, 3.0], 0.0, &edge);
        assert!(at_hem.weft < 0.1 && at_hem.warp == 1.0, "{at_hem:?}");
        assert_eq!(d.weakening_at([0.0, 30.0], 0.0, &edge), Weakening::NONE);
    }
}
