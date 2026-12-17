//! UV-Anordnung der Schnittteile.

use crate::geometry::{P2, bounds, outline_polygon};
use crate::{Piece, Project, UvIsland};

/// Mitte eines Teils für die UV-Lage: Mitte seines Umrissrahmens (mm).
pub fn uv_center(pc: &Piece) -> P2 {
    let b = bounds(&outline_polygon(&pc.outline, 8));
    [(b.min_x + b.max_x) / 2.0, (b.min_y + b.max_y) / 2.0]
}

/// Ordnet alle Teile nebeneinander in einer UV-Kachel an (Regalpackung, höchste
/// zuerst, gleicher Maßstab für alle, `padding` mm Abstand). Gibt je Teil die Lage.
pub fn auto_islands(project: &Project, padding: f64) -> Vec<(String, UvIsland)> {
    let boxes: Vec<(usize, f64, f64)> = project
        .pieces
        .iter()
        .enumerate()
        .map(|(i, pc)| {
            let b = bounds(&outline_polygon(&pc.outline, 8));
            (i, b.max_x - b.min_x, b.max_y - b.min_y)
        })
        .collect();
    if boxes.is_empty() {
        return vec![];
    }
    let area: f64 = boxes
        .iter()
        .map(|b| (b.1 + padding) * (b.2 + padding))
        .sum();
    let row_width = boxes
        .iter()
        .map(|b| b.1 + 2.0 * padding)
        .fold(area.sqrt() * 1.15, f64::max);
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by(|&a, &b| boxes[b].2.total_cmp(&boxes[a].2));
    let (mut x, mut y, mut row_h, mut used_w) = (padding, padding, 0.0f64, 0.0f64);
    let mut placed = vec![[0.0; 2]; boxes.len()];
    for i in order {
        let (_, w, h) = boxes[i];
        if x + w + padding > row_width && x > padding {
            x = padding;
            y += row_h + padding;
            row_h = 0.0;
        }
        // Mitte des Rahmens; v zählt nach oben, Reihen laufen von oben nach unten
        placed[i] = [x + w / 2.0, y + h / 2.0];
        x += w + padding;
        row_h = row_h.max(h);
        used_w = used_w.max(x);
    }
    let used = used_w.max(y + row_h + padding);
    let scale = UvIsland::MM_PER_UV / used;
    boxes
        .iter()
        .map(|&(i, _, _)| {
            let c = placed[i];
            (
                project.pieces[i].id.clone(),
                UvIsland {
                    offset: [c[0] / used, 1.0 - c[1] / used],
                    rotation: 0.0,
                    scale,
                },
            )
        })
        .collect()
}
