use crate::camera::OrbitCamera;
use glam::Vec3;
use gs_avatar::AvatarData;
use gs_sim::{GpuContext, weld_groups};
use wgpu::util::DeviceExt;

/// Farbformat der Zieltextur (sRGB, damit die Beleuchtung linear rechnet).
pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    light: [f32; 4],
    /// Sicht des Hauptlichts (für Schatten)
    light_vp: [[f32; 4]; 4],
}

/// Kantenlänge der Schattenkarte (Pixel) und halbe Breite des Bereichs, den sie abdeckt (m).
const SHADOW_SIZE: u32 = 2048;
const SHADOW_RADIUS: f32 = 1.4;

/// Zieltextur mit Tiefenpuffer und Kantenglättung.
pub struct Viewport {
    pub size: [u32; 2],
    pub color: wgpu::Texture,
    pub color_view: wgpu::TextureView,
    msaa_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
}

impl Viewport {
    pub fn new(device: &wgpu::Device, size: [u32; 2]) -> Self {
        let size = [size[0].max(1), size[1].max(1)];
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let tex = |label: &str, format, samples, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent,
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let color = tex(
            "3D-Ansicht",
            COLOR_FORMAT,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let msaa = tex(
            "3D-Ansicht MSAA",
            COLOR_FORMAT,
            SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let depth = tex(
            "Tiefe",
            DEPTH_FORMAT,
            SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        Self {
            size,
            color_view: color.create_view(&Default::default()),
            color,
            msaa_view: msaa.create_view(&Default::default()),
            depth_view: depth.create_view(&Default::default()),
        }
    }

    pub fn aspect(&self) -> f32 {
        self.size[0] as f32 / self.size[1] as f32
    }
}

/// Figur auf der GPU.
pub struct AvatarGpu {
    vertices: wgpu::Buffer,
    normals: wgpu::Buffer,
    colors: wgpu::Buffer,
    /// Farben, wie sie gebaut wurden (für Karten, die die Figur einfärben)
    base_colors: Vec<[u8; 4]>,
    extra: wgpu::Buffer,
    base_extra: Vec<[u8; 4]>,
    indices: wgpu::Buffer,
    index_count: u32,
}

impl AvatarGpu {
    /// Farben je Punkt, wie die Figur gebaut wurde (Alpha = Materialkennung).
    pub fn base_colors(&self) -> &[[u8; 4]] {
        &self.base_colors
    }

    /// Färbt die Figur ein (etwa Druckkarte); `None` stellt die Grundfarben wieder her.
    pub fn set_colors(&self, queue: &wgpu::Queue, colors: Option<&[[u8; 4]]>) {
        let c = colors
            .filter(|c| c.len() == self.base_colors.len())
            .unwrap_or(&self.base_colors);
        queue.write_buffer(&self.colors, 0, bytemuck::cast_slice(c));
    }

    /// Aufgemalte Unterwäsche zeigen oder ausblenden (Karten färben sie selbst ein).
    pub fn show_overlay(&self, queue: &wgpu::Queue, show: bool) {
        if show {
            queue.write_buffer(&self.extra, 0, bytemuck::cast_slice(&self.base_extra));
        } else {
            let none = vec![[0u8; 4]; self.base_extra.len()];
            queue.write_buffer(&self.extra, 0, bytemuck::cast_slice(&none));
        }
    }

    pub fn new(device: &wgpu::Device, avatar: &AvatarData) -> Self {
        let pos: Vec<[f32; 4]> = avatar
            .positions
            .iter()
            .map(|p| p.extend(1.0).to_array())
            .collect();
        let nrm: Vec<[f32; 4]> = avatar
            .normals()
            .iter()
            .map(|n| n.extend(0.0).to_array())
            .collect();
        let col: Vec<[u8; 4]> = avatar
            .colors
            .clone()
            .filter(|c| c.len() == pos.len())
            .unwrap_or_else(|| vec![[214, 206, 196, 0]; pos.len()]);
        // Zusatzdaten: x = Abstand zum Unterwäsche-Rand, ±1,5 cm auf 0…255 (0,5 = Rand)
        let extra: Vec<[u8; 4]> = match &avatar.overlay {
            Some(o) if o.len() == pos.len() => o
                .iter()
                .map(|d| {
                    [
                        ((0.5 + d / 0.03).clamp(0.0, 1.0) * 255.0).round() as u8,
                        0,
                        0,
                        0,
                    ]
                })
                .collect(),
            _ => vec![[0, 0, 0, 0]; pos.len()],
        };
        let buf = |label, contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        Self {
            vertices: buf(
                "Figur Punkte",
                bytemuck::cast_slice(&pos),
                wgpu::BufferUsages::VERTEX,
            ),
            normals: buf(
                "Figur Normalen",
                bytemuck::cast_slice(&nrm),
                wgpu::BufferUsages::VERTEX,
            ),
            colors: buf(
                "Figur Farben",
                bytemuck::cast_slice(&col),
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            ),
            base_colors: col,
            extra: buf(
                "Figur Zusatzdaten",
                bytemuck::cast_slice(&extra),
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            ),
            base_extra: extra,
            indices: buf(
                "Figur Dreiecke",
                bytemuck::cast_slice(&avatar.indices),
                wgpu::BufferUsages::INDEX,
            ),
            index_count: avatar.indices.len() as u32,
        }
    }
}

/// Stoff auf der GPU. Die Positionen liegen entweder im Puffer des GPU-Solvers
/// (geteilt, ohne Kopie) oder in einem eigenen Puffer, der vom CPU-Solver befüllt wird.
pub struct ClothGpu {
    positions: wgpu::Buffer,
    owns_positions: bool,
    normals: wgpu::Buffer,
    colors: wgpu::Buffer,
    base_colors: Vec<[u8; 4]>,
    /// durchscheinend zeichnen (z. B. Druckkarte, die Figur darunter ist eingefärbt)
    ghost: std::sync::atomic::AtomicBool,
    /// Farben für Netzlinien und Punkte über dem Stoff
    overlay_colors: wgpu::Buffer,
    /// Netzkanten (je zwei Punktindizes)
    edges: wgpu::Buffer,
    edge_index_count: u32,
    /// 0 = nur Fläche, 1 = Netzlinien, 2 = Punkte
    style: std::sync::atomic::AtomicU8,
    indices: wgpu::Buffer,
    index_count: u32,
    count: u32,
    normal_group: wgpu::BindGroup,
    _keep: Vec<wgpu::Buffer>,
    /// Gebackene Oberfläche (Farben und Motive), wenn gesetzt
    surface: Option<SurfaceGpu>,
    /// Farben beim Anlegen (ohne Oberfläche)
    piece_colors: Vec<[u8; 4]>,
    /// Farben gerade von einer Auswertungskarte überschrieben
    colors_overridden: std::sync::atomic::AtomicBool,
    /// Dreiecke beim Anlegen (für das Ausblenden gerissener Dreiecke)
    tri_list: Vec<[u32; 3]>,
}

/// Texturkoordinaten und Atlas einer gebackenen Oberfläche.
struct SurfaceGpu {
    uv: wgpu::Buffer,
    group: wgpu::BindGroup,
}

/// Wie gezeichnet wird (für Bildausgaben).
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderOptions {
    /// Hintergrund durchsichtig und ohne Boden (für Mockups)
    pub transparent: bool,
}

impl ClothGpu {
    /// `positions`: Puffer mit 16 Byte je Punkt (x, y, z, w), Nutzung STORAGE | VERTEX.
    /// `None` legt einen eigenen Puffer an, der mit [`ClothGpu::upload`] befüllt wird.
    pub fn new(
        renderer: &Renderer,
        device: &wgpu::Device,
        positions: Option<&wgpu::Buffer>,
        count: usize,
        triangles: &[[u32; 3]],
        seam_pairs: &[[u32; 2]],
        colors: &[[u8; 4]],
    ) -> Self {
        let buf = |label, contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let (positions, owns_positions) = match positions {
            Some(b) => (b.clone(), false),
            None => (
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Stoff Punkte"),
                    size: (count as u64 * 16).max(16),
                    usage: wgpu::BufferUsages::VERTEX
                        | wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                true,
            ),
        };
        // Angrenzende Dreiecke je Punkt; verschweißte Nahtpunkte teilen ihre Listen.
        let mut per_vertex: Vec<Vec<u32>> = vec![Vec::new(); count];
        for (t, tri) in triangles.iter().enumerate() {
            for &v in tri {
                per_vertex[v as usize].push(t as u32);
            }
        }
        let (members, offsets) = weld_groups(seam_pairs, count);
        for g in offsets.windows(2) {
            let ms = &members[g[0] as usize..g[1] as usize];
            let mut all: Vec<u32> = ms
                .iter()
                .flat_map(|&m| per_vertex[m as usize].clone())
                .collect();
            all.sort_unstable();
            all.dedup();
            for &m in ms {
                per_vertex[m as usize] = all.clone();
            }
        }
        let mut adj_off = vec![0u32];
        let mut adj = Vec::new();
        for l in &per_vertex {
            adj.extend(l);
            adj_off.push(adj.len() as u32);
        }
        if adj.is_empty() {
            adj.push(0);
        }
        let storage = wgpu::BufferUsages::STORAGE;
        let flat: Vec<u32> = triangles.iter().flatten().copied().collect();
        let tris = buf(
            "Stoff Dreiecke (Normalen)",
            bytemuck::cast_slice(if flat.is_empty() { &[0u32] } else { &flat[..] }),
            storage,
        );
        let adj_off_buf = buf("Nachbarn Beginn", bytemuck::cast_slice(&adj_off), storage);
        let adj_buf = buf("Nachbarn", bytemuck::cast_slice(&adj), storage);
        let params = buf(
            "Normalen Parameter",
            bytemuck::cast_slice(&[count as u32, 0, 0, 0]),
            wgpu::BufferUsages::UNIFORM,
        );
        let normals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Stoff Normalen"),
            size: (count as u64 * 16).max(16),
            usage: wgpu::BufferUsages::VERTEX | storage,
            mapped_at_creation: false,
        });
        let normal_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Normalen"),
            layout: &renderer.normal_layout,
            entries: &[&params, &positions, &tris, &adj_off_buf, &adj_buf, &normals]
                .iter()
                .enumerate()
                .map(|(i, b)| wgpu::BindGroupEntry {
                    binding: i as u32,
                    resource: b.as_entire_binding(),
                })
                .collect::<Vec<_>>(),
        });
        let rgba: Vec<[u8; 4]> = colors.iter().map(|c| [c[0], c[1], c[2], 255]).collect();
        let mut edge_set: Vec<[u32; 2]> = triangles
            .iter()
            .flat_map(|t| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]])
            .map(|[a, b]| [a.min(b), a.max(b)])
            .collect();
        edge_set.sort_unstable();
        edge_set.dedup();
        let edge_list: Vec<u32> = edge_set.into_iter().flatten().collect();
        Self {
            positions,
            owns_positions,
            normals,
            colors: buf(
                "Stoff Farben",
                bytemuck::cast_slice(&rgba),
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            ),
            piece_colors: rgba.clone(),
            base_colors: rgba,
            ghost: Default::default(),
            overlay_colors: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Stoff Netzfarben"),
                size: (count as u64 * 4).max(4),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            edges: buf(
                "Stoff Netzkanten",
                bytemuck::cast_slice(if edge_list.is_empty() {
                    &[0u32, 0][..]
                } else {
                    &edge_list[..]
                }),
                wgpu::BufferUsages::INDEX,
            ),
            edge_index_count: edge_list.len() as u32,
            style: Default::default(),
            indices: buf(
                "Stoff Dreiecke",
                bytemuck::cast_slice(&flat),
                wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            ),
            tri_list: triangles.to_vec(),
            index_count: flat.len() as u32,
            count: count as u32,
            normal_group,
            _keep: vec![tris, adj_off_buf, adj_buf, params],
            surface: None,
            colors_overridden: Default::default(),
        }
    }

    /// Setzt die gebackene Oberfläche (Farben und Druckmotive) oder nimmt sie zurück.
    /// Die Farben der Bake werden zur Grundfarbe (Innenseite, Netz ohne Textur).
    pub fn set_surface(
        &mut self,
        renderer: &Renderer,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bake: Option<&crate::SurfaceBake>,
    ) {
        let Some(bake) = bake.filter(|b| b.uv.len() == self.count as usize) else {
            if self.surface.take().is_some() {
                self.base_colors = self.piece_colors.clone();
                if !self
                    .colors_overridden
                    .load(std::sync::atomic::Ordering::Relaxed)
                {
                    queue.write_buffer(&self.colors, 0, bytemuck::cast_slice(&self.base_colors));
                }
            }
            return;
        };
        self.base_colors = bake.colors.clone();
        if !self
            .colors_overridden
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            queue.write_buffer(&self.colors, 0, bytemuck::cast_slice(&self.base_colors));
        }
        let uv = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Stoff Texturkoordinaten"),
            contents: bytemuck::cast_slice(if bake.uv.is_empty() {
                &[[0.0f32; 2]][..]
            } else {
                &bake.uv[..]
            }),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let mips = crate::surface::mip_chain(&bake.atlas);
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Stoff Oberfläche"),
            size: wgpu::Extent3d {
                width: bake.atlas.width(),
                height: bake.atlas.height(),
                depth_or_array_layers: 1,
            },
            mip_level_count: mips.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (level, m) in mips.iter().enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                m.as_raw(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(m.width() * 4),
                    rows_per_image: Some(m.height()),
                },
                wgpu::Extent3d {
                    width: m.width(),
                    height: m.height(),
                    depth_or_array_layers: 1,
                },
            );
        }
        let view = tex.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Stoff Oberfläche"),
            layout: &renderer.surface_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&renderer.surface_sampler),
                },
            ],
        });
        self.surface = Some(SurfaceGpu { uv, group });
    }

    /// Hat der Stoff eine gebackene Oberfläche?
    /// Blendet gerissene Dreiecke aus (`torn` je Dreieck; leer = alle zeigen).
    pub fn set_torn(&self, queue: &wgpu::Queue, torn: &[bool]) {
        if self.tri_list.is_empty() {
            return;
        }
        let flat: Vec<u32> = self
            .tri_list
            .iter()
            .enumerate()
            .flat_map(|(k, t)| {
                if torn.get(k).copied().unwrap_or(false) {
                    [t[0]; 3]
                } else {
                    *t
                }
            })
            .collect();
        queue.write_buffer(&self.indices, 0, bytemuck::cast_slice(&flat));
    }

    pub fn has_surface(&self) -> bool {
        self.surface.is_some()
    }

    /// Schreibt Positionen vom CPU-Solver in den eigenen Puffer.
    pub fn upload(&self, queue: &wgpu::Queue, positions: &[[f32; 4]]) {
        assert!(self.owns_positions, "Puffer gehört dem GPU-Solver");
        queue.write_buffer(&self.positions, 0, bytemuck::cast_slice(positions));
    }

    /// Färbt den Stoff je Punkt ein (Auswertungskarten); `None` stellt die Farben
    /// der Teile wieder her.
    pub fn set_colors(&self, queue: &wgpu::Queue, colors: Option<&[[u8; 3]]>) {
        let colors = colors.filter(|c| c.len() == self.base_colors.len());
        self.colors_overridden
            .store(colors.is_some(), std::sync::atomic::Ordering::Relaxed);
        match colors {
            Some(c) => {
                let rgba: Vec<[u8; 4]> = c.iter().map(|c| [c[0], c[1], c[2], 255]).collect();
                queue.write_buffer(&self.colors, 0, bytemuck::cast_slice(&rgba));
            }
            None => queue.write_buffer(&self.colors, 0, bytemuck::cast_slice(&self.base_colors)),
        }
    }

    /// Netzlinien (`style` 1) oder Punkte (`style` 2) in eigenen Farben über dem
    /// Stoff zeichnen; `None` schaltet sie ab.
    pub fn set_overlay(&self, queue: &wgpu::Queue, overlay: Option<(&[[u8; 3]], u8)>) {
        use std::sync::atomic::Ordering;
        match overlay.filter(|(c, _)| c.len() == self.base_colors.len()) {
            Some((c, style)) => {
                let rgba: Vec<[u8; 4]> = c.iter().map(|c| [c[0], c[1], c[2], 255]).collect();
                queue.write_buffer(&self.overlay_colors, 0, bytemuck::cast_slice(&rgba));
                self.style.store(style, Ordering::Relaxed);
            }
            None => self.style.store(0, Ordering::Relaxed),
        }
    }

    /// Stoff durchscheinend zeichnen (die Figur bleibt sichtbar) oder wieder deckend.
    pub fn set_ghost(&self, on: bool) {
        self.ghost.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn shares_solver_buffer(&self) -> bool {
        !self.owns_positions
    }
}

/// Zubehör auf der GPU: ein Compute-Shader setzt die Punkte in jedem Bild aus den
/// Stoffpositionen, gezeichnet wird wie die Figur.
pub struct TrimGpu {
    positions: wgpu::Buffer,
    normals: wgpu::Buffer,
    colors: wgpu::Buffer,
    extra: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
    count: u32,
    group: wgpu::BindGroup,
    _keep: Vec<wgpu::Buffer>,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TrimVertexGpu {
    tri: [u32; 4],
    bary: [f32; 4],
    gx: [f32; 4],
    gy: [f32; 4],
    off: [f32; 4],
    nrm: [f32; 4],
}

impl TrimGpu {
    pub fn new(
        renderer: &Renderer,
        device: &wgpu::Device,
        cloth: &ClothGpu,
        trims: &gs_mesh::TrimMesh,
    ) -> Self {
        let buf = |label, contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let ext = |a: [f32; 3]| [a[0], a[1], a[2], 0.0];
        let mut verts: Vec<TrimVertexGpu> = trims
            .vertices
            .iter()
            .map(|v| TrimVertexGpu {
                tri: [v.anchor.tri[0], v.anchor.tri[1], v.anchor.tri[2], 0],
                bary: ext(v.anchor.bary),
                gx: ext(v.anchor.gx),
                gy: ext(v.anchor.gy),
                off: ext(v.offset),
                nrm: ext(v.normal),
            })
            .collect();
        let count = verts.len();
        if verts.is_empty() {
            verts.push(bytemuck::Zeroable::zeroed());
        }
        let mut colors: Vec<[u8; 4]> = trims.vertices.iter().map(|v| v.color).collect();
        let mut extra: Vec<[u8; 4]> = trims
            .vertices
            .iter()
            .map(|v| [0, if v.metal { 255 } else { 0 }, 0, 0])
            .collect();
        let mut idx = trims.indices.clone();
        if colors.is_empty() {
            colors.push([0; 4]);
            extra.push([0; 4]);
        }
        if idx.is_empty() {
            idx.push(0);
        }
        let size = (verts.len() as u64) * 16;
        let out = |label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            })
        };
        let positions = out("Zubehör Punkte");
        let normals = out("Zubehör Normalen");
        let params = buf(
            "Zubehör Parameter",
            bytemuck::cast_slice(&[count as u32, 0, 0, 0]),
            wgpu::BufferUsages::UNIFORM,
        );
        let bind = buf(
            "Zubehör Bindung",
            bytemuck::cast_slice(&verts),
            wgpu::BufferUsages::STORAGE,
        );
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Zubehör"),
            layout: &renderer.trim_layout,
            entries: &[&params, &cloth.positions, &bind, &positions, &normals]
                .iter()
                .enumerate()
                .map(|(i, b)| wgpu::BindGroupEntry {
                    binding: i as u32,
                    resource: b.as_entire_binding(),
                })
                .collect::<Vec<_>>(),
        });
        Self {
            positions,
            normals,
            colors: buf(
                "Zubehör Farben",
                bytemuck::cast_slice(&colors),
                wgpu::BufferUsages::VERTEX,
            ),
            extra: buf(
                "Zubehör Material",
                bytemuck::cast_slice(&extra),
                wgpu::BufferUsages::VERTEX,
            ),
            indices: buf(
                "Zubehör Dreiecke",
                bytemuck::cast_slice(&idx),
                wgpu::BufferUsages::INDEX,
            ),
            index_count: trims.indices.len() as u32,
            count: count as u32,
            group,
            _keep: vec![params, bind],
        }
    }
}

/// Was gezeichnet wird.
#[derive(Default)]
pub struct Scene<'a> {
    pub avatar: Option<&'a AvatarGpu>,
    /// Requisit (Stuhl, Fahrrad); wird auch bei ausgeblendeter Figur gezeigt
    pub prop: Option<&'a AvatarGpu>,
    pub cloth: Option<&'a ClothGpu>,
    /// Zubehör auf dem Stoff (muss zu `cloth` gehören)
    pub trims: Option<&'a TrimGpu>,
    pub show_avatar: bool,
}

pub struct Renderer {
    camera_buf: wgpu::Buffer,
    camera_group: wgpu::BindGroup,
    /// Schatten: Tiefenbild aus Sicht des Hauptlichts
    shadow_view: wgpu::TextureView,
    shadow_group: wgpu::BindGroup,
    shadow_pipe: wgpu::RenderPipeline,
    shadow_print_pipe: wgpu::RenderPipeline,
    mesh_pipe: wgpu::RenderPipeline,
    ghost_pipe: wgpu::RenderPipeline,
    line_pipe: wgpu::RenderPipeline,
    point_pipe: wgpu::RenderPipeline,
    ground_pipe: wgpu::RenderPipeline,
    normal_pipe: wgpu::ComputePipeline,
    normal_layout: wgpu::BindGroupLayout,
    trim_pipe: wgpu::ComputePipeline,
    trim_layout: wgpu::BindGroupLayout,
    print_pipe: wgpu::RenderPipeline,
    surface_layout: wgpu::BindGroupLayout,
    surface_sampler: wgpu::Sampler,
}

impl Renderer {
    pub fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Darstellung"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders.wgsl").into()),
        });
        let camera_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Kamera"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_entry = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Kamera"),
            entries: &[
                uniform_entry,
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Schatten"),
            size: wgpu::Extent3d {
                width: SHADOW_SIZE,
                height: SHADOW_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&Default::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Schatten"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let camera_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Kamera"),
            layout: &camera_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
            ],
        });
        // Schattendurchgang: nur die Kamera (die Schattenkarte ist dort Ziel, nicht Quelle)
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Schatten"),
            entries: &[uniform_entry],
        });
        let shadow_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Schatten"),
            layout: &shadow_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buf.as_entire_binding(),
            }],
        });
        let shadow_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Schatten"),
            bind_group_layouts: &[Some(&shadow_layout)],
            immediate_size: 0,
        });
        let pos_attr: &'static [wgpu::VertexAttribute] =
            Box::leak(Box::new([wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 0,
                shader_location: 0,
            }]));
        let shadow_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Schatten"),
            layout: Some(&shadow_pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 16,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: pos_attr,
                })],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: Default::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Darstellung"),
            bind_group_layouts: &[Some(&camera_layout)],
            immediate_size: 0,
        });
        let attrs = [
            [wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 0,
                shader_location: 0,
            }],
            [wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 0,
                shader_location: 1,
            }],
            [wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Unorm8x4,
                offset: 0,
                shader_location: 2,
            }],
            [wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Unorm8x4,
                offset: 0,
                shader_location: 3,
            }],
        ];
        let vb = |stride, a: &'static [wgpu::VertexAttribute]| {
            Some(wgpu::VertexBufferLayout {
                array_stride: stride,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: a,
            })
        };
        let attrs: &'static [[wgpu::VertexAttribute; 1]; 4] = Box::leak(Box::new(attrs));
        let buffers = [
            vb(16, &attrs[0]),
            vb(16, &attrs[1]),
            vb(4, &attrs[2]),
            vb(4, &attrs[3]),
        ];
        let depth = |write| {
            Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(write),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            })
        };
        let target = [Some(wgpu::ColorTargetState {
            format: COLOR_FORMAT,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let blended = [Some(wgpu::ColorTargetState {
            format: COLOR_FORMAT,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let pipe_full = |label,
                         vs,
                         fs,
                         bufs: &[Option<wgpu::VertexBufferLayout>],
                         opaque: bool,
                         topology: wgpu::PrimitiveTopology| {
            let targets = if opaque { &target } else { &blended };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: bufs,
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: depth(opaque),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let tri = wgpu::PrimitiveTopology::TriangleList;
        let pipe_with = |label, vs, fs, bufs: &[Option<wgpu::VertexBufferLayout>], opaque| {
            pipe_full(label, vs, fs, bufs, opaque, tri)
        };
        let pipe = |label, vs, fs, bufs: &[Option<wgpu::VertexBufferLayout>]| {
            pipe_with(label, vs, fs, bufs, true)
        };
        let mesh_pipe = pipe("Netze", "vs_mesh", "fs_mesh", &buffers);
        // durchscheinender Stoff: ohne Tiefenschreiben, nach allem Deckenden gezeichnet
        let ghost_pipe = pipe_with(
            "Stoff durchscheinend",
            "vs_mesh",
            "fs_ghost",
            &buffers,
            false,
        );
        let ground_pipe = pipe("Boden", "vs_ground", "fs_ground", &[]);
        // Netzlinien und Punkte der Auswertungskarten: Lage und Farbe
        let line_pipe = pipe_full(
            "Netzlinien",
            "vs_overlay",
            "fs_flat",
            &[buffers[0].clone(), buffers[2].clone()],
            true,
            wgpu::PrimitiveTopology::LineList,
        );
        let inst = |stride, a: &'static [wgpu::VertexAttribute]| {
            Some(wgpu::VertexBufferLayout {
                array_stride: stride,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: a,
            })
        };
        let point_pipe = pipe_full(
            "Netzpunkte",
            "vs_point",
            "fs_flat",
            &[inst(16, &attrs[0]), inst(4, &attrs[2])],
            true,
            tri,
        );

        let surface_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Stoff Oberfläche"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let surface_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Stoff Oberfläche"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let print_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Bedruckter Stoff"),
            bind_group_layouts: &[Some(&camera_layout), Some(&surface_layout)],
            immediate_size: 0,
        });
        let uv_attr: &'static [wgpu::VertexAttribute] =
            Box::leak(Box::new([wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 0,
                shader_location: 3,
            }]));
        let print_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Bedruckter Stoff"),
            layout: Some(&print_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_print"),
                compilation_options: Default::default(),
                buffers: &[
                    buffers[0].clone(),
                    buffers[1].clone(),
                    buffers[2].clone(),
                    vb(8, uv_attr),
                ],
            },
            primitive: wgpu::PrimitiveState {
                topology: tri,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: depth(true),
            multisample: wgpu::MultisampleState {
                count: SAMPLES,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_print"),
                compilation_options: Default::default(),
                targets: &target,
            }),
            multiview_mask: None,
            cache: None,
        });
        // Schatten des bedruckten Stoffs (Lücken im Distressing lassen Licht durch)
        let shadow_print_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Schatten Oberfläche"),
            bind_group_layouts: &[Some(&shadow_layout), Some(&surface_layout)],
            immediate_size: 0,
        });
        let shadow_print_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Schatten Oberfläche"),
            layout: Some(&shadow_print_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_shadow_print"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: 16,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: pos_attr,
                    }),
                    vb(8, uv_attr),
                ],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_shadow_print"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            multiview_mask: None,
            cache: None,
        });

        let e = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let ro = wgpu::BufferBindingType::Storage { read_only: true };
        let normal_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Normalen"),
            entries: &[
                e(0, wgpu::BufferBindingType::Uniform),
                e(1, ro),
                e(2, ro),
                e(3, ro),
                e(4, ro),
                e(5, wgpu::BufferBindingType::Storage { read_only: false }),
            ],
        });
        let normal_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Normalen"),
            bind_group_layouts: &[Some(&normal_layout)],
            immediate_size: 0,
        });
        let normal_pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Normalen"),
            layout: Some(&normal_pl),
            module: &module,
            entry_point: Some("cs_normals"),
            compilation_options: Default::default(),
            cache: None,
        });
        let trim_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Zubehör"),
            source: wgpu::ShaderSource::Wgsl(include_str!("trims.wgsl").into()),
        });
        let rw = wgpu::BufferBindingType::Storage { read_only: false };
        let trim_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Zubehör"),
            entries: &[
                e(0, wgpu::BufferBindingType::Uniform),
                e(1, ro),
                e(2, ro),
                e(3, rw),
                e(4, rw),
            ],
        });
        let trim_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Zubehör"),
            bind_group_layouts: &[Some(&trim_layout)],
            immediate_size: 0,
        });
        let trim_pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Zubehör"),
            layout: Some(&trim_pl),
            module: &trim_module,
            entry_point: Some("cs_trims"),
            compilation_options: Default::default(),
            cache: None,
        });
        Self {
            camera_buf,
            camera_group,
            shadow_view,
            shadow_group,
            shadow_pipe,
            shadow_print_pipe,
            mesh_pipe,
            ghost_pipe,
            line_pipe,
            point_pipe,
            ground_pipe,
            normal_pipe,
            normal_layout,
            trim_pipe,
            trim_layout,
            print_pipe,
            surface_layout,
            surface_sampler,
        }
    }

    /// Rechnet die Stoffnormalen und zeichnet die Szene in `vp`.
    pub fn render(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        vp: &Viewport,
        cam: &OrbitCamera,
        scene: &Scene,
    ) {
        self.render_with(queue, enc, vp, cam, scene, RenderOptions::default());
    }

    /// Wie [`Renderer::render`], mit Optionen (durchsichtiger Hintergrund).
    pub fn render_with(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        vp: &Viewport,
        cam: &OrbitCamera,
        scene: &Scene,
        opts: RenderOptions,
    ) {
        let eye = cam.eye();
        let light = (Vec3::new(0.45, 0.9, 0.65) + (eye - cam.target).normalize() * 0.4).normalize();
        // Schattenkarte: Parallellicht, ausgerichtet auf die Figur (steht im Ursprung)
        let center = Vec3::new(cam.target.x, 0.9, cam.target.z);
        let up = if light.y.abs() > 0.95 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        let light_view = crate::camera::look_at_rh(center + light * 4.0, center, up);
        let r = SHADOW_RADIUS;
        let light_proj = crate::camera::orthographic_rh(-r, r, -r, r, 0.5, 8.0);
        let u = CameraUniform {
            view_proj: cam.view_proj(vp.aspect()).to_cols_array_2d(),
            eye: eye.extend(1.0).to_array(),
            // w: Seitenverhältnis (für Punkte gleicher Größe in x und y)
            light: light.extend(vp.aspect()).to_array(),
            light_vp: (light_proj * light_view).to_cols_array_2d(),
        };
        queue.write_buffer(&self.camera_buf, 0, bytemuck::bytes_of(&u));
        if let Some(c) = scene.cloth {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Normalen"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.normal_pipe);
            pass.set_bind_group(0, &c.normal_group, &[]);
            pass.dispatch_workgroups(c.count.div_ceil(64), 1, 1);
        }
        if let Some(t) = scene.trims.filter(|t| t.count > 0) {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Zubehör"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.trim_pipe);
            pass.set_bind_group(0, &t.group, &[]);
            pass.dispatch_workgroups(t.count.div_ceil(64), 1, 1);
        }
        // Schattenkarte: alles, was Schatten wirft (Figur, Requisit, Stoff, Zubehör)
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Schatten"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.shadow_pipe);
            pass.set_bind_group(0, &self.shadow_group, &[]);
            let figure = scene.avatar.filter(|_| scene.show_avatar);
            for a in figure.into_iter().chain(scene.prop) {
                pass.set_vertex_buffer(0, a.vertices.slice(..));
                pass.set_index_buffer(a.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..a.index_count, 0, 0..1);
            }
            if let Some(c) = scene.cloth.filter(|c| c.index_count > 0) {
                pass.set_vertex_buffer(0, c.positions.slice(..));
                pass.set_index_buffer(c.indices.slice(..), wgpu::IndexFormat::Uint32);
                if let Some(s) = c.surface.as_ref() {
                    pass.set_pipeline(&self.shadow_print_pipe);
                    pass.set_bind_group(1, &s.group, &[]);
                    pass.set_vertex_buffer(1, s.uv.slice(..));
                    pass.draw_indexed(0..c.index_count, 0, 0..1);
                    pass.set_pipeline(&self.shadow_pipe);
                } else {
                    pass.draw_indexed(0..c.index_count, 0, 0..1);
                }
            }
            if let Some(t) = scene.trims.filter(|t| t.index_count > 0) {
                pass.set_vertex_buffer(0, t.positions.slice(..));
                pass.set_index_buffer(t.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..t.index_count, 0, 0..1);
            }
        }
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("3D-Ansicht"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &vp.msaa_view,
                depth_slice: None,
                resolve_target: Some(&vp.color_view),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(if opts.transparent {
                        wgpu::Color::TRANSPARENT
                    } else {
                        wgpu::Color {
                            r: 0.74,
                            g: 0.76,
                            b: 0.79,
                            a: 1.0,
                        }
                    }),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &vp.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.camera_group, &[]);
        if !opts.transparent {
            pass.set_pipeline(&self.ground_pipe);
            pass.draw(0..6, 0..1);
        }
        pass.set_pipeline(&self.mesh_pipe);
        let figure = scene.avatar.filter(|_| scene.show_avatar);
        for a in figure.into_iter().chain(scene.prop) {
            pass.set_vertex_buffer(0, a.vertices.slice(..));
            pass.set_vertex_buffer(1, a.normals.slice(..));
            pass.set_vertex_buffer(2, a.colors.slice(..));
            pass.set_vertex_buffer(3, a.extra.slice(..));
            pass.set_index_buffer(a.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..a.index_count, 0, 0..1);
        }
        let ghost = scene
            .cloth
            .is_some_and(|c| c.ghost.load(std::sync::atomic::Ordering::Relaxed));
        let printed = scene.cloth.filter(|c| {
            !ghost
                && c.index_count > 0
                && !c
                    .colors_overridden
                    .load(std::sync::atomic::Ordering::Relaxed)
        });
        if let Some((c, s)) = printed.and_then(|c| c.surface.as_ref().map(|s| (c, s))) {
            pass.set_pipeline(&self.print_pipe);
            pass.set_bind_group(1, &s.group, &[]);
            pass.set_vertex_buffer(0, c.positions.slice(..));
            pass.set_vertex_buffer(1, c.normals.slice(..));
            pass.set_vertex_buffer(2, c.colors.slice(..));
            pass.set_vertex_buffer(3, s.uv.slice(..));
            pass.set_index_buffer(c.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..c.index_count, 0, 0..1);
            pass.set_pipeline(&self.mesh_pipe);
        } else if let Some(c) = scene.cloth.filter(|_| !ghost)
            && c.index_count > 0
        {
            pass.set_vertex_buffer(0, c.positions.slice(..));
            pass.set_vertex_buffer(1, c.normals.slice(..));
            pass.set_vertex_buffer(2, c.colors.slice(..));
            // Zusatzdaten braucht der Stoff nicht; die Farben dienen als Platzhalter
            pass.set_vertex_buffer(3, c.colors.slice(..));
            pass.set_index_buffer(c.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..c.index_count, 0, 0..1);
        }
        if let Some(t) = scene.trims.filter(|t| t.index_count > 0) {
            pass.set_vertex_buffer(0, t.positions.slice(..));
            pass.set_vertex_buffer(1, t.normals.slice(..));
            pass.set_vertex_buffer(2, t.colors.slice(..));
            pass.set_vertex_buffer(3, t.extra.slice(..));
            pass.set_index_buffer(t.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..t.index_count, 0, 0..1);
        }
        if let Some(c) = scene.cloth.filter(|_| !ghost) {
            match c.style.load(std::sync::atomic::Ordering::Relaxed) {
                1 if c.edge_index_count > 0 => {
                    pass.set_pipeline(&self.line_pipe);
                    pass.set_vertex_buffer(0, c.positions.slice(..));
                    pass.set_vertex_buffer(1, c.overlay_colors.slice(..));
                    pass.set_index_buffer(c.edges.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..c.edge_index_count, 0, 0..1);
                }
                2 if c.count > 0 => {
                    pass.set_pipeline(&self.point_pipe);
                    pass.set_vertex_buffer(0, c.positions.slice(..));
                    pass.set_vertex_buffer(1, c.overlay_colors.slice(..));
                    pass.draw(0..6, 0..c.count);
                }
                _ => {}
            }
        }
        if let Some(c) = scene.cloth.filter(|_| ghost)
            && c.index_count > 0
        {
            pass.set_pipeline(&self.ghost_pipe);
            pass.set_vertex_buffer(0, c.positions.slice(..));
            pass.set_vertex_buffer(1, c.normals.slice(..));
            pass.set_vertex_buffer(2, c.colors.slice(..));
            pass.set_vertex_buffer(3, c.colors.slice(..));
            pass.set_index_buffer(c.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..c.index_count, 0, 0..1);
        }
    }

    /// Zeichnet ohne Fenster und liefert das Bild (RGBA, sRGB).
    pub fn capture(
        &self,
        ctx: &GpuContext,
        size: [u32; 2],
        cam: &OrbitCamera,
        scene: &Scene,
    ) -> image::RgbaImage {
        self.capture_with(ctx, size, cam, scene, RenderOptions::default())
    }

    /// Wie [`Renderer::capture`], mit Optionen (durchsichtiger Hintergrund).
    pub fn capture_with(
        &self,
        ctx: &GpuContext,
        size: [u32; 2],
        cam: &OrbitCamera,
        scene: &Scene,
        opts: RenderOptions,
    ) -> image::RgbaImage {
        let vp = Viewport::new(&ctx.device, size);
        let mut enc = ctx.device.create_command_encoder(&Default::default());
        self.render_with(&ctx.queue, &mut enc, &vp, cam, scene, opts);
        let bpr = (size[0] * 4).next_multiple_of(256);
        let buf = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Bild"),
            size: (bpr * size[1]) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &vp.color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr),
                    rows_per_image: Some(size[1]),
                },
            },
            wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
        );
        ctx.queue.submit([enc.finish()]);
        let slice = buf.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.expect("Bild lesen"));
        let _ = ctx.device.poll(wgpu::PollType::wait_indefinitely());
        let data = slice.get_mapped_range().expect("abgebildet");
        let mut img = image::RgbaImage::new(size[0], size[1]);
        for y in 0..size[1] {
            let row = &data[(y * bpr) as usize..(y * bpr + size[0] * 4) as usize];
            img.as_mut()[(y * size[0] * 4) as usize..((y + 1) * size[0] * 4) as usize]
                .copy_from_slice(row);
        }
        img
    }
}
