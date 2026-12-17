use gs_avatar::{Sdf, build_mannequin, load_avatar_glb};
use gs_export::*;
use gs_model::presets::tshirt_project;
use gs_sim::{CpuSolver, Solver, prepare_simulation};

struct Fixture {
    glb: Vec<u8>,
    prep: gs_sim::Prepared,
    pos: Vec<[f32; 4]>,
    avatar: gs_avatar::AvatarData,
}

fn fixture() -> Fixture {
    let avatar = build_mannequin();
    let project = tshirt_project();
    let prep = prepare_simulation(&project, &avatar);
    let mut solver = CpuSolver::new(prep.setup.clone(), Sdf::for_avatar(&avatar));
    solver.step(110, 1.0 / 60.0);
    let pos = solver.positions();
    let glb = export_garment_glb(
        &project,
        &prep.mesh,
        &pos,
        Some(&avatar),
        &ExportOptions::default(),
    );
    // Für den Khronos-Validator in der CI
    let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("tshirt.glb");
    std::fs::write(&out, &glb).unwrap();
    Fixture {
        glb,
        prep,
        pos,
        avatar,
    }
}

#[test]
fn glb_ist_gueltig_und_hat_ein_skelett() {
    let f = fixture();
    let (doc, buffers, _) = gltf::import_slice(&f.glb).expect("gültiges glTF");
    println!(
        "GLB {} KB, {} Knoten",
        f.glb.len() / 1024,
        doc.nodes().count()
    );
    assert_eq!(doc.skins().count(), 1);
    let mesh = doc.meshes().next().unwrap();
    let prim = mesh.primitives().next().unwrap();
    let r = prim.reader(|b| Some(&buffers[b.index()].0[..]));
    assert_eq!(
        r.read_positions().unwrap().count(),
        f.prep.mesh.vertex_count()
    );
    assert!(r.read_joints(0).is_some() && r.read_weights(0).is_some());
    // Das Ergebnis lässt sich wieder als Avatar laden (Ruhelage aus dem Skin)
    let back = load_avatar_glb(&f.glb, "Rücklesen").unwrap();
    assert_eq!(back.skin.as_ref().unwrap().bones.len(), 17);
    let (pos, _) = finalize_geometry(&f.prep.mesh, &f.pos);
    let max = pos
        .iter()
        .zip(&back.positions)
        .map(|(a, b)| a.distance(*b))
        .fold(0f32, f32::max);
    assert!(max < 1e-5, "Ruhelage weicht ab: {max}");
}

#[test]
fn legt_uvs_ohne_ueberlappung_in_das_einheitsquadrat() {
    let f = fixture();
    let uv = layout_uvs(&f.prep.mesh, 20.0);
    assert!(uv.iter().flatten().all(|&c| (0.0..=1.0).contains(&c)));
    let boxes: Vec<[f32; 4]> = f
        .prep
        .mesh
        .pieces
        .iter()
        .map(|p| {
            uv[p.vertex_start..p.vertex_start + p.vertex_count]
                .iter()
                .fold([1.0f32, 1.0, 0.0, 0.0], |a, u| {
                    [
                        a[0].min(u[0]),
                        a[1].min(u[1]),
                        a[2].max(u[0]),
                        a[3].max(u[1]),
                    ]
                })
        })
        .collect();
    for i in 0..boxes.len() {
        for j in i + 1..boxes.len() {
            let (a, b) = (boxes[i], boxes[j]);
            assert!(
                !(a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]),
                "{i}/{j}"
            );
        }
    }
}

#[test]
fn aermel_folgen_dem_oberarm_das_rumpfteil_bleibt_stehen() {
    let f = fixture();
    let (pos, _) = finalize_geometry(&f.prep.mesh, &f.pos);
    let (joints, weights) = transfer_skin(&pos, &f.avatar);
    let bones = &f.avatar.skin.as_ref().unwrap().bones;
    let arm = bones.iter().position(|b| b.name == "upperarm.L").unwrap();
    let mut desc = vec![arm];
    for (i, b) in bones.iter().enumerate() {
        if b.parent.is_some_and(|p| desc.contains(&p)) {
            desc.push(i);
        }
    }
    let arm_weight = |v: usize| {
        (0..4)
            .filter(|&k| desc.contains(&(joints[v][k] as usize)))
            .map(|k| weights[v][k])
            .sum::<f32>()
    };
    let avg = |id: &str| {
        let p = f
            .prep
            .mesh
            .pieces
            .iter()
            .find(|p| p.piece_id == id)
            .unwrap();
        (p.vertex_start..p.vertex_start + p.vertex_count)
            .map(arm_weight)
            .sum::<f32>()
            / p.vertex_count as f32
    };
    let (sleeve, front) = (avg("sleeveL"), avg("front"));
    println!("Gewicht linker Arm: Ärmel {sleeve:.2}, Vorderteil {front:.2}");
    assert!(sleeve > 0.6);
    assert!(front < 0.1);
}

/// T-Shirt auf der Menschenfigur in T-Pose: das Skelett (53 Knochen, MPFB-Namen) kommt mit,
/// die Bindehaltung entspricht der Pose, in der simuliert wurde.
#[test]
fn glb_mit_menschenfigur_hat_mpfb_skelett() {
    use gs_avatar::human::{Figure, HumanParams, Pose, build_human};
    let mut params = HumanParams::preset(Figure::Man);
    params.pose = Pose::TPose;
    let avatar = build_human(&params).avatar;
    let project = tshirt_project();
    let prep = prepare_simulation(&project, &avatar);
    let mut solver = CpuSolver::new(prep.setup.clone(), Sdf::for_avatar(&avatar));
    solver.step(60, 1.0 / 60.0);
    let pos = solver.positions();
    let glb = export_garment_glb(
        &project,
        &prep.mesh,
        &pos,
        Some(&avatar),
        &ExportOptions::default(),
    );
    let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("tshirt-mensch.glb");
    std::fs::write(&out, &glb).unwrap();
    let back = load_avatar_glb(&glb, "Rücklesen").unwrap();
    let bones = &back.skin.as_ref().unwrap().bones;
    assert_eq!(bones.len(), 53);
    for name in [
        "Root",
        "pelvis",
        "spine_03",
        "head",
        "upperarm_l",
        "hand_r",
        "thigh_l",
        "foot_r",
    ] {
        assert!(bones.iter().any(|b| b.name == name), "Knochen {name} fehlt");
    }
    let (p, _) = finalize_geometry(&prep.mesh, &pos);
    let max = p
        .iter()
        .zip(&back.positions)
        .map(|(a, b)| a.distance(*b))
        .fold(0f32, f32::max);
    assert!(max < 1e-4, "Ruhelage weicht ab: {max}");
}

#[test]
fn glb_enthaelt_das_zubehoer_als_zweite_primitive() {
    let project = gs_model::presets::shirt_project();
    let avatar = gs_avatar::build_mannequin();
    let prep = gs_sim::prepare_simulation(&project, &avatar);
    let pos = prep.setup.particles.clone();
    let glb = gs_export::export_garment_glb(
        &project,
        &prep.mesh,
        &pos,
        Some(&avatar),
        &gs_export::ExportOptions::default(),
    );
    let (doc, _, _) = gltf::import_slice(&glb).expect("gültiges GLB");
    let mesh = doc.meshes().next().unwrap();
    assert_eq!(mesh.primitives().count(), 2);
    let trims = mesh.primitives().nth(1).unwrap();
    assert!(trims.get(&gltf::Semantic::Colors(0)).is_some());
}

#[test]
fn eigene_uv_lage_gilt_im_export_die_uebrigen_automatisch() {
    let mut p = tshirt_project();
    let mesh = gs_mesh::build_garment_mesh(&p);
    // ohne eigene Lagen: genau die automatische Anordnung
    assert_eq!(piece_uvs(&p, &mesh), layout_uvs(&mesh, 20.0));
    let island = gs_model::UvIsland {
        offset: [0.25, 0.75],
        rotation: 0.0,
        scale: 1.0,
    };
    p.pieces[0].uv = Some(island.clone());
    let uv = piece_uvs(&p, &mesh);
    let info = &mesh.pieces[0];
    let c = gs_model::uv::uv_center(&p.pieces[0]);
    for v in info.vertex_start..info.vertex_start + info.vertex_count {
        let q = island.map(mesh.rest2d[v], c);
        assert!(
            (uv[v][0] - q[0] as f32).abs() < 1e-6 && (uv[v][1] - (1.0 - q[1]) as f32).abs() < 1e-6
        );
    }
    // die anderen Teile liegen weiter in der Kachel
    let other = &mesh.pieces[1];
    assert!(
        uv[other.vertex_start..other.vertex_start + other.vertex_count]
            .iter()
            .flatten()
            .all(|c| (0.0..=1.0).contains(c))
    );
}
