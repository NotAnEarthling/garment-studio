//! Körperform: Mischung der Morph-Ziele aus Grundwerten (Geschlecht, Alter, Muskeln,
//! Gewicht, Körbchen, Festigkeit, Größe) und örtlichen Maß-Zielen.
//!
//! Die Grundwerte liegen wie bei MakeHuman zwischen 0 und 1, 0,5 ist der Durchschnitt.
//! Jedes Ziel der Daten gilt für eine Ecke dieses Raums (z. B. „Frau, jung, viele Muskeln,
//! wenig Gewicht“); sein Anteil ist das Produkt der Gewichte seiner Namensteile.

use super::data::{Model, Target};
use glam::Vec3;

/// Alter in Jahren → MakeHuman-Wert (0 = 1 Jahr, 0,1875 = 11, 0,5 = 25, 1 = 90 Jahre).
pub fn age_value(years: f32) -> f32 {
    let y = years.clamp(11.0, 90.0);
    if y < 25.0 {
        0.1875 + (y - 11.0) / (25.0 - 11.0) * (0.5 - 0.1875)
    } else {
        0.5 + (y - 25.0) / (90.0 - 25.0) * 0.5
    }
}

/// Zwei- oder dreiteilige Skala: unter 0,5 zwischen `low` und `mid`, darüber zwischen `mid` und `high`.
fn three(
    v: f32,
    low: &'static str,
    mid: &'static str,
    high: &'static str,
) -> Vec<(&'static str, f32)> {
    let v = v.clamp(0.0, 1.0);
    if v < 0.5 {
        vec![(low, 1.0 - v / 0.5), (mid, v / 0.5)]
    } else {
        vec![(mid, (1.0 - v) / 0.5), (high, (v - 0.5) / 0.5)]
    }
}

/// Grundwerte der Körperform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Macro {
    /// 0 weiblich … 1 männlich
    pub gender: f32,
    /// Jahre (11 bis 90)
    pub age: f32,
    pub muscle: f32,
    pub weight: f32,
    pub cup: f32,
    pub firmness: f32,
    /// Brustform: 0 wie in den Daten (eher spitz) … 1 rund
    pub breast_round: f32,
    /// Brustform: 0 wie in den Daten … 1 Volumen nach unten (Tropfen-/Birnenform)
    pub breast_teardrop: f32,
}

/// Anteile der Morph-Ziele für Grundwerte ohne Größe, dazu getrennt die Ziele für
/// „klein“ und „groß“, damit die Größe schnell nachgeregelt werden kann.
pub(crate) struct MacroMix {
    pub fixed: Vec<(usize, f32)>,
    pub min_height: Vec<(usize, f32)>,
    pub max_height: Vec<(usize, f32)>,
}

pub(crate) fn macro_mix(m: &Model, p: &Macro) -> MacroMix {
    let genders = [
        ("female", 1.0 - p.gender.clamp(0.0, 1.0)),
        ("male", p.gender.clamp(0.0, 1.0)),
    ];
    let a = age_value(p.age);
    let ages: Vec<(&str, f32)> = if a < 0.5 {
        let t = (a - 0.1875) / (0.5 - 0.1875);
        vec![("child", 1.0 - t), ("young", t)]
    } else {
        vec![("young", (1.0 - a) / 0.5), ("old", (a - 0.5) / 0.5)]
    };
    let muscles = three(p.muscle, "minmuscle", "averagemuscle", "maxmuscle");
    let weights = three(p.weight, "minweight", "averageweight", "maxweight");
    let cups = three(p.cup, "mincup", "averagecup", "maxcup");
    let firms = three(p.firmness, "minfirmness", "averagefirmness", "maxfirmness");
    let mut mix = MacroMix {
        fixed: Vec::new(),
        min_height: Vec::new(),
        max_height: Vec::new(),
    };
    let add = |list: &mut Vec<(usize, f32)>, name: String, w: f32| {
        if w > 1e-6
            && let Some(t) = m.target(&name)
        {
            list.push((t, w));
        }
    };
    for (g, wg) in genders {
        for &(ag, wa) in &ages {
            // Herkunft: gleichmäßige Mischung der drei Datensätze
            for race in ["african", "asian", "caucasian"] {
                add(&mut mix.fixed, format!("{race}-{g}-{ag}"), wg * wa / 3.0);
            }
            for &(mu, wm) in &muscles {
                for &(we, ww) in &weights {
                    let w = wg * wa * wm * ww;
                    add(&mut mix.fixed, format!("universal-{g}-{ag}-{mu}-{we}"), w);
                    add(
                        &mut mix.min_height,
                        format!("{g}-{ag}-{mu}-{we}-minheight"),
                        w,
                    );
                    add(
                        &mut mix.max_height,
                        format!("{g}-{ag}-{mu}-{we}-maxheight"),
                        w,
                    );
                    for &(c, wc) in &cups {
                        for &(f, wf) in &firms {
                            add(
                                &mut mix.fixed,
                                format!("{g}-{ag}-{mu}-{we}-{c}-{f}"),
                                w * wc * wf,
                            );
                        }
                    }
                }
            }
        }
    }
    // Brustform (örtliche MakeHuman-Ziele), nur beim weiblichen Anteil
    let female = 1.0 - p.gender.clamp(0.0, 1.0);
    // Rund wirkt in voller Stärke, darüber entstehen Dellen; die Tropfenform wirkt schwach
    // und bleibt bis zum Doppelten glatt.
    for (name, v, gain) in [
        ("breast-point-decr", p.breast_round, 1.0),
        ("breast-volume-vert-down", p.breast_teardrop, 2.0),
    ] {
        add(
            &mut mix.fixed,
            name.to_string(),
            gain * v.clamp(0.0, 1.0) * female,
        );
    }
    mix
}

/// Vorausberechnete Netze für eine Grundwert-Mischung.
pub(crate) struct ShapeBase {
    pub fixed: Vec<Vec3>,
    pub min_h: Vec<Vec3>,
    pub max_h: Vec<Vec3>,
    pub joints_fixed: Vec<Vec3>,
    pub joints_min_h: Vec<Vec3>,
    pub joints_max_h: Vec<Vec3>,
}

fn accumulate(targets: &[Target], list: &[(usize, f32)], n: usize, step: f32) -> Vec<Vec3> {
    let mut out = vec![Vec3::ZERO; n];
    for &(t, w) in list {
        targets[t].add_to(&mut out, w * step);
    }
    out
}

impl ShapeBase {
    pub fn new(m: &Model, mix: &MacroMix) -> Self {
        let (n, nj, s) = (m.base.len(), m.joint_base.len(), m.step);
        let mut fixed = accumulate(&m.targets, &mix.fixed, n, s);
        for (f, b) in fixed.iter_mut().zip(&m.base) {
            *f += *b;
        }
        let mut joints_fixed = accumulate(&m.joint_targets, &mix.fixed, nj, s);
        for (f, b) in joints_fixed.iter_mut().zip(&m.joint_base) {
            *f += *b;
        }
        Self {
            fixed,
            min_h: accumulate(&m.targets, &mix.min_height, n, s),
            max_h: accumulate(&m.targets, &mix.max_height, n, s),
            joints_fixed,
            joints_min_h: accumulate(&m.joint_targets, &mix.min_height, nj, s),
            joints_max_h: accumulate(&m.joint_targets, &mix.max_height, nj, s),
        }
    }
}

/// Einstellbare Größen für das Einpassen auf Maße.
#[derive(Clone, Debug)]
pub(crate) struct Controls {
    /// MakeHuman-Größe 0…1
    pub height: f32,
    /// gleichmäßige Skalierung (für Größen außerhalb des Datenbereichs)
    pub scale: f32,
    /// Werte der örtlichen Ziele, je Regler −1…1
    pub local: Vec<f32>,
}

/// Örtliche Ziele eines Reglers: (Ziel bei negativem Wert, Ziel bei positivem Wert).
pub(crate) type LocalPair = (Vec<usize>, Vec<usize>);

/// Setzt Netz und Gelenkpunkte zusammen.
pub(crate) fn compose(
    m: &Model,
    base: &ShapeBase,
    locals: &[LocalPair],
    c: &Controls,
) -> (Vec<Vec3>, Vec<Vec3>) {
    let (wmin, wmax) = if c.height < 0.5 {
        ((0.5 - c.height) * 2.0, 0.0)
    } else {
        (0.0, (c.height - 0.5) * 2.0)
    };
    let mut pos: Vec<Vec3> = base
        .fixed
        .iter()
        .zip(base.min_h.iter().zip(&base.max_h))
        .map(|(f, (a, b))| *f + *a * wmin + *b * wmax)
        .collect();
    let mut joints: Vec<Vec3> = base
        .joints_fixed
        .iter()
        .zip(base.joints_min_h.iter().zip(&base.joints_max_h))
        .map(|(f, (a, b))| *f + *a * wmin + *b * wmax)
        .collect();
    for ((neg, posi), &v) in locals.iter().zip(&c.local) {
        let (list, w) = if v < 0.0 { (neg, -v) } else { (posi, v) };
        if w < 1e-6 {
            continue;
        }
        for &t in list {
            m.targets[t].add_to(&mut pos, w * m.step);
            m.joint_targets[t].add_to(&mut joints, w * m.step);
        }
    }
    if c.scale != 1.0 {
        for p in pos.iter_mut().chain(joints.iter_mut()) {
            *p *= c.scale;
        }
    }
    (pos, joints)
}
