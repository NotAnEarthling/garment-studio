use glam::{Mat4, Vec3};
use gs_avatar::human::{Figure, HumanParams, Pose, SeatFit, build_human};
use gs_avatar::props::{PropKind, prop_for, scene_sdf};
use gs_avatar::{AvatarData, Sdf};

/// Weltlage des Kopfes von Knochen `name` (aus der inversen Bindematrix).
fn joint(a: &AvatarData, name: &str) -> Vec3 {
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
        .transform_point3(Vec3::ZERO)
}

fn human(f: Figure, pose: Pose) -> gs_avatar::human::Human {
    let mut p = HumanParams::preset(f);
    p.pose = pose;
    build_human(&p)
}

#[test]
fn stuhl_traegt_die_sitzende_figur() {
    for f in [Figure::Woman, Figure::Man, Figure::WomanCurvy] {
        let h = human(f, Pose::Sitting);
        let prop = prop_for(&h).expect("Stuhl");
        assert_eq!(prop.kind, PropKind::Chair);
        let body = Sdf::for_avatar(&h.avatar);
        let d: Vec<f32> = prop.collision_points().map(|p| body.value(p)).collect();
        let min = d.iter().copied().fold(f32::INFINITY, f32::min);
        println!(
            "{f:?}: kleinster Abstand Stuhl–Körper {:.1} mm",
            min * 1000.0
        );
        // berührt fast, durchdringt nicht
        assert!(min > 0.0 && min < 0.02, "Abstand {min}");
        let floor = prop
            .positions
            .iter()
            .map(|p| p.y)
            .fold(f32::INFINITY, f32::min);
        assert!(floor.abs() < 1e-3, "Stuhlbeine bei {floor}");
    }
}

#[test]
fn fahrrad_passt_zur_figur() {
    for f in [Figure::Woman, Figure::Man, Figure::WomanCurvy] {
        let h = human(f, Pose::Cycling);
        let Some(SeatFit::Bicycle(r)) = h.seat else {
            panic!("keine Fahrradmaße");
        };
        let prop = prop_for(&h).expect("Fahrrad");
        assert_eq!(prop.kind, PropKind::Bicycle);
        // Räder auf dem Boden
        let floor = prop
            .positions
            .iter()
            .map(|p| p.y)
            .fold(f32::INFINITY, f32::min);
        assert!(floor.abs() < 2e-3, "Räder bei {floor}");
        // Fußballen über den Pedalen
        for (k, side) in ["l", "r"].iter().enumerate() {
            let ball = joint(&h.avatar, &format!("ball_{side}"));
            let d = ball.distance(r.pedals[k]);
            println!("{f:?} Fuß {side}: {:.1} cm vom Pedal", d * 100.0);
            assert!(d < 0.08, "Fuß {side} {d}");
            let wrist = joint(&h.avatar, &format!("hand_{side}"));
            let g = wrist.distance(r.grips[k]);
            assert!(g < 0.12, "Hand {side} {g}");
        }
        // Sattel und Rahmen durchdringen den Körper nicht (Griffe ausgenommen)
        let body = Sdf::for_avatar(&h.avatar);
        let min = prop
            .collision_points()
            .filter(|p| p.y < r.grips[0].y - 0.06)
            .map(|p| body.value(p))
            .fold(f32::INFINITY, f32::min);
        println!("{f:?}: kleinster Abstand Rad–Körper {:.1} mm", min * 1000.0);
        assert!(min > -0.002 && min < 0.02, "Abstand {min}");
    }
}

#[test]
fn gemeinsames_feld_kennt_requisit() {
    let h = human(Figure::Woman, Pose::Sitting);
    let prop = prop_for(&h).unwrap();
    let sdf = scene_sdf(&h.avatar, Some(&prop));
    let Some(SeatFit::Chair(c)) = h.seat else {
        panic!()
    };
    // mitten in der Sitzfläche vor dem Körper: innen
    let top = prop
        .collision_points()
        .filter(|p| {
            p.y < c.hip.y && (p.x - c.hip.x).abs() < 0.05 && (p.z - c.hip.z - 0.1).abs() < 0.05
        })
        .map(|p| p.y)
        .fold(f32::NEG_INFINITY, f32::max);
    let inside = Vec3::new(c.hip.x + 0.2, top - 0.015, c.hip.z + 0.1);
    assert!(sdf.value(inside) < 0.0, "{}", sdf.value(inside));
    assert!(sdf.value(inside + Vec3::Y * 0.03) > 0.0);
}
