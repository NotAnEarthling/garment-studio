//! Konfektionsgrößen als Ausgangspunkt für die Maße: Damen (DOB), Herren (HAKA) und Kinder.
//!
//! Die Werte sind Richtwerte, wie sie in gängigen deutschen Größentabellen stehen (Normal-
//! größen; die Tabellen der Hersteller weichen um 1 bis 3 cm voneinander ab). Bei Damen und
//! Herren legt eine Größe nur Brust, Taille und Hüfte fest, die Körpergröße bleibt; bei
//! Kindern ist die Größe die Körpergröße.

use super::Measure;
use std::collections::BTreeMap;

/// Größensystem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeSystem {
    Women,
    Men,
    Children,
}

/// Eine Zeile der Größentabelle (cm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SizeRow {
    pub size: u32,
    pub bust: f32,
    pub waist: f32,
    pub hips: f32,
}

const fn row(size: u32, bust: f32, waist: f32, hips: f32) -> SizeRow {
    SizeRow {
        size,
        bust,
        waist,
        hips,
    }
}

const WOMEN: [SizeRow; 11] = [
    row(34, 80.0, 64.0, 91.0),
    row(36, 84.0, 68.0, 94.0),
    row(38, 88.0, 72.0, 97.0),
    row(40, 92.0, 76.0, 100.0),
    row(42, 96.0, 81.0, 104.0),
    row(44, 100.0, 86.0, 108.0),
    row(46, 106.0, 92.0, 113.0),
    row(48, 112.0, 98.0, 118.0),
    row(50, 118.0, 104.0, 123.0),
    row(52, 124.0, 110.0, 128.0),
    row(54, 130.0, 116.0, 133.0),
];

const MEN: [SizeRow; 10] = [
    row(44, 88.0, 76.0, 91.0),
    row(46, 92.0, 80.0, 94.0),
    row(48, 96.0, 84.0, 97.0),
    row(50, 100.0, 88.0, 100.0),
    row(52, 104.0, 93.0, 103.0),
    row(54, 108.0, 97.0, 106.0),
    row(56, 112.0, 102.0, 110.0),
    row(58, 116.0, 107.0, 113.0),
    row(60, 120.0, 112.0, 116.0),
    row(62, 124.0, 117.0, 119.0),
];

/// Kindergrößen: Größe = Körpergröße in cm.
const CHILDREN: [SizeRow; 9] = [
    row(116, 58.0, 54.0, 62.0),
    row(122, 61.0, 55.0, 65.0),
    row(128, 64.0, 57.0, 68.0),
    row(134, 67.0, 58.0, 71.0),
    row(140, 70.0, 60.0, 74.0),
    row(146, 72.0, 62.0, 76.0),
    row(152, 76.0, 64.0, 80.0),
    row(158, 80.0, 65.0, 84.0),
    row(164, 84.0, 67.0, 88.0),
];

impl SizeSystem {
    pub const ALL: [SizeSystem; 3] = [SizeSystem::Women, SizeSystem::Men, SizeSystem::Children];

    pub fn label(self) -> &'static str {
        match self {
            SizeSystem::Women => "Damen",
            SizeSystem::Men => "Herren",
            SizeSystem::Children => "Kinder",
        }
    }

    pub fn table(self) -> &'static [SizeRow] {
        match self {
            SizeSystem::Women => &WOMEN,
            SizeSystem::Men => &MEN,
            SizeSystem::Children => &CHILDREN,
        }
    }

    /// Passendes System zum Körperbau.
    pub fn for_body(gender: f32, age: f32) -> SizeSystem {
        if age < 15.0 {
            SizeSystem::Children
        } else if gender < 0.5 {
            SizeSystem::Women
        } else {
            SizeSystem::Men
        }
    }

    /// Maße, die eine Größe festlegt.
    pub fn measures(self, size: u32) -> Option<Vec<(Measure, f32)>> {
        let r = self.table().iter().find(|r| r.size == size)?;
        let mut m = vec![
            (Measure::Bust, r.bust),
            (Measure::Waist, r.waist),
            (Measure::Hips, r.hips),
        ];
        if self == SizeSystem::Children {
            m.push((Measure::Height, r.size as f32));
        }
        Some(m)
    }

    /// Größe, deren Brust, Taille und Hüfte (bei Kindern auch Körpergröße) am besten zu den
    /// Maßen passen.
    pub fn nearest(self, measured: &BTreeMap<Measure, f32>) -> u32 {
        let get = |m: Measure| measured.get(&m).copied().unwrap_or(0.0);
        let cost = |r: &SizeRow| {
            let mut c = (get(Measure::Bust) - r.bust).powi(2)
                + (get(Measure::Waist) - r.waist).powi(2)
                + (get(Measure::Hips) - r.hips).powi(2);
            if self == SizeSystem::Children {
                c += (get(Measure::Height) - r.size as f32).powi(2);
            }
            c
        };
        self.table()
            .iter()
            .min_by(|a, b| cost(a).total_cmp(&cost(b)))
            .map_or(0, |r| r.size)
    }
}
