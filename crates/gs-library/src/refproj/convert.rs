//! Dokument → Garment-Studio-Projekt.
//!
//! Übernommen werden Schnittteile (Kontur in mm, Lage auf dem Blatt), Nähte
//! (Kantenabschnitte beider Seiten) und je Stoff Name, Dicke, Flächengewicht
//! und Reibung. Steifigkeiten verwenden vorerst Garment-Studio-Werte, weil
//! die Einheiten der gespeicherten Kennwerte noch nicht geeicht sind.

use gs_model::{
    Fabric, OutlinePoint, Piece, PieceState, Placement, PlacementSlot, Project, Seam,
    SeamDirection, SeamSide,
};

use super::pac::Value;
use crate::LibraryError;

/// Was beim Übernehmen vereinfacht wurde.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportReport {
    /// Kanten, die nicht gerade sind und als Gerade übernommen wurden
    pub curved_edges: usize,
    /// Nähte, die sich nicht zuordnen ließen
    pub skipped_seams: usize,
}

fn name_of(v: &Value) -> Option<String> {
    let e = v.get("mapElement").unwrap_or(v);
    e.get("qsNameUTF8")
        .and_then(Value::str)
        .filter(|s| !s.is_empty())
        .or_else(|| e.get("qsName").and_then(Value::str))
        .filter(|s| !s.is_empty())
}

fn missing(what: &str) -> LibraryError {
    LibraryError::new(format!("Projektdatei: {what} fehlt"))
}

/// Liefert das Projekt und einen Bericht über Vereinfachungen.
pub fn to_project(
    doc: &Value,
    fallback_name: &str,
) -> Result<(Project, ImportReport), LibraryError> {
    let mut report = ImportReport::default();
    let mut project = gs_model::presets::empty_project();
    project.name = fallback_name.to_string();
    project.grading = None;
    project.pins.clear();

    // Stoffe
    let mut fabrics = Vec::new();
    for (i, f) in doc
        .get("listFabric")
        .map(Value::items)
        .unwrap_or(&[])
        .iter()
        .enumerate()
    {
        let mut fab = Fabric {
            id: format!("ref-stoff-{}", i + 1),
            name: f
                .get("qsFabricNameUTF8")
                .and_then(Value::str)
                .filter(|s| !s.is_empty())
                .or_else(|| name_of(f))
                .unwrap_or_else(|| format!("Stoff {}", i + 1)),
            ..Fabric::default()
        };
        if let Some(ph) = f.get("mapPhysical") {
            if let Some(t) = ph.get("fThickness").and_then(Value::f32) {
                fab.thickness = t as f64;
            }
            // g/mm² → g/m²
            if let Some(d) = ph.get("fDensity").and_then(Value::f32) {
                fab.density = d as f64 * 1.0e6;
            }
            if let Some(r) = ph.get("fFriction").and_then(Value::f32) {
                fab.friction = r as f64;
            }
        }
        fabrics.push(fab.sanitized());
    }
    if fabrics.is_empty() {
        fabrics.push(Fabric {
            id: "ref-stoff-1".into(),
            ..Fabric::default()
        });
    }

    // Schnittteile
    let patterns = doc
        .at(&["mapPatternEditor", "mapPatternList", "listPattern"])
        .map(Value::items)
        .unwrap_or(&[]);
    // je Teil: Kantenindex der Datei → Kantenindex in Garment Studio
    let mut line_maps: Vec<Vec<Option<usize>>> = Vec::new();
    for (i, pat) in patterns.iter().enumerate() {
        let shape = pat.get("mapShape2D").ok_or_else(|| missing("Teilform"))?;
        let points: Vec<[f32; 2]> = shape
            .get("listPoint")
            .map(Value::items)
            .unwrap_or(&[])
            .iter()
            .map(|p| {
                p.get("v2Position")
                    .and_then(Value::vec2)
                    .ok_or_else(|| missing("Punktlage"))
            })
            .collect::<Result<_, _>>()?;
        let lines: Vec<(usize, usize, bool)> = shape
            .get("listLine")
            .map(Value::items)
            .unwrap_or(&[])
            .iter()
            .map(|l| {
                let s = l.get("uiStartPointIndex").and_then(Value::u32).unwrap_or(0) as usize;
                let e = l.get("uiEndPointIndex").and_then(Value::u32).unwrap_or(0) as usize;
                let straight = l.get("iLineType").and_then(Value::i32).unwrap_or(0) == 0;
                (s, e, straight)
            })
            .collect();
        // Kontur entlang der Linien: Startpunkt jeder Linie, in Linienreihenfolge.
        let mut outline = Vec::new();
        let mut map = vec![None; lines.len()];
        for (k, &(s, _, straight)) in lines.iter().enumerate() {
            let p = points.get(s).ok_or_else(|| missing("Linienpunkt"))?;
            outline.push(OutlinePoint::corner(p[0] as f64, p[1] as f64));
            map[k] = Some(k);
            if !straight {
                report.curved_edges += 1;
            }
        }
        if outline.len() < 3 {
            outline = points
                .iter()
                .map(|p| OutlinePoint::corner(p[0] as f64, p[1] as f64))
                .collect();
            map = (0..outline.len()).map(Some).collect();
        }
        let sheet = shape
            .at(&["mapTransformer2D", "m3Matrix"])
            .and_then(Value::mat3)
            .map(|m| [m[6] as f64, m[7] as f64]);
        let fab_idx = pat
            .at(&["mapFabricShape2D", "iFabricIndex"])
            .and_then(Value::i32)
            .filter(|&k| k >= 0 && (k as usize) < fabrics.len())
            .unwrap_or(0) as usize;
        project.pieces.push(Piece {
            id: format!("teil-{}", i + 1),
            name: name_of(pat).unwrap_or_else(|| format!("Teil {}", i + 1)),
            outline,
            grain: 0.0,
            fabric_id: fabrics[fab_idx].id.clone(),
            resolution: gs_model::presets::DEFAULT_RESOLUTION,
            placement: Placement {
                slot: PlacementSlot::Front,
                offset: [0.0, 0.0],
                distance: 0.0,
            },
            sheet,
            internal_lines: vec![],
            internal_shapes: vec![],
            state: PieceState::Active,
            seam_allowance: 0.0,
            elastics: vec![],
            interfacings: vec![],
            layer: 0,
        });
        line_maps.push(map);
    }
    project.fabrics = fabrics;

    // Nähte
    let groups = doc
        .at(&[
            "mapPatternEditor",
            "mapSeamLinePairGroup",
            "listSeamLinePairGroup",
        ])
        .map(Value::items)
        .unwrap_or(&[]);
    for (gi, g) in groups.iter().enumerate() {
        let side = |key: &str| -> Option<(Vec<SeamSide>, bool)> {
            let mut out = Vec::new();
            let mut reversed = false;
            for pl in g.get(key)?.items() {
                let piece = pl.get("uiSelfIndex")?.u32()? as usize;
                let first = pl.get("uiStartIndex")?.u32()? as usize;
                let last = pl.get("uiEndIndex")?.u32()? as usize;
                let rs = pl.get("fRatioStart")?.f32()? as f64;
                let re = pl.get("fRatioEnd")?.f32()? as f64;
                let map = line_maps.get(piece)?;
                let id = &project.pieces.get(piece)?.id;
                let n = map.len();
                if first >= n || last >= n {
                    return None;
                }
                let edge = |l: usize| map[l];
                if first == last {
                    reversed = rs > re;
                    out.push(SeamSide {
                        piece_id: id.clone(),
                        edge: edge(first)?,
                        from: rs.min(re),
                        to: rs.max(re),
                    });
                    continue;
                }
                // Über mehrere Linien: vorwärts (Index steigt) oder rückwärts.
                // Abgelegt wird in Kantenrichtung, vom kleineren Ende aus.
                let forward = pl
                    .get("bDirection")
                    .and_then(Value::bool)
                    .unwrap_or(rs <= re);
                reversed = !forward;
                let (lo, hi, r_lo, r_hi) = if forward {
                    (first, last, rs, re)
                } else {
                    (last, first, re, rs)
                };
                let mut l = lo;
                loop {
                    let from = if l == lo { r_lo } else { 0.0 };
                    let to = if l == hi { r_hi } else { 1.0 };
                    if to > from {
                        out.push(SeamSide {
                            piece_id: id.clone(),
                            edge: edge(l)?,
                            from: from.clamp(0.0, 1.0),
                            to: to.clamp(0.0, 1.0),
                        });
                    }
                    if l == hi {
                        break;
                    }
                    l = (l + 1) % n;
                }
            }
            (!out.is_empty()).then_some((out, reversed))
        };
        match (side("listParamLineGroup0"), side("listParamLineGroup1")) {
            (Some((a, ra)), Some((b, rb))) => project.seams.push(Seam {
                id: format!("naht-{}", gi + 1),
                a,
                b,
                direction: if ra == rb {
                    SeamDirection::Same
                } else {
                    SeamDirection::Opposite
                },
            }),
            _ => report.skipped_seams += 1,
        }
    }
    Ok((project, report))
}
