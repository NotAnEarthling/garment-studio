//! Menschenfigur aus den MakeHuman/MPFB-Daten: Maße, Skelett, Posen, Kollision.

use glam::{Mat4, Vec3};
use gs_avatar::human::{Figure, HumanParams, Measure, Pose, build_human};
use gs_avatar::{AvatarData, Sdf, SurfaceKind};
use std::time::Instant;

fn bone_pos(a: &AvatarData, name: &str) -> Vec3 {
    let b = a
        .skin
        .as_ref()
        .unwrap()
        .bones
        .iter()
        .find(|b| b.name == name)
        .unwrap();
    Mat4::from_cols_array(&b.inverse_bind)
        .inverse()
        .w_axis
        .truncate()
}

#[test]
fn grundfiguren_erreichen_ihre_sollmasse() {
    for f in Figure::ALL {
        let p = HumanParams::preset(f);
        let t = Instant::now();
        let h = build_human(&p);
        println!("{}: {} ms", f.label(), t.elapsed().as_millis());
        for (m, goal) in &p.measurements {
            let got = h.measured[m];
            println!("  {}: soll {goal:.1}, ist {got:.1}", m.label());
            assert!(
                (got - goal).abs() < 0.6,
                "{} {}: {got} statt {goal}",
                f.label(),
                m.label()
            );
        }
        // plausible übrige Maße (cm)
        let between = |m: Measure, lo: f32, hi: f32| {
            let v = h.measured[&m];
            assert!((lo..=hi).contains(&v), "{} {}: {v}", f.label(), m.label());
        };
        between(Measure::Neck, 25.0, 45.0);
        between(Measure::Inseam, 60.0, 95.0);
        between(Measure::ArmLength, 40.0, 65.0);
        between(Measure::Thigh, 38.0, 70.0);
    }
}

#[test]
fn einzelnes_mass_folgt_dem_regler() {
    let mut p = HumanParams::preset(Figure::Woman);
    for (m, v) in [
        (Measure::Waist, 78.0),
        (Measure::Thigh, 60.0),
        (Measure::Neck, 33.0),
        (Measure::Inseam, 82.0),
    ] {
        p.measurements.insert(m, v);
    }
    let h = build_human(&p);
    for (m, v) in &p.measurements {
        assert!(
            (h.measured[m] - v).abs() < 0.8,
            "{}: {} statt {v}",
            m.label(),
            h.measured[m]
        );
    }
}

#[test]
fn skelett_hat_53_knochen_mit_normierten_gewichten() {
    let a = build_human(&HumanParams::preset(Figure::Man)).avatar;
    let skin = a.skin.as_ref().unwrap();
    assert_eq!(skin.bones.len(), 53);
    assert_eq!(skin.joints.len(), a.positions.len());
    for (w, j) in skin.weights.iter().zip(&skin.joints) {
        assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        assert!(j.iter().all(|&j| (j as usize) < 53));
    }
    // Eltern vor Kindern nicht nötig, aber jede Kette endet an der Wurzel
    for b in &skin.bones {
        let mut p = b.parent;
        let mut n = 0;
        while let Some(q) = p {
            p = skin.bones[q].parent;
            n += 1;
            assert!(n < 60);
        }
    }
    // Bindematrizen und lokale Lagen passen zusammen: Welt = Eltern-Welt · lokal
    let world = |i: usize| Mat4::from_cols_array(&skin.bones[i].inverse_bind).inverse();
    for (i, b) in skin.bones.iter().enumerate() {
        let local = Mat4::from_scale_rotation_translation(
            b.scale.into(),
            glam::Quat::from_array(b.rotation),
            b.translation.into(),
        );
        let expect = match b.parent {
            Some(p) => world(p) * local,
            None => local,
        };
        assert!(expect.abs_diff_eq(world(i), 1e-4), "Knochen {}", b.name);
    }
    // Füße auf dem Boden, Kopf oben, linke Seite bei +x
    let min_y = a
        .positions
        .iter()
        .map(|p| p.y)
        .fold(f32::INFINITY, f32::min);
    assert!(min_y.abs() < 1e-4);
    assert!(bone_pos(&a, "head").y > 1.5);
    assert!(bone_pos(&a, "upperarm_l").x > 0.1 && bone_pos(&a, "upperarm_r").x < -0.1);
    assert!(a.parts.iter().any(|p| p.kind == SurfaceKind::Eye));
}

#[test]
fn posen_bewegen_arme_und_beine() {
    let mut p = HumanParams::preset(Figure::Woman);
    let mut h = build_human(&p);
    let rest_hand = bone_pos(&h.avatar, "hand_l");
    let forearm = |a: &AvatarData| bone_pos(a, "hand_l").distance(bone_pos(a, "lowerarm_l"));
    let rest_forearm = forearm(&h.avatar);
    let rest_height = h.avatar.positions.iter().map(|p| p.y).fold(0.0, f32::max);
    for pose in Pose::ALL {
        p.pose = pose;
        h.repose(&p);
        let a = &h.avatar;
        let (sh, hand) = (bone_pos(a, "upperarm_l"), bone_pos(a, "hand_l"));
        let top = a.positions.iter().map(|p| p.y).fold(0.0, f32::max);
        let min_y = a
            .positions
            .iter()
            .map(|p| p.y)
            .fold(f32::INFINITY, f32::min);
        println!("{}: Hand {hand:.2}, Scheitel {top:.2}", pose.label());
        if pose == Pose::Cycling {
            // auf dem Fahrrad: Füße auf den Pedalen über dem Boden
            assert!(min_y > 0.03 && min_y < 0.3, "Füße bei {min_y}");
        } else {
            assert!(min_y.abs() < 1e-4, "steht auf dem Boden");
        }
        match pose {
            Pose::APose => assert!(hand.distance(rest_hand) < 1e-4),
            Pose::TPose => assert!((hand.y - sh.y).abs() < 0.03 && hand.x > sh.x + 0.4),
            Pose::Relaxed => assert!(hand.y < sh.y - 0.45 && (hand.x - sh.x).abs() < 0.2),
            Pose::Sitting => assert!(top < rest_height - 0.3),
            Pose::Cycling => assert!(hand.z > sh.z + 0.3 && top < rest_height),
            Pose::HandsOnHips => {
                let hip = bone_pos(a, "thigh_l");
                assert!((hand.y - hip.y).abs() < 0.2 && hand.x > hip.x);
            }
            Pose::Walking => {
                let (l, r) = (bone_pos(a, "foot_l"), bone_pos(a, "foot_r"));
                assert!(l.z - r.z > 0.2, "linker Fuß vorn");
            }
        }
        // Posen sind starre Drehungen: Knochenlängen bleiben
        assert!((forearm(a) - rest_forearm).abs() < 1e-4);
    }
}

#[test]
fn abstandsfeld_der_menschenfigur() {
    let a = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let t = Instant::now();
    let sdf = Sdf::for_avatar(&a);
    println!(
        "Abstandsfeld {:?} in {} ms",
        sdf.dims,
        t.elapsed().as_millis()
    );
    let pelvis = bone_pos(&a, "pelvis");
    let chest = bone_pos(&a, "spine_03");
    // Das Feld ist auf ±3 Zellen (2,4 cm) begrenzt
    assert!(sdf.value(pelvis) < -0.02, "Becken innen");
    assert!(sdf.value(chest) < -0.02, "Brustkorb innen");
    assert!(
        sdf.value(chest + Vec3::new(0.0, 0.0, 0.4)) > 0.02,
        "vor der Brust"
    );
    assert!(
        sdf.value(Vec3::new(0.0, 0.4, 0.0)) > 0.01,
        "zwischen den Knien"
    );
    // Oberfläche: Punkte des Netzes liegen auf der Nullfläche
    let mut worst = 0f32;
    for p in a.positions.iter().step_by(97) {
        worst = worst.max(sdf.value(*p).abs());
    }
    assert!(worst < 0.008, "Oberfläche {worst}");
}

#[test]
fn einstellungen_als_json() {
    let mut p = HumanParams::preset(Figure::ManStrong);
    p.pose = Pose::Walking;
    let s = serde_json::to_string(&p).unwrap();
    let back: HumanParams = serde_json::from_str(&s).unwrap();
    assert_eq!(p, back);
}

#[test]
fn konfektionsgroessen_werden_erreicht_und_erkannt() {
    use gs_avatar::human::SizeSystem;
    for (system, size, figure) in [
        (SizeSystem::Women, 42, Figure::Woman),
        (SizeSystem::Men, 54, Figure::Man),
        (SizeSystem::Children, 134, Figure::Child),
    ] {
        let mut p = HumanParams::preset(figure);
        p.measurements.extend(system.measures(size).unwrap());
        let h = build_human(&p);
        for (m, goal) in system.measures(size).unwrap() {
            let got = h.measured[&m];
            println!(
                "{} {size} {}: soll {goal}, ist {got:.1}",
                system.label(),
                m.label()
            );
            assert!(
                (got - goal).abs() < 1.0,
                "{} {size} {}",
                system.label(),
                m.label()
            );
        }
        assert_eq!(system.nearest(&h.measured), size);
        assert_eq!(SizeSystem::for_body(p.gender, p.age), system);
    }
    // die Grundfiguren entsprechen ihren Größen
    let h = build_human(&HumanParams::preset(Figure::WomanCurvy));
    assert_eq!(SizeSystem::Women.nearest(&h.measured), 44);
}

#[test]
fn haar_brauen_und_lippen_sind_aufgemalt() {
    let mut p = HumanParams::preset(Figure::Woman);
    p.hair_rgb = [30, 26, 24];
    let a = build_human(&p).avatar;
    let colors = a.colors.as_ref().unwrap();
    let head = bone_pos(&a, "head");
    let near = |c: &[u8; 4], rgb: [u8; 3]| (0..3).all(|k| (c[k] as i32 - rgb[k] as i32).abs() < 40);
    let hair = colors.iter().filter(|c| near(c, p.hair_rgb)).count();
    println!("Haarpunkte {hair}");
    assert!(hair > 500);
    // Lippen: rötlicher als die Haut, vorn unterhalb der Nase
    let lips = a
        .positions
        .iter()
        .zip(colors)
        .filter(|(q, c)| {
            q.z > 0.08 && q.y > head.y - 0.06 && q.y < head.y && c[0] as i32 - c[1] as i32 > 55
        })
        .count();
    println!("Lippenpunkte {lips}");
    assert!(lips > 20);
    // ohne Haar keine Haarfarbe
    p.hair = false;
    let a = build_human(&p).avatar;
    let hair = a
        .colors
        .as_ref()
        .unwrap()
        .iter()
        .filter(|c| near(c, p.hair_rgb))
        .count();
    assert!(hair < 200, "nur Brauen: {hair}");
}

#[test]
fn brustwarzen_sind_weggeformt() {
    // vorderster Punkt um die Brustwarze mit und ohne Unterwäsche: beide Male geglättet
    let front = |underwear: bool| {
        let mut p = HumanParams::preset(Figure::Woman);
        p.underwear = underwear;
        let a = build_human(&p).avatar;
        let n = a.parts[0].first_index as usize
            ..(a.parts[0].first_index + a.parts[0].index_count) as usize;
        a.indices[n]
            .iter()
            .map(|&i| a.positions[i as usize])
            .filter(|q| q.x > 0.09 && q.x < 0.12 && q.y > 1.21 && q.y < 1.25)
            .max_by(|a, b| a.z.total_cmp(&b.z))
            .unwrap()
    };
    let (bare, covered) = (front(false), front(true));
    println!("vorn ohne {bare:?}, mit Oberteil {covered:?}");
    assert!((bare.z - covered.z).abs() < 0.0005);
}

#[test]
fn slip_schnuert_nicht_ein() {
    // Der Slip wird leicht geglättet (Stoff überspannt Mulden). Die Glättung darf den Körper
    // nicht schrumpfen lassen, sonst steht die Haut am Bund und an den Beinausschnitten über.
    let body = |underwear: bool| {
        let mut p = HumanParams::preset(Figure::Woman);
        p.underwear = underwear;
        build_human(&p).avatar
    };
    let (bare, covered) = (body(false), body(true));
    assert_eq!(bare.positions.len(), covered.positions.len());
    let n = bare.parts[0].first_index as usize
        ..(bare.parts[0].first_index + bare.parts[0].index_count) as usize;
    let mut ids: Vec<u32> = bare.indices[n.clone()].to_vec();
    ids.sort_unstable();
    ids.dedup();
    // Verschiebung entlang der Flächennormale, Rumpf und Oberschenkel
    let mut normals = vec![Vec3::ZERO; bare.positions.len()];
    for t in bare.indices[n.clone()].chunks_exact(3) {
        let [a, b, c] = [0, 1, 2].map(|k| bare.positions[t[k] as usize]);
        let f = (b - a).cross(c - a);
        for &i in t {
            normals[i as usize] += f;
        }
    }
    let (mut sum, mut count, mut worst, mut at) = (0.0f32, 0, 0.0f32, Vec3::ZERO);
    for i in ids {
        let (a, b) = (bare.positions[i as usize], covered.positions[i as usize]);
        if a.distance(b) < 1e-5 || a.y < 0.6 || a.y > 1.05 || a.x.abs() > 0.22 {
            continue;
        }
        let d = (b - a).dot(normals[i as usize].normalize_or_zero());
        sum += d;
        count += 1;
        if d < worst {
            (worst, at) = (d, a);
        }
    }
    let mean = sum / count.max(1) as f32;
    println!(
        "{count} Punkte verschoben: mittel {:.2} mm, tiefste Stelle {:.2} mm bei {at:?}",
        mean * 1000.0,
        worst * 1000.0
    );
    assert!(
        mean > -0.5e-3,
        "Slip schnürt im Mittel {:.2} mm ein",
        -mean * 1000.0
    );
    // örtlich darf eine Spitze (Schamhügel) ein paar Millimeter flacher werden, wie unter Stoff
    assert!(
        worst > -5e-3,
        "Slip drückt bis {:.2} mm ein",
        -worst * 1000.0
    );
}

/// Dieselben Maße ergeben bitgleich dieselbe Figur. Hash-Reihenfolge darf die Rundung nicht
/// beeinflussen, sonst schwanken alle Simulationen auf der Figur von Lauf zu Lauf.
#[test]
fn figur_ist_bitgleich_wiederholbar() {
    let p = HumanParams::preset(Figure::Woman);
    let bits = |a: &AvatarData| -> Vec<u32> {
        a.positions
            .iter()
            .flat_map(|v| v.to_array())
            .map(f32::to_bits)
            .collect()
    };
    let first = bits(&build_human(&p).avatar);
    for _ in 0..3 {
        assert!(bits(&build_human(&p).avatar) == first, "Figur weicht ab");
    }
}

/// Gehen nach gemittelten Messkurven: Schrittlänge wie bei Erwachsenen in normalem Tempo,
/// die Füße bleiben in jeder Phase am Boden (weder schweben noch tief einsinken).
#[test]
fn gang_hat_natuerliche_schrittlaenge_und_bodenkontakt() {
    for f in [
        gs_avatar::human::Figure::Woman,
        gs_avatar::human::Figure::Man,
    ] {
        let h = gs_avatar::human::build_human(&gs_avatar::human::HumanParams::preset(f));
        let stride = h.walk_stride();
        let cycle = h.walk_cycle(18);
        let lows: Vec<f32> = cycle
            .iter()
            .map(|p| p.iter().map(|v| v.y).fold(f32::INFINITY, f32::min))
            .collect();
        println!(
            "{f:?}: Doppelschritt {:.2} m, tiefster Punkt je Phase {:?} mm",
            stride,
            lows.iter()
                .map(|y| (y * 1000.0).round())
                .collect::<Vec<_>>()
        );
        // Rumpfhöhe: Mittel aller Punkte über dem Becken (hebt und senkt sich zweimal je
        // Doppelschritt um einige Zentimeter, ohne Sprünge)
        let trunk: Vec<f32> = cycle
            .iter()
            .map(|p| {
                let top: Vec<f32> = p.iter().map(|v| v.y).filter(|&y| y > 1.0).collect();
                top.iter().sum::<f32>() / top.len() as f32
            })
            .collect();
        println!(
            "{f:?}: Rumpfhöhe je Phase {:?} mm",
            trunk
                .iter()
                .map(|y| (y * 1000.0).round())
                .collect::<Vec<_>>()
        );
        let lift = trunk.iter().copied().fold(f32::MIN, f32::max)
            - trunk.iter().copied().fold(f32::MAX, f32::min);
        assert!((0.01..0.06).contains(&lift), "Auf und Ab {lift}");
        for k in 0..trunk.len() {
            let jump = (trunk[(k + 1) % trunk.len()] - trunk[k]).abs();
            assert!(jump < 0.015, "Sprung {jump} bei Phase {k}");
        }
        assert!((1.0..1.6).contains(&stride), "Doppelschritt {stride}");
        for y in lows {
            assert!(y.abs() < 0.02, "Fuß {:.1} mm vom Boden", y * 1000.0);
        }
    }
}

/// Animation zwischen zwei Haltungen: Anfang und Ende treffen die Haltungen genau, dazwischen
/// drehen die Arme (sie werden nicht auf der Sehne verkürzt) und die Füße bleiben am Boden.
#[test]
fn animation_dreht_die_gelenke_zwischen_den_haltungen() {
    let mut p = HumanParams::preset(Figure::Woman);
    let mut h = build_human(&p);
    let a_pose = h.avatar.positions.clone();
    let near = |pos: &[Vec3], target: Vec3| {
        (0..pos.len())
            .min_by(|&i, &j| pos[i].distance(target).total_cmp(&pos[j].distance(target)))
            .unwrap()
    };
    let hand = near(&a_pose, bone_pos(&h.avatar, "hand_l"));
    let shoulder = near(&a_pose, bone_pos(&h.avatar, "upperarm_l"));
    let reach = |pos: &[Vec3]| pos[hand].distance(pos[shoulder]);
    let frames = h.animation_bodies(&[(0.0, Pose::APose), (1.0, Pose::TPose)], 0.125);
    assert_eq!(frames.len(), 9);
    p.pose = Pose::TPose;
    h.repose(&p);
    let t_pose = &h.avatar.positions;
    let max_diff = |a: &[Vec3], b: &[Vec3]| {
        a.iter()
            .zip(b)
            .map(|(x, y)| x.distance(*y))
            .fold(0.0f32, f32::max)
    };
    assert!(max_diff(&frames[0], &a_pose) < 1e-3);
    assert!(max_diff(&frames[8], t_pose) < 1e-3);
    let r0 = reach(&a_pose);
    let mid = &frames[4];
    let lerp: Vec<Vec3> = a_pose
        .iter()
        .zip(t_pose)
        .map(|(x, y)| x.lerp(*y, 0.5))
        .collect();
    let r1 = reach(t_pose);
    println!(
        "Hand–Schulter: Anfang {r0:.3}, Ende {r1:.3}, Mitte {:.3}, gemischt auf der Sehne {:.3}",
        reach(mid),
        reach(&lerp)
    );
    // die Haut an der Schulter dehnt sich mit der Haltung; die Mitte liegt dazwischen
    let (lo, hi) = (r0.min(r1), r0.max(r1));
    assert!(
        reach(mid) > lo - 0.005 && reach(mid) < hi + 0.005,
        "Arm bleibt lang"
    );
    assert!(reach(&lerp) < lo - 0.02, "Probe: Sehne verkürzt");
    for f in &frames {
        let min_y = f.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        assert!(min_y.abs() < 2e-3, "Füße am Boden: {min_y}");
    }
    // gleichmäßig: kein Bild springt weiter als 1,5 × der mittlere Schritt
    let steps: Vec<f32> = frames.windows(2).map(|w| max_diff(&w[0], &w[1])).collect();
    let mean = steps.iter().sum::<f32>() / steps.len() as f32;
    assert!(steps.iter().all(|&s| s < 1.6 * mean), "{steps:?}");
}
