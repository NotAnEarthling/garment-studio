//! Schneller Entwurf ohne Fenster: Vorlage wählen, Farbe setzen, Druckmotive auflegen,
//! drapieren und Bilder bis 4K ausgeben (auch mit durchsichtigem Hintergrund).
//!
//! Aufruf (Beispiele):
//! `gs-mockup --vorlage tshirt --farbe 1f3a5f --motiv logo.png --breite 240 -o bilder`
//! `gs-mockup --projekt entwurf.garment.json --groesse 3840x2160 --transparent -o bilder`
//! `gs-mockup ... --motiv ruecken.png --teil back --y 450 --dreh 72` (Bilder für ein Drehvideo)
//!
//! Optionen: `--vorlage tshirt|hemd|jacke|rock|kraeuselrock`, `--projekt DATEI`,
//! `--figur frau|mann|puppe`, `--farbe RRGGBB` (alle Teile), `--teilfarbe TEIL=RRGGBB`,
//! `--motiv BILD` (danach gelten `--teil`, `--x`, `--y`, `--breite`, `--drehung`,
//! `--deckkraft`, `--abschneiden` (nicht über Nähte) für dieses Motiv), `--muster BILD` (Allover, danach `--kachel MM`,
//! `--musterdrehung GRAD`, `--musterteile front,back`), `--groesse BxH`, `--ansichten vorn,schraeg,seite,hinten`,
//! `--transparent`, `--cpu` (auf der CPU rechnen), `--bilder N` (Simulationsschritte, Vorgabe 240), `--dreh N`, `-o ORDNER`,
//! `--speichern DATEI` (Entwurf als Projektdatei; ohne `-o` nur speichern),
//! `--wind GRAD,MS[,BOEEN]` (Wind aus Richtung GRAD, 0 = von vorn, mit MS m/s, Böigkeit 0…1),
//! `--gehen` (Figur geht auf der Stelle), `--animation 0:a,1.2:huefte,2.4:haengend`
//! (Haltungen zu Zeiten in s: a, t, haengend, schritt, huefte; Video beginnt in der ersten), `--video DATEI.mp4` (360°-Drehvideo, mit Wind und
//! Gehen in Bewegung), `--sekunden S` (Vorgabe 6), `--fps N` (Vorgabe 30),
//! `--ohne-drehung` (Video aus fester Ansicht, erste von `--ansichten`),
//! `--foto` (Ansichten fotorealistisch durch Pfadverfolgung), `--rauschschwelle X` (Vorgabe 0,05),
//! `--licht studio|tag`, `--stoff [TEILE=]STOFF` (z. B. `denim` oder `front,back=denim`),
//! `--abnutzung ART,TEIL,X,Y,B,H[,DREH,STAERKE,LAUFMASCHEN]` (Distressing; ART: loch,
//! destroyed, abrieb, laufmasche, fransen; mm im Teil), `--reissen` (Stoff kann reißen),
//! `--ziehen TEIL,X,Y,DX,DY,DZ` (nach dem Drapieren die Stelle um den Weg in mm ziehen).
//!
//! `gs-mockup --vorlage hemd --wind 30,6,0.6 --gehen --video hemd.mp4 -o bilder`

use glam::Vec3;
use gs_avatar::human::{Figure, HumanParams, Pose, build_human};
use gs_avatar::{Sdf, build_mannequin};
use gs_model::design::suggested_placement;
use gs_model::presets::*;
use gs_model::{Print, Project};
use gs_render::mockup::{VIEWS, frame_camera, turntable};
use gs_render::*;
use gs_sim::refit::{RefitPlan, RefitRun, RefitStep};
use gs_sim::{CpuSolver, GpuContext, GpuSolver, Solver, Wind, prepare_simulation};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn hex(s: &str) -> [u8; 3] {
    let s = s.trim_start_matches('#');
    let v = u32::from_str_radix(s, 16).unwrap_or_else(|_| panic!("Farbe {s} ist kein RRGGBB"));
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

fn template(name: &str) -> Project {
    match name {
        "tshirt" => tshirt_project(),
        "hemd" => shirt_project(),
        "jacke" => jacket_project(),
        "rock" => skirt_project(),
        "kraeuselrock" => gathered_skirt_project(),
        "hoodie" => gs_model::presets::hoodie_project(),
        "hose" => gs_model::presets::trousers_project(),
        _ => panic!(
            "unbekannte Vorlage {name} (tshirt, hemd, jacke, rock, kraeuselrock, hoodie, hose)"
        ),
    }
}

fn dyn_solver<'a>(
    cpu: &'a mut Option<CpuSolver>,
    gpu: &'a mut Option<GpuSolver>,
) -> &'a mut dyn Solver {
    match (cpu, gpu) {
        (Some(c), _) => c,
        (None, Some(g)) => g,
        _ => unreachable!("ein Solver ist immer da"),
    }
}

/// Phasen eines Doppelschritts und Bilder je Phase (ein Doppelschritt ≈ 1,2 s).
const WALK_PHASES: usize = 18;
const WALK_FRAMES_PER_PHASE: usize = 4;
/// Animation: Bilder je berechneter Körperform.
const ANIM_FRAMES_PER_STAGE: usize = 4;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut project = tshirt_project();
    let mut base_dir: Option<PathBuf> = None;
    let mut figure = "frau".to_string();
    let mut out = PathBuf::from("mockup");
    let mut size = [1920u32, 1080];
    let mut views: Vec<String> = vec!["vorn".into(), "schraeg".into(), "hinten".into()];
    let mut transparent = false;
    let mut frames = 240usize;
    let mut turn = 0usize;
    let mut save: Option<PathBuf> = None;
    let mut out_given = false;
    let mut photo = false;
    let mut noise = 0.05f32;
    let mut lighting = gs_render::pathtrace::Lighting::studio();
    let mut cpu = false;
    let mut wind = Wind::default();
    let mut walk = false;
    // Ziehen nach dem Drapieren: Teil, Stelle (mm) und Weg (mm, x rechts, y oben, z vorn)
    let mut pull: Option<(String, [f64; 2], Vec3)> = None;
    let mut animation: Option<String> = None;
    let mut video: Option<PathBuf> = None;
    let mut seconds = 6.0f32;
    let mut fps = 30u32;
    let mut spin = true;
    let mut it = args.iter();
    let next = |it: &mut std::slice::Iter<String>, what: &str| -> String {
        it.next()
            .unwrap_or_else(|| panic!("{what} braucht einen Wert"))
            .clone()
    };
    while let Some(a) = it.next() {
        let last = project.design.prints.len().checked_sub(1);
        match a.as_str() {
            "--vorlage" => project = template(&next(&mut it, a)),
            "--projekt" => {
                let path = PathBuf::from(next(&mut it, a));
                let text = std::fs::read_to_string(&path).expect("Projektdatei lesen");
                project = gs_model::parse_project(&text).expect("Projektdatei gültig");
                base_dir = path.parent().map(Path::to_path_buf);
            }
            "--figur" => figure = next(&mut it, a),
            "--farbe" => {
                let c = hex(&next(&mut it, a));
                let ids: Vec<String> = project.pieces.iter().map(|p| p.id.clone()).collect();
                for id in ids {
                    project.design.set_color(&id, Some(c));
                }
            }
            "--teilfarbe" => {
                let v = next(&mut it, a);
                let (id, c) = v.split_once('=').expect("TEIL=RRGGBB");
                project.design.set_color(id, Some(hex(c)));
            }
            "--motiv" => {
                let image = next(&mut it, a);
                let piece = project
                    .piece("front")
                    .or(project.pieces.first())
                    .expect("Vorlage hat Teile");
                let (center, width) = suggested_placement(piece);
                let id = project.design.fresh_print_id();
                project.design.prints.push(Print {
                    id,
                    piece_id: piece.id.clone(),
                    image,
                    center,
                    width,
                    rotation: 0.0,
                    opacity: 1.0,
                    clip: false,
                });
            }
            "--abschneiden" => {
                let i = last.unwrap_or_else(|| panic!("{a} gilt für das vorige --motiv"));
                project.design.prints[i].clip = true;
            }
            "--teil" | "--x" | "--y" | "--breite" | "--drehung" | "--deckkraft" => {
                let v = next(&mut it, a);
                let i = last.unwrap_or_else(|| panic!("{a} gilt für das vorige --motiv"));
                if a == "--teil" {
                    let piece = project
                        .piece(&v)
                        .unwrap_or_else(|| panic!("Teil {v} gibt es nicht"));
                    let (center, width) = suggested_placement(piece);
                    let pr = &mut project.design.prints[i];
                    pr.piece_id = v;
                    pr.center = center;
                    pr.width = width;
                    continue;
                }
                let f: f64 = v.parse().expect("Zahl");
                let pr = &mut project.design.prints[i];
                match a.as_str() {
                    "--x" => pr.center[0] = f,
                    "--y" => pr.center[1] = f,
                    "--breite" => pr.width = f,
                    "--drehung" => pr.rotation = f,
                    _ => pr.opacity = f,
                }
            }
            "--muster" => {
                project.design.patterns.push(gs_model::FabricPattern {
                    image: next(&mut it, a),
                    tile: 120.0,
                    rotation: 0.0,
                    offset: [0.0, 0.0],
                    opacity: 1.0,
                    pieces: vec![],
                });
            }
            "--kachel" | "--musterdrehung" | "--musterteile" => {
                let v = next(&mut it, a);
                let m = project
                    .design
                    .patterns
                    .last_mut()
                    .unwrap_or_else(|| panic!("{a} gilt für das vorige --muster"));
                match a.as_str() {
                    "--kachel" => m.tile = v.parse().expect("Zahl"),
                    "--musterdrehung" => m.rotation = v.parse().expect("Zahl"),
                    _ => m.pieces = v.split(',').map(String::from).collect(),
                }
            }
            "--groesse" => {
                let v = next(&mut it, a);
                let (w, h) = v.split_once('x').expect("BxH");
                size = [w.parse().expect("Breite"), h.parse().expect("Höhe")];
            }
            "--ansichten" => views = next(&mut it, a).split(',').map(String::from).collect(),
            "--transparent" => transparent = true,
            "--cpu" => cpu = true,
            "--reissen" => project.sim.tearing = true,
            "--ziehen" => {
                let v = next(&mut it, a);
                let f: Vec<&str> = v.split(',').collect();
                assert!(f.len() == 6, "--ziehen TEIL,X,Y,DX,DY,DZ (mm)");
                let n = |i: usize| -> f64 { f[i].parse().expect("Zahl") };
                pull = Some((
                    f[0].to_string(),
                    [n(1), n(2)],
                    Vec3::new(n(3) as f32, n(4) as f32, n(5) as f32) / 1000.0,
                ));
            }
            "--bilder" => frames = next(&mut it, a).parse().expect("Zahl"),
            "--dreh" => turn = next(&mut it, a).parse().expect("Zahl"),
            "-o" => {
                out = PathBuf::from(next(&mut it, a));
                out_given = true;
            }
            "--speichern" => save = Some(PathBuf::from(next(&mut it, a))),
            "--stoff" => {
                let v = next(&mut it, a);
                let (ids, fab) = match v.split_once('=') {
                    Some((teile, f)) => (
                        teile.split(',').map(str::to_string).collect(),
                        f.to_string(),
                    ),
                    None => (
                        project
                            .pieces
                            .iter()
                            .map(|p| p.id.clone())
                            .collect::<Vec<_>>(),
                        v,
                    ),
                };
                assert!(project.fabric(&fab).is_some(), "Stoff {fab} gibt es nicht");
                for p in project.pieces.iter_mut().filter(|p| ids.contains(&p.id)) {
                    p.fabric_id = fab.clone();
                }
            }
            "--abnutzung" => {
                let v = next(&mut it, a);
                let f: Vec<&str> = v.split(',').collect();
                assert!(
                    f.len() >= 6,
                    "--abnutzung ART,TEIL,X,Y,B,H[,DREH,STAERKE,LAUFMASCHEN]"
                );
                let kind = match f[0] {
                    "loch" => gs_model::DistressKind::Hole,
                    "destroyed" => gs_model::DistressKind::Destroyed,
                    "abrieb" => gs_model::DistressKind::Abrasion,
                    "laufmasche" => gs_model::DistressKind::Ladder,
                    "fransen" => gs_model::DistressKind::Fray,
                    k => panic!("Art {k}: loch, destroyed, abrieb, laufmasche, fransen"),
                };
                let num = |i: usize| -> Option<f64> {
                    f.get(i)
                        .map(|s| s.parse().unwrap_or_else(|_| panic!("{s} ist keine Zahl")))
                };
                let piece = project
                    .piece(f[1])
                    .unwrap_or_else(|| panic!("Teil {} gibt es nicht", f[1]));
                let seed =
                    piece.distresses.len() as u32 * 7919 + project.pieces.len() as u32 * 31 + 17;
                let mut d = gs_model::Distress::new(
                    &format!("{}{}", f[0], piece.distresses.len() + 1),
                    kind,
                    [num(2).unwrap(), num(3).unwrap()],
                    seed,
                );
                d.size = [num(4).unwrap(), num(5).unwrap()];
                d.rotation = num(6).unwrap_or(0.0);
                d.amount = num(7).unwrap_or(1.0);
                d.runs = num(8).unwrap_or(0.0);
                project = gs_model::Command::SetDistress {
                    piece_id: f[1].to_string(),
                    distress: d,
                }
                .apply(&project)
                .unwrap_or_else(|e| panic!("--abnutzung {v}: {e}"));
            }
            "--wind" => {
                let v: Vec<f32> = next(&mut it, a)
                    .split(',')
                    .map(|x| x.trim().parse().expect("Zahl"))
                    .collect();
                assert!(v.len() >= 2, "--wind GRAD,MS[,BOEEN]");
                wind = Wind::from_direction(v[0], v[1], v.get(2).copied().unwrap_or(0.5));
            }
            "--gehen" => walk = true,
            "--animation" => animation = Some(next(&mut it, a)),
            "--video" => video = Some(PathBuf::from(next(&mut it, a))),
            "--sekunden" => seconds = next(&mut it, a).parse().expect("Zahl"),
            "--fps" => fps = next(&mut it, a).parse().expect("Zahl"),
            "--ohne-drehung" => spin = false,
            "--foto" => photo = true,
            "--rauschschwelle" => noise = next(&mut it, a).parse().expect("Zahl"),
            "--licht" => {
                lighting = match next(&mut it, a).as_str() {
                    "studio" => gs_render::pathtrace::Lighting::studio(),
                    "tag" => gs_render::pathtrace::Lighting::daylight(),
                    o => panic!("Licht {o} gibt es nicht (studio, tag)"),
                }
            }
            _ => panic!("unbekannte Option {a}"),
        }
    }
    if let Some(path) = &save {
        std::fs::write(path, gs_model::serialize_project(&project)).expect("Projekt speichern");
        println!("{}", path.display());
        if !out_given {
            return;
        }
    }
    std::fs::create_dir_all(&out).expect("Zielordner");
    let human = match figure.as_str() {
        "puppe" => None,
        "mann" => Some(build_human(&HumanParams::preset(Figure::Man))),
        _ => Some(build_human(&HumanParams::preset(Figure::Woman))),
    };
    let avatar = match &human {
        Some(h) => h.avatar.clone(),
        None => build_mannequin(),
    };
    let ctx = GpuContext::new_headless().expect("GPU oder Software-Vulkan nötig");
    let renderer = Renderer::new(&ctx.device);
    let prep = prepare_simulation(&project, &avatar);
    // Gehen: Zyklus vorab; der Solver rechnet dann auf dem gemeinsamen Gitter aller Phasen
    let walk_plan = if walk {
        let h = human.as_ref().expect("--gehen braucht eine Menschenfigur");
        let cycle = h.walk_cycle(WALK_PHASES);
        // Fahrtwind: die Figur geht auf der Stelle, die Luft kommt ihr entgegen
        let seconds = (WALK_PHASES * WALK_FRAMES_PER_PHASE) as f32 / 60.0;
        let speed = h.walk_stride() / seconds;
        println!(
            "Gehen mit {speed:.2} m/s (Doppelschritt {:.2} m in {seconds:.2} s)",
            h.walk_stride()
        );
        wind = wind.with_headwind(speed);
        Some(RefitPlan::cycle(&avatar.positions, &cycle, &avatar).expect("Gehzyklus"))
    } else if let Some(spec) = &animation {
        let h = human
            .as_ref()
            .expect("--animation braucht eine Menschenfigur");
        let keys: Vec<(f32, Pose)> = spec
            .split(',')
            .map(|k| {
                let (t, p) = k.split_once(':').expect("Schlüssel als ZEIT:HALTUNG");
                let pose = match p {
                    "a" | "APose" => Pose::APose,
                    "t" | "TPose" => Pose::TPose,
                    "haengend" | "Relaxed" => Pose::Relaxed,
                    "schritt" | "Walking" => Pose::Walking,
                    "huefte" | "HandsOnHips" => Pose::HandsOnHips,
                    o => panic!("Haltung {o} (a, t, haengend, schritt, huefte)"),
                };
                (t.parse::<f32>().expect("Zeit in s"), pose)
            })
            .collect();
        let bodies = h.animation_bodies(&keys, ANIM_FRAMES_PER_STAGE as f32 / 60.0);
        println!(
            "Animation: {} Schlüssel, {:.2} s, {} Körperformen",
            keys.len(),
            keys.last().map_or(0.0, |k| k.0 - keys[0].0),
            bodies.len()
        );
        RefitPlan::sequence(&avatar.positions, &bodies, &avatar)
    } else {
        None
    };
    let animation_start = walk_plan.as_ref().map_or(0, |p| p.1);
    let sdf = match &walk_plan {
        Some((plan, _)) => plan.sdf(0),
        None => Sdf::for_avatar(&avatar),
    };
    let t0 = Instant::now();
    // Rechenweg: GPU (Vorgabe) oder CPU (Referenz, bitgleich wiederholbar)
    let mut cpu_solver = None;
    let mut gpu_solver = None;
    if cpu {
        cpu_solver = Some(CpuSolver::new(prep.setup.clone(), sdf.clone()));
    } else {
        gpu_solver = Some(GpuSolver::new(&ctx, prep.setup.clone(), &sdf).expect("GPU-Solver"));
    }
    dyn_solver(&mut cpu_solver, &mut gpu_solver).step(frames, 1.0 / 60.0);
    println!(
        "{}: {} Bilder drapiert in {:.1} s",
        project.name,
        frames,
        t0.elapsed().as_secs_f32()
    );
    // Ziehen: die Stelle wie mit zwei Fingern greifen (alle Punkte im Umkreis von 8 mm),
    // in 1,5 s auf den Weg bringen und eine halbe Sekunde halten
    if let Some((piece, at, way)) = &pull {
        let info = prep
            .mesh
            .piece(piece)
            .unwrap_or_else(|| panic!("--ziehen: Teil {piece} gibt es nicht"));
        let r = &prep.mesh.rest2d;
        let mut held: Vec<usize> = (info.vertex_start..info.vertex_start + info.vertex_count)
            .filter(|&v| (r[v][0] - at[0]).hypot(r[v][1] - at[1]) <= 8.0)
            .collect();
        if held.is_empty() {
            held.push(prep.mesh.nearest_vertex(piece, *at).expect("Punkt im Teil") as usize);
        }
        let solver = dyn_solver(&mut cpu_solver, &mut gpu_solver);
        let x0 = solver.positions();
        for k in 1..=120 {
            let t = (k as f32 / 90.0).min(1.0);
            for &v in &held {
                solver.set_fixed(v, Some(Vec3::from_slice(&x0[v][..3]) + *way * t));
            }
            solver.step(1, 1.0 / 60.0);
        }
        let torn = solver.torn().iter().filter(|&&t| t).count();
        println!(
            "gezogen: {:.0} mm an {piece} ({:.0}, {:.0}); {torn} Dreiecke gerissen",
            way.length() * 1000.0,
            at[0],
            at[1]
        );
    }
    let torn = gs_sim::visible_torn(
        &prep.mesh.triangles,
        &dyn_solver(&mut cpu_solver, &mut gpu_solver).torn(),
    );
    let shown_mesh = prep.mesh.without_triangles(&torn);
    // Wind und Gehen: erst einschwingen lassen (Übergang in den Gang, zwei Doppelschritte)
    let mut run = walk_plan.map(|(plan, from)| {
        if walk {
            RefitRun::looping(plan, &prep.setup, WALK_FRAMES_PER_PHASE, from)
        } else {
            RefitRun::animate(plan, &prep.setup, ANIM_FRAMES_PER_STAGE, from, 0)
        }
    });
    let mut body: Option<Vec<Vec3>> = None;
    let moving = run.is_some() || !wind.is_calm();
    dyn_solver(&mut cpu_solver, &mut gpu_solver).set_wind(wind);
    // ein Simulationsbild (mit Gangstufe); liefert die neue Körperform, wenn sie wechselt
    let tick = |cpu_s: &mut Option<CpuSolver>,
                gpu_s: &mut Option<GpuSolver>,
                run: &mut Option<RefitRun>|
     -> Option<Vec<Vec3>> {
        let solver = dyn_solver(cpu_s, gpu_s);
        let mut changed = None;
        if let Some(r) = run {
            loop {
                match r.tick(solver) {
                    RefitStep::Wait => std::thread::sleep(std::time::Duration::from_millis(5)),
                    RefitStep::Stage(_) => {
                        changed = Some(r.body().to_vec());
                        break;
                    }
                    _ => break,
                }
            }
        }
        solver.step(1, 1.0 / 60.0);
        changed
    };
    if moving {
        let warm = if walk || run.is_none() {
            let lead =
                run.as_ref().map_or(0, |r| r.plan.stages() - WALK_PHASES) * WALK_FRAMES_PER_PHASE;
            lead + 2 * WALK_PHASES * WALK_FRAMES_PER_PHASE
        } else {
            // Animation: nur in die erste Haltung gehen; das Video beginnt dort
            animation_start * ANIM_FRAMES_PER_STAGE
        };
        for _ in 0..warm {
            if let Some(b) = tick(&mut cpu_solver, &mut gpu_solver, &mut run) {
                body = Some(b);
            }
        }
        println!("Bewegung eingeschwungen ({warm} Bilder)");
    }
    let x = dyn_solver(&mut cpu_solver, &mut gpu_solver).positions();
    let (images, errors) = load_print_images(&project, base_dir.as_deref());
    for e in &errors {
        eprintln!("Motiv fehlt: {e}");
    }
    let max_tex = ctx.device.limits().max_texture_dimension_2d.min(8192);
    let mut bake = bake_surface(
        &project,
        &prep.mesh,
        &images,
        |i| {
            let c = piece_color(i);
            [c[0], c[1], c[2]]
        },
        4.0,
        max_tex,
    );
    paint_torn(&mut bake, &project, &prep.mesh, &torn);
    println!(
        "Oberfläche {} × {} Pixel ({:.1} Pixel je mm)",
        bake.atlas.width(),
        bake.atlas.height(),
        bake.px_per_mm
    );
    let mut cloth = ClothGpu::new(
        &renderer,
        &ctx.device,
        gpu_solver.as_ref().map(|s| s.particles_buffer()),
        prep.mesh.vertex_count(),
        &prep.mesh.triangles,
        &prep.mesh.seam_pairs,
        &bake.colors,
    );
    if gpu_solver.is_none() {
        cloth.upload(&ctx.queue, &x);
    }
    cloth.set_torn(&ctx.queue, &torn);
    let shown = |b: &Option<Vec<Vec3>>| {
        let mut a = avatar.clone();
        if let Some(b) = b {
            a.positions = b.clone();
        }
        a
    };
    cloth.set_surface(&renderer, &ctx.device, &ctx.queue, Some(&bake));
    let trim_mesh = gs_mesh::build_display_trim_mesh(&project, &prep.mesh);
    let trims = TrimGpu::new(&renderer, &ctx.device, &cloth, &trim_mesh);
    let mut photo_scene: Option<gs_render::pathtrace::PtScene> = None;
    let mut avatar_gpu = AvatarGpu::new(&ctx.device, &shown(&body));
    let scene = Scene {
        avatar: Some(&avatar_gpu),
        prop: None,
        cloth: Some(&cloth),
        trims: Some(&trims),
        show_avatar: true,
    };
    let opts = RenderOptions { transparent };
    let aspect = size[0] as f32 / size[1] as f32;
    // Bildausschnitt nur über Punkte, die noch an Dreiecken hängen (abgerissene fallen)
    let mut used = vec![false; x.len()];
    for t in &shown_mesh.triangles {
        for &v in t {
            used[v as usize] = true;
        }
    }
    let pts = || {
        x.iter()
            .zip(&used)
            .filter(|(_, u)| **u)
            .map(|(p, _)| Vec3::new(p[0], p[1], p[2]))
    };
    for name in &views {
        let yaw = VIEWS
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| {
                panic!("Ansicht {name} gibt es nicht (vorn, schraeg, seite, hinten)")
            })
            .1;
        let cam = frame_camera(pts(), yaw, 0.08, aspect, 0.12);
        let img = if photo {
            photo_scene.get_or_insert_with(|| {
                gs_render::pathtrace::garment_scene(
                    &project,
                    &shown_mesh,
                    &x,
                    Some(&bake),
                    Some(&trim_mesh),
                    Some(&shown(&body)),
                    lighting,
                    !transparent,
                )
            });
            let settings = gs_render::pathtrace::PtSettings {
                noise_threshold: noise,
                transparent,
                ..Default::default()
            };
            let t = Instant::now();
            let pt = gs_render::pathtrace::render(
                photo_scene.as_ref().expect("gerade gebaut"),
                &cam,
                size,
                &settings,
            );
            println!(
                "{name}: Pfadverfolgung in {:.1} s, im Mittel {:.0} Abtastungen je Bildpunkt",
                t.elapsed().as_secs_f32(),
                pt.mean_samples()
            );
            pt.to_rgba8(settings.exposure)
        } else {
            renderer.capture_with(&ctx, size, &cam, &scene, opts)
        };
        let path = out.join(format!("{name}.png"));
        img.save(&path).expect("Bild speichern");
        println!("{}", path.display());
    }
    if turn > 0 {
        let cam = frame_camera(pts(), 0.0, 0.08, aspect, 0.12);
        for k in 0..turn {
            let img = renderer.capture_with(&ctx, size, &turntable(&cam, k, turn), &scene, opts);
            img.save(out.join(format!("dreh-{k:03}.png")))
                .expect("Bild speichern");
        }
        println!("{}/dreh-000.png … dreh-{:03}.png", out.display(), turn - 1);
    }
    let Some(video) = video else {
        return;
    };
    let video = if video.is_relative() && out_given {
        out.join(video)
    } else {
        video
    };
    let n = ((seconds * fps as f32).round() as usize).max(1);
    let steps_per_frame = (60.0 / fps as f32).max(1.0);
    let base_yaw = VIEWS
        .iter()
        .find(|(n, _)| *n == views.first().map_or("vorn", |v| v.as_str()))
        .map_or(0.0, |v| v.1);
    // ganze Figur im Bild (beim Drehen und Gehen wirkt ein abgeschnittener Kopf seltsam)
    let figure: Vec<Vec3> = shown(&body).positions;
    let cam = frame_camera(
        pts().chain(figure.iter().copied()),
        base_yaw,
        0.08,
        aspect,
        0.08,
    );
    let mut mp4 = gs_render::video::Mp4Video::create(&video, size, fps).expect("Video anlegen");
    let mut done_steps = 0.0f32;
    let t1 = Instant::now();
    for k in 0..n {
        if moving && k > 0 {
            done_steps += steps_per_frame;
            while done_steps >= 1.0 {
                done_steps -= 1.0;
                if let Some(b) = tick(&mut cpu_solver, &mut gpu_solver, &mut run) {
                    body = Some(b);
                }
            }
            if let Some(c) = &cpu_solver {
                cloth.upload(&ctx.queue, c.x());
            }
            avatar_gpu = AvatarGpu::new(&ctx.device, &shown(&body));
        }
        let scene = Scene {
            avatar: Some(&avatar_gpu),
            prop: None,
            cloth: Some(&cloth),
            trims: Some(&trims),
            show_avatar: true,
        };
        let view = if spin { turntable(&cam, k, n) } else { cam };
        let img = renderer.capture_with(&ctx, size, &view, &scene, opts);
        mp4.push(&img).expect("Videobild");
    }
    let frames = mp4.finish().expect("Video abschließen");
    println!(
        "{} ({frames} Bilder, {:.1} s gerechnet)",
        video.display(),
        t1.elapsed().as_secs_f32()
    );
}
