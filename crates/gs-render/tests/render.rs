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
