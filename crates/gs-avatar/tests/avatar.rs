use glam::Vec3;
use gs_avatar::{Sdf, build_mannequin};
use std::time::Instant;

#[test]
fn puppe_hat_vollstaendiges_skelett_mit_normierten_gewichten() {
    let a = build_mannequin();
    let skin = a.skin.as_ref().unwrap();
    assert_eq!(skin.bones.len(), 17);
    for w in &skin.weights {
        assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-4);
    }
}

#[test]
fn abstandsfeld_innen_negativ_aussen_positiv() {
    let a = build_mannequin();
    let t0 = Instant::now();
    let sdf = Sdf::for_avatar(&a);
    println!(
        "SDF {:?} Zellen in {} ms, {} Dreiecke",
        sdf.dims,
        t0.elapsed().as_millis(),
        a.indices.len() / 3
    );
    let v = |x: f32, y: f32, z: f32| sdf.value(Vec3::new(x, y, z));
    assert!(v(0.0, 1.29, 0.0) < 0.0, "Brustmitte");
    assert!(v(0.165, 1.41, 0.0) < 0.0, "Schulter");
    assert!(v(0.25, 1.15, 0.0) > 0.02, "zwischen Rumpf und Arm");
    assert!(v(0.0, 1.29, 0.3) > 0.02, "vor der Brust");
    assert!(v(0.0, 1.29, 0.105).abs() < 0.006, "Brustoberfläche");
    assert!((v(0.0, 1.29, 0.13) - 0.025).abs() < 0.005);
    assert!(v(0.0, 0.5, 0.0) > 0.0, "zwischen den Beinen");
}
