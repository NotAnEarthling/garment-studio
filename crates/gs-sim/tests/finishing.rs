//! Gummizug, Kräuseln und Einlagen in der Simulation.

use glam::Vec3;
use gs_model::presets::{self, fabrics, rectangle_piece, tshirt_project};
use gs_model::*;
use gs_sim::drape::{drape_initial, drape_project, drape_sdf, drape_stand, evaluate_drape};
use gs_sim::finishing::apply_finishing;
use gs_sim::{CpuSolver, Solver, build_sim_setup};

fn jersey() -> Fabric {
    fabrics().into_iter().find(|f| f.id == "jersey").unwrap()
}

/// Fallversuch mit einer Probe, die vorher bearbeitet wird.
fn drape_with(edit: impl Fn(&mut Piece), seconds: f32) -> (Project, Vec<[f32; 4]>) {
    let mut project = drape_project(&jersey(), 12.0);
    edit(&mut project.pieces[0]);
    project.sim.sew_time = 0.5;
    let (mesh, initial) = drape_initial(&project);
    let setup = build_sim_setup(&project, &mesh, &initial);
    let mut solver = CpuSolver::new(setup, drape_sdf(&drape_stand()));
    solver.step((seconds * 60.0) as usize, 1.0 / 60.0);
    (project, solver.positions())
}

#[test]
fn projekte_ohne_verarbeitung_bleiben_unveraendert() {
    let p = tshirt_project();
    let mesh = gs_mesh::build_garment_mesh(&p);
    let initial = vec![Vec3::ZERO; mesh.vertex_count()];
    let mut setup = build_sim_setup(&p, &mesh, &initial);
    assert!(setup.params.iter().all(|q| q[3] == 0.0));
    let before = setup.params.clone();
    let report = apply_finishing(&p, &mesh, &mut setup);
    assert_eq!(report, Default::default());
    assert_eq!(setup.params, before);
}

#[test]
fn kraeuselfaden_zieht_die_linie_auf_die_eingestellte_laenge() {
    let line = |pc: &mut Piece| {
        pc.internal_lines.push(InternalLine {
            id: "linie".into(),
            points: vec![[-120.0, 0.0], [120.0, 0.0]],
            fold_angle: 180.0,
        });
    };
    let gathered = |pc: &mut Piece| {
        line(pc);
        pc.elastics.push(Elastic {
            id: "k".into(),
            along: Along::Line {
                line_id: "linie".into(),
            },
            kind: ElasticKind::Gather,
            ratio: 0.5,
            force: ELASTIC_FORCE,
        });
    };
    let (project, x) = drape_with(gathered, 2.0);
    let mesh = gs_mesh::build_garment_mesh(&project);
    let (_, chain) = &mesh.pieces[0].lines[0];
    let p = |v: u32| Vec3::from_slice(&x[v as usize]);
    let along: f32 = chain.windows(2).map(|w| p(w[0]).distance(p(w[1]))).sum();
    // 240 mm Linie auf die Hälfte gerafft
    assert!((along - 0.12).abs() < 0.012, "Linienlänge {along}");
    // Der Stoff daneben behält seine Länge und wirft Falten: Höhenunterschiede
    // der Punkte nahe der Linie (über dem Teller) im Zentimeterbereich.
    let near: Vec<f32> = (0..mesh.vertex_count())
        .filter(|&v| {
            let r = mesh.rest2d[v];
            r[1].abs() < 40.0 && r[0].abs() < 100.0
        })
        .map(|v| x[v][1])
        .collect();
    let (lo, hi) = near
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), &y| (a.min(y), b.max(y)));
    assert!(hi - lo > 0.008, "Faltenhöhe {}", hi - lo);
    // Ohne Kräuselfaden bleibt die Linie lang
    let (_, y) = drape_with(line, 2.0);
    let q = |v: u32| Vec3::from_slice(&y[v as usize]);
    let flat: f32 = chain.windows(2).map(|w| q(w[0]).distance(q(w[1]))).sum();
    assert!(flat > 0.22, "ohne Kräuseln {flat}");
}

#[test]
fn gummizug_an_der_kante_rafft_den_rand() {
    // Probe ist ein 64-Eck; Kanten 0 bis 15 sind ein Viertel des Umfangs
    let elastic = |pc: &mut Piece| {
        for e in 0..16 {
            pc.elastics.push(Elastic {
                id: format!("g{e}"),
                along: Along::Edge {
                    edge: e,
                    from: 0.0,
                    to: 1.0,
                },
                kind: ElasticKind::Elastic,
                ratio: 0.6,
                force: ELASTIC_FORCE,
            });
        }
    };
    let (project, x) = drape_with(elastic, 2.0);
    let mesh = gs_mesh::build_garment_mesh(&project);
    let info = &mesh.pieces[0];
    let p = |v: u32| Vec3::from_slice(&x[v as usize]);
    let rim = |range: std::ops::Range<usize>| -> (f32, f32) {
        let mut chain: Vec<u32> = info
            .boundary_at
            .iter()
            .zip(&info.boundary)
            .filter(|((e, _), _)| range.contains(e))
            .map(|(_, &v)| v)
            .collect();
        let after = info
            .boundary_at
            .iter()
            .position(|(e, f)| *e == range.end % 64 && *f == 0.0)
            .unwrap();
        chain.push(info.boundary[after]);
        let now: f32 = chain.windows(2).map(|w| p(w[0]).distance(p(w[1]))).sum();
        let rest: f64 = chain
            .windows(2)
            .map(|w| {
                let (a, b) = (mesh.rest2d[w[0] as usize], mesh.rest2d[w[1] as usize]);
                (a[0] - b[0]).hypot(a[1] - b[1]) / 1000.0
            })
            .sum();
        (now, rest as f32)
    };
    let (now, rest) = rim(0..16);
    assert!(
        now / rest < 0.72 && now / rest > 0.5,
        "Gummizug {now} von {rest}"
    );
    // die übrigen Viertel bleiben ungerafft
    let (now2, rest2) = rim(32..48);
    assert!(now2 / rest2 > 0.9, "ohne Gummizug {now2} von {rest2}");
}

#[test]
fn einlage_versteift_den_stoff_im_fallversuch() {
    let (_, plain) = drape_with(|_| {}, 3.0);
    let (project, stiff) = drape_with(
        |pc| {
            pc.interfacings
                .push(Interfacing::preset("e", InterfacingArea::Piece, 2))
        },
        3.0,
    );
    let (a, b) = (
        evaluate_drape(&plain).coefficient,
        evaluate_drape(&stiff).coefficient,
    );
    assert!(b > a + 0.1, "ohne {a}, mit Einlage {b}");
    // Einlage macht schwerer
    let mesh = gs_mesh::build_garment_mesh(&project);
    let s = build_sim_setup(&project, &mesh, &vec![Vec3::ZERO; mesh.vertex_count()]);
    let mut q = project.clone();
    q.pieces[0].interfacings.clear();
    let t = build_sim_setup(&q, &mesh, &vec![Vec3::ZERO; mesh.vertex_count()]);
    let mass = |s: &gs_sim::SimSetup| -> f32 { s.free_inv_mass.iter().map(|w| 1.0 / w).sum() };
    let (ms, mt) = (mass(&s), mass(&t));
    let jersey_gsm = jersey().density as f32;
    assert!(
        ((ms / mt) - (jersey_gsm + 80.0) / jersey_gsm).abs() < 0.01,
        "Masse {ms} statt {mt}"
    );
}

#[test]
fn einlage_als_kantenstreifen_trifft_nur_den_rand() {
    let mut p = drape_project(&jersey(), 12.0);
    p.pieces[0].interfacings.push(Interfacing::preset(
        "e",
        InterfacingArea::Edge {
            edge: 0,
            width: 30.0,
        },
        1,
    ));
    let mesh = gs_mesh::build_garment_mesh(&p);
    let mut setup = build_sim_setup(&p, &mesh, &vec![Vec3::ZERO; mesh.vertex_count()]);
    let report = apply_finishing(&p, &mesh, &mut setup);
    assert!(
        report.interfaced_vertices > 3 && report.interfaced_vertices < 40,
        "{report:?}"
    );
}

#[test]
fn ungleich_lange_naht_wird_gekraeuselt() {
    // 600 mm Kante gegen 300 mm Kante
    let mut p = presets::empty_project();
    p.pieces
        .push(rectangle_piece("rock", "Rock", 600.0, 300.0, 0.0, 0.0));
    p.pieces
        .push(rectangle_piece("bund", "Bund", 300.0, 60.0, 0.0, 400.0));
    p.seams.push(Seam::simple(
        "n",
        SeamSide::whole("rock", 2),
        SeamSide::whole("bund", 0),
        SeamDirection::Opposite,
    ));
    let mesh = gs_mesh::build_garment_mesh(&p);
    let setup = build_sim_setup(&p, &mesh, &vec![Vec3::ZERO; mesh.vertex_count()]);
    let shrunk: Vec<f32> = setup
        .params
        .iter()
        .map(|q| q[3])
        .filter(|&s| s > 0.0)
        .collect();
    // Rand voll auf die halbe Länge gerafft, der Streifen daneben allmählich weniger
    let full = shrunk.iter().filter(|&&s| (s - 0.5).abs() < 0.01).count();
    assert!(full >= 50, "{full} Kanten voll gerafft");
    assert!(shrunk.iter().all(|&s| s <= 0.5 + 1e-4));
    assert!(shrunk.iter().any(|&s| s > 0.1 && s < 0.4));
}

/// Median von Netzkantenlänge jetzt / Ruhelänge für Kanten mit Mitte im Kreis `r` (mm).
fn edge_ratio_within(mesh: &gs_mesh::GarmentMesh, x: &[[f32; 4]], r: f64) -> f64 {
    let mut ratios = vec![];
    for t in &mesh.triangles {
        for (a, c) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (pa, pc) = (mesh.rest2d[a as usize], mesh.rest2d[c as usize]);
            let m = [(pa[0] + pc[0]) / 2.0, (pa[1] + pc[1]) / 2.0];
            if m[0].hypot(m[1]) < r {
                let rest = (pa[0] - pc[0]).hypot(pa[1] - pc[1]);
                let now = Vec3::from_slice(&x[a as usize])
                    .distance(Vec3::from_slice(&x[c as usize])) as f64
                    * 1000.0;
                ratios.push(now / rest);
            }
        }
    }
    ratios.sort_by(f64::total_cmp);
    ratios[ratios.len() / 2]
}

#[test]
fn dampf_schrumpft_den_stoff_an_der_stelle() {
    // 20 % Schrumpf in einem Kreis von 100 mm Radius um die Mitte der 300-mm-Probe
    let steamed = |pc: &mut Piece| {
        pc.steams.push(Steam {
            id: "d".into(),
            at: [0.0, 0.0],
            radius: 100.0,
            hardness: 1.0,
            amount: -0.2,
        });
    };
    let (project, x) = drape_with(steamed, 2.0);
    let mesh = gs_mesh::build_garment_mesh(&project);
    let inner = edge_ratio_within(&mesh, &x, 60.0);
    assert!((inner - 0.8).abs() < 0.03, "im Kreis {inner:.3}");
    // ohne Dampf bleibt der Stoff so lang wie geschnitten
    let (_, y) = drape_with(|_| {}, 2.0);
    let plain = edge_ratio_within(&mesh, &y, 60.0);
    assert!((plain - 1.0).abs() < 0.03, "ohne Dampf {plain:.3}");
    assert!(x.iter().all(|p| p.iter().all(|v| v.is_finite())));
}

#[test]
fn heftstich_zieht_zwei_stellen_zusammen() {
    let run = |length: f64| {
        let mut project = drape_project(&jersey(), 12.0);
        project.sim.sew_time = 0.5;
        let id = project.pieces[0].id.clone();
        project.trims.tacks.push(Tack {
            length,
            ..Tack::new("h", &id, [-100.0, 0.0], &id, [100.0, 0.0])
        });
        let (mesh, initial) = drape_initial(&project);
        let setup = build_sim_setup(&project, &mesh, &initial);
        let mut solver = CpuSolver::new(setup, drape_sdf(&drape_stand()));
        solver.step(120, 1.0 / 60.0);
        let x = solver.positions();
        let v = mesh.nearest_vertex(&id, [-100.0, 0.0]).unwrap() as usize;
        let w = mesh.nearest_vertex(&id, [100.0, 0.0]).unwrap() as usize;
        Vec3::from_slice(&x[v]).distance(Vec3::from_slice(&x[w])) * 1000.0
    };
    let closed = run(0.0);
    assert!(closed < 3.0, "Abstand {closed:.1} mm");
    // mit Fadenlänge 30 mm bleiben die Stellen so weit auseinander
    let loose = run(30.0);
    assert!((loose - 30.0).abs() < 3.0, "Abstand {loose:.1} mm");
}

#[test]
fn klettverschluss_haelt_die_baender_aufeinander() {
    // Oben festgehaltenes Teil A, Teil B hängt nur am Klett: Hakenband unten auf A,
    // Flauschband oben auf B, 30 mm Überlappung, Lagen 3 mm auseinander
    use gs_model::HookLoop;
    let run = |fastened: bool| {
        let mut project = presets::empty_project();
        project.sim.sew_time = 0.5;
        let mut a = rectangle_piece("a", "A", 100.0, 150.0, 0.0, 0.0);
        a.layer = 1;
        let b = rectangle_piece("b", "B", 100.0, 150.0, 0.0, 0.0);
        project.pieces = vec![a, b];
        project.trims.hook_loops.push(HookLoop {
            fastened,
            ..HookLoop::new(
                "k",
                "a",
                [[-40.0, 15.0], [40.0, 15.0]],
                "b",
                [[-40.0, 135.0], [40.0, 135.0]],
            )
        });
        let mesh = gs_mesh::build_garment_mesh(&project);
        let ib = mesh.piece("b").unwrap();
        let in_b = |v: usize| (ib.vertex_start..ib.vertex_start + ib.vertex_count).contains(&v);
        let initial: Vec<Vec3> = mesh
            .rest2d
            .iter()
            .enumerate()
            .map(|(v, q)| {
                let (dy, z) = if in_b(v) {
                    (-0.120, -0.003)
                } else {
                    (0.0, 0.0)
                };
                Vec3::new(
                    2.0 + q[0] as f32 / 1000.0,
                    1.0 + dy + q[1] as f32 / 1000.0,
                    z,
                )
            })
            .collect();
        let mut setup = build_sim_setup(&project, &mesh, &initial);
        for v in 0..setup.count {
            if !in_b(v) && mesh.rest2d[v][1] > 149.0 {
                setup.particles[v][3] = 0.0;
            }
        }
        let mut solver = CpuSolver::new(setup, drape_sdf(&drape_stand()));
        solver.step(180, 1.0 / 60.0);
        let x = solver.positions();
        let p = |pid: &str, pt: [f64; 2]| {
            let v = mesh.nearest_vertex(pid, pt).unwrap() as usize;
            let off = (mesh.rest2d[v][0] - pt[0]).hypot(mesh.rest2d[v][1] - pt[1]) as f32;
            (Vec3::from_slice(&x[v]), off)
        };
        // Abstand der Bandmitten abzüglich des Netzversatzes in der Fläche
        let gaps: Vec<f32> = [-40.0, 0.0, 40.0]
            .iter()
            .map(|&s| {
                let ((pa, oa), (pb, ob)) = (p("a", [s, 15.0]), p("b", [s, 135.0]));
                pa.distance(pb) * 1000.0 - oa - ob
            })
            .collect();
        // Länge des Flauschbands im Verhältnis zur Ruhelage der gemessenen Punkte
        let (v1, v2) = (
            mesh.nearest_vertex("b", [-40.0, 135.0]).unwrap() as usize,
            mesh.nearest_vertex("b", [40.0, 135.0]).unwrap() as usize,
        );
        let rest = (mesh.rest2d[v1][0] - mesh.rest2d[v2][0])
            .hypot(mesh.rest2d[v1][1] - mesh.rest2d[v2][1]) as f32;
        let strip =
            80.0 * Vec3::from_slice(&x[v1]).distance(Vec3::from_slice(&x[v2])) * 1000.0 / rest;
        (gaps, strip)
    };
    let (closed, strip) = run(true);
    let (open, _) = run(false);
    println!("Klett: zu {closed:?} mm, Flauschband {strip:.1} mm, offen {open:?} mm");
    for g in &closed {
        assert!(*g < 3.0, "Klett hält nicht: {g:.1} mm");
    }
    assert!((strip - 80.0).abs() < 4.0, "Band verzogen: {strip:.1} mm");
    // offen fällt B herunter (frei, ohne Boden)
    assert!(open.iter().all(|g| *g > 50.0), "{open:?}");
}

#[test]
fn schnuerung_zieht_die_oesenreihen_auf_den_abstand() {
    // zwei Bahnen 100 × 200 mm nebeneinander, 100 mm Lücke, ohne Schwerkraft;
    // je vier Ösen 10 mm von der Innenkante, im Zickzack geschnürt
    use gs_model::{Eyelet, Lacing};
    let run = |gap: f64| {
        let mut project = presets::empty_project();
        project.sim.sew_time = 0.5;
        project.sim.gravity = 0.0;
        project.pieces = vec![
            rectangle_piece("a", "A", 100.0, 200.0, 0.0, 0.0),
            rectangle_piece("b", "B", 100.0, 200.0, 0.0, 0.0),
        ];
        let mut eyelets = vec![];
        for y in [30.0, 80.0, 130.0, 180.0] {
            eyelets.push(Eyelet {
                piece_id: "a".into(),
                at: [40.0, y],
            });
            eyelets.push(Eyelet {
                piece_id: "b".into(),
                at: [-40.0, y],
            });
        }
        if gap > 0.0 {
            project.trims.lacings.push(Lacing {
                gap,
                ..Lacing::new("s", eyelets)
            });
        }
        let mesh = gs_mesh::build_garment_mesh(&project);
        let ib = mesh.piece("b").unwrap();
        let in_b = |v: usize| (ib.vertex_start..ib.vertex_start + ib.vertex_count).contains(&v);
        // A links (Mitte x = −100 mm), B rechts (Mitte x = +100 mm)
        let initial: Vec<Vec3> = mesh
            .rest2d
            .iter()
            .enumerate()
            .map(|(v, q)| {
                let dx = if in_b(v) { 0.1 } else { -0.1 };
                Vec3::new(
                    2.0 + dx + q[0] as f32 / 1000.0,
                    1.0 + q[1] as f32 / 1000.0,
                    0.0,
                )
            })
            .collect();
        let setup = build_sim_setup(&project, &mesh, &initial);
        let mut solver = CpuSolver::new(setup, drape_sdf(&drape_stand()));
        solver.step(120, 1.0 / 60.0);
        let x = solver.positions();
        [30.0, 80.0, 130.0, 180.0]
            .iter()
            .map(|&y| {
                let a = x[mesh.nearest_vertex("a", [40.0, y]).unwrap() as usize];
                let b = x[mesh.nearest_vertex("b", [-40.0, y]).unwrap() as usize];
                Vec3::from_slice(&b).distance(Vec3::from_slice(&a)) * 1000.0
            })
            .collect::<Vec<f32>>()
    };
    let tight = run(20.0);
    let loose = run(200.0);
    let none = run(0.0);
    println!(
        "Schnürung: angezogen {tight:?} mm, lose (Reihenabstand 200 mm) {loose:?} mm, ohne {none:?} mm"
    );
    // angezogen: kein Querstück länger als die Schnur, im Mittel fast straff
    let mean = tight.iter().sum::<f32>() / tight.len() as f32;
    assert!(tight.iter().all(|d| *d < 21.5) && mean > 17.0, "{tight:?}");
    // eine zu lange Schnur drückt nicht: alles wie ohne Schnürung
    for (l, n) in loose.iter().zip(&none) {
        assert!((l - n).abs() < 0.5, "{loose:?} {none:?}");
    }
}

/// Paspel als Freiträger: ein 55 × 40 mm Jerseystreifen, 15 mm eingespannt (40 mm frei).
/// Nach Peirce (Biegelänge c = (EI/w)^⅓): ohne Paspel c ≈ 8 mm, der Streifen hängt fast
/// senkrecht (Spitze ≈ 4 cm tiefer). Zwei 3-mm-Paspeln an den Längskanten tragen ihn
/// samt ihrem Gewicht mit c ≈ 3 cm: Sehnenwinkel um 15°, Spitze ≈ 1 cm tiefer.
#[test]
fn paspel_versteift_den_rand() {
    let droop = |piped: bool| {
        let mut p = presets::empty_project();
        p.pins.clear();
        let mut pc = rectangle_piece("s", "Streifen", 55.0, 40.0, 0.0, 0.0);
        pc.fabric_id = jersey().id;
        pc.resolution = 10.0;
        p.fabrics = vec![jersey()];
        p.pieces = vec![pc];
        p.sim.sew_time = 0.0;
        if piped {
            for e in [0, 2] {
                p.trims
                    .pipings
                    .push(Piping::new(&format!("p{e}"), SeamSide::whole("s", e)));
            }
        }
        let mesh = gs_mesh::build_garment_mesh(&p);
        let y0 = 1.5f32;
        let initial: Vec<Vec3> = mesh
            .rest2d
            .iter()
            .map(|q| Vec3::new(q[0] as f32 / 1000.0, y0, -q[1] as f32 / 1000.0))
            .collect();
        let mut setup = build_sim_setup(&p, &mesh, &initial);
        let report = apply_finishing(&p, &mesh, &mut setup);
        assert_eq!(report.piped_vertices > 0, piped, "{report:?}");
        let x_min = initial.iter().map(|v| v.x).fold(f32::MAX, f32::min);
        let x_max = initial.iter().map(|v| v.x).fold(f32::MIN, f32::max);
        let mut solver = CpuSolver::new(setup, drape_sdf(&drape_stand()));
        for (i, v) in initial.iter().enumerate() {
            if v.x < x_min + 0.015 {
                solver.set_fixed(i, Some(*v));
            }
        }
        solver.step(240, 1.0 / 60.0);
        let x = solver.positions();
        initial
            .iter()
            .zip(&x)
            .filter(|(v, _)| v.x > x_max - 0.005)
            .map(|(_, q)| y0 - q[1])
            .fold(0.0f32, f32::max)
    };
    let (plain, piped) = (droop(false), droop(true));
    println!("Freiträger 40 mm frei: Spitze sinkt ohne Paspel {plain:.3} m, mit {piped:.3} m");
    assert!(plain > 0.03, "Jersey hängt herab: {plain}");
    assert!(
        piped < 0.02 && piped < 0.5 * plain,
        "Paspel trägt: {piped} / {plain}"
    );
}
