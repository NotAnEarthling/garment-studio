//! Loop-Unterteilung eines Dreiecksbereichs: jedes Dreieck wird zu vier, alte Punkte rücken
//! nach den Loop-Regeln, neue Kantenpunkte werden gewichtet gemittelt. Ergebnis ist eine
//! glatte Fläche (rundere Umrisse, Brust, Schultern) bei vierfacher Dreieckszahl.
//!
//! Punktdaten (Skin-Gewichte, Unterwäsche-Abstand) werden für neue Punkte gemittelt. Punkte
//! außerhalb des Bereichs (Augen) bleiben unverändert.

use glam::Vec3;
use std::collections::HashMap;
use std::ops::Range;

/// Unterteilt die Dreiecke `indices[range]` einmal. Neue Punkte werden hinten angehängt,
/// der Bereich wird durch die viermal so vielen Dreiecke ersetzt (gleiche Reihenfolge, je
/// Dreieck vier aufeinanderfolgende). Liefert den neuen Bereich.
pub(crate) fn loop_subdivide(
    positions: &mut Vec<Vec3>,
    indices: &mut Vec<u32>,
    range: Range<usize>,
    joints: &mut Vec<[u16; 4]>,
    weights: &mut Vec<[f32; 4]>,
    scalar: &mut Vec<f32>,
) -> Range<usize> {
    let tris: Vec<[u32; 3]> = indices[range.clone()]
        .chunks_exact(3)
        .map(|t| [t[0], t[1], t[2]])
        .collect();
    // Kanten: (kleiner, größer) -> gegenüberliegende Punkte
    let mut edges: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    for t in &tris {
        for k in 0..3 {
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            edges.entry((a.min(b), a.max(b))).or_default().push(c);
        }
    }
    // Kanten in fester Reihenfolge: die Reihenfolge der Nachbarn bestimmt, in welcher
    // Reihenfolge ihre Lagen summiert werden, und damit die Rundung. In Hash-Reihenfolge
    // fiel jede Figur in jedem Programmlauf minimal anders aus.
    let mut keys: Vec<(u32, u32)> = edges.keys().copied().collect();
    keys.sort_unstable();
    // Nachbarn und Randnachbarn je alter Punkt
    let mut nb: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut boundary: HashMap<u32, Vec<u32>> = HashMap::new();
    for (a, b) in keys.iter().copied() {
        let opp = &edges[&(a, b)];
        nb.entry(a).or_default().push(b);
        nb.entry(b).or_default().push(a);
        if opp.len() != 2 {
            boundary.entry(a).or_default().push(b);
            boundary.entry(b).or_default().push(a);
        }
    }
    let old = positions.clone();
    // alte Punkte verschieben
    for (&v, list) in &nb {
        let p = old[v as usize];
        positions[v as usize] = match boundary.get(&v) {
            Some(bl) if bl.len() == 2 => {
                p * 0.75 + (old[bl[0] as usize] + old[bl[1] as usize]) * 0.125
            }
            Some(_) => p, // Ecke oder unsaubere Stelle: festhalten
            None => {
                let n = list.len() as f32;
                let beta = if list.len() == 3 {
                    3.0 / 16.0
                } else {
                    3.0 / (8.0 * n)
                };
                p * (1.0 - n * beta) + list.iter().map(|&j| old[j as usize]).sum::<Vec3>() * beta
            }
        };
    }
    // neue Kantenpunkte (Reihenfolge fest, damit alle Figuren dasselbe Netz bekommen)
    let mut mid: HashMap<(u32, u32), u32> = HashMap::with_capacity(keys.len());
    for key in keys {
        let (a, b) = key;
        let opp = &edges[&key];
        let (pa, pb) = (old[a as usize], old[b as usize]);
        let p = if opp.len() == 2 {
            (pa + pb) * 0.375 + (old[opp[0] as usize] + old[opp[1] as usize]) * 0.125
        } else {
            (pa + pb) * 0.5
        };
        mid.insert(key, positions.len() as u32);
        positions.push(p);
        let (j, w) = merge_weights(
            joints[a as usize],
            weights[a as usize],
            joints[b as usize],
            weights[b as usize],
        );
        joints.push(j);
        weights.push(w);
        scalar.push((scalar[a as usize] + scalar[b as usize]) * 0.5);
    }
    let mut out = Vec::with_capacity(tris.len() * 12);
    for t in &tris {
        let e = |a: u32, b: u32| mid[&(a.min(b), a.max(b))];
        let (m0, m1, m2) = (e(t[0], t[1]), e(t[1], t[2]), e(t[2], t[0]));
        out.extend([t[0], m0, m2, t[1], m1, m0, t[2], m2, m1, m0, m1, m2]);
    }
    let start = range.start;
    let len = out.len();
    indices.splice(range, out);
    start..start + len
}

/// Mittelt zwei Sätze von je vier Skin-Gewichten und behält die vier größten.
fn merge_weights(ja: [u16; 4], wa: [f32; 4], jb: [u16; 4], wb: [f32; 4]) -> ([u16; 4], [f32; 4]) {
    let mut acc: Vec<(u16, f32)> = Vec::with_capacity(8);
    for (j, w) in ja.iter().zip(wa).chain(jb.iter().zip(wb)) {
        if w <= 0.0 {
            continue;
        }
        match acc.iter_mut().find(|e| e.0 == *j) {
            Some(e) => e.1 += w * 0.5,
            None => acc.push((*j, w * 0.5)),
        }
    }
    acc.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    acc.truncate(4);
    let sum: f32 = acc.iter().map(|e| e.1).sum::<f32>().max(1e-12);
    let (mut j, mut w) = ([0u16; 4], [0f32; 4]);
    for (k, e) in acc.iter().enumerate() {
        j[k] = e.0;
        w[k] = e.1 / sum;
    }
    (j, w)
}
