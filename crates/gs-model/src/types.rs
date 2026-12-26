use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 1;

pub type Vec2 = [f64; 2];

/// Art eines Konturpunkts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PointKind {
    /// Knick.
    Corner,
    /// Kurve läuft glatt durch den Punkt (automatische Tangenten, wenn keine Griffe gesetzt sind).
    Smooth,
}

/// Ein Punkt der Schnittkontur.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlinePoint {
    pub x: f64,
    pub y: f64,
    pub kind: PointKind,
    /// Bézier-Griff relativ zum Punkt, für das Segment, das hier endet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle_in: Option<Vec2>,
    /// Bézier-Griff relativ zum Punkt, für das Segment, das hier beginnt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle_out: Option<Vec2>,
    /// Nahtzugabe (mm) der Kante, die hier beginnt; `None` = Vorgabe des Teils.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowance: Option<f64>,
    /// Gradierregel: Verschiebung (mm) je Größenschritt gegenüber der Grundgröße.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<Vec2>,
}

impl OutlinePoint {
    pub fn corner(x: f64, y: f64) -> Self {
        Self {
            x,
            y,
            kind: PointKind::Corner,
            handle_in: None,
            handle_out: None,
            allowance: None,
            grade: None,
        }
    }
    pub fn smooth(x: f64, y: f64) -> Self {
        Self {
            x,
            y,
            kind: PointKind::Smooth,
            handle_in: None,
            handle_out: None,
            allowance: None,
            grade: None,
        }
    }
    pub fn with_in(mut self, h: Vec2) -> Self {
        self.handle_in = Some(h);
        self
    }
    pub fn with_out(mut self, h: Vec2) -> Self {
        self.handle_out = Some(h);
        self
    }
    pub fn pos(&self) -> Vec2 {
        [self.x, self.y]
    }
}

/// Anordnungspunkte am Avatar. Jeder Punkt hat eine Wickelfläche (Zylinder um
/// Rumpf, Arm oder Bein), um die das Teil vor der Simulation gelegt wird. Der
/// 2D-Ursprung des Teils (plus `offset`) fällt auf den Punkt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlacementSlot {
    /// Rumpf vorn, Ursprung auf Schulterhöhe
    Front,
    /// Rumpf hinten, Ursprung auf Schulterhöhe
    Back,
    /// Oberarm links (von außen)
    ArmLeft,
    /// Oberarm rechts
    ArmRight,
    /// Rumpf links (Körperseite)
    SideLeft,
    /// Rumpf rechts
    SideRight,
    /// Unterarm links, Ursprung am Ellbogen
    ForearmLeft,
    /// Unterarm rechts
    ForearmRight,
    /// Oberschenkel links vorn, Ursprung auf Hüfthöhe
    LegLeftFront,
    /// Oberschenkel links hinten
    LegLeftBack,
    /// Oberschenkel rechts vorn
    LegRightFront,
    /// Oberschenkel rechts hinten
    LegRightBack,
}

impl PlacementSlot {
    pub const ALL: [PlacementSlot; 12] = [
        Self::Front,
        Self::Back,
        Self::SideLeft,
        Self::SideRight,
        Self::ArmLeft,
        Self::ArmRight,
        Self::ForearmLeft,
        Self::ForearmRight,
        Self::LegLeftFront,
        Self::LegLeftBack,
        Self::LegRightFront,
        Self::LegRightBack,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Front => "Vorn",
            Self::Back => "Hinten",
            Self::SideLeft => "Seite links",
            Self::SideRight => "Seite rechts",
            Self::ArmLeft => "Arm links",
            Self::ArmRight => "Arm rechts",
            Self::ForearmLeft => "Unterarm links",
            Self::ForearmRight => "Unterarm rechts",
            Self::LegLeftFront => "Bein links vorn",
            Self::LegLeftBack => "Bein links hinten",
            Self::LegRightFront => "Bein rechts vorn",
            Self::LegRightBack => "Bein rechts hinten",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    pub slot: PlacementSlot,
    /// Verschiebung des Teils in seiner 2D-Ebene vor dem Umlegen (mm).
    pub offset: Vec2,
    /// Zusätzlicher Abstand zur Figur (mm).
    pub distance: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Piece {
    pub id: String,
    pub name: String,
    /// Geschlossene Kontur, gegen den Uhrzeigersinn, von außen betrachtet.
    pub outline: Vec<OutlinePoint>,
    /// Fadenlauf als Winkel in Grad (0 = senkrecht).
    pub grain: f64,
    pub fabric_id: String,
    /// Kantenlänge der Dreiecke in mm.
    pub resolution: f64,
    pub placement: Placement,
    /// Lage auf dem 2D-Zeichenblatt (mm); nur Anzeige, ohne Einfluss auf die Simulation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<Vec2>,
    /// Innenlinien (Falten, Bügelkanten, Nahtziele im Teil).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub internal_lines: Vec<InternalLine>,
    /// Innenformen und Löcher.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub internal_shapes: Vec<InternalShape>,
    /// Simulationszustand des Teils.
    #[serde(default, skip_serializing_if = "PieceState::is_active")]
    pub state: PieceState,
    /// Nahtzugabe in mm für alle Kanten ohne eigenen Wert (0 = keine). Nur
    /// für Zeichnung und Ausgabe, die Simulation rechnet mit der Nählinie.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub seam_allowance: f64,
    /// Gummizüge und Kräuselungen (Stoffverarbeitung).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elastics: Vec<Elastic>,
    /// Einlagen (aufgebügelte Verstärkungen).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interfacings: Vec<Interfacing>,
    /// Lage: Teile mit höherer Lage liegen außen (Knopfleiste, Tasche, Jacke über Hemd).
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub layer: u32,
    /// Dampf: Stellen, an denen der Stoff geschrumpft oder geweitet wird.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steams: Vec<Steam>,
    /// Distressing: Löcher, Destroyed-Stellen, Abrieb, Laufmaschen, Fransen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub distresses: Vec<crate::distress::Distress>,
    /// Füllung (Daunen oder Vlies) zwischen diesem Teil und einer zweiten Lage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filling: Option<Filling>,
    /// Lage im UV-Raum (eigene Anordnung); ohne sie ordnet der Export die Teile
    /// selbst an.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uv: Option<UvIsland>,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

impl Piece {
    /// Nahtzugabe der Kante `edge` (mm).
    pub fn allowance(&self, edge: usize) -> f64 {
        self.outline
            .get(edge)
            .and_then(|p| p.allowance)
            .unwrap_or(self.seam_allowance)
            .max(0.0)
    }
}

/// Wie ein Teil an der Simulation teilnimmt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PieceState {
    /// Wird simuliert.
    #[default]
    Active,
    /// Bleibt, wo es ist, andere Teile kollidieren aber und nähen sich daran.
    Frozen,
    /// Nimmt gar nicht teil, auch seine Nähte nicht.
    Deactivated,
}

impl PieceState {
    pub fn is_active(&self) -> bool {
        *self == PieceState::Active
    }
    /// Aktiv oder eingefroren: wird vernetzt und nimmt an Nähten und Kollision teil.
    pub fn takes_part(&self) -> bool {
        *self != PieceState::Deactivated
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Active => "Aktiv",
            Self::Frozen => "Eingefroren",
            Self::Deactivated => "Deaktiviert",
        }
    }
    pub const ALL: [PieceState; 3] = [Self::Active, Self::Frozen, Self::Deactivated];
}

/// Gerade Polylinie im Teil (mm, Koordinaten des Teils). Das Netz bekommt dort
/// erzwungene Kanten; der Faltwinkel gibt die Ruhelage der Biegung vor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InternalLine {
    pub id: String,
    pub points: Vec<Vec2>,
    /// Faltwinkel in Grad: 180 = flach (nur Linie), kleiner = gefaltet.
    #[serde(default = "flat_angle")]
    pub fold_angle: f64,
}

fn flat_angle() -> f64 {
    180.0
}

/// Geschlossene Form im Teil: als Loch ausgeschnitten oder als Innenform im Netz.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InternalShape {
    pub id: String,
    pub outline: Vec<OutlinePoint>,
    #[serde(default)]
    pub hole: bool,
}

/// Wo ein Gummizug oder eine Kräuselung im Teil liegt.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "on")]
pub enum Along {
    /// Abschnitt der Konturkante `edge` (Anteile 0 bis 1 der Kantenlänge).
    Edge { edge: usize, from: f64, to: f64 },
    /// Eine Innenlinie des Teils.
    Line { line_id: String },
}

/// Art der Raffung.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ElasticKind {
    /// Gummiband: zieht zusammen und gibt beim Dehnen nach.
    Elastic,
    /// Kräuselfaden: zieht fest auf die eingestellte Länge zusammen.
    Gather,
}

impl ElasticKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Elastic => "Gummizug",
            Self::Gather => "Kräuseln",
        }
    }
}

/// Gummizug oder Kräuselung: der Stoff entlang einer Kante oder Innenlinie wird
/// auf einen Teil seiner Länge zusammengezogen und legt sich dabei in Falten.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Elastic {
    pub id: String,
    pub along: Along,
    pub kind: ElasticKind,
    /// Länge danach durch Länge davor (0,3 bis 1).
    pub ratio: f64,
    /// Zugkraft des Gummibands in N bei 100 % Dehnung (nur Gummizug).
    #[serde(default = "default_elastic_force")]
    pub force: f64,
}

fn default_elastic_force() -> f64 {
    ELASTIC_FORCE
}

/// Zugkraft eines mittleren Wäschegummis (N bei 100 % Dehnung).
pub const ELASTIC_FORCE: f64 = 12.0;

impl Elastic {
    pub fn sanitized_ratio(&self) -> f64 {
        if self.ratio.is_finite() {
            self.ratio.clamp(0.2, 1.0)
        } else {
            1.0
        }
    }
}

/// Bereich einer Einlage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "on")]
pub enum InterfacingArea {
    /// Das ganze Teil.
    Piece,
    /// Eine Innenform des Teils.
    Shape { shape_id: String },
    /// Streifen der Breite `width` (mm) entlang der Konturkante `edge`.
    Edge { edge: usize, width: f64 },
}

/// Einlage (Fixierung): versteift den Stoff in einem Bereich gegen Dehnen und
/// Biegen und macht ihn etwas schwerer, wie aufgebügelte Vlies- oder Gewebeeinlage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Interfacing {
    pub id: String,
    pub area: InterfacingArea,
    /// Faktor auf die Zugsteifigkeit (1 = unverändert).
    pub stretch: f64,
    /// Faktor auf die Biegesteifigkeit.
    pub bend: f64,
    /// Zusätzliches Flächengewicht in g/m².
    pub weight: f64,
}

/// Einlagen-Vorlagen: Name, Zugfaktor, Biegefaktor, Gewicht (g/m²).
pub const INTERFACING_PRESETS: [(&str, f64, f64, f64); 3] = [
    ("Leicht", 1.5, 3.0, 25.0),
    ("Mittel", 2.5, 8.0, 45.0),
    ("Fest", 4.0, 20.0, 80.0),
];

impl Interfacing {
    /// Einlage nach Vorlage `preset` (Index in [`INTERFACING_PRESETS`]).
    pub fn preset(id: &str, area: InterfacingArea, preset: usize) -> Self {
        let (_, stretch, bend, weight) = INTERFACING_PRESETS[preset.min(2)];
        Self {
            id: id.into(),
            area,
            stretch,
            bend,
            weight,
        }
    }
    /// Name der passenden Vorlage, falls die Werte einer entsprechen.
    pub fn preset_name(&self) -> Option<&'static str> {
        INTERFACING_PRESETS
            .iter()
            .find(|p| p.1 == self.stretch && p.2 == self.bend && p.3 == self.weight)
            .map(|p| p.0)
    }
    /// Kennwerte in sinnvollen Grenzen.
    pub fn factors(&self) -> (f64, f64, f64) {
        let pos = |v: f64, hi: f64| if v.is_finite() { v.clamp(1.0, hi) } else { 1.0 };
        let w = if self.weight.is_finite() {
            self.weight.clamp(0.0, 500.0)
        } else {
            0.0
        };
        (pos(self.stretch, 50.0), pos(self.bend, 500.0), w)
    }
}

/// Dampfstelle: Der Stoff schrumpft (negativer Wert) oder weitet sich (positiver
/// Wert) in einem runden Bereich, wie beim Bügeln mit Dampf. Innerhalb von
/// `hardness` × `radius` wirkt der volle Wert, nach außen läuft er weich auf 0 aus.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Steam {
    pub id: String,
    /// Mitte im Teil (mm)
    pub at: Vec2,
    /// Radius (mm)
    pub radius: f64,
    /// Anteil des Radius mit voller Wirkung (0 bis 1)
    pub hardness: f64,
    /// Längenänderung (−0,5 bis +0,5; −0,03 = 3 % Schrumpf)
    pub amount: f64,
}

impl Steam {
    /// Vorgabe wie beim Dampfpinsel üblich: 3 % Schrumpf, Durchmesser 130 mm, Härte 70 %.
    pub fn new(id: &str, at: Vec2) -> Self {
        Self {
            id: id.into(),
            at,
            radius: 65.0,
            hardness: 0.7,
            amount: -0.03,
        }
    }
    /// Wirkung an der Stelle `p` (Längenänderung, 0 außerhalb).
    pub fn effect(&self, p: Vec2) -> f64 {
        let r = if self.radius.is_finite() {
            self.radius.clamp(1.0, 2000.0)
        } else {
            65.0
        };
        let h = if self.hardness.is_finite() {
            self.hardness.clamp(0.0, 1.0)
        } else {
            0.7
        };
        let a = if self.amount.is_finite() {
            self.amount.clamp(-0.5, 0.5)
        } else {
            0.0
        };
        let d = (p[0] - self.at[0]).hypot(p[1] - self.at[1]);
        if d >= r {
            return 0.0;
        }
        let inner = h * r;
        if d <= inner {
            return a;
        }
        let t = (d - inner) / (r - inner).max(1e-9);
        a * (1.0 - t * t * (3.0 - 2.0 * t))
    }
}

/// Lage eines Teils im UV-Raum: der Schnitt (mm) wird um seine Mitte gedreht,
/// skaliert und an `offset` gesetzt. Eine UV-Einheit sind `UvIsland::MM_PER_UV` mm
/// Stoff bei Maßstab 1.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UvIsland {
    /// Mitte des Teils im UV-Raum (u nach rechts, v nach oben, 0..1 = eine Kachel)
    pub offset: Vec2,
    /// Drehung gegen den Uhrzeigersinn (Grad)
    #[serde(default)]
    pub rotation: f64,
    /// Maßstab (1 = 1 m Stoff je UV-Einheit)
    #[serde(default = "one_f64")]
    pub scale: f64,
}

fn one_f64() -> f64 {
    1.0
}

impl UvIsland {
    pub const MM_PER_UV: f64 = 1000.0;

    /// UV eines Punkts `p` des Teils (mm) mit Teilmitte `center` (mm).
    pub fn map(&self, p: Vec2, center: Vec2) -> [f64; 2] {
        let (s, c) = self.rotation.to_radians().sin_cos();
        let k = self.scale.clamp(0.01, 100.0) / Self::MM_PER_UV;
        let d = [p[0] - center[0], p[1] - center[1]];
        [
            self.offset[0] + k * (c * d[0] - s * d[1]),
            self.offset[1] + k * (s * d[0] + c * d[1]),
        ]
    }
}

/// Art der Füllung.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum FillKind {
    /// Daunen mit Bauschkraft (Fill Power, in³ je Unze; 550 einfach … 800 sehr gut).
    Down {
        #[serde(rename = "fillPower")]
        fill_power: f64,
    },
    /// Vlies (Wattierung) mit fester Dicke in mm.
    Batting { thickness: f64 },
}

/// Füllung einer Kammer aus zwei aufeinanderliegenden, rundum vernähten Lagen:
/// dieses Teil und `partner` (z. B. Oberstoff und Futter einer Steppjacke). Die
/// Lagen werden auseinandergedrückt, in der Mitte auf die Bauschhöhe, zum Rand
/// hin weniger (wie ein Kissen), und die Füllung macht beide schwerer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Filling {
    pub partner: String,
    pub kind: FillKind,
    /// Füllgewicht in g/m² Kammerfläche.
    pub weight: f64,
}

impl Filling {
    /// Bauschhöhe in der Kammermitte (mm). Daunen: Volumen je Gramm aus der
    /// Bauschkraft (1 in³/oz = 0,578 cm³/g) mal Füllgewicht je Fläche.
    pub fn loft_mm(&self) -> f64 {
        let w = if self.weight.is_finite() {
            self.weight.clamp(0.0, 2000.0)
        } else {
            0.0
        };
        let h = match self.kind {
            FillKind::Down { fill_power } => {
                let fp = if fill_power.is_finite() {
                    fill_power.clamp(300.0, 1000.0)
                } else {
                    650.0
                };
                // g/m² → g/cm², cm³/g · g/cm² = cm → mm
                fp * 0.578 * (w / 1e4) * 10.0
            }
            FillKind::Batting { thickness } => {
                if thickness.is_finite() {
                    thickness.clamp(0.0, 100.0)
                } else {
                    0.0
                }
            }
        };
        h.min(150.0)
    }
}

/// Hält einen Stoffpunkt im Raum fest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pin {
    pub id: String,
    pub piece_id: String,
    /// Lage im Teil (mm); gepinnt wird der nächste Netzpunkt.
    pub at: Vec2,
    /// Zielpunkt im Raum (m).
    pub target: [f64; 3],
}

/// Ein Abschnitt einer Konturkante. Kante i läuft von outline[i] nach outline[i+1].
/// Ein Abschnitt mit `from`/`to` zwischen 0 und 1 ist eine freie Naht.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeamSide {
    pub piece_id: String,
    pub edge: usize,
    /// Anfang und Ende als Anteil der Kantenlänge (0 bis 1).
    pub from: f64,
    pub to: f64,
}

impl SeamSide {
    pub fn whole(piece_id: &str, edge: usize) -> Self {
        Self {
            piece_id: piece_id.to_string(),
            edge,
            from: 0.0,
            to: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SeamDirection {
    /// Die Seiten laufen gegeneinander (Normalfall bei zwei von außen betrachteten Teilen).
    Opposite,
    /// Gleiche Richtung.
    Same,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seam {
    pub id: String,
    /// Seite A: ein oder mehrere Abschnitte, der Reihe nach (M:N-Naht).
    #[serde(with = "one_or_many")]
    pub a: Vec<SeamSide>,
    /// Seite B, wird über die Bogenlänge auf Seite A abgebildet.
    #[serde(with = "one_or_many")]
    pub b: Vec<SeamSide>,
    pub direction: SeamDirection,
}

impl Seam {
    /// 1:1-Naht zwischen zwei ganzen Kanten.
    pub fn simple(id: &str, a: SeamSide, b: SeamSide, direction: SeamDirection) -> Self {
        Self {
            id: id.into(),
            a: vec![a],
            b: vec![b],
            direction,
        }
    }
    /// Alle Abschnitte beider Seiten.
    pub fn sides(&self) -> impl Iterator<Item = &SeamSide> {
        self.a.iter().chain(&self.b)
    }
    pub fn touches(&self, piece_id: &str) -> bool {
        self.sides().any(|s| s.piece_id == piece_id)
    }
}

/// Eine Nahtseite ist im JSON ein Objekt (1 Abschnitt, wie in der Web-Fassung)
/// oder eine Liste von Abschnitten.
mod one_or_many {
    use super::SeamSide;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        One(SeamSide),
        Many(Vec<SeamSide>),
    }

    pub fn serialize<S: Serializer>(v: &[SeamSide], s: S) -> Result<S::Ok, S::Error> {
        match v {
            [one] => one.serialize(s),
            many => many.serialize(s),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<SeamSide>, D::Error> {
        Ok(match Raw::deserialize(d)? {
            Raw::One(x) => vec![x],
            Raw::Many(v) => v,
        })
    }
}

/// Stoff mit physikalischen Kennwerten. Kette (warp) läuft entlang des
/// Fadenlaufs, Schuss (weft) quer dazu.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fabric {
    pub id: String,
    pub name: String,
    /// Flächengewicht in g/m².
    pub density: f64,
    /// Zugsteifigkeit in Kettrichtung, N/m (Kraft je Meter Breite bei 100 % Dehnung).
    pub stretch_warp: f64,
    /// Zugsteifigkeit in Schussrichtung, N/m.
    pub stretch_weft: f64,
    /// Schubsteifigkeit, N/m (bestimmt die Dehnung schräg zum Fadenlauf).
    pub shear: f64,
    /// Biegesteifigkeit beim Biegen um eine Achse quer zur Kette, µN·m.
    pub bend_warp: f64,
    /// Biegesteifigkeit beim Biegen um eine Achse quer zum Schuss, µN·m.
    pub bend_weft: f64,
    /// Restbiegesteifigkeit nach dem Knicken (0 bis 1, 1 = kein Knicken).
    /// Kleine Werte geben scharfe, schmale Falten.
    pub buckling: f64,
    /// Reibung gegen den Körper und den Stoff selbst (0 bis 1).
    pub friction: f64,
    /// Stoffdicke in mm, gleichzeitig Kollisionsabstand.
    pub thickness: f64,
    /// Biegesteifigkeit schräg zum Fadenlauf, µN·m: Biegen in Richtung 45° rechts
    /// bzw. links der Kette. Fehlt der Wert, gilt das Mittel aus Kette und Schuss.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bend_bias_right: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bend_bias_left: Option<f64>,
    /// Knicken beim Biegen in Schussrichtung bzw. schräg; fehlt der Wert, gilt
    /// [`Fabric::buckling`] (Kette).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buckling_weft: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buckling_bias: Option<f64>,
    /// Dehngrenze (Anteil, 0,05 = 5 %): darüber wird der Stoff um
    /// [`Fabric::stretch_stiffening`] steifer, wie gewebte Fäden, die sich strecken.
    #[serde(default = "default_stretch_limit")]
    pub stretch_limit: f64,
    /// Versteifung über der Dehngrenze (1 = linear).
    #[serde(default = "one")]
    pub stretch_stiffening: f64,
    /// Innere Dämpfung (0 bis 1): bremst Schwingungen im Stoff, ohne die Ruhelage
    /// zu ändern. Hohe Werte fallen ruhiger und langsamer.
    #[serde(default = "default_fabric_damping")]
    pub damping: f64,
    /// Reißdehnung (Anteil, 0,3 = 30 %): so weit gedehnt reißt der Stoff, wenn die
    /// Simulation Reißen erlaubt. Ohne Wert aus der Dehngrenze geschätzt
    /// ([`Fabric::tear_limit`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tear_strain: Option<f64>,
}

fn default_stretch_limit() -> f64 {
    0.1
}
fn one() -> f64 {
    1.0
}
fn default_fabric_damping() -> f64 {
    0.1
}

impl Default for Fabric {
    fn default() -> Self {
        Fabric {
            id: "stoff".into(),
            name: "Stoff".into(),
            density: 150.0,
            stretch_warp: 10000.0,
            stretch_weft: 8000.0,
            shear: 300.0,
            bend_warp: 5.0,
            bend_weft: 4.0,
            buckling: 0.5,
            friction: 0.4,
            thickness: 2.5,
            bend_bias_right: None,
            bend_bias_left: None,
            buckling_weft: None,
            buckling_bias: None,
            stretch_limit: default_stretch_limit(),
            stretch_stiffening: 1.0,
            damping: default_fabric_damping(),
            tear_strain: None,
        }
    }
}

impl Fabric {
    /// Dehnung, bei der der Stoff reißt. Ohne eigenen Wert: das Vierfache der Dehngrenze,
    /// mindestens 15 % (Gewebe wie Denim reißen bei 15 bis 25 % Dehnung, Maschenware erst
    /// weit über 100 %).
    pub fn tear_limit(&self) -> f64 {
        match self.tear_strain {
            Some(t) if t.is_finite() => t.clamp(0.02, 10.0),
            _ => (4.0 * self.stretch_limit).clamp(0.15, 3.0),
        }
    }

    /// Zugsteifigkeit (N/m) in Richtung `angle` (Bogenmaß) zur Kette, nach dem
    /// Ansatz für orthotrope Flächen mit Querdehnzahl 0,2.
    pub fn stretch_at(&self, angle: f64) -> f64 {
        let (s, c) = angle.sin_cos();
        let (e1, e2, g) = (
            self.stretch_warp.max(1e-3),
            self.stretch_weft.max(1e-3),
            self.shear.max(1e-3),
        );
        let inv = c.powi(4) / e1 + s.powi(4) / e2 + (1.0 / g - 0.4 / e1) * s * s * c * c;
        1.0 / inv.max(1e-12)
    }

    /// Schrägbiegung rechts und links (µN·m), ggf. aus Kette und Schuss gemittelt.
    pub fn bend_bias(&self) -> (f64, f64) {
        let mean = 0.5 * (self.bend_warp + self.bend_weft);
        (
            self.bend_bias_right.unwrap_or(mean),
            self.bend_bias_left.unwrap_or(mean),
        )
    }

    /// Biegesteifigkeit (N·m) einer Knickkante, die im Winkel `angle` (Bogenmaß,
    /// gegen den Uhrzeigersinn, 0 bis π) zur Kette liegt.
    ///
    /// Die Biegerichtung steht senkrecht zur Kante. Zwischen den vier Messrichtungen
    /// Kette (0°), schräg rechts (45°), Schuss (90°) und schräg links (135°) wird mit
    /// a₀ + a₁·cos 2φ + a₂·sin 2φ + a₃·cos 4φ glatt interpoliert; bei gleicher
    /// Schrägbiegung ist das genau das bisherige Kette·cos² + Schuss·sin².
    pub fn bend_at(&self, angle: f64) -> f64 {
        let (br, bl) = self.bend_bias();
        let phi = angle - std::f64::consts::FRAC_PI_2;
        let v = directional(self.bend_warp, br, self.bend_weft, bl, phi);
        v.max(0.05 * self.bend_warp.min(self.bend_weft)) * 1e-6
    }

    /// Restanteil nach dem Knicken für eine Kante im Winkel `angle` zur Kette.
    pub fn buckling_at(&self, angle: f64) -> f64 {
        let w = self.buckling;
        let f = self.buckling_weft.unwrap_or(w);
        let b = self.buckling_bias.unwrap_or(w);
        let phi = angle - std::f64::consts::FRAC_PI_2;
        directional(w, b, f, b, phi).clamp(0.01, 1.0)
    }

    /// Kennwerte in sinnvolle Grenzen bringen (Eingaben aus der Oberfläche).
    pub fn sanitized(&self) -> Fabric {
        let pos = |v: f64, lo: f64, hi: f64| if v.is_finite() { v.clamp(lo, hi) } else { lo };
        Fabric {
            density: pos(self.density, 10.0, 2000.0),
            stretch_warp: pos(self.stretch_warp, 1.0, 1e6),
            stretch_weft: pos(self.stretch_weft, 1.0, 1e6),
            shear: pos(self.shear, 0.1, 1e6),
            bend_warp: pos(self.bend_warp, 0.01, 1e5),
            bend_weft: pos(self.bend_weft, 0.01, 1e5),
            buckling: pos(self.buckling, 0.01, 1.0),
            friction: pos(self.friction, 0.0, 1.0),
            thickness: pos(self.thickness, 0.1, 20.0),
            bend_bias_right: self.bend_bias_right.map(|v| pos(v, 0.01, 1e5)),
            bend_bias_left: self.bend_bias_left.map(|v| pos(v, 0.01, 1e5)),
            buckling_weft: self.buckling_weft.map(|v| pos(v, 0.01, 1.0)),
            buckling_bias: self.buckling_bias.map(|v| pos(v, 0.01, 1.0)),
            stretch_limit: pos(self.stretch_limit, 0.005, 2.0),
            stretch_stiffening: pos(self.stretch_stiffening, 1.0, 100.0),
            damping: pos(self.damping, 0.0, 1.0),
            ..self.clone()
        }
    }
}

/// Glatte Interpolation eines Kennwerts aus vier Richtungen: `v0` bei φ = 0,
/// `v45`, `v90`, `v135`; periodisch mit π.
pub fn directional(v0: f64, v45: f64, v90: f64, v135: f64, phi: f64) -> f64 {
    let a0 = 0.25 * (v0 + v45 + v90 + v135);
    let a1 = 0.5 * (v0 - v90);
    let a2 = 0.5 * (v45 - v135);
    let a3 = 0.25 * (v0 + v90 - v45 - v135);
    a0 + a1 * (2.0 * phi).cos() + a2 * (2.0 * phi).sin() + a3 * (4.0 * phi).cos()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AvatarSource {
    /// Eingebaute Puppe.
    Mannequin,
    /// Vom Nutzer geladene Datei (nicht im Dokument gespeichert).
    Glb,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarRef {
    pub source: AvatarSource,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimSettings {
    pub substeps: u32,
    /// Dauer des Zusammenziehens der Nähte in Sekunden.
    pub sew_time: f64,
    pub gravity: f64,
    pub damping: f64,
    /// Stoff stößt an sich selbst und an anderen Teilen.
    #[serde(default = "yes")]
    pub self_collision: bool,
    /// Stoff reißt, wenn er über seine Reißdehnung gezogen wird.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tearing: bool,
}

fn yes() -> bool {
    true
}

/// Haltungen, die eine Animation verwenden kann (ohne Requisit), mit Namen für die Anzeige.
pub const ANIMATION_POSES: [(&str, &str); 5] = [
    ("APose", "A-Pose"),
    ("TPose", "T-Pose"),
    ("Relaxed", "Stehen, Arme hängend"),
    ("Walking", "Schritt"),
    ("HandsOnHips", "Hände an der Hüfte"),
];

/// Schlüssel einer Animation: zur Zeit `time` (s) steht die Figur in Haltung `pose`
/// (Name aus [`ANIMATION_POSES`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimationKey {
    pub time: f64,
    pub pose: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub version: u32,
    pub name: String,
    pub pieces: Vec<Piece>,
    pub seams: Vec<Seam>,
    pub fabrics: Vec<Fabric>,
    pub avatar: AvatarRef,
    pub sim: SimSettings,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<Pin>,
    /// Größensatz; ohne ihn gibt es nur die gezeichnete Größe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grading: Option<crate::grading::Grading>,
    /// Steppnähte, Knöpfe, Knopflöcher, Reißverschlüsse.
    #[serde(default, skip_serializing_if = "crate::trims::Trims::is_empty")]
    pub trims: crate::trims::Trims,
    /// Farben und Druckmotive (schneller Entwurf); nur Darstellung.
    #[serde(default, skip_serializing_if = "crate::design::Design::is_empty")]
    pub design: crate::design::Design,
    /// Maßpunkte (Messstrecken am Schnitt) für die Maßtabelle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub measures: Vec<Measure>,
    /// Farbvarianten: gespeicherte Stände von Farben, Mustern und Motiven.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub colorways: Vec<crate::design::Colorway>,
    /// Animation der Figur: Haltungen zu Zeitpunkten (aufsteigend).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub animation: Vec<AnimationKey>,
    /// Preise je Einheit (€) für die Stückliste, nach Kennung der Zeile.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub bom_prices: std::collections::BTreeMap<String, f64>,
}

/// Stelle auf der Kontur eines Teils: Kante und Anteil 0..1 entlang der Kante.
/// So wandert der Punkt beim Gradieren und Ändern der Kanten mit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasurePoint {
    pub piece_id: String,
    pub edge: usize,
    pub t: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MeasureKind {
    /// gerade Strecke zwischen den Punkten
    #[default]
    Straight,
    /// entlang der Kontur von `a` nach `b` (in Kantenrichtung), nur auf einem Teil
    Along,
}

/// Maßpunkt (Point of Measure): benannte Messstrecke am Schnitt.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Measure {
    pub id: String,
    pub name: String,
    pub a: MeasurePoint,
    pub b: MeasurePoint,
    #[serde(default)]
    pub kind: MeasureKind,
}

impl MeasurePoint {
    /// Lage im Teil (mm) oder `None`, wenn Teil oder Kante fehlen.
    pub fn position(&self, project: &Project) -> Option<crate::geometry::P2> {
        let pc = project.piece(&self.piece_id)?;
        if self.edge >= pc.outline.len() {
            return None;
        }
        let t = crate::geometry::edge_table_default(&pc.outline, self.edge);
        Some(crate::geometry::point_at_fraction(
            &t,
            self.t.clamp(0.0, 1.0),
        ))
    }
}

impl Measure {
    /// Länge am Schnitt (mm).
    pub fn length(&self, project: &Project) -> Option<f64> {
        let (pa, pb) = (self.a.position(project)?, self.b.position(project)?);
        match self.kind {
            MeasureKind::Straight => {
                if self.a.piece_id != self.b.piece_id {
                    return None;
                }
                Some((pb[0] - pa[0]).hypot(pb[1] - pa[1]))
            }
            MeasureKind::Along => {
                if self.a.piece_id != self.b.piece_id {
                    return None;
                }
                let pc = project.piece(&self.a.piece_id)?;
                let n = pc.outline.len();
                let len = |e: usize| crate::geometry::edge_table_default(&pc.outline, e).length;
                let (ta, tb) = (self.a.t.clamp(0.0, 1.0), self.b.t.clamp(0.0, 1.0));
                if self.a.edge == self.b.edge && tb >= ta {
                    return Some((tb - ta) * len(self.a.edge));
                }
                let mut total = (1.0 - ta) * len(self.a.edge);
                let mut e = (self.a.edge + 1) % n;
                while e != self.b.edge {
                    total += len(e);
                    e = (e + 1) % n;
                }
                Some(total + tb * len(self.b.edge))
            }
        }
    }
    /// Punkte der Messstrecke im Teil (mm), zum Zeichnen und für 3D.
    pub fn path(&self, project: &Project, step: f64) -> Vec<crate::geometry::P2> {
        let (Some(pa), Some(pb)) = (self.a.position(project), self.b.position(project)) else {
            return vec![];
        };
        match self.kind {
            MeasureKind::Straight => vec![pa, pb],
            MeasureKind::Along => {
                let Some(pc) = project.piece(&self.a.piece_id) else {
                    return vec![];
                };
                let n = pc.outline.len();
                let mut out = vec![pa];
                let mut push_edge = |e: usize, t0: f64, t1: f64| {
                    let tab = crate::geometry::edge_table_default(&pc.outline, e);
                    let k = (((t1 - t0) * tab.length / step.max(0.5)).ceil() as usize).max(1);
                    for i in 1..=k {
                        out.push(crate::geometry::point_at_fraction(
                            &tab,
                            t0 + (t1 - t0) * i as f64 / k as f64,
                        ));
                    }
                };
                let (ta, tb) = (self.a.t.clamp(0.0, 1.0), self.b.t.clamp(0.0, 1.0));
                if self.a.edge == self.b.edge && tb >= ta {
                    push_edge(self.a.edge, ta, tb);
                } else {
                    push_edge(self.a.edge, ta, 1.0);
                    let mut e = (self.a.edge + 1) % n;
                    while e != self.b.edge {
                        push_edge(e, 0.0, 1.0);
                        e = (e + 1) % n;
                    }
                    push_edge(self.b.edge, 0.0, tb);
                }
                out
            }
        }
    }
}

impl Project {
    pub fn piece(&self, id: &str) -> Option<&Piece> {
        self.pieces.iter().find(|p| p.id == id)
    }
    pub fn piece_index(&self, id: &str) -> Option<usize> {
        self.pieces.iter().position(|p| p.id == id)
    }
    pub fn fabric(&self, id: &str) -> Option<&Fabric> {
        self.fabrics.iter().find(|f| f.id == id)
    }
    /// Erzeugt eine neue, noch nicht vergebene ID mit Präfix.
    pub fn fresh_id(&self, prefix: &str) -> String {
        (1..)
            .map(|i| format!("{prefix}{i}"))
            .find(|id| {
                !self.pieces.iter().any(|p| &p.id == id)
                    && !self.seams.iter().any(|s| &s.id == id)
                    && !self.pins.iter().any(|s| &s.id == id)
                    && !self.trims.contains(id)
                    && !self.pieces.iter().any(|p| {
                        p.internal_lines.iter().any(|l| &l.id == id)
                            || p.internal_shapes.iter().any(|l| &l.id == id)
                            || p.elastics.iter().any(|l| &l.id == id)
                            || p.interfacings.iter().any(|l| &l.id == id)
                    })
            })
            .unwrap()
    }
}
