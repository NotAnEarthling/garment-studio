//! Projektdateien des Referenzprogramms lesen (`.zprj` mit Figur und Szene,
//! `.zpac` nur Kleidung).
//!
//! Das Format ist aus eigenen Exporten abgeleitet (Schnitt ungenäht, mit Figur,
//! genäht und simuliert, zwei Lagen), nicht aus dem Programm selbst. Beide
//! Dateiarten sind ZIP-Archive mit Vorspann ([`zip`]); eine `.zprj` enthält die
//! `.zpac` der Kleidung, diese die eigentlichen Schnittdaten als Baum
//! ([`tree`]).
//!
//! Übernommen werden Schnittteile (Kontur in mm, Name, Lage auf dem Blatt,
//! Fadenlauf, Lage innen/außen), Nähte (auch über mehrere Kanten und
//! Teilstrecken) und Stoffnamen mit Flächengewicht. Figur, mitgelieferte
//! Inhalte (Texturen, Zubehör-Modelle) und Stoffsteifigkeiten werden nicht
//! gelesen. Der simulierte Zustand (Netz mit 3D-Lage je Teil) ist über
//! [`RefPiece::draped`] zugänglich, etwa für den Abgleich.

pub mod tree;
pub mod zip;

use gs_model::geometry::signed_area;
use gs_model::{
    Fabric, InternalShape, OutlinePoint, Piece, PieceState, Placement, PlacementSlot, Project,
    Seam, SeamDirection, SeamSide,
};
use tree::Node;

/// Netz eines Teils im simulierten Zustand.
#[derive(Clone, Debug, PartialEq)]
pub struct RefMesh {
    /// 3D-Lage der Netzpunkte (mm, y nach oben, Figur blickt nach +z).
    pub positions: Vec<[f32; 3]>,
    /// Ruhelage der Netzpunkte auf dem 2D-Blatt (mm).
    pub rest: Vec<[f32; 2]>,
    pub triangles: Vec<[u32; 3]>,
}

/// Eine Konturlinie zwischen zwei Punkten, ggf. mit Kurvenpunkten.
#[derive(Clone, Debug, PartialEq)]
pub struct RefLine {
    pub start: usize,
    pub end: usize,
    /// Kurvenpunkte (Koordinaten des Teils); leer = gerade.
    pub controls: Vec<[f64; 2]>,
    /// Netzpunkte entlang der Linie (Koordinaten des Teils, von `start` nach
    /// `end`), falls die Datei ein Netz enthält. Für Kurven die genaueste
    /// Quelle, weil sie zeigen, wie das Referenzprogramm die Kurve zeichnet.
    pub mesh_points: Vec<[f64; 2]>,
}

/// Innenform eines Teils (z. B. Abnäher als Raute), in Teilkoordinaten.
#[derive(Clone, Debug, PartialEq)]
pub struct RefInnerShape {
    pub name: String,
    pub points: Vec<[f64; 2]>,
    pub lines: Vec<RefLine>,
    /// Wird aus dem Stoff ausgeschnitten.
    pub hole: bool,
}

/// Ein Schnittteil, wie es in der Datei steht.
#[derive(Clone, Debug, PartialEq)]
pub struct RefPiece {
    pub name: String,
    /// Konturpunkte in Teilkoordinaten (mm, y nach oben).
    pub points: Vec<[f64; 2]>,
    pub lines: Vec<RefLine>,
    /// Innenformen (Abnäher, Löcher).
    pub inner: Vec<RefInnerShape>,
    /// Lage auf dem 2D-Blatt als 3×3-Matrix (spaltenweise, Verschiebung in 6/7).
    pub transform: [f64; 9],
    /// Fadenlauf in Grad gegenüber der Senkrechten.
    pub grain: f64,
    /// Index in [`RefFile::fabrics`].
    pub fabric: usize,
    /// Lage (0 = innen).
    pub layer: u32,
    /// Teil wurde auf der Figur simuliert.
    pub is_draped: bool,
    /// Netz und 3D-Lage, falls in der Datei.
    pub mesh: Option<RefMesh>,
}

impl RefPiece {
    /// Netz im simulierten Zustand (nur wenn das Teil drapiert ist).
    pub fn draped(&self) -> Option<&RefMesh> {
        self.mesh.as_ref().filter(|_| self.is_draped)
    }
}

/// Eine Seite einer Naht: zusammenhängende Linien eines Teils, durchlaufen
/// von `start_line` bis `end_line`, vorwärts oder rückwärts.
#[derive(Clone, Debug, PartialEq)]
pub struct RefSeamSide {
    pub piece: usize,
    pub start_line: usize,
    pub end_line: usize,
    pub forward: bool,
    /// Anteil auf der ersten Linie, an dem die Seite beginnt (0 = Linienanfang).
    pub ratio_start: f64,
    /// Anteil auf der letzten Linie, an dem die Seite endet.
    pub ratio_end: f64,
    /// Liegt die Seite auf einer Innenform (Index in [`RefPiece::inner`])
    /// statt auf der Kontur?
    pub shape: Option<usize>,
}

/// Naht: beide Seiten werden gleichlaufend Punkt für Punkt verbunden.
#[derive(Clone, Debug, PartialEq)]
pub struct RefSeam {
    pub a: RefSeamSide,
    pub b: RefSeamSide,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RefFabric {
    pub name: String,
    /// Flächengewicht in g/m², falls angegeben.
    pub density: Option<f64>,
}

/// Inhalt einer Projektdatei.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RefFile {
    pub pieces: Vec<RefPiece>,
    pub seams: Vec<RefSeam>,
    pub fabrics: Vec<RefFabric>,
    pub notes: Vec<String>,
}

/// Liest eine `.zprj` oder `.zpac` (am Inhalt erkannt, nicht an der Endung).
pub fn read_ref_project(bytes: &[u8]) -> Result<RefFile, String> {
    read_pattern_tree(&read_document(bytes)?)
}

/// Schnittdaten-Baum (`.pac`) aus einer `.zprj` oder `.zpac`.
pub fn read_document(bytes: &[u8]) -> Result<Node, String> {
    let list = zip::entries(bytes)?;
    if let Some(e) = zip::find(&list, ".zpac") {
        let inner = zip::read(bytes, e)?;
        return read_document(&inner);
    }
    let e = zip::find(&list, ".pac").ok_or("keine Schnittdaten (.pac) im Archiv")?;
    tree::parse(&zip::read(bytes, e)?)
}

/// Ersetzt die Schnittdaten in einer `.zprj` oder `.zpac`; Vorspann und alle
/// übrigen Einträge bleiben inhaltlich unverändert.
pub fn write_document(bytes: &[u8], doc: &Node) -> Result<Vec<u8>, String> {
    let list = zip::entries(bytes)?;
    let mut files = Vec::with_capacity(list.len());
    for e in &list {
        let lower = e.name.to_ascii_lowercase();
        let data = if lower.ends_with(".zpac") {
            write_document(&zip::read(bytes, e)?, doc)?
        } else if lower.ends_with(".pac") {
            tree::encode(doc)
        } else {
            zip::read(bytes, e)?
        };
        files.push((e.name.clone(), data));
    }
    Ok(zip::write(zip::prefix(bytes, &list), &files))
}

fn f(n: Option<&Node>) -> Option<f64> {
    n.and_then(Node::as_f32).map(f64::from)
}

fn read_line(l: &Node) -> Option<RefLine> {
    let controls = l
        .get("listPoint")
        .map(|p| {
            p.items()
                .iter()
                .filter_map(|c| c.get("v2Position")?.as_vec2())
                .map(|v| [f64::from(v[0]), f64::from(v[1])])
                .collect()
        })
        .unwrap_or_default();
    Some(RefLine {
        start: l.get("uiStartPointIndex")?.as_u32()? as usize,
        end: l.get("uiEndPointIndex")?.as_u32()? as usize,
        controls,
        mesh_points: vec![],
    })
}

/// Punkte und Linien einer Form (`mapShape2D` eines Teils oder einer Innenform).
fn read_contour(shape: &Node) -> (Vec<[f64; 2]>, Vec<RefLine>) {
    let points = shape
        .get("listPoint")
        .map(|l| {
            l.items()
                .iter()
                .filter_map(|q| q.get("v2Position")?.as_vec2())
                .map(|v| [f64::from(v[0]), f64::from(v[1])])
                .collect()
        })
        .unwrap_or_default();
    let lines = shape
        .get("listLine")
        .map(|l| l.items().iter().filter_map(read_line).collect())
        .unwrap_or_default();
    (points, lines)
}

fn contour_ok(points: &[[f64; 2]], lines: &[RefLine]) -> bool {
    points.len() >= 3 && lines.len() >= 3 && lines.iter().all(|l| l.start.max(l.end) < points.len())
}

fn mat(n: Option<&Node>) -> [f64; 9] {
    n.and_then(Node::as_mat3)
        .map(|m| m.map(f64::from))
        .unwrap_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0])
}

/// Blattkoordinaten → Teilkoordinaten (Umkehrung der Blattlage).
fn to_local(t: &[f64; 9], q: [f64; 2]) -> [f64; 2] {
    let (a, b, c, d) = (t[0], t[3], t[1], t[4]);
    let det = a * d - b * c;
    let (x, y) = (q[0] - t[6], q[1] - t[7]);
    if det.abs() < 1e-12 {
        return [x, y];
    }
    [(d * x - b * y) / det, (a * y - c * x) / det]
}

/// Netzpunkte entlang jeder Konturlinie aus `listMeshPoint` und der Ruhelage.
fn attach_mesh_points(
    shape: &Node,
    lines: &mut [RefLine],
    points: &[[f64; 2]],
    rest: &[[f32; 2]],
    t: &[f64; 9],
) {
    let Some(list) = shape.get("listLine") else {
        return;
    };
    let src: Vec<&Node> = list.items().iter().collect();
    if src.len() != lines.len() {
        return;
    }
    for (l, n) in lines.iter_mut().zip(src) {
        let idx: Vec<usize> = n
            .get("listMeshPoint")
            .map(|m| {
                m.items()
                    .iter()
                    .filter_map(|q| q.get("uiMeshPointIndex")?.as_u32())
                    .map(|i| i as usize)
                    .collect()
            })
            .unwrap_or_default();
        if idx.len() < 3 || idx.iter().any(|&i| i >= rest.len()) {
            continue;
        }
        let mut pts: Vec<[f64; 2]> = idx
            .iter()
            .map(|&i| to_local(t, [f64::from(rest[i][0]), f64::from(rest[i][1])]))
            .collect();
        let d = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let (s, e) = (points[l.start], points[l.end]);
        if d(pts[0], e) + d(pts[pts.len() - 1], s) < d(pts[0], s) + d(pts[pts.len() - 1], e) {
            pts.reverse();
        }
        // nur verwenden, wenn das Netz wirklich auf der Linie anfängt und endet
        if d(pts[0], s) < 0.5 && d(pts[pts.len() - 1], e) < 0.5 {
            l.mesh_points = pts;
        }
    }
}

fn read_mesh(p: &Node) -> Option<RefMesh> {
    let m = p.path(&["mapFabricShape2D", "mapMesh2D"])?;
    let pos = p.get("baPosition3D")?.as_f32_array()?;
    let rest = m.get("baRest")?.as_f32_array()?;
    let tri = m.get("baTri")?.as_u32_array()?;
    let n = pos.len() / 3;
    if n == 0 || rest.len() != 2 * n || tri.len() % 3 != 0 {
        return None;
    }
    if tri.iter().any(|&i| i as usize >= n) {
        return None;
    }
    Some(RefMesh {
        positions: pos.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
        rest: rest.chunks_exact(2).map(|c| [c[0], c[1]]).collect(),
        triangles: tri.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
    })
}

fn read_piece(p: &Node, k: usize, notes: &mut Vec<String>) -> Option<RefPiece> {
    let name = p
        .get("mapElement")
        .and_then(|e| e.text("qsName"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("Teil {}", k + 1));
    let Some(shape) = p.get("mapShape2D") else {
        notes.push(format!("{name}: keine Kontur"));
        return None;
    };
    let (points, mut lines) = read_contour(shape);
    if !contour_ok(&points, &lines) {
        notes.push(format!("{name}: Kontur unvollständig, übergangen"));
        return None;
    }
    let transform = mat(shape.path(&["mapTransformer2D", "m3Matrix"]));
    let mesh = read_mesh(p);
    if let Some(m) = &mesh {
        attach_mesh_points(shape, &mut lines, &points, &m.rest, &transform);
    }
    let mut inner = Vec::new();
    for (j, s) in p
        .get("listInnerShape")
        .map(Node::items)
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let (pts, ls) = read_contour(s);
        if !contour_ok(&pts, &ls) {
            notes.push(format!(
                "{name}: Innenform {} unvollständig, übergangen",
                j + 1
            ));
            continue;
        }
        // Innenformen liegen mit eigener Verschiebung im Teil
        let it = mat(s.path(&["mapTransformer2D", "m3Matrix"]));
        let place = |v: [f64; 2]| {
            [
                it[0] * v[0] + it[3] * v[1] + it[6],
                it[1] * v[0] + it[4] * v[1] + it[7],
            ]
        };
        inner.push(RefInnerShape {
            name: s
                .text("qsInnerShapeName")
                .unwrap_or_else(|| format!("Innenform {}", j + 1)),
            points: pts.into_iter().map(place).collect(),
            lines: ls
                .into_iter()
                .map(|l| RefLine {
                    controls: l.controls.iter().copied().map(place).collect(),
                    ..l
                })
                .collect(),
            hole: s.get("bHole").and_then(Node::as_bool).unwrap_or(false),
        });
    }
    let fs = p.get("mapFabricShape2D");
    let grain = fs
        .and_then(|s| s.get("listGrainLineInfo"))
        .and_then(|l| l.items().first())
        .and_then(|g| f(g.get("fAngle")))
        .unwrap_or(0.0);
    let fabric = fs
        .and_then(|s| s.get("iFabricIndex"))
        .and_then(Node::as_u32)
        .unwrap_or(0) as usize;
    let layer = p
        .path(&["mapPatternDynamics", "iLayer"])
        .and_then(Node::as_i32)
        .unwrap_or(0)
        .max(0) as u32;
    Some(RefPiece {
        name,
        points,
        lines,
        inner,
        transform,
        grain,
        fabric,
        layer,
        is_draped: p.get("bDraped").and_then(Node::as_bool).unwrap_or(false),
        mesh,
    })
}

fn read_side(n: &Node) -> Option<RefSeamSide> {
    Some(RefSeamSide {
        piece: n.get("uiSelfIndex")?.as_u32()? as usize,
        start_line: n.get("uiStartIndex")?.as_u32()? as usize,
        end_line: n.get("uiEndIndex")?.as_u32()? as usize,
        forward: n.get("bDirection")?.as_bool()?,
        ratio_start: f(n.get("fRatioStart"))?,
        ratio_end: f(n.get("fRatioEnd"))?,
        // Tiefe 1 = Kontur, 2 = Innenform `uiShapeIndex`
        shape: match n.get("uiDepth").and_then(Node::as_u32) {
            Some(2) => Some(n.get("uiShapeIndex").and_then(Node::as_u32).unwrap_or(0) as usize),
            _ => None,
        },
    })
}

/// Liest den Schnittdaten-Baum (Inhalt der `.pac`).
pub fn read_pattern_tree(root: &Node) -> Result<RefFile, String> {
    let editor = root
        .get("mapPatternEditor")
        .ok_or("keine Schnittdaten in der Datei")?;
    let mut out = RefFile::default();
    let list = editor
        .path(&["mapPatternList", "listPattern"])
        .map(Node::items)
        .unwrap_or_default();
    // Index in der Datei → Index in `pieces`
    let mut index = Vec::with_capacity(list.len());
    for (k, p) in list.iter().enumerate() {
        match read_piece(p, k, &mut out.notes) {
            Some(pc) => {
                index.push(Some(out.pieces.len()));
                out.pieces.push(pc);
            }
            None => index.push(None),
        }
    }
    let groups = editor
        .path(&["mapSeamLinePairGroup", "listSeamLinePairGroup"])
        .map(Node::items)
        .unwrap_or_default();
    for g in groups {
        let side = |key: &str| {
            g.get(key)
                .and_then(|l| l.items().first())
                .and_then(read_side)
        };
        let (Some(mut a), Some(mut b)) = (side("listParamLineGroup0"), side("listParamLineGroup1"))
        else {
            out.notes.push("Naht ohne lesbare Seiten übergangen".into());
            continue;
        };
        let more = |key: &str| g.get(key).map_or(0, |l| l.items().len());
        if more("listParamLineGroup0") > 1 || more("listParamLineGroup1") > 1 {
            out.notes
                .push("Naht mit mehreren Abschnitten je Seite: nur der erste übernommen".into());
        }
        match (
            index.get(a.piece).copied().flatten(),
            index.get(b.piece).copied().flatten(),
        ) {
            (Some(pa), Some(pb)) => {
                a.piece = pa;
                b.piece = pb;
                out.seams.push(RefSeam { a, b });
            }
            _ => out
                .notes
                .push("Naht an einem übergangenen Teil ausgelassen".into()),
        }
    }
    if let Some(fabrics) = root.get("listFabric") {
        for (k, fab) in fabrics.items().iter().enumerate() {
            let name = fab
                .text("qsName")
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("Stoff {}", k + 1));
            // Flächengewicht steht in g/mm²
            let density = f(fab.path(&["mapPhysical", "fDensity"]))
                .filter(|d| d.is_finite() && *d > 0.0)
                .map(|d| (d * 1e6 * 10.0).round() / 10.0);
            out.fabrics.push(RefFabric { name, density });
        }
    }
    Ok(out)
}

/// Punkt auf einer Konturlinie: Linie und Anteil (0 = Anfang, 1 = Ende).
type Anchor = (usize, f64);

/// Dichte Polylinie eines Teils, mit Nahtenden als eigenen Punkten.
struct Dense {
    poly: Vec<[f64; 2]>,
    /// Lage der Nahtenden in `poly`
    anchors: Vec<(Anchor, usize)>,
}

/// Kubische Kontrollpunkte einer Linie aus ihren Kurvenpunkten. Zwei
/// Kurvenpunkte sind die Griffe einer kubischen Bézierkurve (an eigener Datei
/// bestätigt). Ein Kurvenpunkt liegt auf der Kurve; ohne Netz wird dafür eine
/// quadratische Kurve durch den Punkt genommen (Näherung). Bei mehr zählen der
/// erste und der letzte.
fn line_curve(p0: [f64; 2], p1: [f64; 2], c: &[[f64; 2]]) -> Option<[[f64; 2]; 4]> {
    let lerp =
        |a: [f64; 2], b: [f64; 2], t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    match c {
        [] => None,
        [q] => {
            // quadratischer Kontrollpunkt, damit die Kurve bei t = 1/2 durch q läuft
            let k = [
                2.0 * q[0] - (p0[0] + p1[0]) / 2.0,
                2.0 * q[1] - (p0[1] + p1[1]) / 2.0,
            ];
            Some([p0, lerp(p0, k, 2.0 / 3.0), lerp(p1, k, 2.0 / 3.0), p1])
        }
        [q0, .., q1] => Some([p0, *q0, *q1, p1]),
    }
}

/// Eine geschlossene Form aus Punkten und Linien (Kontur oder Innenform).
struct Contour<'a> {
    name: &'a str,
    points: &'a [[f64; 2]],
    lines: &'a [RefLine],
}

/// Punkt bei Bogenlängenanteil `t` einer Polylinie (`cum`: kumulierte Längen).
fn along(poly: &[[f64; 2]], cum: &[f64], t: f64) -> [f64; 2] {
    let s = t * cum[cum.len() - 1];
    let k = cum.partition_point(|&c| c < s).clamp(1, poly.len() - 1);
    let span = cum[k] - cum[k - 1];
    let u = if span > 1e-12 {
        (s - cum[k - 1]) / span
    } else {
        0.0
    };
    let (a, b) = (poly[k - 1], poly[k]);
    [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u]
}

/// Punkte einer Linie (ohne Endpunkt) und Lage der gewünschten Anteile darin.
fn sample_line(c: &Contour, k: usize, ratios: &[f64]) -> (Vec<[f64; 2]>, Vec<usize>) {
    let l = &c.lines[k];
    let (p0, p1) = (c.points[l.start], c.points[l.end]);
    let curve = line_curve(p0, p1, &l.controls);
    // Kurven: Netzpunkte der Datei, sonst Bézierkurve; gerade Linien nur die Enden
    let mesh = (!l.controls.is_empty() && l.mesh_points.len() >= 3).then(|| {
        let mut cum = vec![0.0];
        for w in l.mesh_points.windows(2) {
            cum.push(cum[cum.len() - 1] + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
        }
        cum
    });
    let at = |t: f64| match (&mesh, &curve) {
        (Some(cum), _) => along(&l.mesh_points, cum, t),
        (None, Some(c)) => gs_model::geometry::bezier(c, t),
        (None, None) => [p0[0] + (p1[0] - p0[0]) * t, p0[1] + (p1[1] - p0[1]) * t],
    };
    let mut ts: Vec<f64> = match (&mesh, &curve) {
        (Some(cum), _) => {
            let total = cum[cum.len() - 1].max(1e-12);
            cum[..cum.len() - 1].iter().map(|c| c / total).collect()
        }
        (None, Some(_)) => (0..24).map(|i| i as f64 / 24.0).collect(),
        (None, None) => vec![0.0],
    };
    ts.extend(
        ratios
            .iter()
            .copied()
            .filter(|r| *r > 1e-6 && *r < 1.0 - 1e-6),
    );
    ts.sort_by(f64::total_cmp);
    ts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let idx = ratios
        .iter()
        .map(|r| ts.iter().position(|t| (t - r).abs() < 1e-6).unwrap_or(0))
        .collect();
    let mut pts: Vec<[f64; 2]> = ts.into_iter().map(at).collect();
    if let Some(first) = pts.first_mut() {
        *first = p0; // Anfang exakt auf dem Konturpunkt
    }
    (pts, idx)
}

fn densify(c: &Contour, anchors: &[Anchor]) -> Result<Dense, String> {
    let n = c.lines.len();
    for (k, l) in c.lines.iter().enumerate() {
        if c.lines[(k + 1) % n].start != l.end {
            return Err(format!("{}: Kontur nicht geschlossen", c.name));
        }
    }
    let mut poly = Vec::new();
    let mut line_start = Vec::with_capacity(n);
    let mut inner: Vec<(Anchor, usize)> = Vec::new();
    for k in 0..n {
        let ratios: Vec<f64> = anchors
            .iter()
            .filter(|a| a.0 == k && a.1 < 1.0 - 1e-6)
            .map(|a| a.1)
            .collect();
        let (pts, idx) = sample_line(c, k, &ratios);
        line_start.push(poly.len());
        for (r, i) in ratios.iter().zip(idx) {
            inner.push(((k, *r), poly.len() + i));
        }
        poly.extend(pts);
    }
    let len = poly.len();
    let anchors = anchors
        .iter()
        .map(|&(k, r)| {
            let i = if r >= 1.0 - 1e-6 {
                line_start[(k + 1) % n]
            } else {
                inner
                    .iter()
                    .find(|(a, _)| a.0 == k && (a.1 - r).abs() < 1e-6)
                    .map_or(line_start[k], |x| x.1)
            };
            ((k, r), i % len)
        })
        .collect();
    Ok(Dense { poly, anchors })
}

/// Kontur des Teils, verdichtet wie beim DXF-Import, und wo jedes Nahtende liegt.
struct Outline {
    points: Vec<OutlinePoint>,
    /// Nahtende → Index des Konturpunkts
    anchors: Vec<(Anchor, usize)>,
    /// Kontur läuft andersherum als die Linien der Datei
    reversed: bool,
}

/// Punkte der Datei, an denen die Kontur sichtbar abknickt. Die Anpassung
/// glättet sonst flache Ecken (unter 30°) zwischen langen geraden Linien;
/// dichte Polylinien (DXF-Import im Referenzprogramm, Linien um 10 mm) bleiben
/// davon unberührt und werden weiter als Kurve angepasst.
fn file_corners(c: &Contour) -> Vec<[f64; 2]> {
    let n = c.lines.len();
    let sub = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    let len = |v: [f64; 2]| v[0].hypot(v[1]);
    (0..n)
        .filter_map(|k| {
            let prev = &c.lines[(k + n - 1) % n];
            let next = &c.lines[k];
            let p = c.points[next.start];
            let from = prev
                .controls
                .last()
                .copied()
                .unwrap_or(c.points[prev.start]);
            let to = next.controls.first().copied().unwrap_or(c.points[next.end]);
            let (a, b) = (sub(p, from), sub(to, p));
            let short = |l: &RefLine| len(sub(c.points[l.end], c.points[l.start])) < 20.0;
            if short(prev) || short(next) || len(a) < 1e-9 || len(b) < 1e-9 {
                return None;
            }
            let cos = (a[0] * b[0] + a[1] * b[1]) / (len(a) * len(b));
            (cos.clamp(-1.0, 1.0).acos().to_degrees() > 10.0).then_some(p)
        })
        .collect()
}

fn build_outline(c: &Contour, anchors: &[Anchor]) -> Result<Outline, String> {
    let d = densify(c, anchors)?;
    let n = d.poly.len();
    let reversed = signed_area(&d.poly) < 0.0;
    // gegen den Uhrzeigersinn, Punkt 0 bleibt Punkt 0
    let map = |i: usize| if reversed { (n - i) % n } else { i };
    let poly: Vec<[f64; 2]> = (0..n).map(|j| d.poly[map(j)]).collect();
    // Nahtenden und echte Ecken der Datei bleiben Ecken
    let marks: Vec<[f64; 2]> = d
        .anchors
        .iter()
        .map(|a| d.poly[a.1])
        .chain(file_corners(c))
        .collect();
    let (points, support) = crate::pattern_import::fit_outline(&poly, &marks);
    let anchors = d
        .anchors
        .iter()
        .map(|&(a, i)| {
            let j = map(i);
            let k = support
                .iter()
                .position(|&s| s == j)
                .ok_or_else(|| format!("{}: Nahtende geht beim Verdichten verloren", c.name))?;
            Ok((a, k))
        })
        .collect::<Result<_, String>>()?;
    Ok(Outline {
        points,
        anchors,
        reversed,
    })
}

fn side_anchors(s: &RefSeamSide) -> [Anchor; 2] {
    [(s.start_line, s.ratio_start), (s.end_line, s.ratio_end)]
}

/// Abschnitte einer Nahtseite als ganze Kanten in Laufrichtung.
fn seam_sides(s: &RefSeamSide, piece_id: &str, o: &Outline) -> Vec<SeamSide> {
    let m = o.points.len();
    let find = |a: Anchor| {
        o.anchors
            .iter()
            .find(|(b, _)| b.0 == a.0 && (b.1 - a.1).abs() < 1e-9)
            .map(|x| x.1)
    };
    let [a0, a1] = side_anchors(s);
    let (Some(js), Some(je)) = (find(a0), find(a1)) else {
        return vec![];
    };
    if js == je || m < 3 {
        return vec![];
    }
    // vorwärts = in Richtung der Konturpunkte
    let ahead = s.forward != o.reversed;
    let mut out = Vec::new();
    let mut j = js;
    while j != je {
        let (edge, next) = if ahead {
            (j, (j + 1) % m)
        } else {
            ((j + m - 1) % m, (j + m - 1) % m)
        };
        out.push(SeamSide {
            piece_id: piece_id.to_string(),
            edge,
            from: if ahead { 0.0 } else { 1.0 },
            to: if ahead { 1.0 } else { 0.0 },
        });
        j = next;
    }
    out
}

/// Anordnungspunkt: aus der simulierten Lage, sonst aus dem Namen.
fn slots(file: &RefFile) -> Vec<PlacementSlot> {
    let centers: Vec<Option<[f64; 3]>> = file
        .pieces
        .iter()
        .map(|p| {
            let m = p.draped()?;
            let n = m.positions.len() as f64;
            let mut c = [0.0; 3];
            for q in &m.positions {
                for i in 0..3 {
                    c[i] += f64::from(q[i]) / n;
                }
            }
            Some(c)
        })
        .collect();
    // Arme liegen seitlich weit außen; Rumpfmitte in z aus den übrigen Teilen
    const ARM_X: f64 = 120.0;
    let torso: Vec<f64> = centers
        .iter()
        .flatten()
        .filter(|c| c[0].abs() < ARM_X)
        .map(|c| c[2])
        .collect();
    let mid_z = if torso.is_empty() {
        0.0
    } else {
        torso.iter().sum::<f64>() / torso.len() as f64
    };
    let mut sleeves = 0;
    file.pieces
        .iter()
        .zip(&centers)
        .map(|(p, c)| match c {
            Some(c) if c[0] >= ARM_X => PlacementSlot::ArmLeft,
            Some(c) if c[0] <= -ARM_X => PlacementSlot::ArmRight,
            Some(c) if c[2] >= mid_z => PlacementSlot::Front,
            Some(_) => PlacementSlot::Back,
            None => crate::pattern_import::slot_for(&p.name, &mut sleeves).0,
        })
        .collect()
}

fn round(v: f64, step: f64) -> f64 {
    (v / step).round() * step
}

/// Kennungen der aus der Datei übernommenen Stoffe beginnen hiermit.
pub const FABRIC_PREFIX: &str = "ref-stoff";

/// Ergebnis der Umwandlung in Garment-Studio-Teile.
#[derive(Clone, Debug)]
pub struct RefImport {
    pub pieces: Vec<Piece>,
    pub seams: Vec<Seam>,
    pub fabrics: Vec<Fabric>,
    pub notes: Vec<String>,
}

/// Wandelt den Dateiinhalt in Teile, Nähte und Stoffe. Stoffe übernehmen Name
/// und Flächengewicht; die übrigen Kennwerte kommen von `base_fabric`.
pub fn import_ref_project(file: &RefFile, base_fabric: &Fabric) -> RefImport {
    let mut notes = file.notes.clone();
    let fabrics: Vec<Fabric> = file
        .fabrics
        .iter()
        .enumerate()
        .map(|(k, rf)| Fabric {
            id: format!("{FABRIC_PREFIX}{}", k + 1),
            name: rf.name.clone(),
            density: rf.density.unwrap_or(base_fabric.density),
            ..base_fabric.clone()
        })
        .collect();
    if !fabrics.is_empty() {
        notes.push(format!(
            "Stoffe: Name und Flächengewicht übernommen, übrige Kennwerte von „{}“",
            base_fabric.name
        ));
    }
    let slots = slots(file);
    let mut pieces = Vec::new();
    let mut outlines: Vec<Option<(String, Outline)>> = Vec::new();
    for (k, pc) in file.pieces.iter().enumerate() {
        let anchors: Vec<Anchor> = file
            .seams
            .iter()
            .flat_map(|s| [&s.a, &s.b])
            .filter(|s| s.piece == k && s.shape.is_none())
            .flat_map(side_anchors)
            .collect();
        let contour = Contour {
            name: &pc.name,
            points: &pc.points,
            lines: &pc.lines,
        };
        let mut o = match build_outline(&contour, &anchors) {
            Ok(o) => o,
            Err(e) => {
                notes.push(e);
                outlines.push(None);
                continue;
            }
        };
        let id = format!("ref{}", k + 1);
        let t = pc.transform;
        // Drehung auf dem Blatt in die Kontur übernehmen, Verschiebung ins Blatt
        let (c, s) = (t[0], t[1]);
        let rotated = (c - 1.0).abs() > 1e-6 || s.abs() > 1e-6;
        let apply = |v: [f64; 2]| [c * v[0] + t[3] * v[1], s * v[0] + t[4] * v[1]];
        if rotated {
            for p in &mut o.points {
                let q = apply([p.x, p.y]);
                p.x = q[0];
                p.y = q[1];
                p.handle_in = p.handle_in.map(apply);
                p.handle_out = p.handle_out.map(apply);
            }
        }
        // Ursprung des Teils: Mitte unten (wie beim DXF-Import)
        let xs = o.points.iter().map(|p| p.x);
        let ys = o.points.iter().map(|p| p.y);
        let (min_x, max_x) = xs.fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        let (min_y, max_y) = ys.fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        let origin = [(min_x + max_x) / 2.0, min_y];
        for p in &mut o.points {
            p.x = round(p.x - origin[0], 0.001);
            p.y = round(p.y - origin[1], 0.001);
        }
        // Innenformen: gleiche Drehung und Verschiebung wie die Kontur
        let mut internal_shapes = Vec::new();
        for (j, sh) in pc.inner.iter().enumerate() {
            let sewn = file.seams.iter().any(|s| {
                [&s.a, &s.b]
                    .iter()
                    .any(|x| x.piece == k && x.shape == Some(j))
            });
            let c = Contour {
                name: &sh.name,
                points: &sh.points,
                lines: &sh.lines,
            };
            let mut so = match build_outline(&c, &[]) {
                Ok(so) => so.points,
                Err(e) => {
                    notes.push(e);
                    continue;
                }
            };
            for p in &mut so {
                let q = if rotated {
                    apply([p.x, p.y])
                } else {
                    [p.x, p.y]
                };
                p.x = round(q[0] - origin[0], 0.001);
                p.y = round(q[1] - origin[1], 0.001);
                if rotated {
                    p.handle_in = p.handle_in.map(apply);
                    p.handle_out = p.handle_out.map(apply);
                }
            }
            if sewn {
                notes.push(format!(
                    "{}: Abnäher im Teil (Naht an einer Innenform) wird noch nicht genäht, nur als Innenform übernommen",
                    pc.name
                ));
            }
            internal_shapes.push(InternalShape {
                id: format!("{id}-f{}", j + 1),
                outline: so,
                // Ein vernähter Abnäher bliebe ohne Naht ein offenes Loch
                hole: sh.hole && !sewn,
            });
        }
        let h = max_y - min_y;
        let fabric_id = fabrics
            .get(pc.fabric)
            .or(fabrics.first())
            .map_or(base_fabric.id.clone(), |f| f.id.clone());
        let grain = pc.grain
            + if rotated {
                s.atan2(c).to_degrees()
            } else {
                0.0
            };
        pieces.push(Piece {
            id: id.clone(),
            name: pc.name.clone(),
            outline: o.points.clone(),
            grain: round(grain, 0.01),
            fabric_id,
            resolution: gs_model::presets::DEFAULT_RESOLUTION,
            placement: Placement {
                slot: slots[k],
                offset: [0.0, -round(h * 0.87, 1.0)],
                distance: 0.0,
            },
            sheet: Some([
                round(t[6] + origin[0], 0.001),
                round(t[7] + origin[1], 0.001),
            ]),
            internal_lines: vec![],
            internal_shapes,
            state: PieceState::Active,
            seam_allowance: 0.0,
            elastics: vec![],
            interfacings: vec![],
            steams: vec![],
            distresses: Vec::new(),
            filling: None,
            uv: None,
            layer: pc.layer,
        });
        outlines.push(Some((id, o)));
    }
    let mut seams = Vec::new();
    for (k, s) in file.seams.iter().enumerate() {
        if s.a.shape.is_some() || s.b.shape.is_some() {
            continue; // Naht an Innenform: oben vermerkt
        }
        let (Some(Some((ia, oa))), Some(Some((ib, ob)))) =
            (outlines.get(s.a.piece), outlines.get(s.b.piece))
        else {
            continue;
        };
        let a = seam_sides(&s.a, ia, oa);
        let b = seam_sides(&s.b, ib, ob);
        if a.is_empty() || b.is_empty() {
            notes.push(format!("Naht {} unvollständig, übergangen", k + 1));
            continue;
        }
        seams.push(Seam {
            id: format!("ref-s{}", k + 1),
            a,
            b,
            // Laufrichtung steckt schon in den Abschnitten
            direction: SeamDirection::Same,
        });
    }
    let approx = file.pieces.iter().any(|p| {
        p.lines
            .iter()
            .chain(p.inner.iter().flat_map(|i| &i.lines))
            .any(|l| l.controls.len() == 1 && l.mesh_points.is_empty())
    });
    if approx {
        notes.push("Kurve mit einem Kurvenpunkt ohne Netz in der Datei: genähert".into());
    }
    RefImport {
        pieces,
        seams,
        fabrics,
        notes,
    }
}

/// Neues Projekt aus einer Projektdatei des Referenzprogramms.
pub fn project_from_ref(bytes: &[u8], name: &str) -> Result<(Project, Vec<String>), String> {
    let file = read_ref_project(bytes)?;
    if file.pieces.is_empty() {
        return Err("keine Schnittteile in der Datei".into());
    }
    let mut p = gs_model::presets::empty_project();
    p.name = name.to_string();
    let base = p
        .fabric("jersey")
        .or(p.fabrics.first())
        .cloned()
        .ok_or("leere Vorlage ohne Stoff")?;
    let imp = import_ref_project(&file, &base);
    p.fabrics.extend(imp.fabrics);
    p.pieces = imp.pieces;
    p.seams = imp.seams;
    Ok((p, imp.notes))
}

#[cfg(test)]
mod tests;
