//! Zeichnen ohne Fenster: Shader und Zeichenwege laufen ohne Validierungsfehler.

use glam::Vec3;
use gs_avatar::build_mannequin;
use gs_render::*;
use gs_sim::GpuContext;

fn gpu() -> Option<GpuContext> {
    match GpuContext::new_headless() {
        Ok(c) => Some(c),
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

/// Stoff als Fläche, mit Netzlinien, mit Punkten und durchscheinend vor der Figur.
#[test]
fn zeichnet_stoff_in_allen_darstellungen() {
    let Some(ctx) = gpu() else { return };
    let renderer = Renderer::new(&ctx.device);
    let avatar = build_mannequin();
    let a = AvatarGpu::new(&ctx.device, &avatar);
    // ein Quadrat aus zwei Dreiecken vor der Brust
    let x: Vec<[f32; 4]> = [[-0.2, 1.1], [0.2, 1.1], [0.2, 1.5], [-0.2, 1.5]]
        .iter()
        .map(|p| [p[0], p[1], 0.3, 1.0])
        .collect();
    let tris = [[0u32, 1, 2], [0, 2, 3]];
    let cloth = ClothGpu::new(
        &renderer,
        &ctx.device,
        None,
        4,
        &tris,
        &[],
        &[[200, 60, 60, 255]; 4],
    );
    cloth.upload(&ctx.queue, &x);
    let cam = OrbitCamera {
        target: Vec3::new(0.0, 1.3, 0.0),
        distance: 1.5,
        ..OrbitCamera::default()
    };
    let red = [[230, 20, 20]; 4];
    let center = |img: &image::RgbaImage| *img.get_pixel(img.width() / 2, img.height() / 2);
    for (style, ghost) in [(0u8, false), (1, false), (2, false), (0, true)] {
        cloth.set_overlay(&ctx.queue, (style > 0).then_some((&red[..], style)));
        cloth.set_ghost(ghost);
        let img = renderer.capture(
            &ctx,
            [160, 160],
            &cam,
            &Scene {
                avatar: Some(&a),
                prop: None,
                cloth: Some(&cloth),
                show_avatar: true,
                trims: None,
            },
        );
        let c = center(&img).0.map(i32::from);
        println!("Darstellung {style}, durchscheinend {ghost}: Mitte {c:?}");
        if style == 0 && !ghost {
            // deckender Stoff in seiner Farbe
            assert!(c[0] > c[1] + 40, "Stoff nicht sichtbar: {c:?}");
        }
        if ghost {
            // die Figur scheint durch: weniger rot als der deckende Stoff
            assert!(c[0] < c[1] + 120, "Stoff nicht durchscheinend: {c:?}");
        }
    }
}

/// Bedruckter Stoff: das Motiv liegt seitenrichtig auf dem Teil, die Innenseite hat die
/// Teilfarbe, der Hintergrund kann durchsichtig sein.
#[test]
fn zeichnet_druckmotiv_seitenrichtig_und_durchsichtig() {
    let Some(ctx) = gpu() else { return };
    let renderer = Renderer::new(&ctx.device);
    let mut p = gs_model::presets::empty_project();
    p.pieces.push(gs_model::presets::rectangle_piece(
        "t", "Tuch", 400.0, 400.0, 0.0, 0.0,
    ));
    p.design.set_color("t", Some([20, 20, 200]));
    // Motiv: linke Hälfte rot, rechte grün, nur auf der linken Teilhälfte
    let mut img = image::RgbaImage::from_pixel(2, 1, image::Rgba([230, 20, 20, 255]));
    img.put_pixel(1, 0, image::Rgba([20, 200, 20, 255]));
    let mesh = gs_mesh::build_garment_mesh(&p);
    let b = gs_model::geometry::bounds(&mesh.rest2d);
    let mid = [(b.min_x + b.max_x) / 2.0, (b.min_y + b.max_y) / 2.0];
    p.design.prints.push(gs_model::Print {
        id: "print1".into(),
        piece_id: "t".into(),
        image: "m".into(),
        center: mid,
        width: 300.0,
        rotation: 0.0,
        opacity: 1.0,
        clip: false,
    });
    let images = std::collections::HashMap::from([("m".to_string(), img)]);
    let bake = bake_surface(&p, &mesh, &images, |_| [128; 3], 2.0, 1024);
    // Teil in der Ebene z = 0, von vorn (+z) gesehen: 2D-x nach rechts, 2D-y nach oben
    let x: Vec<[f32; 4]> = mesh
        .rest2d
        .iter()
        .map(|q| {
            [
                ((q[0] - mid[0]) / 1000.0) as f32,
                (1.3 + (q[1] - mid[1]) / 1000.0) as f32,
                0.0,
                1.0,
            ]
        })
        .collect();
    let mut cloth = ClothGpu::new(
        &renderer,
        &ctx.device,
        None,
        x.len(),
        &mesh.triangles,
        &[],
        &bake.colors,
    );
    cloth.upload(&ctx.queue, &x);
    cloth.set_surface(&renderer, &ctx.device, &ctx.queue, Some(&bake));
    assert!(cloth.has_surface());
    let shot = |yaw: f32, transparent: bool| {
        let cam = OrbitCamera {
            target: Vec3::new(0.0, 1.3, 0.0),
            yaw,
            pitch: 0.0,
            distance: 1.2,
            ..OrbitCamera::default()
        };
        let scene = Scene {
            avatar: None,
            prop: None,
            cloth: Some(&cloth),
            trims: None,
            show_avatar: false,
        };
        renderer.capture_with(
            &ctx,
            [200, 200],
            &cam,
            &scene,
            RenderOptions { transparent },
        )
    };
    let front = shot(0.0, false);
    let px = |img: &image::RgbaImage, fx: f32, fy: f32| {
        img.get_pixel(
            (img.width() as f32 * fx) as u32,
            (img.height() as f32 * fy) as u32,
        )
        .0
    };
    let l = px(&front, 0.42, 0.5);
    let r = px(&front, 0.58, 0.5);
    let top = px(&front, 0.5, 0.39);
    assert!(l[0] > 2 * l[1] && l[0] > 2 * l[2], "links rot: {l:?}");
    assert!(r[1] > 2 * r[0] && r[1] > 2 * r[2], "rechts grün: {r:?}");
    assert!(top[2] > 2 * top[0], "über dem Motiv Teilfarbe: {top:?}");
    // von hinten: nur Teilfarbe, kein Motiv
    let back = px(&shot(std::f32::consts::PI, false), 0.5, 0.5);
    assert!(
        back[2] > 2 * back[0] && back[2] > 2 * back[1],
        "Innenseite blau: {back:?}"
    );
    // durchsichtiger Hintergrund am Bildrand
    let t = shot(0.0, true);
    assert_eq!(px(&t, 0.02, 0.02)[3], 0);
    assert_eq!(px(&t, 0.5, 0.5)[3], 255);
    // Auswertungskarte überschreibt die Oberfläche, danach kommt sie zurück
    cloth.set_colors(&ctx.queue, Some(&vec![[250, 250, 250]; x.len()]));
    let w = px(&shot(0.0, false), 0.42, 0.5);
    assert!(w[1] > 150, "Karte statt Motiv: {w:?}");
    cloth.set_colors(&ctx.queue, None);
    let l2 = px(&shot(0.0, false), 0.42, 0.5);
    assert!(l2[0] > 2 * l2[1], "Motiv wieder da: {l2:?}");
}
