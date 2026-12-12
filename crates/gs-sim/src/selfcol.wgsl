// Selbstkollision (Garment Studio). Gleiche Regeln wie selfcol.rs.

struct SelfGlobals {
  count: u32,
  tris: u32,
  mask: u32,
  // 1 = nur Punkte und Dreiecke verschiedener Lagen (während des Nähens),
  // 2 = alle, verschiedene Lagen auch Naht gegen Naht (Nähte verschweißt)
  layersOnly: u32,
  cell: f32,
  skip2: f32,
  margin: f32,
  _pad1: f32,
};

const SLOTS: u32 = 16u;

@group(0) @binding(0) var<uniform> SG: SelfGlobals;
@group(0) @binding(1) var<storage, read_write> X: array<vec4f>;
@group(0) @binding(2) var<storage, read_write> P: array<vec4f>;
@group(0) @binding(3) var<storage, read> tris: array<vec4u>;
@group(0) @binding(4) var<storage, read> info: array<vec4f>;
@group(0) @binding(5) var<storage, read> contact: array<vec4f>;
@group(0) @binding(6) var<storage, read_write> cellCount: array<atomic<u32>>;
@group(0) @binding(7) var<storage, read_write> slots: array<u32>;
@group(0) @binding(8) var<storage, read_write> Y: array<vec4f>;

fn cellOf(p: vec3f) -> vec3i {
  return vec3i(floor(p / SG.cell));
}

fn cellHash(c: vec3i) -> u32 {
  return ((u32(c.x) * 73856093u) ^ (u32(c.y) * 19349663u) ^ (u32(c.z) * 83492791u)) & SG.mask;
}

@compute @workgroup_size(64)
fn sc_clear(@builtin(global_invocation_id) id: vec3u) {
  if (id.x > SG.mask) { return; }
  atomicStore(&cellCount[id.x], 0u);
}

@compute @workgroup_size(64)
fn sc_insert(@builtin(global_invocation_id) id: vec3u) {
  let t = id.x;
  if (t >= SG.tris) { return; }
  let tri = tris[t];
  let c = (X[tri.x].xyz + X[tri.y].xyz + X[tri.z].xyz) / 3.0;
  let h = cellHash(cellOf(c));
  let k = atomicAdd(&cellCount[h], 1u);
  if (k < SLOTS) { slots[h * SLOTS + k] = t; }
}

fn barycentric(q: vec3f, a: vec3f, b: vec3f, c: vec3f) -> vec4f {
  // w-Komponente 1 = innerhalb
  let v0 = b - a; let v1 = c - a; let v2 = q - a;
  let d00 = dot(v0, v0); let d01 = dot(v0, v1); let d11 = dot(v1, v1);
  let d20 = dot(v2, v0); let d21 = dot(v2, v1);
  let den = d00 * d11 - d01 * d01;
  if (abs(den) < 1e-20) { return vec4f(0.0); }
  let v = (d11 * d20 - d01 * d21) / den;
  let w = (d00 * d21 - d01 * d20) / den;
  let u = 1.0 - v - w;
  let eps = -0.02;
  if (u >= eps && v >= eps && w >= eps) { return vec4f(u, v, w, 1.0); }
  return vec4f(0.0);
}

// Verschiebung von Punkt i durch Dreieck t; w = 0 ohne Berührung, sonst
// 1 + Anteil, der verschiedene Lagen sortiert.
fn triPush(i: u32, xi: vec3f, pi: vec3f, wi: f32, t: u32) -> vec4f {
  let tri = tris[t];
  if (tri.x == i || tri.y == i || tri.z == i) { return vec4f(0.0); }
  let me = info[i];
  // Naht gegen Naht derselben Lage; verschiedene Lagen erst, wenn die Nähte verschweißt sind
  let sameLayer = contact[tri.x].w == contact[i].w;
  // an Nähten, die verschiedene Lagen verbinden (info.w = 2), berühren sie sich
  let joined = me.w > 1.5 || info[tri.x].w > 1.5 || info[tri.y].w > 1.5 || info[tri.z].w > 1.5;
  if ((sameLayer || SG.layersOnly != 2u || joined) && me.w > 0.0
      && (info[tri.x].w > 0.0 || info[tri.y].w > 0.0 || info[tri.z].w > 0.0)) {
    return vec4f(0.0);
  }
  if (info[tri.x].z == me.z) {
    for (var k = 0u; k < 3u; k++) {
      let o = info[tri[k]];
      let dx = o.x - me.x; let dy = o.y - me.y;
      if (dx * dx + dy * dy < SG.skip2) { return vec4f(0.0); }
    }
  }
  let ct = contact[i];
  let triLayer = contact[tri.x].w;
  if (SG.layersOnly == 1u && triLayer == ct.w) { return vec4f(0.0); }
  let thick = ct.x;
  let layerI = ct.w;
  let layerT = triLayer;
  let A = X[tri.x]; let B = X[tri.y]; let C = X[tri.z];
  let a = A.xyz; let b = B.xyz; let c = C.xyz;
  var nrm = cross(b - a, c - a);
  let len = length(nrm);
  if (len < 1e-12) { return vec4f(0.0); }
  nrm = nrm / len;
  let d = dot(xi - a, nrm);
  // äußere Lage gegen innere: sortiert, greift tief und schiebt allein
  let outer = layerI > layerT;
  var reach = thick + SG.margin;
  if (outer) { reach = max(SG.cell, reach); }
  if (abs(d) > reach) { return vec4f(0.0); }
  let bary = barycentric(xi - nrm * d, a, b, c);
  if (bary.w == 0.0) { return vec4f(0.0); }
  let pa = P[tri.x].xyz; let pb = P[tri.y].xyz; let pc = P[tri.z].xyz;
  let dp = dot(pi - pa, cross(pb - pa, pc - pa));
  var side = 1.0;
  if (layerI != layerT) {
    // höhere Lage außen, auf der Seite der Normale
    if (layerI < layerT) { side = -1.0; }
  } else if (abs(dp) > 1e-12) { side = sign(dp); } else if (d != 0.0) { side = sign(d); }
  var depth = thick - side * d;
  if (depth <= 0.0) { return vec4f(0.0); }
  // innere Lage auf der falschen Seite: das löst die äußere
  if (layerI < layerT && side * d < 0.0) { return vec4f(0.0); }
  var share = wi / (wi + (A.w + B.w + C.w) / 3.0);
  if (outer) {
    // verhakte Lagen schrittweise lösen (LAYER_STEP in selfcol.rs)
    depth = min(depth, 0.0005);
    share = 1.0;
  }
  var push = nrm * (side * depth);
  let movedT = (a - pa) * bary.x + (b - pb) * bary.y + (c - pc) * bary.z;
  let rel = (xi - pi) - movedT;
  let tang = rel - nrm * dot(rel, nrm);
  let tl = length(tang);
  if (tl > 1e-12) { push = push - tang * min(1.0, ct.y * depth / tl); }
  // w = 1 + Anteil, der Lagen sortiert (wie tri_push in selfcol.rs)
  var sortPart = 0.0;
  if (outer) {
    let inward = max(0.0, -dot(xi - pi, nrm) * side);
    sortPart = max(0.0, (depth - inward) / depth);
  }
  return vec4f(push * share, 1.0 + sortPart);
}

@compute @workgroup_size(64)
fn sc_collide(@builtin(global_invocation_id) id: vec3u) {
  let i = id.x;
  if (i >= SG.count) { return; }
  let q = X[i];
  Y[i] = vec4f(q.xyz, 0.0);
  if (q.w == 0.0) { return; }
  let xi = q.xyz;
  let pi = P[i].xyz;
  let home = cellOf(xi);
  var sum = vec3f(0.0);
  var hits = 0.0;
  var all = 0.0;
  var sorted = 0.0;
  for (var n = 0; n < 27; n++) {
    let c = home + vec3i(n % 3 - 1, (n / 3) % 3 - 1, n / 9 - 1);
    let h = cellHash(c);
    let used = min(atomicLoad(&cellCount[h]), SLOTS);
    for (var k = 0u; k < used; k++) {
      let r = triPush(i, xi, pi, q.w, slots[h * SLOTS + k]);
      if (r.w > 0.0) {
        sum += r.xyz;
        hits += 1.0;
        let l = length(r.xyz);
        all += l;
        sorted += l * (r.w - 1.0);
      }
    }
  }
  // w: Anteil, der Lagen sortiert (wandert auch in die vorige Lage, ohne Geschwindigkeit)
  var frac = 0.0;
  if (all > 0.0) { frac = sorted / all; }
  if (hits > 0.0) { Y[i] = vec4f(xi + sum / hits, frac); }
}

@compute @workgroup_size(64)
fn sc_apply(@builtin(global_invocation_id) id: vec3u) {
  let i = id.x;
  if (i >= SG.count) { return; }
  let x = X[i];
  let y = Y[i];
  P[i] = vec4f(P[i].xyz + (y.xyz - x.xyz) * y.w, P[i].w);
  X[i] = vec4f(y.xyz, x.w);
}
