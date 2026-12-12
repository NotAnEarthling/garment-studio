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
//! `--deckkraft` für dieses Motiv), `--muster BILD` (Allover, danach `--kachel MM`,
//! `--musterdrehung GRAD`, `--musterteile front,back`), `--groesse BxH`, `--ansichten vorn,schraeg,seite,hinten`,
//! `--transparent`, `--cpu` (auf der CPU rechnen), `--bilder N` (Simulationsschritte, Vorgabe 240), `--dreh N`, `-o ORDNER`,
//! `--speichern DATEI` (Entwurf als Projektdatei; ohne `-o` nur speichern).

use glam::Vec3;
use gs_avatar::human::{Figure, HumanParams, build_human};
use gs_avatar::{Sdf, build_mannequin};
use gs_model::design::suggested_placement;
use gs_model::presets::*;
use gs_model::{Print, Project};
use gs_render::mockup::{VIEWS, frame_camera, turntable};
use gs_render::*;
use gs_sim::{CpuSolver, GpuContext, GpuSolver, Solver, prepare_simulation};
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
        _ => panic!("unbekannte Vorlage {name} (tshirt, hemd, jacke, rock, kraeuselrock)"),
    }
}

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
    let mut cpu = false;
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
                });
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
            "--bilder" => frames = next(&mut it, a).parse().expect("Zahl"),
            "--dreh" => turn = next(&mut it, a).parse().expect("Zahl"),
            "-o" => {
                out = PathBuf::from(next(&mut it, a));
                out_given = true;
            }
            "--speichern" => save = Some(PathBuf::from(next(&mut it, a))),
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
    let avatar = match figure.as_str() {
        "puppe" => build_mannequin(),
        "mann" => build_human(&HumanParams::preset(Figure::Man)).avatar,
        _ => build_human(&HumanParams::preset(Figure::Woman)).avatar,
    };
    let ctx = GpuContext::new_headless().expect("GPU oder Software-Vulkan nötig");
    let renderer = Renderer::new(&ctx.device);
    let sdf = Sdf::for_avatar(&avatar);
    let prep = prepare_simulation(&project, &avatar);
    let t0 = Instant::now();
    // Rechenweg: GPU (Vorgabe) oder CPU (Referenz, bitgleich wiederholbar)
    let mut gpu_solver = None;
    let x = if cpu {
        let mut s = CpuSolver::new(prep.setup.clone(), sdf.clone());
        s.step(frames, 1.0 / 60.0);
        s.positions()
    } else {
        let mut s = GpuSolver::new(&ctx, prep.setup.clone(), &sdf).expect("GPU-Solver");
        s.step(frames, 1.0 / 60.0);
        let x = s.positions();
        gpu_solver = Some(s);
        x
    };
    println!(
        "{}: {} Bilder drapiert in {:.1} s",
        project.name,
        frames,
        t0.elapsed().as_secs_f32()
    );
    let (images, errors) = load_print_images(&project, base_dir.as_deref());
    for e in &errors {
        eprintln!("Motiv fehlt: {e}");
    }
    let max_tex = ctx.device.limits().max_texture_dimension_2d.min(8192);
    let bake = bake_surface(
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
    cloth.set_surface(&renderer, &ctx.device, &ctx.queue, Some(&bake));
    let trims = TrimGpu::new(
        &renderer,
        &ctx.device,
        &cloth,
        &gs_mesh::build_trim_mesh(&project, &prep.mesh),
    );
    let avatar_gpu = AvatarGpu::new(&ctx.device, &avatar);
    let scene = Scene {
        avatar: Some(&avatar_gpu),
        prop: None,
        cloth: Some(&cloth),
        trims: Some(&trims),
        show_avatar: true,
    };
    let opts = RenderOptions { transparent };
    let aspect = size[0] as f32 / size[1] as f32;
    let pts = || x.iter().map(|p| Vec3::new(p[0], p[1], p[2]));
    for name in &views {
        let yaw = VIEWS
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| {
                panic!("Ansicht {name} gibt es nicht (vorn, schraeg, seite, hinten)")
            })
            .1;
        let cam = frame_camera(pts(), yaw, 0.08, aspect, 0.12);
        let img = renderer.capture_with(&ctx, size, &cam, &scene, opts);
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
}
