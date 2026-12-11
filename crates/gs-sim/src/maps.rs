//! Auswertungskarten: Dehnung, Spannung, Druck auf die Figur und Passform.
//!
//! Alles wird aus einem Simulationsstand (Punktlagen) und dem [`SimSetup`] berechnet,
//! ohne den Solver zu ändern. Die Rechnung ist rein sequenziell und hängt nur von der
//! Reihenfolge der Listen im Setup ab, ist also bitgleich wiederholbar.
//!
//! - **Dehnung** je Dreieck in vier Richtungen (Kette, Schuss, schräg rechts und
//!   links) als Länge im Verhältnis zur Ruhelänge (1,0 = ungedehnt).
//! - **Spannung** je Dreieck: größte Hauptspannung aus Kette, Schuss und Schub (kPa),
//!   Zugkraft je Meter geteilt durch die Stoffdicke. Druckspannung zählt nicht
//!   (Stoff weicht unter Druck in Falten aus).
//! - **Druck** je Punkt: Kraft, mit der der Stoff an dieser Stelle auf die Figur
//!   drückt, je Fläche (kPa). Aus dem Kräftegleichgewicht: Zug der Membran plus
//!   Gewicht, Anteil entlang der Körpernormale nach innen.
//! - **Passform** je Dreieck in drei Stufen (passt, eng, nicht tragbar) aus Druck und
//!   Spannung an Stellen mit Körperkontakt, mit Flächenanteil und Zahl der Stellen.

use crate::setup::SimSetup;
use glam::Vec3;
use gs_avatar::Sdf;

/// Richtungen der Dehnungskarte.
pub const DIRECTIONS: [&str; 4] = ["Kette", "Schuss", "Schräg rechts", "Schräg links"];

/// Abstand zur Figur (m) über dem Kollisionsabstand, bis zu dem ein Punkt als
/// anliegend gilt.
pub const CONTACT_TOLERANCE: f32 = 0.002;

/// Dicke, falls ein Stoff keine hat (m).
const MIN_THICKNESS: f32 = 0.0002;

/// Ergebnis der Auswertung eines Simulationsstands.
#[derive(Clone, Debug, Default)]
pub struct Evaluation {
    /// Dehnung je Dreieck (Index wie `SimSetup::triangles`): Kette, Schuss, schräg
    /// rechts, schräg links als Verhältnis zur Ruhelänge
    pub strain: Vec<[f32; 4]>,
    /// Dehngrenze des Stoffs je Dreieck (Anteil, 0,1 = 10 %)
    pub strain_limit: Vec<f32>,
    /// größte Hauptspannung je Dreieck (kPa)
    pub stress: Vec<f32>,
    /// Ruhefläche je Dreieck (m²)
    pub area: Vec<f32>,
    /// Druck auf die Figur je Punkt (kPa)
    pub pressure: Vec<f32>,
    /// liegt der Punkt an der Figur an?
    pub contact: Vec<bool>,
}

/// Stufe der Passformkarte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fit {
    Ok,
    Tight,
    CantWear,
}

/// Schwellen der Passformkarte. Ein Dreieck mit Körperkontakt ist „eng“, wenn
/// Druck oder Spannung die erste Schwelle erreichen, und „nicht tragbar“ ab der
/// zweiten.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitThresholds {
    pub tight_pressure: f32,
    pub cant_pressure: f32,
    pub tight_stress: f32,
    pub cant_stress: f32,
}

impl Default for FitThresholds {
    fn default() -> Self {
        // Druck: bis etwa 2 kPa gilt Kleidung in der Bekleidungsphysiologie als
        // angenehm, ab etwa 4 kPa als unangenehm.
        FitThresholds {
            tight_pressure: 2.0,
            cant_pressure: 4.0,
            tight_stress: 35.0,
            cant_stress: 45.0,
        }
    }
}

/// Zusammenfassung der Passformkarte.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FitSummary {
    /// Stufe je Dreieck
    pub class: Vec<Option<Fit>>,
    /// Flächenanteil (0 bis 1) und Zahl zusammenhängender Stellen: eng, nicht tragbar
    pub tight_share: f32,
    pub tight_spots: usize,
    pub cant_share: f32,
    pub cant_spots: usize,
}

/// Wertet einen Simulationsstand aus. `x`: Punktlagen (x, y, z, inverse Masse),
/// `gravity`: Erdbeschleunigung (m/s²).
pub fn evaluate(setup: &SimSetup, x: &[[f32; 4]], sdf: &Sdf, gravity: f32) -> Evaluation {
    let nt = setup.triangles.len();
    let n = setup.count;
    let mut ev = Evaluation {
        strain: vec![[1.0; 4]; nt],
        strain_limit: vec![0.1; nt],
        stress: vec![0.0; nt],
        area: vec![0.0; nt],
        pressure: vec![0.0; n],
        contact: vec![false; n],
    };
    let p = |v: u32| Vec3::from_slice(&x[v as usize][..3]);
    // Kräfte der Membran je Punkt (N)
    let mut force = vec![Vec3::ZERO; n];
    let mut vertex_area = vec![0.0f32; n];
    let sqrt_half = std::f32::consts::FRAC_1_SQRT_2;
    for (m, t) in setup.membranes.iter().enumerate() {
        let ti = t[3] as usize;
        let d = setup.membrane_inv[m];
        let prm = setup.membrane_params[m];
        let lim = setup.membrane_limits[m];
        let det = d[0] * d[3] - d[1] * d[2];
        if det.abs() < 1e-20 {
            continue;
        }
        let area = 0.5 / det.abs();
        ev.area[ti] = area;
        ev.strain_limit[ti] = lim[0];
        for &v in &t[..3] {
            vertex_area[v as usize] += area / 3.0;
        }
        let (e1, e2) = (p(t[1]) - p(t[0]), p(t[2]) - p(t[0]));
        let f0 = e1 * d[0] + e2 * d[2];
        let f1 = e1 * d[1] + e2 * d[3];
        let (l0, l1) = (f0.length(), f1.length());
        ev.strain[ti] = [
            l0,
            l1,
            ((f0 + f1) * sqrt_half).length(),
            ((f0 - f1) * sqrt_half).length(),
        ];
        if l0 < 1e-9 || l1 < 1e-9 {
            continue;
        }
        let (n0, n1) = (f0 / l0, f1 / l1);
        // Steifigkeit je Meter (N/m) aus der Nachgiebigkeit α = 1/(E·A), mit der
        // Versteifung über der Dehngrenze wie im Solver
        let stiff = |c: f32, alpha: f32| {
            let mut k = 1.0 / (alpha.max(1e-20) * area);
            if c > lim[0] {
                let s = ((c - lim[0]) / (0.5 * lim[0])).clamp(0.0, 1.0);
                k *= 1.0 + s * (lim[1] - 1.0);
            }
            k
        };
        let (c0, c1, cs) = (l0 - 1.0, l1 - 1.0, n0.dot(n1));
        let (k0, k1, ks) = (stiff(c0, prm[0]), stiff(c1, prm[1]), stiff(0.0, prm[2]));
        // Spannungen (N/m): nur Zug längs der Fäden, Schub beidseitig
        let (sw, sf, tau) = (k0 * c0.max(0.0), k1 * c1.max(0.0), ks * cs);
        let mid = 0.5 * (sw + sf);
        let rad = (0.25 * (sw - sf) * (sw - sf) + tau * tau).sqrt();
        let thickness = setup.contact[t[0] as usize][0].max(MIN_THICKNESS);
        ev.stress[ti] = (mid + rad).max(0.0) / thickness / 1000.0;
        // Kräfte auf die Punkte: F = −(C/α)·∇C, wie die Bedingungen im Solver
        for (c, g0, g1, k) in [
            (c0, n0, Vec3::ZERO, k0),
            (c1, Vec3::ZERO, n1, k1),
            (cs, (n1 - n0 * cs) / l0, (n0 - n1 * cs) / l1, ks),
        ] {
            let gb = g0 * d[0] + g1 * d[1];
            let gc = g0 * d[2] + g1 * d[3];
            let ga = -(gb + gc);
            let s = -c * k * area;
            force[t[0] as usize] += ga * s;
            force[t[1] as usize] += gb * s;
            force[t[2] as usize] += gc * s;
        }
    }
    // Gewicht
    for (i, f) in force.iter_mut().enumerate() {
        let w = setup.free_inv_mass[i];
        if w > 0.0 {
            f.y -= gravity / w;
        }
    }
    // Verschweißte Nahtpunkte liegen aufeinander und tragen gemeinsam.
    for g in setup.weld_offsets.windows(2) {
        let ms = &setup.weld_members[g[0] as usize..g[1] as usize];
        let (mut f, mut a) = (Vec3::ZERO, 0.0);
        for &m in ms {
            f += force[m as usize];
            a += vertex_area[m as usize];
        }
        for &m in ms {
            force[m as usize] = f;
            vertex_area[m as usize] = a;
        }
    }
    for i in 0..n {
        let q = Vec3::from_slice(&x[i][..3]);
        let gap = sdf.value(q) - setup.contact[i][0] - setup.contact[i][2];
        if gap > CONTACT_TOLERANCE {
            continue;
        }
        ev.contact[i] = true;
        let normal = sdf.gradient(q);
        let push = -force[i].dot(normal);
        if push > 0.0 && vertex_area[i] > 0.0 {
            ev.pressure[i] = push / vertex_area[i] / 1000.0;
        }
    }
    smooth_pressure(setup, &mut ev.pressure);
    ev
}

/// Einmal über die Nachbarn mitteln: die Kräfte einzelner Punkte schwanken mit dem
/// Netz, die Karte soll die Fläche zeigen.
fn smooth_pressure(setup: &SimSetup, pressure: &mut [f32]) {
    let n = pressure.len();
    let mut sum = pressure.to_vec();
    let mut cnt = vec![1.0f32; n];
    for t in &setup.triangles {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (a, b) = (a as usize, b as usize);
            sum[a] += pressure[b];
            sum[b] += pressure[a];
            cnt[a] += 1.0;
            cnt[b] += 1.0;
        }
    }
    for i in 0..n {
        pressure[i] = sum[i] / cnt[i];
    }
}

impl Evaluation {
    /// Dehnung je Dreieck als Verhältnis, größter Wert der eingeschalteten Richtungen.
    pub fn strain_of(&self, t: usize, directions: [bool; 4]) -> f32 {
        let mut s = 0.0f32;
        for (k, on) in directions.iter().enumerate() {
            if *on {
                s = s.max(self.strain[t][k]);
            }
        }
        if s == 0.0 { 1.0 } else { s }
    }

    /// Mittlerer Druck je Dreieck (kPa).
    pub fn pressure_of(&self, tri: [u32; 3]) -> f32 {
        tri.iter().map(|&v| self.pressure[v as usize]).sum::<f32>() / 3.0
    }

    /// Spannung je Punkt: Mittel der angrenzenden Dreiecke nach Fläche (verschweißte
    /// Nahtpunkte gemeinsam). Glättet einzelne Ausreißer an Nähten und Ecken.
    pub fn vertex_stress(&self, setup: &SimSetup) -> Vec<f32> {
        let n = setup.count;
        let (mut sum, mut w) = (vec![0.0f32; n], vec![0.0f32; n]);
        for (t, tri) in setup.triangles.iter().enumerate() {
            for &v in tri {
                sum[v as usize] += self.stress[t] * self.area[t];
                w[v as usize] += self.area[t];
            }
        }
        for g in setup.weld_offsets.windows(2) {
            let ms = &setup.weld_members[g[0] as usize..g[1] as usize];
            let (s, a) = ms.iter().fold((0.0, 0.0), |(s, a), &m| {
                (s + sum[m as usize], a + w[m as usize])
            });
            for &m in ms {
                sum[m as usize] = s;
                w[m as usize] = a;
            }
        }
        (0..n)
            .map(|v| if w[v] > 0.0 { sum[v] / w[v] } else { 0.0 })
            .collect()
    }

    /// Passformkarte: Stufe je Dreieck, Flächenanteile und zusammenhängende Stellen.
    /// Bewertet werden geglättete Werte (Mittel der drei Punkte); Stellen unter
    /// [`MIN_SPOT_AREA`] zählen nicht.
    pub fn fit(&self, setup: &SimSetup, th: &FitThresholds) -> FitSummary {
        let nt = setup.triangles.len();
        let mut class = vec![None; nt];
        let vstress = self.vertex_stress(setup);
        for (t, tri) in setup.triangles.iter().enumerate() {
            if self.area[t] == 0.0 {
                continue;
            }
            let touching = tri.iter().filter(|&&v| self.contact[v as usize]).count() >= 2;
            let c = if !touching {
                Fit::Ok
            } else {
                let pr = self.pressure_of(*tri);
                let st = tri.iter().map(|&v| vstress[v as usize]).sum::<f32>() / 3.0;
                if pr >= th.cant_pressure || st >= th.cant_stress {
                    Fit::CantWear
                } else if pr >= th.tight_pressure || st >= th.tight_stress {
                    Fit::Tight
                } else {
                    Fit::Ok
                }
            };
            class[t] = Some(c);
        }
        let mut out = FitSummary::default();
        let total: f32 = self.area.iter().sum();
        // erst die nicht tragbaren Stellen: kleine werden zu „eng“, dann kleine enge zu „passt“
        for (want, lower) in [(Fit::CantWear, Fit::Tight), (Fit::Tight, Fit::Ok)] {
            let spots = spots(setup, &class, want);
            let mut count = 0;
            let mut area = 0.0;
            for tris in spots {
                let a: f32 = tris.iter().map(|&t| self.area[t]).sum();
                if a < MIN_SPOT_AREA {
                    for t in tris {
                        class[t] = Some(lower);
                    }
                } else {
                    count += 1;
                    area += a;
                }
            }
            match want {
                Fit::CantWear => {
                    out.cant_spots = count;
                    out.cant_share = area / total.max(1e-12);
                }
                _ => {
                    out.tight_spots = count;
                    out.tight_share = area / total.max(1e-12);
                }
            }
        }
        out.class = class;
        out
    }
}

/// Kleinste Fläche einer gezählten Stelle der Passformkarte (m², 4 cm²).
pub const MIN_SPOT_AREA: f32 = 4e-4;

/// Zusammenhängende Stellen einer Stufe (Dreiecke, die einen Punkt oder
/// verschweißte Nahtpunkte teilen), je Stelle die Dreiecke in aufsteigender Folge.
fn spots(setup: &SimSetup, class: &[Option<Fit>], want: Fit) -> Vec<Vec<usize>> {
    let n = setup.count;
    let mut parent: Vec<u32> = (0..n as u32).collect();
    fn find(p: &mut [u32], mut i: u32) -> u32 {
        while p[i as usize] != i {
            p[i as usize] = p[p[i as usize] as usize];
            i = p[i as usize];
        }
        i
    }
    let union = |p: &mut Vec<u32>, a: u32, b: u32| {
        let (ra, rb) = (find(p, a), find(p, b));
        if ra != rb {
            let (lo, hi) = (ra.min(rb), ra.max(rb));
            p[hi as usize] = lo;
        }
    };
    let mut used = vec![false; n];
    for (t, tri) in setup.triangles.iter().enumerate() {
        if class[t] != Some(want) {
            continue;
        }
        union(&mut parent, tri[0], tri[1]);
        union(&mut parent, tri[1], tri[2]);
        for &v in tri {
            used[v as usize] = true;
        }
    }
    for g in setup.weld_offsets.windows(2) {
        let ms = &setup.weld_members[g[0] as usize..g[1] as usize];
        let on: Vec<u32> = ms.iter().copied().filter(|&m| used[m as usize]).collect();
        for w in on.windows(2) {
            union(&mut parent, w[0], w[1]);
        }
    }
    // Wurzel -> Nummer der Stelle, in der Reihenfolge des ersten Dreiecks
    let mut index = vec![u32::MAX; n];
    let mut out: Vec<Vec<usize>> = Vec::new();
    for (t, tri) in setup.triangles.iter().enumerate() {
        if class[t] != Some(want) {
            continue;
        }
        let r = find(&mut parent, tri[0]) as usize;
        if index[r] == u32::MAX {
            index[r] = out.len() as u32;
            out.push(Vec::new());
        }
        out[index[r] as usize].push(t);
    }
    out
}

/// Farbstufen der Karten von niedrig nach hoch (sRGB).
pub const MAP_COLORS: [[u8; 3]; 8] = [
    [70, 140, 245],
    [40, 205, 240],
    [45, 225, 180],
    [80, 215, 70],
    [240, 230, 40],
    [250, 160, 30],
    [245, 90, 30],
    [225, 25, 30],
];

/// Farbe für einen Wert `t` von 0 bis 1. `stepped`: in acht Stufen statt
/// fließend. Unter `white_below` (Anteil) wird die Farbe zu Weiß ausgeblendet.
pub fn map_color(t: f32, stepped: bool, white_below: f32) -> [u8; 3] {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let last = (MAP_COLORS.len() - 1) as f32;
    let c = if stepped {
        let k = ((t * MAP_COLORS.len() as f32) as usize).min(MAP_COLORS.len() - 1);
        if t < white_below {
            return [250, 250, 250];
        }
        MAP_COLORS[k].map(|v| v as f32)
    } else {
        let f = t * last;
        let k = (f.floor() as usize).min(MAP_COLORS.len() - 2);
        let u = f - k as f32;
        let (a, b) = (MAP_COLORS[k], MAP_COLORS[k + 1]);
        [0, 1, 2].map(|i| a[i] as f32 + (b[i] as f32 - a[i] as f32) * u)
    };
    let fade = if white_below > 0.0 && !stepped {
        (t / white_below).clamp(0.0, 1.0)
    } else {
        1.0
    };
    [0, 1, 2].map(|i| (250.0 + (c[i] - 250.0) * fade).round() as u8)
}

/// Welche Karte gezeigt wird.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MapKind {
    #[default]
    None,
    Strain,
    Stress,
    Fit,
    Pressure,
}

/// Einstellungen der Karten.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapSettings {
    pub kind: MapKind,
    /// Dehnung: oberes Ende der Skala (1,2 = 120 %)
    pub strain_range: f32,
    /// Dehnung: Skala je Stoff aus seiner Dehngrenze statt einer für alle
    pub strain_per_fabric: bool,
    /// Dehnung: Kette, Schuss, schräg rechts, schräg links
    pub directions: [bool; 4],
    /// in Stufen statt fließend (unterste Stufe weiß)
    pub stepped: bool,
    /// Spannung: oberes Ende der Skala (kPa)
    pub stress_max: f32,
    /// Druck: oberes Ende der Skala (kPa)
    pub pressure_max: f32,
    pub fit: FitThresholds,
    /// Darstellung auf dem Stoff: Fläche, Netzlinien oder Punkte
    pub style: MapStyle,
}

/// Darstellung einer Karte auf dem Stoff.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MapStyle {
    /// eingefärbte Fläche
    #[default]
    Surface,
    /// Netzlinien in den Farben der Karte über hellem Stoff
    Mesh,
    /// Punkte in den Farben der Karte über hellem Stoff
    Points,
}

impl Default for MapSettings {
    fn default() -> Self {
        MapSettings {
            kind: MapKind::None,
            strain_range: 1.2,
            strain_per_fabric: false,
            directions: [true; 4],
            stepped: false,
            stress_max: 100.0,
            pressure_max: 5.0,
            fit: FitThresholds::default(),
            style: MapStyle::Surface,
        }
    }
}

impl MapSettings {
    /// Oberes Ende der Dehnungsskala für ein Dreieck: global oder aus der Dehngrenze
    /// seines Stoffs (Grenze doppelt, 10 % Grenze ergibt 120 %).
    pub fn strain_top(&self, limit: f32) -> f32 {
        if self.strain_per_fabric {
            1.0 + 2.0 * limit.max(0.01)
        } else {
            self.strain_range.max(1.001)
        }
    }
}

/// Farben je Stoffpunkt für Dehnung, Spannung und Passform (Mittel der
/// angrenzenden Dreiecke, nach Fläche gewichtet). `None` für Karten, die auf der
/// Figur liegen (Druck) oder wenn keine gewählt ist.
pub fn cloth_colors(
    setup: &SimSetup,
    ev: &Evaluation,
    fit: Option<&FitSummary>,
    s: &MapSettings,
) -> Option<Vec<[u8; 3]>> {
    if s.kind == MapKind::Pressure {
        return None;
    }
    vertex_colors(setup, ev, fit, s)
}

/// Farben je Stoffpunkt für jede Karte, auch Druck (Wert am Stoffpunkt). Für die
/// Schnittansicht, Netzlinien und Punkte.
pub fn vertex_colors(
    setup: &SimSetup,
    ev: &Evaluation,
    fit: Option<&FitSummary>,
    s: &MapSettings,
) -> Option<Vec<[u8; 3]>> {
    let n = setup.count;
    let value: Vec<f32> = match s.kind {
        MapKind::None => return None,
        MapKind::Pressure => {
            let top = s.pressure_max.max(1e-3);
            return Some(
                ev.pressure
                    .iter()
                    .map(|p| map_color(p / top, false, 0.08))
                    .collect(),
            );
        }
        MapKind::Strain => (0..setup.triangles.len())
            .map(|t| {
                let top = s.strain_top(ev.strain_limit[t]);
                (ev.strain_of(t, s.directions) - 1.0) / (top - 1.0)
            })
            .collect(),
        MapKind::Stress => ev
            .stress
            .iter()
            .map(|v| v / s.stress_max.max(1e-3))
            .collect(),
        MapKind::Fit => {
            let f = fit?;
            f.class
                .iter()
                .map(|c| match c {
                    Some(Fit::CantWear) => 1.0,
                    Some(Fit::Tight) => 0.5,
                    _ => 0.0,
                })
                .collect()
        }
    };
    let mut sum = vec![0.0f32; n];
    let mut weight = vec![0.0f32; n];
    for (t, tri) in setup.triangles.iter().enumerate() {
        let a = ev.area[t];
        for &v in tri {
            sum[v as usize] += value[t] * a;
            weight[v as usize] += a;
        }
    }
    let base = [242, 242, 240];
    Some(
        (0..n)
            .map(|v| {
                let t = if weight[v] > 0.0 {
                    sum[v] / weight[v]
                } else {
                    0.0
                };
                match s.kind {
                    MapKind::Fit => {
                        if t >= 0.75 {
                            [225, 25, 30]
                        } else if t >= 0.25 {
                            [245, 215, 30]
                        } else {
                            base
                        }
                    }
                    _ => map_color(t, s.stepped, if s.stepped { 1.0 / 8.0 } else { 0.08 }),
                }
            })
            .collect(),
    )
}

/// Druck auf die Punkte einer Figur übertragen: Mittel der anliegenden Stoffpunkte im
/// Umkreis `radius` (m), nach Abstand gewichtet. Ergebnis in kPa je Figurpunkt.
pub fn pressure_on_body(body: &[Vec3], x: &[[f32; 4]], ev: &Evaluation, radius: f32) -> Vec<f32> {
    use std::collections::BTreeMap;
    let key = |p: Vec3| {
        let c = (p / radius).floor();
        (c.x as i32, c.y as i32, c.z as i32)
    };
    // geordnete Zellen: Ergebnis hängt nicht von einer Hash-Reihenfolge ab
    let mut grid: BTreeMap<(i32, i32, i32), Vec<u32>> = BTreeMap::new();
    for (i, q) in x.iter().enumerate() {
        if ev.contact[i] {
            grid.entry(key(Vec3::from_slice(&q[..3])))
                .or_default()
                .push(i as u32);
        }
    }
    let r2 = radius * radius;
    body.iter()
        .map(|&b| {
            let (cx, cy, cz) = key(b);
            let (mut sw, mut sp) = (0.0f32, 0.0f32);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let Some(list) = grid.get(&(cx + dx, cy + dy, cz + dz)) else {
                            continue;
                        };
                        for &i in list {
                            let d2 = Vec3::from_slice(&x[i as usize][..3]).distance_squared(b);
                            if d2 < r2 {
                                let w = 1.0 - d2 / r2;
                                sw += w;
                                sp += w * ev.pressure[i as usize];
                            }
                        }
                    }
                }
            }
            if sw > 0.0 { sp / sw } else { 0.0 }
        })
        .collect()
}

/// Farbe der aufgemalten Unterwäsche in der Druckkarte (sRGB).
const UNDERWEAR: [u8; 3] = [92, 95, 109];

/// Figurfarben für die Druckkarte: Haut (und Unterwäsche, wo `cover` positiv ist)
/// bleibt, wo kein Druck ist, und geht in die Farbe der Skala über. Alpha
/// (Materialkennung) bleibt; die aufgemalte Unterwäsche ist hier schon eingefärbt,
/// ihre Darstellung im Shader wird dafür ausgeblendet (`AvatarGpu::show_overlay`).
pub fn body_pressure_colors(
    base: &[[u8; 4]],
    cover: Option<&[f32]>,
    pressure: &[f32],
    max_kpa: f32,
) -> Vec<[u8; 4]> {
    let cover = cover.filter(|c| c.len() == base.len());
    base.iter()
        .zip(pressure)
        .enumerate()
        .map(|(i, (c, &p))| {
            let under = cover.is_some_and(|cv| cv[i] > 0.0);
            let b = if under { UNDERWEAR } else { [c[0], c[1], c[2]] };
            if p <= 0.02 * max_kpa {
                return [b[0], b[1], b[2], c[3]];
            }
            let t = p / max_kpa.max(1e-3);
            let m = map_color(t, false, 0.0);
            let w = (t / 0.08).clamp(0.0, 1.0);
            let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * w).round() as u8;
            [mix(b[0], m[0]), mix(b[1], m[1]), mix(b[2], m[2]), c[3]]
        })
        .collect()
}
