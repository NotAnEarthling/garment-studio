//! Rendert Vorher/Nachher-Bilder einer Vorlage ohne Fenster nach `docs/bilder`.
//!
//! Aufruf: `cargo run --release -p gs-render --bin gs-shots [-- Zielordner [tshirt|rock|fall|figur|karten|requisit|stoff-requisit|groessen|durch|verarbeitung|stoffmodell] [Bilder] [frau|mann|puppe]]`
//! Beim Rock beginnen die Dateinamen mit `rock-`.

use glam::Vec3;
use gs_avatar::human::{Figure, HumanParams, build_human};
use gs_avatar::{Sdf, build_mannequin};
use gs_model::presets::{skirt_project, tshirt_project};
use gs_render::*;
use gs_sim::{CpuSolver, GpuContext, GpuSolver, Solver, metrics, prepare_simulation};
use image::{RgbaImage, imageops};
use std::time::Instant;

const FRAMES: usize = 180;
const SIZE: [u32; 2] = [800, 1000];

fn views() -> Vec<(&'static str, OrbitCamera)> {
    let base = OrbitCamera::default();
    vec![
        (
            "vorn",
            OrbitCamera {
                target: Vec3::new(0.0, 0.9, 0.0),
                distance: 3.4,
                ..base
            },
        ),
        (
            "schraeg",
            OrbitCamera {
                target: Vec3::new(0.0, 0.9, 0.0),
                yaw: 0.65,
                pitch: 0.12,
                distance: 3.4,
                ..base
            },
        ),
        (
            "hinten",
            OrbitCamera {
                target: Vec3::new(0.0, 0.9, 0.0),
                yaw: std::f32::consts::PI,
                distance: 3.4,
                ..base
            },
        ),
        (
            "schulter",
            OrbitCamera {
                target: Vec3::new(0.22, 1.32, 0.0),
                yaw: 0.9,
                pitch: 0.25,
                distance: 0.95,
                ..base
            },
        ),
    ]
}

fn side_by_side(a: &RgbaImage, b: &RgbaImage) -> RgbaImage {
    let gap = 16;
    let mut out = RgbaImage::from_pixel(
        a.width() + b.width() + gap,
        a.height().max(b.height()),
        image::Rgba([255, 255, 255, 255]),
    );
    imageops::overlay(&mut out, a, 0, 0);
    imageops::overlay(&mut out, b, (a.width() + gap) as i64, 0);
    out
}

/// Fallversuch für einige Stoffe nebeneinander, schräg von oben (`fall-*.png`).
fn drape_shots(dir: &str, frames: usize) {
    use gs_sim::drape::*;
    let ctx = GpuContext::new_headless().expect("GPU oder Software-Vulkan nötig");
    let renderer = Renderer::new(&ctx.device);
    let stand = drape_stand();
    let sdf = drape_sdf(&stand);
    let stand_gpu = AvatarGpu::new(&ctx.device, &stand);
    let cam = OrbitCamera {
        target: Vec3::new(0.0, DISC_HEIGHT - 0.04, 0.0),
        yaw: 0.3,
        pitch: 0.6,
        distance: 0.75,
        ..OrbitCamera::default()
    };
    let mut row: Option<RgbaImage> = None;
    for id in ["silk", "jersey", "poplin", "denim"] {
        let fabric = gs_model::presets::fabrics()
            .into_iter()
            .find(|f| f.id == id)
            .unwrap();
        let project = drape_project(&fabric, 6.0);
        let (mesh, initial) = drape_initial(&project);
        let setup = gs_sim::build_sim_setup(&project, &mesh, &initial);
        let mut solver = GpuSolver::new(&ctx, setup, &sdf).expect("GPU-Solver");
        solver.step(frames, 1.0 / 60.0);
        let r = evaluate_drape(&solver.positions());
        println!(
            "{}: Fallkoeffizient {:.2}, {} Falten",
            fabric.name, r.coefficient, r.nodes
        );
        let colors = vec![piece_color(1); mesh.vertex_count()];
        let cloth = ClothGpu::new(
            &renderer,
            &ctx.device,
            Some(solver.particles_buffer()),
            mesh.vertex_count(),
            &mesh.triangles,
            &mesh.seam_pairs,
            &colors,
        );
        let img = renderer.capture(
            &ctx,
            [600, 600],
            &cam,
            &Scene {
                avatar: Some(&stand_gpu),
                prop: None,
                cloth: Some(&cloth),
                trims: None,
                show_avatar: true,
            },
        );
        img.save(format!("{dir}/fall-{id}.png")).unwrap();
        row = Some(match row {
            None => img,
            Some(prev) => side_by_side(&prev, &img),
        });
    }
    let path = format!("{dir}/fall-vergleich.png");
    row.unwrap().save(&path).unwrap();
    println!("{path}");
}

/// Zwei T-Shirts übereinander: innen Gr. 38 (Lage 0), außen aus `fabric` in
/// Lage `outer_layer`. `outer` ist eine Größe aus dem Größensatz („42“) oder
/// `x1.1` für das früher benutzte, um 10 % hochskalierte innere Shirt.
fn layered_project(fabric: &str, outer: &str, outer_layer: u32) -> gs_model::Project {
    use gs_model::presets::layered_tshirts;
    let Some(f) = outer.strip_prefix('x') else {
        return layered_tshirts(fabric, outer, outer_layer);
    };
    let scale: f64 = f.parse().expect("Faktor");
    let mut p = layered_tshirts(fabric, "38", outer_layer);
    for pc in p.pieces.iter_mut().filter(|pc| pc.id.ends_with("-2")) {
        for pt in &mut pc.outline {
            pt.x *= scale;
            pt.y *= scale;
            for h in [&mut pt.handle_in, &mut pt.handle_out]
                .into_iter()
                .flatten()
            {
                h[0] *= scale;
                h[1] *= scale;
            }
        }
    }
    p
}

/// Lagentest (`lagen.png`): oben das äußere Shirt als hochskaliertes inneres
/// (vorher), unten gradiert auf Gr. `LAYER_OUTER_SIZE` (nachher); links schräg
/// vorn, rechts Schulter und Achsel.
fn layer_shots(dir: &str, frames: usize) {
    let ctx = GpuContext::new_headless().expect("GPU oder Software-Vulkan nötig");
    let renderer = Renderer::new(&ctx.device);
    let woman = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let front = OrbitCamera {
        target: Vec3::new(0.0, 1.15, 0.0),
        yaw: 0.55,
        pitch: 0.12,
        distance: 2.0,
        ..OrbitCamera::default()
    };
    let armpit = OrbitCamera {
        target: Vec3::new(0.2, 1.2, 0.0),
        yaw: 1.0,
        pitch: -0.3,
        distance: 0.8,
        ..OrbitCamera::default()
    };
    let mut rows = Vec::new();
    for (outer, name) in [("x1.1", "vorher"), (LAYER_OUTER_SIZE, "nachher")] {
        let p = layered_project("denim-light", outer, 1);
        let sdf = Sdf::for_avatar(&woman);
        let prep = prepare_simulation(&p, &woman);
        let colors: Vec<[u8; 4]> = prep
            .mesh
            .piece_of
            .iter()
            .map(|&i| piece_color(p.pieces[i as usize].layer as usize * 3 + 1))
            .collect();
        let mut solver = CpuSolver::new(prep.setup.clone(), sdf.clone());
        solver.step(frames, 1.0 / 60.0);
        let m = metrics(&prep.setup, solver.x(), &sdf);
        println!(
            "zwei Lagen, außen {outer}: Naht max {:.2} mm; Dehnung mittel {:.2} %, max {:.0} %; in der Figur {}",
            m.seam_max * 1000.0,
            m.strain_mean * 100.0,
            m.strain_max * 100.0,
            m.inside
        );
        let cloth = ClothGpu::new(
            &renderer,
            &ctx.device,
            None,
            prep.setup.count,
            &prep.mesh.triangles,
            &prep.mesh.seam_pairs,
            &colors,
        );
        cloth.upload(&ctx.queue, solver.x());
        let a = AvatarGpu::new(&ctx.device, &woman);
        let scene = Scene {
            avatar: Some(&a),
            prop: None,
            cloth: Some(&cloth),
            show_avatar: true,
            trims: None,
        };
        let shots: Vec<RgbaImage> = [&front, &armpit]
            .iter()
            .map(|cam| renderer.capture(&ctx, [640, 900], cam, &scene))
            .collect();
        let row = side_by_side(&shots[0], &shots[1]);
        row.save(format!("{dir}/lagen-{name}.png")).unwrap();
        rows.push(row);
    }
    let mut grid = RgbaImage::from_pixel(
        rows[0].width(),
        rows[0].height() * 2 + 16,
        image::Rgba([255, 255, 255, 255]),
    );
    imageops::overlay(&mut grid, &rows[0], 0, 0);
    imageops::overlay(&mut grid, &rows[1], 0, (rows[0].height() + 16) as i64);
    grid.save(format!("{dir}/lagen-vorher-nachher.png"))
        .unwrap();
    println!("{dir}/lagen-*.png");
}

/// Größe des äußeren Shirts im Lagentest (innen Gr. 38).
const LAYER_OUTER_SIZE: &str = "44";

/// Rechnet ein Projekt auf der CPU und nimmt es von schräg vorn auf.
fn cpu_shot(
    ctx: &GpuContext,
    renderer: &Renderer,
    project: &gs_model::Project,
    avatar: &gs_avatar::AvatarData,
    frames: usize,
    cam: &OrbitCamera,
    label: &str,
) -> RgbaImage {
    let sdf = Sdf::for_avatar(avatar);
    let prep = prepare_simulation(project, avatar);
    let colors: Vec<[u8; 4]> = prep
        .mesh
        .piece_of
        .iter()
        .map(|&p| piece_color(project.pieces[p as usize].layer as usize * 3 + 1))
        .collect();
    let t0 = Instant::now();
    let mut solver = CpuSolver::new(prep.setup.clone(), sdf.clone());
    solver.step(frames, 1.0 / 60.0);
    let m = metrics(&prep.setup, solver.x(), &sdf);
    println!(
        "{label}: {} Punkte, {:.0} s; Naht max {:.2} mm; Dehnung mittel {:.2} %, max {:.0} %; in der Figur {}",
        prep.setup.count,
        t0.elapsed().as_secs_f64(),
        m.seam_max * 1000.0,
        m.strain_mean * 100.0,
        m.strain_max * 100.0,
        m.inside
    );
    let cloth = ClothGpu::new(
        renderer,
        &ctx.device,
        None,
        prep.setup.count,
        &prep.mesh.triangles,
        &prep.mesh.seam_pairs,
        &colors,
    );
    cloth.upload(&ctx.queue, solver.x());
    let a = AvatarGpu::new(&ctx.device, avatar);
    renderer.capture(
        ctx,
        [640, 900],
        cam,
        &Scene {
            avatar: Some(&a),
            prop: None,
            cloth: Some(&cloth),
            show_avatar: true,
            trims: None,
        },
    )
}

/// Stoffmodell (`stoffmodell-*.png`): Fallversuch über die Bibliothek, T-Shirt in
/// Standard- und feiner Qualität, zwei Lagen übereinander mit und ohne Lagenregel.
fn fabric_model_shots(dir: &str, frames: usize) {
    use gs_sim::drape::*;
    let ctx = GpuContext::new_headless().expect("GPU oder Software-Vulkan nötig");
    let renderer = Renderer::new(&ctx.device);
    // 1. Fallversuch, acht Stoffe in zwei Reihen
    let stand = drape_stand();
    let stand_gpu = AvatarGpu::new(&ctx.device, &stand);
    let dcam = OrbitCamera {
        target: Vec3::new(0.0, DISC_HEIGHT - 0.04, 0.0),
        yaw: 0.3,
        pitch: 0.6,
        distance: 0.75,
        ..OrbitCamera::default()
    };
    let ids = [
        "chiffon",
        "viscose-jersey",
        "satin",
        "wool-crepe",
        "poplin",
        "denim",
        "canvas",
        "leather",
    ];
    let lib = gs_model::presets::fabrics();
    let tiles: Vec<RgbaImage> = ids
        .iter()
        .map(|id| {
            let fabric = lib.iter().find(|f| &f.id == id).unwrap();
            let project = drape_project(fabric, 6.0);
            let (mesh, initial) = drape_initial(&project);
            let setup = gs_sim::build_sim_setup(&project, &mesh, &initial);
            let mut solver = CpuSolver::new(setup, drape_sdf(&stand));
            solver.step(240, 1.0 / 60.0);
            let r = evaluate_drape(solver.x());
            println!(
                "{}: Fallkoeffizient {:.2}, {} Falten",
                fabric.name, r.coefficient, r.nodes
            );
            let cloth = ClothGpu::new(
                &renderer,
                &ctx.device,
                None,
                mesh.vertex_count(),
                &mesh.triangles,
                &mesh.seam_pairs,
                &vec![piece_color(1); mesh.vertex_count()],
            );
            cloth.upload(&ctx.queue, solver.x());
            renderer.capture(
                &ctx,
                [420, 420],
                &dcam,
                &Scene {
                    avatar: Some(&stand_gpu),
                    prop: None,
                    cloth: Some(&cloth),
                    show_avatar: true,
                    trims: None,
                },
            )
        })
        .collect();
    let row = |t: &[RgbaImage]| t[1..].iter().fold(t[0].clone(), |a, b| side_by_side(&a, b));
    let (top, bottom) = (row(&tiles[..4]), row(&tiles[4..]));
    let mut grid = RgbaImage::from_pixel(
        top.width(),
        top.height() + bottom.height() + 16,
        image::Rgba([255, 255, 255, 255]),
    );
    imageops::overlay(&mut grid, &top, 0, 0);
    imageops::overlay(&mut grid, &bottom, 0, (top.height() + 16) as i64);
    grid.save(format!("{dir}/stoffmodell-fall.png")).unwrap();

    // 2. Qualitätsstufen
    let woman = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let cam = OrbitCamera {
        target: Vec3::new(0.0, 1.15, 0.0),
        yaw: 0.55,
        pitch: 0.12,
        distance: 2.0,
        ..OrbitCamera::default()
    };
    let mut shots = Vec::new();
    for (name, res, steps) in [
        gs_model::presets::QUALITY_LEVELS[1],
        gs_model::presets::QUALITY_LEVELS[2],
    ] {
        let mut p = tshirt_project();
        for pc in &mut p.pieces {
            pc.resolution = res;
        }
        p.sim.substeps = steps;
        shots.push(cpu_shot(&ctx, &renderer, &p, &woman, frames, &cam, name));
    }
    side_by_side(&shots[0], &shots[1])
        .save(format!("{dir}/stoffmodell-qualitaet.png"))
        .unwrap();

    // 3. Zwei Lagen: ohne Lagenregel (beide Lage 0) und mit
    let mut shots = Vec::new();
    for layer in [0, 1] {
        let p = layered_project("denim-light", LAYER_OUTER_SIZE, layer);
        shots.push(cpu_shot(
            &ctx,
            &renderer,
            &p,
            &woman,
            frames,
            &cam,
            &format!("zwei Lagen, äußere Lage {layer}"),
        ));
    }
    side_by_side(&shots[0], &shots[1])
        .save(format!("{dir}/stoffmodell-lagen.png"))
        .unwrap();
    println!("{dir}/stoffmodell-*.png");
}

/// Kleidung folgt der Figur: Stoff auf Frau Gr. 38 simulieren, dann auf andere Figuren
/// und Posen wechseln (`figurwechsel-*.png`). Rechnet auf der CPU (wie die Tests).
fn refit_shots(dir: &str, frames: usize) {
    use gs_avatar::human::Pose;
    use gs_sim::refit::refit_solver;
    let ctx = GpuContext::new_headless().expect("GPU oder Software-Vulkan nötig");
    let renderer = Renderer::new(&ctx.device);
    let cam = OrbitCamera {
        target: Vec3::new(0.0, 0.88, 0.0),
        yaw: 0.55,
        pitch: 0.1,
        distance: 3.3,
        ..OrbitCamera::default()
    };
    let start = HumanParams::preset(Figure::Woman);
    let with = |f: &dyn Fn(&mut HumanParams)| {
        let mut p = start.clone();
        f(&mut p);
        p
    };
    let curvy = HumanParams {
        pose: start.pose,
        ..HumanParams::preset(Figure::WomanCurvy)
    };
    let shirt: Vec<(&str, HumanParams)> = vec![
        ("gr44", curvy.clone()),
        ("gehen", with(&|p| p.pose = Pose::Walking)),
        ("huefte", with(&|p| p.pose = Pose::HandsOnHips)),
    ];
    let skirt: Vec<(&str, HumanParams)> = vec![
        ("gr44", curvy),
        ("gehen", with(&|p| p.pose = Pose::Walking)),
        ("sitzen", with(&|p| p.pose = Pose::Sitting)),
    ];
    for (project, name, targets) in [
        (tshirt_project(), "shirt", shirt),
        (skirt_project(), "rock", skirt),
    ] {
        let old = build_human(&start).avatar;
        let sdf = Sdf::for_avatar(&old);
        let prep = prepare_simulation(&project, &old);
        let colors: Vec<[u8; 4]> = prep
            .mesh
            .piece_of
            .iter()
            .map(|&p| piece_color(p as usize))
            .collect();
        let mut base = CpuSolver::new(prep.setup.clone(), sdf.clone());
        base.step(frames, 1.0 / 60.0);
        let shot = |avatar: &gs_avatar::AvatarData, x: &[[f32; 4]]| {
            let cloth = ClothGpu::new(
                &renderer,
                &ctx.device,
                None,
                prep.setup.count,
                &prep.mesh.triangles,
                &prep.mesh.seam_pairs,
                &colors,
            );
            cloth.upload(&ctx.queue, x);
            let a = AvatarGpu::new(&ctx.device, avatar);
            renderer.capture(
                &ctx,
                [640, 1000],
                &cam,
                &Scene {
                    avatar: Some(&a),
                    prop: None,
                    cloth: Some(&cloth),
                    trims: None,
                    show_avatar: true,
                },
            )
        };
        let mut row = shot(&old, base.x());
        let mut naive_row: Option<RgbaImage> = None;
        for (label, params) in &targets {
            let new = build_human(params).avatar;
            let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
            s.set_positions(base.x());
            s.set_time(base.time());
            let t0 = Instant::now();
            let field =
                refit_solver(&mut s, &prep.setup, &old, &new, 6, 30).expect("gleiches Netz");
            let m = metrics(&prep.setup, s.x(), &field);
            let naive = metrics(&prep.setup, base.x(), &field);
            println!(
                "{name} → {label}: {} ms; Naht mittel {:.3} mm; Dehnung mittel {:.2} %; in der Figur {} (ohne Mitführen {})",
                t0.elapsed().as_millis(),
                m.seam_mean * 1000.0,
                m.strain_mean * 100.0,
                m.inside,
                naive.inside
            );
            let img = shot(&new, s.x());
            img.save(format!("{dir}/figurwechsel-{name}-{label}.png"))
                .unwrap();
            row = side_by_side(&row, &img);
            if *label == "gr44" {
                naive_row = Some(shot(&new, base.x()));
            }
        }
        let path = format!("{dir}/figurwechsel-{name}.png");
        row.save(&path).unwrap();
        println!("{path}");
        if let Some(n) = naive_row {
            let path = format!("{dir}/figurwechsel-{name}-ohne.png");
            n.save(&path).unwrap();
        }
    }
}

/// Stuhl und Fahrrad ohne Stoff (Haltung und Maße prüfen), `requisit-*.png`.
fn prop_preview(dir: &str) {
    use gs_avatar::human::Pose;
    use gs_avatar::props::prop_for;
    let ctx = GpuContext::new_headless().expect("GPU oder Software-Vulkan nötig");
    let renderer = Renderer::new(&ctx.device);
    for (name, fig) in [("frau", Figure::Woman), ("mann", Figure::Man)] {
        for (pname, pose) in [("sitzen", Pose::Sitting), ("rad", Pose::Cycling)] {
            let mut params = HumanParams::preset(fig);
            params.pose = pose;
            let human = build_human(&params);
            let prop = prop_for(&human).expect("Requisit");
            let a = AvatarGpu::new(&ctx.device, &human.avatar);
            let pg = AvatarGpu::new(&ctx.device, &prop.render_data(Vec3::ZERO));
            let mut row: Option<RgbaImage> = None;
            let hand = match human.seat {
                Some(gs_avatar::human::SeatFit::Bicycle(r)) => Some(r.grips[0]),
                _ => None,
            };
            let mut cams: Vec<(Vec3, f32, f32, f32)> =
                [(std::f32::consts::FRAC_PI_2, 0.05), (0.7, 0.2), (2.5, 0.25)]
                    .iter()
                    .map(|&(y, p)| (Vec3::new(0.0, 0.75, 0.15), y, p, 3.0))
                    .collect();
            if let Some(g) = hand {
                // Nahaufnahmen der linken Hand am Griff: schräg von vorn, von außen, von oben
                cams.push((g, 0.6, 0.35, 0.45));
                cams.push((g, std::f32::consts::FRAC_PI_2, 0.0, 0.45));
                cams.push((g, 0.0, 1.1, 0.45));
            }
            for (target, yaw, pitch, distance) in cams {
                let cam = OrbitCamera {
                    target,
                    yaw,
                    pitch,
                    distance,
                    ..OrbitCamera::default()
                };
                let img = renderer.capture(
                    &ctx,
                    [700, 800],
                    &cam,
                    &Scene {
                        avatar: Some(&a),
                        prop: Some(&pg),
                        cloth: None,
                        trims: None,
                        show_avatar: true,
                    },
                );
                row = Some(match row {
                    None => img,
                    Some(r) => side_by_side(&r, &img),
                });
            }
            let path = format!("{dir}/requisit-{name}-{pname}.png");
            row.unwrap().save(&path).unwrap();
            println!("{path}");
        }
    }
}

/// Stoff auf Stuhl und Fahrrad: Kleidung in A-Pose simulieren, dann in die Sitz- bzw.
/// Fahrradpose mitführen; das Requisit hebt sich von unten in seine Lage (`requisit-*.png`).
fn prop_cloth_shots(dir: &str, frames: usize) {
    use gs_avatar::human::Pose;
    use gs_avatar::props::{prop_for, scene_sdf};
    use gs_sim::refit::{RefitPlan, refit_solver_with};
    let ctx = GpuContext::new_headless().expect("GPU oder Software-Vulkan nötig");
    let renderer = Renderer::new(&ctx.device);
    let cases: Vec<(&str, gs_model::Project, Figure, Pose, bool)> = vec![
        (
            "rock-stuhl",
            skirt_project(),
            Figure::Woman,
            Pose::Sitting,
            true,
        ),
        (
            "rock-ohne-stuhl",
            skirt_project(),
            Figure::Woman,
            Pose::Sitting,
            false,
        ),
        (
            "rock-rad",
            skirt_project(),
            Figure::Woman,
            Pose::Cycling,
            true,
        ),
        (
            "shirt-rad",
            tshirt_project(),
            Figure::Man,
            Pose::Cycling,
            true,
        ),
    ];
    for (name, project, fig, pose, with_prop) in cases {
        let start = HumanParams::preset(fig);
        let old = build_human(&start).avatar;
        let mut params = start.clone();
        params.pose = pose;
        let human = build_human(&params);
        let prop = if with_prop { prop_for(&human) } else { None };
        let prep = prepare_simulation(&project, &old);
        let colors: Vec<[u8; 4]> = prep
            .mesh
            .piece_of
            .iter()
            .map(|&p| piece_color(p as usize))
            .collect();
        let mut s = CpuSolver::new(prep.setup.clone(), Sdf::for_avatar(&old));
        s.step(frames, 1.0 / 60.0);
        let plan = RefitPlan::new(&old, &human.avatar)
            .expect("gleiches Netz")
            .with_prop(prop.clone());
        let t0 = Instant::now();
        refit_solver_with(&mut s, &prep.setup, plan, 6, 60).expect("Gitter");
        let field = scene_sdf(&human.avatar, prop.as_ref());
        let m = metrics(&prep.setup, s.x(), &field);
        println!(
            "{name}: {} ms; Naht mittel {:.3} mm; Dehnung mittel {:.2} %, max {:.0} %; im Körper/Requisit {}",
            t0.elapsed().as_millis(),
            m.seam_mean * 1000.0,
            m.strain_mean * 100.0,
            m.strain_max * 100.0,
            m.inside
        );
        let cloth = ClothGpu::new(
            &renderer,
            &ctx.device,
            None,
            prep.setup.count,
            &prep.mesh.triangles,
            &prep.mesh.seam_pairs,
            &colors,
        );
        cloth.upload(&ctx.queue, s.x());
        let a = AvatarGpu::new(&ctx.device, &human.avatar);
        let pg = prop
            .as_ref()
            .map(|p| AvatarGpu::new(&ctx.device, &p.render_data(Vec3::ZERO)));
        let mut row: Option<RgbaImage> = None;
        for (yaw, pitch) in [(std::f32::consts::FRAC_PI_2, 0.05), (0.7, 0.2), (2.4, 0.3)] {
            let cam = OrbitCamera {
                target: Vec3::new(0.0, 0.75, 0.15),
                yaw,
                pitch,
                distance: 3.0,
                ..OrbitCamera::default()
            };
            let img = renderer.capture(
                &ctx,
                [700, 800],
                &cam,
                &Scene {
                    avatar: Some(&a),
                    prop: pg.as_ref(),
                    cloth: Some(&cloth),
                    trims: None,
                    show_avatar: true,
                },
            );
            row = Some(match row {
                None => img,
                Some(r) => side_by_side(&r, &img),
            });
        }
        let path = format!("{dir}/requisit-{name}.png");
        row.unwrap().save(&path).unwrap();
        println!("{path}");
    }
}

/// Gradiertes T-Shirt in den Größen 34, 38 und 46, jeweils auf der Frauenfigur in
/// derselben Konfektionsgröße (`groessen-*.png`).
fn size_shots(dir: &str, frames: usize) {
    use gs_avatar::human::SizeSystem;
    use gs_model::grading::graded;
    use gs_model::presets::tshirt_graded;
    let ctx = GpuContext::new_headless().expect("GPU oder Software-Vulkan nötig");
    let renderer = Renderer::new(&ctx.device);
    let project = tshirt_graded();
    let g = project.grading.clone().unwrap();
    let mut rows: Vec<Option<RgbaImage>> = vec![None, None];
    for size in ["34", "38", "46"] {
        let mut params = HumanParams::preset(Figure::Woman);
        let system = SizeSystem::for_body(params.gender, params.age);
        params
            .measurements
            .extend(system.measures(size.parse().unwrap()).expect("Größe"));
        let human = build_human(&params);
        let sized = graded(&project, g.index_of(size).unwrap());
        let prep = prepare_simulation(&sized, &human.avatar);
        let sdf = Sdf::for_avatar(&human.avatar);
        let colors: Vec<[u8; 4]> = prep
            .mesh
            .piece_of
            .iter()
            .map(|&p| piece_color(p as usize))
            .collect();
        let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
        let t0 = Instant::now();
        s.step(frames, 1.0 / 60.0);
        let m = metrics(&prep.setup, s.x(), &sdf);
        println!(
            "Gr. {size}: {} ms; Naht mittel {:.3} mm; Dehnung mittel {:.2} %; im Körper {}",
            t0.elapsed().as_millis(),
            m.seam_mean * 1000.0,
            m.strain_mean * 100.0,
            m.inside
        );
        let cloth = ClothGpu::new(
            &renderer,
            &ctx.device,
            None,
            prep.setup.count,
            &prep.mesh.triangles,
            &prep.mesh.seam_pairs,
            &colors,
        );
        cloth.upload(&ctx.queue, s.x());
        let a = AvatarGpu::new(&ctx.device, &human.avatar);
        for (k, (yaw, pitch)) in [(0.0, 0.05), (0.75, 0.12)].into_iter().enumerate() {
            let cam = OrbitCamera {
                target: Vec3::new(0.0, 1.15, 0.0),
                yaw,
                pitch,
                distance: 2.2,
                ..OrbitCamera::default()
            };
            let img = renderer.capture(
                &ctx,
                [600, 760],
                &cam,
                &Scene {
                    avatar: Some(&a),
                    prop: None,
                    cloth: Some(&cloth),
                    trims: None,
                    show_avatar: true,
                },
            );
            img.save(format!("{dir}/groessen-{size}-{k}.png")).unwrap();
            rows[k] = Some(match rows[k].take() {
                None => img,
                Some(r) => side_by_side(&r, &img),
            });
        }
    }
    for (k, name) in ["vorn", "schraeg"].iter().enumerate() {
        let path = format!("{dir}/groessen-{name}.png");
        rows[k].take().unwrap().save(&path).unwrap();
        println!("{path}");
    }
}

/// Prüft, wo der Körper durch den Stoff schaut (Frau Gr. 38, Shirt und Rock), und rendert
/// Nahaufnahmen rundum (`durch-*.png`).
fn poke_shots(dir: &str, frames: usize) {
    use gs_avatar::human::Pose;
    use gs_sim::refit::{body_through_cloth, refit_solver};
    let ctx = GpuContext::new_headless().expect("GPU oder Software-Vulkan nötig");
    let renderer = Renderer::new(&ctx.device);
    let base = HumanParams::preset(Figure::Woman);
    let old = build_human(&base).avatar;
    let sdf = Sdf::for_avatar(&old);
    let targets: Vec<(&str, HumanParams)> = vec![
        ("ruhe", base.clone()),
        (
            "gehen",
            HumanParams {
                pose: Pose::Walking,
                ..base.clone()
            },
        ),
        (
            "sitzen",
            HumanParams {
                pose: Pose::Sitting,
                ..base.clone()
            },
        ),
        ("kurvig", HumanParams::preset(Figure::WomanCurvy)),
    ];
    for (project, name) in [(tshirt_project(), "shirt"), (skirt_project(), "rock")] {
        let prep = prepare_simulation(&project, &old);
        let mut s0 = CpuSolver::new(prep.setup.clone(), sdf.clone());
        s0.step(frames, 1.0 / 60.0);
        let start = s0.positions();
        let colors: Vec<[u8; 4]> = prep
            .mesh
            .piece_of
            .iter()
            .map(|&p| piece_color(p as usize))
            .collect();
        let mut rows: Vec<RgbaImage> = Vec::new();
        for (case, to) in &targets {
            if std::env::var("GS_CASE").is_ok_and(|c| c != format!("{name}-{case}")) {
                continue;
            }
            let new = build_human(to).avatar;
            let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
            s.set_positions(&start);
            s.set_time(frames as f32 / 60.0);
            if *case != "ruhe" {
                refit_solver(&mut s, &prep.setup, &old, &new, 6, 30).expect("gleiches Netz");
            }
            let x = s.positions();
            let pokes = body_through_cloth(&new, &x, &prep.mesh.triangles, 0.0005);
            println!("{name} {case}: {} Körperpunkte schauen durch", pokes.len());
            let sdf_new = Sdf::for_avatar(&new);
            for &i in pokes.iter().take(8) {
                let q = new.positions[i as usize];
                let near = x
                    .iter()
                    .map(|c| Vec3::from_slice(c))
                    .min_by(|a, b| a.distance(q).total_cmp(&b.distance(q)))
                    .unwrap();
                println!(
                    "  {q:?}: Feld am Körperpunkt {:.1} mm, nächster Stoffpunkt {:.1} mm entfernt, Feld dort {:.1} mm",
                    sdf_new.value(q) * 1000.0,
                    near.distance(q) * 1000.0,
                    sdf_new.value(near) * 1000.0
                );
            }
            let gpu_avatar = AvatarGpu::new(&ctx.device, &new);
            let cloth = ClothGpu::new(
                &renderer,
                &ctx.device,
                None,
                prep.setup.count,
                &prep.mesh.triangles,
                &prep.mesh.seam_pairs,
                &colors,
            );
            cloth.upload(&ctx.queue, &x);
            let ty = if pokes.is_empty() {
                if name == "rock" { 0.9 } else { 1.2 }
            } else {
                pokes
                    .iter()
                    .map(|&i| new.positions[i as usize].y)
                    .sum::<f32>()
                    / pokes.len() as f32
            };
            let mut row: Option<RgbaImage> = None;
            for yaw in [0.0f32, std::f32::consts::FRAC_PI_2, std::f32::consts::PI] {
                let cam = OrbitCamera {
                    target: Vec3::new(0.0, ty, 0.0),
                    yaw,
                    pitch: 0.1,
                    distance: 1.5,
                    ..OrbitCamera::default()
                };
                let img = renderer.capture(
                    &ctx,
                    [400, 560],
                    &cam,
                    &Scene {
                        avatar: Some(&gpu_avatar),
                        prop: None,
                        cloth: Some(&cloth),
                        trims: None,
                        show_avatar: true,
                    },
                );
                row = Some(match row {
                    None => img,
                    Some(r) => side_by_side(&r, &img),
                });
            }
            rows.push(row.unwrap());
        }
        if rows.is_empty() {
            continue;
        }
        let w = rows[0].width();
        let mut out = RgbaImage::new(w, rows.iter().map(|r| r.height()).sum());
        let mut y = 0;
        for r in &rows {
            imageops::overlay(&mut out, r, 0, y);
            y += r.height() as i64;
        }
        out.save(format!("{dir}/durch-{name}.png")).unwrap();
    }
}

/// Stoffverarbeitung: Gummizugrock, Kräuselrock mit Bund (auf der Frau) und
/// Fallversuch ohne/mit Einlage (`verarbeitung-*.png`).
fn finishing_shots(dir: &str, frames: usize) {
    use gs_model::presets::{elastic_skirt_project, gathered_skirt_project};
    let ctx = GpuContext::new_headless().expect("GPU oder Software-Vulkan nötig");
    println!("Adapter: {}", ctx.adapter_name);
    let renderer = Renderer::new(&ctx.device);
    let avatar = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let sdf = Sdf::for_avatar(&avatar);
    let avatar_gpu = AvatarGpu::new(&ctx.device, &avatar);
    let cams = [
        OrbitCamera {
            target: Vec3::new(0.0, 0.82, 0.0),
            distance: 2.2,
            ..OrbitCamera::default()
        },
        OrbitCamera {
            target: Vec3::new(0.0, 0.82, 0.0),
            yaw: 0.65,
            pitch: 0.12,
            distance: 2.2,
            ..OrbitCamera::default()
        },
        OrbitCamera {
            target: Vec3::new(0.0, 0.9, 0.0),
            yaw: 0.35,
            pitch: 0.25,
            distance: 1.0,
            ..OrbitCamera::default()
        },
    ];
    for (name, project) in [
        ("gummizug", elastic_skirt_project()),
        ("kraeuseln", gathered_skirt_project()),
    ] {
        let prep = prepare_simulation(&project, &avatar);
        let colors: Vec<[u8; 4]> = prep
            .mesh
            .piece_of
            .iter()
            .map(|&p| piece_color(p as usize))
            .collect();
        let n = prep.setup.count;
        let mut solver = GpuSolver::new(&ctx, prep.setup.clone(), &sdf).expect("GPU-Solver");
        solver.step(frames, 1.0 / 60.0);
        let m = metrics(&prep.setup, &solver.positions(), &sdf);
        println!(
            "{name}: Naht max {:.2} mm, Dehnung mittel {:.2} %, in der Figur {}",
            m.seam_max * 1000.0,
            m.strain_mean * 100.0,
            m.inside
        );
        let cloth = ClothGpu::new(
            &renderer,
            &ctx.device,
            Some(solver.particles_buffer()),
            n,
            &prep.mesh.triangles,
            &prep.mesh.seam_pairs,
            &colors,
        );
        let mut row: Option<RgbaImage> = None;
        for cam in &cams {
            let img = renderer.capture(
                &ctx,
                [640, 800],
                cam,
                &Scene {
                    avatar: Some(&avatar_gpu),
                    prop: None,
                    cloth: Some(&cloth),
                    trims: None,
                    show_avatar: true,
                },
            );
            row = Some(match row {
                None => img,
                Some(prev) => side_by_side(&prev, &img),
            });
        }
        let path = format!("{dir}/verarbeitung-{name}.png");
        row.unwrap().save(&path).unwrap();
        println!("{path}");
    }

    // Fallversuch Baumwolljersey ohne und mit fester Einlage
    use gs_sim::drape::*;
    let stand = drape_stand();
    let dsdf = drape_sdf(&stand);
    let stand_gpu = AvatarGpu::new(&ctx.device, &stand);
    let cam = OrbitCamera {
        target: Vec3::new(0.0, DISC_HEIGHT - 0.04, 0.0),
        yaw: 0.3,
        pitch: 0.6,
        distance: 0.75,
        ..OrbitCamera::default()
    };
    let jersey = gs_model::presets::fabrics()
        .into_iter()
        .find(|f| f.id == "jersey")
        .unwrap();
    let mut row: Option<RgbaImage> = None;
    for preset in [None, Some(0), Some(2)] {
        let mut project = drape_project(&jersey, 6.0);
        if let Some(k) = preset {
            project.pieces[0]
                .interfacings
                .push(gs_model::Interfacing::preset(
                    "einlage",
                    gs_model::InterfacingArea::Piece,
                    k,
                ));
        }
        let (mesh, initial) = drape_initial(&project);
        let setup = gs_sim::build_sim_setup(&project, &mesh, &initial);
        let mut solver = GpuSolver::new(&ctx, setup, &dsdf).expect("GPU-Solver");
        solver.step(180, 1.0 / 60.0);
        let r = evaluate_drape(&solver.positions());
        println!(
            "Einlage {:?}: Fallkoeffizient {:.2}, {} Falten",
            preset.map(|k| gs_model::INTERFACING_PRESETS[k].0),
            r.coefficient,
            r.nodes
        );
        let colors = vec![piece_color(1); mesh.vertex_count()];
        let cloth = ClothGpu::new(
            &renderer,
            &ctx.device,
            Some(solver.particles_buffer()),
            mesh.vertex_count(),
            &mesh.triangles,
            &mesh.seam_pairs,
            &colors,
        );
        let img = renderer.capture(
            &ctx,
            [600, 600],
            &cam,
            &Scene {
                avatar: Some(&stand_gpu),
                prop: None,
                cloth: Some(&cloth),
                trims: None,
                show_avatar: true,
            },
        );
        row = Some(match row {
            None => img,
            Some(prev) => side_by_side(&prev, &img),
        });
    }
    let path = format!("{dir}/verarbeitung-einlage.png");
    row.unwrap().save(&path).unwrap();
    println!("{path}");
}

/// Zubehör: Hemd mit Knopfleiste, Jacke mit Reißverschluss (zu und halb offen),
/// Rock mit seitlichem Reißverschluss. Je Gesamtansicht und Nahaufnahme
/// (`zubehoer-*.png`). Rechnet auf der CPU (im Container schneller als lavapipe).
fn trim_shots(dir: &str, frames: usize, only: Option<&str>) {
    use gs_model::presets::{jacket_project, shirt_project, skirt_zipper_project};
    let ctx = GpuContext::new_headless().expect("GPU oder Software-Vulkan nötig");
    let renderer = Renderer::new(&ctx.device);
    let avatar = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let sdf = Sdf::for_avatar(&avatar);
    let avatar_gpu = AvatarGpu::new(&ctx.device, &avatar);
    let base = OrbitCamera::default();
    let cam = |target: Vec3, yaw: f32, pitch: f32, distance: f32| OrbitCamera {
        target,
        yaw,
        pitch,
        distance,
        ..base
    };
    let mut half_open = jacket_project();
    half_open.trims.zippers[0].closed = 0.45;
    half_open.name = "Jacke halb offen".into();
    let cases: Vec<(&str, gs_model::Project, Vec<OrbitCamera>)> = vec![
        (
            "hemd",
            shirt_project(),
            vec![
                cam(Vec3::new(0.0, 1.0, 0.0), 0.35, 0.08, 2.2),
                cam(Vec3::new(0.0, 1.12, 0.1), 0.25, 0.1, 0.55),
            ],
        ),
        (
            "jacke",
            jacket_project(),
            vec![
                cam(Vec3::new(0.0, 1.0, 0.0), 0.35, 0.08, 2.2),
                cam(Vec3::new(0.0, 1.2, 0.1), 0.3, 0.15, 0.45),
            ],
        ),
        (
            "jacke-offen",
            half_open,
            vec![
                cam(Vec3::new(0.0, 1.0, 0.0), 0.35, 0.08, 2.2),
                cam(Vec3::new(0.0, 1.25, 0.1), 0.0, 0.15, 0.7),
                cam(Vec3::new(0.0, 1.25, 0.05), 0.9, 0.1, 0.7),
            ],
        ),
        (
            "rock",
            skirt_zipper_project(),
            vec![
                cam(Vec3::new(0.0, 0.75, 0.0), -0.9, 0.08, 2.2),
                cam(Vec3::new(-0.15, 0.92, 0.0), -1.45, 0.1, 0.5),
            ],
        ),
    ];
    for (name, project, cams) in cases {
        if only.is_some_and(|o| o != name) {
            continue;
        }
        let prep = prepare_simulation(&project, &avatar);
        let colors: Vec<[u8; 4]> = prep
            .mesh
            .piece_of
            .iter()
            .map(|&p| piece_color(p as usize))
            .collect();
        let mut solver = CpuSolver::new(prep.setup.clone(), sdf.clone());
        let t0 = Instant::now();
        solver.step(frames, 1.0 / 60.0);
        let m = metrics(&prep.setup, &solver.positions(), &sdf);
        println!(
            "{name}: {frames} Bilder in {:.0} s; Naht mittel {:.2} mm; Dehnung mittel {:.2} %, max {:.0} %; in der Figur {}",
            t0.elapsed().as_secs_f64(),
            m.seam_mean * 1000.0,
            m.strain_mean * 100.0,
            m.strain_max * 100.0,
            m.inside
        );
        let cloth = ClothGpu::new(
            &renderer,
            &ctx.device,
            None,
            prep.setup.count,
            &prep.mesh.triangles,
            &prep.mesh.seam_pairs,
            &colors,
        );
        cloth.upload(&ctx.queue, solver.x());
        let trim_mesh = gs_mesh::build_display_trim_mesh(&project, &prep.mesh);
        let trims = TrimGpu::new(&renderer, &ctx.device, &cloth, &trim_mesh);
        println!(
            "  Zubehör: {} Punkte, {} Dreiecke",
            trim_mesh.vertices.len(),
            trim_mesh.indices.len() / 3
        );
        let mut row: Option<RgbaImage> = None;
        for c in &cams {
            let img = renderer.capture(
                &ctx,
                SIZE,
                c,
                &Scene {
                    avatar: Some(&avatar_gpu),
                    prop: None,
                    cloth: Some(&cloth),
                    trims: Some(&trims),
                    show_avatar: true,
                },
            );
            row = Some(match row {
                None => img,
                Some(r) => side_by_side(&r, &img),
            });
        }
        let path = format!("{dir}/zubehoer-{name}.png");
        row.unwrap().save(&path).unwrap();
        println!("{path}");
    }
}

/// Auswertungskarten (`karten-*.png`): weites und enges T-Shirt auf der Frau, je
/// Dehnung, Spannung, Passform und Druck von vorn.
fn map_shots(dir: &str, frames: usize) {
    use gs_model::presets::tight_tshirt;
    use gs_sim::maps::*;
    let ctx = GpuContext::new_headless().expect("GPU oder Software-Vulkan nötig");
    let renderer = Renderer::new(&ctx.device);
    let woman = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let sdf = Sdf::for_avatar(&woman);
    let cam = OrbitCamera {
        target: Vec3::new(0.0, 1.2, 0.0),
        distance: 1.9,
        pitch: 0.05,
        ..OrbitCamera::default()
    };
    let kinds = [
        (MapKind::Strain, "dehnung"),
        (MapKind::Stress, "spannung"),
        (MapKind::Fit, "passform"),
        (MapKind::Pressure, "druck"),
    ];
    let mut rows = Vec::new();
    for (name, p) in [("weit", tshirt_project()), ("eng", tight_tshirt(0.8))] {
        let prep = prepare_simulation(&p, &woman);
        let mut solver = CpuSolver::new(prep.setup.clone(), sdf.clone());
        solver.step(frames, 1.0 / 60.0);
        let x = solver.x().to_vec();
        let ev = evaluate(&prep.setup, &x, &sdf, p.sim.gravity as f32);
        let fit = ev.fit(&prep.setup, &FitThresholds::default());
        println!(
            "{name}: Passform nicht tragbar {:.1} % / {} Stellen, eng {:.1} % / {} Stellen",
            fit.cant_share * 100.0,
            fit.cant_spots,
            fit.tight_share * 100.0,
            fit.tight_spots
        );
        let colors: Vec<[u8; 4]> = prep
            .mesh
            .piece_of
            .iter()
            .map(|_| [235, 235, 232, 255])
            .collect();
        let cloth = ClothGpu::new(
            &renderer,
            &ctx.device,
            None,
            prep.setup.count,
            &prep.mesh.triangles,
            &prep.mesh.seam_pairs,
            &colors,
        );
        cloth.upload(&ctx.queue, &x);
        let a = AvatarGpu::new(&ctx.device, &woman);
        let mut shots = Vec::new();
        for (kind, label) in kinds {
            let settings = MapSettings {
                kind,
                ..Default::default()
            };
            match cloth_colors(&prep.setup, &ev, Some(&fit), &settings) {
                Some(c) => {
                    cloth.set_colors(&ctx.queue, Some(&c));
                    cloth.set_ghost(false);
                    a.set_colors(&ctx.queue, None);
                    a.show_overlay(&ctx.queue, true);
                }
                None => {
                    let p = pressure_on_body(&woman.positions, &x, &ev, 0.015);
                    let c = body_pressure_colors(
                        a.base_colors(),
                        woman.overlay.as_deref(),
                        &p,
                        settings.pressure_max,
                    );
                    a.set_colors(&ctx.queue, Some(&c));
                    a.show_overlay(&ctx.queue, false);
                    cloth.set_colors(&ctx.queue, Some(&vec![[236, 236, 234]; prep.setup.count]));
                    cloth.set_ghost(true);
                }
            }
            let img = renderer.capture(
                &ctx,
                [520, 700],
                &cam,
                &Scene {
                    avatar: Some(&a),
                    prop: None,
                    cloth: Some(&cloth),
                    show_avatar: true,
                    trims: None,
                },
            );
            img.save(format!("{dir}/karten-{name}-{label}.png"))
                .unwrap();
            shots.push(img);
        }
        let row = shots[1..]
            .iter()
            .fold(shots[0].clone(), |acc, s| side_by_side(&acc, s));
        rows.push(row);
        if name == "eng" {
            // Dehnung als Fläche, Netz und Punkte, nah an Brust und Schulter
            let near = OrbitCamera {
                target: Vec3::new(0.08, 1.3, 0.0),
                distance: 0.8,
                yaw: 0.35,
                pitch: 0.1,
                ..OrbitCamera::default()
            };
            let settings = MapSettings {
                kind: MapKind::Strain,
                ..Default::default()
            };
            let c = cloth_colors(&prep.setup, &ev, Some(&fit), &settings).unwrap();
            a.set_colors(&ctx.queue, None);
            a.show_overlay(&ctx.queue, true);
            cloth.set_ghost(false);
            let mut styles = Vec::new();
            for (style, label) in [(0u8, "flaeche"), (1, "netz"), (2, "punkte")] {
                if style == 0 {
                    cloth.set_colors(&ctx.queue, Some(&c));
                    cloth.set_overlay(&ctx.queue, None);
                } else {
                    cloth.set_colors(&ctx.queue, Some(&vec![[236, 236, 234]; prep.setup.count]));
                    cloth.set_overlay(&ctx.queue, Some((&c, style)));
                }
                let img = renderer.capture(
                    &ctx,
                    [520, 700],
                    &near,
                    &Scene {
                        avatar: Some(&a),
                        prop: None,
                        cloth: Some(&cloth),
                        show_avatar: true,
                        trims: None,
                    },
                );
                img.save(format!("{dir}/karten-eng-dehnung-{label}.png"))
                    .unwrap();
                styles.push(img);
            }
            let row = side_by_side(&side_by_side(&styles[0], &styles[1]), &styles[2]);
            row.save(format!("{dir}/karten-darstellung.png")).unwrap();
        }
    }
    let mut grid = RgbaImage::from_pixel(
        rows[0].width(),
        rows[0].height() * 2 + 16,
        image::Rgba([255, 255, 255, 255]),
    );
    imageops::overlay(&mut grid, &rows[0], 0, 0);
    imageops::overlay(&mut grid, &rows[1], 0, (rows[0].height() + 16) as i64);
    grid.save(format!("{dir}/karten.png")).unwrap();
    println!("{dir}/karten*.png");
}

fn main() {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "docs/bilder".into());
    std::fs::create_dir_all(&dir).unwrap();
    let which = std::env::args().nth(2).unwrap_or_else(|| "tshirt".into());
    if which == "karten" {
        let frames = std::env::args()
            .nth(3)
            .and_then(|s| s.parse().ok())
            .unwrap_or(150);
        map_shots(&dir, frames);
        return;
    }
    if which == "durch" {
        poke_shots(&dir, 120);
        return;
    }
    if which == "figur" {
        let frames = std::env::args()
            .nth(3)
            .and_then(|s| s.parse().ok())
            .unwrap_or(120);
        refit_shots(&dir, frames);
        return;
    }
    if which == "zubehoer" {
        let frames = std::env::args()
            .nth(3)
            .and_then(|s| s.parse().ok())
            .unwrap_or(150);
        trim_shots(&dir, frames, std::env::args().nth(4).as_deref());
        return;
    }
    if which == "verarbeitung" {
        let frames = std::env::args()
            .nth(3)
            .and_then(|s| s.parse().ok())
            .unwrap_or(240);
        finishing_shots(&dir, frames);
        return;
    }
    if which == "requisit" {
        prop_preview(&dir);
        return;
    }
    if which == "groessen" {
        let frames = std::env::args()
            .nth(3)
            .and_then(|s| s.parse().ok())
            .unwrap_or(150);
        size_shots(&dir, frames);
        return;
    }
    if which == "stoff-requisit" {
        let frames = std::env::args()
            .nth(3)
            .and_then(|s| s.parse().ok())
            .unwrap_or(120);
        prop_cloth_shots(&dir, frames);
        return;
    }
    if which == "lagen" {
        let frames = std::env::args()
            .nth(3)
            .and_then(|s| s.parse().ok())
            .unwrap_or(150);
        layer_shots(&dir, frames);
        return;
    }
    if which == "stoffmodell" {
        let frames = std::env::args()
            .nth(3)
            .and_then(|s| s.parse().ok())
            .unwrap_or(150);
        fabric_model_shots(&dir, frames);
        return;
    }
    if which == "fall" {
        let frames = std::env::args()
            .nth(3)
            .and_then(|s| s.parse().ok())
            .unwrap_or(FRAMES);
        drape_shots(&dir, frames);
        return;
    }
    let (project, prefix) = match which.as_str() {
        "rock" => (skirt_project(), "rock-"),
        _ => (tshirt_project(), ""),
    };
    let frames: usize = std::env::args()
        .nth(3)
        .and_then(|s| s.parse().ok())
        .unwrap_or(FRAMES);
    let ctx = GpuContext::new_headless().expect("GPU oder Software-Vulkan nötig");
    println!("Adapter: {}", ctx.adapter_name);
    let renderer = Renderer::new(&ctx.device);
    let avatar = match std::env::args().nth(4).as_deref() {
        Some("puppe") => build_mannequin(),
        Some("mann") => build_human(&HumanParams::preset(Figure::Man)).avatar,
        _ => build_human(&HumanParams::preset(Figure::Woman)).avatar,
    };
    let sdf = Sdf::for_avatar(&avatar);
    let prep = prepare_simulation(&project, &avatar);
    let colors: Vec<[u8; 4]> = prep
        .mesh
        .piece_of
        .iter()
        .map(|&p| piece_color(p as usize))
        .collect();
    let n = prep.setup.count;
    let avatar_gpu = AvatarGpu::new(&ctx.device, &avatar);

    // Vorher: Teile um die Figur gelegt (Lage nach dem Hinausschieben aus der Figur)
    let before = CpuSolver::new(prep.setup.clone(), sdf.clone());
    let cloth_before = ClothGpu::new(
        &renderer,
        &ctx.device,
        None,
        n,
        &prep.mesh.triangles,
        &prep.mesh.seam_pairs,
        &colors,
    );
    cloth_before.upload(&ctx.queue, before.x());

    // Nachher: GPU-Solver, Darstellung liest seinen Puffer direkt
    let mut solver = GpuSolver::new(&ctx, prep.setup.clone(), &sdf).expect("GPU-Solver");
    let t0 = Instant::now();
    solver.step(frames, 1.0 / 60.0);
    solver.wait();
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    let cloth_after = ClothGpu::new(
        &renderer,
        &ctx.device,
        Some(solver.particles_buffer()),
        n,
        &prep.mesh.triangles,
        &prep.mesh.seam_pairs,
        &colors,
    );
    let m = metrics(&prep.setup, &solver.positions(), &sdf);
    println!(
        "{frames} Bilder auf der GPU in {ms:.0} ms; Naht mittel {:.3} mm, max {:.2} mm; Dehnung mittel {:.2} %; in der Figur {}",
        m.seam_mean * 1000.0,
        m.seam_max * 1000.0,
        m.strain_mean * 100.0,
        m.inside
    );

    let mut info = serde_json::Map::new();
    for (name, cam) in views() {
        // Die Nahaufnahme der Schulter zeigt beim Rock nichts
        if prefix == "rock-" && name == "schulter" {
            continue;
        }
        let shot = |cloth: &ClothGpu| {
            renderer.capture(
                &ctx,
                SIZE,
                &cam,
                &Scene {
                    avatar: Some(&avatar_gpu),
                    prop: None,
                    cloth: Some(cloth),
                    trims: None,
                    show_avatar: true,
                },
            )
        };
        let (a, b) = (shot(&cloth_before), shot(&cloth_after));
        a.save(format!("{dir}/{prefix}vorher-{name}.png")).unwrap();
        b.save(format!("{dir}/{prefix}nachher-{name}.png")).unwrap();
        side_by_side(&a, &b)
            .save(format!("{dir}/{prefix}vergleich-{name}.png"))
            .unwrap();
        println!("{dir}/{prefix}vergleich-{name}.png");
    }
    info.insert("adapter".into(), ctx.adapter_name.clone().into());
    info.insert("frames".into(), frames.into());
    info.insert("ms".into(), (ms.round() as u64).into());
    info.insert("points".into(), n.into());
    info.insert(
        "seamMeanMm".into(),
        ((m.seam_mean * 1e4).round() / 10.0).into(),
    );
    info.insert(
        "strainMeanPercent".into(),
        ((m.strain_mean * 1e4).round() / 100.0).into(),
    );
    info.insert("inside".into(), m.inside.into());
    std::fs::write(
        format!("{dir}/{prefix}info.json"),
        serde_json::to_string_pretty(&info).unwrap() + "\n",
    )
    .unwrap();
}
