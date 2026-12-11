//! Auswertungskarten: Dehnung, Spannung, Druck und Passform.

use glam::Vec3;
use gs_avatar::Sdf;
use gs_mesh::build_garment_mesh;
use gs_model::Project;
use gs_model::presets::{empty_project, rectangle_piece};
use gs_sim::maps::*;
use gs_sim::*;

/// Tuch 500 × 500 mm (Kette entlang 2D-y) und sein Setup.
fn cloth() -> (Project, gs_mesh::GarmentMesh, SimSetup) {
    let mut project: Project = empty_project();
    project.pieces = vec![rectangle_piece("tuch", "Tuch", 500.0, 500.0, 0.0, 0.0)];
    let mesh = build_garment_mesh(&project);
    let initial: Vec<Vec3> = mesh
        .rest2d
        .iter()
        .map(|p| Vec3::new(p[0] as f32 / 1000.0, 2.0 + p[1] as f32 / 1000.0, 0.0))
        .collect();
    let setup = build_sim_setup(&project, &mesh, &initial);
    (project, mesh, setup)
}

#[test]
fn gleichmaessig_gedehntes_tuch_zeigt_dehnung_und_spannung() {
    let (project, mesh, setup) = cloth();
    let f = &project.fabrics[0];
    // 10 % in Kettrichtung (2D-y), Schuss unverändert
    let x: Vec<[f32; 4]> = mesh
        .rest2d
        .iter()
        .map(|p| {
            [
                p[0] as f32 / 1000.0,
                2.0 + 1.1 * p[1] as f32 / 1000.0,
                0.0,
                1.0,
            ]
        })
        .collect();
    let ev = evaluate(&setup, &x, &Sdf::empty(), 0.0);
    let thickness = f.thickness as f32 / 1000.0;
    // Spannung bis zur Dehngrenze linear: E·ε/Dicke; darüber steifer
    let expect = f.stretch_warp as f32 * 0.1 / thickness / 1000.0;
    for (t, s) in ev.strain.iter().enumerate() {
        if ev.area[t] == 0.0 {
            continue;
        }
        assert!((s[0] - 1.1).abs() < 1e-4, "Kette {}", s[0]);
        assert!((s[1] - 1.0).abs() < 1e-4, "Schuss {}", s[1]);
        // schräg: Länge von (1,1·k, s)/√2 = √(1,21 + 1)/√2
        let bias = ((1.21f32 + 1.0) / 2.0).sqrt();
        assert!((s[2] - bias).abs() < 1e-4 && (s[3] - bias).abs() < 1e-4);
        if f.stretch_limit >= 0.1 {
            assert!(
                (ev.stress[t] - expect).abs() < expect * 1e-3,
                "{} statt {expect} kPa",
                ev.stress[t]
            );
        } else {
            assert!(ev.stress[t] > expect);
        }
    }
    // Richtungen einzeln abschaltbar
    let t = (0..ev.area.len()).find(|&t| ev.area[t] > 0.0).unwrap();
    assert!((ev.strain_of(t, [false, true, false, false]) - 1.0).abs() < 1e-4);
    assert!((ev.strain_of(t, [true; 4]) - 1.1).abs() < 1e-4);
    // ohne Figur kein Druck und keine Passformstellen
    assert!(ev.pressure.iter().all(|p| *p == 0.0));
    let fit = ev.fit(&setup, &FitThresholds::default());
    assert_eq!((fit.cant_spots, fit.tight_spots), (0, 0));
}

/// Abstandsfeld eines senkrechten Zylinders mit Radius `r` um die y-Achse.
fn cylinder_sdf(r: f32) -> Sdf {
    let cell = 0.004;
    let origin = [-0.2, 1.8, -0.2];
    let dims = [101u32, 226, 101];
    let mut data = Vec::with_capacity((dims[0] * dims[1] * dims[2]) as usize);
    for k in 0..dims[2] {
        for _j in 0..dims[1] {
            for i in 0..dims[0] {
                let x = origin[0] + i as f32 * cell;
                let z = origin[2] + k as f32 * cell;
                data.push((x * x + z * z).sqrt() - r);
            }
        }
    }
    Sdf {
        origin,
        dims,
        cell,
        data,
        skin: 0.0,
    }
}

#[test]
fn druck_um_einen_zylinder_ist_zug_durch_radius() {
    let (project, mesh, setup) = cloth();
    let f = &project.fabrics[0];
    // Tuch quer (Schuss) um 5 % gedehnt einmal um einen Zylinder gelegt
    let stretch = 1.05f32;
    let radius = stretch * 0.5 / std::f32::consts::TAU;
    let offset = setup.contact[0][0] + setup.contact[0][2];
    let sdf = cylinder_sdf(radius - offset);
    let x: Vec<[f32; 4]> = mesh
        .rest2d
        .iter()
        .map(|p| {
            let a = p[0] as f32 / 1000.0 * stretch / radius;
            [
                radius * a.cos(),
                2.0 + p[1] as f32 / 1000.0,
                radius * a.sin(),
                1.0,
            ]
        })
        .collect();
    let ev = evaluate(&setup, &x, &sdf, 0.0);
    let tension = f.stretch_weft as f32 * (stretch - 1.0);
    let expect = tension / radius / 1000.0;
    // innen, fern von den Rändern des Tuchs
    let inner: Vec<f32> = mesh
        .rest2d
        .iter()
        .enumerate()
        .filter(|(_, p)| p[0] > 100.0 && p[0] < 400.0 && p[1] > 100.0 && p[1] < 400.0)
        .map(|(i, _)| {
            assert!(ev.contact[i], "Punkt {i} liegt nicht an");
            ev.pressure[i]
        })
        .collect();
    let mean = inner.iter().sum::<f32>() / inner.len() as f32;
    println!(
        "Druck innen {mean:.3} kPa, erwartet {expect:.3} kPa (Zug {tension:.1} N/m, Radius {:.1} mm)",
        radius * 1000.0
    );
    assert!(
        (mean - expect).abs() < expect * 0.05,
        "{mean} statt {expect} kPa"
    );
}

#[test]
fn flach_aufliegendes_tuch_drueckt_mit_seinem_gewicht() {
    let (project, mesh, setup) = cloth();
    let f = &project.fabrics[0];
    // Ebene y = 0 als Feld, Tuch liegt flach im Kontaktabstand darauf
    let offset = setup.contact[0][0] + setup.contact[0][2];
    let mut sdf = cylinder_sdf(1.0);
    sdf.origin = [-0.3, -0.1, -0.3];
    sdf.cell = 0.01;
    sdf.dims = [80, 20, 80];
    sdf.data = (0..80 * 20 * 80)
        .map(|n| -0.1 + ((n / 80) % 20) as f32 * sdf.cell)
        .collect();
    let x: Vec<[f32; 4]> = mesh
        .rest2d
        .iter()
        .map(|p| {
            [
                p[0] as f32 / 1000.0 - 0.25,
                offset,
                p[1] as f32 / 1000.0 - 0.25,
                1.0,
            ]
        })
        .collect();
    let ev = evaluate(&setup, &x, &sdf, 9.81);
    let expect = f.density as f32 / 1000.0 * 9.81 / 1000.0;
    let total_area: f32 = ev.area.iter().sum();
    let inner: Vec<f32> = mesh
        .rest2d
        .iter()
        .enumerate()
        .filter(|(_, p)| p[0] > 100.0 && p[0] < 400.0 && p[1] > 100.0 && p[1] < 400.0)
        .map(|(i, _)| ev.pressure[i])
        .collect();
    let mean = inner.iter().sum::<f32>() / inner.len() as f32;
    println!("Fläche {total_area:.4} m², Druck {mean:.6} kPa, erwartet {expect:.6} kPa");
    assert!(
        (mean - expect).abs() < expect * 0.1,
        "{mean} statt {expect}"
    );
}

#[test]
fn farbskala_laeuft_von_blau_nach_rot_und_blendet_unten_weiss_aus() {
    assert_eq!(map_color(1.0, false, 0.0), MAP_COLORS[7]);
    assert_eq!(map_color(0.0, false, 0.0), MAP_COLORS[0]);
    assert_eq!(map_color(0.0, false, 0.1), [250, 250, 250]);
    assert_eq!(map_color(0.05, true, 0.125), [250, 250, 250]);
    assert_eq!(map_color(0.3, true, 0.125), MAP_COLORS[2]);
    assert_eq!(map_color(f32::NAN, false, 0.0), MAP_COLORS[0]);
    let s = MapSettings::default();
    assert!((s.strain_top(0.05) - 1.2).abs() < 1e-6);
    let per = MapSettings {
        strain_per_fabric: true,
        ..s
    };
    assert!((per.strain_top(0.05) - 1.1).abs() < 1e-6);
}

/// Enges und weites T-Shirt auf der Frau: das enge drückt und spannt deutlich
/// mehr und hat Passformstellen, das weite keine. Die Auswertung ist bitgleich
/// wiederholbar.
#[test]
fn enges_tshirt_drueckt_mehr_als_weites() {
    use gs_avatar::human::{Figure, HumanParams, build_human};
    use gs_model::presets::{tight_tshirt, tshirt_project};
    let woman = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let sdf = Sdf::for_avatar(&woman);
    let mut out = Vec::new();
    for p in [tshirt_project(), tight_tshirt(0.8)] {
        let prep = prepare_simulation(&p, &woman);
        let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
        s.step(150, 1.0 / 60.0);
        let x = s.x().to_vec();
        let ev = evaluate(&prep.setup, &x, &sdf, 9.81);
        let again = evaluate(&prep.setup, &x, &sdf, 9.81);
        assert_eq!(
            ev.pressure.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            again
                .pressure
                .iter()
                .map(|v| v.to_bits())
                .collect::<Vec<_>>()
        );
        let fit = ev.fit(&prep.setup, &FitThresholds::default());
        let contact: Vec<f32> = (0..x.len())
            .filter(|&i| ev.contact[i])
            .map(|i| ev.pressure[i])
            .collect();
        let pressure = contact.iter().sum::<f32>() / contact.len().max(1) as f32;
        let stress = ev
            .stress
            .iter()
            .zip(&ev.area)
            .map(|(s, a)| s * a)
            .sum::<f32>()
            / ev.area.iter().sum::<f32>();
        println!(
            "{}: Druck mittel {pressure:.3} kPa, Spannung mittel {stress:.2} kPa, nicht tragbar {:.1} % / {}, eng {:.1} % / {}",
            p.name,
            fit.cant_share * 100.0,
            fit.cant_spots,
            fit.tight_share * 100.0,
            fit.tight_spots
        );
        out.push((pressure, stress, fit));
    }
    let (loose, tight) = (&out[0], &out[1]);
    assert_eq!(loose.2.cant_spots, 0);
    assert!(tight.0 > loose.0 * 3.0, "Druck {} / {}", tight.0, loose.0);
    assert!(
        tight.1 > loose.1 * 3.0,
        "Spannung {} / {}",
        tight.1,
        loose.1
    );
    assert!(tight.2.cant_spots + tight.2.tight_spots > 0);
    assert!(tight.2.cant_share + tight.2.tight_share < 0.2);
}
