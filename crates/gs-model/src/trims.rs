//! Zubehör: Steppnähte, Knöpfe, Knopflöcher und Reißverschlüsse.
//!
//! Alles liegt in den 2D-Koordinaten der Schnittteile (mm). Steppnähte und
//! Reißverschlüsse sitzen auf Konturkanten (wie Nahtabschnitte), Knöpfe und
//! Knopflöcher an einer Stelle im Teil. Ein Knopfloch kann einem Knopf
//! zugeordnet sein: Dann ist das Kleidungsstück an dieser Stelle zugeknöpft.

use crate::geometry::{P2, edge_table_default, point_at_fraction};
use crate::types::{Piece, SeamDirection, SeamSide, Vec2};
use serde::{Deserialize, Serialize};

/// Farbe als sRGB.
pub type Rgb = [u8; 3];

/// Steppnaht (Ziernaht) parallel zu einer Kante.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Topstitch {
    pub id: String,
    /// Kantenabschnitt, an dem die Naht entlangläuft
    pub side: SeamSide,
    /// Abstand der ersten Reihe zur Kante (mm)
    pub inset: f64,
    /// Anzahl paralleler Reihen (1 bis 3)
    pub rows: u32,
    /// Abstand zwischen den Reihen (mm)
    pub row_gap: f64,
    /// Stichlänge (mm)
    pub stitch_length: f64,
    /// Fadenstärke (sichtbare Breite eines Stichs, mm)
    pub thread: f64,
    pub color: Rgb,
    /// Innenlinie des Teils (`side.piece_id`), der die Naht statt der Kante folgt,
    /// etwa die Öffnung einer eingeschnittenen Tasche. `inset` zählt dann zur
    /// linken Seite der Laufrichtung, negativ zur rechten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
}

impl Topstitch {
    pub fn new(id: &str, side: SeamSide) -> Self {
        Self {
            id: id.into(),
            side,
            inset: 6.0,
            rows: 1,
            row_gap: 6.0,
            stitch_length: 3.0,
            thread: 0.8,
            color: [235, 200, 120],
            line: None,
        }
    }
}

/// Form eines Knopfs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ButtonStyle {
    /// Flacher Knopf mit vier Löchern
    #[default]
    FourHole,
    /// Flacher Knopf mit zwei Löchern
    TwoHole,
    /// Gewölbter Knopf mit Öse auf der Rückseite
    Shank,
    /// Druckknopf / Jeansknopf aus Metall
    Snap,
}

impl ButtonStyle {
    pub const ALL: [ButtonStyle; 4] = [Self::FourHole, Self::TwoHole, Self::Shank, Self::Snap];
    pub fn label(self) -> &'static str {
        match self {
            Self::FourHole => "Vier Löcher",
            Self::TwoHole => "Zwei Löcher",
            Self::Shank => "Ösenknopf",
            Self::Snap => "Metallknopf",
        }
    }
    pub fn is_metal(self) -> bool {
        self == Self::Snap
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Button {
    pub id: String,
    pub piece_id: String,
    /// Mitte im Teil (mm)
    pub at: Vec2,
    /// Durchmesser (mm)
    pub diameter: f64,
    /// Höhe (mm)
    pub thickness: f64,
    #[serde(default)]
    pub style: ButtonStyle,
    pub color: Rgb,
    /// Gewicht (g); geht in die Masse des Stoffs unter dem Knopf ein
    pub weight: f64,
}

impl Button {
    pub fn new(id: &str, piece_id: &str, at: Vec2) -> Self {
        Self {
            id: id.into(),
            piece_id: piece_id.into(),
            at,
            diameter: 14.0,
            thickness: 2.6,
            style: ButtonStyle::FourHole,
            color: [240, 236, 226],
            weight: 0.6,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Buttonhole {
    pub id: String,
    pub piece_id: String,
    /// Mitte im Teil (mm)
    pub at: Vec2,
    /// Richtung in Grad (0 = waagerecht im Teil)
    pub angle: f64,
    /// Länge des Schlitzes (mm)
    pub length: f64,
    /// Fadenfarbe der Umrandung
    pub color: Rgb,
    /// Zugeknöpft mit diesem Knopf
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<String>,
}

impl Buttonhole {
    pub fn new(id: &str, piece_id: &str, at: Vec2) -> Self {
        Self {
            id: id.into(),
            piece_id: piece_id.into(),
            at,
            angle: 0.0,
            length: 17.0,
            color: [240, 236, 226],
            button: None,
        }
    }
}

/// Reißverschluss zwischen zwei Kantenabschnitten. Er schließt von Anfang
/// (`from`) zum Ende (`to`) beider Seiten; `closed` sagt, wie weit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Zipper {
    pub id: String,
    pub a: SeamSide,
    pub b: SeamSide,
    pub direction: SeamDirection,
    /// Anteil, der geschlossen ist (0 = offen, 1 = ganz zu)
    pub closed: f64,
    /// Breite der verzahnten Kette (mm), etwa 5 für eine Jacke
    pub width: f64,
    pub teeth_color: Rgb,
    pub tape_color: Rgb,
    /// Metallzähne (glänzend) statt Kunststoff
    #[serde(default)]
    pub metal: bool,
    /// Gewicht je Meter (g)
    pub weight: f64,
}

impl Zipper {
    pub fn new(id: &str, a: SeamSide, b: SeamSide, direction: SeamDirection) -> Self {
        Self {
            id: id.into(),
            a,
            b,
            direction,
            closed: 1.0,
            width: 5.0,
            teeth_color: [190, 192, 198],
            tape_color: [40, 42, 48],
            metal: true,
            weight: 25.0,
        }
    }
    pub fn sides(&self) -> [&SeamSide; 2] {
        [&self.a, &self.b]
    }
}

/// Alles Zubehör eines Projekts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trims {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub topstitches: Vec<Topstitch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<Button>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttonholes: Vec<Buttonhole>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zippers: Vec<Zipper>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tacks: Vec<Tack>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hook_loops: Vec<HookLoop>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pipings: Vec<Piping>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lacings: Vec<Lacing>,
}

/// Öse einer Schnürung: Stelle im Teil (mm).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Eyelet {
    pub piece_id: String,
    pub at: Vec2,
}

/// Schnürung: eine Schnur läuft der Reihe nach durch die Ösen. Beim Nähen wird
/// sie angezogen, bis die Ösenreihen verschiedener Teile `gap` mm auseinander
/// liegen; eine Schnur zieht nur, sie drückt nicht.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lacing {
    pub id: String,
    pub eyelets: Vec<Eyelet>,
    /// Schnurdurchmesser (mm)
    #[serde(default = "lacing_cord")]
    pub cord: f64,
    /// Abstand der Ösenreihen, wenn die Schnur angezogen ist (mm)
    #[serde(default = "lacing_gap")]
    pub gap: f64,
    pub color: Rgb,
    pub eyelet_color: Rgb,
}

fn lacing_cord() -> f64 {
    4.0
}

fn lacing_gap() -> f64 {
    20.0
}

impl Lacing {
    /// Gewicht einer Öse aus Messing (g)
    pub const EYELET_GRAMS: f64 = 0.4;

    pub fn new(id: &str, eyelets: Vec<Eyelet>) -> Self {
        Self {
            id: id.into(),
            eyelets,
            cord: lacing_cord(),
            gap: lacing_gap(),
            color: [235, 232, 222],
            eyelet_color: [176, 150, 92],
        }
    }
    /// Schnurgewicht je Meter (g): geflochtene Schnur, um 0,6 g/cm³
    pub fn cord_grams_per_m(&self) -> f64 {
        let d = if self.cord.is_finite() {
            self.cord.clamp(1.0, 12.0)
        } else {
            4.0
        };
        0.6 * std::f64::consts::PI * (d / 20.0).powi(2) * 100.0
    }
    /// Länge jedes Schnurstücks im angezogenen Zustand (mm). Liegen beide Ösen
    /// auf demselben Teil, bleibt es der Abstand im Teil. Sonst: Reihenabstand
    /// `gap` quer, längs der Versatz der Ösen entlang ihrer Reihen (Reihe = erste
    /// bis letzte Öse dieses Teils).
    pub fn segment_targets(&self) -> Vec<f64> {
        let gap = if self.gap.is_finite() {
            self.gap.clamp(0.0, 300.0)
        } else {
            20.0
        };
        // Lage jeder Öse entlang ihrer Reihe
        let along: Vec<f64> = self
            .eyelets
            .iter()
            .map(|e| {
                let row: Vec<&Eyelet> = self
                    .eyelets
                    .iter()
                    .filter(|o| o.piece_id == e.piece_id)
                    .collect();
                let (a, b) = (row[0].at, row[row.len() - 1].at);
                let d = [b[0] - a[0], b[1] - a[1]];
                let l = d[0].hypot(d[1]);
                if l < 1e-9 {
                    return 0.0;
                }
                ((e.at[0] - a[0]) * d[0] + (e.at[1] - a[1]) * d[1]) / l
            })
            .collect();
        self.eyelets
            .windows(2)
            .enumerate()
            .map(|(k, w)| {
                if w[0].piece_id == w[1].piece_id {
                    (w[1].at[0] - w[0].at[0]).hypot(w[1].at[1] - w[0].at[1])
                } else {
                    gap.hypot(along[k + 1] - along[k])
                }
            })
            .collect()
    }
}

/// Paspel: mit Stoff bezogene Kordel, die an einer Kante aus der Naht schaut.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Piping {
    pub id: String,
    pub side: SeamSide,
    /// Durchmesser der bezogenen Kordel (mm)
    #[serde(default = "piping_diameter")]
    pub diameter: f64,
    pub color: Rgb,
    /// Enden sauber abgeschlossen (sonst offen geschnitten)
    #[serde(default = "yes")]
    pub caps: bool,
}

fn piping_diameter() -> f64 {
    3.0
}

impl Piping {
    pub fn new(id: &str, side: SeamSide) -> Self {
        Self {
            id: id.into(),
            side,
            diameter: piping_diameter(),
            color: [40, 40, 44],
            caps: true,
        }
    }
    /// Biegesteifigkeit EI der Paspel (N·m²). Geschätzt aus der Biegelänge einer 3-mm-
    /// Baumwollpaspel von etwa 3,5 cm (Freiträgerversuch nach Peirce: EI = w·c³ mit
    /// w = 7,9 g/m · g), für andere Durchmesser wie ein Vollstab mit d⁴.
    pub fn bending_rigidity(&self) -> f64 {
        let d = if self.diameter.is_finite() {
            self.diameter.clamp(1.0, 15.0)
        } else {
            3.0
        };
        let w = 7.94e-3 * 9.81;
        w * 0.035f64.powi(3) * (d / 3.0).powi(4)
    }

    /// Gewicht je Meter (g): Baumwollkordel (um 0,5 g/cm³ geflochten) plus
    /// Bezugsstreifen aus 150-g/m²-Stoff (Umfang + 2 × 10 mm Nahtzugabe).
    pub fn grams_per_m(&self) -> f64 {
        let d = if self.diameter.is_finite() {
            self.diameter.clamp(1.0, 15.0)
        } else {
            3.0
        };
        let r_cm = d / 20.0;
        let cord = 0.5 * std::f64::consts::PI * r_cm * r_cm * 100.0;
        let cover = 150.0 * (std::f64::consts::PI * d + 20.0) / 1000.0;
        cord + cover
    }
}

/// Klettverschluss: ein Hakenband auf einem Teil und ein Flauschband auf einem
/// anderen (oder demselben) Teil, je als Strecke `start` → `end` im Teil (mm). Ist
/// er geschlossen, werden die Bänder beim Nähen Stelle für Stelle aufeinander
/// gezogen, gleiche Richtung vorausgesetzt (Anfang auf Anfang).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookLoop {
    pub id: String,
    pub hook_piece: String,
    pub hook_start: Vec2,
    pub hook_end: Vec2,
    pub loop_piece: String,
    pub loop_start: Vec2,
    pub loop_end: Vec2,
    /// Bandbreite (mm)
    #[serde(default = "hook_loop_width")]
    pub width: f64,
    #[serde(default = "yes")]
    pub fastened: bool,
    #[serde(default = "hook_loop_color")]
    pub color: Rgb,
}

fn hook_loop_width() -> f64 {
    25.0
}

fn yes() -> bool {
    true
}

fn hook_loop_color() -> Rgb {
    [30, 30, 33]
}

impl HookLoop {
    /// Flächengewicht eines Bandes (kg/m²): 25-mm-Band wiegt um 9 g/m
    pub const TAPE_AREAL_KG_M2: f64 = 0.36;

    pub fn new(
        id: &str,
        hook_piece: &str,
        hook: [Vec2; 2],
        loop_piece: &str,
        loops: [Vec2; 2],
    ) -> Self {
        Self {
            id: id.into(),
            hook_piece: hook_piece.into(),
            hook_start: hook[0],
            hook_end: hook[1],
            loop_piece: loop_piece.into(),
            loop_start: loops[0],
            loop_end: loops[1],
            width: hook_loop_width(),
            fastened: true,
            color: hook_loop_color(),
        }
    }
    /// Die beiden Bänder: (Teil, Anfang, Ende), Haken zuerst
    pub fn strips(&self) -> [(&str, Vec2, Vec2); 2] {
        [
            (self.hook_piece.as_str(), self.hook_start, self.hook_end),
            (self.loop_piece.as_str(), self.loop_start, self.loop_end),
        ]
    }
}

/// Heftstich: zieht zwei Stoffstellen (auch auf verschiedenen Teilen) beim Nähen
/// auf den Abstand `length` zusammen, z. B. Gürtelschlaufe, Raffung, Futter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tack {
    pub id: String,
    pub a_piece: String,
    /// Stelle im Teil `a_piece` (mm)
    pub a_at: Vec2,
    pub b_piece: String,
    pub b_at: Vec2,
    /// Fadenlänge (mm, 0 = Stellen liegen aufeinander)
    #[serde(default)]
    pub length: f64,
    /// Heftstärke (0 bis 1; 1 = hält starr)
    #[serde(default = "full")]
    pub strength: f64,
}

fn full() -> f64 {
    1.0
}

impl Tack {
    pub fn new(id: &str, a_piece: &str, a_at: Vec2, b_piece: &str, b_at: Vec2) -> Self {
        Self {
            id: id.into(),
            a_piece: a_piece.into(),
            a_at,
            b_piece: b_piece.into(),
            b_at,
            length: 0.0,
            strength: 1.0,
        }
    }
}

impl Trims {
    pub fn is_empty(&self) -> bool {
        self.topstitches.is_empty()
            && self.buttons.is_empty()
            && self.buttonholes.is_empty()
            && self.zippers.is_empty()
            && self.tacks.is_empty()
            && self.hook_loops.is_empty()
            && self.pipings.is_empty()
            && self.lacings.is_empty()
    }
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.topstitches
            .iter()
            .map(|x| x.id.as_str())
            .chain(self.buttons.iter().map(|x| x.id.as_str()))
            .chain(self.buttonholes.iter().map(|x| x.id.as_str()))
            .chain(self.zippers.iter().map(|x| x.id.as_str()))
            .chain(self.tacks.iter().map(|x| x.id.as_str()))
            .chain(self.hook_loops.iter().map(|x| x.id.as_str()))
            .chain(self.pipings.iter().map(|x| x.id.as_str()))
            .chain(self.lacings.iter().map(|x| x.id.as_str()))
    }
    pub fn contains(&self, id: &str) -> bool {
        self.ids().any(|x| x == id)
    }
    pub fn button(&self, id: &str) -> Option<&Button> {
        self.buttons.iter().find(|b| b.id == id)
    }
    /// Entfernt alles, was an einem Teil hängt.
    pub fn remove_piece(&mut self, piece_id: &str) {
        self.topstitches.retain(|t| t.side.piece_id != piece_id);
        self.buttons.retain(|b| b.piece_id != piece_id);
        self.buttonholes.retain(|b| b.piece_id != piece_id);
        self.zippers
            .retain(|z| z.a.piece_id != piece_id && z.b.piece_id != piece_id);
        self.tacks
            .retain(|t| t.a_piece != piece_id && t.b_piece != piece_id);
        self.hook_loops
            .retain(|h| h.hook_piece != piece_id && h.loop_piece != piece_id);
        self.pipings.retain(|x| x.side.piece_id != piece_id);
        self.lacings
            .retain(|l| l.eyelets.iter().all(|e| e.piece_id != piece_id));
        self.unlink_missing();
    }
    /// Entfernt ein Teil des Zubehörs nach Kennung.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.ids().count();
        self.topstitches.retain(|t| t.id != id);
        self.buttons.retain(|b| b.id != id);
        self.buttonholes.retain(|b| b.id != id);
        self.zippers.retain(|z| z.id != id);
        self.tacks.retain(|t| t.id != id);
        self.hook_loops.retain(|h| h.id != id);
        self.pipings.retain(|x| x.id != id);
        self.lacings.retain(|x| x.id != id);
        self.unlink_missing();
        self.ids().count() != before
    }
    /// Knopflöcher, deren Knopf fehlt, sind wieder offen.
    fn unlink_missing(&mut self) {
        let buttons: Vec<String> = self.buttons.iter().map(|b| b.id.clone()).collect();
        for h in &mut self.buttonholes {
            if h.button.as_ref().is_some_and(|b| !buttons.contains(b)) {
                h.button = None;
            }
        }
    }
    /// Verschiebt Knöpfe und Knopflöcher eines Teils (etwa beim Spiegeln).
    pub fn map_points(&mut self, piece_id: &str, f: impl Fn(Vec2) -> Vec2) {
        for t in &mut self.tacks {
            if t.a_piece == piece_id {
                t.a_at = f(t.a_at);
            }
            if t.b_piece == piece_id {
                t.b_at = f(t.b_at);
            }
        }
        for e in self.lacings.iter_mut().flat_map(|l| l.eyelets.iter_mut()) {
            if e.piece_id == piece_id {
                e.at = f(e.at);
            }
        }
        for h in &mut self.hook_loops {
            if h.hook_piece == piece_id {
                h.hook_start = f(h.hook_start);
                h.hook_end = f(h.hook_end);
            }
            if h.loop_piece == piece_id {
                h.loop_start = f(h.loop_start);
                h.loop_end = f(h.loop_end);
            }
        }
        for b in self.buttons.iter_mut().filter(|b| b.piece_id == piece_id) {
            b.at = f(b.at);
        }
        for h in self
            .buttonholes
            .iter_mut()
            .filter(|b| b.piece_id == piece_id)
        {
            let tip = [
                h.at[0] + h.angle.to_radians().cos(),
                h.at[1] + h.angle.to_radians().sin(),
            ];
            let (a, t) = (f(h.at), f(tip));
            h.at = a;
            h.angle = (t[1] - a[1]).atan2(t[0] - a[0]).to_degrees();
        }
    }
}

/// Punkte eines Kantenabschnitts, in Richtung `from` → `to`, etwa alle `step` mm.
pub fn side_polyline(piece: &Piece, side: &SeamSide, step: f64) -> Vec<P2> {
    if side.edge >= piece.outline.len() {
        return vec![];
    }
    let t = edge_table_default(&piece.outline, side.edge);
    let len = t.length * (side.to - side.from).abs();
    let n = ((len / step.max(0.1)).ceil() as usize).clamp(1, 4000);
    (0..=n)
        .map(|k| point_at_fraction(&t, side.from + (side.to - side.from) * k as f64 / n as f64))
        .collect()
}

/// Innennormale (zum Teil hin) einer Kante gegen den Uhrzeigersinn an Punkt `k`.
pub fn inward(poly: &[P2], k: usize, reversed: bool) -> P2 {
    let m = poly.len();
    let (a, b) = if k == 0 {
        (poly[0], poly[1])
    } else if k == m - 1 {
        (poly[m - 2], poly[m - 1])
    } else {
        (poly[k - 1], poly[k + 1])
    };
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = d[0].hypot(d[1]).max(1e-12);
    // Kontur gegen den Uhrzeigersinn: innen liegt links der Laufrichtung
    let n = [-d[1] / l, d[0] / l];
    if reversed { [-n[0], -n[1]] } else { n }
}

/// Polylinie parallel zu `poly` im Abstand `d` nach innen (Kontur gegen den
/// Uhrzeigersinn; `reversed`, wenn `poly` gegen die Konturrichtung läuft).
pub fn inset_polyline(poly: &[P2], d: f64, reversed: bool) -> Vec<P2> {
    if poly.len() < 2 {
        return poly.to_vec();
    }
    (0..poly.len())
        .map(|k| {
            let n = inward(poly, k, reversed);
            [poly[k][0] + n[0] * d, poly[k][1] + n[1] * d]
        })
        .collect()
}

/// Kürzt eine Polylinie an beiden Enden um `a` bzw. `b` mm.
pub fn trim_polyline(poly: &[P2], a: f64, b: f64) -> Vec<P2> {
    let len: f64 = poly
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    if len <= a + b + 1e-6 {
        return vec![];
    }
    resample_between(poly, a, len - b)
}

/// Abschnitt einer Polylinie zwischen den Bogenlängen `s0` und `s1`.
fn resample_between(poly: &[P2], s0: f64, s1: f64) -> Vec<P2> {
    let mut out = Vec::new();
    let mut acc = 0.0;
    for w in poly.windows(2) {
        let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        let (lo, hi) = (acc, acc + l);
        if hi >= s0 && lo <= s1 && l > 0.0 {
            let ta = ((s0 - lo) / l).clamp(0.0, 1.0);
            let tb = ((s1 - lo) / l).clamp(0.0, 1.0);
            let at = |t: f64| {
                [
                    w[0][0] + (w[1][0] - w[0][0]) * t,
                    w[0][1] + (w[1][1] - w[0][1]) * t,
                ]
            };
            if out.is_empty() {
                out.push(at(ta));
            }
            out.push(at(tb));
        }
        acc = hi;
    }
    out
}

/// Die Reihen einer Steppnaht im Teil (mm). Liegt der Abschnitt an einer
/// Ecke, beginnt die Reihe um ihren Abstand später, damit sich Steppnähte
/// benachbarter Kanten in der Ecke treffen.
pub fn topstitch_rows(piece: &Piece, t: &Topstitch) -> Vec<Vec<P2>> {
    if let Some(id) = &t.line {
        let Some(line) = piece.internal_lines.iter().find(|l| &l.id == id) else {
            return vec![];
        };
        let base: Vec<P2> = line.points.clone();
        if base.len() < 2 {
            return vec![];
        }
        return (0..t.rows.clamp(1, 3))
            .map(|r| {
                let d = t.inset + t.row_gap * r as f64 * t.inset.signum();
                inset_polyline(&base, d, false)
            })
            .collect();
    }
    let base = side_polyline(piece, &t.side, 2.0);
    if base.len() < 2 {
        return vec![];
    }
    let reversed = t.side.from > t.side.to;
    let at_corner = |f: f64| !(1e-6..=1.0 - 1e-6).contains(&f);
    (0..t.rows.clamp(1, 3))
        .filter_map(|r| {
            let d = t.inset + t.row_gap * r as f64;
            let row = inset_polyline(&base, d, reversed);
            let a = if at_corner(t.side.from) { d } else { 0.0 };
            let b = if at_corner(t.side.to) { d } else { 0.0 };
            let row = trim_polyline(&row, a, b);
            (row.len() >= 2).then_some(row)
        })
        .collect()
}

/// Einzelne Stiche einer Reihe: Anfang und Ende je Stich. Zwischen zwei
/// Stichen bleibt ein Viertel der Stichlänge frei.
pub fn stitches(row: &[P2], stitch_length: f64) -> Vec<[P2; 2]> {
    let len: f64 = row
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    let pitch = stitch_length.max(0.5);
    let n = (len / pitch).round().max(1.0) as usize;
    let pitch = len / n as f64;
    (0..n)
        .filter_map(|k| {
            let s0 = k as f64 * pitch + pitch * 0.125;
            let s1 = s0 + pitch * 0.75;
            let seg = resample_between(row, s0, s1);
            (seg.len() >= 2).then(|| [seg[0], *seg.last().unwrap()])
        })
        .collect()
}
