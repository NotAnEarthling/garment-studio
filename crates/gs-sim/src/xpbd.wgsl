// XPBD-Stoffsimulation (Garment Studio). Gleiche Schritte wie cpu.rs.

struct Globals {
  count: u32,
  maxSpeed: f32,
  cell: f32,
  weldGroups: u32,
  origin: vec3f,
  _pad1: f32,
  dims: vec3u,
  _pad2: u32,
};

struct Step {
  dt: f32,
  gravity: f32,
  damping: f32,
  seamScale: f32,
  colorStart: u32,
  colorCount: u32,
  friction: f32,
  weld: f32,
};

@group(0) @binding(0) var<uniform> G: Globals;
@group(0) @binding(1) var<storage, read_write> X: array<vec4f>;
@group(0) @binding(2) var<storage, read_write> P: array<vec4f>;
@group(0) @binding(3) var<storage, read_write> V: array<vec4f>;
@group(0) @binding(4) var<storage, read> contact: array<vec4f>;
struct Con {
  ij: vec4u,   // Punkte i, j (z, w frei)
  prm: vec4f,  // Ruhelänge, Nachgiebigkeit, Art, Naht: Mindestlänge / sonst Raffung (Anteil, um den sie schrumpft)
};
struct Hinge {
  idx: vec4u,  // Kante x0-x1, Gegenpunkte x2, x3
  k: vec4f,    // Gewichte des Biegemodells
  prm: vec4f,  // Nachgiebigkeit, Knickschwelle, Restanteil, frei
};
@group(0) @binding(5) var<storage, read> cons: array<Con>;
@group(0) @binding(6) var<storage, read> hinges: array<Hinge>;
@group(0) @binding(7) var<storage, read> sdf: array<f32>;
// Nahtgruppen: zuerst (Gruppen + 1) Offsets, dann die Mitglieder; Offsets zählen ab Pufferanfang.
@group(0) @binding(8) var<storage, read> weldData: array<u32>;
@group(1) @binding(0) var<uniform> S: Step;

const KIND_SEAM: f32 = 2.0;

@compute @workgroup_size(64)
fn predict(@builtin(global_invocation_id) id: vec3u) {
  let i = id.x;
  if (i >= G.count) { return; }
  let p = X[i];
  P[i] = vec4f(p.xyz, 0.0);
  if (p.w == 0.0) { return; }
  var v = V[i].xyz;
  v.y = v.y - S.gravity * S.dt;
  X[i] = vec4f(p.xyz + v * S.dt, p.w);
}

@compute @workgroup_size(64)
fn solve(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= S.colorCount) { return; }
  let k = S.colorStart + id.x;
  let con = cons[k];
  let ij = con.ij;
  let a = X[ij.x];
  let b = X[ij.y];
  let wsum = a.w + b.w;
  if (wsum == 0.0) { return; }
  let d = a.xyz - b.xyz;
  let len = length(d);
  if (len < 1e-9) { return; }
  let prm = con.prm;
  var rest = prm.x;
  if (prm.z == KIND_SEAM) { rest = max(rest * S.seamScale, prm.w); }
  else { rest = rest * (1.0 - prm.w * min(2.0 * (1.0 - S.seamScale), 1.0)); }
  let alpha = prm.y / (S.dt * S.dt);
  let dl = -(len - rest) / (wsum + alpha) / len;
  X[ij.x] = vec4f(a.xyz + a.w * dl * d, a.w);
  X[ij.y] = vec4f(b.xyz - b.w * dl * d, b.w);
}

// Biegung: quadratisches Scharniermodell, C = Σ kᵢ·xᵢ (Vektor), eine Farbe je Aufruf.
@compute @workgroup_size(64)
fn bend(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= S.colorCount) { return; }
  let h = hinges[S.colorStart + id.x];
  let p0 = X[h.idx.x];
  let p1 = X[h.idx.y];
  let p2 = X[h.idx.z];
  let p3 = X[h.idx.w];
  let c = h.k.x * p0.xyz + h.k.y * p1.xyz + h.k.z * p2.xyz + h.k.w * p3.xyz;
  let wsum = p0.w * h.k.x * h.k.x + p1.w * h.k.y * h.k.y + p2.w * h.k.z * h.k.z + p3.w * h.k.w * h.k.w;
  if (wsum == 0.0) { return; }
  let t = clamp((length(c) - h.prm.y) / (0.5 * h.prm.y), 0.0, 1.0);
  let compliance = h.prm.x * (1.0 + t * (1.0 / h.prm.z - 1.0));
  let dl = -c / (wsum + compliance / (S.dt * S.dt));
  X[h.idx.x] = vec4f(p0.xyz + p0.w * h.k.x * dl, p0.w);
  X[h.idx.y] = vec4f(p1.xyz + p1.w * h.k.y * dl, p1.w);
  X[h.idx.z] = vec4f(p2.xyz + p2.w * h.k.z * dl, p2.w);
  X[h.idx.w] = vec4f(p3.xyz + p3.w * h.k.w * dl, p3.w);
}

// Verschweißt die Punkte einer Nahtgruppe (eine Gruppe je Thread, Gruppen sind disjunkt).
@compute @workgroup_size(64)
fn weld(@builtin(global_invocation_id) id: vec3u) {
  let g = id.x;
  if (g >= G.weldGroups || S.weld <= 0.0) { return; }
  let a = weldData[g];
  let b = weldData[g + 1u];
  var c = vec3f(0.0);
  var pinned = false;
  var pin = vec3f(0.0);
  for (var k = a; k < b; k++) {
    let p = X[weldData[k]];
    if (p.w == 0.0) { pinned = true; pin = p.xyz; }
    c += p.xyz;
  }
  c = c / f32(b - a);
  if (pinned) { c = pin; }
  for (var k = a; k < b; k++) {
    let i = weldData[k];
    let p = X[i];
    if (p.w == 0.0) { continue; }
    X[i] = vec4f(p.xyz + S.weld * (c - p.xyz), p.w);
  }
}

fn sdfAt(i: i32, j: i32, k: i32) -> f32 {
  return sdf[u32(i) + G.dims.x * (u32(j) + G.dims.y * u32(k))];
}

fn sdfValue(p: vec3f) -> f32 {
  let f = (p - G.origin) / G.cell;
  let n = vec3f(G.dims) - vec3f(1.0);
  if (any(f < vec3f(0.0)) || any(f >= n)) { return 1.0; }
  let c = floor(f);
  let u = f - c;
  let i = i32(c.x); let j = i32(c.y); let k = i32(c.z);
  let c00 = mix(sdfAt(i, j, k), sdfAt(i + 1, j, k), u.x);
  let c10 = mix(sdfAt(i, j + 1, k), sdfAt(i + 1, j + 1, k), u.x);
  let c01 = mix(sdfAt(i, j, k + 1), sdfAt(i + 1, j, k + 1), u.x);
  let c11 = mix(sdfAt(i, j + 1, k + 1), sdfAt(i + 1, j + 1, k + 1), u.x);
  return mix(mix(c00, c10, u.y), mix(c01, c11, u.y), u.z);
}

fn sdfGrad(p: vec3f) -> vec3f {
  let h = G.cell * 0.5;
  let g = vec3f(
    sdfValue(p + vec3f(h, 0.0, 0.0)) - sdfValue(p - vec3f(h, 0.0, 0.0)),
    sdfValue(p + vec3f(0.0, h, 0.0)) - sdfValue(p - vec3f(0.0, h, 0.0)),
    sdfValue(p + vec3f(0.0, 0.0, h)) - sdfValue(p - vec3f(0.0, 0.0, h)));
  let l = length(g);
  if (l == 0.0) { return g; }
  return g / l;
}

// Körperkontakt mit Reibung, danach Geschwindigkeit aus der Verschiebung.
@compute @workgroup_size(64)
fn finish(@builtin(global_invocation_id) id: vec3u) {
  let i = id.x;
  if (i >= G.count) { return; }
  let q = X[i];
  if (q.w == 0.0) { V[i] = vec4f(0.0); return; }
  var x = q.xyz;
  let prev = P[i].xyz;
  let ct = contact[i];
  let d = sdfValue(x) - ct.x - ct.z;
  if (d < 0.0) {
    let g = sdfGrad(x);
    x = x - g * d;
    if (S.friction > 0.0) {
      let m = x - prev;
      let t = m - dot(m, g) * g;
      let tl = length(t);
      if (tl > 1e-12) {
        x = x - t * min(1.0, S.friction * ct.y * -d / tl);
      }
    }
    X[i] = vec4f(x, q.w);
  }
  let keep = max(0.0, 1.0 - S.damping * S.dt);
  var v = (x - prev) / S.dt * keep;
  let sp = length(v);
  if (sp > G.maxSpeed) { v = v * (G.maxSpeed / sp); }
  V[i] = vec4f(v, 0.0);
}
