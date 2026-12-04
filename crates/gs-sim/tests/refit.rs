//! Kleidung folgt der Figur: Stoff, der schon auf einer Figur liegt, wird beim Wechsel von
//! Figur, Maßen oder Pose mitgeführt und dringt nicht in den neuen Körper ein.

use glam::Vec3;
use gs_avatar::Sdf;
use gs_avatar::human::{Figure, HumanParams, Pose, build_human};
use gs_model::presets::{skirt_project, tshirt_project};
use gs_sim::refit::{BodyBinding, RefitPlan, refit_solver, same_body_topology};
use gs_sim::*;
use std::time::Instant;

fn report(label: &str, setup: &SimSetup, x: &[[f32; 4]], sdf: &Sdf) -> Metrics {
    let m = metrics(setup, x, sdf);
    println!(
        "{label}: Naht mittel {:.3} mm, max {:.2} mm; Dehnung mittel {:.2} %, max {:.1} %; kleinster Körperabstand {:.2} mm; in der Figur: {}",
        m.seam_mean * 1000.0,
        m.seam_max * 1000.0,
        m.strain_mean * 100.0,
        m.strain_max * 100.0,
        m.min_body_dist * 1000.0,
        m.inside
    );
    m
}

#[test]
fn bindung_bildet_auf_derselben_figur_auf_sich_selbst_ab() {
    let h = build_human(&HumanParams::preset(Figure::Woman));
    let a = &h.avatar;
    // Punkte in 1 cm Abstand vor der Körperoberfläche
    let normals = a.normals();
    let pts: Vec<Vec3> = (0..a.positions.len())
        .step_by(97)
        .map(|i| a.positions[i] + normals[i] * 0.01)
        .collect();
    let b = BodyBinding::bind(&a.positions, &a.indices, None, &pts);
    let back = b.apply(&a.positions, &a.indices);
    let err = pts
        .iter()
        .zip(&back)
        .map(|(p, q)| p.distance(*q))
        .fold(0.0f32, f32::max);
    println!("größter Fehler {:.4} mm", err * 1000.0);
    assert!(err < 1e-4);
    for d in b.distance() {
        assert!(d <= 0.0101, "Abstand {d}");
    }
}

#[test]
fn menschenfiguren_haben_dasselbe_netz() {
    let a = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let mut p = HumanParams::preset(Figure::ManStrong);
    p.pose = Pose::Sitting;
    let b = build_human(&p).avatar;
    assert!(same_body_topology(&a, &b));
    assert!(!same_body_topology(&a, &gs_avatar::build_mannequin()));
    let plan = RefitPlan::new(&a, &b).unwrap();
    println!("{} Stufen", plan.stages());
    assert!(plan.stages() > 1 && plan.stages() <= gs_sim::refit::REFIT_MAX_STAGES);
}

/// Shirt auf Frau Gr. 38 simulieren, dann auf andere Figur/Pose wechseln.
fn drape_then_change(
    project: &gs_model::Project,
    from: &HumanParams,
    to: &HumanParams,
) -> (Metrics, Metrics) {
    let old = build_human(from).avatar;
    let new = build_human(to).avatar;
    let sdf_old = Sdf::for_avatar(&old);
    let prep = prepare_simulation(project, &old);
    let mut s = CpuSolver::new(prep.setup.clone(), sdf_old.clone());
    s.step(120, 1.0 / 60.0);
    report("vorher", &prep.setup, s.x(), &sdf_old);

    // Ohne Mitführen: der neue Körper wächst durch den Stoff
    let sdf_new = Sdf::for_avatar(&new);
    let naive = report(
        "neue Figur, Stoff unverändert",
        &prep.setup,
        s.x(),
        &sdf_new,
    );

    let t0 = Instant::now();
    let sdf = refit_solver(&mut s, &prep.setup, &old, &new, 6, 30).expect("gleiches Netz");
    let x = s.positions();
    let m = report(
        &format!("mitgeführt ({} ms)", t0.elapsed().as_millis()),
        &prep.setup,
        &x,
        &sdf,
    );
    // gegen das Standardfeld der neuen Figur prüfen
    let m2 = metrics(&prep.setup, &x, &sdf_new);
    assert_eq!(m.inside, m2.inside);
    (naive, m)
}

fn check(m: &Metrics) {
    check_with(m, 0.004, 0.03);
}

/// Wie [`check`], mit eigenen Grenzen für die größte Nahtlücke (m) und die mittlere Dehnung.
fn check_with(m: &Metrics, seam_max: f32, strain_mean: f32) {
    assert!(m.seam_mean < 0.001, "Naht mittel");
    assert!(
        m.seam_max < seam_max,
        "Naht max {:.2} mm",
        m.seam_max * 1000.0
    );
    assert!(
        m.strain_mean < strain_mean,
        "Dehnung {:.2} %",
        m.strain_mean * 100.0
    );
    assert_eq!(m.inside, 0, "Punkte in der Figur");
}

#[test]
fn shirt_folgt_groesserer_figur() {
    let (naive, m) = drape_then_change(
        &tshirt_project(),
        &HumanParams::preset(Figure::Woman),
        &HumanParams::preset(Figure::WomanCurvy),
    );
    assert!(naive.inside > 50, "der Wechsel ist ohne Mitführen sichtbar");
    check(&m);
}

#[test]
fn shirt_folgt_der_pose() {
    let from = HumanParams::preset(Figure::Man);
    let mut to = from.clone();
    to.pose = Pose::Walking;
    let (_, m) = drape_then_change(&tshirt_project(), &from, &to);
    check(&m);
}

#[test]
fn rock_folgt_beim_hinsetzen() {
    let from = HumanParams::preset(Figure::Woman);
    let mut to = from.clone();
    to.pose = Pose::Sitting;
    let (_, m) = drape_then_change(&skirt_project(), &from, &to);
    // Ohne Stuhl hängt das Rückenteil frei und zieht an den Seitennähten; je nach Plattform
    // (Rundung, Reihenfolge der Threads) klafft dort die größte Naht 4 bis 5 mm. Der enge
    // Rock liegt im Sitzen straff auf Hüfte und Oberschenkeln; mit 3 mm Hautzuschlag
    // (`Sdf::AVATAR_SKIN`) dehnt er sich im Mittel gut 3 % (Kantenlänge). Gemessen wird die
    // Fadendehnung der Membran; ohne die Kantenfedern, die Schub mit sperrten, gibt der Stoff
    // im Sitzen etwas mehr nach (Linux 4,42 %).
    check_with(&m, 0.006, 0.045);
}

/// Versuchsaufbau (nicht in CI): Stufen einzeln ausgeben.
#[test]
#[ignore]
fn versuch_stufen() {
    let from = HumanParams::preset(Figure::Man);
    let mut to = from.clone();
    to.pose = Pose::Walking;
    let old = build_human(&from).avatar;
    let new = build_human(&to).avatar;
    let project = tshirt_project();
    let prep = prepare_simulation(&project, &old);
    let mut s = CpuSolver::new(prep.setup.clone(), Sdf::for_avatar(&old));
    let cache = std::env::temp_dir().join("gs-refit-cache.bin");
    if let Ok(b) = std::fs::read(&cache) {
        let x: Vec<[f32; 4]> = bytemuck_cast(&b);
        s.set_positions(&x);
        s.set_time(2.0);
    } else {
        s.step(120, 1.0 / 60.0);
        let b: Vec<u8> = s
            .x()
            .iter()
            .flatten()
            .flat_map(|f| f.to_le_bytes())
            .collect();
        std::fs::write(&cache, b).unwrap();
    }
    let plan = RefitPlan::new(&old, &new).unwrap();
    let nb = gs_sim::refit::cloth_neighbors(&prep.setup);
    let fps: usize = std::env::var("FPS")
        .map(|v| v.parse().unwrap())
        .unwrap_or(6);
    for k in 1..=plan.stages() {
        let x = s.positions();
        let moved = plan.carry(k, &x, &nb);
        let sdf = plan.sdf(k);
        s.set_body(&sdf);
        report(&format!("Stufe {k} mitgeführt"), &prep.setup, &moved, &sdf);
        s.set_positions(&moved);
        s.step(fps, 1.0 / 60.0);
        report(&format!("Stufe {k} gerechnet"), &prep.setup, s.x(), &sdf);
    }
    let sdf = plan.sdf(plan.stages());
    for _ in 0..3 {
        s.step(20, 1.0 / 60.0);
        report("nachlaufen", &prep.setup, s.x(), &sdf);
    }
    let x = s.x();
    let mut worst: Vec<(f32, Vec3)> = prep
        .setup
        .pairs
        .iter()
        .zip(&prep.setup.params)
        .filter(|(_, p)| ConstraintKind::from_f32(p[2]) == ConstraintKind::Stretch)
        .map(|([a, b], p)| {
            let (pa, pb) = (
                Vec3::from_slice(&x[*a as usize]),
                Vec3::from_slice(&x[*b as usize]),
            );
            ((pa.distance(pb) - p[0]) / p[0], pa)
        })
        .collect();
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    for w in &worst[..8] {
        println!("Dehnung {:.0} % bei {:?}", w.0 * 100.0, w.1);
    }
    let inside: Vec<Vec3> = x
        .iter()
        .map(|p| Vec3::from_slice(p))
        .filter(|p| sdf.value(*p) < 0.0)
        .collect();
    println!("innen: {inside:?}");
}

fn bytemuck_cast(b: &[u8]) -> Vec<[f32; 4]> {
    b.chunks_exact(16)
        .map(|c| {
            let f = |i: usize| f32::from_le_bytes(c[i * 4..i * 4 + 4].try_into().unwrap());
            [f(0), f(1), f(2), f(3)]
        })
        .collect()
}

#[test]
#[ignore]
fn versuch_direkt() {
    let mut p = HumanParams::preset(Figure::Man);
    p.pose = Pose::Walking;
    let a = build_human(&p).avatar;
    let sdf = Sdf::for_avatar(&a);
    let prep = prepare_simulation(&tshirt_project(), &a);
    let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
    s.step(150, 1.0 / 60.0);
    report("direkt auf Gehen", &prep.setup, s.x(), &sdf);
}

/// Auf der GPU: Feld tauschen, Positionen setzen und Zeit setzen wirken wie auf der CPU.
#[test]
fn gpu_fuehrt_den_stoff_mit() {
    let ctx = match GpuContext::new_headless() {
        Ok(c) => c,
        Err(e) => {
            assert!(
                std::env::var("GS_REQUIRE_GPU").is_err(),
                "GPU verlangt: {e}"
            );
            println!("übersprungen: {e}");
            return;
        }
    };
    let old = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let new = build_human(&HumanParams::preset(Figure::WomanCurvy)).avatar;
    let plan = RefitPlan::new(&old, &new).unwrap();
    let prep = prepare_simulation(&tshirt_project(), &old);
    let mut s = GpuSolver::new(&ctx, prep.setup.clone(), &plan.sdf(0)).expect("GPU-Solver");
    s.step(120, 1.0 / 60.0);
    report("vorher", &prep.setup, &s.positions(), &plan.sdf(0));
    // anderes Gitter wird abgelehnt
    assert!(!s.set_body(&Sdf::for_avatar(
        &build_human(&HumanParams::preset(Figure::Child)).avatar
    )));
    let sdf = refit_solver(&mut s, &prep.setup, &old, &new, 4, 20).expect("gleiches Gitter");
    let m = report("GPU mitgeführt", &prep.setup, &s.positions(), &sdf);
    check(&m);
}

/// Rock in A-Pose simulieren, dann hinsetzen: der Stuhl hebt sich von unten in seine Lage,
/// das Rückenteil liegt danach auf der Sitzfläche statt durch sie hindurch zu hängen.
#[test]
fn rock_liegt_auf_dem_stuhl() {
    use gs_avatar::human::SeatFit;
    use gs_avatar::props::{prop_for, scene_sdf};
    use gs_sim::refit::refit_solver_with;
    let from = HumanParams::preset(Figure::Woman);
    let mut to = from.clone();
    to.pose = Pose::Sitting;
    let old = build_human(&from).avatar;
    let human = build_human(&to);
    let chair = prop_for(&human).expect("Stuhl");
    let Some(SeatFit::Chair(fit)) = human.seat else {
        panic!("Sitzmaße fehlen");
    };
    let prep = prepare_simulation(&skirt_project(), &old);
    let mut s = CpuSolver::new(prep.setup.clone(), Sdf::for_avatar(&old));
    s.step(120, 1.0 / 60.0);
    let plan = RefitPlan::new(&old, &human.avatar)
        .unwrap()
        .with_prop(Some(chair.clone()));
    assert!(plan.prop_lift(plan.stages()) == Some(0.0));
    refit_solver_with(&mut s, &prep.setup, plan, 6, 60).expect("Gitter");
    let field = scene_sdf(&human.avatar, Some(&chair));
    let x = s.positions();
    let m = report("auf dem Stuhl", &prep.setup, &x, &field);
    // Wie `check`, nur die größte Nahtlücke großzügiger: Seitennähte werden zwischen
    // Oberschenkel und Sitzfläche eingeklemmt (Linux 3,8 mm, Windows 5,1 mm).
    assert!(m.seam_mean < 0.001, "Naht mittel");
    assert!(m.seam_max < 0.007, "Naht max");
    // straff über Oberschenkel und Sitzfläche, mit 3 mm Hautzuschlag knapp 4 %. Der Wert
    // ist empfindlich gegen Rundung: vor der festen Reihenfolge in der Figurunterteilung
    // streute er von Lauf zu Lauf zwischen 3,4 und 4,1 %; jetzt ist er fest (Linux 4,08 %),
    // kann aber auf anderen Plattformen (andere Rundung in sin/pow) etwas abweichen.
    assert!(
        m.strain_mean < 0.045,
        "Dehnung {:.2} %",
        m.strain_mean * 100.0
    );
    assert_eq!(m.inside, 0, "Punkte in Figur oder Stuhl");
    // Sitzfläche: Oberkante und Grundriss aus dem Stuhl
    let seat: Vec<Vec3> = chair
        .collision_points()
        .filter(|p| (p.x - fit.hip.x).abs() < 0.05 && p.y < fit.hip.y && p.y > fit.hip.y - 0.2)
        .collect();
    let top = seat.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
    let (z0, z1) = seat
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), p| {
            (a.min(p.z), b.max(p.z))
        });
    let over =
        |p: &[f32; 4]| (p[0] - fit.hip.x).abs() < 0.2 && p[2] > z0 + 0.02 && p[2] < z1 - 0.02;
    let below = x
        .iter()
        .filter(|p| over(p) && p[1] < top - 0.01 && p[1] > top - 0.3)
        .count();
    let resting = x
        .iter()
        .filter(|p| over(p) && (p[1] - top).abs() < 0.02)
        .count();
    println!("Sitzfläche bei {top:.3} m: {resting} Punkte liegen auf, {below} darunter");
    assert_eq!(below, 0, "Stoff unter der Sitzfläche");
    assert!(resting > 20, "Rock liegt auf");
}
