//! Befehle und Verlauf. Ein Befehl erzeugt aus einem Projekt ein neues; das
//! alte bleibt unverändert, Rückgängig ist damit ein Zeigerwechsel.

use crate::geometry::{
    P2, bounds, dist_to_polygon, edge_control_points, edge_length, edge_table_default, is_straight,
    outline_polygon, param_at_fraction, point_at_fraction, point_in_polygon, split_bezier,
};
use crate::trims::{Button, Buttonhole, HookLoop, Lacing, Piping, Tack, Topstitch, Zipper};
use crate::types::*;
use serde::{Deserialize, Serialize};

mod cut;
mod distress;
mod spread;
mod trace;

/// Ein Stück Zubehör (für [`Command::SetTrim`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Trim {
    Topstitch(Topstitch),
    Button(Button),
    Buttonhole(Buttonhole),
    Zipper(Zipper),
    Tack(Tack),
    HookLoop(HookLoop),
    Piping(Piping),
    Lacing(Lacing),
}

impl Trim {
    pub fn id(&self) -> &str {
        match self {
            Trim::Topstitch(x) => &x.id,
            Trim::Button(x) => &x.id,
            Trim::Buttonhole(x) => &x.id,
            Trim::Zipper(x) => &x.id,
            Trim::Tack(x) => &x.id,
            Trim::HookLoop(x) => &x.id,
            Trim::Piping(x) => &x.id,
            Trim::Lacing(x) => &x.id,
        }
    }
}

/// Alle Änderungen am Dokument laufen über diese Befehle.
///
/// Als JSON (etwa für die Fernsteuerung) steht der Name des Befehls außen, die Felder
/// innen in camelCase wie in der Projektdatei: `{"SetPieceFabric": {"id": "front",
/// "fabricId": "denim"}}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all_fields = "camelCase")]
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
    /// Lage eines Teils (höhere Lagen liegen außen).
    SetLayer {
        id: String,
        layer: u32,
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
    /// Qualitätsstufe: Netzweite aller Teile (mm) und Teilschritte je Bild.
    SetQuality {
        resolution: f64,
        substeps: u32,
    },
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
    /// Legt Zubehör an oder ersetzt das mit derselben Kennung.
    SetTrim(Trim),
    /// Entfernt Zubehör; ein Knopf öffnet dabei die zugehörigen Knopflöcher.
    RemoveTrim(String),
    /// Setzt die Bézier-Griffe eines Konturpunkts (relativ zum Punkt).
    SetHandles {
        id: String,
        index: usize,
        handle_in: Option<Vec2>,
        handle_out: Option<Vec2>,
    },
    /// Nahtzugabe des ganzen Teils (mm, 0 = keine).
    SetSeamAllowance {
        id: String,
        width: f64,
    },
    /// Eigene Nahtzugabe einer Kante; `None` übernimmt wieder die des Teils.
    SetEdgeAllowance {
        id: String,
        edge: usize,
        width: Option<f64>,
    },
    /// Spiegelt ein Teil an seiner Mitte. Nähte, Innenlinien und Pins wandern mit.
    MirrorPiece {
        id: String,
        axis: MirrorAxis,
    },
    /// Legt eine seitenverkehrte Kopie an (z. B. linkes Vorderteil aus dem rechten).
    DuplicateMirrored {
        id: String,
        new_id: String,
    },
    /// Klappt ein halbes Teil an einer geraden Kante (Stoffbruch) zum ganzen Teil auf.
    Unfold {
        id: String,
        edge: usize,
    },
    /// Schneidet einen Abnäher (Keil) in die Kante `edge` und vernäht seine Schenkel.
    /// `fraction` ist die Mitte (Anteil der Bogenlänge), `width` die Öffnung an der
    /// Kante und `depth` die Länge bis zur Spitze (mm).
    AddDart {
        id: String,
        edge: usize,
        fraction: f64,
        width: f64,
        depth: f64,
        seam_id: String,
    },
    /// Fügt einen Gummizug oder eine Kräuselung hinzu.
    AddElastic {
        piece_id: String,
        elastic: Elastic,
    },
    /// Ersetzt den Gummizug mit derselben Kennung.
    SetElastic {
        piece_id: String,
        elastic: Elastic,
    },
    RemoveElastic {
        piece_id: String,
        id: String,
    },
    /// Fügt eine Einlage hinzu.
    AddInterfacing {
        piece_id: String,
        interfacing: Interfacing,
    },
    /// Ersetzt die Einlage mit derselben Kennung.
    SetInterfacing {
        piece_id: String,
        interfacing: Interfacing,
    },
    RemoveInterfacing {
        piece_id: String,
        id: String,
    },
    /// Farben und Druckmotive (schneller Entwurf) ersetzen.
    SetDesign(crate::design::Design),
    /// Setzt oder entfernt den Größensatz.
    SetGrading(Option<crate::grading::Grading>),
    /// Wählt die Größe, die simuliert und angezeigt wird.
    SetActiveSize(usize),
    /// Gradierregel eines Konturpunkts (mm je Größenschritt); `None` löscht sie.
    SetGrade {
        id: String,
        index: usize,
        grade: Option<Vec2>,
    },
    /// Proportionale Gradierregeln für ein Teil: ganze Breite und Länge wachsen
    /// je Größe um `width` bzw. `length` mm.
    AutoGrade {
        id: String,
        width: f64,
        length: f64,
    },
    /// Teilt ein Teil entlang der Innenlinie `line_id` in zwei; der Teil auf der
    /// rechten Seite der Linie (in Laufrichtung) wird zum neuen Teil `new_id`. Mit
    /// `seam_id` verbindet eine Naht die Schnittkanten (Schneiden und Nähen), ohne
    /// werden nur die Teile getrennt. Reicht die Linie nicht ganz bis an die Kontur,
    /// wird sie bis dorthin verlängert (höchstens 5 cm).
    CutPiece {
        id: String,
        line_id: String,
        new_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seam_id: Option<String>,
    },
    /// Zeichnet die Fläche um den Punkt `at` (mm im Teil) als neues Teil `new_id`
    /// nach. Begrenzt wird sie von der Kontur und den Innenlinien, die von Kontur zu
    /// Kontur reichen; liegt der Punkt in einer Innenform, wird deren Kontur das
    /// neue Teil. Das Ausgangsteil bleibt unverändert, das neue liegt eine Lage
    /// weiter außen (z. B. aufgesetzte Tasche aus eingezeichneten Linien).
    TraceArea {
        id: String,
        at: Vec2,
        new_id: String,
    },
    /// Nachzeichnen im Linienmodus: gewählte Konturkanten und Innenlinien, die zusammen eine
    /// Fläche umschließen, als neues Teil (`new_id`) oder mit `as_shape` als Innenform
    TraceLines {
        id: String,
        #[serde(default)]
        edges: Vec<usize>,
        #[serde(default)]
        lines: Vec<String>,
        new_id: String,
        #[serde(default)]
        as_shape: bool,
    },
    /// Setzt eine Dampfstelle (Schrumpfen oder Weiten) oder ersetzt die mit derselben Kennung.
    SetSteam {
        piece_id: String,
        steam: Steam,
    },
    /// Setzt oder entfernt die Füllung (Daunen, Vlies) zwischen dem Teil und seiner Partnerlage.
    SetFilling {
        piece_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filling: Option<Filling>,
    },
    /// Setzt eine Abnutzungsstelle (Loch, Destroyed, Abrieb, Laufmasche, Fransen) oder
    /// ersetzt die mit derselben Kennung.
    SetDistress {
        piece_id: String,
        distress: crate::distress::Distress,
    },
    /// Entfernt eine Abnutzungsstelle; ohne `id` alle des Teils.
    RemoveDistress {
        piece_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    /// Entfernt eine Dampfstelle; ohne `id` alle des Teils.
    /// Legt einen Maßpunkt an oder ersetzt den mit gleicher `id`.
    SetMeasure(Measure),
    /// Animation der Figur setzen (leer = keine)
    SetAnimation(Vec<AnimationKey>),
    /// Teil in 2D-x um `sx` und in 2D-y um `sy` um seine Mitte strecken (0,5 … 2),
    /// samt Innenlinien, Innenformen, Dampfstellen, Nadeln und Zubehörpunkten
    ScalePiece {
        id: String,
        sx: f64,
        sy: f64,
    },
    /// Preis je Einheit (€) einer Stücklistenzeile setzen (`None` entfernt ihn)
    SetBomPrice {
        key: String,
        price: Option<f64>,
    },
    /// Setzt die UV-Lage eines Teils (`None`: automatisch anordnen).
    SetUv {
        piece_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        uv: Option<UvIsland>,
    },
    /// Speichert die aktuelle Oberfläche als Farbvariante (neu oder überschreibt
    /// die mit gleicher `id`).
    SaveColorway {
        id: String,
        name: String,
    },
    /// Übernimmt die Oberfläche einer Farbvariante.
    ApplyColorway(String),
    RemoveColorway(String),
    RemoveMeasure(String),
    RemoveSteam {
        piece_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    /// Legt `count` Messer- oder Kellerfalten ein (`boxed`): das Teil wird parallel zur Linie `start`→`end`
    /// (von Kante zu Kante) aufgeschnitten und je Falte um 2 × `depth` mm breiter;
    /// die Falten folgen im Abstand `spacing` zur Seite `left` (links in
    /// Linienrichtung) bzw. rechts. Je Falte entstehen ein Innenbruch (360°) und ein
    /// Außenbruch (0°). Mit `tack_start` werden die Falten an der Kante beim
    /// Linienanfang zugeheftet (wie beim Annähen an den Bund).
    AddPleats {
        id: String,
        start: Vec2,
        end: Vec2,
        #[serde(default)]
        left: bool,
        count: u32,
        depth: f64,
        spacing: f64,
        #[serde(default)]
        tack_start: bool,
        /// Kellerfalten statt Messerfalten: je Falte 4 × `depth` breiter, zwei Brüche
        /// stoßen außen in der Mitte aneinander, zwei liegen innen
        #[serde(default)]
        boxed: bool,
    },
    /// Fülle (Schlitzen und Spreizen): schneidet an der Linie `start`→`end` auf und
    /// dreht die Seite `left`/rechts um das Linienende, bis die Lücke am
    /// Linienanfang `amount` mm breit ist.
    SpreadFan {
        id: String,
        start: Vec2,
        end: Vec2,
        #[serde(default)]
        left: bool,
        amount: f64,
    },
}

/// Spiegelachse für [`Command::MirrorPiece`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MirrorAxis {
    /// links und rechts tauschen
    Vertical,
    /// oben und unten tauschen
    Horizontal,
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
    let one = |s: &SeamSide| {
        if s.piece_id == piece_id {
            f(s)
        } else {
            Some(s.clone())
        }
    };
    // Maßpunkte: als winziger Abschnitt durch dieselbe Abbildung schicken
    p.measures = p
        .measures
        .iter()
        .filter_map(|m| {
            let mut m = m.clone();
            for pt in [&mut m.a, &mut m.b] {
                if pt.piece_id != piece_id {
                    continue;
                }
                const D: f64 = 1e-4;
                let (from, to) = if pt.t + D <= 1.0 {
                    (pt.t, pt.t + D)
                } else {
                    (pt.t - D, pt.t)
                };
                let s = f(&SeamSide {
                    piece_id: piece_id.to_string(),
                    edge: pt.edge,
                    from,
                    to,
                })?;
                pt.t = if from == pt.t { s.from } else { s.to };
                pt.edge = s.edge;
                pt.piece_id = s.piece_id;
            }
            Some(m)
        })
        .collect();
    let t = &mut p.trims;
    t.topstitches = t
        .topstitches
        .iter()
        .filter_map(|x| {
            Some(Topstitch {
                side: one(&x.side)?,
                ..x.clone()
            })
        })
        .collect();
    t.pipings = t
        .pipings
        .iter()
        .filter_map(|x| {
            Some(Piping {
                side: one(&x.side)?,
                ..x.clone()
            })
        })
        .collect();
    t.zippers = t
        .zippers
        .iter()
        .filter_map(|z| {
            Some(Zipper {
                a: one(&z.a)?,
                b: one(&z.b)?,
                ..z.clone()
            })
        })
        .collect();
    // Gummizüge und Einlagen an Kanten wandern genauso mit.
    let Some(pc) = p.pieces.iter_mut().find(|x| x.id == piece_id) else {
        return;
    };
    let side = |edge: usize, from: f64, to: f64| SeamSide {
        piece_id: piece_id.to_string(),
        edge,
        from,
        to,
    };
    pc.elastics.retain_mut(|el| match &mut el.along {
        Along::Edge { edge, from, to } => match f(&side(*edge, *from, *to)) {
            Some(s) => {
                (*edge, *from, *to) = (s.edge, s.from, s.to);
                true
            }
            None => false,
        },
        Along::Line { .. } => true,
    });
    pc.interfacings.retain_mut(|it| match &mut it.area {
        InterfacingArea::Edge { edge, .. } => match f(&side(*edge, 0.0, 1.0)) {
            Some(s) => {
                *edge = s.edge;
                true
            }
            None => false,
        },
        _ => true,
    });
}

fn check_side(p: &Project, side: &SeamSide) -> Result<(), String> {
    let pc = p
        .piece(&side.piece_id)
        .ok_or_else(|| format!("Teil {} gibt es nicht", side.piece_id))?;
    if side.edge >= pc.outline.len() {
        return Err(format!("Kante {} gibt es an {} nicht", side.edge, pc.name));
    }
    if !(0.0..=1.0).contains(&side.from)
        || !(0.0..=1.0).contains(&side.to)
        || (side.to - side.from).abs() < 1e-3
    {
        return Err("Abschnitt muss zwischen 0 und 1 liegen und Länge haben".into());
    }
    Ok(())
}

fn set_trim(p: &Project, trim: &Trim) -> Result<Project, String> {
    let id = trim.id();
    if id.is_empty() {
        return Err("Zubehör braucht eine Kennung".into());
    }
    let exists = p.trims.contains(id);
    if !exists && p.piece(id).is_some() {
        return Err(format!("Kennung {id} ist schon vergeben"));
    }
    let has_piece = |pid: &str| {
        p.piece(pid)
            .map(|_| ())
            .ok_or_else(|| format!("Teil {pid} gibt es nicht"))
    };
    let pos = |v: f64, lo: f64, hi: f64| if v.is_finite() { v.clamp(lo, hi) } else { lo };
    let mut next = p.clone();
    let t = &mut next.trims;
    // dieselbe Kennung in einer anderen Liste wäre doppelt
    let kind_matches = match trim {
        Trim::Topstitch(_) => t.topstitches.iter().any(|x| x.id == id),
        Trim::Button(_) => t.buttons.iter().any(|x| x.id == id),
        Trim::Buttonhole(_) => t.buttonholes.iter().any(|x| x.id == id),
        Trim::Zipper(_) => t.zippers.iter().any(|x| x.id == id),
        Trim::Tack(_) => t.tacks.iter().any(|x| x.id == id),
        Trim::HookLoop(_) => t.hook_loops.iter().any(|x| x.id == id),
        Trim::Piping(_) => t.pipings.iter().any(|x| x.id == id),
        Trim::Lacing(_) => t.lacings.iter().any(|x| x.id == id),
    };
    if exists && !kind_matches {
        return Err(format!("Kennung {id} gehört zu anderem Zubehör"));
    }
    fn upsert<T: Clone>(list: &mut Vec<T>, x: T, same: impl Fn(&T) -> bool) {
        match list.iter_mut().find(|e| same(e)) {
            Some(e) => *e = x,
            None => list.push(x),
        }
    }
    match trim {
        Trim::Topstitch(x) => {
            check_side(p, &x.side)?;
            if let Some(line) = &x.line {
                let pc = p.piece(&x.side.piece_id).expect("geprüft");
                if !pc.internal_lines.iter().any(|l| &l.id == line) {
                    return Err(format!("Innenlinie {line} gibt es an {} nicht", pc.name));
                }
            }
            let x = Topstitch {
                inset: if x.line.is_some() {
                    x.inset.clamp(-200.0, 200.0)
                } else {
                    pos(x.inset, 0.0, 200.0)
                },
                rows: x.rows.clamp(1, 3),
                row_gap: pos(x.row_gap, 1.0, 100.0),
                stitch_length: pos(x.stitch_length, 1.0, 20.0),
                thread: pos(x.thread, 0.2, 4.0),
                ..x.clone()
            };
            upsert(&mut t.topstitches, x, |e| e.id == id);
        }
        Trim::Button(x) => {
            has_piece(&x.piece_id)?;
            let x = Button {
                diameter: pos(x.diameter, 4.0, 80.0),
                thickness: pos(x.thickness, 0.5, 20.0),
                weight: pos(x.weight, 0.0, 50.0),
                ..x.clone()
            };
            upsert(&mut t.buttons, x, |e| e.id == id);
        }
        Trim::Buttonhole(x) => {
            has_piece(&x.piece_id)?;
            if let Some(b) = &x.button {
                let button = p
                    .trims
                    .button(b)
                    .ok_or_else(|| format!("Knopf {b} gibt es nicht"))?;
                if button.piece_id == x.piece_id {
                    return Err("Knopf und Knopfloch liegen auf demselben Teil".into());
                }
            }
            let x = Buttonhole {
                length: pos(x.length, 4.0, 100.0),
                angle: if x.angle.is_finite() {
                    x.angle.rem_euclid(360.0)
                } else {
                    0.0
                },
                ..x.clone()
            };
            // ein Knopf steckt in höchstens einem Loch
            if let Some(b) = &x.button {
                for h in t.buttonholes.iter_mut() {
                    if h.id != x.id && h.button.as_ref() == Some(b) {
                        h.button = None;
                    }
                }
            }
            upsert(&mut t.buttonholes, x, |e| e.id == id);
        }
        Trim::Tack(x) => {
            for (pid, at) in [(&x.a_piece, x.a_at), (&x.b_piece, x.b_at)] {
                let pc = p
                    .piece(pid)
                    .ok_or_else(|| format!("Teil {pid} gibt es nicht"))?;
                if !inside_piece(pc, at) {
                    return Err("Heftstelle muss im Teil liegen".into());
                }
            }
            if x.a_piece == x.b_piece && (x.a_at[0] - x.b_at[0]).hypot(x.a_at[1] - x.b_at[1]) < 1.0
            {
                return Err("Die beiden Heftstellen fallen zusammen".into());
            }
            let x = Tack {
                length: pos(x.length, 0.0, 500.0),
                strength: pos(x.strength, 0.0, 1.0),
                ..x.clone()
            };
            upsert(&mut t.tacks, x, |e| e.id == id);
        }
        Trim::Zipper(x) => {
            check_side(p, &x.a)?;
            check_side(p, &x.b)?;
            if x.a.piece_id == x.b.piece_id && x.a.edge == x.b.edge {
                return Err("Ein Reißverschluss braucht zwei verschiedene Kanten".into());
            }
            let x = Zipper {
                closed: pos(x.closed, 0.0, 1.0),
                width: pos(x.width, 2.0, 20.0),
                weight: pos(x.weight, 0.0, 500.0),
                ..x.clone()
            };
            upsert(&mut t.zippers, x, |e| e.id == id);
        }
        Trim::HookLoop(x) => {
            for (pid, a, b) in x.strips() {
                let pc = p
                    .piece(pid)
                    .ok_or_else(|| format!("Teil {pid} gibt es nicht"))?;
                if !inside_piece(pc, a) || !inside_piece(pc, b) {
                    return Err("Klettband muss ganz im Teil liegen".into());
                }
                if (a[0] - b[0]).hypot(a[1] - b[1]) < 5.0 {
                    return Err("Klettband muss mindestens 5 mm lang sein".into());
                }
            }
            if x.hook_piece == x.loop_piece {
                let mid = |a: Vec2, b: Vec2| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                let (m1, m2) = (mid(x.hook_start, x.hook_end), mid(x.loop_start, x.loop_end));
                if (m1[0] - m2[0]).hypot(m1[1] - m2[1]) < 1.0 {
                    return Err("Haken- und Flauschband liegen aufeinander".into());
                }
            }
            let x = HookLoop {
                width: pos(x.width, 10.0, 100.0),
                ..x.clone()
            };
            upsert(&mut t.hook_loops, x, |e| e.id == id);
        }
        Trim::Piping(x) => {
            check_side(p, &x.side)?;
            let x = Piping {
                diameter: pos(x.diameter, 1.0, 15.0),
                ..x.clone()
            };
            upsert(&mut t.pipings, x, |e| e.id == id);
        }
        Trim::Lacing(x) => {
            if x.eyelets.len() < 2 {
                return Err("Eine Schnürung braucht mindestens zwei Ösen".into());
            }
            for e in &x.eyelets {
                let pc = p
                    .piece(&e.piece_id)
                    .ok_or_else(|| format!("Teil {} gibt es nicht", e.piece_id))?;
                if !inside_piece(pc, e.at) {
                    return Err("Öse muss im Teil liegen".into());
                }
            }
            for w in x.eyelets.windows(2) {
                if w[0].piece_id == w[1].piece_id
                    && (w[0].at[0] - w[1].at[0]).hypot(w[0].at[1] - w[1].at[1]) < 3.0
                {
                    return Err("Zwei Ösen nacheinander fallen zusammen".into());
                }
            }
            let x = Lacing {
                cord: pos(x.cord, 1.0, 12.0),
                gap: pos(x.gap, 0.0, 300.0),
                ..x.clone()
            };
            upsert(&mut t.lacings, x, |e| e.id == id);
        }
    }
    Ok(next)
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
            Command::SetUv { piece_id, uv } => {
                if let Some(u) = uv
                    && !(u.offset.iter().all(|v| v.is_finite())
                        && u.rotation.is_finite()
                        && u.scale.is_finite()
                        && u.scale > 0.0)
                {
                    return Err("UV-Lage ungültig".into());
                }
                map_piece(p, piece_id, |pc| {
                    pc.uv = uv.clone();
                    Ok(())
                })
            }
            Command::SaveColorway { id, name } => {
                if id.is_empty() || name.trim().is_empty() {
                    return Err("Farbvariante braucht Kennung und Namen".into());
                }
                let mut next = p.clone();
                let cw = crate::design::Colorway {
                    id: id.clone(),
                    name: name.trim().to_string(),
                    design: p.design.clone(),
                };
                match next.colorways.iter_mut().find(|c| &c.id == id) {
                    Some(c) => *c = cw,
                    None => next.colorways.push(cw),
                }
                Ok(next)
            }
            Command::ApplyColorway(id) => {
                let cw = p
                    .colorways
                    .iter()
                    .find(|c| &c.id == id)
                    .ok_or_else(|| format!("Farbvariante {id} gibt es nicht"))?;
                let mut next = p.clone();
                // nur Einträge zu Teilen, die es noch gibt
                let mut d = cw.design.clone();
                d.colors.retain(|c| p.piece(&c.piece_id).is_some());
                d.prints.retain(|x| p.piece(&x.piece_id).is_some());
                next.design = d;
                Ok(next)
            }
            Command::RemoveColorway(id) => {
                let mut next = p.clone();
                let n = next.colorways.len();
                next.colorways.retain(|c| &c.id != id);
                if next.colorways.len() == n {
                    return Err(format!("Farbvariante {id} gibt es nicht"));
                }
                Ok(next)
            }
            Command::SetMeasure(m) => {
                if m.id.is_empty() {
                    return Err("Maßpunkt braucht eine Kennung".into());
                }
                if m.a.piece_id != m.b.piece_id {
                    return Err("Beide Maßpunkte müssen auf demselben Teil liegen".into());
                }
                for pt in [&m.a, &m.b] {
                    let pc = p
                        .piece(&pt.piece_id)
                        .ok_or_else(|| format!("Teil {} gibt es nicht", pt.piece_id))?;
                    if pt.edge >= pc.outline.len() || !(0.0..=1.0).contains(&pt.t) {
                        return Err("Maßpunkt muss auf einer Kante liegen".into());
                    }
                }
                if m.length(p).is_none_or(|l| l < 0.5) {
                    return Err("Die Messstrecke hat keine Länge".into());
                }
                let mut next = p.clone();
                match next.measures.iter_mut().find(|x| x.id == m.id) {
                    Some(x) => *x = m.clone(),
                    None => next.measures.push(m.clone()),
                }
                Ok(next)
            }
            Command::ScalePiece { id, sx, sy } => scale_piece(p, id, *sx, *sy),
            Command::SetBomPrice { key, price } => {
                let mut next = p.clone();
                match price {
                    Some(v) if !v.is_finite() || *v < 0.0 => {
                        return Err("Preis muss eine Zahl ab 0 sein".into());
                    }
                    Some(v) => {
                        next.bom_prices.insert(key.clone(), *v);
                    }
                    None => {
                        next.bom_prices.remove(key);
                    }
                }
                Ok(next)
            }
            Command::SetAnimation(keys) => {
                let mut last = -1.0f64;
                for k in keys {
                    if !k.time.is_finite() || k.time < 0.0 || k.time > 120.0 {
                        return Err("Zeiten liegen zwischen 0 und 120 s".into());
                    }
                    if k.time <= last + 0.05 {
                        return Err(
                            "Schlüssel brauchen aufsteigende Zeiten (mindestens 0,05 s Abstand)"
                                .into(),
                        );
                    }
                    if !ANIMATION_POSES.iter().any(|(id, _)| *id == k.pose) {
                        return Err(format!("Haltung {} gibt es für Animationen nicht", k.pose));
                    }
                    last = k.time;
                }
                let mut next = p.clone();
                next.animation = keys.clone();
                Ok(next)
            }
            Command::RemoveMeasure(id) => {
                let mut next = p.clone();
                let n = next.measures.len();
                next.measures.retain(|m| &m.id != id);
                if next.measures.len() == n {
                    return Err(format!("Maßpunkt {id} gibt es nicht"));
                }
                Ok(next)
            }
            Command::RemovePiece(id) => {
                let mut next = p.clone();
                next.pieces.retain(|x| &x.id != id);
                next.seams.retain(|s| !s.touches(id));
                next.pins.retain(|x| &x.piece_id != id);
                next.trims.remove_piece(id);
                next.design.prints.retain(|x| &x.piece_id != id);
                next.design.colors.retain(|x| &x.piece_id != id);
                next.measures
                    .retain(|m| &m.a.piece_id != id && &m.b.piece_id != id);
                for pc in &mut next.pieces {
                    if pc.filling.as_ref().is_some_and(|f| &f.partner == id) {
                        pc.filling = None;
                    }
                }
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
                    allowance: pt.allowance,
                    grade: pt.grade,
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
                    split_edge(&mut pc.outline, edge, f, Some([*x, *y]));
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
            Command::SetQuality {
                resolution,
                substeps,
            } => {
                let mut next = p.clone();
                for pc in &mut next.pieces {
                    pc.resolution = resolution.max(4.0);
                }
                next.sim.substeps = (*substeps).clamp(1, 200);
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
                pc.elastics
                    .retain(|e| !matches!(&e.along, Along::Line { line_id } if line_id == id));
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
                pc.interfacings.retain(
                    |e| !matches!(&e.area, InterfacingArea::Shape { shape_id } if shape_id == id),
                );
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
            Command::SetHandles {
                id,
                index,
                handle_in,
                handle_out,
            } => map_piece(p, id, |pc| {
                let pt = pc.outline.get_mut(*index).ok_or("Punkt gibt es nicht")?;
                pt.handle_in = *handle_in;
                pt.handle_out = *handle_out;
                Ok(())
            }),
            Command::SetSeamAllowance { id, width } => map_piece(p, id, |pc| {
                pc.seam_allowance = clean_width(*width);
                Ok(())
            }),
            Command::SetEdgeAllowance { id, edge, width } => map_piece(p, id, |pc| {
                let pt = pc.outline.get_mut(*edge).ok_or("Kante gibt es nicht")?;
                pt.allowance = width.map(clean_width);
                Ok(())
            }),
            Command::SetDesign(d) => {
                let mut d = d.clone();
                d.prints.retain(|pr| p.piece(&pr.piece_id).is_some());
                for pr in &mut d.prints {
                    pr.width = pr.width.clamp(5.0, 2000.0);
                    pr.opacity = pr.opacity.clamp(0.0, 1.0);
                }
                for m in &mut d.patterns {
                    m.tile = m.tile.clamp(5.0, 2000.0);
                    m.opacity = m.opacity.clamp(0.0, 1.0);
                    m.pieces.retain(|id| p.piece(id).is_some());
                }
                Ok(Project {
                    design: d,
                    ..p.clone()
                })
            }
            Command::SetGrading(g) => Ok(Project {
                grading: g.clone().and_then(|g| g.sanitized()),
                ..p.clone()
            }),
            Command::SetActiveSize(i) => {
                let mut next = p.clone();
                let g = next
                    .grading
                    .as_mut()
                    .ok_or_else(|| "Kein Größensatz angelegt".to_string())?;
                if *i >= g.sizes.len() {
                    return Err(format!("Größe {i} gibt es nicht"));
                }
                g.active = *i;
                Ok(next)
            }
            Command::SetGrade { id, index, grade } => map_piece(p, id, |pc| {
                let pt = pc
                    .outline
                    .get_mut(*index)
                    .ok_or_else(|| format!("Punkt {index} gibt es nicht"))?;
                pt.grade = grade.filter(|g| g[0].is_finite() && g[1].is_finite());
                Ok(())
            }),
            Command::AutoGrade { id, width, length } => map_piece(p, id, |pc| {
                if !width.is_finite() || !length.is_finite() {
                    return Err("Gradiermaß ungültig".into());
                }
                *pc = crate::grading::proportional_rules(pc, *width, *length);
                Ok(())
            }),
            Command::AddElastic { piece_id, elastic } => map_piece(p, piece_id, |pc| {
                check_elastic(pc, elastic)?;
                if pc.elastics.iter().any(|e| e.id == elastic.id) {
                    return Err(format!("Gummizug {} gibt es schon", elastic.id));
                }
                pc.elastics.push(elastic.clone());
                Ok(())
            }),
            Command::SetElastic { piece_id, elastic } => map_piece(p, piece_id, |pc| {
                check_elastic(pc, elastic)?;
                let e = pc
                    .elastics
                    .iter_mut()
                    .find(|e| e.id == elastic.id)
                    .ok_or("Gummizug gibt es nicht")?;
                *e = elastic.clone();
                Ok(())
            }),
            Command::RemoveElastic { piece_id, id } => map_piece(p, piece_id, |pc| {
                pc.elastics.retain(|e| &e.id != id);
                Ok(())
            }),
            Command::AddInterfacing {
                piece_id,
                interfacing,
            } => map_piece(p, piece_id, |pc| {
                check_interfacing(pc, interfacing)?;
                if pc.interfacings.iter().any(|e| e.id == interfacing.id) {
                    return Err(format!("Einlage {} gibt es schon", interfacing.id));
                }
                pc.interfacings.push(interfacing.clone());
                Ok(())
            }),
            Command::SetInterfacing {
                piece_id,
                interfacing,
            } => map_piece(p, piece_id, |pc| {
                check_interfacing(pc, interfacing)?;
                let e = pc
                    .interfacings
                    .iter_mut()
                    .find(|e| e.id == interfacing.id)
                    .ok_or("Einlage gibt es nicht")?;
                *e = interfacing.clone();
                Ok(())
            }),
            Command::RemoveInterfacing { piece_id, id } => map_piece(p, piece_id, |pc| {
                pc.interfacings.retain(|e| &e.id != id);
                Ok(())
            }),
            Command::MirrorPiece { id, axis } => mirror_command(p, id, *axis),
            Command::SetTrim(t) => set_trim(p, t),
            Command::SetLayer { id, layer } => map_piece(p, id, |pc| {
                pc.layer = (*layer).min(9);
                Ok(())
            }),
            Command::RemoveTrim(id) => {
                let mut next = p.clone();
                if !next.trims.remove(id) {
                    return Err(format!("Zubehör {id} gibt es nicht"));
                }
                Ok(next)
            }
            Command::DuplicateMirrored { id, new_id } => duplicate_mirrored(p, id, new_id),
            Command::Unfold { id, edge } => unfold(p, id, *edge),
            Command::AddDart {
                id,
                edge,
                fraction,
                width,
                depth,
                seam_id,
            } => add_dart(p, id, *edge, *fraction, *width, *depth, seam_id),
            Command::CutPiece {
                id,
                line_id,
                new_id,
                seam_id,
            } => cut::cut_piece(p, id, line_id, new_id, seam_id.as_deref()),
            Command::TraceArea { id, at, new_id } => trace::trace_area(p, id, *at, new_id),
            Command::TraceLines {
                id,
                edges,
                lines,
                new_id,
                as_shape,
            } => trace::trace_lines(p, id, edges, lines, new_id, *as_shape),
            Command::SetSteam { piece_id, steam } => map_piece(p, piece_id, |pc| {
                if !inside_piece(pc, steam.at) {
                    return Err("Die Dampfstelle muss im Teil liegen".into());
                }
                if !(steam.amount.is_finite() && (-0.5..=0.5).contains(&steam.amount)) {
                    return Err("Dampf: Änderung zwischen −50 % und +50 %".into());
                }
                match pc.steams.iter_mut().find(|s| s.id == steam.id) {
                    Some(s) => *s = steam.clone(),
                    None => pc.steams.push(steam.clone()),
                }
                Ok(())
            }),
            Command::SetFilling { piece_id, filling } => {
                if let Some(f) = filling {
                    if p.piece(&f.partner).is_none() || &f.partner == piece_id {
                        return Err("Die Füllung braucht eine zweite Lage (anderes Teil)".into());
                    }
                    if !(f.weight.is_finite() && (0.0..=2000.0).contains(&f.weight)) {
                        return Err("Füllgewicht 0 bis 2000 g/m²".into());
                    }
                }
                map_piece(p, piece_id, |pc| {
                    pc.filling = filling.clone();
                    Ok(())
                })
            }
            Command::SetDistress { piece_id, distress } => map_piece(p, piece_id, |pc| {
                distress::check_distress(pc, distress).map(|_| {
                    match pc.distresses.iter_mut().find(|s| s.id == distress.id) {
                        Some(s) => *s = distress.clone(),
                        None => pc.distresses.push(distress.clone()),
                    }
                })
            }),
            Command::RemoveDistress { piece_id, id } => map_piece(p, piece_id, |pc| {
                match id {
                    Some(id) => {
                        let n = pc.distresses.len();
                        pc.distresses.retain(|s| &s.id != id);
                        if pc.distresses.len() == n {
                            return Err(format!("Abnutzungsstelle {id} gibt es nicht"));
                        }
                    }
                    None => pc.distresses.clear(),
                }
                Ok(())
            }),
            Command::RemoveSteam { piece_id, id } => map_piece(p, piece_id, |pc| {
                match id {
                    Some(id) => {
                        let n = pc.steams.len();
                        pc.steams.retain(|s| &s.id != id);
                        if pc.steams.len() == n {
                            return Err(format!("Dampfstelle {id} gibt es nicht"));
                        }
                    }
                    None => pc.steams.clear(),
                }
                Ok(())
            }),
            Command::AddPleats {
                id,
                start,
                end,
                left,
                count,
                depth,
                spacing,
                tack_start,
                boxed,
            } => spread::add_pleats(
                p,
                id,
                *start,
                *end,
                *left,
                spread::PleatShape {
                    count: *count,
                    depth: *depth,
                    spacing: *spacing,
                    tack_start: *tack_start,
                    boxed: *boxed,
                },
            ),
            Command::SpreadFan {
                id,
                start,
                end,
                left,
                amount,
            } => spread::spread_fan(p, id, *start, *end, *left, *amount),
        }
    }
}

fn check_elastic(pc: &Piece, e: &Elastic) -> Result<(), String> {
    match &e.along {
        Along::Edge { edge, from, to } => {
            if *edge >= pc.outline.len() {
                return Err(format!("Kante {edge} gibt es nicht"));
            }
            if !(0.0..=1.0).contains(from) || !(0.0..=1.0).contains(to) || (to - from).abs() < 1e-3
            {
                return Err("Der Abschnitt muss zwischen 0 und 1 liegen".into());
            }
        }
        Along::Line { line_id } => {
            if !pc.internal_lines.iter().any(|l| &l.id == line_id) {
                return Err(format!("Innenlinie {line_id} gibt es nicht"));
            }
        }
    }
    if !(e.ratio.is_finite() && (0.2..=1.0).contains(&e.ratio)) {
        return Err("Die Raffung muss zwischen 20 % und 100 % liegen".into());
    }
    if !(e.force.is_finite() && e.force > 0.0) {
        return Err("Die Zugkraft muss größer als 0 sein".into());
    }
    Ok(())
}

fn check_interfacing(pc: &Piece, it: &Interfacing) -> Result<(), String> {
    match &it.area {
        InterfacingArea::Piece => {}
        InterfacingArea::Shape { shape_id } => {
            if !pc.internal_shapes.iter().any(|s| &s.id == shape_id) {
                return Err(format!("Innenform {shape_id} gibt es nicht"));
            }
        }
        InterfacingArea::Edge { edge, width } => {
            if *edge >= pc.outline.len() {
                return Err(format!("Kante {edge} gibt es nicht"));
            }
            if !(width.is_finite() && *width > 0.0) {
                return Err("Die Breite muss größer als 0 sein".into());
            }
        }
    }
    let ok = |v: f64| v.is_finite() && v >= 1.0;
    if !ok(it.stretch) || !ok(it.bend) || !(it.weight.is_finite() && it.weight >= 0.0) {
        return Err("Einlagen versteifen nur (Faktoren ab 1, Gewicht ab 0)".into());
    }
    Ok(())
}

fn clean_width(w: f64) -> f64 {
    if w.is_finite() {
        w.clamp(0.0, 200.0)
    } else {
        0.0
    }
}

fn vsub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

/// Griff als Abstand zum Punkt; ein Griff der Länge 0 an einer Ecke entfällt.
fn handle(v: P2, kind: PointKind) -> Option<Vec2> {
    (v[0].hypot(v[1]) > 1e-9 || kind == PointKind::Smooth).then_some(v)
}

/// Schreibt die automatischen Griffe runder Punkte aus, damit sich die Kurve
/// nicht ändert, wenn sich die Nachbarn ändern.
fn freeze_handles(outline: &mut [OutlinePoint], index: usize) {
    let n = outline.len();
    let pt = &outline[index];
    if pt.kind != PointKind::Smooth {
        return;
    }
    let before = edge_control_points(outline, (index + n - 1) % n);
    let after = edge_control_points(outline, index);
    let p = outline[index].pos();
    if outline[index].handle_in.is_none() {
        outline[index].handle_in = Some(vsub(before[2], p));
    }
    if outline[index].handle_out.is_none() {
        outline[index].handle_out = Some(vsub(after[1], p));
    }
}

/// Fügt auf Kante `edge` bei Anteil `f` der Bogenlänge einen Punkt ein, ohne die
/// Kurvenform zu ändern (Teilung der Bézierkurve). `at` ersetzt die berechnete Lage.
/// Gibt den Index des neuen Punkts zurück.
pub fn split_edge(outline: &mut Vec<OutlinePoint>, edge: usize, f: f64, at: Option<P2>) -> usize {
    let n = outline.len();
    let (ia, ib) = (edge, (edge + 1) % n);
    let c = edge_control_points(outline, edge);
    let allowance = outline[ia].allowance;
    if is_straight(&c) {
        let m = at.unwrap_or_else(|| point_at_fraction(&edge_table_default(outline, edge), f));
        let mut q = OutlinePoint::corner(m[0], m[1]);
        q.allowance = allowance;
        q.grade = lerp_grade(&outline[ia], &outline[ib], f);
        outline.insert(edge + 1, q);
        return edge + 1;
    }
    // Nachbarn mit automatischen Griffen festhalten
    freeze_handles(outline, (ia + n - 1) % n);
    freeze_handles(outline, ib);
    freeze_handles(outline, ia);
    let t = param_at_fraction(&edge_table_default(outline, edge), f);
    let (l, r) = split_bezier(&c, t);
    let m = at.unwrap_or(l[3]);
    let ka = outline[ia].kind;
    let kb = outline[ib].kind;
    outline[ia].handle_out = handle(vsub(l[1], l[0]), ka);
    outline[ib].handle_in = handle(vsub(r[2], r[3]), kb);
    let q = OutlinePoint {
        x: m[0],
        y: m[1],
        kind: PointKind::Smooth,
        handle_in: Some(vsub(l[2], m)),
        handle_out: Some(vsub(r[1], m)),
        allowance,
        grade: lerp_grade(&outline[ia], &outline[ib], f),
    };
    outline.insert(edge + 1, q);
    edge + 1
}

/// Gradierregel eines eingefügten Punkts: zwischen denen der Nachbarn.
fn lerp_grade(a: &OutlinePoint, b: &OutlinePoint, f: f64) -> Option<Vec2> {
    if a.grade.is_none() && b.grade.is_none() {
        return None;
    }
    let (ga, gb) = (a.grade.unwrap_or([0.0; 2]), b.grade.unwrap_or([0.0; 2]));
    Some([ga[0] + (gb[0] - ga[0]) * f, ga[1] + (gb[1] - ga[1]) * f])
}

/// Spiegelt Punkte, Griffe und Laufrichtung einer Kontur. `refl` bildet Punkte ab,
/// `reflv` Richtungen. Neue Kante j entspricht der alten Kante n-1-j, rückwärts.
fn mirror_outline(
    outline: &[OutlinePoint],
    refl: &impl Fn(P2) -> P2,
    reflv: &impl Fn(P2) -> P2,
) -> Vec<OutlinePoint> {
    let n = outline.len();
    (0..n)
        .map(|j| {
            let o = &outline[(n - j) % n];
            let q = refl(o.pos());
            OutlinePoint {
                x: q[0],
                y: q[1],
                kind: o.kind,
                handle_in: o.handle_out.map(reflv),
                handle_out: o.handle_in.map(reflv),
                allowance: outline[(2 * n - 1 - j) % n].allowance,
                grade: o.grade.map(reflv),
            }
        })
        .collect()
}

fn scale_piece(p: &Project, id: &str, sx: f64, sy: f64) -> Result<Project, String> {
    let ok = |v: f64| v.is_finite() && (0.5..=2.0).contains(&v);
    if !ok(sx) || !ok(sy) {
        return Err("Streckung zwischen 0,5 und 2".into());
    }
    let pc = p
        .piece(id)
        .ok_or_else(|| format!("Schnittteil {id} gibt es nicht"))?;
    let b = bounds(&outline_polygon(&pc.outline, 16));
    let (cx, cy) = ((b.min_x + b.max_x) / 2.0, (b.min_y + b.max_y) / 2.0);
    let f = move |q: P2| [cx + (q[0] - cx) * sx, cy + (q[1] - cy) * sy];
    let fv = move |v: P2| [v[0] * sx, v[1] * sy];
    let map_outline = |o: &[OutlinePoint]| -> Vec<OutlinePoint> {
        o.iter()
            .map(|pt| {
                let q = f(pt.pos());
                OutlinePoint {
                    x: q[0],
                    y: q[1],
                    handle_in: pt.handle_in.map(fv),
                    handle_out: pt.handle_out.map(fv),
                    grade: pt.grade.map(fv),
                    ..pt.clone()
                }
            })
            .collect()
    };
    let mut next = p.clone();
    let idx = next.piece_index(id).unwrap();
    let pc = &mut next.pieces[idx];
    pc.outline = map_outline(&pc.outline);
    for l in &mut pc.internal_lines {
        for q in &mut l.points {
            *q = f(*q);
        }
    }
    for sh in &mut pc.internal_shapes {
        sh.outline = map_outline(&sh.outline);
    }
    for st in &mut pc.steams {
        st.at = f(st.at);
    }
    for d in &mut pc.distresses {
        d.at = f(d.at);
    }
    for pin in next.pins.iter_mut().filter(|x| x.piece_id == id) {
        pin.at = f(pin.at);
    }
    next.trims.map_points(id, f);
    Ok(next)
}

/// Spiegelt ein Teil (ohne Nähte) an seiner Mitte.
fn mirrored_piece(pc: &Piece, axis: MirrorAxis) -> Piece {
    let b = bounds(&outline_polygon(&pc.outline, 16));
    let (cx, cy) = ((b.min_x + b.max_x) / 2.0, (b.min_y + b.max_y) / 2.0);
    let refl = move |p: P2| match axis {
        MirrorAxis::Vertical => [2.0 * cx - p[0], p[1]],
        MirrorAxis::Horizontal => [p[0], 2.0 * cy - p[1]],
    };
    let reflv = move |v: P2| match axis {
        MirrorAxis::Vertical => [-v[0], v[1]],
        MirrorAxis::Horizontal => [v[0], -v[1]],
    };
    let mut out = pc.clone();
    out.outline = mirror_outline(&pc.outline, &refl, &reflv);
    for l in &mut out.internal_lines {
        for q in &mut l.points {
            *q = refl(*q);
        }
    }
    for sh in &mut out.internal_shapes {
        sh.outline = mirror_outline(&sh.outline, &refl, &reflv);
    }
    for st in &mut out.steams {
        st.at = refl(st.at);
    }
    for d in &mut out.distresses {
        d.at = refl(d.at);
        d.rotation = -d.rotation;
    }
    out.grain = (-pc.grain).rem_euclid(180.0);
    out
}

fn mirror_command(p: &Project, id: &str, axis: MirrorAxis) -> Result<Project, String> {
    let pc = p
        .piece(id)
        .ok_or_else(|| format!("Schnittteil {id} gibt es nicht"))?;
    let n = pc.outline.len();
    let b = bounds(&outline_polygon(&pc.outline, 16));
    let (cx, cy) = ((b.min_x + b.max_x) / 2.0, (b.min_y + b.max_y) / 2.0);
    let mirrored = mirrored_piece(pc, axis);
    let mut next = p.clone();
    let idx = next.piece_index(id).unwrap();
    next.pieces[idx] = mirrored;
    map_seam_sides(&mut next, id, |s| {
        Some(SeamSide {
            edge: n - 1 - s.edge,
            from: 1.0 - s.from,
            to: 1.0 - s.to,
            ..s.clone()
        })
    });
    let refl = |q: Vec2| match axis {
        MirrorAxis::Vertical => [2.0 * cx - q[0], q[1]],
        MirrorAxis::Horizontal => [q[0], 2.0 * cy - q[1]],
    };
    for pin in next.pins.iter_mut().filter(|x| x.piece_id == id) {
        pin.at = refl(pin.at);
    }
    next.trims.map_points(id, refl);
    Ok(next)
}

/// Gegenstück links/rechts eines Anordnungspunkts.
pub fn opposite_slot(s: PlacementSlot) -> PlacementSlot {
    use PlacementSlot::*;
    match s {
        ArmLeft => ArmRight,
        ArmRight => ArmLeft,
        SideLeft => SideRight,
        SideRight => SideLeft,
        ForearmLeft => ForearmRight,
        ForearmRight => ForearmLeft,
        LegLeftFront => LegRightFront,
        LegRightFront => LegLeftFront,
        LegLeftBack => LegRightBack,
        LegRightBack => LegLeftBack,
        other => other,
    }
}

fn duplicate_mirrored(p: &Project, id: &str, new_id: &str) -> Result<Project, String> {
    let pc = p
        .piece(id)
        .ok_or_else(|| format!("Schnittteil {id} gibt es nicht"))?;
    if p.piece(new_id).is_some() {
        return Err(format!("Schnittteil {new_id} gibt es schon"));
    }
    let mut copy = mirrored_piece(pc, MirrorAxis::Vertical);
    copy.id = new_id.to_string();
    copy.name = format!("{} (gespiegelt)", pc.name);
    copy.placement.slot = opposite_slot(pc.placement.slot);
    copy.placement.offset[0] = -pc.placement.offset[0];
    let b = bounds(&outline_polygon(&pc.outline, 16));
    copy.sheet = pc.sheet.map(|s| [s[0] + (b.max_x - b.min_x) + 60.0, s[1]]);
    let mut renamed: std::collections::HashMap<String, String> = Default::default();
    for (k, l) in copy.internal_lines.iter_mut().enumerate() {
        let id = format!("{new_id}-linie{}", k + 1);
        renamed.insert(std::mem::replace(&mut l.id, id.clone()), id);
    }
    for (k, sh) in copy.internal_shapes.iter_mut().enumerate() {
        let id = format!("{new_id}-form{}", k + 1);
        renamed.insert(std::mem::replace(&mut sh.id, id.clone()), id);
    }
    let n = copy.outline.len();
    for (k, el) in copy.elastics.iter_mut().enumerate() {
        el.id = format!("{new_id}-gummi{}", k + 1);
        match &mut el.along {
            Along::Edge { edge, from, to } => {
                (*edge, *from, *to) = (n - 1 - *edge, 1.0 - *from, 1.0 - *to);
            }
            Along::Line { line_id } => {
                if let Some(r) = renamed.get(line_id) {
                    *line_id = r.clone();
                }
            }
        }
    }
    for (k, it) in copy.interfacings.iter_mut().enumerate() {
        it.id = format!("{new_id}-einlage{}", k + 1);
        match &mut it.area {
            InterfacingArea::Edge { edge, .. } => *edge = n - 1 - *edge,
            InterfacingArea::Shape { shape_id } => {
                if let Some(r) = renamed.get(shape_id) {
                    *shape_id = r.clone();
                }
            }
            InterfacingArea::Piece => {}
        }
    }
    let mut next = p.clone();
    next.pieces.push(copy);
    Ok(next)
}

fn unfold(p: &Project, id: &str, edge: usize) -> Result<Project, String> {
    let pc = p
        .piece(id)
        .ok_or_else(|| format!("Schnittteil {id} gibt es nicht"))?;
    let o = &pc.outline;
    let n = o.len();
    if edge >= n {
        return Err(format!("Kante {edge} gibt es nicht"));
    }
    if !is_straight(&edge_control_points(o, edge)) {
        return Err("Aufklappen geht nur an einer geraden Kante (Stoffbruch)".into());
    }
    let (a, b) = (o[edge].pos(), o[(edge + 1) % n].pos());
    let d = vsub(b, a);
    let len = d[0].hypot(d[1]);
    if len < 1e-6 {
        return Err("Die Bruchkante hat keine Länge".into());
    }
    let d = [d[0] / len, d[1] / len];
    let reflv = move |v: P2| {
        let s = 2.0 * (v[0] * d[0] + v[1] * d[1]);
        [s * d[0] - v[0], s * d[1] - v[1]]
    };
    let refl = move |q: P2| {
        let r = reflv(vsub(q, a));
        [a[0] + r[0], a[1] + r[1]]
    };
    let ie = edge;
    let ie1 = (edge + 1) % n;
    let prev = edge_control_points(o, (edge + n - 1) % n); // P_{e-1} -> P_e
    let after = edge_control_points(o, ie1); // P_{e+1} -> P_{e+2}
    let mut out: Vec<OutlinePoint> = Vec::with_capacity(2 * n - 2);
    for k in 0..n {
        let i = (ie1 + k) % n;
        let mut q = o[i].clone();
        if i == ie {
            q.handle_in = handle(vsub(prev[2], prev[3]), q.kind);
            q.handle_out = handle(reflv(vsub(prev[2], prev[3])), q.kind);
            q.allowance = o[(ie + n - 1) % n].allowance;
        } else if i == ie1 {
            q.handle_out = handle(vsub(after[1], after[0]), q.kind);
            q.handle_in = handle(reflv(vsub(after[1], after[0])), q.kind);
        }
        out.push(q);
    }
    for k in 1..n - 1 {
        let i = (ie + n - k) % n; // P_{e-1} rückwärts bis P_{e+2}
        let src = &o[i];
        let r = refl(src.pos());
        out.push(OutlinePoint {
            x: r[0],
            y: r[1],
            kind: src.kind,
            handle_in: src.handle_out.map(reflv),
            handle_out: src.handle_in.map(reflv),
            allowance: o[(i + n - 1) % n].allowance,
            grade: src.grade.map(reflv),
        });
    }
    let mut next = p.clone();
    let idx = next.piece_index(id).unwrap();
    let mut extra_lines = Vec::new();
    let mut extra_shapes = Vec::new();
    {
        let piece = &next.pieces[idx];
        for l in &piece.internal_lines {
            extra_lines.push(InternalLine {
                id: String::new(),
                points: l.points.iter().map(|q| refl(*q)).collect(),
                fold_angle: l.fold_angle,
            });
        }
        for sh in &piece.internal_shapes {
            extra_shapes.push(InternalShape {
                id: String::new(),
                outline: mirror_outline(&sh.outline, &refl, &reflv),
                hole: sh.hole,
            });
        }
    }
    for l in &mut extra_lines {
        l.id = next.fresh_id("linie");
        next.pieces[idx].internal_lines.push(l.clone());
    }
    for sh in &mut extra_shapes {
        sh.id = next.fresh_id("form");
        next.pieces[idx].internal_shapes.push(sh.clone());
    }
    next.pieces[idx].outline = out;
    map_seam_sides(&mut next, id, |s| {
        (s.edge != edge).then(|| SeamSide {
            edge: (s.edge + n - ie1) % n,
            ..s.clone()
        })
    });
    Ok(next)
}

fn add_dart(
    p: &Project,
    id: &str,
    edge: usize,
    fraction: f64,
    width: f64,
    depth: f64,
    seam_id: &str,
) -> Result<Project, String> {
    let pc = p
        .piece(id)
        .ok_or_else(|| format!("Schnittteil {id} gibt es nicht"))?;
    if edge >= pc.outline.len() {
        return Err(format!("Kante {edge} gibt es nicht"));
    }
    if p.seams.iter().any(|s| s.id == seam_id) {
        return Err(format!("Naht {seam_id} gibt es schon"));
    }
    let table = edge_table_default(&pc.outline, edge);
    let len = table.length;
    if width < 2.0 || depth < 2.0 {
        return Err("Ein Abnäher braucht mindestens 2 mm Breite und Länge".into());
    }
    let (f1, f2) = (fraction - width / 2.0 / len, fraction + width / 2.0 / len);
    if f1 < 0.01 || f2 > 0.99 {
        return Err("Der Abnäher ist zu breit für diese Stelle der Kante".into());
    }
    // Spitze: von der Mitte nach innen (links der Laufrichtung)
    let m = point_at_fraction(&table, fraction);
    let ahead = point_at_fraction(&table, (fraction + 0.002).min(1.0));
    let behind = point_at_fraction(&table, (fraction - 0.002).max(0.0));
    let t = vsub(ahead, behind);
    let tl = t[0].hypot(t[1]).max(1e-12);
    let apex = [m[0] - t[1] / tl * depth, m[1] + t[0] / tl * depth];
    let poly = outline_polygon(&pc.outline, 16);
    if !point_in_polygon(apex, &poly) {
        return Err("Die Spitze des Abnähers liegt außerhalb des Teils".into());
    }
    let mut outline = pc.outline.clone();
    let i1 = split_edge(&mut outline, edge, f1, None);
    // Kante i1 läuft jetzt von D1 zum alten Ende; Anteil von f2 auf ihr
    let i2 = split_edge(&mut outline, i1, (f2 - f1) / (1.0 - f1), None);
    let base = outline[edge].allowance;
    {
        let d1 = &mut outline[i1];
        d1.kind = PointKind::Corner;
        d1.handle_out = None;
        d1.allowance = Some(0.0);
    }
    {
        let d2 = &mut outline[i2];
        d2.kind = PointKind::Corner;
        d2.handle_in = None;
        d2.allowance = base;
    }
    let mut tip = OutlinePoint::corner(apex[0].round(), apex[1].round());
    tip.allowance = Some(0.0);
    outline.insert(i2, tip);
    let mut next = p.clone();
    let idx = next.piece_index(id).unwrap();
    next.pieces[idx].outline = outline;
    // Nähte: spätere Kanten rücken um 3, Abschnitte auf der Kante werden um den Keil herum geteilt
    let split = |s: &SeamSide| -> Vec<SeamSide> {
        if s.piece_id != id || s.edge < edge {
            return vec![s.clone()];
        }
        if s.edge > edge {
            return vec![SeamSide {
                edge: s.edge + 3,
                ..s.clone()
            }];
        }
        let rev = s.from > s.to;
        let (lo, hi) = (s.from.min(s.to), s.from.max(s.to));
        let mut parts = Vec::new();
        if lo < f1 - 1e-6 {
            parts.push((edge, lo / f1, hi.min(f1) / f1));
        }
        if hi > f2 + 1e-6 {
            parts.push((
                edge + 3,
                (lo.max(f2) - f2) / (1.0 - f2),
                (hi - f2) / (1.0 - f2),
            ));
        }
        if rev {
            parts.reverse();
        }
        parts
            .into_iter()
            .map(|(e, a, b)| {
                let (from, to) = if rev { (b, a) } else { (a, b) };
                SeamSide {
                    piece_id: s.piece_id.clone(),
                    edge: e,
                    from,
                    to,
                }
            })
            .collect()
    };
    next.seams = next
        .seams
        .iter()
        .filter_map(|s| {
            let a: Vec<SeamSide> = s.a.iter().flat_map(split).collect();
            let b: Vec<SeamSide> = s.b.iter().flat_map(split).collect();
            (!a.is_empty() && !b.is_empty()).then(|| Seam { a, b, ..s.clone() })
        })
        .collect();
    // Gummizüge und Einlagen an Kanten: genauso teilen bzw. weiterrücken
    let pc = &mut next.pieces[idx];
    let mut elastics = Vec::new();
    for el in &pc.elastics {
        let Along::Edge { edge: e, from, to } = el.along else {
            elastics.push(el.clone());
            continue;
        };
        let parts = split(&SeamSide {
            piece_id: id.to_string(),
            edge: e,
            from,
            to,
        });
        for (k, s) in parts.into_iter().enumerate() {
            elastics.push(Elastic {
                id: if k == 0 {
                    el.id.clone()
                } else {
                    format!("{}-{}", el.id, k + 1)
                },
                along: Along::Edge {
                    edge: s.edge,
                    from: s.from,
                    to: s.to,
                },
                ..el.clone()
            });
        }
    }
    pc.elastics = elastics;
    for it in &mut pc.interfacings {
        if let InterfacingArea::Edge { edge: e, .. } = &mut it.area
            && *e > edge
        {
            *e += 3;
        }
    }
    next.seams.push(Seam {
        id: seam_id.to_string(),
        a: vec![SeamSide::whole(id, i1)],
        b: vec![SeamSide::whole(id, i1 + 1)],
        direction: SeamDirection::Opposite,
    });
    Ok(next)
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
