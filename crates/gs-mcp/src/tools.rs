//! Die Werkzeuge: Beschreibung (JSON-Schema) und Ausführung gegen einen [`Host`].

use crate::files::{TEMPLATES, open_project_file, template};
use crate::host::{Host, View, rest_motion};
use gs_avatar::human::{Figure, HumanParams, Measure, Pose, SizeSystem};
use gs_export::obj::{ObjUnit, write_garment_obj};
use gs_export::pattern::{
    PatternOptions, PdfPaper, pattern_sheet, write_dxf, write_dxf_aama, write_hpgl, write_pdf,
    write_svg,
};
use gs_export::{ExportOptions, export_garment_glb};
use gs_model::{Command, Seam, SeamDirection, SeamSide, serialize_project};
use gs_render::OrbitCamera;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Ergebnis eines Werkzeugs (MCP `CallToolResult`).
pub struct ToolResult {
    pub content: Vec<Value>,
    pub is_error: bool,
}

impl ToolResult {
    pub fn text(t: impl Into<String>) -> Self {
        Self {
            content: vec![json!({"type": "text", "text": t.into()})],
            is_error: false,
        }
    }
    pub fn json(v: &Value) -> Self {
        Self::text(serde_json::to_string_pretty(v).unwrap_or_default())
    }
    pub fn error(t: impl Into<String>) -> Self {
        Self {
            is_error: true,
            ..Self::text(t)
        }
    }
    pub fn to_value(&self) -> Value {
        json!({"content": self.content, "isError": self.is_error})
    }
}

type R = Result<ToolResult, String>;

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        },
    })
}

const VIEWS: [&str; 7] = [
    "vorn", "schraeg", "seite", "hinten", "oben", "schulter", "huefte",
];

const EXPORT_FORMATS: [&str; 11] = [
    "projekt",
    "glb",
    "obj",
    "fbx",
    "usda",
    "dxf",
    "dxf_aama",
    "plt",
    "pdf_a4",
    "pdf_plotter",
    "svg",
];

fn figure_ids() -> [(&'static str, Figure); 5] {
    [
        ("frau", Figure::Woman),
        ("frau_44", Figure::WomanCurvy),
        ("mann", Figure::Man),
        ("mann_56", Figure::ManStrong),
        ("kind", Figure::Child),
    ]
}

fn pose_ids() -> [(&'static str, Pose); 7] {
    [
        ("a_pose", Pose::APose),
        ("t_pose", Pose::TPose),
        ("stehen", Pose::Relaxed),
        ("gehen", Pose::Walking),
        ("haende_huefte", Pose::HandsOnHips),
        ("sitzen", Pose::Sitting),
        ("radfahren", Pose::Cycling),
    ]
}

/// Alle Werkzeuge mit Beschreibung und Eingabeschema.
pub fn list() -> Vec<Value> {
    let figures: Vec<&str> = figure_ids().iter().map(|f| f.0).collect();
    let poses: Vec<&str> = pose_ids().iter().map(|p| p.0).collect();
    let templates: Vec<&str> = TEMPLATES.iter().map(|t| t.0).collect();
    vec![
        tool(
            "status",
            "Überblick: Projekt (Teile mit Stoff, Lage und Zustand, Nähte, Größen), Figur, \
             Simulation (Zeit, Rechenweg, Kennzahlen) und ob das Studio ohne Fenster oder in der \
             laufenden App arbeitet.",
            json!({}),
            &[],
        ),
        tool(
            "katalog",
            "Listet, was es zur Auswahl gibt: Vorlagen, Stoffe der Bibliothek (Kennung, Name, \
             Kennwerte), Grundfiguren, Posen, Körpermaße, Konfektionsgrößen, Kameraansichten und \
             Exportformate.",
            json!({}),
            &[],
        ),
        tool(
            "projekt_neu",
            "Beginnt ein neues Projekt aus einer mitgelieferten Vorlage (verwirft das aktuelle \
             Projekt, Rückgängig geht nicht über diesen Schritt hinaus).",
            json!({"vorlage": {"type": "string", "enum": templates}}),
            &["vorlage"],
        ),
        tool(
            "projekt_oeffnen",
            "Öffnet ein Projekt von der Platte: eigene Projektdatei (.garment.json), Schnitt aus \
             DXF-AAMA/ASTM (mit gleichnamiger .rul als Größensatz), PLT/HPGL, PDF/AI oder eine \
             Projektdatei des Referenzprogramms (.zprj/.zpac). Pfade gelten auf dem Rechner, auf \
             dem der Server läuft.",
            json!({"pfad": {"type": "string"}}),
            &["pfad"],
        ),
        tool(
            "projekt_speichern",
            "Speichert das Projekt als .garment.json. Ohne Pfad an den zuletzt benutzten Ort.",
            json!({"pfad": {"type": "string"}}),
            &[],
        ),
        tool(
            "projekt_lesen",
            "Liefert das Projekt als JSON im Format der Projektdatei (alle Größen), oder nur ein \
             Teil, eine Naht oder einen Stoff. Die Kennungen und Kantennummern daraus braucht man \
             für `befehle`.",
            json!({
                "teil": {"type": "string", "description": "Kennung eines Teils"},
                "naht": {"type": "string", "description": "Kennung einer Naht"},
                "stoff": {"type": "string", "description": "Kennung eines Stoffs im Projekt"},
            }),
            &[],
        ),
        tool(
            "befehle",
            "Führt Bearbeitungsbefehle der Reihe nach aus, genau wie die Oberfläche (jeder ist \
             einzeln rückgängig zu machen). Ein Befehl ist JSON mit dem Befehlsnamen außen und \
             den Feldern in camelCase wie in der Projektdatei, z. B. \
             {\"SetPieceFabric\": {\"id\": \"front\", \"fabricId\": \"denim\"}}, \
             {\"MovePoint\": {\"id\": \"front\", \"index\": 2, \"x\": 120, \"y\": 40}}, \
             {\"SetLayer\": {\"id\": \"front\", \"layer\": 1}}, \
             {\"SetQuality\": {\"resolution\": 10, \"substeps\": 60}}, \
             {\"AddDart\": {\"id\": \"front\", \"edge\": 1, \"fraction\": 0.5, \"width\": 20, \
             \"depth\": 90, \"seamId\": \"abn1\"}}, {\"RemovePiece\": \"sleeve-l\"}. Weitere: \
             AddPiece, RenamePiece, SetPlacement, SetResolution, SetGrain, SetFabric, AddFabric, \
             MoveOnSheet, TranslatePiece, SetPointKind, InsertPoint, DeletePoint, AddSeam, \
             RemoveSeam, SetSeamDirection, SetSim, SetPieceState, AddInternalLine, \
             RemoveInternalLine, SetFoldAngle, AddInternalShape, RemoveInternalShape, \
             SetShapeHole, AddPin, RemovePin, ClearPins, SetTrim, RemoveTrim, SetHandles, \
             SetSeamAllowance, SetEdgeAllowance, MirrorPiece, DuplicateMirrored, Unfold, \
             AddElastic, SetElastic, RemoveElastic, AddInterfacing, SetInterfacing, \
             RemoveInterfacing, SetGrading, SetActiveSize, SetGrade, AutoGrade, \
             AddPleats ({\"id\", \"start\", \"end\", \"left\", \"count\", \"depth\", \"spacing\", \
             \"tackStart\", \"boxed\"}: Messer- oder Kellerfalten), SpreadFan ({\"id\", \"start\", \"end\", \"left\", \
             \"amount\"}: Fülle auffächern), SetSteam ({\"pieceId\", \"steam\": {\"id\", \"at\", \
             \"radius\", \"hardness\", \"amount\"}}: Dampf, negativ schrumpft), RemoveSteam, \
             SetDistress ({\"pieceId\", \"distress\": {\"id\", \"kind\": hole|destroyed|abrasion|ladder|fray, \
             \"at\", \"size\": [b, h], \"rotation\", \"amount\" 0..1, \"seed\", \"runs\"}}: Distressing, schwächt den Stoff; \
             fray an der Kante), RemoveDistress ({\"pieceId\", \"id\"}), SetSim mit \"tearing\": true \
             (Stoff reißt bei Überdehnung, Grenze Fabric.tearStrain), \
             SetFilling ({\"pieceId\", \"filling\": {\"partner\", \"kind\": {\"type\": \"down\", \
             \"fillPower\"} oder {\"type\": \"batting\", \"thickness\"}, \"weight\"}}: Daunen- oder \
             Vliesfüllung zwischen zwei Lagen, Gewicht in g/m²), \
             SetTrim mit {\"Tack\": {\"id\", \"aPiece\", \"aAt\", \"bPiece\", \"bAt\", \"length\", \
             \"strength\"}} (Heftstich), SetTrim mit {\"HookLoop\": {\"id\", \"hookPiece\", \
             \"hookStart\", \"hookEnd\", \"loopPiece\", \"loopStart\", \"loopEnd\", \"width\", \
             \"fastened\"}} (Klettverschluss, Bänder in gleicher Richtung), SetTrim mit {\"Piping\": {\"id\", \
             \"side\", \"diameter\", \"color\", \"caps\"}} (Paspel an einer Kante), SetTrim mit {\"Lacing\": {\"id\", \"eyelets\": [{\"pieceId\", \
             \"at\"}], \"cord\", \"gap\", \"color\", \"eyeletColor\"}} (Schnürung durch Ösen, \
             angezogen auf Reihenabstand gap), \
             SetMeasure ({\"id\", \"name\", \"a\": {\"pieceId\", \"edge\", \"t\"}, \"b\", \
             \"kind\": \"straight\"|\"along\"}: Maßpunkt), RemoveMeasure, \
             SaveColorway ({\"id\", \"name\"}: aktuelle Farben als Variante), ApplyColorway, \
             RemoveColorway, SetUv ({\"pieceId\", \"uv\": {\"offset\": [u, v], \"rotation\", \
             \"scale\"}}: UV-Lage, ohne uv automatisch), \
             SetAnimation ([{\"time\": s, \"pose\": \"APose\"|\"TPose\"|\"Relaxed\"|\"Walking\"|\"HandsOnHips\"}]: \
             Haltungen der Figur zu Zeitpunkten, leer = keine Animation), \
             ScalePiece ({\"id\", \"sx\", \"sy\"}: Teil um seine Mitte strecken, 0,5–2), \
             SetBomPrice ({\"key\", \"price\": €/Einheit oder null}: Preis einer Stücklistenzeile), \
             CutPiece ({\"id\", \"lineId\", \"newId\", \"seamId\"}: Schneiden und Nähen an einer \
             Innenlinie), TraceArea ({\"id\", \"at\": [x, y], \"newId\"}: Fläche nachzeichnen), \
             TraceLines ({\"id\", \"edges\": [..], \"lines\": [..], \"newId\", \"asShape\"}: \
             gewählte Kanten/Innenlinien als Teil oder Innenform). \
             Längen in mm. \
             Bei einem Fehler werden mit `alles_oder_nichts` (Vorgabe) alle Befehle dieses \
             Aufrufs zurückgenommen.",
            json!({
                "befehle": {"type": "array", "items": {"type": ["object", "string"]}},
                "alles_oder_nichts": {"type": "boolean", "default": true},
            }),
            &["befehle"],
        ),
        tool(
            "rueckgaengig",
            "Nimmt Bearbeitungsschritte zurück.",
            json!({"schritte": {"type": "integer", "minimum": 1, "default": 1}}),
            &[],
        ),
        tool(
            "wiederholen",
            "Stellt zurückgenommene Schritte wieder her.",
            json!({"schritte": {"type": "integer", "minimum": 1, "default": 1}}),
            &[],
        ),
        tool(
            "stoff_setzen",
            "Gibt Teilen einen Stoff. Stoffe aus der Bibliothek (siehe `katalog`) werden dabei \
             ins Projekt übernommen.",
            json!({
                "stoff": {"type": "string", "description": "Kennung, z. B. jersey, denim, silk"},
                "teile": {"type": "array", "items": {"type": "string"},
                          "description": "Kennungen der Teile; leer oder fehlend = alle Teile"},
            }),
            &["stoff"],
        ),
        tool(
            "naht_setzen",
            "Vernäht zwei Kanten (oder Abschnitte davon). Kanten zählen ab 0: Kante i läuft \
             von Konturpunkt i zu i+1.",
            json!({
                "id": {"type": "string", "description": "Kennung der neuen Naht (sonst automatisch)"},
                "a": {"$ref": "#/$defs/seite"},
                "b": {"$ref": "#/$defs/seite"},
                "gleiche_richtung": {"type": "boolean", "default": false,
                    "description": "Seiten laufen in dieselbe Richtung (Normalfall: gegeneinander)"},
            }),
            &["a", "b"],
        ),
        tool(
            "figur_setzen",
            "Wählt oder verändert die Menschenfigur. Ohne `grundfigur` wird die aktuelle Figur \
             angepasst. Liegt schon simulierter Stoff auf der Figur, folgt er ihr. Sitzen und \
             Radfahren werden zuerst in der A-Pose angezogen, dann wechselt die Figur samt Stuhl \
             bzw. Fahrrad in die Haltung.",
            json!({
                "grundfigur": {"type": "string", "enum": figures},
                "pose": {"type": "string", "enum": poses},
                "groesse": {"type": "integer",
                    "description": "Konfektionsgröße im Größensystem der Figur (Damen 34–54, Herren 44–64, Kinder 98–176)"},
                "masse": {"type": "object", "additionalProperties": {"type": "number"},
                    "description": "Körpermaße in cm, z. B. {\"Bust\": 92, \"Height\": 172}; Namen siehe `katalog`"},
                "requisit": {"type": "boolean", "default": true,
                    "description": "Stuhl bzw. Fahrrad zur Pose als Kollisionskörper"},
            }),
            &[],
        ),
        tool(
            "figur_laden",
            "Lädt eine Figur aus einer Datei (OBJ, GLB/glTF, FBX, DAE, VRM, USD …).",
            json!({"pfad": {"type": "string"}}),
            &["pfad"],
        ),
        tool(
            "simulieren",
            "Rechnet die Simulation weiter. Mit `bilder` genau so viele Bilder zu 1/60 s, sonst \
             bis der Stoff zur Ruhe kommt (höchstens `max_sekunden` simulierte Zeit). Änderungen \
             am Projekt werden vorher übernommen.",
            json!({
                "bilder": {"type": "integer", "minimum": 1},
                "max_sekunden": {"type": "number", "default": 15},
                "rechenweg": {"type": "string", "enum": ["gpu", "cpu"],
                    "description": "cpu rechnet bitgleich wiederholbar, gpu schneller"},
            }),
            &[],
        ),
        tool(
            "simulation_zuruecksetzen",
            "Verwirft den simulierten Stoff; beim nächsten Simulieren wird er neu um die Figur \
             gelegt und vernäht.",
            json!({}),
            &[],
        ),
        tool(
            "kennzahlen",
            "Kennzahlen der Simulation: Nahtabstand, Dehnung, Punkte in der Figur, kleinster \
             Abstand zur Figur, Bewegung der letzten Bilder.",
            json!({}),
            &[],
        ),
        tool(
            "bild",
            "Rendert die 3D-Ansicht als PNG und gibt es zurück (optional zusätzlich als Datei).",
            json!({
                "ansicht": {"type": "string", "enum": VIEWS, "default": "schraeg"},
                "breite": {"type": "integer", "minimum": 64, "maximum": 4096, "default": 800},
                "hoehe": {"type": "integer", "minimum": 64, "maximum": 4096, "default": 1000},
                "figur": {"type": "boolean", "default": true, "description": "Figur zeigen"},
                "drehung": {"type": "number", "description": "eigene Kamera: Drehung um die Hochachse in Grad (0 = von vorn)"},
                "neigung": {"type": "number", "description": "Grad, positiv = von oben"},
                "abstand": {"type": "number", "description": "m"},
                "ziel": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3,
                    "description": "Blickpunkt in m (y oben)"},
                "pfad": {"type": "string", "description": "zusätzlich als PNG speichern"},
            }),
            &[],
        ),
        tool(
            "karte",
            "Auswertungskarte des simulierten Stoffs: dehnung (gegenüber der Ruhelänge, je \
             Fadenrichtung), spannung (kPa), passform (eng / nicht tragbar aus Druck und \
             Spannung an der Figur) oder druck (kPa auf die Figur). Liefert Zahlen gesamt und \
             je Teil und, wenn gewünscht, ein eingefärbtes Bild.",
            json!({
                "art": {"type": "string", "enum": ["dehnung", "spannung", "passform", "druck"]},
                "bild": {"type": "boolean", "default": true},
                "ansicht": {"type": "string", "enum": VIEWS, "default": "schraeg"},
                "breite": {"type": "integer", "minimum": 64, "maximum": 4096, "default": 800},
                "hoehe": {"type": "integer", "minimum": 64, "maximum": 4096, "default": 1000},
                "richtungen": {"type": "array",
                    "items": {"type": "string", "enum": ["kette", "schuss", "schraeg_rechts", "schraeg_links"]},
                    "description": "Dehnung: nur diese Fadenrichtungen (Vorgabe alle)"},
                "skala_max": {"type": "number",
                    "description": "oberes Ende der Farbskala: Dehnung in % (Vorgabe 20), Spannung in kPa (100), Druck in kPa (5)"},
                "stufen": {"type": "boolean", "default": false, "description": "Farben in Stufen statt fließend"},
                "pfad": {"type": "string", "description": "Bild zusätzlich als PNG speichern"},
            }),
            &["art"],
        ),
        tool(
            "exportieren",
            "Schreibt eine Datei: projekt (.garment.json), simulierte Kleidung als glb (mit \
             Skin-Gewichten der Figur), obj (+ .mtl), fbx (binär), usda, oder den Schnitt als \
             dxf, dxf_aama (+ .rul), plt, pdf_a4 (Kacheln), pdf_plotter oder svg.",
            json!({
                "format": {"type": "string", "enum": EXPORT_FORMATS},
                "pfad": {"type": "string"},
                "einheit": {"type": "string", "enum": ["mm", "cm", "m", "zoll"], "default": "mm",
                    "description": "für obj, fbx, usda"},
                "alle_groessen": {"type": "boolean", "default": false,
                    "description": "Schnitt: alle Größen des Größensatzes ausgeben"},
                "nahtzugabe": {"type": "boolean", "default": true,
                    "description": "Schnitt: Schnittkante mit Nahtzugabe zeichnen"},
            }),
            &["format", "pfad"],
        ),
    ]
    .into_iter()
    .map(|mut t| {
        if t["name"] == "naht_setzen" {
            t["inputSchema"]["$defs"] = json!({"seite": {
                "type": "object",
                "properties": {
                    "teil": {"type": "string"},
                    "kante": {"type": "integer", "minimum": 0},
                    "von": {"type": "number", "minimum": 0, "maximum": 1, "default": 0},
                    "bis": {"type": "number", "minimum": 0, "maximum": 1, "default": 1},
                },
                "required": ["teil", "kante"],
            }});
        }
        t
    })
    .collect()
}

/// Hinweise für das Sprachmodell.
pub fn instructions() -> String {
    "Garment Studio ist ein Programm für 3D-Kleidung: 2D-Schnittteile werden vernäht und auf \
     einer Figur simuliert. Üblicher Ablauf: `status` oder `katalog` lesen, `projekt_neu` bzw. \
     `projekt_oeffnen`, mit `stoff_setzen`, `naht_setzen`, `figur_setzen` oder `befehle` \
     ändern, `simulieren` (ohne `bilder` bis zur Ruhe), dann `bild` ansehen, `kennzahlen` \
     prüfen und `exportieren`. Längen im Schnitt in mm, in 3D in m. Mit dem Rechenweg cpu ist \
     jede Simulation bitgleich wiederholbar."
        .into()
}

fn s<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str)
}

fn path_arg(a: &Value, k: &str) -> Result<PathBuf, String> {
    s(a, k)
        .filter(|p| !p.trim().is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| format!("`{k}` fehlt"))
}

/// Führt ein Werkzeug aus. Fehler kommen als Ergebnis mit `isError`.
pub fn call(host: &mut dyn Host, name: &str, args: &Value) -> ToolResult {
    let args = if args.is_null() { &json!({}) } else { args };
    let r = match name {
        "status" => status(host),
        "katalog" => catalog(),
        "projekt_neu" => new_project(host, args),
        "projekt_oeffnen" => open_project(host, args),
        "projekt_speichern" => save_project(host, args),
        "projekt_lesen" => read_project(host, args),
        "befehle" => commands(host, args),
        "rueckgaengig" | "wiederholen" => undo_redo(host, args, name == "rueckgaengig"),
        "stoff_setzen" => set_fabric(host, args),
        "naht_setzen" => add_seam(host, args),
        "figur_setzen" => set_figure(host, args),
        "figur_laden" => path_arg(args, "pfad")
            .and_then(|p| host.load_figure(&p))
            .map(ToolResult::text),
        "simulieren" => simulate(host, args),
        "simulation_zuruecksetzen" => {
            host.reset_simulation();
            Ok(ToolResult::text(
                "Simulation verworfen; der Stoff wird beim nächsten Simulieren neu angelegt.",
            ))
        }
        "kennzahlen" => metrics(host),
        "bild" => picture(host, args),
        "karte" => crate::maps::map_tool(host, args),
        "exportieren" => export(host, args),
        _ => Err(format!("Unbekanntes Werkzeug: {name}")),
    };
    r.unwrap_or_else(ToolResult::error)
}

fn status(host: &mut dyn Host) -> R {
    let p = host.history().present().clone();
    let sizes = p.grading.as_ref().map(|g| {
        json!({
            "groessen": g.sizes.iter().map(|s| s.name.clone()).collect::<Vec<_>>(),
            "aktiv": g.active_name(),
        })
    });
    let pieces: Vec<Value> = p
        .pieces
        .iter()
        .map(|pc| {
            json!({
                "id": pc.id, "name": pc.name, "stoff": pc.fabric_id, "lage": pc.layer,
                "zustand": format!("{:?}", pc.state), "punkte": pc.outline.len(),
            })
        })
        .collect();
    let fig = host.figure();
    let mut out = json!({
        "modus": host.mode(),
        "datei": host.file_path().map(|p| p.display().to_string()),
        "projekt": {
            "name": p.name,
            "teile": pieces,
            "naehte": p.seams.len(),
            "stoffe": p.fabrics.iter().map(|f| f.id.clone()).collect::<Vec<_>>(),
            "groessensatz": sizes,
            "rueckgaengig_moeglich": host.history().can_undo(),
        },
        "figur": {
            "name": fig.name,
            "pose": fig.params.as_ref().map(|p| p.pose.label()),
            "requisit": fig.prop,
            "wird_in_a_pose_angezogen": fig.dressing,
        },
    });
    let snap = host.snapshot()?;
    let m = gs_sim::metrics(snap.setup, &snap.x, snap.sdf);
    out["simulation"] = json!({
        "zeit_s": round(snap.time as f64, 2),
        "rechenweg": snap.backend,
        "punkte": snap.setup.count,
        "aktuell": snap.current,
        "naht_mittel_mm": round(m.seam_mean as f64 * 1000.0, 2),
        "dehnung_mittel_prozent": round(m.strain_mean as f64 * 100.0, 2),
        "punkte_in_figur": m.inside,
    });
    Ok(ToolResult::json(&out))
}

fn round(x: f64, digits: i32) -> f64 {
    let f = 10f64.powi(digits);
    (x * f).round() / f
}

fn catalog() -> R {
    let fabrics: Vec<Value> = gs_model::presets::fabrics()
        .iter()
        .map(|f| {
            json!({
                "id": f.id, "name": f.name, "g_m2": f.density,
                "zug_kette_n_m": f.stretch_warp, "zug_schuss_n_m": f.stretch_weft,
                "biegung_kette_uNm": f.bend_warp, "dicke_mm": f.thickness,
            })
        })
        .collect();
    let sizes: Vec<Value> = SizeSystem::ALL
        .iter()
        .map(|s| {
            json!({
                "system": s.label(),
                "groessen": s.table().iter().map(|r| r.size).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(ToolResult::json(&json!({
        "vorlagen": TEMPLATES.iter().map(|(id, d)| json!({"id": id, "name": d})).collect::<Vec<_>>(),
        "stoffe": fabrics,
        "grundfiguren": figure_ids().iter().map(|(id, f)| json!({"id": id, "name": f.label()})).collect::<Vec<_>>(),
        "posen": pose_ids().iter().map(|(id, p)| json!({"id": id, "name": p.label()})).collect::<Vec<_>>(),
        "koerpermasse": Measure::ALL.iter().map(|m| {
            let (lo, hi) = m.range_cm();
            json!({"id": serde_json::to_value(m).unwrap_or_default(), "name": m.label(), "von_cm": lo, "bis_cm": hi})
        }).collect::<Vec<_>>(),
        "konfektionsgroessen": sizes,
        "ansichten": VIEWS,
        "exportformate": EXPORT_FORMATS,
    })))
}

fn new_project(host: &mut dyn Host, a: &Value) -> R {
    let id = s(a, "vorlage").ok_or("`vorlage` fehlt")?;
    let p = template(id)?;
    let msg = format!("Neues Projekt „{}“ mit {} Teilen", p.name, p.pieces.len());
    host.open(p, None);
    Ok(ToolResult::text(msg))
}

fn open_project(host: &mut dyn Host, a: &Value) -> R {
    let path = path_arg(a, "pfad")?;
    let (p, own, notes) = open_project_file(&path)?;
    let mut msg = format!(
        "Geöffnet: {} ({} Teile, {} Nähte)",
        path.display(),
        p.pieces.len(),
        p.seams.len()
    );
    if !notes.is_empty() {
        msg.push_str(" – ");
        msg.push_str(&notes.join("; "));
    }
    host.open(p, own.then_some(path));
    Ok(ToolResult::text(msg))
}

fn write_file(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, data).map_err(|e| format!("{}: {e}", path.display()))
}

fn save_project(host: &mut dyn Host, a: &Value) -> R {
    let path = match s(a, "pfad") {
        Some(p) => PathBuf::from(p),
        None => host
            .file_path()
            .ok_or("Kein Pfad: das Projekt wurde noch nie gespeichert")?,
    };
    write_file(
        &path,
        serialize_project(host.history().present()).as_bytes(),
    )?;
    host.set_file_path(path.clone());
    Ok(ToolResult::text(format!("Gespeichert: {}", path.display())))
}

fn read_project(host: &mut dyn Host, a: &Value) -> R {
    let p = host.history().present();
    let v = if let Some(id) = s(a, "teil") {
        let pc = p
            .pieces
            .iter()
            .find(|x| x.id == id)
            .ok_or_else(|| format!("Kein Teil „{id}“"))?;
        let mut v = serde_json::to_value(pc).map_err(|e| e.to_string())?;
        // Kantenlängen helfen beim Nähen
        v["kantenlaengenMm"] = json!(
            (0..pc.outline.len())
                .map(|e| round(gs_model::geometry::edge_length(&pc.outline, e), 1))
                .collect::<Vec<_>>()
        );
        v
    } else if let Some(id) = s(a, "naht") {
        let sm = p
            .seams
            .iter()
            .find(|x| x.id == id)
            .ok_or_else(|| format!("Keine Naht „{id}“"))?;
        serde_json::to_value(sm).map_err(|e| e.to_string())?
    } else if let Some(id) = s(a, "stoff") {
        let f = p
            .fabrics
            .iter()
            .find(|x| x.id == id)
            .ok_or_else(|| format!("Kein Stoff „{id}“ im Projekt"))?;
        serde_json::to_value(f).map_err(|e| e.to_string())?
    } else {
        serde_json::to_value(p).map_err(|e| e.to_string())?
    };
    Ok(ToolResult::json(&v))
}

fn parse_command(v: &Value) -> Result<Command, String> {
    serde_json::from_value(v.clone()).map_err(|e| format!("{e} in {v}"))
}

/// Wendet Befehle an; bei einem Fehler optional alle dieses Aufrufs zurücknehmen.
fn apply_all(host: &mut dyn Host, cmds: &[Command], atomic: bool) -> Result<usize, String> {
    for (i, c) in cmds.iter().enumerate() {
        if let Err(e) = host.apply(c) {
            if atomic {
                for _ in 0..i {
                    host.undo();
                }
                return Err(format!(
                    "Befehl {} von {} fehlgeschlagen: {e}. Alle Befehle dieses Aufrufs wurden zurückgenommen.",
                    i + 1,
                    cmds.len()
                ));
            }
            return Err(format!(
                "Befehl {} von {} fehlgeschlagen: {e}. Die {i} Befehle davor gelten.",
                i + 1,
                cmds.len()
            ));
        }
    }
    Ok(cmds.len())
}

fn commands(host: &mut dyn Host, a: &Value) -> R {
    let list = a
        .get("befehle")
        .and_then(Value::as_array)
        .ok_or("`befehle` muss eine Liste sein")?;
    let cmds = list
        .iter()
        .enumerate()
        .map(|(i, v)| parse_command(v).map_err(|e| format!("Befehl {}: {e}", i + 1)))
        .collect::<Result<Vec<_>, _>>()?;
    let atomic = a
        .get("alles_oder_nichts")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let n = apply_all(host, &cmds, atomic)?;
    Ok(ToolResult::text(format!(
        "{n} Befehl{} ausgeführt.",
        if n == 1 { "" } else { "e" }
    )))
}

fn undo_redo(host: &mut dyn Host, a: &Value, undo: bool) -> R {
    let n = a
        .get("schritte")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(1);
    let mut done = 0;
    for _ in 0..n {
        let ok = if undo { host.undo() } else { host.redo() };
        if !ok {
            break;
        }
        done += 1;
    }
    Ok(ToolResult::text(format!(
        "{done} Schritt{} {}.",
        if done == 1 { "" } else { "e" },
        if undo {
            "zurückgenommen"
        } else {
            "wiederhergestellt"
        }
    )))
}

fn set_fabric(host: &mut dyn Host, a: &Value) -> R {
    let id = s(a, "stoff").ok_or("`stoff` fehlt")?;
    let p = host.history().present().clone();
    let mut cmds = Vec::new();
    if !p.fabrics.iter().any(|f| f.id == id) {
        let f = gs_model::presets::fabrics()
            .into_iter()
            .find(|f| f.id == id)
            .ok_or_else(|| {
                format!("Stoff „{id}“ gibt es weder im Projekt noch in der Bibliothek")
            })?;
        cmds.push(Command::AddFabric(f));
    }
    let wanted: Vec<String> = a
        .get("teile")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let ids: Vec<String> = if wanted.is_empty() {
        p.pieces.iter().map(|pc| pc.id.clone()).collect()
    } else {
        wanted
    };
    for pid in &ids {
        cmds.push(Command::SetPieceFabric {
            id: pid.clone(),
            fabric_id: id.to_string(),
        });
    }
    apply_all(host, &cmds, true)?;
    Ok(ToolResult::text(format!(
        "Stoff „{id}“ auf {} Teil{}: {}",
        ids.len(),
        if ids.len() == 1 { "" } else { "e" },
        ids.join(", ")
    )))
}

fn seam_side(v: Option<&Value>) -> Result<SeamSide, String> {
    let v = v.ok_or("Seite fehlt")?;
    Ok(SeamSide {
        piece_id: s(v, "teil").ok_or("`teil` fehlt")?.to_string(),
        edge: v
            .get("kante")
            .and_then(Value::as_u64)
            .ok_or("`kante` fehlt")? as usize,
        from: v.get("von").and_then(Value::as_f64).unwrap_or(0.0),
        to: v.get("bis").and_then(Value::as_f64).unwrap_or(1.0),
    })
}

fn add_seam(host: &mut dyn Host, a: &Value) -> R {
    let sa = seam_side(a.get("a"))?;
    let sb = seam_side(a.get("b"))?;
    let p = host.history().present();
    let id = match s(a, "id") {
        Some(id) => id.to_string(),
        None => (1..)
            .map(|i| format!("naht-{i}"))
            .find(|c| !p.seams.iter().any(|sm| &sm.id == c))
            .expect("unendlich viele Namen"),
    };
    let direction = if a
        .get("gleiche_richtung")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        SeamDirection::Same
    } else {
        SeamDirection::Opposite
    };
    let seam = Seam {
        id: id.clone(),
        a: vec![sa],
        b: vec![sb],
        direction,
    };
    let la = gs_model::commands::seam_length(p, &seam.a);
    let lb = gs_model::commands::seam_length(p, &seam.b);
    host.apply(&Command::AddSeam(seam))?;
    Ok(ToolResult::text(format!(
        "Naht „{id}“ angelegt (Seite A {la:.1} mm, Seite B {lb:.1} mm)"
    )))
}

fn set_figure(host: &mut dyn Host, a: &Value) -> R {
    let current = host.figure().params;
    let mut params = match s(a, "grundfigur") {
        Some(id) => {
            let f = figure_ids()
                .into_iter()
                .find(|f| f.0 == id)
                .ok_or_else(|| format!("Unbekannte Grundfigur „{id}“"))?
                .1;
            let mut p = HumanParams::preset(f);
            // Haltung bleibt, wenn keine neue verlangt ist
            if let Some(c) = &current {
                p.pose = c.pose;
            }
            p
        }
        None => current.unwrap_or_default(),
    };
    if let Some(id) = s(a, "pose") {
        params.pose = pose_ids()
            .into_iter()
            .find(|p| p.0 == id)
            .ok_or_else(|| format!("Unbekannte Pose „{id}“"))?
            .1;
    }
    if let Some(size) = a.get("groesse").and_then(Value::as_u64) {
        let system = SizeSystem::for_body(params.gender, params.age);
        let m = system
            .measures(size as u32)
            .ok_or_else(|| format!("Größe {size} gibt es bei {} nicht", system.label()))?;
        params.measurements.extend(m);
    }
    if let Some(m) = a.get("masse").and_then(Value::as_object) {
        for (k, v) in m {
            let which: Measure = serde_json::from_value(json!(k))
                .map_err(|_| format!("Unbekanntes Körpermaß „{k}“ (Namen siehe katalog)"))?;
            let cm = v
                .as_f64()
                .ok_or_else(|| format!("Maß „{k}“ ist keine Zahl"))? as f32;
            let (lo, hi) = which.range_cm();
            if !(lo..=hi).contains(&cm) {
                return Err(format!(
                    "{} muss zwischen {lo} und {hi} cm liegen",
                    which.label()
                ));
            }
            params.measurements.insert(which, cm);
        }
    }
    let with_prop = a.get("requisit").and_then(Value::as_bool).unwrap_or(true);
    host.set_figure(params, with_prop).map(ToolResult::text)
}

/// Bilder je Prüfschritt beim Rechnen bis zur Ruhe (0,25 s).
const REST_CHUNK: usize = 15;
/// Ruhe: kein freier Punkt bewegt sich in einem Prüfschritt um mehr als das (m) …
const REST_MOTION: f32 = 0.001;
/// … und das zweimal hintereinander.
const REST_CHUNKS: usize = 2;

fn simulate(host: &mut dyn Host, a: &Value) -> R {
    let mut notes = Vec::new();
    if let Some(b) = s(a, "rechenweg") {
        notes.push(host.set_backend(b == "gpu")?);
    }
    let t0 = std::time::Instant::now();
    let start = host.snapshot()?.time;
    let mut rest = None;
    if let Some(frames) = a.get("bilder").and_then(Value::as_u64) {
        host.step(frames as usize)?;
    } else {
        let max_s = a
            .get("max_sekunden")
            .and_then(Value::as_f64)
            .unwrap_or(15.0)
            .clamp(0.1, 600.0) as f32;
        let sew = host.history().present().sim.sew_time as f32;
        let mut prev = host.snapshot()?.x;
        let mut calm = 0;
        loop {
            host.step(REST_CHUNK)?;
            let snap = host.snapshot()?;
            let moved = if snap.x.len() == prev.len() {
                rest_motion(&prev, &snap.x)
            } else {
                f32::INFINITY
            };
            let t = snap.time;
            prev = snap.x;
            let dressing = host.figure().dressing;
            calm = if moved < REST_MOTION && t > sew + 0.5 && !dressing {
                calm + 1
            } else {
                0
            };
            if calm >= REST_CHUNKS {
                rest = Some(true);
                break;
            }
            if t - start >= max_s {
                rest = Some(false);
                break;
            }
        }
    }
    let snap = host.snapshot()?;
    let m = gs_sim::metrics(snap.setup, &snap.x, snap.sdf);
    let mut out = json!({
        "zeit_s": round(snap.time as f64, 2),
        "gerechnet_s": round((snap.time - start) as f64, 2),
        "dauer_ms": t0.elapsed().as_millis() as u64,
        "rechenweg": snap.backend,
        "naht_mittel_mm": round(m.seam_mean as f64 * 1000.0, 2),
        "naht_max_mm": round(m.seam_max as f64 * 1000.0, 2),
        "dehnung_mittel_prozent": round(m.strain_mean as f64 * 100.0, 2),
        "punkte_in_figur": m.inside,
    });
    if let Some(r) = rest {
        out["zur_ruhe_gekommen"] = json!(r);
    }
    if !notes.is_empty() {
        out["hinweis"] = json!(notes.join("; "));
    }
    Ok(ToolResult::json(&out))
}

fn metrics(host: &mut dyn Host) -> R {
    let snap = host.snapshot()?;
    let m = gs_sim::metrics(snap.setup, &snap.x, snap.sdf);
    Ok(ToolResult::json(&json!({
        "zeit_s": round(snap.time as f64, 2),
        "aktuell": snap.current,
        "punkte": snap.setup.count,
        "nahtpaare": snap.setup.pairs.len(),
        "naht_mittel_mm": round(m.seam_mean as f64 * 1000.0, 2),
        "naht_max_mm": round(m.seam_max as f64 * 1000.0, 2),
        "dehnung_mittel_prozent": round(m.strain_mean as f64 * 100.0, 2),
        "dehnung_max_prozent": round(m.strain_max as f64 * 100.0, 1),
        "punkte_in_figur": m.inside,
        "kleinster_abstand_zur_figur_mm": round(m.min_body_dist as f64 * 1000.0, 1),
        "tiefster_punkt_m": round(m.min_y as f64, 3),
    })))
}

/// Kamera einer benannten Ansicht (wie in den Ergebnisbildern).
pub fn view_camera(name: &str) -> Result<OrbitCamera, String> {
    use glam::Vec3;
    let base = OrbitCamera::default();
    let body = |yaw: f32, pitch: f32| OrbitCamera {
        target: Vec3::new(0.0, 0.9, 0.0),
        yaw,
        pitch,
        distance: 3.4,
        ..base
    };
    Ok(match name {
        "vorn" => body(0.0, 0.0),
        "schraeg" => body(0.65, 0.12),
        "seite" => body(std::f32::consts::FRAC_PI_2, 0.05),
        "hinten" => body(std::f32::consts::PI, 0.0),
        "oben" => body(0.4, 1.0),
        "schulter" => OrbitCamera {
            target: Vec3::new(0.22, 1.32, 0.0),
            yaw: 0.9,
            pitch: 0.25,
            distance: 0.95,
            ..base
        },
        "huefte" => OrbitCamera {
            target: Vec3::new(0.0, 0.95, 0.0),
            yaw: 0.5,
            pitch: 0.1,
            distance: 1.3,
            ..base
        },
        _ => return Err(format!("Unbekannte Ansicht „{name}“")),
    })
}

/// Kamera und Größe aus den Argumenten von `bild`.
pub fn view_from_args(a: &Value) -> Result<View, String> {
    let mut camera = view_camera(s(a, "ansicht").unwrap_or("schraeg"))?;
    if let Some(d) = a.get("drehung").and_then(Value::as_f64) {
        camera.yaw = (d as f32).to_radians();
    }
    if let Some(d) = a.get("neigung").and_then(Value::as_f64) {
        camera.pitch = (d as f32).to_radians();
    }
    if let Some(d) = a.get("abstand").and_then(Value::as_f64) {
        camera.distance = (d as f32).clamp(0.1, 50.0);
    }
    if let Some(t) = a.get("ziel").and_then(Value::as_array)
        && t.len() == 3
    {
        let c: Vec<f32> = t.iter().map(|v| v.as_f64().unwrap_or(0.0) as f32).collect();
        camera.target = glam::Vec3::new(c[0], c[1], c[2]);
    }
    let dim = |k: &str, d: u64| {
        a.get(k)
            .and_then(Value::as_u64)
            .unwrap_or(d)
            .clamp(64, 4096) as u32
    };
    Ok(View {
        camera,
        size: [dim("breite", 800), dim("hoehe", 1000)],
        show_avatar: a.get("figur").and_then(Value::as_bool).unwrap_or(true),
        paint: None,
    })
}

fn picture(host: &mut dyn Host, a: &Value) -> R {
    let view = view_from_args(a)?;
    image_result(host, &view, s(a, "pfad"), String::new())
}

/// Rendert `view` und liefert das PNG (optional zusätzlich als Datei) mit `text` davor.
pub(crate) fn image_result(
    host: &mut dyn Host,
    view: &View,
    path: Option<&str>,
    text: String,
) -> R {
    let img = host.render(view)?;
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let mut text = if text.is_empty() {
        format!("{}×{} Pixel", view.size[0], view.size[1])
    } else {
        text
    };
    if let Some(p) = path {
        let path = PathBuf::from(p);
        write_file(&path, &png)?;
        text.push_str(&format!(", gespeichert: {}", path.display()));
    }
    Ok(ToolResult {
        content: vec![
            json!({"type": "text", "text": text}),
            json!({"type": "image", "data": crate::b64::encode(&png), "mimeType": "image/png"}),
        ],
        is_error: false,
    })
}

fn unit(a: &Value) -> Result<ObjUnit, String> {
    Ok(match s(a, "einheit").unwrap_or("mm") {
        "mm" => ObjUnit::Millimeter,
        "cm" => ObjUnit::Centimeter,
        "m" => ObjUnit::Meter,
        "zoll" => ObjUnit::Inch,
        u => return Err(format!("Unbekannte Einheit „{u}“")),
    })
}

fn export(host: &mut dyn Host, a: &Value) -> R {
    let format = s(a, "format").ok_or("`format` fehlt")?;
    let path = path_arg(a, "pfad")?;
    let mut written = vec![path.clone()];
    match format {
        "projekt" => {
            write_file(
                &path,
                serialize_project(host.history().present()).as_bytes(),
            )?;
        }
        "dxf" | "dxf_aama" | "plt" | "pdf_a4" | "pdf_plotter" | "svg" => {
            let p = host.history().present();
            let all = a
                .get("alle_groessen")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let opts = PatternOptions {
                sizes: match (&p.grading, all) {
                    (Some(g), true) => (0..g.sizes.len()).collect(),
                    _ => vec![],
                },
                allowance: a.get("nahtzugabe").and_then(Value::as_bool).unwrap_or(true),
                ..Default::default()
            };
            let sheet = pattern_sheet(p, &opts);
            let data = match format {
                "dxf" => write_dxf(&sheet),
                "dxf_aama" => {
                    let (d, rul) = write_dxf_aama(&sheet, &p.name);
                    let rp = path.with_extension("rul");
                    write_file(&rp, rul.as_bytes())?;
                    written.push(rp);
                    d
                }
                "plt" => write_hpgl(&sheet).into_bytes(),
                "pdf_a4" => write_pdf(&sheet, PdfPaper::A4Tiles),
                "pdf_plotter" => write_pdf(&sheet, PdfPaper::Plotter),
                _ => write_svg(&sheet).into_bytes(),
            };
            write_file(&path, &data)?;
        }
        "glb" | "obj" | "fbx" | "usda" => {
            let u = unit(a)?;
            let snap = host.snapshot()?;
            match format {
                "glb" => write_file(
                    &path,
                    &export_garment_glb(
                        snap.project,
                        snap.mesh,
                        &snap.x,
                        Some(snap.avatar),
                        &ExportOptions::default(),
                    ),
                )?,
                "obj" => {
                    let mtl = path.with_extension("mtl");
                    let mtl_name = mtl
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let files = write_garment_obj(snap.project, snap.mesh, &snap.x, u, &mtl_name);
                    write_file(&path, files.obj.as_bytes())?;
                    write_file(&mtl, files.mtl.as_bytes())?;
                    written.push(mtl);
                }
                "fbx" => write_file(
                    &path,
                    &gs_export::fbx::write_garment_fbx_binary(snap.project, snap.mesh, &snap.x, u),
                )?,
                _ => write_file(
                    &path,
                    gs_export::usd::write_garment_usda(
                        snap.project,
                        snap.mesh,
                        std::slice::from_ref(&snap.x),
                        30.0,
                        u,
                    )
                    .as_bytes(),
                )?,
            }
        }
        f => return Err(format!("Unbekanntes Format „{f}“")),
    }
    Ok(ToolResult::text(format!(
        "Geschrieben: {}",
        written
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    )))
}

/// Der MCP-Handler für einen Host.
pub struct HostHandler<H: Host> {
    pub host: H,
}

impl<H: Host> crate::rpc::Handler for HostHandler<H> {
    fn tools(&self) -> Vec<Value> {
        list()
    }
    fn call(&mut self, name: &str, arguments: &Value) -> Value {
        call(&mut self.host, name, arguments).to_value()
    }
    fn instructions(&self) -> String {
        instructions()
    }
}
