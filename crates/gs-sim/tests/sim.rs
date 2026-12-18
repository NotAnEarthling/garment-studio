use glam::Vec3;
use gs_avatar::{Sdf, build_mannequin};
use gs_mesh::build_garment_mesh;
use gs_model::Project;
use gs_model::presets::{empty_project, rectangle_piece, tshirt_project};
use gs_sim::*;
use std::time::Instant;

fn gpu() -> Option<GpuContext> {
    match GpuContext::new_headless() {
        Ok(c) => {
            println!("GPU: {}", c.adapter_name);
            Some(c)
        }
        Err(e) => {
            assert!(
                std::env::var("GS_REQUIRE_GPU").is_err(),
                "GPU verlangt, aber: {e}"
            );
            println!("übersprungen: {e}");
            None
        }
    }
}

#[test]
fn faerbt_die_bedingungen_konfliktfrei() {
    let prep = prepare_simulation(&tshirt_project(), &build_mannequin());
    let s = &prep.setup;
    println!(
        "{} Punkte, {} Bedingungen, {} Farben",
        s.count,
        s.pairs.len(),
        s.colors()
    );
    for c in s.color_offsets.windows(2) {
        let mut seen = std::collections::HashSet::new();
        for k in c[0]..c[1] {
            let [a, b] = s.pairs[k as usize];
            assert!(seen.insert(a) && seen.insert(b));
        }
    }
}

fn check_tshirt(label: &str, solver: &mut dyn Solver, setup: &SimSetup, sdf: &Sdf) {
    let t0 = Instant::now();
    solver.step(150, 1.0 / 60.0);
    let x = solver.positions();
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    let m = metrics(setup, &x, sdf);
    println!(
        "{label}: 150 Bilder in {ms:.0} ms ({:.1} ms/Bild); Naht mittel {:.3} mm, max {:.2} mm; Dehnung mittel {:.2} %, max {:.1} %; kleinster Körperabstand {:.2} mm; in der Figur: {}; tiefster Punkt y={:.3}",
        ms / 150.0,
        m.seam_mean * 1000.0,
        m.seam_max * 1000.0,
        m.strain_mean * 100.0,
        m.strain_max * 100.0,
        m.min_body_dist * 1000.0,
        m.inside,
        m.min_y
    );
    assert!(m.seam_mean < 0.001, "Naht mittel");
    assert!(m.seam_max < 0.003, "Naht max");
    assert!(m.strain_mean < 0.02, "Dehnung");
    assert_eq!(m.inside, 0, "Punkte in der Figur");
    assert!(m.min_y > 0.6, "das Shirt hängt an den Schultern");
}

#[test]
fn cpu_schliesst_die_naehte_und_bleibt_ausserhalb_der_figur() {
    let avatar = build_mannequin();
    let sdf = Sdf::for_avatar(&avatar);
    let prep = prepare_simulation(&tshirt_project(), &avatar);
    let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
    check_tshirt("CPU", &mut s, &prep.setup, &sdf);
}

#[test]
fn gpu_schliesst_die_naehte_und_bleibt_ausserhalb_der_figur() {
    let Some(ctx) = gpu() else { return };
    let avatar = build_mannequin();
    let sdf = Sdf::for_avatar(&avatar);
    let prep = prepare_simulation(&tshirt_project(), &avatar);
    let mut s = GpuSolver::new(&ctx, prep.setup.clone(), &sdf).unwrap();
    check_tshirt("GPU", &mut s, &prep.setup, &sdf);
}

#[test]
fn gpu_und_cpu_stimmen_ueberein() {
    let Some(ctx) = gpu() else { return };
    let avatar = build_mannequin();
    let sdf = Sdf::for_avatar(&avatar);
    // Vergleich mit festen Werten, unabhängig von den Voreinstellungen
    let mut project = tshirt_project();
    for pc in &mut project.pieces {
        pc.resolution = 16.0;
    }
    project.sim.substeps = 20;
    let prep = prepare_simulation(&project, &avatar);
    let mut cpu = CpuSolver::new(prep.setup.clone(), sdf.clone());
    let mut gpu = GpuSolver::new(&ctx, prep.setup.clone(), &sdf).unwrap();
    // Bilder zu 20 Teilschritten. Rundungsunterschiede (FMA, Summenreihenfolge) wachsen beim Nähen chaotisch an:
    // nach einem Bild muss alles genau passen, nach zehn noch im Mittel.
    let compare = |cpu: &mut CpuSolver, gpu: &mut GpuSolver, frames: usize| {
        cpu.step(frames, 1.0 / 60.0);
        gpu.step(frames, 1.0 / 60.0);
        let (a, b) = (cpu.positions(), gpu.positions());
        let (mut max, mut sum) = (0f32, 0f32);
        for (p, q) in a.iter().zip(&b) {
            let d = Vec3::from_slice(p).distance(Vec3::from_slice(q));
            max = max.max(d);
            sum += d;
        }
        let mean = sum / a.len() as f32;
        println!(
            "GPU gegen CPU nach {} Teilschritten: größte Abweichung {:.4} mm, mittlere {:.5} mm",
            (cpu.time() * 60.0 * 20.0).round(),
            max * 1000.0,
            mean * 1000.0
        );
        (max, mean)
    };
    let (max, _) = compare(&mut cpu, &mut gpu, 1);
    assert!(max < 0.00005, "nach einem Bild {max}");
    let (max, mean) = compare(&mut cpu, &mut gpu, 9);
    assert!(
        max < 0.002 && mean < 0.00005,
        "nach zehn Bildern {max} {mean}"
    );
}

fn hanging_cloth() -> (SimSetup, usize) {
    hanging_cloth_with(None, 0.0)
}

/// Tuch 500 × 500 mm, oben festgehalten; wahlweise mit eigenem Stoff und Fadenlauf.
fn hanging_cloth_with(fabric: Option<gs_model::Fabric>, grain: f64) -> (SimSetup, usize) {
    let mut project: Project = empty_project();
    project.pieces = vec![rectangle_piece("tuch", "Tuch", 500.0, 500.0, 0.0, 0.0)];
    if let Some(f) = fabric {
        project.pieces[0].fabric_id = f.id.clone();
        project.fabrics = vec![f];
    }
    project.pieces[0].grain = grain;
    project.sim.sew_time = 0.0;
    let mesh = build_garment_mesh(&project);
    let initial: Vec<Vec3> = mesh
        .rest2d
        .iter()
        .map(|p| Vec3::new(p[0] as f32 / 1000.0, 2.0 + p[1] as f32 / 1000.0, 0.0))
        .collect();
    let mut setup = build_sim_setup(&project, &mesh, &initial);
    let mut top = 0;
    for (i, p) in mesh.rest2d.iter().enumerate() {
        if p[1] > 499.9 {
            setup.particles[i][3] = 0.0;
            top += 1;
        }
    }
    (setup, top)
}

#[test]
fn haengendes_tuch_dehnt_sich_um_weniger_als_2_prozent() {
    let (setup, top) = hanging_cloth();
    let mut s = CpuSolver::new(setup, Sdf::empty());
    s.step(240, 1.0 / 60.0);
    let lowest = s.x().iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
    let len = 2.5 - lowest;
    println!(
        "Tuch 500 mm: hängt {:.1} mm lang ({:.2} %), {top} Punkte fest",
        len * 1000.0,
        (len / 0.5 - 1.0) * 100.0
    );
    assert!(len / 0.5 - 1.0 < 0.02);
    assert!(len / 0.5 - 1.0 > -0.01);
}

#[test]
fn ziehen_haelt_den_punkt_fest_und_laesst_wieder_los() {
    let (setup, _) = hanging_cloth();
    let mut s = CpuSolver::new(setup, Sdf::empty());
    let target = Vec3::new(0.3, 2.2, 0.2);
    s.grab(0, Some(target));
    s.step(30, 1.0 / 60.0);
    assert!(Vec3::from_slice(&s.x()[0]).distance(target) < 1e-6);
    s.grab(0, None);
    assert!(s.x()[0][3] > 0.0);
}

#[test]
fn faltabstand_ist_flach_gleich_der_ebenen_strecke() {
    let (a, b, c, d): ([f64; 2], [f64; 2], [f64; 2], [f64; 2]) =
        ([0.0, 0.0], [0.0, 10.0], [-4.0, 3.0], [6.0, 5.0]);
    let flat = (c[0] - d[0]).hypot(c[1] - d[1]);
    assert!((folded_distance(a, b, c, d, 180.0) - flat).abs() < 1e-9);
    // ganz zusammengefaltet: nur noch Abstand entlang der Kante und Höhenunterschied
    let closed = folded_distance(a, b, c, d, 0.0);
    assert!(
        (closed - (2f64 * 2.0 + 2.0 * 2.0).sqrt()).abs() < 1e-9,
        "{closed}"
    );
}

/// Winkel (Grad) zwischen den beiden Dreiecken an einer Kante.
fn dihedral(x: &[[f32; 4]], a: u32, b: u32, c: u32, d: u32) -> f32 {
    let p = |i: u32| Vec3::from_slice(&x[i as usize]);
    let e = (p(b) - p(a)).normalize();
    let perp = |q: Vec3| {
        let v = q - p(a);
        (v - e * v.dot(e)).normalize()
    };
    perp(p(c))
        .dot(perp(p(d)))
        .clamp(-1.0, 1.0)
        .acos()
        .to_degrees()
}

#[test]
fn faltlinie_faltet_das_teil_auf_den_winkel() {
    let mut project = empty_project();
    let mut r = rectangle_piece("r", "R", 300.0, 200.0, 0.0, 0.0);
    r.resolution = 20.0;
    r.internal_lines.push(gs_model::InternalLine {
        id: "l".into(),
        points: vec![[0.0, 0.0], [0.0, 200.0]],
        fold_angle: 90.0,
    });
    project.pieces.push(r);
    project.sim.gravity = 0.0;
    project.sim.substeps = 30;
    // weit weg von der Figur
    let mut avatar = build_mannequin();
    for p in &mut avatar.positions {
        *p += Vec3::new(0.0, -5.0, 0.0);
    }
    let prep = prepare_simulation(&project, &avatar);
    let sdf = Sdf::for_avatar(&avatar);
    let mut solver = CpuSolver::new(prep.setup.clone(), sdf);
    solver.step(240, 1.0 / 60.0);
    let x = solver.positions();
    // mittlerer Winkel über alle Faltkanten
    let mut sum = 0.0;
    let mut n = 0;
    for f in &prep.mesh.fold_edges {
        let [a, b] = f.edge;
        let opp: Vec<u32> = prep
            .mesh
            .triangles
            .iter()
            .filter(|t| t.contains(&a) && t.contains(&b))
            .map(|t| *t.iter().find(|&&v| v != a && v != b).unwrap())
            .collect();
        if let [c, d] = opp[..] {
            sum += dihedral(&x, a, b, c, d);
            n += 1;
        }
    }
    let mean = sum / n as f32;
    println!("Faltwinkel im Mittel {mean:.1}° über {n} Kanten");
    assert!(n > 5);
    assert!((mean - 90.0).abs() < 25.0, "{mean}");
}

#[test]
fn pins_und_eingefrorene_teile_bleiben_stehen() {
    let avatar = build_mannequin();
    let sdf = Sdf::for_avatar(&avatar);
    let mut project = tshirt_project();
    project.pieces[2].state = gs_model::PieceState::Frozen; // Ärmel links
    let target = [0.6, 1.6, 0.3];
    project.pins.push(gs_model::Pin {
        id: "p1".into(),
        piece_id: "front".into(),
        at: [0.0, 0.0],
        target,
    });
    let prep = prepare_simulation(&project, &avatar);
    let fixed = fixed_vertices(&project, &prep.mesh);
    let pinned = pinned_vertices(&project, &prep.mesh);
    assert_eq!(pinned.len(), 1);
    let mut solver = CpuSolver::new(prep.setup.clone(), sdf);
    let before = solver.positions();
    solver.step(60, 1.0 / 60.0);
    let after = solver.positions();
    for &v in &fixed {
        let (a, b) = (
            Vec3::from_slice(&before[v as usize]),
            Vec3::from_slice(&after[v as usize]),
        );
        assert!(a.distance(b) < 1e-6, "Punkt {v} hat sich bewegt");
    }
    let p = Vec3::from_slice(&after[pinned[0].0 as usize]);
    assert!(p.distance(Vec3::new(0.6, 1.6, 0.3)) < 1e-6);

    // Pin während der Simulation lösen: der Punkt fällt
    solver.set_fixed(pinned[0].0 as usize, None);
    solver.step(30, 1.0 / 60.0);
    let q = Vec3::from_slice(&solver.positions()[pinned[0].0 as usize]);
    assert!(q.y < p.y - 0.01, "{q} {p}");
}

#[test]
fn deaktiviertes_teil_fehlt_in_der_simulation() {
    let mut project = tshirt_project();
    let full = prepare_simulation(&project, &build_mannequin()).setup.count;
    project.pieces[3].state = gs_model::PieceState::Deactivated;
    let prep = prepare_simulation(&project, &build_mannequin());
    assert!(prep.setup.count < full);
    // keine Naht zum deaktivierten Ärmel
    assert!(prep.setup.particles.iter().all(|p| p[3] > 0.0));
}

#[test]
fn alle_anordnungspunkte_liegen_ausserhalb_der_figur() {
    let avatar = build_mannequin();
    let sdf = Sdf::for_avatar(&avatar);
    let body = gs_avatar::body_frames(&avatar);
    for slot in gs_model::PlacementSlot::ALL {
        let f = slot_frame(
            &body,
            &gs_model::Placement {
                slot,
                offset: [0.0, 0.0],
                distance: 0.0,
            },
        );
        // Punkte kurz unterhalb des Ankers auf dem Zylinder, über ±30°
        for (u, v) in [(0.0, -80.0), (-60.0, -150.0), (60.0, -150.0)] {
            let p = wrap_point(&f, u * f.radius as f64 / 0.1, v);
            let d = sdf.value(p);
            assert!(d > 0.0, "{}: {p} liegt {d:.3} m in der Figur", slot.label());
        }
    }
}

#[test]
fn rock_mit_m_n_bund_schliesst_die_naehte() {
    let avatar = build_mannequin();
    let sdf = Sdf::for_avatar(&avatar);
    let project = gs_model::presets::skirt_project();
    let prep = prepare_simulation(&project, &avatar);
    // der Bund ist an alle drei Abschnitte genäht
    let bund = project.seams.iter().position(|s| s.id == "bund").unwrap();
    let pieces: std::collections::HashSet<u16> = prep
        .mesh
        .seam_pairs
        .iter()
        .zip(&prep.mesh.seam_of_pair)
        .filter(|&(_, &s)| s == bund)
        .map(|(p, _)| prep.mesh.piece_of[p[1] as usize])
        .collect();
    assert_eq!(pieces.len(), 2, "Vorder- und Rückenteil");
    let mut solver = CpuSolver::new(prep.setup.clone(), sdf.clone());
    solver.step(180, 1.0 / 60.0);
    let m = metrics(&prep.setup, &solver.positions(), &sdf);
    println!(
        "Rock: Naht mittel {:.2} mm, max {:.2} mm, Dehnung mittel {:.2} %, max {:.1} %, in Figur {}, tiefster Punkt {:.3}",
        m.seam_mean * 1000.0,
        m.seam_max * 1000.0,
        m.strain_mean * 100.0,
        m.strain_max * 100.0,
        m.inside,
        m.min_y
    );
    assert!(m.seam_mean < 0.002);
    assert!(m.seam_max < 0.01);
    assert_eq!(m.inside, 0);
    assert!(m.min_y > 0.3, "der Rock hängt an der Hüfte");
}

/// Kollision mit der Menschenfigur (MakeHuman-Daten): das T-Shirt fällt auf Frau und Mann,
/// ohne in den Körper einzudringen.
#[test]
fn tshirt_auf_menschenfiguren() {
    use gs_avatar::human::{Figure, HumanParams, build_human};
    for f in [Figure::Woman, Figure::Man] {
        let human = build_human(&HumanParams::preset(f));
        let t0 = Instant::now();
        let sdf = Sdf::for_avatar(&human.avatar);
        println!(
            "{}: Abstandsfeld {:?} in {} ms",
            f.label(),
            sdf.dims,
            t0.elapsed().as_millis()
        );
        let prep = prepare_simulation(&tshirt_project(), &human.avatar);
        let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
        check_tshirt(f.label(), &mut s, &prep.setup, &sdf);
    }
}

#[test]
fn biegemodell_ist_flach_null_und_waechst_mit_dem_knick() {
    // zwei gleichseitige Dreiecke über der Kante (0,0)-(1,0)
    let h = 3f64.sqrt() / 2.0;
    let p = [[0.0, 0.0], [1.0, 0.0], [0.5, h], [0.5, -h]];
    let k = hinge_weights(p[0], p[1], p[2], p[3]);
    assert!(k.iter().sum::<f64>().abs() < 1e-12, "{k:?}");
    assert!(hinge_measure_at(p, k, 0.0) < 1e-12);
    let a = hinge_measure_at(p, k, 0.1);
    let b = hinge_measure_at(p, k, 0.2);
    assert!(a > 0.0 && (b / a - 2.0).abs() < 0.05, "{a} {b}");
}

#[test]
fn stoff_ist_in_kettrichtung_steifer_als_schraeg() {
    let f = &gs_model::presets::fabrics()[1]; // Denim
    let warp = f.stretch_at(0.0);
    let weft = f.stretch_at(std::f64::consts::FRAC_PI_2);
    let bias = f.stretch_at(std::f64::consts::FRAC_PI_4);
    assert!((warp - f.stretch_warp).abs() < 1e-6);
    assert!((weft - f.stretch_weft).abs() < 1e-6);
    assert!(bias < weft / 4.0, "schräg {bias}");
}

/// Referenz-Fallkoeffizienten derselben Probe (siehe `docs/referenz-abgleich.md`),
/// ausgewertet wie `evaluate_drape`.
const REFERENZ_FALL: [(&str, f32); 5] = [
    ("jersey", 0.25),
    ("satin", 0.36),
    ("poplin", 0.61),
    ("denim", 0.66),
    ("leather", 1.00),
];

#[test]
fn fallversuch_trifft_die_referenzwerte() {
    let lib = gs_model::presets::fabrics();
    let mut last = -1.0;
    for (id, soll) in REFERENZ_FALL {
        let f = lib.iter().find(|f| f.id == id).unwrap();
        let r = gs_sim::drape::run_drape_cpu(f, 8.0, 4.0);
        println!(
            "{:<18} Fallkoeffizient {:.2} (Referenz {soll:.2}), {} Falten",
            f.name, r.coefficient, r.nodes
        );
        assert!(
            (r.coefficient - soll).abs() < 0.06,
            "{}: {:.2} statt {soll:.2}",
            f.name,
            r.coefficient
        );
        assert!(
            r.coefficient > last,
            "{} fällt weicher als erwartet",
            f.name
        );
        last = r.coefficient;
    }
}

/// Zwei Tücher übereinander fallen auf den Teller des Fallversuchs. Sie sind
/// kleiner als der Teller: Hängt Stoff über, rutscht die obere Lage bei der
/// kleinsten Unsymmetrie zu Recht ab (Reibung 0,4 hält das Übergewicht nicht).
fn two_layers(self_collision: bool) -> (SimSetup, Vec<u16>) {
    let mut project: Project = empty_project();
    project.pieces = vec![
        rectangle_piece("unten", "Unten", 120.0, 120.0, 0.0, -60.0),
        rectangle_piece("oben", "Oben", 120.0, 120.0, 0.0, -60.0),
    ];
    for pc in &mut project.pieces {
        pc.resolution = 10.0;
    }
    project.sim.sew_time = 0.0;
    project.sim.self_collision = self_collision;
    let mesh = build_garment_mesh(&project);
    let initial: Vec<Vec3> = (0..mesh.vertex_count())
        .map(|i| {
            let p = mesh.rest2d[i];
            let y = drape::DISC_HEIGHT + 0.01 + 0.02 * mesh.piece_of[i] as f32;
            Vec3::new(p[0] as f32 / 1000.0, y, -p[1] as f32 / 1000.0)
        })
        .collect();
    (
        build_sim_setup(&project, &mesh, &initial),
        mesh.piece_of.clone(),
    )
}

/// Kleinster Höhenabstand der oberen Lage über der unteren auf dem Teller.
fn layer_gap(x: &[[f32; 4]], piece_of: &[u16]) -> f32 {
    let mean = |p: u16| {
        let (mut s, mut n) = (0.0, 0);
        for (q, &k) in x.iter().zip(piece_of) {
            if k == p && q[0].hypot(q[2]) < 0.05 {
                s += q[1];
                n += 1;
            }
        }
        s / n as f32
    };
    mean(1) - mean(0)
}

#[test]
fn selbstkollision_haelt_zwei_lagen_auseinander() {
    let stand = drape::drape_stand();
    let sdf = drape::drape_sdf(&stand);
    let mut gaps = Vec::new();
    for on in [false, true] {
        let (setup, piece_of) = two_layers(on);
        let mut s = CpuSolver::new(setup, sdf.clone());
        s.step(90, 1.0 / 60.0);
        let x = s.positions();
        let gap = layer_gap(&x, &piece_of);
        let lo = x.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
        println!(
            "Selbstkollision {on}: Abstand der Lagen {:.2} mm, tiefster Punkt {lo:.4}",
            gap * 1000.0
        );
        gaps.push(gap);
    }
    // ohne liegen beide Lagen auf dem Teller, mit liegt die obere auf der unteren
    assert!(gaps[0].abs() < 0.001, "{gaps:?}");
    assert!(gaps[1] > 0.002, "{gaps:?}");
}

#[test]
fn selbstkollision_auf_der_gpu_wie_auf_der_cpu() {
    let Some(ctx) = gpu() else { return };
    let stand = drape::drape_stand();
    let sdf = drape::drape_sdf(&stand);
    let mut gaps = Vec::new();
    for on in [false, true] {
        let (setup, piece_of) = two_layers(on);
        let mut g = GpuSolver::new(&ctx, setup, &sdf).unwrap();
        g.step(90, 1.0 / 60.0);
        let x = g.positions();
        let bad = x
            .iter()
            .filter(|p| !p.iter().all(|v| v.is_finite()))
            .count();
        let (lo, hi) = x
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
        let gap = layer_gap(&x, &piece_of);
        println!(
            "GPU, Selbstkollision {on}: Abstand der Lagen {:.2} mm, ungültige Punkte {bad}, y {lo:.4}..{hi:.4}",
            gap * 1000.0
        );
        assert_eq!(bad, 0, "ungültige Punkte");
        gaps.push(gap);
    }
    assert!(gaps[0].abs() < 0.001, "{gaps:?}");
    assert!(gaps[1] > 0.002, "{gaps:?}");
}

#[test]
fn hoehere_lage_kommt_nach_aussen() {
    // „Außen“ ist die Seite der Dreiecksnormale. Das Tuch auf der Innenseite bekommt
    // Lage 1 und muss durch das andere hindurch nach außen.
    let stand = drape::drape_stand();
    let sdf = drape::drape_sdf(&stand);
    let (mut setup, piece_of) = two_layers(true);
    let t = setup.triangles[0];
    let p = |i: u32| Vec3::from_slice(&setup.particles[i as usize]);
    let up = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).y > 0.0;
    // two_layers legt Teil 1 über Teil 0
    let inner: u16 = if up { 0 } else { 1 };
    for (c, &k) in setup.contact.iter_mut().zip(&piece_of) {
        if k == inner {
            c[3] = 1.0;
        }
    }
    let mut s = CpuSolver::new(setup, sdf);
    s.step(120, 1.0 / 60.0);
    let x = s.positions();
    assert!(x.iter().all(|p| p.iter().all(|v| v.is_finite())));
    // Höhe von Teil 1 über Teil 0, auf die Normale bezogen
    let gap = layer_gap(&x, &piece_of) * if up { 1.0 } else { -1.0 };
    println!(
        "Normale nach oben: {up}, Lage 0 außerhalb von Lage 1: {:.2} mm",
        gap * 1000.0
    );
    assert!(gap < -0.002, "äußere Lage liegt nicht außen: {gap}");
}

#[test]
fn stoffnormalen_zeigen_nach_aussen() {
    // Grundlage der Lagenregel: Die Dreiecksnormalen des angelegten Stoffs zeigen
    // einheitlich vom Körper weg.
    let avatar = build_mannequin();
    let sdf = Sdf::for_avatar(&avatar);
    let prep = prepare_simulation(&tshirt_project(), &avatar);
    let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
    s.step(60, 1.0 / 60.0);
    let x: Vec<Vec3> = s.x().iter().map(|p| Vec3::from_slice(p)).collect();
    let (mut outward, mut all) = (0, 0);
    for t in &prep.setup.triangles {
        let (a, b, c) = (x[t[0] as usize], x[t[1] as usize], x[t[2] as usize]);
        let m = (a + b + c) / 3.0;
        let g = sdf.gradient(m);
        // nur Stoff nah am Körper, dort ist die Richtung eindeutig
        if g == Vec3::ZERO || sdf.value(m) > 0.03 {
            continue;
        }
        all += 1;
        if (b - a).cross(c - a).dot(g) > 0.0 {
            outward += 1;
        }
    }
    println!("{outward} von {all} Normalen nach außen");
    assert!(outward as f32 > 0.97 * all as f32);
}

/// Länge des hängenden Tuchs nach 4 s (m).
fn hanging_length(fabric: gs_model::Fabric, grain: f64) -> f32 {
    let (setup, _) = hanging_cloth_with(Some(fabric), grain);
    let mut s = CpuSolver::new(setup, Sdf::empty());
    s.step(240, 1.0 / 60.0);
    2.5 - s.x().iter().map(|p| p[1]).fold(f32::INFINITY, f32::min)
}

/// Weicher, schwerer Stoff, damit die Dehnung messbar wird.
fn soft_fabric() -> gs_model::Fabric {
    gs_model::Fabric {
        id: "weich".into(),
        density: 600.0,
        stretch_warp: 30.0,
        stretch_weft: 30.0,
        shear: 2.0,
        stretch_limit: 2.0,
        ..Default::default()
    }
}

#[test]
fn schraeg_haengt_der_stoff_laenger_als_im_fadenlauf() {
    // Schub getrennt von Kette und Schuss: im Fadenlauf trägt die Kette, schräg
    // gibt der weiche Schub nach.
    let straight = hanging_length(soft_fabric(), 0.0);
    let bias = hanging_length(soft_fabric(), 45.0);
    let mut stiff_shear = soft_fabric();
    stiff_shear.shear = 30.0;
    let bias_stiff = hanging_length(stiff_shear, 45.0);
    println!(
        "Fadenlauf {:.1} mm, schräg {:.1} mm, schräg mit steifem Schub {:.1} mm",
        straight * 1000.0,
        bias * 1000.0,
        bias_stiff * 1000.0
    );
    assert!(bias > straight + 0.01, "{bias} {straight}");
    assert!(bias_stiff < bias - 0.01, "{bias_stiff} {bias}");
}

#[test]
fn ueber_der_dehngrenze_wird_der_stoff_steifer() {
    let mut soft = soft_fabric();
    soft.stretch_warp = 6.0;
    soft.stretch_weft = 6.0;
    let linear = hanging_length(soft.clone(), 0.0);
    let mut f = soft;
    f.stretch_limit = 0.05;
    f.stretch_stiffening = 20.0;
    let limited = hanging_length(f, 0.0);
    println!(
        "linear {:.1} mm, mit Dehngrenze 5 % {:.1} mm",
        linear * 1000.0,
        limited * 1000.0
    );
    assert!(limited < linear - 0.02, "{limited} {linear}");
}

#[test]
fn schraegbiegung_rechts_und_links_getrennt() {
    let f = gs_model::Fabric {
        bend_warp: 10.0,
        bend_weft: 6.0,
        bend_bias_right: Some(4.0),
        bend_bias_left: Some(2.0),
        ..Default::default()
    };
    let deg = |d: f64| d.to_radians();
    // Kante quer zur Kette biegt in Kettrichtung
    assert!((f.bend_at(deg(90.0)) * 1e6 - 10.0).abs() < 1e-9);
    assert!((f.bend_at(deg(0.0)) * 1e6 - 6.0).abs() < 1e-9);
    // Biegerichtung 45° rechts der Kette: Kante bei 135°
    assert!((f.bend_at(deg(135.0)) * 1e6 - 4.0).abs() < 1e-9);
    assert!((f.bend_at(deg(45.0)) * 1e6 - 2.0).abs() < 1e-9);
    // ohne Schrägwerte wie bisher: Kette·sin² + Schuss·cos²
    let g = gs_model::Fabric {
        bend_bias_right: None,
        bend_bias_left: None,
        ..f
    };
    for a in [10.0, 30.0, 60.0, 120.0] {
        let (s, c) = deg(a).sin_cos();
        assert!((g.bend_at(deg(a)) * 1e6 - (10.0 * s * s + 6.0 * c * c)).abs() < 1e-9);
    }
}

#[test]
fn hoehere_lage_auf_der_gpu_wie_auf_der_cpu() {
    let Some(ctx) = gpu() else { return };
    let stand = drape::drape_stand();
    let sdf = drape::drape_sdf(&stand);
    let (mut setup, piece_of) = two_layers(true);
    let t = setup.triangles[0];
    let p = |i: u32| Vec3::from_slice(&setup.particles[i as usize]);
    let up = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).y > 0.0;
    let inner: u16 = if up { 0 } else { 1 };
    for (c, &k) in setup.contact.iter_mut().zip(&piece_of) {
        if k == inner {
            c[3] = 1.0;
        }
    }
    let mut g = GpuSolver::new(&ctx, setup, &sdf).unwrap();
    g.step(120, 1.0 / 60.0);
    let x = g.positions();
    assert!(x.iter().all(|p| p.iter().all(|v| v.is_finite())));
    let gap = layer_gap(&x, &piece_of) * if up { 1.0 } else { -1.0 };
    println!("GPU: Lage 0 außerhalb von Lage 1: {:.2} mm", gap * 1000.0);
    assert!(gap < -0.002, "äußere Lage liegt nicht außen: {gap}");
}

/// Alle Bibliotheksstoffe treffen ihren Fallkoeffizienten (dauert einige Minuten:
/// `cargo test --release -p gs-sim -- --ignored bibliothek`).
#[test]
#[ignore]
fn bibliothek_trifft_die_fallkoeffizienten() {
    use rayon::prelude::*;
    let lib = gs_model::presets::fabrics();
    let bad: Vec<String> = lib
        .par_iter()
        .filter_map(|f| {
            let soll = gs_model::presets::fabric_drape_target(&f.id).unwrap() as f32;
            let r = gs_sim::drape::run_drape_cpu(f, 8.0, 4.0);
            println!("{:<15} {:.2} (Ziel {soll:.2})", f.id, r.coefficient);
            ((r.coefficient - soll).abs() > 0.04).then(|| format!("{} {:.2}", f.id, r.coefficient))
        })
        .collect();
    assert!(bad.is_empty(), "{bad:?}");
}

/// Nach dem Nähen pendelt der lose Saum nicht sekundenlang nach: Das T-Shirt auf der
/// Männerfigur liegt nach gut 2 s ruhig (weniger als 0,5 mm Bewegung je Bild) und
/// bleibt es auch, wenn die Beruhigung ausgelaufen ist.
#[test]
fn tshirt_kommt_nach_dem_naehen_schnell_zur_ruhe() {
    use gs_avatar::human::{Figure, HumanParams, build_human};
    let human = build_human(&HumanParams::preset(Figure::Man));
    let sdf = Sdf::for_avatar(&human.avatar);
    let prep = prepare_simulation(&tshirt_project(), &human.avatar);
    let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
    let sew = prep.setup.settings.sew_time as f32;
    s.step(126, 1.0 / 60.0);
    let mut prev = s.positions();
    let mut worst = 0.0f32;
    let end = sew + SETTLE_HOLD + SETTLE_FADE + 0.2;
    while s.time() < end {
        s.step(1, 1.0 / 60.0);
        let x = s.positions();
        for (a, b) in x.iter().zip(&prev) {
            worst = worst.max((Vec3::from_slice(a) - Vec3::from_slice(b)).length());
        }
        prev = x;
    }
    println!("größte Bewegung je Bild ab 2,1 s: {:.3} mm", worst * 1000.0);
    assert!(worst < 0.0005, "Stoff ruht ab 2,1 s");
    let m = metrics(&prep.setup, &prev, &sdf);
    assert!(m.seam_max < 0.003, "Naht max");
    assert_eq!(m.inside, 0, "Punkte in der Figur");
}

#[test]
fn beruhigung_nur_nach_dem_naehen_genaehter_kleidung() {
    let sew = 1.2;
    assert_eq!(
        settle_damping(5.0, sew, false),
        0.0,
        "ohne Nähte keine Beruhigung"
    );
    assert_eq!(settle_damping(1.0, sew, true), 0.0, "beim Nähen noch nicht");
    assert_eq!(settle_damping(sew + 1.0, sew, true), SETTLE_DAMPING);
    let after = sew + SETTLE_HOLD + SETTLE_FADE;
    assert_eq!(settle_damping(after, sew, true), 0.0, "danach wieder aus");
    assert!(settle_damping(after - 0.5 * SETTLE_FADE, sew, true) > 0.0);
}

/// Wind zieht den fertig genähten Stoff in Windrichtung, auf GPU und CPU gleich.
#[test]
fn wind_weht_den_stoff_auf_gpu_wie_auf_cpu() {
    let avatar = build_mannequin();
    let sdf = Sdf::for_avatar(&avatar);
    let mut project = tshirt_project();
    for pc in &mut project.pieces {
        pc.resolution = 16.0;
    }
    project.sim.substeps = 20;
    let prep = prepare_simulation(&project, &avatar);
    // erst nähen, dann Wind von vorn (bläst in −z)
    let mut cpu = CpuSolver::new(prep.setup.clone(), sdf.clone());
    cpu.step(150, 1.0 / 60.0);
    let calm = cpu.positions();
    let start_time = cpu.time();
    let mut still = CpuSolver::new(prep.setup.clone(), sdf.clone());
    still.set_positions(&calm);
    still.set_time(start_time);
    let mut windy = CpuSolver::new(prep.setup.clone(), sdf.clone());
    windy.set_positions(&calm);
    windy.set_time(start_time);
    windy.set_wind(gs_sim::Wind::from_direction(0.0, 6.0, 0.5));
    still.step(30, 1.0 / 60.0);
    windy.step(30, 1.0 / 60.0);
    let mean_z = |x: &[[f32; 4]]| x.iter().map(|p| p[2]).sum::<f32>() / x.len() as f32;
    let (a, b) = (mean_z(&still.positions()), mean_z(&windy.positions()));
    println!("mittleres z ohne Wind {a:.4} m, mit Wind {b:.4} m");
    assert!(
        b < a - 0.003,
        "Wind schiebt den Stoff nach hinten: {a} → {b}"
    );
    let Some(ctx) = gpu() else { return };
    let mut g = GpuSolver::new(&ctx, prep.setup.clone(), &sdf).unwrap();
    g.set_positions(&calm);
    g.set_time(start_time);
    g.set_wind(gs_sim::Wind::from_direction(0.0, 6.0, 0.5));
    let mut c = CpuSolver::new(prep.setup.clone(), sdf.clone());
    c.set_positions(&calm);
    c.set_time(start_time);
    c.set_wind(gs_sim::Wind::from_direction(0.0, 6.0, 0.5));
    g.step(1, 1.0 / 60.0);
    c.step(1, 1.0 / 60.0);
    let max = g
        .positions()
        .iter()
        .zip(c.positions())
        .map(|(p, q)| Vec3::from_slice(p).distance(Vec3::from_slice(&q)))
        .fold(0f32, f32::max);
    assert!(max < 0.0002, "GPU und CPU nach einem Bild mit Wind: {max}");
}

/// Faltenrock: drei Messerfalten im Vorderteil, oben zugeheftet und an den Bund
/// genäht. Nähte schließen, nichts dringt in die Figur, der Bund bleibt so weit wie
/// ohne Falten (die Falten legen sich zusammen statt den Bund zu dehnen).
#[test]
fn faltenrock_legt_die_falten_am_bund_zusammen() {
    let avatar = build_mannequin();
    let sdf = Sdf::for_avatar(&avatar);
    let plain = gs_model::presets::skirt_project();
    let project = gs_model::Command::AddPleats {
        id: "front".into(),
        start: [-120.0, 550.0],
        end: [-120.0, 0.0],
        left: true,
        count: 3,
        depth: 20.0,
        spacing: 50.0,
        tack_start: true,
        boxed: false,
    }
    .apply(&plain)
    .unwrap();
    let run = |p: &gs_model::Project| {
        let prep = prepare_simulation(p, &avatar);
        let mut solver = CpuSolver::new(prep.setup.clone(), sdf.clone());
        solver.step(180, 1.0 / 60.0);
        metrics(&prep.setup, &solver.positions(), &sdf)
    };
    let (m0, m) = (run(&plain), run(&project));
    println!(
        "Faltenrock: Naht mittel {:.2} mm, max {:.2} mm, Dehnung mittel {:.2} % (glatt {:.2} %), max {:.1} % (glatt {:.1} %), in Figur {}, tiefster Punkt {:.3}",
        m.seam_mean * 1000.0,
        m.seam_max * 1000.0,
        m.strain_mean * 100.0,
        m0.strain_mean * 100.0,
        m.strain_max * 100.0,
        m0.strain_max * 100.0,
        m.inside,
        m.min_y
    );
    assert!(m.seam_mean < 0.002);
    assert!(m.seam_max < 0.01);
    assert_eq!(m.inside, 0);
    assert!(m.min_y > 0.3, "der Rock hängt an der Hüfte");
    assert!(
        m.strain_mean < m0.strain_mean + 0.01,
        "Falten dehnen den Rock nicht"
    );
}

/// Kellerfaltenrock: zwei Kellerfalten im Vorderteil, oben zugeheftet und an den Bund
/// genäht. Nähte schließen, nichts dringt in die Figur, der Bund bleibt so weit wie
/// ohne Falten (die Falten legen sich zusammen statt den Bund zu dehnen).
#[test]
fn kellerfaltenrock_legt_die_falten_am_bund_zusammen() {
    let avatar = build_mannequin();
    let sdf = Sdf::for_avatar(&avatar);
    let plain = gs_model::presets::skirt_project();
    let project = gs_model::Command::AddPleats {
        id: "front".into(),
        start: [-120.0, 550.0],
        end: [-120.0, 0.0],
        left: true,
        count: 2,
        depth: 15.0,
        spacing: 60.0,
        tack_start: true,
        boxed: true,
    }
    .apply(&plain)
    .unwrap();
    let run = |p: &gs_model::Project| {
        let prep = prepare_simulation(p, &avatar);
        let mut solver = CpuSolver::new(prep.setup.clone(), sdf.clone());
        solver.step(180, 1.0 / 60.0);
        metrics(&prep.setup, &solver.positions(), &sdf)
    };
    let (m0, m) = (run(&plain), run(&project));
    println!(
        "Kellerfaltenrock: Naht mittel {:.2} mm, max {:.2} mm, Dehnung mittel {:.2} % (glatt {:.2} %), max {:.1} % (glatt {:.1} %), in Figur {}, tiefster Punkt {:.3}",
        m.seam_mean * 1000.0,
        m.seam_max * 1000.0,
        m.strain_mean * 100.0,
        m0.strain_mean * 100.0,
        m.strain_max * 100.0,
        m0.strain_max * 100.0,
        m.inside,
        m.min_y
    );
    assert!(m.seam_mean < 0.002);
    assert!(m.seam_max < 0.01);
    assert_eq!(m.inside, 0);
    assert!(m.min_y > 0.3, "der Rock hängt an der Hüfte");
    assert!(
        m.strain_mean < m0.strain_mean + 0.01,
        "Falten dehnen den Rock nicht"
    );
}

/// Daunenkammer: zwei gleich große Lagen vorn auf der Brust, rundum vernäht.
/// Mit 100 g/m² Daunen (650 cuin) bauscht die Kammer in der Mitte etwa 3,8 cm auf.
#[test]
fn daunenkammer_bauscht_auf_die_berechnete_hoehe() {
    // Steppkammer 300 × 300 mm flach liegend (wie eine Decke auf dem Tisch):
    // Unterlage festgehalten, Oberstoff frei, Ränder rundum vernäht
    use gs_model::{FillKind, Filling, Seam, SeamDirection, SeamSide};
    let chamber = |fill: bool| {
        let mut p = empty_project();
        p.sim.sew_time = 0.0;
        let mut outer = rectangle_piece("aussen", "Oberstoff", 300.0, 300.0, 0.0, 0.0);
        outer.layer = 1;
        let inner = rectangle_piece("innen", "Futter", 300.0, 300.0, 0.0, 0.0);
        if fill {
            outer.filling = Some(Filling {
                partner: "innen".into(),
                kind: FillKind::Down { fill_power: 650.0 },
                weight: 100.0,
            });
        }
        p.pieces = vec![outer, inner];
        p.seams = (0..4)
            .map(|e| {
                Seam::simple(
                    &format!("rand{e}"),
                    SeamSide::whole("aussen", e),
                    SeamSide::whole("innen", e),
                    SeamDirection::Same,
                )
            })
            .collect();
        p
    };
    let stand = drape::drape_stand();
    let sdf = drape::drape_sdf(&stand);
    let run = |p: &Project| {
        let mesh = build_garment_mesh(p);
        let inner = mesh.piece("innen").unwrap();
        let inner_range = inner.vertex_start..inner.vertex_start + inner.vertex_count;
        // 2 m neben dem Teller, 0,8 m hoch, Oberstoff 3 mm über der Unterlage
        let initial: Vec<Vec3> = mesh
            .rest2d
            .iter()
            .enumerate()
            .map(|(v, q)| {
                let y = if inner_range.contains(&v) { 0.8 } else { 0.803 };
                Vec3::new(2.0 + q[0] as f32 / 1000.0, y, -q[1] as f32 / 1000.0)
            })
            .collect();
        let mut setup = build_sim_setup(p, &mesh, &initial);
        for v in inner_range.clone() {
            setup.particles[v][3] = 0.0;
        }
        let mut solver = CpuSolver::new(setup.clone(), sdf.clone());
        solver.step(180, 1.0 / 60.0);
        let x = solver.positions();
        // Höhe des Oberstoffs über der Mitte
        let a = mesh.nearest_vertex("aussen", [0.0, 150.0]).unwrap() as usize;
        let gap = (x[a][1] - 0.8) * 1000.0;
        (gap, metrics(&setup, &x, &sdf))
    };
    let loft = chamber(true).pieces[0].filling.as_ref().unwrap().loft_mm();
    assert!((loft - 37.6).abs() < 0.1, "{loft}");
    let (gap, m) = run(&chamber(true));
    let (flat, _) = run(&chamber(false));
    println!(
        "Daunenkammer: Höhe in der Mitte {gap:.1} mm (berechnet {loft:.1} mm, ohne Füllung {flat:.1} mm), Naht max {:.2} mm",
        m.seam_max * 1000.0
    );
    assert!(gap > 0.8 * loft as f32 && gap < 1.15 * loft as f32, "{gap}");
    assert!(flat < 8.0, "{flat}");
    assert!(m.seam_max < 0.005);
}

/// Auto-Anpassung: ein um 25 % zu schmal geschnittenes T-Shirt spannt auf der Figur. Die
/// gemessene Querdehnung führt zu einer Streckung des Schnitts, danach ist die Spannung
/// wieder etwa wie beim richtig weiten Shirt.
#[test]
fn auto_anpassung_weitet_ein_zu_enges_shirt() {
    use gs_sim::autofit::fit_pieces;
    let avatar = build_mannequin();
    let sdf = Sdf::for_avatar(&avatar);
    let plain = gs_model::presets::tshirt_project();
    let shrink = |p: &gs_model::Project, s: &[(String, f64, f64)]| {
        let mut q = p.clone();
        for (id, sx, sy) in s {
            q = gs_model::Command::ScalePiece {
                id: id.clone(),
                sx: *sx,
                sy: *sy,
            }
            .apply(&q)
            .unwrap();
        }
        q
    };
    let ids: Vec<String> = plain.pieces.iter().map(|p| p.id.clone()).collect();
    let tight = shrink(
        &plain,
        &ids.iter()
            .map(|i| (i.clone(), 0.75, 1.0))
            .collect::<Vec<_>>(),
    );
    let run = |p: &gs_model::Project| {
        let prep = prepare_simulation(p, &avatar);
        let mut solver = CpuSolver::new(prep.setup.clone(), sdf.clone());
        solver.step(180, 1.0 / 60.0);
        let x = solver.positions();
        (
            metrics(&prep.setup, &x, &sdf),
            fit_pieces(&prep.mesh, &x, 1.0),
        )
    };
    let (m_plain, f_plain) = run(&plain);
    let (m_tight, f_tight) = run(&tight);
    let fix: Vec<(String, f64, f64)> = f_tight
        .iter()
        .map(|f| (f.piece_id.clone(), f.scale[0], f.scale[1]))
        .collect();
    let (m_fixed, _) = run(&shrink(&tight, &fix));
    for (a, b) in f_plain.iter().zip(&f_tight) {
        println!(
            "{}: Dehnung x {:.3} → eng {:.3}, Vorschlag x {:.3} y {:.3}",
            a.piece_id, a.stretch[0], b.stretch[0], b.scale[0], b.scale[1]
        );
    }
    println!(
        "Dehnung mittel: richtig {:.2} %, eng {:.2} %, angepasst {:.2} %; Naht max angepasst {:.2} mm",
        m_plain.strain_mean * 100.0,
        m_tight.strain_mean * 100.0,
        m_fixed.strain_mean * 100.0,
        m_fixed.seam_max * 1000.0
    );
    let body = |f: &[gs_sim::autofit::PieceFit]| {
        f.iter()
            .filter(|p| p.piece_id == "front" || p.piece_id == "back")
            .map(|p| p.scale[0])
            .fold(f64::MAX, f64::min)
    };
    assert!(
        body(&f_tight) > 1.05,
        "Rumpf wird weiter: {}",
        body(&f_tight)
    );
    assert!(m_tight.strain_mean > m_plain.strain_mean + 0.005);
    assert!(
        m_fixed.strain_mean
            < m_tight.strain_mean - 0.5 * (m_tight.strain_mean - m_plain.strain_mean),
        "Spannung mindestens zur Hälfte abgebaut"
    );
    assert_eq!(m_fixed.inside, 0);
    assert!(m_fixed.seam_max < 0.01);
}
