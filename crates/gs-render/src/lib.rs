//! 3D-Darstellung auf wgpu. Der Stoff wird direkt aus dem Positionspuffer des
//! GPU-Solvers gezeichnet; Normalen rechnet ein Compute-Shader auf demselben
//! Gerät. Gezeichnet wird in eine eigene Textur, die die Oberfläche anzeigt
//! oder die als PNG gespeichert wird.

mod camera;
pub mod distress;
pub mod knit;
pub mod mockup;
pub mod pathtrace;
mod renderer;
mod surface;
pub mod video;
pub mod weave;

pub use camera::OrbitCamera;
pub use renderer::{
    AvatarGpu, COLOR_FORMAT, ClothGpu, RenderOptions, Renderer, Scene, TrimGpu, Viewport,
};
pub use surface::{SurfaceBake, bake_surface, load_print_images, paint_torn};

/// Farbe je Schnittteil (sRGB), in der Reihenfolge der Teile.
pub fn piece_color(i: usize) -> [u8; 4] {
    const C: [[u8; 4]; 6] = [
        [72, 118, 186, 255],
        [196, 112, 72, 255],
        [86, 160, 120, 255],
        [168, 98, 160, 255],
        [200, 170, 70, 255],
        [90, 160, 180, 255],
    ];
    C[i % C.len()]
}
