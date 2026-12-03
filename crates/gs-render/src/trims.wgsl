// Zubehör (Stiche, Knöpfe, Reißverschluss) auf den Stoff setzen: jeder Punkt hängt an
// einem Stoffdreieck und liegt in dessen örtlichem Rahmen (2D-x, 2D-y, Außennormale).

struct Params { count: u32, _a: u32, _b: u32, _c: u32 };
struct TrimVertex {
  tri: vec4u,
  bary: vec4f,
  gx: vec4f,
  gy: vec4f,
  off: vec4f,
  nrm: vec4f,
};

@group(0) @binding(0) var<uniform> tp: Params;
@group(0) @binding(1) var<storage, read> X: array<vec4f>;
@group(0) @binding(2) var<storage, read> V: array<TrimVertex>;
@group(0) @binding(3) var<storage, read_write> P: array<vec4f>;
@group(0) @binding(4) var<storage, read_write> N: array<vec4f>;

fn unit(v: vec3f, fallback: vec3f) -> vec3f {
  let l = length(v);
  if (l > 1e-12) { return v / l; }
  return fallback;
}

@compute @workgroup_size(64)
fn cs_trims(@builtin(global_invocation_id) id: vec3u) {
  let i = id.x;
  if (i >= tp.count) { return; }
  let v = V[i];
  let a = X[v.tri.x].xyz;
  let b = X[v.tri.y].xyz;
  let c = X[v.tri.z].xyz;
  let o = a * v.bary.x + b * v.bary.y + c * v.bary.z;
  let tx = a * v.gx.x + b * v.gx.y + c * v.gx.z;
  let ty = a * v.gy.x + b * v.gy.y + c * v.gy.z;
  let e1 = unit(tx, vec3f(1.0, 0.0, 0.0));
  let e2 = unit(ty - e1 * dot(ty, e1), vec3f(0.0, 1.0, 0.0));
  let n = cross(e1, e2);
  P[i] = vec4f(o + e1 * v.off.x + e2 * v.off.y + n * v.off.z, 1.0);
  N[i] = vec4f(unit(e1 * v.nrm.x + e2 * v.nrm.y + n * v.nrm.z, n), 0.0);
}
