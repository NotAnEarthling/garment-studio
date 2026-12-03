//! Befehle und Verlauf. Ein Befehl erzeugt aus einem Projekt ein neues; das
//! alte bleibt unverändert, Rückgängig ist damit ein Zeigerwechsel.

use crate::geometry::{dist_to_polygon, edge_length, outline_polygon, point_in_polygon};
use crate::types::*;

/// Alle Änderungen am Dokument laufen über diese Befehle.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    AddPiece(Piece),
    RemovePiece(String),
    RenamePiece {
        id: String,
        name: String,
    },
    SetPlacement {
        id: String,
        placement: Placement,
    },
    SetPieceFabric {
        id: String,
        fabric_id: String,
    },
    SetResolution {
        id: String,
        resolution: f64,
    },
    /// Fadenlauf eines Teils in Grad (0 = Kette senkrecht im Schnitt).
    SetGrain {
        id: String,
        grain: f64,
    },
    /// Ersetzt die Kennwerte des Stoffs mit derselben Kennung.
    SetFabric(Fabric),
    /// Legt einen neuen Stoff an (Kennung muss neu sein).
    AddFabric(Fabric),
    MovePoint {
        id: String,
        index: usize,
        x: f64,
        y: f64,
    },
    /// Verschiebt ein Teil auf dem Zeichenblatt (ändert die Form nicht).
    MoveOnSheet {
        id: String,
        x: f64,
        y: f64,
    },
    TranslatePiece {
        id: String,
        dx: f64,
        dy: f64,
    },
    SetPointKind {
        id: String,
        index: usize,
        kind: PointKind,
    },
    /// Fügt auf Kante `edge` bei Anteil `fraction` einen Eckpunkt ein. Nähte auf
    /// späteren Kanten rutschen um eins weiter; eine Naht auf der geteilten Kante
    /// bleibt auf der Hälfte, auf der ihr größerer Teil liegt.
    InsertPoint {
        id: String,
        edge: usize,
        x: f64,
        y: f64,
        fraction: f64,
    },
    /// Entfernt einen Punkt. Nähte auf den beiden betroffenen Kanten werden gelöscht.
    DeletePoint {
        id: String,
        index: usize,
    },
    AddSeam(Seam),
    RemoveSeam(String),
    SetSeamDirection {
        id: String,
        direction: SeamDirection,
    },
    SetSim(SimSettings),
    SetPieceState {
        id: String,
        state: PieceState,
    },
    AddInternalLine {
        piece_id: String,
        line: InternalLine,
    },
    RemoveInternalLine {
        piece_id: String,
        id: String,
    },
    SetFoldAngle {
        piece_id: String,
        id: String,
        angle: f64,
    },
    AddInternalShape {
        piece_id: String,
        shape: InternalShape,
    },
    RemoveInternalShape {
        piece_id: String,
        id: String,
    },
    SetShapeHole {
        piece_id: String,
        id: String,
        hole: bool,
    },
    AddPin(Pin),
    RemovePin(String),
    /// Entfernt alle Pins (oder nur die eines Teils).
    ClearPins(Option<String>),
}

/// Liegt ein Punkt im Teil (Rand eingeschlossen)?
fn inside_piece(pc: &Piece, p: Vec2) -> bool {
    let poly = outline_polygon(&pc.outline, 16);
    point_in_polygon(p, &poly) || dist_to_polygon(p, &poly) < 0.5
}

fn map_piece(
    p: &Project,
    id: &str,
    f: impl FnOnce(&mut Piece) -> Result<(), String>,
) -> Result<Project, String> {
    let mut next = p.clone();
    let pc = next
        .pieces
        .iter_mut()
        .find(|x| x.id == id)
        .ok_or_else(|| format!("Schnittteil {id} gibt es nicht"))?;
    f(pc)?;
    Ok(next)
}

fn map_seam_sides(p: &mut Project, piece_id: &str, f: impl Fn(&SeamSide) -> Option<SeamSide>) {
    let map = |side: &[SeamSide]| -> Vec<SeamSide> {
        side.iter()
            .filter_map(|s| {
                if s.piece_id == piece_id {
                    f(s)
                } else {
                    Some(s.clone())
                }
            })
            .collect()
    };
    p.seams = p
        .seams
        .iter()
        .filter_map(|s| {
            let (a, b) = (map(&s.a), map(&s.b));
            (!a.is_empty() && !b.is_empty()).then(|| Seam { a, b, ..s.clone() })
        })
        .collect();
}

impl Command {
    pub fn apply(&self, p: &Project) -> Result<Project, String> {
        match self {
            Command::AddPiece(piece) => {
                if p.piece(&piece.id).is_some() {
                    return Err(format!("Schnittteil {} gibt es schon", piece.id));
                }
                if piece.outline.len() < 3 {
                    return Err("Ein Schnittteil braucht mindestens drei Punkte".into());
                }
                let mut next = p.clone();
                next.pieces.push(piece.clone());
                Ok(next)
            }
            Command::RemovePiece(id) => {
                let mut next = p.clone();
                next.pieces.retain(|x| &x.id != id);
                next.seams.retain(|s| !s.touches(id));
                next.pins.retain(|x| &x.piece_id != id);
                Ok(next)
            }
            Command::RenamePiece { id, name } => map_piece(p, id, |pc| {
                pc.name = name.clone();
                Ok(())
            }),
            Command::SetPlacement { id, placement } => map_piece(p, id, |pc| {
                pc.placement = placement.clone();
                Ok(())
            }),
            Command::SetPieceFabric { id, fabric_id } => {
                if p.fabric(fabric_id).is_none() {
                    return Err(format!("Stoff {fabric_id} gibt es nicht"));
                }
                map_piece(p, id, |pc| {
                    pc.fabric_id = fabric_id.clone();
                    Ok(())
                })
            }
            Command::SetGrain { id, grain } => map_piece(p, id, |pc| {
                pc.grain = grain.rem_euclid(360.0);
                Ok(())
            }),
            Command::SetFabric(f) => {
                let mut next = p.clone();
                let slot = next
                    .fabrics
                    .iter_mut()
                    .find(|x| x.id == f.id)
                    .ok_or_else(|| format!("Stoff {} gibt es nicht", f.id))?;
                *slot = f.sanitized();
                Ok(next)
            }
            Command::AddFabric(f) => {
                if p.fabric(&f.id).is_some() {
                    return Err(format!("Stoff {} gibt es schon", f.id));
                }
                let mut next = p.clone();
                next.fabrics.push(f.sanitized());
                Ok(next)
            }
            Command::SetResolution { id, resolution } => map_piece(p, id, |pc| {
                pc.resolution = resolution.max(4.0);
                Ok(())
            }),
            Command::MovePoint { id, index, x, y } => map_piece(p, id, |pc| {
                let pt = pc.outline.get_mut(*index).ok_or("Punkt gibt es nicht")?;
                pt.x = *x;
                pt.y = *y;
                Ok(())
            }),
            Command::MoveOnSheet { id, x, y } => map_piece(p, id, |pc| {
                pc.sheet = Some([*x, *y]);
                Ok(())
            }),
            Command::TranslatePiece { id, dx, dy } => map_piece(p, id, |pc| {
                for pt in &mut pc.outline {
                    pt.x += dx;
                    pt.y += dy;
                }
                Ok(())
            }),
            Command::SetPointKind { id, index, kind } => map_piece(p, id, |pc| {
                let pt = pc.outline.get_mut(*index).ok_or("Punkt gibt es nicht")?;
                *pt = OutlinePoint {
                    x: pt.x,
                    y: pt.y,
                    kind: *kind,
                    handle_in: None,
                    handle_out: None,
                };
                Ok(())
            }),
            Command::InsertPoint {
                id,
                edge,
                x,
                y,
                fraction,
            } => {
                let edge = *edge;
                let f = fraction.clamp(0.001, 0.999);
                let mut next = map_piece(p, id, |pc| {
                    if edge >= pc.outline.len() {
                        return Err(format!("Kante {edge} gibt es nicht"));
                    }
                    pc.outline.insert(edge + 1, OutlinePoint::corner(*x, *y));
                    Ok(())
                })?;
                map_seam_sides(&mut next, id, |s| {
                    if s.edge > edge {
                        return Some(SeamSide {
                            edge: s.edge + 1,
                            ..s.clone()
                        });
                    }
                    if s.edge < edge {
                        return Some(s.clone());
                    }
                    let (lo, hi) = (s.from.min(s.to), s.from.max(s.to));
                    let in_first = (hi.min(f) - lo).max(0.0);
                    let in_second = (hi - lo.max(f)).max(0.0);
                    let rev = s.from > s.to;
                    if in_first >= in_second {
                        let (a, b) = (lo.min(f) / f, hi.min(f) / f);
                        let (from, to) = if rev { (b, a) } else { (a, b) };
                        Some(SeamSide {
                            from,
                            to,
                            ..s.clone()
                        })
                    } else {
                        let (a, b) = ((lo.max(f) - f) / (1.0 - f), (hi - f) / (1.0 - f));
                        let (from, to) = if rev { (b, a) } else { (a, b) };
                        Some(SeamSide {
                            edge: edge + 1,
                            from,
                            to,
                            ..s.clone()
                        })
                    }
                });
                Ok(next)
            }
            Command::DeletePoint { id, index } => {
                let index = *index;
                let pc = p
                    .piece(id)
                    .ok_or_else(|| format!("Schnittteil {id} gibt es nicht"))?;
                let n = pc.outline.len();
                if n <= 3 {
                    return Err("Ein Schnittteil braucht mindestens drei Punkte".into());
                }
                if index >= n {
                    return Err("Punkt gibt es nicht".into());
                }
                let before = (index + n - 1) % n;
                let mut next = map_piece(p, id, |x| {
                    x.outline.remove(index);
                    Ok(())
                })?;
                map_seam_sides(&mut next, id, |s| {
                    if s.edge == index || s.edge == before {
                        None
                    } else if s.edge > index {
                        Some(SeamSide {
                            edge: s.edge - 1,
                            ..s.clone()
                        })
                    } else {
                        Some(s.clone())
                    }
                });
                Ok(next)
            }
            Command::AddSeam(seam) => {
                if seam.a.is_empty() || seam.b.is_empty() {
                    return Err("Jede Nahtseite braucht mindestens einen Abschnitt".into());
                }
                for side in seam.sides() {
                    let pc = p.piece(&side.piece_id).ok_or_else(|| {
                        format!("Naht verweist auf unbekanntes Teil {}", side.piece_id)
                    })?;
                    if side.edge >= pc.outline.len() {
                        return Err(format!("Kante {} gibt es an {} nicht", side.edge, pc.name));
                    }
                    if !(0.0..=1.0).contains(&side.from)
                        || !(0.0..=1.0).contains(&side.to)
                        || (side.to - side.from).abs() < 1e-3
                    {
                        return Err(
                            "Nahtabschnitt muss zwischen 0 und 1 liegen und Länge haben".into()
                        );
                    }
                }
                for x in &seam.a {
                    for y in &seam.b {
                        if x.piece_id == y.piece_id && x.edge == y.edge {
                            let (a0, a1) = (x.from.min(x.to), x.from.max(x.to));
                            let (b0, b1) = (y.from.min(y.to), y.from.max(y.to));
                            if a0.max(b0) < a1.min(b1) - 1e-6 {
                                return Err(
                                    "Eine Kante kann nicht mit sich selbst vernäht werden".into()
                                );
                            }
                        }
                    }
                }
                if p.seams.iter().any(|s| s.id == seam.id) {
                    return Err(format!("Naht {} gibt es schon", seam.id));
                }
                let mut next = p.clone();
                next.seams.push(seam.clone());
                Ok(next)
            }
            Command::RemoveSeam(id) => {
                let mut next = p.clone();
                next.seams.retain(|s| &s.id != id);
                Ok(next)
            }
            Command::SetSeamDirection { id, direction } => {
                let mut next = p.clone();
                let s = next
                    .seams
                    .iter_mut()
                    .find(|s| &s.id == id)
                    .ok_or_else(|| format!("Naht {id} gibt es nicht"))?;
                s.direction = *direction;
                Ok(next)
            }
            Command::SetSim(sim) => Ok(Project {
                sim: sim.clone(),
                ..p.clone()
            }),
            Command::SetPieceState { id, state } => map_piece(p, id, |pc| {
                pc.state = *state;
                Ok(())
            }),
            Command::AddInternalLine { piece_id, line } => {
                if line.points.len() < 2 {
                    return Err("Eine Innenlinie braucht mindestens zwei Punkte".into());
                }
                map_piece(p, piece_id, |pc| {
                    if !line.points.iter().all(|&q| inside_piece(pc, q)) {
                        return Err("Die Innenlinie muss im Teil liegen".into());
                    }
                    pc.internal_lines.push(line.clone());
                    Ok(())
                })
            }
            Command::RemoveInternalLine { piece_id, id } => map_piece(p, piece_id, |pc| {
                pc.internal_lines.retain(|l| &l.id != id);
                Ok(())
            }),
            Command::SetFoldAngle {
                piece_id,
                id,
                angle,
            } => map_piece(p, piece_id, |pc| {
                let l = pc
                    .internal_lines
                    .iter_mut()
                    .find(|l| &l.id == id)
                    .ok_or("Innenlinie gibt es nicht")?;
                l.fold_angle = angle.clamp(0.0, 360.0);
                Ok(())
            }),
            Command::AddInternalShape { piece_id, shape } => {
                if shape.outline.len() < 3 {
                    return Err("Eine Innenform braucht mindestens drei Punkte".into());
                }
                map_piece(p, piece_id, |pc| {
                    if !shape.outline.iter().all(|q| inside_piece(pc, q.pos())) {
                        return Err("Die Innenform muss im Teil liegen".into());
                    }
                    pc.internal_shapes.push(shape.clone());
                    Ok(())
                })
            }
            Command::RemoveInternalShape { piece_id, id } => map_piece(p, piece_id, |pc| {
                pc.internal_shapes.retain(|l| &l.id != id);
                Ok(())
            }),
            Command::SetShapeHole { piece_id, id, hole } => map_piece(p, piece_id, |pc| {
                let sh = pc
                    .internal_shapes
                    .iter_mut()
                    .find(|l| &l.id == id)
                    .ok_or("Innenform gibt es nicht")?;
                sh.hole = *hole;
                Ok(())
            }),
            Command::AddPin(pin) => {
                if p.piece(&pin.piece_id).is_none() {
                    return Err(format!("Schnittteil {} gibt es nicht", pin.piece_id));
                }
                if p.pins.iter().any(|x| x.id == pin.id) {
                    return Err(format!("Pin {} gibt es schon", pin.id));
                }
                let mut next = p.clone();
                next.pins.push(pin.clone());
                Ok(next)
            }
            Command::RemovePin(id) => {
                let mut next = p.clone();
                next.pins.retain(|x| &x.id != id);
                Ok(next)
            }
            Command::ClearPins(piece) => {
                let mut next = p.clone();
                next.pins
                    .retain(|x| piece.as_ref().is_some_and(|id| &x.piece_id != id));
                Ok(next)
            }
        }
    }
}

/// Länge einer Nahtseite (Summe ihrer Abschnitte) in mm.
pub fn seam_length(p: &Project, side: &[SeamSide]) -> f64 {
    side.iter().map(|s| seam_side_length(p, s)).sum()
}

/// Länge eines Nahtabschnitts in mm.
pub fn seam_side_length(p: &Project, s: &SeamSide) -> f64 {
    p.piece(&s.piece_id)
        .map(|pc| edge_length(&pc.outline, s.edge) * (s.to - s.from).abs())
        .unwrap_or(0.0)
}

/// Verlauf mit Rückgängig/Wiederholen. Ziehen mit der Maus wird zu einem Schritt zusammengefasst.
pub struct History {
    present: Project,
    past: Vec<Project>,
    future: Vec<Project>,
    in_gesture: bool,
    gesture_changed: bool,
    limit: usize,
    /// Zählt jede Änderung von `present`; Ansichten erkennen daran, ob sie neu rechnen müssen.
    revision: u64,
}

impl History {
    pub fn new(present: Project) -> Self {
        Self {
            present,
            past: vec![],
            future: vec![],
            in_gesture: false,
            gesture_changed: false,
            limit: 200,
            revision: 0,
        }
    }

    pub fn present(&self) -> &Project {
        &self.present
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn apply(&mut self, cmd: &Command) -> Result<(), String> {
        let next = cmd.apply(&self.present)?;
        if next == self.present {
            return Ok(());
        }
        if !self.in_gesture || !self.gesture_changed {
            self.push_past();
        }
        if self.in_gesture {
            self.gesture_changed = true;
        }
        self.future.clear();
        self.present = next;
        self.revision += 1;
        Ok(())
    }

    fn push_past(&mut self) {
        self.past.push(self.present.clone());
        if self.past.len() > self.limit {
            self.past.remove(0);
        }
    }

    /// Beginnt eine Geste (z. B. Punkt ziehen); alle Befehle bis `end_gesture` werden ein Schritt.
    pub fn begin_gesture(&mut self) {
        self.in_gesture = true;
        self.gesture_changed = false;
    }

    pub fn end_gesture(&mut self) {
        self.in_gesture = false;
        self.gesture_changed = false;
    }

    /// Ersetzt das ganze Dokument (z. B. Datei öffnen); rückgängig machbar.
    pub fn replace(&mut self, p: Project) {
        self.push_past();
        self.future.clear();
        self.present = p;
        self.revision += 1;
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.past.pop() {
            self.future.push(std::mem::replace(&mut self.present, prev));
            self.revision += 1;
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.future.pop() {
            self.past.push(std::mem::replace(&mut self.present, next));
            self.revision += 1;
        }
    }
}
