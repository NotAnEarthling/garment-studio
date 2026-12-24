//! Distressing in der Stoffoberfläche: Fäden, Fransen, Laufmaschen und Ausbleichen
//! werden Pixel für Pixel in den Atlas gemalt. Durchsichtige Stellen (Alpha 0) lässt die
//! Darstellung weg, dort sieht man Haut oder die Lage darunter.
//!
//! Die Fäden folgen dem Fadenlauf des Teils: Kettfäden laufen in Fadenlaufrichtung,
//! Schussfäden quer dazu. Ihre Abstände entsprechen gebündelten Garnen (gewaschene
//! Jeans: Querfäden liegen in Strängen von etwa 0,5 bis 0,9 mm im Abstand ~1,2 mm).

use gs_model::distress::{
    Distress, DistressKind, fbm, hash, nearest_free_edge_dir, value_noise, warp_dir,
};
use gs_model::geometry::P2;

/// Rohweiß des ungefärbten Schussgarns (Denim, Chambray).
pub const UNDYED: [f32; 3] = [0.91, 0.88, 0.81];

/// Farbe und Deckung eines Pixels (sRGB 0..1, Alpha 0 = Loch).
#[derive(Clone, Copy, Debug)]
pub struct Texel {
    pub rgb: [f32; 3],
    pub alpha: f32,
}

/// Was der Atlas über ein Teil wissen muss.
pub struct PieceDistress<'a> {
    pub list: &'a [Distress],
    pub grain: f64,
    /// Kontur des Teils (für Fransen am Rand)
    pub outline: Vec<P2>,
    /// je Abschnitt der Kontur, ob die Kante offen ist (leer = alle); nur offene
    /// Kanten fransen aus
    pub free: Vec<bool>,
    /// Farbe der stehenbleibenden Querfäden (sRGB 0..1), `None` = wie der Stoff
    pub weft: Option<[f32; 3]>,
    /// Kantenlänge eines Atlas-Pixels in mm. Feinere Fadenmuster als etwa vier Pixel
    /// werden als mittlere Deckung gemalt, sonst flimmern sie zu Punktreihen.
    pub texel: f64,
}

impl PieceDistress<'_> {
    /// Umkreise aller Stellen (für die Vorauswahl der Pixel).
    pub fn bounds(&self) -> Vec<(P2, f64)> {
        self.list.iter().map(|d| d.reach(self.grain)).collect()
    }

    /// Wendet alle Stellen auf einen Pixel an der Stelle `q` (mm im Teil) an.
    pub fn shade(&self, q: P2, mut t: Texel) -> Texel {
        let w = warp_dir(self.grain);
        let f = [w[1], -w[0]];
        // Lage entlang Kette (u) und Schuss (v)
        let u = q[0] * w[0] + q[1] * w[1];
        let v = q[0] * f[0] + q[1] * f[1];
        for d in self.list {
            let (m, r) = d.reach(self.grain);
            if (q[0] - m[0]).hypot(q[1] - m[1]) > r {
                continue;
            }
            t = match d.kind {
                DistressKind::Abrasion => abrasion(d, q, u, v, t, self.weft),
                DistressKind::Destroyed => destroyed(d, q, u, v, t, self.weft),
                DistressKind::Hole => {
                    ladder(d, q, u, self.grain, self.texel, hole_edge(d, q, u, v, t))
                }
                DistressKind::Ladder => ladder(d, q, u, self.grain, self.texel, t),
                DistressKind::Fray => fray(d, q, u, v, t, (&self.outline, &self.free), w),
            };
        }
        t
    }
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn scale(a: [f32; 3], k: f32) -> [f32; 3] {
    a.map(|x| (x * k).clamp(0.0, 1.0))
}

/// Ausgeblichene Farbe: bei Denim zum Rohweiß des Garnkerns, sonst heller und matter.
fn faded(c: [f32; 3], weft: Option<[f32; 3]>) -> [f32; 3] {
    match weft {
        Some(w) => mix(c, w, 0.8),
        None => {
            let l = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
            let grey = [l, l, l];
            mix(mix(c, grey, 0.45), [0.93, 0.92, 0.9], 0.35)
        }
    }
}

fn smooth(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Garnstrang an der Lage `coord` quer zu den Fäden: (Nummer des Strangs, Lage im
/// Strang −1..1). Stränge liegen im Mittel `pitch` auseinander, unregelmäßig versetzt
/// und `w0`..`w1` breit.
fn strand(coord: f64, pitch: f64, w0: f64, w1: f64, seed: u32) -> Option<(i64, f64)> {
    let k0 = (coord / pitch).floor() as i64;
    for k in [k0 - 1, k0, k0 + 1] {
        let c = (k as f64 + 0.5) * pitch + (hash(k as u32, seed, 1) - 0.5) * 0.5 * pitch;
        let half = 0.5 * (w0 + (w1 - w0) * hash(k as u32, seed, 2));
        let off = coord - c;
        if off.abs() < half {
            return Some((k, off / half));
        }
    }
    None
}

/// Rundung eines Fadens: zur Mitte heller, an den Flanken dunkler.
fn round_shade(s: f64) -> f32 {
    (0.72 + 0.28 * (1.0 - s * s).max(0.0).sqrt()) as f32
}

/// leichtes Wellen der Fäden (mm)
fn wave(along: f64, seed: u32, k: i64) -> f64 {
    0.18 * (along * 0.45 + hash(k as u32, seed, 9) * std::f64::consts::TAU).sin()
}

fn abrasion(d: &Distress, q: P2, u: f64, v: f64, t: Texel, weft: Option<[f32; 3]>) -> Texel {
    let l = d.locate(q);
    // unregelmäßiger Rand: abgeriebene Stellen laufen fleckig aus
    let edge_noise = fbm(q[0] * 0.04, q[1] * 0.04, d.seed ^ 0x3C) - 0.5;
    let rho = l.rho + 0.45 * edge_noise;
    if rho >= 1.0 {
        return t;
    }
    let amt = d.amount.clamp(0.0, 1.0);
    let inner = smooth(0.0, 0.7, 1.0 - rho);
    // Fläche: gleichmäßig heller (bei Denim zum hellen Blau, weil die Indigoschicht des
    // Garns abgerieben ist), darin vereinzelte feine Striche entlang der Schussfäden,
    // wo der weiße Garnkern ganz durchkommt
    let broad = inner * amt * (0.75 + 0.25 * fbm(q[0] * 0.03, q[1] * 0.03, d.seed ^ 0x9));
    let streak = fbm(u * 1.6, v * 0.05, d.seed);
    let fine = fbm(u * 3.1, v * 0.3, d.seed ^ 0x77);
    let lines = inner * amt * smooth(0.6, 0.85, streak) * (0.6 + 0.4 * fine);
    let (area, line) = if weft.is_some() {
        (0.5, 0.55)
    } else {
        (0.35, 0.3)
    };
    let target = faded(t.rgb, weft);
    let c = mix(t.rgb, target, (broad * area) as f32);
    Texel {
        rgb: mix(c, target, (lines * line) as f32),
        alpha: t.alpha,
    }
}

fn destroyed(d: &Distress, q: P2, u: f64, v: f64, t: Texel, weft: Option<[f32; 3]>) -> Texel {
    let l = d.locate(q);
    let amt = d.amount.clamp(0.0, 1.0);
    if l.edge > 0.0 {
        // Abrieb rings um die aufgerissene Stelle
        let k = (1.0 - l.edge / 5.0).max(0.0).powi(2) * 0.3 * fbm(u * 1.3, v * 0.1, d.seed) * amt;
        return Texel {
            rgb: mix(t.rgb, faded(t.rgb, weft), k as f32),
            alpha: t.alpha,
        };
    }
    let depth = -l.edge;
    let thread = weft.unwrap_or_else(|| scale(t.rgb, 1.08));
    // Kettfäden ragen vom Rand aus ein Stück in die Stelle (Fransen); ihre Enden zeigen
    // den hellen Kern des Garns
    let vv = v + wave(u, d.seed, 0);
    if let Some((k, s)) = strand(vv, 0.75, 0.35, 0.6, d.seed ^ 0xA1) {
        let len = (0.6 + 4.0 * amt) * hash(k as u32, d.seed, 31).powf(1.5);
        if depth < len {
            let tip = smooth(0.4, 1.0, depth / len.max(1e-6)) as f32;
            let c = mix(t.rgb, thread, 0.15 + 0.6 * tip);
            return Texel {
                rgb: scale(c, round_shade(s)),
                alpha: 1.0,
            };
        }
    }
    // Querfäden (Schuss) in Strängen
    // Querfäden liegen nicht gleichmäßig: sie bündeln sich und hängen verschieden durch
    let uu = u + wave(v, d.seed, 1) + 1.2 * (value_noise(u * 0.12, v * 0.01, d.seed ^ 0x2F) - 0.5);
    if let Some((k, s)) = strand(uu, 1.1, 0.65, 1.1, d.seed) {
        // einzelne Stränge sind gerissen: es bleiben nur kurze Enden am Rand
        let broken = hash(k as u32, d.seed, 3) < 0.06 + 0.12 * amt;
        let stub = 1.0 + 3.0 * hash(k as u32, d.seed, 4);
        if !broken || depth < stub {
            // Stränge hängen durch und werfen kleine Schatten aufeinander
            let shade = (0.5 + 0.5 * round_shade(s))
                * (0.9 + 0.1 * hash(k as u32, d.seed, 8) as f32)
                * (0.92 + 0.08 * fbm(v * 0.6, k as f64, d.seed) as f32);
            return Texel {
                rgb: scale(thread, shade),
                alpha: 1.0,
            };
        }
    }
    Texel {
        rgb: t.rgb,
        alpha: 0.0,
    }
}

/// Rand eines (im Netz ausgeschnittenen) Lochs: die letzten Millimeter sind ausgefranst.
fn hole_edge(d: &Distress, q: P2, u: f64, v: f64, t: Texel) -> Texel {
    let l = d.locate(q);
    let band = 0.8 + 2.2 * d.amount.clamp(0.0, 1.0);
    torn_fringe(l.edge, band, u, v, d.seed, t)
}

/// Ausgefranster Rand eines Lochs oder Risses: `edge` ist der Abstand zum Rand (mm,
/// innen negativ), `band` die Breite der Fransen. Fäden beider Richtungen enden
/// unterschiedlich weit vor dem Rand, dazwischen deckt der Stoff nur zum Teil.
pub fn torn_fringe(edge: f64, band: f64, u: f64, v: f64, seed: u32, t: Texel) -> Texel {
    if edge <= 0.0 {
        return Texel {
            rgb: t.rgb,
            alpha: 0.0,
        };
    }
    if edge >= band {
        return t;
    }
    let reach = band - edge;
    let lighter = scale(t.rgb, 1.12);
    for (coord, along, salt) in [(v, u, 0x31u32), (u, v, 0x77)] {
        let c = coord + wave(along, seed ^ salt, 0);
        if let Some((k, s)) = strand(c, 0.6, 0.3, 0.5, seed ^ salt) {
            let len = band * hash(k as u32, seed ^ salt, 5);
            if len >= reach {
                let tip = (reach / len.max(1e-6)) as f32;
                return Texel {
                    rgb: scale(mix(t.rgb, lighter, tip), round_shade(s)),
                    alpha: 1.0,
                };
            }
        }
    }
    let solid = edge / band > 0.55 + 0.4 * fbm(u * 2.0, v * 2.0, seed);
    Texel {
        rgb: lighter,
        alpha: if solid { 1.0 } else { 0.0 },
    }
}

/// Laufmasche: offene Reihe mit querlaufenden Fadenbrücken.
fn ladder(d: &Distress, q: P2, u: f64, grain: f64, texel: f64, t: Texel) -> Texel {
    // Maschenstäbchen laufen nie ganz gerade: Mitte und Breite schwanken leicht
    let wob = (value_noise(u * 0.08, 0.5, d.seed ^ 0x1A0) - 0.5) * 0.6;
    let w = warp_dir(grain);
    let f = [w[1], -w[0]];
    let qs = [q[0] - f[0] * wob, q[1] - f[1] * wob];
    let Some((across, width, frac)) = d.ladder_hit(qs, grain) else {
        return t;
    };
    let width = width * (0.85 + 0.3 * value_noise(u * 0.05, 3.5, d.seed ^ 0x2B1));
    if across >= width {
        return t;
    }
    let half = 0.5 * width;
    // Spitze der Masche läuft schmal aus
    let taper = 1.0 - smooth(0.8, 1.0, frac);
    let open = half * taper.max(0.15);
    // Querfäden (Platinenbögen) etwa eine Maschenreihe auseinander, Garn ~0,2 mm
    const PITCH: f64 = 0.7;
    const YARN: f64 = 0.22;
    let rung = scale(t.rgb, 0.92);
    if across < open {
        let k = smooth(0.08, 0.2, texel);
        // zu fein für den Atlas: mittlere Deckung statt einzelner Fäden
        let avg = Texel {
            rgb: rung,
            alpha: (YARN / PITCH) as f32,
        };
        if k >= 1.0 {
            return avg;
        }
        let fine = match strand(u, PITCH, YARN * 0.8, YARN * 1.2, d.seed ^ 0x5151) {
            Some((_, s)) => Texel {
                rgb: scale(rung, round_shade(s)),
                alpha: 1.0,
            },
            None => Texel {
                rgb: t.rgb,
                alpha: 0.0,
            },
        };
        return Texel {
            rgb: mix(fine.rgb, avg.rgb, k as f32),
            alpha: fine.alpha + (avg.alpha - fine.alpha) * k as f32,
        };
    }
    // Rand: die letzten Maschenstäbchen rollen sich ein (schmale Schattenkante),
    // dahinter sind die Maschen aufgezogen und etwas heller
    let r = (across - open) / (width - open).max(1e-6);
    let shadow = 1.0 - smooth(0.0, 0.35, r);
    let lift = smooth(0.2, 0.45, r) * (1.0 - smooth(0.6, 1.0, r));
    let rgb = scale(t.rgb, (1.0 - 0.35 * shadow + 0.12 * lift) as f32);
    Texel {
        rgb,
        alpha: t.alpha,
    }
}

/// Ausgefranste Schnittkante: die kantenparallelen Fäden fehlen, die querlaufenden
/// hängen unterschiedlich lang heraus.
fn fray(d: &Distress, q: P2, u: f64, v: f64, t: Texel, edges: (&[P2], &[bool]), w: P2) -> Texel {
    let edge = |p: P2| nearest_free_edge_dir(edges.0, edges.1, p);
    let Some(depth) = d.fray_depth(q, &edge) else {
        return t;
    };
    let (e, dir) = edge(q);
    if e >= depth || depth <= 0.0 {
        return t;
    }
    // die verbleibenden Fäden stehen quer zur Kante
    let warp_parallel = (dir[0] * w[0] + dir[1] * w[1]).abs() > std::f64::consts::FRAC_1_SQRT_2;
    let (coord, along) = if warp_parallel { (u, v) } else { (v, u) };
    let c = coord + wave(along, d.seed, 2);
    if let Some((k, s)) = strand(c, 0.7, 0.3, 0.55, d.seed ^ 0xF7) {
        // Faden reicht von der Fransengrenze bis zu einem zufälligen Ende vor der Kante
        let end = depth * (1.0 - hash(k as u32, d.seed, 6).sqrt());
        if e >= end {
            let tip = (1.0 - (e - end) / (depth - end).max(1e-6)) as f32;
            return Texel {
                rgb: scale(mix(t.rgb, scale(t.rgb, 1.15), tip), round_shade(s)),
                alpha: 1.0,
            };
        }
    }
    Texel {
        rgb: t.rgb,
        alpha: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(list: &[Distress]) -> PieceDistress<'_> {
        PieceDistress {
            list,
            grain: 0.0,
            outline: vec![
                [-200.0, -200.0],
                [200.0, -200.0],
                [200.0, 200.0],
                [-200.0, 200.0],
            ],
            weft: Some(UNDYED),
            free: Vec::new(),
            texel: 0.05,
        }
    }

    /// Anteil der deckenden Pixel in einem Quadrat um die Mitte.
    fn coverage(p: &PieceDistress, at: P2, half: f64) -> f64 {
        let base = Texel {
            rgb: [0.1, 0.2, 0.5],
            alpha: 1.0,
        };
        let mut n = 0;
        let mut solid = 0;
        let step = 0.1;
        let mut y = at[1] - half;
        while y < at[1] + half {
            let mut x = at[0] - half;
            while x < at[0] + half {
                n += 1;
                if p.shade([x, y], base).alpha > 0.5 {
                    solid += 1;
                }
                x += step;
            }
            y += step;
        }
        solid as f64 / n as f64
    }

    #[test]
    fn destroyed_zeigt_querfaeden_und_luecken() {
        let d = [Distress::new("d", DistressKind::Destroyed, [0.0, 0.0], 4)];
        let p = piece(&d);
        let c = coverage(&p, [0.0, 0.0], 8.0);
        // gewaschene Jeans: gut die Hälfte bedeckt, der Rest offen
        assert!((0.35..0.8).contains(&c), "Deckung {c}");
        // außerhalb bleibt der Stoff geschlossen
        assert_eq!(coverage(&p, [150.0, 0.0], 5.0), 1.0);
    }

    #[test]
    fn loch_ist_innen_offen_und_aussen_zu() {
        let d = [Distress::new("d", DistressKind::Hole, [0.0, 0.0], 2)];
        let p = piece(&d);
        assert_eq!(coverage(&p, [0.0, 0.0], 4.0), 0.0);
        assert_eq!(coverage(&p, [0.0, 60.0], 4.0), 1.0);
    }

    #[test]
    fn abrieb_hellt_auf_ohne_loch() {
        let d = [Distress::new("d", DistressKind::Abrasion, [0.0, 0.0], 2)];
        let p = piece(&d);
        assert_eq!(coverage(&p, [0.0, 0.0], 10.0), 1.0);
        let base = Texel {
            rgb: [0.1, 0.2, 0.5],
            alpha: 1.0,
        };
        let mut lighter = 0;
        for i in 0..200 {
            let q = [-20.0 + i as f64 * 0.2, 3.0];
            let t = p.shade(q, base);
            if t.rgb[0] > 0.2 {
                lighter += 1;
            }
        }
        assert!(lighter > 30, "{lighter}");
    }
}
