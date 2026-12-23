// Darstellung: Figur, Stoff und Boden. Beleuchtung beidseitig, Rückseiten des Stoffs dunkler.

struct Camera {
  view_proj: mat4x4f,
  eye: vec4f,
  light: vec4f,
  // Blick des Hauptlichts (orthografisch) für die Schattenkarte
  light_vp: mat4x4f,
};

@group(0) @binding(0) var<uniform> cam: Camera;
@group(0) @binding(1) var shadow_tex: texture_depth_2d;
@group(0) @binding(2) var shadow_samp: sampler_comparison;

// Schattenkarte: nur Tiefe aus Sicht des Hauptlichts
@vertex
fn vs_shadow(@location(0) pos: vec4f) -> @builtin(position) vec4f {
  return cam.light_vp * vec4f(pos.xyz, 1.0);
}

// Anteil des Hauptlichts, der den Punkt erreicht (1 = voll beleuchtet). Weich gefiltert
// über 5×5 Proben, damit Schattenkanten wie unter einem großen Fenster auslaufen.
fn shadow_soft(world: vec3f, n: vec3f, spread: f32) -> f32 {
  let l = normalize(cam.light.xyz);
  // kleiner Versatz entlang der Normalen gegen Selbstschatten auf dem Stoff
  let p = cam.light_vp * vec4f(world + n * 0.004 + l * 0.002, 1.0);
  let ndc = p.xyz / p.w;
  let uv = vec2f(ndc.x * 0.5 + 0.5, -ndc.y * 0.5 + 0.5);
  if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) || ndc.z > 1.0) { return 1.0; }
  let texel = 1.0 / vec2f(textureDimensions(shadow_tex));
  var sum = 0.0;
  for (var y = -2; y <= 2; y = y + 1) {
    for (var x = -2; x <= 2; x = x + 1) {
      sum = sum + textureSampleCompareLevel(shadow_tex, shadow_samp, uv + vec2f(f32(x), f32(y)) * texel * spread, ndc.z);
    }
  }
  return sum / 25.0;
}

fn shadow_at(world: vec3f, n: vec3f) -> f32 {
  return shadow_soft(world, n, 1.5);
}

struct VsIn {
  @location(0) pos: vec4f,
  @location(1) nrm: vec4f,
  @location(2) col: vec4f,
  @location(3) extra: vec4f,
};

struct VsOut {
  @builtin(position) clip: vec4f,
  @location(0) world: vec3f,
  @location(1) nrm: vec3f,
  @location(2) col: vec4f,
  // Abstand zum Rand der aufgemalten Unterwäsche (m, positiv = bedeckt)
  @location(3) cover: f32,
  // Zubehör: 1 = Metall
  @location(4) mat: f32,
};

@vertex
fn vs_mesh(v: VsIn) -> VsOut {
  var o: VsOut;
  o.clip = cam.view_proj * vec4f(v.pos.xyz, 1.0);
  o.world = v.pos.xyz;
  o.nrm = v.nrm.xyz;
  o.col = v.col;
  o.cover = (v.extra.x - 0.5) * 0.03;
  o.mat = v.extra.y;
  return o;
}

fn shade(base: vec3f, n_in: vec3f, world: vec3f, back: bool) -> vec3f {
  var n = normalize(n_in);
  let v = normalize(cam.eye.xyz - world);
  if (dot(n, v) < 0.0) { n = -n; }
  let l = normalize(cam.light.xyz);
  let ndl = dot(n, l);
  // Baumwolle streut Licht ein Stück um die Kante herum (weicher Übergang ins Dunkle)
  let key = clamp((ndl + 0.25) / 1.25, 0.0, 1.0) * shadow_at(world, n);
  let fill = clamp((dot(n, normalize(vec3f(-0.6, 0.3, 0.5))) + 0.3) / 1.3, 0.0, 1.0) * 0.22;
  let sky = 0.25 + 0.15 * n.y;
  let h = normalize(l + v);
  // matte Faser: breiter, schwacher Glanz
  let spec = pow(max(dot(n, h), 0.0), 10.0) * 0.025 * key;
  // Faserschimmer an flach gesehenen Stellen in der Stofffarbe
  let nv = max(dot(n, v), 0.0);
  let sheen = base * pow(1.0 - nv, 4.0) * 0.18 + vec3f(pow(1.0 - nv, 5.0) * 0.02);
  var c = base * (key * 0.88 + fill + sky) + vec3f(spec) + sheen;
  if (back) { c = c * 0.62; }
  return c;
}

// Haut: weich umlaufendes Licht mit farbabhängiger Streuung (Rot dringt tiefer ein als
// Grün und Blau), Umgebungsverdeckung aus den Punktdaten, matter Glanz mit Fresnel.
fn shade_skin(albedo: vec3f, n_in: vec3f, world: vec3f, ao: f32) -> vec3f {
  var n = normalize(n_in);
  let v = normalize(cam.eye.xyz - world);
  if (dot(n, v) < 0.0) { n = -n; }
  let l = normalize(cam.light.xyz);
  let wrap = vec3f(0.42, 0.2, 0.14);
  let ndl = dot(n, l);
  let key = clamp((vec3f(ndl) + wrap) / (vec3f(1.0) + wrap), vec3f(0.0), vec3f(1.0)) * shadow_at(world, n);
  // Streulicht am Schattenrand leicht rötlich
  let edge = clamp(1.0 - abs(ndl) * 2.5, 0.0, 1.0) * step(-0.1, ndl) * vec3f(0.035, 0.008, 0.0);
  let lf = normalize(vec3f(-0.6, 0.3, 0.5));
  let fill = clamp((vec3f(dot(n, lf)) + wrap) / (vec3f(1.0) + wrap), vec3f(0.0), vec3f(1.0)) * 0.22;
  let sky = mix(vec3f(0.26, 0.25, 0.24), vec3f(0.42, 0.43, 0.46), n.y * 0.5 + 0.5);
  let ambient = sky * (0.35 + 0.65 * ao);
  // Glanz: GGX mit Rauheit 0,5, Fresnel mit F0 0,028 (Haut)
  let h = normalize(l + v);
  let a = 0.25;
  let nh = max(dot(n, h), 0.0);
  let d = a * a / (3.14159 * pow(nh * nh * (a * a - 1.0) + 1.0, 2.0));
  let f = 0.028 + 0.972 * pow(1.0 - max(dot(h, v), 0.0), 5.0);
  let spec = d * f * max(ndl, 0.0) * 0.25;
  let rim = pow(1.0 - max(dot(n, v), 0.0), 4.0) * 0.06 * ao;
  let diffuse = albedo * (key * 0.95 * mix(0.55, 1.0, ao) + fill * ao + ambient) + albedo * edge;
  return diffuse + vec3f(spec * ao + rim);
}

// Auge: glatte, feuchte Oberfläche mit scharfem Glanzpunkt.
fn shade_eye(albedo: vec3f, n_in: vec3f, world: vec3f) -> vec3f {
  let n = normalize(n_in);
  let v = normalize(cam.eye.xyz - world);
  let l = normalize(cam.light.xyz);
  let h = normalize(l + v);
  let spec = pow(max(dot(n, h), 0.0), 180.0) * 0.9;
  let diff = max(dot(n, l), 0.0) * 0.55 + 0.35;
  return albedo * diff + vec3f(spec);
}

// Metall (Knöpfe, Reißverschluss): wenig Streulicht, heller Glanz, gespiegelter Himmel.
fn shade_metal(base: vec3f, n_in: vec3f, world: vec3f) -> vec3f {
  var n = normalize(n_in);
  let v = normalize(cam.eye.xyz - world);
  if (dot(n, v) < 0.0) { n = -n; }
  let l = normalize(cam.light.xyz);
  let h = normalize(l + v);
  let r = reflect(-v, n);
  let env = mix(vec3f(0.35, 0.34, 0.33), vec3f(0.95, 0.96, 1.0), clamp(r.y * 0.5 + 0.5, 0.0, 1.0));
  let spec = pow(max(dot(n, h), 0.0), 60.0) * 1.4;
  let f = 0.6 + 0.4 * pow(1.0 - max(dot(n, v), 0.0), 5.0);
  let diff = max(dot(n, l), 0.0) * 0.25 * shadow_at(world, n) + 0.12;
  return base * (diff + env * f * 0.7) + base * spec + vec3f(spec * 0.25);
}

@fragment
fn fs_mesh(i: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4f {
  // Alpha kennzeichnet das Material: 0 Puppe, 1…127 Haut (mit Verdeckung),
  // 128…254 Auge, 255 Stoff (Rückseiten dunkler).
  let code = u32(round(i.col.a * 255.0));
  // Farben kommen als sRGB-Werte; gerechnet wird linear, die Zieltextur wandelt zurück.
  let base = pow(i.col.rgb, vec3f(2.2));
  if (code >= 1u && code <= 127u) {
    let ao = f32(code - 1u) / 126.0;
    // scharfe, geglättete Kante je Pixel
    let aa = max(fwidth(i.cover), 1e-5);
    let cov = clamp(i.cover / aa + 0.5, 0.0, 1.0);
    let fabric = vec3f(0.105, 0.115, 0.15);
    let skin = shade_skin(base, i.nrm, i.world, ao);
    let cloth = shade(fabric, i.nrm, i.world, false) * mix(0.6, 1.0, ao);
    return vec4f(mix(skin, cloth, cov), 1.0);
  }
  if (code == 0u && i.mat > 0.5) {
    return vec4f(shade_metal(base, i.nrm, i.world), 1.0);
  }
  if (code >= 128u && code <= 254u) {
    return vec4f(shade_eye(base, i.nrm, i.world), 1.0);
  }
  return vec4f(shade(base, i.nrm, i.world, code == 255u && !front), 1.0);
}

// Schatten des bedruckten Stoffs: Lücken im Distressing lassen Licht durch.
struct ShadowPrintOut {
  @builtin(position) clip: vec4f,
  @location(0) uv: vec2f,
};

@vertex
fn vs_shadow_print(@location(0) pos: vec4f, @location(3) uv: vec2f) -> ShadowPrintOut {
  var o: ShadowPrintOut;
  o.clip = cam.light_vp * vec4f(pos.xyz, 1.0);
  o.uv = uv;
  return o;
}

@fragment
fn fs_shadow_print(i: ShadowPrintOut) {
  let a = textureSample(surf_tex, surf_samp, i.uv).a;
  if (a < 0.999 && a <= dither(i.clip.xy)) { discard; }
}

// Gleichmäßig verteilte Schwelle je Bildpunkt (0..1) für gestreute Transparenz.
fn dither(p: vec2f) -> f32 {
  return fract(sin(dot(floor(p), vec2f(12.9898, 78.233))) * 43758.5453);
}

// Bedruckter Stoff (schneller Entwurf): Farbe und Motive aus dem Atlas, Innenseite in
// der Teilfarbe. Leichter Stoffglanz am Rand, damit Jersey nicht wie Kunststoff wirkt.
@group(1) @binding(0) var surf_tex: texture_2d<f32>;
@group(1) @binding(1) var surf_samp: sampler;

struct PrintOut {
  @builtin(position) clip: vec4f,
  @location(0) world: vec3f,
  @location(1) nrm: vec3f,
  @location(2) col: vec4f,
  @location(3) uv: vec2f,
};

@vertex
fn vs_print(@location(0) pos: vec4f, @location(1) nrm: vec4f, @location(2) col: vec4f, @location(3) uv: vec2f) -> PrintOut {
  var o: PrintOut;
  o.clip = cam.view_proj * vec4f(pos.xyz, 1.0);
  o.world = pos.xyz;
  o.nrm = nrm.xyz;
  o.col = col;
  o.uv = uv;
  return o;
}

struct PrintFrag {
  @location(0) color: vec4f,
  @builtin(sample_mask) mask: u32,
};

@fragment
fn fs_print(i: PrintOut, @builtin(front_facing) front: bool) -> PrintFrag {
  // Textur ist sRGB: der Wert kommt schon linear an
  let s = textureSample(surf_tex, surf_samp, i.uv);
  // Distressing: Löcher und Lücken zwischen Fäden (Alpha < 1) decken nur einen Teil der
  // Abtastpunkte des Bildpunkts; die Schwelle streut je Bildpunkt, damit halb deckende
  // Fäden in der Ferne wie ein feiner Schleier wirken statt in Stufen
  var n = 4u;
  if (s.a < 0.999) {
    n = u32(clamp(floor(s.a * 4.0 + dither(i.clip.xy)), 0.0, 4.0));
  }
  if (n == 0u) { discard; }
  let inner = pow(i.col.rgb, vec3f(2.2));
  var base = s.rgb;
  if (!front) { base = inner; }
  var o: PrintFrag;
  o.color = vec4f(shade(base, i.nrm, i.world, !front), 1.0);
  o.mask = (1u << n) - 1u;
  return o;
}

// Durchscheinender Stoff: hell, an flach gesehenen Rändern dichter wie dünner Tüll.
@fragment
fn fs_ghost(i: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4f {
  let base = pow(i.col.rgb, vec3f(2.2));
  let n = normalize(i.nrm);
  let v = normalize(cam.eye.xyz - i.world);
  let edge = 1.0 - abs(dot(n, v));
  let c = shade(base, i.nrm, i.world, !front);
  return vec4f(c, 0.14 + 0.4 * edge * edge);
}

// Netzlinien und Punkte der Auswertungskarten: unbeleuchtet, leicht zur Kamera
// versetzt, damit sie nicht mit der Stofffläche flimmern.
struct OverlayOut {
  @builtin(position) clip: vec4f,
  @location(0) col: vec4f,
};

fn overlay_at(pos: vec4f, col: vec4f) -> OverlayOut {
  var o: OverlayOut;
  o.clip = cam.view_proj * vec4f(pos.xyz, 1.0);
  o.clip.z = o.clip.z - 0.0004 * o.clip.w;
  o.col = col;
  return o;
}

@vertex
fn vs_overlay(@location(0) pos: vec4f, @location(2) col: vec4f) -> OverlayOut {
  return overlay_at(pos, col);
}

@vertex
fn vs_point(@builtin(vertex_index) k: u32, @location(0) pos: vec4f, @location(2) col: vec4f) -> OverlayOut {
  var corner = array<vec2f, 6>(
    vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
    vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0)
  );
  var o = overlay_at(pos, col);
  let aspect = max(cam.light.w, 0.1);
  let size = 0.0045;
  o.clip = o.clip + vec4f(corner[k].x * size / aspect, corner[k].y * size, 0.0, 0.0) * o.clip.w;
  return o;
}

@fragment
fn fs_flat(i: OverlayOut) -> @location(0) vec4f {
  return vec4f(pow(i.col.rgb, vec3f(2.2)), 1.0);
}

// Boden: Quadrat bei y = 0 mit feinem Raster, nach außen ausgeblendet.
struct GroundOut {
  @builtin(position) clip: vec4f,
  @location(0) world: vec3f,
};

@vertex
fn vs_ground(@builtin(vertex_index) vi: u32) -> GroundOut {
  var corners = array<vec2f, 6>(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0));
  let c = corners[vi] * 60.0;
  var o: GroundOut;
  o.world = vec3f(c.x, 0.0, c.y);
  o.clip = cam.view_proj * vec4f(o.world, 1.0);
  return o;
}

@fragment
fn fs_ground(i: GroundOut) -> @location(0) vec4f {
  let g = abs(fract(i.world.xz * 4.0 + 0.5) - 0.5) / fwidth(i.world.xz * 4.0);
  let line = 1.0 - min(min(g.x, g.y), 1.0);
  let r = length(i.world.xz);
  let fade = clamp(1.0 - r / 2.6, 0.0, 1.0);
  let base = vec3f(0.80, 0.81, 0.83);
  let c = mix(base, vec3f(0.70, 0.71, 0.74), line * 0.6 * fade);
  // Schatten auf dem Boden: nicht ganz schwarz, der Himmel hellt weiter auf
  let sh = shadow_soft(i.world, vec3f(0.0, 1.0, 0.0), 5.0);
  let near = mix(vec3f(0.86, 0.87, 0.89), c, fade) * mix(0.72, 1.0, sh);
  // in der Ferne weich in den Hintergrund (Farbe wie beim Löschen), ohne sichtbare Bodenkante
  let far = clamp((r - 3.0) / 25.0, 0.0, 1.0);
  return vec4f(mix(near, vec3f(0.74, 0.76, 0.79), far), 1.0);
}

// Normalen des Stoffs aus den aktuellen Positionen: je Punkt Summe der Flächennormalen
// der angrenzenden Dreiecke (über Nähte hinweg, damit keine Kanten sichtbar sind).
struct NormalParams { count: u32, _a: u32, _b: u32, _c: u32 };
@group(0) @binding(0) var<uniform> np: NormalParams;
@group(0) @binding(1) var<storage, read> X: array<vec4f>;
@group(0) @binding(2) var<storage, read> tris: array<u32>;
@group(0) @binding(3) var<storage, read> adj_off: array<u32>;
@group(0) @binding(4) var<storage, read> adj: array<u32>;
@group(0) @binding(5) var<storage, read_write> N: array<vec4f>;

@compute @workgroup_size(64)
fn cs_normals(@builtin(global_invocation_id) id: vec3u) {
  let i = id.x;
  if (i >= np.count) { return; }
  var n = vec3f(0.0);
  for (var k = adj_off[i]; k < adj_off[i + 1u]; k++) {
    let t = adj[k] * 3u;
    let a = X[tris[t]].xyz;
    let b = X[tris[t + 1u]].xyz;
    let c = X[tris[t + 2u]].xyz;
    n += cross(b - a, c - a);
  }
  let l = length(n);
  if (l > 0.0) { n = n / l; } else { n = vec3f(0.0, 1.0, 0.0); }
  N[i] = vec4f(n, 0.0);
}
