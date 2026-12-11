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
    // binär: gleicher Inhalt, Kopf und Fußzeile der Binärform
    let bin =
        gs_export::fbx::write_garment_fbx_binary(&project, &prep.mesh, &pos, ObjUnit::Millimeter);
    assert!(bin.starts_with(b"Kaydara FBX Binary  \0\x1a\0"));
    let sb = gs_export::fbx::read_fbx(&bin).unwrap();
    assert_eq!(sb.mesh.indices, sc.mesh.indices);
    assert_eq!(sb.mesh.groups, sc.mesh.groups);
    // Knotennamen nur ASCII, Umlaute umschrieben
    let gnames: Vec<_> = sb.mesh.groups.iter().map(|g| g.0.as_str()).collect();
    assert!(gnames.contains(&"Aermel_links"), "{gnames:?}");
    assert!(gnames.iter().all(|n| n.is_ascii()));
    for (a, b) in sb.mesh.positions.iter().zip(&welded) {
        assert!((*a - *b).length() < 1e-5);
    }
    let root = gs_export::fbx::parse_fbx(&bin).unwrap();
    for k in [
        "FBXHeaderExtension",
        "GlobalSettings",
        "Documents",
        "Definitions",
        "Objects",
        "Connections",
        "Takes",
    ] {
        assert!(root.child(k).is_some(), "{k} fehlt");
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

/// Rechteck als HP-GL-Linie (mm, 40 Einheiten je mm).
fn hpgl_rect(x: f64, y: f64, w: f64, h: f64) -> String {
    let u = |v: f64| (v * 40.0).round() as i64;
    format!(
        "PU{},{};PD{},{},{},{},{},{},{},{};",
        u(x),
        u(y),
        u(x + w),
        u(y),
        u(x + w),
        u(y + h),
        u(x),
        u(y + h),
        u(x),
        u(y)
    )
}

#[test]
fn plotterdatei_mit_rahmen_schrift_und_uebereinanderliegenden_teilen() {
    use gs_export::pattern::hpgl_to_dxf;
    let mut plt = String::from("IN;SP1;");
    // Blattrahmen ab dem Ursprung, größer als jedes Teil
    plt += &hpgl_rect(0.0, 0.0, 900.0, 2000.0);
    // Vorderteil mit Nählinie (10 mm)
    plt += &hpgl_rect(100.0, 100.0, 540.0, 690.0);
    plt += &hpgl_rect(110.0, 110.0, 520.0, 670.0);
    // linker und rechter Ärmel genau übereinander, auf dem Vorderteil
    for _ in 0..2 {
        plt += &hpgl_rect(200.0, 200.0, 380.0, 295.0);
        plt += &hpgl_rect(210.0, 210.0, 360.0, 275.0);
    }
    // Beschriftung als Strichschrift: kleine Striche und Schleifen
    for i in 0..20 {
        let x = 300.0 + i as f64 * 4.0;
        plt += &format!(
            "PU{},{};PD{},{};",
            (x * 40.0) as i64,
            24000,
            (x * 40.0) as i64,
            24200
        );
        plt += &hpgl_rect(x, 650.0, 3.0, 4.0);
    }
    let pat = read_dxf(&hpgl_to_dxf(&plt).unwrap()).unwrap();
    assert_eq!(
        pat.pieces.len(),
        3,
        "{:?}",
        pat.pieces.iter().map(|p| &p.name).collect::<Vec<_>>()
    );
    let (p, _) = project_from_pattern(&pat, None, "Shirt");
    let mut sizes: Vec<(i64, i64)> = p
        .pieces
        .iter()
        .map(|pc| {
            let b = gs_model::geometry::bounds(&outline_polygon(&pc.outline, 8));
            (
                (b.max_x - b.min_x).round() as i64,
                (b.max_y - b.min_y).round() as i64,
            )
        })
        .collect();
    sizes.sort();
    assert_eq!(sizes, [(360, 275), (360, 275), (520, 670)]);
    for pc in &p.pieces {
        assert!(
            (pc.seam_allowance - 10.0).abs() < 0.6,
            "{}",
            pc.seam_allowance
        );
        assert!(
            pc.internal_lines.is_empty(),
            "{}: Schrift als Innenlinie",
            pc.name
        );
    }
}

#[test]
fn pdf_mit_formular_objekten_in_millimetern() {
    use gs_export::pattern::pdf_to_dxf;
    // Seite zeichnet zwei Formulare; darin Koordinaten in mm, die Seite
    // skaliert mit 72/25,4 auf Punkte (wie manche Schnittprogramme)
    let form = |body: &str| {
        format!(
            "<< /Type /XObject /Subtype /Form /BBox [0 0 2000 2000] /Length {} >>\nstream\n{}\nendstream",
            body.len(),
            body
        )
    };
    let rect = |x: f64, y: f64, w: f64, h: f64| format!("{x} {y} {w} {h} re S ");
    let a = form(
        &(String::from("1 1 1 rg ")
            + &rect(0.0, 0.0, 540.0, 690.0).replace(" S ", " f ")
            + &rect(0.0, 0.0, 540.0, 690.0)
            + &rect(10.0, 10.0, 520.0, 670.0)),
    );
    let b = form(&(rect(700.0, 0.0, 380.0, 295.0) + &rect(710.0, 10.0, 360.0, 275.0)));
    let page = "2.83465 0 0 2.83465 0 0 cm q /Fm0 Do Q q /Fm1 Do Q";
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 3200 2000] /Resources << /XObject << /Fm0 5 0 R /Fm1 6 0 R >> >> /Contents 4 0 R >>".to_string(),
        format!("<< /Length {} >>\nstream\n{page}\nendstream", page.len()),
        a,
        b,
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    for (i, o) in objs.iter().enumerate() {
        pdf += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    pdf += "trailer << /Root 1 0 R >>\n%%EOF\n";
    let pat = read_dxf(&pdf_to_dxf(pdf.as_bytes()).unwrap()).unwrap();
    assert_eq!(pat.pieces.len(), 2);
    let (p, _) = project_from_pattern(&pat, None, "Shirt");
    let mut sizes: Vec<(i64, i64)> = p
        .pieces
        .iter()
        .map(|pc| {
            let b = gs_model::geometry::bounds(&outline_polygon(&pc.outline, 8));
            (
                (b.max_x - b.min_x).round() as i64,
                (b.max_y - b.min_y).round() as i64,
            )
        })
        .collect();
    sizes.sort();
    assert_eq!(sizes, [(360, 275), (520, 670)]);
}
