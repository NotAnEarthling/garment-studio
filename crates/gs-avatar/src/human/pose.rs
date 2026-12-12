//! Skelett-Ausrichtung, Posen und Verformung (Dual-Quaternion-Skinning, das Volumen an
//! Schultern und Ellbogen besser hält als lineares Mischen).

use glam::{Mat3, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// Haltung der Figur.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Pose {
    /// Grundhaltung der Daten: Arme etwa 50° unter der Waagerechten, Beine leicht offen
    #[default]
    APose,
    TPose,
    /// Arme locker hängend, Beine geschlossener
    Relaxed,
    /// Schritt nach vorn, Arme gegengleich
    Walking,
    HandsOnHips,
    /// Sitzen auf einem Stuhl, Oberschenkel waagerecht
    Sitting,
    /// Auf dem Fahrrad: Oberkörper vorgeneigt, Hände am Lenker, Füße auf den Pedalen
    Cycling,
}

impl Pose {
    pub const ALL: [Pose; 7] = [
        Pose::APose,
        Pose::TPose,
        Pose::Relaxed,
        Pose::Walking,
        Pose::HandsOnHips,
        Pose::Sitting,
        Pose::Cycling,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Pose::APose => "A-Pose",
            Pose::TPose => "T-Pose",
            Pose::Relaxed => "Stehen, Arme hängend",
            Pose::Walking => "Gehen",
            Pose::HandsOnHips => "Hände an der Hüfte",
            Pose::Sitting => "Sitzen",
            Pose::Cycling => "Radfahren",
        }
    }
}

/// Wo die Figur sitzt (für Stuhl und Fahrrad als Kollisionskörper), in Weltkoordinaten
/// der posierten Figur.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SeatFit {
    Chair(ChairFit),
    Bicycle(RideFit),
}

impl SeatFit {
    pub(crate) fn translate(&mut self, t: Vec3) {
        match self {
            SeatFit::Chair(c) => {
                c.hip += t;
                c.knees = c.knees.map(|k| k + t);
            }
            SeatFit::Bicycle(r) => {
                r.hip += t;
                r.bottom_bracket += t;
                r.pedals = r.pedals.map(|p| p + t);
                r.grips = r.grips.map(|p| p + t);
            }
        }
    }
}

/// Sitzhaltung auf dem Stuhl.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChairFit {
    /// Mitte der Hüftgelenke
    pub hip: Vec3,
    /// Kniegelenke links (+x), rechts
    pub knees: [Vec3; 2],
}

/// Maße des Fahrrads, auf die Figur abgestimmt (Meter, Bogenmaß).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RideFit {
    /// Mitte der Hüftgelenke
    pub hip: Vec3,
    /// Tretlager (Drehpunkt der Kurbeln)
    pub bottom_bracket: Vec3,
    /// Kurbellänge
    pub crank: f32,
    /// Winkel der linken Kurbel, 0 = nach oben, positiv nach vorn; die rechte liegt gegenüber
    pub crank_angle: f32,
    /// Pedalachsen links (+x), rechts: Mitte der Trittfläche
    pub pedals: [Vec3; 2],
    /// Lenkerachse unter den Handflächen, links und rechts
    pub grips: [Vec3; 2],
    /// Laufradhalbmesser (mit Reifen)
    pub wheel_radius: f32,
}

/// Tretlager liegt so viel unter den Radachsen (m).
pub const BB_DROP: f32 = 0.065;
/// Kurbel-Stellung in der Pose „Radfahren“: links leicht unter waagerecht vorn.
pub const CRANK_ANGLE: f32 = 1.85;

/// Ausrichtung eines Knochens wie in Blender: y-Achse vom Kopf zur Spitze, Drehung `roll`
/// um diese Achse. Gerechnet wird in Blender-Koordinaten (z oben, Blick nach −y), das
/// Ergebnis wird in unsere Koordinaten (y oben, Blick nach +z) übertragen, damit die
/// lokalen Knochenachsen denen eines MPFB-Exports entsprechen.
pub(crate) fn bone_frame(head: Vec3, tail: Vec3, roll: f32) -> Mat3 {
    let to_b = |v: Vec3| Vec3::new(v.x, -v.z, v.y);
    let d = to_b(tail - head).normalize_or(Vec3::Z);
    let y = Vec3::Y;
    let axis = y.cross(d);
    let base = if axis.length() > 1e-6 {
        Mat3::from_axis_angle(axis.normalize(), y.dot(d).clamp(-1.0, 1.0).acos())
    } else if d.y > 0.0 {
        Mat3::IDENTITY
    } else {
        Mat3::from_diagonal(Vec3::new(-1.0, -1.0, 1.0))
    };
    let mb = Mat3::from_axis_angle(d, roll) * base;
    // Blender → unsere Achsen: (x, y, z) → (x, z, −y)
    let c = Mat3::from_cols(Vec3::X, -Vec3::Z, Vec3::Y);
    c * mb
}

/// Baut die Verformungsmatrizen (Weltraum, Ruhe → Pose) je Knochen.
#[derive(Clone)]
pub(crate) struct Poser<'a> {
    heads: &'a [Vec3],
    tails: &'a [Vec3],
    children: Vec<Vec<usize>>,
    pub m: Vec<Mat4>,
}

impl<'a> Poser<'a> {
    pub fn new(parents: &[Option<usize>], heads: &'a [Vec3], tails: &'a [Vec3]) -> Self {
        let mut children = vec![Vec::new(); parents.len()];
        for (i, p) in parents.iter().enumerate() {
            if let Some(p) = p {
                children[*p].push(i);
            }
        }
        Self {
            heads,
            tails,
            children,
            m: vec![Mat4::IDENTITY; parents.len()],
        }
    }

    pub fn head(&self, b: usize) -> Vec3 {
        self.m[b].transform_point3(self.heads[b])
    }

    pub fn tail(&self, b: usize) -> Vec3 {
        self.m[b].transform_point3(self.tails[b])
    }

    fn dir(&self, b: usize) -> Vec3 {
        (self.tail(b) - self.head(b)).normalize()
    }

    /// Dreht Knochen `b` samt Kindern um seinen Kopf.
    pub fn rotate(&mut self, b: usize, r: Quat) {
        let p = self.head(b);
        let d = Mat4::from_translation(p) * Mat4::from_quat(r) * Mat4::from_translation(-p);
        let mut stack = vec![b];
        while let Some(i) = stack.pop() {
            self.m[i] = d * self.m[i];
            stack.extend(&self.children[i]);
        }
    }

    /// Richtet Knochen `b` (kürzeste Drehung) nach `dir` aus.
    pub fn aim(&mut self, b: usize, dir: Vec3) {
        let r = Quat::from_rotation_arc(self.dir(b), dir.normalize());
        self.rotate(b, r);
    }

    /// Richtet Knochen `b` so aus, dass er wie in Ruhelage zeigt (z. B. Füße flach).
    pub fn restore(&mut self, b: usize) {
        let rest = (self.tails[b] - self.heads[b]).normalize();
        self.aim(b, rest);
    }

    pub fn translate_all(&mut self, t: Vec3) {
        let d = Mat4::from_translation(t);
        for m in &mut self.m {
            *m = d * *m;
        }
    }
}

/// Knochen, die von Posen bewegt werden.
pub(crate) struct PoseBones {
    pub pelvis: usize,
    pub spine1: usize,
    pub neck: usize,
    pub upperarm: [usize; 2],
    pub lowerarm: [usize; 2],
    pub hand: [usize; 2],
    pub thigh: [usize; 2],
    pub calf: [usize; 2],
    pub foot: [usize; 2],
    /// Fingerglieder je Seite: Zeige-, Mittel-, Ring-, kleiner Finger, Daumen (je 3)
    pub fingers: [[[usize; 3]; 5]; 2],
    /// Körpergröße (m), für Kurbellänge und Laufräder
    pub height: f32,
    /// Boden in Ruhelage (tiefster Körperpunkt)
    pub ground: f32,
    /// Sohlenpunkte je Fuß in Ruhelage (für den Bodenkontakt beim Gehen)
    pub sole: [Vec<Vec3>; 2],
}

/// Zwei-Glieder-Kette (Oberschenkel–Unterschenkel, Oberarm–Unterarm): Gelenkpunkt, damit
/// das Ende von `root` aus `target` erreicht; das Gelenk zeigt in Richtung `pole`.
fn two_bone(root: Vec3, target: Vec3, l1: f32, l2: f32, pole: Vec3) -> Vec3 {
    let to = target - root;
    let d = to.length().clamp((l1 - l2).abs() + 1e-4, l1 + l2 - 1e-4);
    let u = to.normalize();
    let w = (pole - u * pole.dot(u)).normalize_or(Vec3::Z);
    let cos_a = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).clamp(-1.0, 1.0);
    root + u * (l1 * cos_a) + w * (l1 * (1.0 - cos_a * cos_a).sqrt())
}

/// Abstand Hüfte–Knöchel bei einem Kniewinkel `knee` (innen, Bogenmaß).
fn reach(l1: f32, l2: f32, angle: f32) -> f32 {
    (l1 * l1 + l2 * l2 - 2.0 * l1 * l2 * angle.cos()).sqrt()
}

impl Poser<'_> {
    fn len(&self, b: usize) -> f32 {
        self.heads[b].distance(self.tails[b])
    }

    /// Bein oder Arm per Zwei-Glieder-Kette an `target` führen (Kopf von `end`).
    fn reach_to(&mut self, upper: usize, lower: usize, target: Vec3, pole: Vec3) {
        let root = self.head(upper);
        let joint = two_bone(root, target, self.len(upper), self.len(lower), pole);
        self.aim(upper, joint - root);
        let j = self.head(lower);
        self.aim(lower, target - j);
    }

    /// Dreht Knochen `b` um seine eigene Achse, bis `from` (senkrecht zur Achse betrachtet)
    /// in Richtung `to` zeigt.
    fn twist(&mut self, b: usize, from: Vec3, to: Vec3) {
        let axis = self.dir(b);
        let f = (from - axis * from.dot(axis)).normalize_or_zero();
        let t = (to - axis * to.dot(axis)).normalize_or_zero();
        if f == Vec3::ZERO || t == Vec3::ZERO {
            return;
        }
        let angle = f.cross(t).dot(axis).atan2(f.dot(t));
        self.rotate(b, Quat::from_axis_angle(axis, angle));
    }

    /// Beugt Knochen `b` um `angle` in Richtung `toward` (Finger um den Lenker legen).
    fn bend_toward(&mut self, b: usize, toward: Vec3, angle: f32) {
        let d = self.dir(b);
        let axis = d.cross(toward - self.head(b)).normalize_or_zero();
        if axis != Vec3::ZERO {
            self.rotate(b, Quat::from_axis_angle(axis, angle));
        }
    }
}

/// Mittlere Gelenkwinkel beim Gehen in normalem Tempo (Grad, je 10 % des Doppelschritts ab
/// Fersenaufsatz des Beins). Gerundete Durchschnittswerte aus der klinischen Ganganalyse:
/// Hüfte (Beugung +), Knie (Beugung +), Sprunggelenk (Fuß zum Schienbein hoch +).
const GAIT_HIP: [f32; 10] = [30.0, 27.0, 19.0, 9.0, 0.0, -8.0, -5.0, 8.0, 24.0, 32.0];
const GAIT_KNEE: [f32; 10] = [5.0, 18.0, 15.0, 8.0, 5.0, 8.0, 35.0, 60.0, 50.0, 20.0];
const GAIT_ANKLE: [f32; 10] = [0.0, -5.0, 2.0, 7.0, 10.0, 8.0, -15.0, -8.0, 0.0, 2.0];
/// Oberschenkel gegen die Senkrechte = Hüftwinkel minus Beckenkippung nach vorn.
const PELVIC_TILT: f32 = 5.0;

/// Periodische, glatte Interpolation (Catmull-Rom) einer Tabelle über den Doppelschritt.
fn gait_curve(t: &[f32; 10], phase: f32) -> f32 {
    let x = phase.rem_euclid(1.0) * 10.0;
    let i = x.floor() as usize;
    let f = x - i as f32;
    let at = |k: isize| t[(i as isize + k).rem_euclid(10) as usize];
    let (p0, p1, p2, p3) = (at(-1), at(0), at(1), at(2));
    0.5 * (2.0 * p1
        + (p2 - p0) * f
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * f * f
        + (3.0 * p1 - p0 - 3.0 * p2 + p3) * f * f * f)
}

/// Winkel (Bogenmaß) eines Beins bei `phase`: Oberschenkel und Unterschenkel gegen die
/// Senkrechte (nach vorn +) und Fuß gegen den Boden (Zehen hoch +).
fn leg_angles(phase: f32) -> (f32, f32, f32) {
    let thigh = (gait_curve(&GAIT_HIP, phase) - PELVIC_TILT).to_radians();
    let shank = thigh - gait_curve(&GAIT_KNEE, phase).to_radians();
    let foot = shank + gait_curve(&GAIT_ANKLE, phase).to_radians();
    (thigh, shank, foot)
}

/// Schrittlänge eines Doppelschritts (m) bei Ober-/Unterschenkellänge `l1`/`l2`: der
/// Standfuß wandert vom Fersenaufsatz bis zum Fersenaufsatz des anderen Beins um eine
/// Schrittlänge nach hinten.
pub(crate) fn walk_stride(l1: f32, l2: f32) -> f32 {
    let z = |phase: f32| {
        let (t, s, _) = leg_angles(phase);
        l1 * t.sin() + l2 * s.sin()
    };
    2.0 * (z(0.0) - z(0.5))
}

/// Gehen: Phase 0…1 eines Doppelschritts, 0 = Fersenaufsatz links. Beine, Becken, Rumpf und
/// Arme folgen gemittelten Messkurven normalen Gehens; die Figur bleibt dabei an Ort und
/// Stelle (wie auf einem Laufband), die Vorwärtsbewegung kommt als Fahrtwind dazu.
///
/// Die Kurven sind Mittelwerte und passen für eine bestimmte Figur nicht genau zusammen
/// (sonst schwebte mal die Ferse, mal sänke die Fußspitze ein). Deshalb hebt und senkt
/// sich das Becken auf einer glatten Kurve (am tiefsten kurz nach dem Fersenaufsatz, am
/// höchsten in der Standmitte), und die Beine werden danach so nachgebeugt, dass der
/// Standfuß genau auf dem Boden steht und der Schwungfuß nicht einsinkt.
pub(crate) fn apply_walk(p: &mut Poser, b: &PoseBones, phase: f32) {
    let tau = std::f32::consts::TAU;
    let w = phase * tau;
    // Becken: dreht die Hüfte des vorschwingenden Beins mit nach vorn (±4°) und senkt
    // sich auf der Schwungseite (±4°, am tiefsten kurz nach dem Abheben des Fußes)
    let yaw = -(4.0f32).to_radians() * w.cos();
    let roll = (4.0f32).to_radians() * (w + 0.05 * tau).sin();
    p.rotate(
        b.pelvis,
        Quat::from_rotation_y(yaw) * Quat::from_rotation_z(roll),
    );
    // Brustkorb dreht gegen das Becken (insgesamt ±3° gegengleich), Schultern bleiben
    // waagerecht, der Kopf blickt geradeaus
    let chest_yaw = (3.0f32).to_radians() * w.cos();
    p.rotate(
        b.spine1,
        Quat::from_rotation_y(chest_yaw - yaw) * Quat::from_rotation_z(-roll * 0.8),
    );
    p.rotate(
        b.neck,
        Quat::from_rotation_y(-chest_yaw) * Quat::from_rotation_z(-roll * 0.2),
    );
    let hips = Quat::from_rotation_y(yaw);
    let chest = Quat::from_rotation_y(chest_yaw);
    let sides = [(0usize, 1.0f32, 0.0f32), (1, -1.0, 0.5)];

    // Höhe des Beckens: an den Stellen, wo sie Messkurven zufolge am tiefsten und am
    // höchsten ist, so wie das Standbein es dort verlangt; dazwischen glatt
    let rest = p.clone();
    let need = |leg_phase: f32| {
        let mut q = rest.clone();
        pose_leg(&mut q, b, 0, 1.0, leg_phase, hips);
        b.ground - sole_low(&q, b, 0)
    };
    let (low, high) = (need(0.05), need(0.3));
    let lift = 0.5 * (low + high) - 0.5 * (high - low) * (2.0 * (w - 0.05 * tau)).cos();

    for &(k, s, shift) in &sides {
        pose_leg(p, b, k, s, phase + shift, hips);
    }
    p.translate_all(Vec3::new(0.0, lift, 0.0));
    for &(k, s, shift) in &sides {
        let leg_phase = (phase + shift).rem_euclid(1.0);
        let dy = b.ground - sole_low(p, b, k);
        // Standbein (bis etwa 62 % des Doppelschritts) steht genau auf, Schwungbein nur
        // anheben, wenn es den Boden berühren würde
        let stance = leg_phase < 0.62;
        if stance || dy > 0.0 {
            reach_leg(p, b, k, s, dy, hips);
            pose_foot(p, b, k, leg_phase, hips);
        }
    }

    for &(k, s, shift) in &sides {
        // Arm schwingt gegen das Bein derselben Seite, etwas verzögert; der Ellbogen beugt
        // sich beim Vorschwingen stärker
        let a = (phase + shift - 0.05) * tau;
        let shoulder = (-4.0 - 14.0 * a.cos()).to_radians();
        let elbow = (18.0 + 14.0 * (0.5 - 0.5 * a.cos())).to_radians();
        let arm = |x: f32, a: f32| chest * Vec3::new(s * x, -a.cos(), a.sin());
        p.aim(b.upperarm[k], arm(0.15, shoulder));
        p.aim(b.lowerarm[k], arm(0.1, shoulder + elbow));
        p.aim(b.hand[k], arm(0.05, shoulder + elbow - 0.1));
    }
}

/// Bein `k` nach den Messkurven (Oberschenkel, Unterschenkel, Fuß).
fn pose_leg(p: &mut Poser, b: &PoseBones, k: usize, s: f32, leg_phase: f32, hips: Quat) {
    let (thigh, shank, _) = leg_angles(leg_phase);
    let dir = |x: f32, a: f32| hips * Vec3::new(s * x, -a.cos(), a.sin());
    p.aim(b.thigh[k], dir(0.05, thigh));
    p.aim(b.calf[k], dir(0.03, shank));
    pose_foot(p, b, k, leg_phase, hips);
}

fn pose_foot(p: &mut Poser, b: &PoseBones, k: usize, leg_phase: f32, hips: Quat) {
    let (_, _, foot) = leg_angles(leg_phase);
    p.restore(b.foot[k]);
    p.rotate(b.foot[k], hips * Quat::from_rotation_x(-foot));
}

/// Tiefster Sohlenpunkt von Fuß `k` in der aktuellen Haltung.
fn sole_low(p: &Poser, b: &PoseBones, k: usize) -> f32 {
    let m = p.m[b.foot[k]];
    b.sole[k]
        .iter()
        .map(|&v| m.transform_point3(v).y)
        .fold(f32::INFINITY, f32::min)
}

/// Beugt oder streckt Bein `k` so, dass der Knöchel um `dy` höher (negativ: tiefer) liegt;
/// das Knie zeigt dabei nach vorn.
fn reach_leg(p: &mut Poser, b: &PoseBones, k: usize, s: f32, dy: f32, hips: Quat) {
    let hip = p.head(b.thigh[k]);
    let knee = p.head(b.calf[k]);
    let ankle = p.head(b.foot[k]);
    let (l1, l2) = ((knee - hip).length(), (ankle - knee).length());
    let target = ankle + Vec3::new(0.0, dy, 0.0);
    let pole = hips * Vec3::new(s * 0.05, 0.0, 1.0);
    let new_knee = two_bone(hip, target, l1, l2, pole);
    p.aim(b.thigh[k], new_knee - hip);
    let knee = p.head(b.calf[k]);
    p.aim(b.calf[k], target - knee);
}

/// Posiert die Figur; bei „Sitzen“ und „Radfahren“ kommt dazu, wo sie sitzt.
pub(crate) fn apply_pose(p: &mut Poser, b: &PoseBones, pose: Pose) -> Option<SeatFit> {
    // Seite 0 = links (+x), 1 = rechts (−x)
    let v = |s: f32, x: f32, y: f32, z: f32| Vec3::new(s * x, y, z);
    let legs_closed = |p: &mut Poser| {
        for (k, s) in [(0, 1.0), (1, -1.0)] {
            p.aim(b.thigh[k], v(s, 0.04, -1.0, 0.0));
            p.aim(b.calf[k], v(s, 0.02, -1.0, -0.02));
            p.restore(b.foot[k]);
        }
    };
    match pose {
        Pose::APose => {}
        Pose::TPose => {
            for (k, s) in [(0, 1.0), (1, -1.0)] {
                p.aim(b.upperarm[k], v(s, 1.0, 0.0, 0.0));
                p.aim(b.lowerarm[k], v(s, 1.0, 0.0, 0.0));
                p.aim(b.hand[k], v(s, 1.0, 0.0, 0.0));
            }
            legs_closed(p);
        }
        Pose::Relaxed => {
            for (k, s) in [(0, 1.0), (1, -1.0)] {
                p.aim(b.upperarm[k], v(s, 0.2, -1.0, 0.0));
                p.aim(b.lowerarm[k], v(s, 0.12, -1.0, 0.22));
                p.aim(b.hand[k], v(s, 0.06, -1.0, 0.2));
            }
            legs_closed(p);
        }
        Pose::Walking => {
            // linkes Bein vor, rechtes zurück; Arme gegengleich
            p.aim(b.thigh[0], v(1.0, 0.05, -1.0, 0.42));
            p.aim(b.calf[0], v(1.0, 0.03, -1.0, 0.1));
            p.restore(b.foot[0]);
            p.rotate(b.foot[0], Quat::from_rotation_x(-0.25));
            p.aim(b.thigh[1], v(-1.0, 0.05, -1.0, -0.22));
            p.aim(b.calf[1], v(-1.0, 0.03, -1.0, -0.6));
            p.restore(b.foot[1]);
            p.rotate(b.foot[1], Quat::from_rotation_x(0.45));
            for (k, s, z) in [(0, 1.0, -0.3), (1, -1.0, 0.3)] {
                p.aim(b.upperarm[k], v(s, 0.15, -1.0, z));
                p.aim(b.lowerarm[k], v(s, 0.1, -1.0, z * 1.6 + 0.25));
                p.aim(b.hand[k], v(s, 0.05, -1.0, z * 1.6 + 0.2));
            }
        }
        Pose::HandsOnHips => {
            let waist = p.head(b.spine1);
            for (k, s) in [(0, 1.0), (1, -1.0)] {
                p.aim(b.upperarm[k], v(s, 0.75, -0.65, -0.25));
                let side = (p.head(b.thigh[k]).x - waist.x).abs();
                let target = Vec3::new(waist.x + s * side * 1.65, waist.y + 0.02, waist.z - 0.01);
                let elbow = p.head(b.lowerarm[k]);
                p.aim(b.lowerarm[k], target - elbow);
                p.aim(b.hand[k], v(s, -0.2, -1.0, 0.45));
            }
            legs_closed(p);
        }
        Pose::Sitting => {
            for (k, s) in [(0, 1.0), (1, -1.0)] {
                p.aim(b.thigh[k], v(s, 0.12, -0.045, 1.0));
                p.aim(b.calf[k], v(s, 0.04, -1.0, 0.06));
                p.restore(b.foot[k]);
                p.aim(b.upperarm[k], v(s, 0.18, -1.0, 0.3));
                p.aim(b.lowerarm[k], v(s, 0.02, -0.45, 1.0));
                p.aim(b.hand[k], v(s, 0.0, -0.6, 1.0));
            }
            return Some(SeatFit::Chair(ChairFit {
                hip: (p.head(b.thigh[0]) + p.head(b.thigh[1])) * 0.5,
                knees: [p.head(b.calf[0]), p.head(b.calf[1])],
            }));
        }
        Pose::Cycling => return Some(SeatFit::Bicycle(ride(p, b))),
    }
    None
}

/// Neigung des Fußes (Spitze nach unten, Bogenmaß) je Kurbelstellung: vorn fast flach,
/// hinten mit angehobener Ferse.
pub fn foot_pitch(crank_angle: f32) -> f32 {
    0.12 + 0.22 * (0.5 - 0.5 * crank_angle.sin())
}

/// Pedalachse bis Ballengelenk (Pedal, Sohle, Fußballen), m.
const SOLE: f32 = 0.045;

/// Pose „Radfahren“ und die dazu passenden Fahrradmaße. Die Sitzhöhe folgt der üblichen
/// Faustregel (Knie unten etwa 30° gebeugt), der Sitzrohrwinkel ist 73°, der Lenker liegt
/// so, dass die Arme leicht gebeugt sind.
fn ride(p: &mut Poser, b: &PoseBones) -> RideFit {
    // Becken und Rücken vorneigen (zusammen etwa 35°), Kopf wieder nach vorn richten
    p.rotate(b.pelvis, Quat::from_rotation_x(0.24));
    p.rotate(b.spine1, Quat::from_rotation_x(0.38));
    p.rotate(b.neck, Quat::from_rotation_x(-0.45));

    let crank = (0.17 * b.height / 1.75).clamp(0.14, 0.175);
    let wheel_radius = (0.35 * b.height / 1.75).clamp(0.25, 0.35);
    let hips = [p.head(b.thigh[0]), p.head(b.thigh[1])];
    let hip = (hips[0] + hips[1]) * 0.5;
    let (lt, lc, lf) = (p.len(b.thigh[0]), p.len(b.calf[0]), p.len(b.foot[0]));
    let foot_dir = |pitch: f32| Vec3::new(0.0, -pitch.sin(), pitch.cos());

    // Tretlager auf der Sitzrohrlinie so weit unter der Hüfte, dass das Knie in der
    // unteren Kurbelstellung noch 30° gebeugt ist.
    let seat_tube = Vec3::new(0.0, 73f32.to_radians().sin(), -73f32.to_radians().cos());
    let leg = reach(lt, lc, 150f32.to_radians());
    let ankle_at_bottom = |dist: f32| {
        let bb = hip - seat_tube * dist;
        let ball = Vec3::new(hips[0].x, bb.y - crank + SOLE, bb.z);
        ball - foot_dir(foot_pitch(std::f32::consts::PI)) * lf
    };
    let (mut lo, mut hi) = (0.2f32, 1.6f32);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if ankle_at_bottom(mid).distance(hips[0]) < leg {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let bottom_bracket = hip - seat_tube * (0.5 * (lo + hi));

    // Beine an die Pedale
    let mut pedals = [Vec3::ZERO; 2];
    for (k, s) in [(0usize, 1.0f32), (1, -1.0)] {
        let a = CRANK_ANGLE + k as f32 * std::f32::consts::PI;
        let pedal = bottom_bracket + Vec3::new(0.0, a.cos(), a.sin()) * crank;
        let side = ((hips[k].x - hip.x).abs() + 0.015).max(0.12);
        let pedal = Vec3::new(hip.x + s * side, pedal.y, pedal.z);
        pedals[k] = pedal;
        let ball = pedal + Vec3::Y * SOLE;
        let ankle = ball - foot_dir(foot_pitch(a.rem_euclid(std::f32::consts::TAU))) * lf;
        p.reach_to(b.thigh[k], b.calf[k], ankle, Vec3::new(s * 0.1, 0.25, 1.0));
        p.restore(b.foot[k]);
        let h = p.head(b.foot[k]);
        p.aim(b.foot[k], ball - h);
    }

    // Arme an den Lenker, Hände greifen
    let mut grips = [Vec3::ZERO; 2];
    for (k, s) in [(0usize, 1.0f32), (1, -1.0)] {
        let shoulder = p.head(b.upperarm[k]);
        let arm = reach(
            p.len(b.upperarm[k]),
            p.len(b.lowerarm[k]),
            160f32.to_radians(),
        );
        let beta = 1.0f32;
        let mut wrist = shoulder + Vec3::new(0.0, -beta.cos(), beta.sin()) * arm;
        wrist.x = shoulder.x + s * 0.05;
        let hand_dir = Vec3::new(s * 0.12, -0.35, 1.0).normalize();
        let palm = -(Vec3::Y - hand_dir * hand_dir.y).normalize();
        p.reach_to(
            b.upperarm[k],
            b.lowerarm[k],
            wrist,
            Vec3::new(s * 1.0, -0.4, -0.5),
        );
        p.aim(b.hand[k], hand_dir);
        // Handfläche nach unten drehen. Welche Seite der Hand die Handfläche ist, zeigen
        // Daumen- und Fingerspitzen, die in Ruhelage leicht zur Handfläche gekrümmt sind.
        let [index, middle, _, pinky, thumb] = b.fingers[k];
        let hand = b.hand[k];
        let palm_side = |p: &Poser| {
            let d = p.dir(hand);
            let knuckles = p.head(pinky[0]) - p.head(index[0]);
            let n = d.cross(knuckles).normalize_or_zero();
            let w = p.head(hand);
            let tips = (p.tail(middle[2]) - w) + (p.tail(thumb[2]) - w);
            if n.dot(tips) >= 0.0 { n } else { -n }
        };
        let n = palm_side(p);
        p.twist(hand, n, palm);
        let n = palm_side(p);
        // Griff quer unter der Handfläche nahe den Fingerwurzeln, Hautdicke plus Griffhalbmesser
        let w = p.head(hand);
        // (der Handknochen selbst ist kurz; die Mittelhand reicht bis zu den Fingerwurzeln)
        let grip = w.lerp(p.head(middle[0]), 0.65) + n * 0.03;
        grips[k] = grip;
        for (f, chain) in b.fingers[k].iter().enumerate() {
            let angles: [f32; 3] = if f == 4 {
                [0.25, 0.5, 0.6]
            } else {
                [1.0, 1.15, 0.9]
            };
            for (seg, &angle) in chain.iter().zip(&angles) {
                if angle > 0.0 {
                    let h = p.head(*seg);
                    p.bend_toward(*seg, Vec3::new(h.x, grip.y, grip.z), angle);
                }
            }
        }
    }
    RideFit {
        hip,
        bottom_bracket,
        crank,
        crank_angle: CRANK_ANGLE,
        pedals,
        grips,
        wheel_radius,
    }
}

#[derive(Clone, Copy)]
struct DualQuat {
    r: Quat,
    d: Quat,
}

fn to_dq(m: &Mat4) -> DualQuat {
    let (_, r, t) = m.to_scale_rotation_translation();
    let d = Quat::from_xyzw(t.x, t.y, t.z, 0.0) * r * 0.5;
    DualQuat { r, d }
}

/// Verformt Punkte und Normalen mit Dual-Quaternion-Skinning.
pub(crate) fn skin_dq(
    m: &[Mat4],
    positions: &[Vec3],
    normals: &[Vec3],
    joints: &[[u16; 4]],
    weights: &[[f32; 4]],
) -> (Vec<Vec3>, Vec<Vec3>) {
    let dq: Vec<DualQuat> = m.iter().map(to_dq).collect();
    let mut out_p = Vec::with_capacity(positions.len());
    let mut out_n = Vec::with_capacity(positions.len());
    for i in 0..positions.len() {
        let (jj, ww) = (joints[i], weights[i]);
        let first = dq[jj[0] as usize].r;
        let mut r = Quat::from_xyzw(0.0, 0.0, 0.0, 0.0);
        let mut d = r;
        for k in 0..4 {
            if ww[k] <= 0.0 {
                continue;
            }
            let q = dq[jj[k] as usize];
            let w = if q.r.dot(first) < 0.0 { -ww[k] } else { ww[k] };
            r += q.r * w;
            d += q.d * w;
        }
        let len = r.length();
        let (r, d) = (r * (1.0 / len), d * (1.0 / len));
        let rv = Vec3::new(r.x, r.y, r.z);
        let dv = Vec3::new(d.x, d.y, d.z);
        let t = 2.0 * (r.w * dv - d.w * rv + rv.cross(dv));
        out_p.push(r * positions[i] + t);
        out_n.push((r * normals[i]).normalize_or_zero());
    }
    (out_p, out_n)
}
