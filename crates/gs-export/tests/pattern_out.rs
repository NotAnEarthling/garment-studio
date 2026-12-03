use gs_export::pattern::{
    PatternOptions, PdfPaper, pattern_sheet, write_dxf, write_pdf, write_svg,
};
use gs_model::presets::{skirt_project, tshirt_graded};

fn all_sizes() -> PatternOptions {
    PatternOptions {
        sizes: (0..7).collect(),
        ..Default::default()
    }
}

#[test]
fn dxf_hat_ebenen_bloecke_und_alle_groessen() {
    let sheet = pattern_sheet(&tshirt_graded(), &all_sizes());
    let dxf = write_dxf(&sheet);
    let text: String = dxf.iter().map(|&b| b as char).collect();
    assert!(text.starts_with("  0\r\nSECTION"));
    assert!(text.trim_end().ends_with("EOF"));
    // 4 Teile × 7 Größen
    assert_eq!(text.matches("\r\nINSERT\r\n").count(), 28);
    assert_eq!(text.matches("\r\nBLOCK\r\n").count(), 28);
    for layer in ["1", "4", "7", "14"] {
        assert!(
            text.contains(&format!("  8\r\n{layer}\r\n")),
            "Ebene {layer} fehlt"
        );
    }
    // Umlaute in Windows-1252
    assert!(
        dxf.windows(2).any(|w| w == [b'R', 0xfc]),
        "Rückenteil nicht in cp1252"
    );
    assert!(text.contains("Size: 46"));
}

#[test]
fn pdf_ist_gueltig_und_kachelt_auf_a4() {
    let sheet = pattern_sheet(&skirt_project(), &PatternOptions::default());
    for paper in [PdfPaper::A4Tiles, PdfPaper::Plotter] {
        let pdf = write_pdf(&sheet, paper);
        assert!(pdf.starts_with(b"%PDF-1.4"));
        // Latin-1 lesen: ein Zeichen je Byte, damit Versätze stimmen
        let text: String = pdf
            .iter()
            .map(|&b| if b < 128 { b as char } else { '?' })
            .collect();
        // Querverweise zeigen auf die Objekte
        let start: usize = text
            .rsplit("startxref\n")
            .next()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(pdf[start..].starts_with(b"xref"));
        let pages = text.matches("/Type /Page ").count();
        if paper == PdfPaper::A4Tiles {
            assert!(pages >= 4, "{pages} Seiten");
            assert!(text.contains("Blatt A1"));
        } else {
            assert_eq!(pages, 1);
        }
        let xref = &text[start..];
        for line in xref.lines().skip(3).take_while(|l| l.ends_with(" n ")) {
            let off: usize = line[..10].parse().unwrap();
            assert_eq!(text[off..].split_whitespace().nth(2), Some("obj"));
        }
    }
}

#[test]
fn svg_in_millimetern() {
    let sheet = pattern_sheet(&tshirt_graded(), &all_sizes());
    let svg = write_svg(&sheet);
    assert!(svg.contains(&format!("width=\"{:.1}mm\"", sheet.width + 20.0)));
    assert_eq!(svg.matches("<g ").count(), 4);
    assert_eq!(svg.matches("<g ").count(), svg.matches("</g>").count());
    assert!(svg.contains("Vorderteil"));
}
