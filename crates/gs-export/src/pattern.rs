//! Ausgabe des 2D-Schnitts: DXF (Ebenen nach ASTM D6673), SVG und PDF
//! (1:1 auf A4-Kacheln zum Zusammenkleben oder als ein Plotterblatt).
//!
//! Alle Maße in Millimetern, y zeigt nach oben. Jedes Teil wird in jeder
//! gewählten Größe gezeichnet; die Größen liegen an ihrem gemeinsamen Ursprung
//! übereinander (Größensatz), jede in eigener Farbe.

use gs_model::geometry::{
    P2, allowance_outline, bounds, edge_table_default, outline_polygon, point_at_fraction,
};
use gs_model::grading::graded;
use gs_model::{Piece, PieceState, Project, SeamSide};

mod dxf;
mod hpgl;
mod pdf;
mod pdf_read;
mod svg;

pub use dxf::{write_dxf, write_dxf_aama};
pub use hpgl::{hpgl_to_dxf, write_hpgl};
pub use pdf::{PdfPaper, write_pdf};
pub use pdf_read::pdf_to_dxf;
pub use svg::write_svg;

/// Was ausgegeben wird.
#[derive(Clone, Debug)]
pub struct PatternOptions {
    /// Größen (Indizes in den Größensatz); leer = nur die aktive bzw. gezeichnete Größe.
    pub sizes: Vec<usize>,
    /// Schnittkante mit Nahtzugabe zeichnen (sonst nur die Nählinie).
    pub allowance: bool,
    /// Höchste Breite der Anordnung (Stoffbreite), mm.
    pub sheet_width: f64,
    /// Abstand zwischen den Teilen, mm.
    pub gap: f64,
    /// Deaktivierte Teile mit ausgeben.
    pub include_deactivated: bool,
}

impl Default for PatternOptions {
    fn default() -> Self {
        Self {
            sizes: vec![],
            allowance: true,
            sheet_width: 1500.0,
            gap: 30.0,
            include_deactivated: false,
        }
    }
}

/// Ein Knips: kurzer Einschnitt von der Schnittkante nach innen.
#[derive(Clone, Debug, PartialEq)]
pub struct Notch {
    /// Punkt auf der Schnittkante.
    pub at: P2,
    /// Ende des Einschnitts (nach innen).
    pub to: P2,
}

/// Ein Teil in einer Größe, in Blattkoordinaten (mm).
#[derive(Clone, Debug)]
pub struct DrawnSize {
    pub size: String,
    /// Farbnummer der Größe (0 = Grundgröße bzw. einzige Größe).
    pub color: usize,
    /// Schnittkante (mit Zugabe), geschlossen.
    pub cut: Vec<P2>,
    /// Nählinie, geschlossen; leer, wenn ohne Zugabe (dann ist `cut` die Nählinie).
    pub sew: Vec<P2>,
    pub internal_lines: Vec<Vec<P2>>,
    /// Innenformen (geschlossen), mit Loch-Kennzeichen.
    pub shapes: Vec<(Vec<P2>, bool)>,
    pub notches: Vec<Notch>,
}

#[derive(Clone, Debug)]
pub struct DrawnPiece {
    pub name: String,
    pub fabric: String,
    /// Lage des Teilursprungs auf dem Blatt.
    pub origin: P2,
    pub sizes: Vec<DrawnSize>,
    /// Fadenlauf (Pfeil von [0] nach [1]).
    pub grain: [P2; 2],
    /// Beschriftung (Mitte der Grundgröße).
    pub label: P2,
    /// Umriss aller Größen.
    pub min: P2,
    pub max: P2,
}

/// Fertig angeordneter Schnitt.
#[derive(Clone, Debug)]
pub struct PatternSheet {
    pub name: String,
    pub pieces: Vec<DrawnPiece>,
    pub width: f64,
    pub height: f64,
    /// Namen der ausgegebenen Größen, in Farbreihenfolge.
    pub size_names: Vec<String>,
    /// Grundgröße (gezeichnete Größe), falls sie ausgegeben wird.
    pub sample: Option<usize>,
}

fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}

fn shift(poly: &[P2], d: P2) -> Vec<P2> {
    poly.iter().map(|p| add(*p, d)).collect()
}

/// Stellen der Knipse eines Teils: Mitte jeder Nahtseite (die Seiten werden über
/// die Bogenlänge aufeinander abgebildet, also treffen sich die Mitten) und Enden
/// von Abschnitten, die nicht an einer Ecke liegen. Ergebnis: (Kante, Anteil).
fn notch_spots(project: &Project, piece_id: &str) -> Vec<(usize, f64)> {
    let Some(pc) = project.piece(piece_id) else {
        return vec![];
    };
    let len = |s: &SeamSide| {
        let t = edge_table_default(&pc.outline, s.edge);
        t.length * (s.to - s.from).abs()
    };
    let mut out = Vec::new();
    for seam in &project.seams {
        for side in [&seam.a, &seam.b] {
            if !side.iter().any(|s| s.piece_id == piece_id) {
                continue;
            }
            // Abschnittsenden mitten auf einer Kante
            for s in side.iter().filter(|s| s.piece_id == piece_id) {
                for f in [s.from, s.to] {
                    if f > 0.02 && f < 0.98 {
                        out.push((s.edge, f));
                    }
                }
            }
            // Mitte der ganzen Seite, nur wenn sie ganz auf diesem Teil liegt
            if side.iter().all(|s| s.piece_id == piece_id) && side.len() == 1 {
                let s = &side[0];
                // gerade, kurze Nähte (Seitennaht, Schulter) brauchen keinen Mittelknips
                if len(s) > 120.0 && !is_straight_edge(pc, s.edge) {
                    out.push((s.edge, (s.from + s.to) / 2.0));
                }
            }
        }
    }
    // Anfang und Ende eines Reißverschlusses
    for z in &project.trims.zippers {
        for s in z.sides().into_iter().filter(|s| s.piece_id == piece_id) {
            for f in [s.from, s.to] {
                if f > 0.02 && f < 0.98 {
                    out.push((s.edge, f));
                }
            }
        }
    }
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out.dedup_by(|a, b| a.0 == b.0 && (a.1 - b.1).abs() < 0.01);
    out
}

fn is_straight_edge(pc: &Piece, edge: usize) -> bool {
    gs_model::geometry::is_straight(&gs_model::geometry::edge_control_points(&pc.outline, edge))
}

/// Knips an Kante `edge`, Anteil `f`: von der Schnittkante 6 mm nach innen.
fn notch(pc: &Piece, edge: usize, f: f64, with_allowance: bool) -> Notch {
    let t = edge_table_default(&pc.outline, edge);
    let p = point_at_fraction(&t, f);
    let q = point_at_fraction(&t, (f + 0.005).min(1.0));
    let r = point_at_fraction(&t, (f - 0.005).max(0.0));
    let d = [q[0] - r[0], q[1] - r[1]];
    let l = d[0].hypot(d[1]).max(1e-9);
    // gegen den Uhrzeigersinn: außen liegt rechts der Laufrichtung
    let out = [d[1] / l, -d[0] / l];
    let a = if with_allowance {
        pc.allowance(edge)
    } else {
        0.0
    };
    let at = [p[0] + out[0] * a, p[1] + out[1] * a];
    let depth = 6.0;
    Notch {
        at,
        to: [at[0] - out[0] * depth, at[1] - out[1] * depth],
    }
}

fn draw_size(
    pc: &Piece,
    size: String,
    color: usize,
    opts: &PatternOptions,
    project: &Project,
) -> DrawnSize {
    let sew = outline_polygon(&pc.outline, 24);
    let has_allowance = opts.allowance && (0..pc.outline.len()).any(|e| pc.allowance(e) > 0.0);
    let cut = if has_allowance {
        allowance_outline(&pc.outline, pc.seam_allowance)
    } else {
        sew.clone()
    };
    let notches = notch_spots(project, &pc.id)
        .into_iter()
        .filter(|(e, _)| *e < pc.outline.len())
        .map(|(e, f)| notch(pc, e, f, has_allowance))
        .collect();
    // Zubehör als Markierung: Steppnähte und Knopflöcher als Linien, Knöpfe als Kreis
    let mut internal_lines: Vec<Vec<P2>> =
        pc.internal_lines.iter().map(|l| l.points.clone()).collect();
    let mut shapes: Vec<(Vec<P2>, bool)> = pc
        .internal_shapes
        .iter()
        .map(|s| (outline_polygon(&s.outline, 16), s.hole))
        .collect();
    let t = &project.trims;
    for s in t.topstitches.iter().filter(|s| s.side.piece_id == pc.id) {
        internal_lines.extend(gs_model::trims::topstitch_rows(pc, s));
    }
    for h in t.buttonholes.iter().filter(|h| h.piece_id == pc.id) {
        let a = h.angle.to_radians();
        let d = [a.cos() * h.length / 2.0, a.sin() * h.length / 2.0];
        internal_lines.push(vec![
            [h.at[0] - d[0], h.at[1] - d[1]],
            [h.at[0] + d[0], h.at[1] + d[1]],
        ]);
    }
    for b in t.buttons.iter().filter(|b| b.piece_id == pc.id) {
        let r = b.diameter / 2.0;
        let circle = (0..24)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 24.0;
                [b.at[0] + r * a.cos(), b.at[1] + r * a.sin()]
            })
            .collect();
        shapes.push((circle, false));
    }
    DrawnSize {
        size,
        color,
        cut,
        sew: if has_allowance { sew } else { vec![] },
        internal_lines,
        shapes,
        notches,
    }
}

/// Baut die Zeichnung aller Teile in den gewählten Größen und ordnet sie in
/// Reihen an (höchstens `sheet_width` breit).
pub fn pattern_sheet(project: &Project, opts: &PatternOptions) -> PatternSheet {
    let sizes: Vec<usize> = match &project.grading {
        Some(g) if !opts.sizes.is_empty() => opts
            .sizes
            .iter()
            .copied()
            .filter(|&i| i < g.sizes.len())
            .collect(),
        Some(g) => vec![g.active],
        None => vec![0],
    };
    let names: Vec<String> = sizes
        .iter()
        .map(|&i| {
            project
                .grading
                .as_ref()
                .map_or(String::new(), |g| g.sizes[i].name.clone())
        })
        .collect();
    let versions: Vec<Project> = sizes.iter().map(|&i| graded(project, i)).collect();
    // Grundgröße für Beschriftung und Fadenlauf: die gezeichnete, wenn gewählt
    let label_version = project
        .grading
        .as_ref()
        .and_then(|g| sizes.iter().position(|&i| i == g.base))
        .unwrap_or(0);
    let sample = project
        .grading
        .as_ref()
        .and_then(|g| sizes.iter().position(|&i| i == g.base));

    let mut pieces = Vec::new();
    for (k, pc) in project.pieces.iter().enumerate() {
        if pc.state == PieceState::Deactivated && !opts.include_deactivated {
            continue;
        }
        let drawn: Vec<DrawnSize> = versions
            .iter()
            .zip(&names)
            .enumerate()
            .map(|(c, (v, n))| draw_size(&v.pieces[k], n.clone(), c, opts, v))
            .collect();
        let all: Vec<P2> = drawn.iter().flat_map(|d| d.cut.iter().copied()).collect();
        if all.len() < 3 {
            continue;
        }
        let b = bounds(&all);
        let base = &versions[label_version].pieces[k];
        let bb = bounds(&outline_polygon(&base.outline, 16));
        let c = [(bb.min_x + bb.max_x) / 2.0, (bb.min_y + bb.max_y) / 2.0];
        let half = 0.3
            * (bb.max_y - bb.min_y)
                .max(bb.max_x - bb.min_x)
                .min(bb.max_y - bb.min_y + 1.0);
        let a = pc.grain.to_radians();
        let dir = [-a.sin(), a.cos()];
        // Fadenlauf rechts neben der Beschriftung
        let gx = c[0] + 0.2 * (bb.max_x - bb.min_x);
        let gy = c[1] - 0.05 * (bb.max_y - bb.min_y);
        let grain = [
            [gx - dir[0] * half, gy - dir[1] * half],
            [gx + dir[0] * half, gy + dir[1] * half],
        ];
        pieces.push(DrawnPiece {
            name: pc.name.clone(),
            fabric: project
                .fabric(&pc.fabric_id)
                .map_or(pc.fabric_id.clone(), |f| f.name.clone()),
            origin: [0.0, 0.0],
            sizes: drawn,
            grain,
            label: [c[0], c[1] + 0.12 * (bb.max_y - bb.min_y)],
            min: [b.min_x, b.min_y],
            max: [b.max_x, b.max_y],
        });
    }

    // Reihen von oben nach unten, größte Teile zuerst
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    order.sort_by(|&a, &b| {
        let h = |i: usize| pieces[i].max[1] - pieces[i].min[1];
        h(b).partial_cmp(&h(a)).unwrap()
    });
    let gap = opts.gap.max(0.0);
    let (mut x, mut y, mut row_h, mut width) = (gap, 0.0f64, 0.0f64, 0.0f64);
    let mut placed = vec![[0.0; 2]; pieces.len()];
    for &i in &order {
        let (w, h) = (
            pieces[i].max[0] - pieces[i].min[0],
            pieces[i].max[1] - pieces[i].min[1],
        );
        if x > gap && x + w + gap > opts.sheet_width {
            y -= row_h + gap;
            x = gap;
            row_h = 0.0;
        }
        // linke obere Ecke des Teils auf (x, y - gap)
        placed[i] = [x - pieces[i].min[0], y - gap - pieces[i].max[1]];
        x += w + gap;
        row_h = row_h.max(h);
        width = width.max(x);
    }
    let height = -(y - row_h - 2.0 * gap);
    // nach oben schieben, damit alles im ersten Quadranten liegt
    for (pc, off) in pieces.iter_mut().zip(&placed) {
        let off = [off[0], off[1] + height];
        pc.origin = off;
        pc.grain = [add(pc.grain[0], off), add(pc.grain[1], off)];
        pc.label = add(pc.label, off);
        pc.min = add(pc.min, off);
        pc.max = add(pc.max, off);
        for s in &mut pc.sizes {
            s.cut = shift(&s.cut, off);
            s.sew = shift(&s.sew, off);
            for l in &mut s.internal_lines {
                *l = shift(l, off);
            }
            for (sh, _) in &mut s.shapes {
                *sh = shift(sh, off);
            }
            for n in &mut s.notches {
                n.at = add(n.at, off);
                n.to = add(n.to, off);
            }
        }
    }
    PatternSheet {
        name: project.name.clone(),
        pieces,
        width,
        height,
        size_names: names,
        sample,
    }
}

/// Farbe einer Größe (RGB) für SVG und PDF: Grundton dunkel, dann eine Reihe gut
/// unterscheidbarer Töne.
pub fn size_rgb(color: usize, count: usize) -> [u8; 3] {
    if count <= 1 {
        return [20, 20, 20];
    }
    const RAMP: [[u8; 3]; 8] = [
        [31, 119, 180],
        [44, 160, 44],
        [214, 39, 40],
        [148, 103, 189],
        [255, 127, 14],
        [23, 190, 207],
        [140, 86, 75],
        [227, 119, 194],
    ];
    RAMP[color % RAMP.len()]
}

/// Text in Windows-1252 (für DXF R12 und die PDF-Standardschriften). Die
/// deutschen Sonderzeichen liegen im Latin-1-Bereich; anderes wird zu „?“.
pub(crate) fn cp1252(s: &str) -> Vec<u8> {
    s.chars()
        .map(|c| match c as u32 {
            0x20..=0x7e | 0xa0..=0xff => c as u32 as u8,
            0x2013 => 0x96, // –
            0x2014 => 0x97, // —
            0x201e => 0x84, // „
            0x201c => 0x93, // “
            0x2026 => 0x85, // …
            _ => b'?',
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gs_model::presets::{skirt_project, tshirt_graded};

    #[test]
    fn anordnung_ueberlappt_nicht_und_bleibt_in_der_breite() {
        let p = tshirt_graded();
        let opts = PatternOptions {
            sizes: (0..7).collect(),
            sheet_width: 1500.0,
            ..Default::default()
        };
        let s = pattern_sheet(&p, &opts);
        assert_eq!(s.pieces.len(), 4);
        assert_eq!(s.size_names.len(), 7);
        for a in &s.pieces {
            assert!(a.min[0] >= 0.0 && a.min[1] >= 0.0, "{:?}", a.min);
            assert!(a.max[0] <= 1500.0 && a.max[1] <= s.height + 1e-6);
            for b in &s.pieces {
                if std::ptr::eq(a, b) {
                    continue;
                }
                let apart = a.max[0] <= b.min[0]
                    || b.max[0] <= a.min[0]
                    || a.max[1] <= b.min[1]
                    || b.max[1] <= a.min[1];
                assert!(apart, "{} und {} überlappen", a.name, b.name);
            }
        }
    }

    #[test]
    fn knipse_sitzen_auf_der_schnittkante() {
        let p = skirt_project();
        let s = pattern_sheet(&p, &PatternOptions::default());
        let n: usize = s.pieces.iter().map(|pc| pc.sizes[0].notches.len()).sum();
        assert!(n >= 4, "nur {n} Knipse");
        for pc in &s.pieces {
            let d = &pc.sizes[0];
            for k in &d.notches {
                let dist = gs_model::geometry::dist_to_polygon(k.at, &d.cut);
                assert!(
                    dist < 1.5,
                    "{}: Knips {dist:.2} mm neben der Kante",
                    pc.name
                );
                let depth = gs_model::geometry::dist(k.at, k.to);
                assert!((depth - 6.0).abs() < 1e-6);
            }
        }
    }
}
