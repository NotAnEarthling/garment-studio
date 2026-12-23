//! XPBD-Solver auf der GPU über wgpu. Je Teilschritt: Vorhersage, je Farbe ein
//! Dispatch für die Bedingungen (Gauss-Seidel ohne atomare Operationen), dann
//! Kollision und Geschwindigkeit. Die Parameter je Dispatch stehen in einem
//! Uniform-Puffer mit dynamischen Offsets, so passt ein ganzes Bild in einen
//! Befehlspuffer. Der Positionspuffer ist zugleich Vertex-Puffer: die
//! Darstellung liest ihn direkt, ohne Umweg über den Hauptspeicher.

use crate::selfcol::{MARGIN, SLOTS, self_active};
use crate::setup::{SimSetup, gravity_scale, seam_scale, settle_damping, weld_strength};
use crate::{MAX_SPEED, REVERSAL_KEEP, REVERSAL_SPEED, Solver};
use glam::Vec3;
use gs_avatar::{Sdf, SdfGrid};
use wgpu::util::DeviceExt;

const WG: u32 = 64;

/// GPU-Gerät, das Simulation und Darstellung gemeinsam benutzen.
#[derive(Clone)]
pub struct GpuContext {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// Name und Schnittstelle des Adapters, z. B. „NVIDIA GeForce RTX 4070 (Dx12)“
    pub adapter_name: String,
}

impl GpuContext {
    /// Öffnet ein eigenes Gerät ohne Fenster (Tests, Bildausgabe).
    pub fn new_headless() -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|e| format!("Keine GPU gefunden: {e}"))?;
        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Garment Studio"),
            required_limits: Self::required_limits(&adapter),
            ..Default::default()
        }))
        .map_err(|e| format!("GPU-Gerät lässt sich nicht öffnen: {e}"))?;
        Ok(Self {
            device,
            queue,
            adapter_name: format!("{} ({:?})", info.name, info.backend),
        })
    }

    /// Grenzen, die Simulation und Darstellung brauchen (acht Speicherpuffer je Shader).
    pub fn required_limits(adapter: &wgpu::Adapter) -> wgpu::Limits {
        let a = adapter.limits();
        wgpu::Limits {
            max_storage_buffers_per_shader_stage: 8,
            max_storage_buffer_binding_size: a.max_storage_buffer_binding_size.min(1 << 30),
            max_buffer_size: a.max_buffer_size.min(1 << 30),
            ..wgpu::Limits::default()
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    count: u32,
    max_speed: f32,
    cell: f32,
    weld_groups: u32,
    origin: [f32; 3],
    _pad1: f32,
    dims: [u32; 3],
    /// Anfang der Bezugslagen für die Körperreibung in den Nahtgruppen (u32-Index)
    weld_ref: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Step {
    dt: f32,
    gravity: f32,
    damping: f32,
    seam_scale: f32,
    color_start: u32,
    color_count: u32,
    friction: f32,
    weld: f32,
    /// Luftgeschwindigkeit (m/s) und Böigkeit
    wind: [f32; 4],
    /// simulierte Zeit (für die Böen), Wind an (1) oder aus (0)
    time: f32,
    wind_on: f32,
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SelfGlobals {
    count: u32,
    tris: u32,
    mask: u32,
    /// 0 = alle Paare, 1 = nur verschiedene Lagen (beim Nähen), 2 = alle Paare und
    /// verschiedene Lagen auch Naht gegen Naht (Nähte verschweißt)
    layers_only: u32,
    cell: f32,
    skip2: f32,
    margin: f32,
    _pad1: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Kernel {
    Predict,
    Solve,
    Weld,
    Finish,
    Bend,
    Membrane,
    SelfClear,
    SelfInsert,
    SelfCollide,
    SelfApply,
}

impl Kernel {
    fn is_self(self) -> bool {
        matches!(
            self,
            Kernel::SelfClear | Kernel::SelfInsert | Kernel::SelfCollide | Kernel::SelfApply
        )
    }
}

pub struct GpuSolver {
    ctx: GpuContext,
    setup: SimSetup,
    particles: wgpu::Buffer,
    staging: wgpu::Buffer,
    step_buf: wgpu::Buffer,
    vel: wgpu::Buffer,
    sdf_buf: wgpu::Buffer,
    grid: SdfGrid,
    pipes: [wgpu::ComputePipeline; 10],
    main_group: wgpu::BindGroup,
    self_group: wgpu::BindGroup,
    /// dieselbe Selbstkollision, nur zwischen verschiedenen Lagen (während des Nähens)
    self_group_layers: wgpu::BindGroup,
    /// alle Paare, verschiedene Lagen auch an den (verschweißten) Nähten
    self_group_closed: wgpu::BindGroup,
    layered: bool,
    step_group: wgpu::BindGroup,
    slot_size: u64,
    step_data: Vec<u8>,
    grabbed: Option<(usize, f32)>,
    pending_grab: Option<(usize, Vec3)>,
    time: f32,
    /// Beruhigung nach dem Nähen möglich; endet, sobald die Figur wechselt
    settling: bool,
    _keep: Vec<wgpu::Buffer>,
    wind: crate::Wind,
    /// Scharniere und Membrandreiecke (die Membran trägt den Merker „gerissen“)
    elements: wgpu::Buffer,
    tear_staging: wgpu::Buffer,
    tears: bool,
}

impl GpuSolver {
    pub fn new(ctx: &GpuContext, setup: SimSetup, sdf: &Sdf) -> Result<Self, String> {
        let d = &ctx.device;
        let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
        let n = setup.count;
        let storage = wgpu::BufferUsages::STORAGE;
        let init = |label: &str, data: &[u8], usage: wgpu::BufferUsages| {
            let mut bytes = data.to_vec();
            bytes.resize(bytes.len().max(16).next_multiple_of(4), 0);
            d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: &bytes,
                usage,
            })
        };
        let particles = init(
            "Stoffpunkte",
            bytemuck::cast_slice(&setup.particles),
            storage
                | wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
        );
        let prev = init("Vorige Lage", &vec![0u8; n * 16], storage);
        let vel = init(
            "Geschwindigkeit",
            &vec![0u8; n * 16],
            storage | wgpu::BufferUsages::COPY_DST,
        );
        let contact = init("Kontakt", bytemuck::cast_slice(&setup.contact), storage);
        // Paare und Parameter in einem Puffer (je 32 Byte), Scharniere und Membrandreiecke
        // in einem (je 64 Byte), damit acht Speicherpuffer je Shader reichen.
        let cons_data: Vec<u32> = setup
            .pairs
            .iter()
            .zip(&setup.params)
            .flat_map(|(ij, p)| {
                [ij[0], ij[1], 0, 0]
                    .into_iter()
                    .chain(p.iter().map(|v| v.to_bits()))
            })
            .collect();
        let pairs = init("Bedingungen", bytemuck::cast_slice(&cons_data), storage);
        let bits = |v: &[f32; 4]| v.map(f32::to_bits);
        // Reißen: je Scharnier die Elemente seiner beiden Membrandreiecke (die den Merker
        // „gerissen“ tragen); u32::MAX = kann nicht reißen
        let tears = setup.membrane_limits.iter().any(|l| l[2] > 0.0);
        let mut elem_of_tri = vec![u32::MAX; setup.triangles.len()];
        if tears {
            for (k, m) in setup.membranes.iter().enumerate() {
                if let Some(e) = elem_of_tri.get_mut(m[3] as usize) {
                    *e = (setup.hinges.len() + k) as u32;
                }
            }
        }
        let hinge_elems = |k: usize| -> [u32; 4] {
            match setup.hinge_tris.get(k) {
                Some(t) if tears => [
                    elem_of_tri.get(t[0] as usize).copied().unwrap_or(u32::MAX),
                    elem_of_tri.get(t[1] as usize).copied().unwrap_or(u32::MAX),
                    0,
                    0,
                ],
                _ => [u32::MAX, u32::MAX, 0, 0],
            }
        };
        let hinge_data: Vec<u32> = (0..setup.hinges.len())
            .flat_map(|k| {
                [
                    setup.hinges[k],
                    bits(&setup.hinge_k[k]),
                    bits(&setup.hinge_params[k]),
                    hinge_elems(k),
                ]
                .into_iter()
                .flatten()
            })
            .chain((0..setup.membranes.len()).flat_map(|k| {
                [
                    setup.membranes[k],
                    bits(&setup.membrane_inv[k]),
                    bits(&setup.membrane_params[k]),
                    bits(&setup.membrane_limits[k]),
                ]
                .into_iter()
                .flatten()
            }))
            .collect();
        let params = init(
            "Scharniere",
            bytemuck::cast_slice(&hinge_data),
            storage | wgpu::BufferUsages::COPY_SRC,
        );
        let tear_staging = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Rücklesen Reißen"),
            size: if tears {
                (setup.membranes.len() as u64 * 64).max(64)
            } else {
                64
            },
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sdf_buf = init(
            "Abstandsfeld",
            bytemuck::cast_slice(&sdf.data),
            storage | wgpu::BufferUsages::COPY_DST,
        );
        let groups = setup.weld_offsets.len() as u32 - 1;
        // Nahtgruppen: zuerst (Gruppen + 1) Offsets ab Pufferanfang, dann die Mitglieder.
        let mut weld: Vec<u32> = setup.weld_offsets.iter().map(|o| o + groups + 1).collect();
        weld.extend(&setup.weld_members);
        // danach je Punkt vier Werte: Bezugslage der Gruppe für die Reibung, Merker
        let weld_ref = weld.len() as u32;
        weld.resize(weld.len() + 4 * n, 0);
        let weld_buf = init("Nahtgruppen", bytemuck::cast_slice(&weld), storage);
        let globals = Globals {
            count: n as u32,
            max_speed: MAX_SPEED,
            cell: sdf.cell,
            weld_groups: groups,
            origin: sdf.origin,
            _pad1: 0.0,
            dims: sdf.dims,
            weld_ref,
        };
        let globals_buf = init(
            "Globals",
            bytemuck::bytes_of(&globals),
            wgpu::BufferUsages::UNIFORM,
        );

        let align = d
            .limits()
            .min_uniform_buffer_offset_alignment
            .max(std::mem::size_of::<Step>() as u32) as u64;
        let slots = Self::slots_per_frame(&setup) as u64;
        let step_buf = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Schrittparameter"),
            size: slots * align,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let staging = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Rücklesen"),
            size: (n as u64 * 16).max(16),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("xpbd.wgsl"),
            // Konstante aus lib.rs einsetzen, damit CPU und GPU gleich bremsen
            source: wgpu::ShaderSource::Wgsl(
                include_str!("xpbd.wgsl")
                    // zeilenweise, weil Windows-Checkouts CRLF haben können
                    .replace(
                        "const REVERSAL_KEEP: f32 = 0.2;",
                        &format!("const REVERSAL_KEEP: f32 = {REVERSAL_KEEP:?};"),
                    )
                    .replace(
                        "const REVERSAL_SPEED: f32 = 0.1;",
                        &format!("const REVERSAL_SPEED: f32 = {REVERSAL_SPEED:?};"),
                    )
                    .into(),
            ),
        });
        let entry =
            |binding: u32, ty: wgpu::BufferBindingType, dynamic: bool| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty,
                    has_dynamic_offset: dynamic,
                    min_binding_size: None,
                },
                count: None,
            };
        let rw = wgpu::BufferBindingType::Storage { read_only: false };
        let ro = wgpu::BufferBindingType::Storage { read_only: true };
        let main_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("XPBD Hauptgruppe"),
            entries: &[
                entry(0, wgpu::BufferBindingType::Uniform, false),
                entry(1, rw, false),
                entry(2, rw, false),
                entry(3, rw, false),
                entry(4, ro, false),
                entry(5, ro, false),
                // Scharniere und Membran: Membrandreiecke merken sich, ob sie gerissen sind
                entry(6, rw, false),
                entry(7, ro, false),
                entry(8, rw, false),
            ],
        });
        let step_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("XPBD Schritt"),
            entries: &[entry(0, wgpu::BufferBindingType::Uniform, true)],
        });
        let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("XPBD"),
            bind_group_layouts: &[Some(&main_layout), Some(&step_layout)],
            immediate_size: 0,
        });
        let pipe = |entry_point: &str| {
            d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry_point),
                layout: Some(&layout),
                module: &module,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        // Selbstkollision: eigenes Modul und eigene Gruppe (acht Speicherpuffer)
        let sc = &setup.self_col;
        let tri_data: Vec<[u32; 4]> = setup
            .triangles
            .iter()
            .map(|t| [t[0], t[1], t[2], 0])
            .collect();
        let sc_tris = init("Dreiecke", bytemuck::cast_slice(&tri_data), storage);
        let sc_info = init("Ruhelage", bytemuck::cast_slice(&sc.info), storage);
        let sc_count = init("Zellbelegung", &vec![0u8; sc.table as usize * 4], storage);
        let sc_slots = init(
            "Zellplätze",
            &vec![0u8; sc.table as usize * SLOTS * 4],
            storage,
        );
        let sc_out = init("Selbstkollision Ergebnis", &vec![0u8; n * 16], storage);
        let self_globals = |layers_only: u32| SelfGlobals {
            count: n as u32,
            tris: setup.triangles.len() as u32,
            mask: sc.table.saturating_sub(1),
            layers_only,
            cell: sc.cell.max(1e-3),
            skip2: sc.skip2,
            margin: MARGIN,
            _pad1: 0.0,
        };
        let sc_globals = init(
            "SelfGlobals",
            bytemuck::bytes_of(&self_globals(0)),
            wgpu::BufferUsages::UNIFORM,
        );
        let sc_globals_layers = init(
            "SelfGlobals Lagen",
            bytemuck::bytes_of(&self_globals(1)),
            wgpu::BufferUsages::UNIFORM,
        );
        let sc_globals_closed = init(
            "SelfGlobals Nähte zu",
            bytemuck::bytes_of(&self_globals(2)),
            wgpu::BufferUsages::UNIFORM,
        );
        let self_module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("selfcol.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("selfcol.wgsl").into()),
        });
        let self_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Selbstkollision"),
            entries: &[
                entry(0, wgpu::BufferBindingType::Uniform, false),
                entry(1, rw, false),
                entry(2, rw, false),
                entry(3, ro, false),
                entry(4, ro, false),
                entry(5, ro, false),
                entry(6, rw, false),
                entry(7, rw, false),
                entry(8, rw, false),
            ],
        });
        let self_pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Selbstkollision"),
            bind_group_layouts: &[Some(&self_layout)],
            immediate_size: 0,
        });
        let self_pipe = |entry_point: &str| {
            d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry_point),
                layout: Some(&self_pl),
                module: &self_module,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let pipes = [
            pipe("predict"),
            pipe("solve"),
            pipe("weld"),
            pipe("finish"),
            pipe("bend"),
            pipe("membrane"),
            self_pipe("sc_clear"),
            self_pipe("sc_insert"),
            self_pipe("sc_collide"),
            self_pipe("sc_apply"),
        ];
        let self_buffers = [
            &sc_globals,
            &particles,
            &prev,
            &sc_tris,
            &sc_info,
            &contact,
            &sc_count,
            &sc_slots,
            &sc_out,
        ];
        let self_entries: Vec<wgpu::BindGroupEntry> = self_buffers
            .iter()
            .enumerate()
            .map(|(i, b)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: b.as_entire_binding(),
            })
            .collect();
        let self_group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Selbstkollision"),
            layout: &self_layout,
            entries: &self_entries,
        });
        let layered = crate::selfcol::has_layers(&setup);
        let mut layer_entries = self_entries.clone();
        layer_entries[0].resource = sc_globals_layers.as_entire_binding();
        let self_group_layers = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Selbstkollision Lagen"),
            layout: &self_layout,
            entries: &layer_entries,
        });
        let mut closed_entries = self_entries.clone();
        closed_entries[0].resource = sc_globals_closed.as_entire_binding();
        let self_group_closed = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Selbstkollision Nähte zu"),
            layout: &self_layout,
            entries: &closed_entries,
        });
        let buffers = [
            &globals_buf,
            &particles,
            &prev,
            &vel,
            &contact,
            &pairs,
            &params,
            &sdf_buf,
            &weld_buf,
        ];
        let entries: Vec<wgpu::BindGroupEntry> = buffers
            .iter()
            .enumerate()
            .map(|(i, b)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: b.as_entire_binding(),
            })
            .collect();
        let main_group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("XPBD Hauptgruppe"),
            layout: &main_layout,
            entries: &entries,
        });
        let step_group = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("XPBD Schritt"),
            layout: &step_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &step_buf,
                    offset: 0,
                    size: wgpu::BufferSize::new(std::mem::size_of::<Step>() as u64),
                }),
            }],
        });
        if let Some(err) = pollster::block_on(scope.pop()) {
            return Err(format!("GPU-Einrichtung fehlgeschlagen: {err}"));
        }
        Ok(Self {
            ctx: ctx.clone(),
            step_data: vec![0; (slots * align) as usize],
            setup,
            particles,
            staging,
            step_buf,
            grid: sdf.grid(),
            pipes,
            main_group,
            self_group,
            self_group_layers,
            self_group_closed,
            layered,
            step_group,
            slot_size: align,
            grabbed: None,
            pending_grab: None,
            time: 0.0,
            wind: Default::default(),
            settling: true,
            vel,
            sdf_buf,
            elements: params.clone(),
            tear_staging,
            tears,
            _keep: vec![
                prev,
                contact,
                pairs,
                params,
                weld_buf,
                globals_buf,
                sc_tris,
                sc_info,
                sc_count,
                sc_slots,
                sc_out,
                sc_globals,
                sc_globals_layers,
                sc_globals_closed,
            ],
        })
    }

    fn slots_per_frame(setup: &SimSetup) -> usize {
        setup.settings.substeps.max(1) as usize * (setup.colors() + 3)
    }

    /// Positionspuffer (x, y, z, inverse Masse je Punkt, 16 Byte), als Vertex-Puffer nutzbar.
    pub fn particles_buffer(&self) -> &wgpu::Buffer {
        &self.particles
    }

    pub fn setup(&self) -> &SimSetup {
        &self.setup
    }

    pub fn context(&self) -> &GpuContext {
        &self.ctx
    }

    /// Kodiert ein Bild (alle Teilschritte) in `enc`. Die Parameter werden vorher in die Warteschlange geschrieben.
    fn encode_frame(&mut self, enc: &mut wgpu::CommandEncoder, frame_dt: f32) {
        if let Some((i, t)) = self.pending_grab {
            self.ctx.queue.write_buffer(
                &self.particles,
                i as u64 * 16,
                bytemuck::cast_slice(&[t.x, t.y, t.z, 0.0]),
            );
        }
        let s = &self.setup.settings;
        let n = s.substeps.max(1);
        let dt = frame_dt / n as f32;
        let (gravity, sew_time, damping) = (s.gravity as f32, s.sew_time as f32, s.damping as f32);
        let count = self.setup.count as u32;
        let weld_groups = self.setup.weld_offsets.len() as u32 - 1;
        let mut plan: Vec<(Kernel, u32, u32)> = Vec::new();
        let mut slot = 0u32;
        let (step_data, slot_size) = (&mut self.step_data, self.slot_size as usize);
        let mut put = |p: Step| {
            let o = slot as usize * slot_size;
            step_data[o..o + std::mem::size_of::<Step>()].copy_from_slice(bytemuck::bytes_of(&p));
            slot += 1;
            slot - 1
        };
        let mut t = self.time;
        for _ in 0..n {
            let sew = seam_scale(t, sew_time);
            let base = Step {
                dt,
                gravity: gravity * gravity_scale(sew),
                damping: damping + settle_damping(t, sew_time, weld_groups > 0 && self.settling),
                seam_scale: sew,
                friction: 1.0,
                wind: {
                    let k = gravity_scale(sew);
                    let w = self.wind.velocity;
                    [w[0] * k, w[1] * k, w[2] * k, self.wind.gust]
                },
                time: t,
                wind_on: if self.wind.is_calm() { 0.0 } else { 1.0 },
                ..Default::default()
            };
            plan.push((Kernel::Predict, put(base), count.div_ceil(WG)));
            let membrane_base = self.setup.hinges.len() as u32;
            for c in self.setup.membrane_color_offsets.windows(2) {
                let cnt = c[1] - c[0];
                plan.push((
                    Kernel::Membrane,
                    put(Step {
                        color_start: membrane_base + c[0],
                        color_count: cnt,
                        ..base
                    }),
                    cnt.div_ceil(WG),
                ));
            }
            for c in self.setup.color_offsets.windows(2) {
                let cnt = c[1] - c[0];
                plan.push((
                    Kernel::Solve,
                    put(Step {
                        color_start: c[0],
                        color_count: cnt,
                        ..base
                    }),
                    cnt.div_ceil(WG),
                ));
            }
            for c in self.setup.hinge_color_offsets.windows(2) {
                let cnt = c[1] - c[0];
                plan.push((
                    Kernel::Bend,
                    put(Step {
                        color_start: c[0],
                        color_count: cnt,
                        ..base
                    }),
                    cnt.div_ceil(WG),
                ));
            }
            let beta = weld_strength(t, sew_time);
            if beta > 0.0 {
                plan.push((
                    Kernel::Weld,
                    put(Step { weld: beta, ..base }),
                    weld_groups.div_ceil(WG),
                ));
            }
            let full = self_active(sew);
            if self.setup.self_col.cell > 0.0 && (full || self.layered) {
                // bei den Selbstkollisions-Kernen wählt `slot` die Gruppe: 1 = nur Lagen,
                // 2 = Lagen auch an verschweißten Nähten
                let g = if !full {
                    1
                } else if beta >= 1.0 {
                    2
                } else {
                    0
                };
                let table = self.setup.self_col.table;
                let tris = self.setup.triangles.len() as u32;
                plan.push((Kernel::SelfClear, g, table.div_ceil(WG)));
                plan.push((Kernel::SelfInsert, g, tris.div_ceil(WG)));
                plan.push((Kernel::SelfCollide, g, count.div_ceil(WG)));
                plan.push((Kernel::SelfApply, g, count.div_ceil(WG)));
            }
            plan.push((
                Kernel::Finish,
                put(Step {
                    friction: 1.0 - sew,
                    // im Abschluss-Kern: ab 1 wirkt die Umkehrbremse
                    weld: beta,
                    ..base
                }),
                count.div_ceil(WG),
            ));
            t += dt;
        }
        self.ctx.queue.write_buffer(
            &self.step_buf,
            0,
            &self.step_data[..slot as usize * slot_size],
        );
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("XPBD"),
            timestamp_writes: None,
        });
        for (kernel, slot, groups) in plan {
            if groups == 0 {
                continue;
            }
            pass.set_pipeline(&self.pipes[kernel as usize]);
            if kernel.is_self() {
                let group = match slot {
                    1 => &self.self_group_layers,
                    2 => &self.self_group_closed,
                    _ => &self.self_group,
                };
                pass.set_bind_group(0, group, &[]);
            } else {
                pass.set_bind_group(0, &self.main_group, &[]);
                pass.set_bind_group(1, &self.step_group, &[slot * self.slot_size as u32]);
            }
            pass.dispatch_workgroups(groups, 1, 1);
        }
        drop(pass);
        self.time = t;
    }

    /// Wartet, bis die GPU alle Aufträge abgearbeitet hat.
    pub fn wait(&self) {
        let _ = self.ctx.device.poll(wgpu::PollType::wait_indefinitely());
    }
}

impl Solver for GpuSolver {
    fn kind(&self) -> &'static str {
        "GPU"
    }
    fn count(&self) -> usize {
        self.setup.count
    }
    fn time(&self) -> f32 {
        self.time
    }
    fn step(&mut self, frames: usize, frame_dt: f32) {
        for _ in 0..frames {
            let mut enc = self
                .ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("XPBD-Bild"),
                });
            self.encode_frame(&mut enc, frame_dt);
            self.ctx.queue.submit([enc.finish()]);
        }
    }
    fn positions(&mut self) -> Vec<[f32; 4]> {
        let n = self.setup.count as u64 * 16;
        let mut enc = self.ctx.device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(&self.particles, 0, &self.staging, 0, n);
        self.ctx.queue.submit([enc.finish()]);
        let slice = self.staging.slice(..n);
        slice.map_async(wgpu::MapMode::Read, |r| {
            r.expect("Rücklesen fehlgeschlagen")
        });
        self.wait();
        let view = slice.get_mapped_range().expect("Puffer ist abgebildet");
        let out = bytemuck::cast_slice::<u8, [f32; 4]>(&view[..]).to_vec();
        drop(view);
        self.staging.unmap();
        out
    }
    fn torn(&mut self) -> Vec<bool> {
        if !self.tears || self.setup.membranes.is_empty() {
            return Vec::new();
        }
        let n = self.setup.membranes.len() as u64 * 64;
        let start = self.setup.hinges.len() as u64 * 64;
        let mut enc = self.ctx.device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(&self.elements, start, &self.tear_staging, 0, n);
        self.ctx.queue.submit([enc.finish()]);
        let slice = self.tear_staging.slice(..n);
        slice.map_async(wgpu::MapMode::Read, |r| {
            r.expect("Rücklesen fehlgeschlagen")
        });
        self.wait();
        let view = slice.get_mapped_range().expect("Puffer ist abgebildet");
        let words = bytemuck::cast_slice::<u8, u32>(&view[..]);
        let mut out = vec![false; self.setup.triangles.len()];
        for (k, m) in self.setup.membranes.iter().enumerate() {
            // 16 Wörter je Element, Merker im letzten (lim.w)
            if f32::from_bits(words[k * 16 + 15]) > 0.5
                && let Some(t) = out.get_mut(m[3] as usize)
            {
                *t = true;
            }
        }
        drop(view);
        self.tear_staging.unmap();
        out
    }
    fn grab(&mut self, index: usize, target: Option<Vec3>) {
        if let Some((i, w)) = self.grabbed
            && (target.is_none() || i != index)
        {
            self.ctx.queue.write_buffer(
                &self.particles,
                i as u64 * 16 + 12,
                bytemuck::bytes_of(&w),
            );
            self.grabbed = None;
        }
        self.pending_grab = None;
        if let Some(t) = target
            && index < self.setup.count
        {
            if self.grabbed.is_none() {
                self.grabbed = Some((index, self.setup.particles[index][3]));
            }
            self.pending_grab = Some((index, t));
        }
    }
    fn set_positions(&mut self, x: &[[f32; 4]]) {
        let n = self.setup.count.min(x.len());
        let mut data: Vec<[f32; 4]> = (0..n)
            .map(|i| [x[i][0], x[i][1], x[i][2], self.setup.particles[i][3]])
            .collect();
        if let Some((i, _)) = self.grabbed
            && i < n
        {
            data[i][3] = 0.0;
        }
        let q = &self.ctx.queue;
        q.write_buffer(&self.particles, 0, bytemuck::cast_slice(&data));
        q.write_buffer(&self.vel, 0, &vec![0u8; n * 16]);
    }
    fn set_body(&mut self, sdf: &Sdf) -> bool {
        if sdf.grid() != self.grid || sdf.data.len() * 4 > self.sdf_buf.size() as usize {
            return false;
        }
        // Folgt der Stoff einer neuen Figur, darf ihn die Beruhigung nicht ausbremsen.
        self.settling = false;
        self.ctx
            .queue
            .write_buffer(&self.sdf_buf, 0, bytemuck::cast_slice(&sdf.data));
        true
    }
    fn set_time(&mut self, t: f32) {
        self.time = t;
    }
    fn set_wind(&mut self, wind: crate::Wind) {
        self.wind = wind;
    }
    fn set_fixed(&mut self, index: usize, at: Option<Vec3>) {
        if index >= self.setup.count {
            return;
        }
        let w = match at {
            Some(_) => 0.0,
            None => self.setup.free_inv_mass[index],
        };
        self.setup.particles[index][3] = w;
        // Ein gegriffener Punkt bekommt die neue Masse erst beim Loslassen.
        if let Some((i, base)) = &mut self.grabbed
            && *i == index
        {
            *base = w;
            if let Some(p) = at {
                self.pending_grab = Some((index, p));
            }
            return;
        }
        match at {
            Some(p) => self.ctx.queue.write_buffer(
                &self.particles,
                index as u64 * 16,
                bytemuck::cast_slice(&[p.x, p.y, p.z, 0.0]),
            ),
            None => self.ctx.queue.write_buffer(
                &self.particles,
                index as u64 * 16 + 12,
                bytemuck::bytes_of(&w),
            ),
        }
    }
}

#[cfg(test)]
mod shader_constants {
    #[test]
    fn umkehrbremse_steht_im_shader() {
        let src = include_str!("xpbd.wgsl");
        assert!(src.contains("const REVERSAL_KEEP: f32 = 0.2;"));
        assert!(src.contains("const REVERSAL_SPEED: f32 = 0.1;"));
    }
}
