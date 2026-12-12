//! Die MCP-Werkzeuge gegen das Studio ohne Fenster, über das Protokoll wie ein Client.

use gs_mcp::headless::Studio;
use gs_mcp::rpc::handle;
use gs_mcp::tools::HostHandler;
use serde_json::{Value, json};

struct Client {
    h: HostHandler<Studio>,
    id: u64,
}

impl Client {
    fn new() -> Self {
        // CPU: bitgleich wiederholbar
        Self {
            h: HostHandler {
                host: Studio::new(false),
            },
            id: 0,
        }
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        self.id += 1;
        let r = handle(
            &mut self.h,
            json!({"jsonrpc": "2.0", "id": self.id, "method": "tools/call",
                   "params": {"name": name, "arguments": args}}),
        )
        .expect("Antwort");
        r["result"].clone()
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let r = self.call(name, args);
        assert_eq!(r["isError"], false, "{name}: {r}");
        r
    }

    fn json(&mut self, name: &str, args: Value) -> Value {
        let r = self.ok(name, args);
        serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap()
    }
}

#[test]
fn werkzeugliste_ist_gueltig() {
    let mut c = Client::new();
    let r = handle(
        &mut c.h,
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
    )
    .unwrap();
    let tools = r["result"]["tools"].as_array().unwrap();
    assert!(tools.len() >= 17);
    for t in tools {
        let name = t["name"].as_str().unwrap();
        assert!(
            name.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'),
            "{name}"
        );
        assert_eq!(t["inputSchema"]["type"], "object", "{name}");
        assert!(t["description"].as_str().is_some_and(|d| d.len() > 10));
    }
}

/// Lage eines Teils (Lage 0 steht nicht in der Datei).
fn layer(c: &mut Client, id: &str) -> u64 {
    c.json("projekt_lesen", json!({"teil": id}))["layer"]
        .as_u64()
        .unwrap_or(0)
}

#[test]
fn projekt_bearbeiten_und_rueckgaengig() {
    let mut c = Client::new();
    c.ok("projekt_neu", json!({"vorlage": "rock"}));
    let status = c.json("status", json!({}));
    let first = status["projekt"]["teile"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    c.ok("stoff_setzen", json!({"stoff": "denim", "teile": [first]}));
    let piece = c.json("projekt_lesen", json!({"teil": first}));
    assert_eq!(piece["fabricId"], "denim");
    assert!(piece["kantenlaengenMm"].as_array().unwrap().len() >= 3);

    // Befehle als JSON; der zweite schlägt fehl, also wird alles zurückgenommen
    let r = c.call(
        "befehle",
        json!({"befehle": [
            {"SetLayer": {"id": first, "layer": 2}},
            {"SetLayer": {"id": "gibt-es-nicht", "layer": 1}},
        ]}),
    );
    assert_eq!(r["isError"], true, "{r}");
    assert_eq!(layer(&mut c, &first), 0);

    c.ok(
        "befehle",
        json!({"befehle": [{"SetLayer": {"id": first, "layer": 2}}]}),
    );
    assert_eq!(layer(&mut c, &first), 2);
    c.ok("rueckgaengig", json!({}));
    assert_eq!(layer(&mut c, &first), 0);
    c.ok("wiederholen", json!({}));
    assert_eq!(layer(&mut c, &first), 2);

    // unbekannter Stoff und unbekannter Befehl melden Fehler, statt abzubrechen
    assert_eq!(
        c.call("stoff_setzen", json!({"stoff": "pappe"}))["isError"],
        true
    );
    assert_eq!(
        c.call("befehle", json!({"befehle": [{"Zaubern": {}}]}))["isError"],
        true
    );
}

#[test]
fn simulieren_exportieren_und_wiederholbar() {
    let dir = std::env::temp_dir().join(format!("gs-mcp-test-{}", std::process::id()));
    let run = |c: &mut Client| {
        c.ok("projekt_neu", json!({"vorlage": "rock"}));
        c.json("simulieren", json!({"bilder": 40}))
    };
    let mut c = Client::new();
    let a = run(&mut c);
    assert!(
        (a["zeit_s"].as_f64().unwrap() - 40.0 / 60.0).abs() < 0.01,
        "{a}"
    );
    let k = c.json("kennzahlen", json!({}));
    assert!(k["punkte"].as_u64().unwrap() > 100);
    assert_eq!(k["aktuell"], true);

    // gleiche Eingabe, gleiches Ergebnis (CPU)
    let b = run(&mut Client::new());
    assert_eq!(a["naht_mittel_mm"], b["naht_mittel_mm"]);
    assert_eq!(a["dehnung_mittel_prozent"], b["dehnung_mittel_prozent"]);

    for (format, file) in [
        ("glb", "rock.glb"),
        ("obj", "rock.obj"),
        ("dxf_aama", "rock.dxf"),
        ("svg", "rock.svg"),
        ("projekt", "rock.garment.json"),
    ] {
        let path = dir.join(file);
        c.ok("exportieren", json!({"format": format, "pfad": path}));
        assert!(std::fs::metadata(&path).unwrap().len() > 100, "{format}");
    }
    assert!(dir.join("rock.mtl").exists());
    assert!(dir.join("rock.rul").exists());

    // gespeichertes Projekt wieder öffnen; Speichern ohne Pfad geht dann dorthin
    c.ok("projekt_neu", json!({"vorlage": "tshirt"}));
    c.ok(
        "projekt_oeffnen",
        json!({"pfad": dir.join("rock.garment.json")}),
    );
    c.ok("projekt_speichern", json!({}));
    // Schnitt aus DXF importieren
    c.ok("projekt_oeffnen", json!({"pfad": dir.join("rock.dxf")}));
    let st = c.json("status", json!({}));
    assert!(!st["projekt"]["teile"].as_array().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn figur_und_bild() {
    let mut c = Client::new();
    c.ok(
        "figur_setzen",
        json!({"grundfigur": "mann", "groesse": 52, "masse": {"Height": 182}}),
    );
    let st = c.json("status", json!({}));
    assert!(st["figur"]["name"].as_str().is_some());
    assert_eq!(
        c.call("figur_setzen", json!({"masse": {"Height": 400}}))["isError"],
        true
    );
    // Sitzen: erst in der A-Pose anziehen
    c.ok("projekt_neu", json!({"vorlage": "rock"}));
    c.ok(
        "figur_setzen",
        json!({"grundfigur": "frau", "pose": "sitzen"}),
    );
    c.ok("simulieren", json!({"bilder": 1}));
    assert_eq!(
        c.json("status", json!({}))["figur"]["wird_in_a_pose_angezogen"],
        true
    );

    // Bilder brauchen eine GPU (in der CI Software-Vulkan)
    let r = c.call(
        "bild",
        json!({"ansicht": "vorn", "breite": 128, "hoehe": 160}),
    );
    if r["isError"] == true {
        eprintln!("ohne GPU kein Bild: {r}");
        return;
    }
    assert_png(&r);
}

/// Die Antwort enthält ein PNG.
fn assert_png(r: &Value) {
    let img = r["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type"] == "image")
        .expect("Bild in der Antwort");
    assert_eq!(img["mimeType"], "image/png");
    assert!(
        img["data"].as_str().unwrap().starts_with("iVBORw0KGgo"),
        "PNG-Kennung"
    );
}

#[test]
fn auswertungskarten() {
    let mut c = Client::new();
    c.ok("projekt_neu", json!({"vorlage": "rock"}));
    c.ok("simulieren", json!({"bilder": 60}));
    for art in ["dehnung", "spannung", "passform", "druck"] {
        let k = c.json("karte", json!({"art": art, "bild": false}));
        assert_eq!(k["karte"], art);
        assert!(k["gesamt"].is_object(), "{k}");
        assert!(!k["teile"].as_array().unwrap().is_empty(), "{art}: {k}");
    }
    let k = c.json(
        "karte",
        json!({"art": "dehnung", "bild": false, "richtungen": ["kette"], "skala_max": 10}),
    );
    assert!(k["gesamt"]["max_prozent"].as_f64().unwrap() < 100.0, "{k}");
    assert_eq!(c.call("karte", json!({"art": "farbe"}))["isError"], true);
    // mit Bild (braucht eine GPU, in der CI Software-Vulkan)
    let r = c.call(
        "karte",
        json!({"art": "druck", "ansicht": "vorn", "breite": 128, "hoehe": 160}),
    );
    if r["isError"] == true {
        eprintln!("ohne GPU kein Bild: {r}");
        return;
    }
    assert_png(&r);
}
