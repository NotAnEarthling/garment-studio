//! Rendert die Grundfiguren und Posen der Menschenfigur ohne Fenster nach `docs/bilder`.
//!
//! Aufruf: `cargo run --release -p gs-render --bin gs-avatar-shots [-- Zielordner]`

use glam::Vec3;
use gs_avatar::Sdf;
use gs_avatar::human::{Figure, HumanParams, Pose, SKIN_TONES, build_human};
use gs_model::presets::tshirt_project;
use gs_render::*;
use gs_sim::{GpuContext, GpuSolver, Solver, prepare_simulation};
use image::{RgbaImage, imageops};

fn cam(yaw: f32, target_y: f32, distance: f32) -> OrbitCamera {
    OrbitCamera {
        target: Vec3::new(0.0, target_y, 0.0),
        yaw,
        pitch: 0.05,
        distance,
        ..OrbitCamera::default()
    }
}

fn row(images: &[RgbaImage]) -> RgbaImage {
    let w: u32 = images.iter().map(|i| i.width()).sum();
    let h = images.iter().map(|i| i.height()).max().unwrap_or(1);
    let mut out = RgbaImage::from_pixel(w, h, image::Rgba([255, 255, 255, 255]));
    let mut x = 0;
    for i in images {
        imageops::overlay(&mut out, i, x, 0);
        x += i.width() as i64;
    }
    out
}

fn main() {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "docs/bilder".into());
    std::fs::create_dir_all(&dir).unwrap();
    let ctx = GpuContext::new_headless().expect("GPU oder Software-Vulkan nötig");
    println!("Adapter: {}", ctx.adapter_name);
    let renderer = Renderer::new(&ctx.device);
    let shot = |p: &HumanParams, c: &OrbitCamera, size: [u32; 2]| -> RgbaImage {
        let h = build_human(p);
        let gpu = AvatarGpu::new(&ctx.device, &h.avatar);
        renderer.capture(
            &ctx,
            size,
            c,
            &Scene {
                avatar: Some(&gpu),
                prop: None,
                cloth: None,
                show_avatar: true,
            },
        )
    };

    // Grundfiguren von vorn
    let tones = [1usize, 2, 4, 3, 0];
    let figures: Vec<RgbaImage> = Figure::ALL
        .iter()
        .zip(tones)
        .map(|(f, t)| {
            let mut p = HumanParams::preset(*f);
            p.skin_rgb = SKIN_TONES[t].1;
            shot(&p, &cam(0.0, 0.92, 2.9), [360, 900])
        })
        .collect();
    row(&figures)
        .save(format!("{dir}/avatar-figuren.png"))
        .unwrap();

    // Seiten und Rücken der Frau und des Mannes
    for (f, name) in [(Figure::Woman, "frau"), (Figure::Man, "mann")] {
        let p = HumanParams::preset(f);
        let views: Vec<RgbaImage> = [
            0.0f32,
            1.0,
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
        ]
        .iter()
        .map(|&y| shot(&p, &cam(y, 0.92, 2.6), [420, 900]))
        .collect();
        row(&views)
            .save(format!("{dir}/avatar-{name}-ansichten.png"))
            .unwrap();
    }

    // Posen
    let poses: Vec<RgbaImage> = Pose::ALL
        .iter()
        .map(|&pose| {
            let mut p = HumanParams::preset(Figure::Woman);
            p.pose = pose;
            shot(&p, &cam(0.5, 0.88, 3.0), [380, 820])
        })
        .collect();
    row(&poses).save(format!("{dir}/avatar-posen.png")).unwrap();

    // Gesicht und Hand nah
    let p = HumanParams::preset(Figure::Woman);
    let face = shot(
        &p,
        &OrbitCamera {
            target: Vec3::new(0.0, 1.56, 0.0),
            yaw: 0.45,
            pitch: 0.05,
            distance: 0.62,
            ..OrbitCamera::default()
        },
        [700, 700],
    );
    face.save(format!("{dir}/avatar-gesicht.png")).unwrap();
    // T-Shirt auf Frau und Mann (3 s simuliert)
    let mut shirts = Vec::new();
    for f in [Figure::Woman, Figure::Man] {
        let avatar = build_human(&HumanParams::preset(f)).avatar;
        let sdf = Sdf::for_avatar(&avatar);
        let prep = prepare_simulation(&tshirt_project(), &avatar);
        let mut solver = GpuSolver::new(&ctx, prep.setup.clone(), &sdf).expect("GPU-Solver");
        solver.step(180, 1.0 / 60.0);
        solver.wait();
        let colors: Vec<[u8; 4]> = prep
            .mesh
            .piece_of
            .iter()
            .map(|&p| piece_color(p as usize))
            .collect();
        let cloth = ClothGpu::new(
            &renderer,
            &ctx.device,
            Some(solver.particles_buffer()),
            prep.setup.count,
            &prep.mesh.triangles,
            &prep.mesh.seam_pairs,
            &colors,
        );
        let gpu = AvatarGpu::new(&ctx.device, &avatar);
        for yaw in [0.5f32, std::f32::consts::PI - 0.5] {
            shirts.push(renderer.capture(
                &ctx,
                [420, 820],
                &cam(yaw, 1.0, 2.5),
                &Scene {
                    avatar: Some(&gpu),
                    prop: None,
                    cloth: Some(&cloth),
                    show_avatar: true,
                },
            ));
        }
    }
    row(&shirts)
        .save(format!("{dir}/avatar-tshirt.png"))
        .unwrap();
    println!("Bilder in {dir}");
}
