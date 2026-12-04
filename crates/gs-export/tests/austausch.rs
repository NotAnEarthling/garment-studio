//! Rundreise Schnitt → DXF → Schnitt, verschachtelt (ASTM) und mit
//! Gradiertabelle (AAMA), sowie OBJ.

use gs_export::dxf_read::read_dxf;
use gs_export::pattern::{PatternOptions, pattern_sheet, write_dxf, write_dxf_aama};
use gs_export::pattern_import::project_from_pattern;
use gs_export::rul::read_rul;
use gs_model::Project;
use gs_model::geometry::{dist_to_polygon, outline_polygon};
use gs_model::grading::graded;
use gs_model::presets::{skirt_project, tshirt_graded};

/// Größte Abweichung der Nählinien aller Teile (mm), Größe für Größe.
fn compare(a: &Project, b: &Project) -> f64 {
    assert_eq!(a.pieces.len(), b.pieces.len());
    let mut worst: f64 = 0.0;
    for (pa, pb) in a.pieces.iter().zip(&b.pieces) {
        let sa = pa.sheet.unwrap_or([0.0; 2]);
        let sb = pb.sheet.unwrap_or([0.0; 2]);
        let qa: Vec<_> = outline_polygon(&pa.outline, 24)
            .iter()
            .map(|p| [p[0] + sa[0], p[1] + sa[1]])
            .collect();
        let qb: Vec<_> = outline_polygon(&pb.outline, 24)
            .iter()
            .map(|p| [p[0] + sb[0], p[1] + sb[1]])
            .collect();
        // Lage auf dem Blatt unterscheidet sich; Schwerpunkte angleichen
        let mid = |q: &[[f64; 2]]| {
            let b = gs_model::geometry::bounds(q);
            [(b.min_x + b.max_x) / 2.0, (b.min_y + b.max_y) / 2.0]
        };
        let (ca, cb) = (mid(&qa), mid(&qb));
        for p in &qa {
            let p = [p[0] - ca[0] + cb[0], p[1] - ca[1] + cb[1]];
            worst = worst.max(dist_to_polygon(p, &qb));
        }
    }
    worst
}

fn all_sizes(p: &Project) -> PatternOptions {
    PatternOptions {
        sizes: (0..p.grading.as_ref().map_or(1, |g| g.sizes.len())).collect(),
        ..Default::default()
    }
}

#[test]
fn verschachtelter_groessensatz_kommt_zurueck() {
    let src = tshirt_graded();
    let dxf = write_dxf(&pattern_sheet(&src, &all_sizes(&src)));
    let pat = read_dxf(&dxf).unwrap();
    assert_eq!(pat.pieces.len(), 4);
    assert_eq!(pat.pieces[0].sizes.len(), 7);
    assert_eq!(pat.sample_size.as_deref(), Some("38"));
    let (p, notes) = project_from_pattern(&pat, None, "test");
    let g = p.grading.as_ref().expect("Größensatz");
    let names: Vec<_> = g.sizes.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["34", "36", "38", "40", "42", "44", "46"]);
    assert_eq!(g.base, 2);
    // ungleicher Sprung zu 46 (4,5 Schritte) wird erkannt
    assert!((g.sizes[6].step - 4.5).abs() < 0.06, "{}", g.sizes[6].step);
    // Nahtzugabe übernommen
    for pc in &p.pieces {
        assert!(
            (pc.seam_allowance - 10.0).abs() < 0.6,
            "{} {}",
            pc.name,
            pc.seam_allowance
        );
        assert!(
            pc.outline.len() < 40,
            "{}: {} Punkte",
            pc.name,
            pc.outline.len()
        );
    }
    // Größe 38 und 34 stimmen; 46 hat einen ungleichen Sprung (Schritt 4,5 statt 4)
    for (k, tol) in [(2, 0.5), (0, 1.0), (6, 1.5)] {
        let d = compare(&graded(&src, k), &graded(&p, k));
        assert!(d < tol, "Größe {k}: {d:.2} mm");
    }
    println!("Hinweise: {notes:?}");
}

#[test]
fn aama_mit_gradiertabelle_kommt_zurueck() {
    let src = tshirt_graded();
    let (dxf, rul) = write_dxf_aama(&pattern_sheet(&src, &all_sizes(&src)), "tshirt");
    let pat = read_dxf(&dxf).unwrap();
    assert_eq!(pat.pieces[0].sizes.len(), 1);
    assert!(!pat.pieces[0].rule_marks.is_empty());
    let t = read_rul(&rul).unwrap();
    assert_eq!(t.sizes.len(), 7);
    let (p, _) = project_from_pattern(&pat, Some(&t), "test");
    assert_eq!(p.grading.as_ref().unwrap().base, 2);
    for (k, tol) in [(2, 0.5), (0, 1.0), (4, 1.0)] {
        let d = compare(&graded(&src, k), &graded(&p, k));
        assert!(d < tol, "Größe {k}: {d:.2} mm");
    }
}

#[test]
fn rock_ohne_groessen_und_mit_innenlinien() {
    let src = skirt_project();
    let dxf = write_dxf(&pattern_sheet(&src, &PatternOptions::default()));
    let pat = read_dxf(&dxf).unwrap();
    let (p, _) = project_from_pattern(&pat, None, "Rock");
    assert!(p.grading.is_none());
    let d = compare(&src, &p);
    assert!(d < 0.5, "{d:.2} mm");
    for (a, b) in src.pieces.iter().zip(&p.pieces) {
        assert!((a.grain - b.grain).abs() < 0.1, "{} {}", a.grain, b.grain);
    }
}

#[test]
fn liest_lose_lwpolylinien_in_zoll() {
    // Rechteck 10 × 20 Zoll ohne Blöcke, neuere DXF-Fassung
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nTEXT\n8\n1\n10\n0\n20\n0\n1\nUnits: ENGLISH\n\
0\nLWPOLYLINE\n8\n1\n90\n4\n70\n1\n10\n0\n20\n0\n10\n10\n20\n0\n10\n10\n20\n20\n10\n0\n20\n20\n\
0\nLINE\n8\n7\n10\n5\n20\n2\n11\n5\n21\n18\n0\nTEXT\n8\n1\n10\n3\n20\n10\n1\nPiece Name: Tasche\n\
0\nENDSEC\n0\nEOF\n";
    let pat = read_dxf(dxf.as_bytes()).unwrap();
    assert_eq!(pat.pieces.len(), 1);
    assert_eq!(pat.pieces[0].name, "Tasche");
    let (p, _) = project_from_pattern(&pat, None, "x");
    let b = gs_model::geometry::bounds(&outline_polygon(&p.pieces[0].outline, 4));
    assert!((b.max_x - b.min_x - 254.0).abs() < 1e-6);
    assert!((b.max_y - b.min_y - 508.0).abs() < 1e-6);
    assert_eq!(p.pieces[0].outline.len(), 4);
}

#[test]
fn obj_kleidung_und_avatar() {
    use gs_avatar::build_mannequin;
    use gs_export::obj::{ObjUnit, avatar_from_obj, read_obj, write_garment_obj};
    let avatar = build_mannequin();
    let project = gs_model::presets::tshirt_project();
    let prep = gs_sim::prepare_simulation(&project, &avatar);
    let pos: Vec<[f32; 4]> = prep.setup.particles.clone();
    let f = write_garment_obj(
        &project,
        &prep.mesh,
        &pos,
        ObjUnit::Millimeter,
        "tshirt.mtl",
    );
    let m = read_obj(&f.obj, ObjUnit::Millimeter).unwrap();
    assert_eq!(m.positions.len(), prep.mesh.vertex_count());
    assert_eq!(m.indices.len(), prep.mesh.triangles.len() * 3);
    let names: Vec<_> = m.groups.iter().map(|g| g.0.as_str()).collect();
    assert_eq!(
        names,
        ["Vorderteil", "Rückenteil", "Ärmel_links", "Ärmel_rechts"]
    );
    assert!(f.mtl.contains("newmtl jersey"));
    // Punkte in mm: Rückweg in Metern stimmt
    let (welded, _) = gs_export::finalize_geometry(&prep.mesh, &pos);
    for (a, b) in m.positions.iter().zip(&welded) {
        assert!((*a - *b).length() < 1e-5);
    }

    // dasselbe als FBX: gleiche Punkte, Teile als Netze
    let fbx = gs_export::fbx::write_garment_fbx(&project, &prep.mesh, &pos, ObjUnit::Millimeter);
    let sc = gs_export::fbx::read_fbx(fbx.as_bytes()).unwrap();
    assert_eq!(sc.mesh.indices.len(), prep.mesh.triangles.len() * 3);
    assert_eq!(sc.mesh.groups.len(), 4);
    for (a, b) in sc.mesh.positions.iter().zip(&welded) {
        assert!((*a - *b).length() < 1e-5);
    }

    // USD: ein Netz je Teil, Punkte in mm; Animation mit zwei Bildern
    let usda = gs_export::usd::write_garment_usda(
        &project,
        &prep.mesh,
        std::slice::from_ref(&pos),
        30.0,
        ObjUnit::Millimeter,
    );
    assert_eq!(usda.matches("def Mesh").count(), 4);
    assert!(usda.contains("def Mesh \"Aermel_links\""));
    assert!(usda.contains("metersPerUnit = 0.001"));
    let anim = gs_export::usd::write_garment_usda(
        &project,
        &prep.mesh,
        &[pos.clone(), pos.clone()],
        30.0,
        ObjUnit::Meter,
    );
    assert!(anim.contains("points.timeSamples") && anim.contains("endTimeCode = 1"));
    let z = gs_export::usd::write_usdz(&[("kleidung.usda", usda.as_bytes())]);
    assert!(z.starts_with(b"PK"));

    // Caches: Kopf und Größe stimmen
    let frames = vec![pos.clone(), pos.clone(), pos.clone()];
    let n = prep.mesh.vertex_count();
    let mdd = gs_export::cache::write_mdd(&prep.mesh, &frames, 30.0, ObjUnit::Millimeter);
    assert_eq!(&mdd[..4], &3i32.to_be_bytes());
    assert_eq!(mdd.len(), 8 + 3 * 4 + 3 * n * 12);
    let x0 = f32::from_be_bytes(mdd[20..24].try_into().unwrap());
    assert!((x0 - welded[0].x * 1000.0).abs() < 1e-3);
    let pc2 = gs_export::cache::write_pc2(&prep.mesh, &frames, ObjUnit::Millimeter);
    assert!(pc2.starts_with(b"POINTCACHE2\0"));
    assert_eq!(pc2.len(), 32 + 3 * n * 12);

    // Figur als OBJ (cm) zurück: gleiche Größe, Füße auf dem Boden
    let mut t = String::new();
    for p in &avatar.positions {
        t.push_str(&format!(
            "v {} {} {}\n",
            p.x * 100.0,
            p.y * 100.0 + 5.0,
            p.z * 100.0
        ));
    }
    for c in avatar.indices.chunks(3) {
        t.push_str(&format!("f {} {} {}\n", c[0] + 1, c[1] + 1, c[2] + 1));
    }
    let a = avatar_from_obj(&t, ObjUnit::Centimeter, "Puppe").unwrap();
    let h = |v: &[glam::Vec3]| {
        v.iter().map(|p| p.y).fold(f32::MIN, f32::max)
            - v.iter().map(|p| p.y).fold(f32::MAX, f32::min)
    };
    assert!((h(&a.positions) - h(&avatar.positions)).abs() < 1e-3);
    assert!(
        a.positions
            .iter()
            .map(|p| p.y)
            .fold(f32::MAX, f32::min)
            .abs()
            < 1e-4
    );
    assert!(
        avatar_from_obj(&t, ObjUnit::Millimeter, "x").is_err(),
        "Einheit falsch erkannt"
    );
}

#[test]
fn plotterdatei_hin_und_zurueck() {
    use gs_export::pattern::{hpgl_to_dxf, write_hpgl};
    let src = skirt_project();
    let plt = write_hpgl(&pattern_sheet(&src, &PatternOptions::default()));
    assert!(plt.starts_with("IN;"));
    let dxf = hpgl_to_dxf(&plt).unwrap();
    let pat = read_dxf(&dxf).unwrap();
    assert_eq!(pat.pieces.len(), src.pieces.len());
    let names: Vec<_> = pat.pieces.iter().map(|p| p.name.as_str()).collect();
    assert!(names.contains(&"Bund"), "{names:?}");
    let (p, _) = project_from_pattern(&pat, None, "Rock");
    // Reihenfolge kann abweichen: je Teil nach Name vergleichen
    for a in &src.pieces {
        let b = p
            .pieces
            .iter()
            .find(|b| b.name == a.name)
            .expect("Teil fehlt");
        assert!((a.seam_allowance - b.seam_allowance).abs() < 0.6);
        let one = |pc: &gs_model::Piece| Project {
            pieces: vec![pc.clone()],
            ..src.clone()
        };
        let d = compare(&one(a), &one(b));
        assert!(d < 0.6, "{}: {d:.2} mm", a.name);
    }
}

#[test]
fn pdf_plotterblatt_hin_und_zurueck() {
    use gs_export::pattern::{PdfPaper, pdf_to_dxf, write_pdf};
    let src = skirt_project();
    let pdf = write_pdf(
        &pattern_sheet(&src, &PatternOptions::default()),
        PdfPaper::Plotter,
    );
    let dxf = pdf_to_dxf(&pdf).unwrap();
    let pat = read_dxf(&dxf).unwrap();
    assert_eq!(pat.pieces.len(), src.pieces.len());
    let (p, _) = project_from_pattern(&pat, None, "Rock");
    // ohne Namen: Teile nach Fläche zuordnen
    let area = |pc: &gs_model::Piece| gs_model::geometry::area(&pc.outline).abs();
    for a in &src.pieces {
        let b = p
            .pieces
            .iter()
            .min_by(|x, y| {
                (area(x) - area(a))
                    .abs()
                    .total_cmp(&(area(y) - area(a)).abs())
            })
            .unwrap();
        assert!(
            (a.seam_allowance - b.seam_allowance).abs() < 0.6,
            "{} {}",
            a.seam_allowance,
            b.seam_allowance
        );
        let one = |pc: &gs_model::Piece| Project {
            pieces: vec![pc.clone()],
            ..src.clone()
        };
        let d = compare(&one(a), &one(b));
        assert!(d < 0.6, "{}: {d:.2} mm", a.name);
    }
}
