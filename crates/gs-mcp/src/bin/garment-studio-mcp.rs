//! MCP-Server für Garment Studio (stdio).
//!
//! Aufruf: `garment-studio-mcp [--app] [--cpu]`
//!
//! - ohne Schalter: eigenes Studio ohne Fenster (GPU, wenn vorhanden)
//! - `--app`: steuert die laufende Desktop-App (dort Datei → „Steuerung durch KI erlauben“)
//! - `--cpu`: ohne Fenster auf der CPU rechnen (bitgleich wiederholbar)
//!
//! Zur Laufzeit wechseln die Werkzeuge `app_verbinden` und `app_trennen`.

use gs_mcp::bridge::AppConnection;
use gs_mcp::headless::Studio;
use gs_mcp::rpc::{Handler, serve};
use gs_mcp::tools;
use serde_json::{Value, json};

struct Switch {
    studio: Option<Studio>,
    app: Option<AppConnection>,
    gpu: bool,
}

fn text(t: impl Into<String>, error: bool) -> Value {
    json!({"content": [{"type": "text", "text": t.into()}], "isError": error})
}

impl Handler for Switch {
    fn tools(&self) -> Vec<Value> {
        let mut t = tools::list();
        t.push(json!({
            "name": "app_verbinden",
            "description": "Steuert ab jetzt die laufende Garment-Studio-App statt des Studios \
                ohne Fenster (die App zeigt alle Änderungen sofort). In der App muss Datei → \
                „Steuerung durch KI erlauben“ eingeschaltet sein.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
        }));
        t.push(json!({
            "name": "app_trennen",
            "description": "Trennt von der App; die Werkzeuge wirken wieder auf das Studio ohne Fenster.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
        }));
        t
    }

    fn call(&mut self, name: &str, arguments: &Value) -> Value {
        match name {
            "app_verbinden" => match AppConnection::connect() {
                Ok(c) => {
                    let port = c.port;
                    self.app = Some(c);
                    text(format!("Mit der App verbunden (Port {port})."), false)
                }
                Err(e) => text(e, true),
            },
            "app_trennen" => {
                let was = self.app.take().is_some();
                text(
                    if was {
                        "Von der App getrennt; die Werkzeuge wirken auf das Studio ohne Fenster."
                    } else {
                        "War nicht mit der App verbunden."
                    },
                    false,
                )
            }
            _ => {
                if let Some(app) = self.app.as_mut() {
                    return match app.call(name, arguments) {
                        Ok(v) => v,
                        Err(e) => {
                            self.app = None;
                            text(
                                format!(
                                    "Verbindung zur App verloren ({e}). Mit app_verbinden neu \
                                     verbinden; bis dahin wirken die Werkzeuge ohne Fenster."
                                ),
                                true,
                            )
                        }
                    };
                }
                let gpu = self.gpu;
                let studio = self.studio.get_or_insert_with(|| Studio::new(gpu));
                tools::call(studio, name, arguments).to_value()
            }
        }
    }

    fn instructions(&self) -> String {
        format!(
            "{} Mit `app_verbinden` steuern die Werkzeuge die laufende Desktop-App, sonst ein \
             Studio ohne Fenster.",
            tools::instructions()
        )
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "garment-studio-mcp {}\nMCP-Server (stdio) für Garment Studio.\n\n  --app   die laufende App steuern\n  --cpu   ohne Fenster auf der CPU rechnen",
            gs_mcp::SERVER_VERSION
        );
        return;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("garment-studio-mcp {}", gs_mcp::SERVER_VERSION);
        return;
    }
    let mut handler = Switch {
        studio: None,
        app: None,
        gpu: !args.iter().any(|a| a == "--cpu"),
    };
    if args.iter().any(|a| a == "--app") {
        match AppConnection::connect() {
            Ok(c) => handler.app = Some(c),
            Err(e) => eprintln!("{e}"),
        }
    }
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    if let Err(e) = serve(&mut handler, stdin.lock(), stdout.lock()) {
        eprintln!("garment-studio-mcp: {e}");
        std::process::exit(1);
    }
}
