//! Projekte öffnen (eigene Projektdatei, Schnitte aus offenen Formaten, Projektdatei des
//! Referenzprogramms) und mitgelieferte Vorlagen.

use gs_export::dxf_read::read_dxf;
use gs_export::pattern::{hpgl_to_dxf, pdf_to_dxf};
use gs_export::pattern_import::project_from_pattern;
use gs_export::ref_project::project_from_ref;
use gs_export::rul::read_rul;
use gs_model::presets;
use gs_model::{Project, parse_project};
use std::path::Path;

/// Mitgelieferte Vorlagen: (Kennung, Beschreibung).
pub const TEMPLATES: [(&str, &str); 12] = [
    ("tshirt", "T-Shirt"),
    ("tshirt_gradiert", "T-Shirt mit Größensatz 34 bis 46"),
    ("hemd", "Hemd mit Knopfleiste"),
    ("jacke", "Jacke mit Reißverschluss"),
    ("rock", "Rock"),
    ("rock_gummizug", "Rock mit Gummizug"),
    ("rock_kraeuseln", "Rock mit Kräuselung"),
    ("rock_reissverschluss", "Rock mit Reißverschluss"),
    ("hoodie", "Kapuzenpullover mit Kängurutasche"),
    ("hose", "Lange Hose aus Denim"),
    ("lagen", "Zwei T-Shirts übereinander (Lagentest)"),
    ("leer", "Leeres Projekt"),
];

pub fn template(id: &str) -> Result<Project, String> {
    Ok(match id {
        "tshirt" => presets::tshirt_project(),
        "tshirt_gradiert" => presets::tshirt_graded(),
        "hemd" => presets::shirt_project(),
        "jacke" => presets::jacket_project(),
        "rock" => presets::skirt_project(),
        "rock_gummizug" => presets::elastic_skirt_project(),
        "rock_kraeuseln" => presets::gathered_skirt_project(),
        "rock_reissverschluss" => presets::skirt_zipper_project(),
        "hoodie" => presets::hoodie_project(),
        "hose" => presets::trousers_project(),
        "lagen" => presets::layered_tshirts("jersey", "42", 1),
        "leer" => presets::empty_project(),
        _ => {
            return Err(format!(
                "Unbekannte Vorlage „{id}“. Vorhanden: {}",
                TEMPLATES.map(|t| t.0).join(", ")
            ));
        }
    })
}

fn ext_is(path: &Path, list: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| list.iter().any(|l| e.eq_ignore_ascii_case(l)))
}

/// Liest ein Projekt. Liefert das Projekt, ob es eine eigene Projektdatei ist (dann
/// speichert „Speichern“ dorthin) und Hinweise zum Import.
pub fn open_project_file(path: &Path) -> Result<(Project, bool, Vec<String>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().trim_end_matches(".garment").to_string())
        .unwrap_or_default();
    if ext_is(path, &["json"]) {
        let text = String::from_utf8_lossy(&bytes);
        return parse_project(&text)
            .map(|p| (p, true, vec![]))
            .map_err(|e| e.to_string());
    }
    if ext_is(path, &["zprj", "zpac"]) {
        let (p, notes) = project_from_ref(&bytes, &name)?;
        return Ok((p, false, notes));
    }
    let pattern = if ext_is(path, &["plt", "hpgl"]) {
        hpgl_to_dxf(&String::from_utf8_lossy(&bytes)).and_then(|d| read_dxf(&d))?
    } else if ext_is(path, &["pdf", "ai"]) {
        pdf_to_dxf(&bytes).and_then(|d| read_dxf(&d))?
    } else if ext_is(path, &["dxf"]) {
        read_dxf(&bytes)?
    } else {
        return Err(format!(
            "Unbekanntes Format: {} (erwartet .garment.json, .dxf, .plt, .pdf, .ai, .zprj, .zpac)",
            path.display()
        ));
    };
    let mut notes = Vec::new();
    let rul = ["rul", "RUL"]
        .iter()
        .map(|e| path.with_extension(e))
        .find(|p| p.exists())
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| match read_rul(&String::from_utf8_lossy(&b)) {
            Ok(t) => {
                notes.push("Gradiertabelle (.rul) gelesen".to_string());
                Some(t)
            }
            Err(e) => {
                notes.push(format!("Gradiertabelle übergangen: {e}"));
                None
            }
        });
    let (p, more) = project_from_pattern(&pattern, rul.as_ref(), &name);
    notes.extend(more);
    Ok((p, false, notes))
}
