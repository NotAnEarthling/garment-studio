// XPBD-Stoffsimulation (Garment Studio). Gleiche Schritte wie cpu.rs.

const REVERSAL_KEEP: f32 = 0.2;
const REVERSAL_SPEED: f32 = 0.1;

struct Globals {
  count: u32,
  maxSpeed: f32,
  cell: f32,
  weldGroups: u32,
  origin: vec3f,
  _pad1: f32,
  dims: vec3u,
  // Anfang der Bezugslagen für die Reibung in weldData (je Punkt vier Werte)
  weldRef: u32,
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
  // Luftgeschwindigkeit (xyz) und Böigkeit (w), wie gs_sim::wind
  wind: vec4f,
  time: f32,
  windOn: f32,
  _p0: f32,
  _p1: f32,
};

const WIND_DRAG: f32 = 0.6;

fn windAt(p: vec3f, t: f32) -> vec3f {
  let v = S.wind.xyz;
  let g = S.wind.w;
  let gust = 1.0 + g * (0.6 * sin(1.3 * t + 2.1 * p.x + 1.7 * p.z) + 0.4 * sin(2.9 * t - 3.1 * p.y + 1.1 * p.x));
  let swirl = vec3f(sin(3.7 * t + 4.1 * p.y + 2.3 * p.z), 0.5 * sin(2.3 * t + 3.3 * p.x), sin(3.1 * t + 2.7 * p.x + 3.9 * p.y));
  return v * gust + swirl * (g * max(length(v), 0.5) * 0.12);
}

@group(0) @binding(0) var<uniform> G: Globals;
@group(0) @binding(1) var<storage, read_write> X: array<vec4f>;
@group(0) @binding(2) var<storage, read_write> P: array<vec4f>;
@group(0) @binding(3) var<storage, read_write> V: array<vec4f>;
@group(0) @binding(4) var<storage, read> contact: array<vec4f>;
struct Con {
  ij: vec4u,   // Punkte i, j (z, w frei)
  prm: vec4f,  // Ruhelänge, Nachgiebigkeit, Art, Naht: Mindestlänge / sonst Raffung (Anteil, um den sie schrumpft)
};
// Elemente mit drei oder vier Punkten: zuerst die Biegescharniere, dahinter die Membrandreiecke.
// Scharnier: idx = Kante x0-x1, Gegenpunkte x2, x3; a = Gewichte des Biegemodells;
//            b = Nachgiebigkeit, Knickschwelle, Restanteil, Dämpfungszeit.
//            lim = Elemente der beiden Membrandreiecke (Bits, 0xffffffff = reißt nicht).
// Membran:   idx = Punkte a, b, c; a = Inverse der Ruhelage (d00, d01, d10, d11);
//            b = Nachgiebigkeit Kette, Schuss, Schub, Dämpfungszeit; c = Dehngrenze,
//            Versteifung, Reißdehnung (0 = nie), gerissen (1).
struct Hinge {
  idx: vec4u,
  k: vec4f,
  prm: vec4f,
  lim: vec4f,
};
@group(0) @binding(5) var<storage, read> cons: array<Con>;
@group(0) @binding(6) var<storage, read_write> hinges: array<Hinge>;
@group(0) @binding(7) var<storage, read> sdf: array<f32>;
// Nahtgruppen: zuerst (Gruppen + 1) Offsets, dann die Mitglieder; Offsets zählen ab Pufferanfang.
@group(0) @binding(8) var<storage, read_write> weldData: array<u32>;
@group(1) @binding(0) var<uniform> S: Step;

const KIND_SEAM: f32 = 2.0;
const KIND_SPREAD: f32 = 3.0;
const KIND_FILL: f32 = 4.0;
const KIND_CORD: f32 = 5.0;

@compute @workgroup_size(64)
fn predict(@builtin(global_invocation_id) id: vec3u) {
  let i = id.x;
  if (i >= G.count) { return; }
  let p = X[i];
  P[i] = vec4f(p.xyz, 0.0);
  if (p.w == 0.0) { return; }
  var v = V[i].xyz;
  v.y = v.y - S.gravity * S.dt;
  if (S.windOn > 0.5) {
    v = v + (windAt(p.xyz, S.time) - v) * min(WIND_DRAG * S.dt, 1.0);
  }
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
  var compliance = prm.y;
  if (prm.z == KIND_SEAM) { rest = max(rest * S.seamScale, prm.w); }
  else if (prm.z == KIND_SPREAD) {
    // Mindestabstand: nur auseinanderschieben
    if (len >= rest) { return; }
  } else if (prm.z == KIND_CORD) {
    // Schnur: nur auf Zug, Länge schrumpft wie eine Naht
    rest = max(rest * S.seamScale, prm.w);
    if (len <= rest) { return; }
  } else if (prm.z == KIND_FILL) {
    // Füllung: zurückziehen nur weich (begrenztes Füllvolumen)
    if (len > rest) { compliance = prm.w; }
  } else { rest = rest * (1.0 - prm.w * min(2.0 * (1.0 - S.seamScale), 1.0)); }
  let alpha = compliance / (S.dt * S.dt);
  let dl = -(len - rest) / (wsum + alpha) / len;
  X[ij.x] = vec4f(a.xyz + a.w * dl * d, a.w);
  X[ij.y] = vec4f(b.xyz - b.w * dl * d, b.w);
}

// Biegung: quadratisches Scharniermodell, C = Σ kᵢ·xᵢ (Vektor), eine Farbe je Aufruf.
@compute @workgroup_size(64)
fn bend(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= S.colorCount) { return; }
  let h = hinges[S.colorStart + id.x];
  // an einem gerissenen Dreieck biegt das Scharnier nicht mehr
  let ta = bitcast<u32>(h.lim.x);
  let tb = bitcast<u32>(h.lim.y);
  if (ta != 0xffffffffu && hinges[ta].lim.w > 0.5) { return; }
  if (tb != 0xffffffffu && hinges[tb].lim.w > 0.5) { return; }
  let p0 = X[h.idx.x];
  let p1 = X[h.idx.y];
  let p2 = X[h.idx.z];
  let p3 = X[h.idx.w];
  let c = h.k.x * p0.xyz + h.k.y * p1.xyz + h.k.z * p2.xyz + h.k.w * p3.xyz;
  let dc = h.k.x * (p0.xyz - P[h.idx.x].xyz) + h.k.y * (p1.xyz - P[h.idx.y].xyz)
         + h.k.z * (p2.xyz - P[h.idx.z].xyz) + h.k.w * (p3.xyz - P[h.idx.w].xyz);
  let wsum = p0.w * h.k.x * h.k.x + p1.w * h.k.y * h.k.y + p2.w * h.k.z * h.k.z + p3.w * h.k.w * h.k.w;
  if (wsum == 0.0) { return; }
  let t = clamp((length(c) - h.prm.y) / (0.5 * h.prm.y), 0.0, 1.0);
  let compliance = h.prm.x * (1.0 + t * (1.0 / h.prm.z - 1.0));
  let gamma = h.prm.w / S.dt;
  let dl = -(c + gamma * dc) / ((1.0 + gamma) * wsum + compliance / (S.dt * S.dt));
  X[h.idx.x] = vec4f(p0.xyz + p0.w * h.k.x * dl, p0.w);
  X[h.idx.y] = vec4f(p1.xyz + p1.w * h.k.y * dl, p1.w);
  X[h.idx.z] = vec4f(p2.xyz + p2.w * h.k.z * dl, p2.w);
  X[h.idx.w] = vec4f(p3.xyz + p3.w * h.k.w * dl, p3.w);
}

// Membran: Dehnung in Kette, in Schuss und Schub je Dreieck (wie solve_membrane in cpu.rs).
@compute @workgroup_size(64)
fn membrane(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= S.colorCount) { return; }
  let m = hinges[S.colorStart + id.x];
  let ia = m.idx.x; let ib = m.idx.y; let ic = m.idx.z;
  let wa = X[ia].w; let wb = X[ib].w; let wc = X[ic].w;
  if (wa + wb + wc == 0.0) { return; }
  let qa = P[ia].xyz; let qb = P[ib].xyz; let qc = P[ic].xyz;
  var xa = X[ia].xyz; var xb = X[ib].xyz; var xc = X[ic].xyz;
  let d = m.k;
  // Reißen: über der Reißdehnung in Kette oder Schuss ist das Dreieck durch
  if (m.lim.z > 0.0) {
    if (m.lim.w > 0.5) { return; }
    let s0 = length((xb - xa) * d.x + (xc - xa) * d.z) - 1.0;
    let s1 = length((xb - xa) * d.y + (xc - xa) * d.w) - 1.0;
    if (s0 > m.lim.z || s1 > m.lim.z) {
      hinges[S.colorStart + id.x].lim.w = 1.0;
      return;
    }
  }
  let inv = 1.0 / (S.dt * S.dt);
  let gamma = m.prm.w / S.dt;
  for (var part = 0u; part < 3u; part++) {
    let e1 = xb - xa;
    let e2 = xc - xa;
    let f0 = e1 * d.x + e2 * d.z;
    let f1 = e1 * d.y + e2 * d.w;
    let l0 = length(f0);
    let l1 = length(f1);
    if (l0 < 1e-9 || l1 < 1e-9) { return; }
    let n0 = f0 / l0;
    let n1 = f1 / l1;
    var c = 0.0;
    var g0 = vec3f(0.0);
    var g1 = vec3f(0.0);
    var alpha = 0.0;
    if (part == 0u) {
      c = l0 - 1.0; g0 = n0; alpha = m.prm.x;
    } else if (part == 1u) {
      c = l1 - 1.0; g1 = n1; alpha = m.prm.y;
    } else {
      c = dot(n0, n1);
      g0 = (n1 - n0 * c) / l0;
      g1 = (n0 - n1 * c) / l1;
      alpha = m.prm.z;
    }
    if (part < 2u && c > m.lim.x) {
      let t = clamp((c - m.lim.x) / (0.5 * m.lim.x), 0.0, 1.0);
      alpha = alpha / (1.0 + t * (m.lim.y - 1.0));
    }
    let gb = g0 * d.x + g1 * d.y;
    let gc = g0 * d.z + g1 * d.w;
    let ga = -(gb + gc);
    let wsum = wa * dot(ga, ga) + wb * dot(gb, gb) + wc * dot(gc, gc);
    if (wsum < 1e-20) { continue; }
    // Dämpfung nur auf den Schub (wie solve_membrane)
    var g = 0.0;
    if (part == 2u) { g = gamma; }
    let dc = dot(ga, xa - qa) + dot(gb, xb - qb) + dot(gc, xc - qc);
    let dl = -(c + g * dc) / ((1.0 + g) * wsum + alpha * inv);
    xa = xa + ga * (wa * dl);
    xb = xb + gb * (wb * dl);
    xc = xc + gc * (wc * dl);
  }
  X[ia] = vec4f(xa, wa);
  X[ib] = vec4f(xb, wb);
  X[ic] = vec4f(xc, wc);
}

// Verschweißt die Punkte einer Nahtgruppe (eine Gruppe je Thread, Gruppen sind disjunkt).
@compute @workgroup_size(64)
fn weld(@builtin(global_invocation_id) id: vec3u) {
  let g = id.x;
  if (g >= G.weldGroups || S.weld <= 0.0) { return; }
  let a = weldData[g];
  let b = weldData[g + 1u];
  var c = vec3f(0.0);
  var cp = vec3f(0.0);
  var pinned = false;
  var pin = vec3f(0.0);
  for (var k = a; k < b; k++) {
    let p = X[weldData[k]];
    if (p.w == 0.0) { pinned = true; pin = p.xyz; }
    c += p.xyz;
    cp += P[weldData[k]].xyz;
  }
  c = c / f32(b - a);
  // Die Naht reibt am Körper wie ein Punkt: Bezug ist die mittlere vorige Lage (wie cpu.rs)
  cp = cp / f32(b - a);
  for (var k = a; k < b; k++) {
    let r = G.weldRef + 4u * weldData[k];
    weldData[r] = bitcast<u32>(cp.x);
    weldData[r + 1u] = bitcast<u32>(cp.y);
    weldData[r + 2u] = bitcast<u32>(cp.z);
    weldData[r + 3u] = 1u;
  }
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
      var r = prev;
      let wr = G.weldRef + 4u * i;
      if (S.weld > 0.0 && weldData[wr + 3u] == 1u) {
        r = vec3f(bitcast<f32>(weldData[wr]), bitcast<f32>(weldData[wr + 1u]), bitcast<f32>(weldData[wr + 2u]));
      }
      let m = x - r;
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
  // Bremse bei Richtungsumkehr langsamer Punkte, nur bei genähter Kleidung und sobald
  // fertig genäht ist (S.weld hier
  // = Stärke des Verschweißens; REVERSAL_KEEP, REVERSAL_SPEED in lib.rs)
  if (G.weldGroups > 0u && S.weld >= 1.0 && dot(v, V[i].xyz) < 0.0 && length(v) < REVERSAL_SPEED) { v = v * REVERSAL_KEEP; }
  let sp = length(v);
  if (sp > G.maxSpeed) { v = v * (G.maxSpeed / sp); }
  V[i] = vec4f(v, 0.0);
}
