//! Steuerkanal zur laufenden Desktop-App.
//!
//! Die App lauscht auf Wunsch auf `127.0.0.1` an einem freien Port und schreibt Port und ein
//! zufälliges Zugangswort in eine Datei im Temp-Ordner ([`info_path`]). Der MCP-Server liest
//! die Datei und schickt je Zeile `{"token", "name", "arguments"}`; die App antwortet je
//! Zeile mit dem Ergebnis des Werkzeugs (`content`, `isError`). Andere Rechner kommen nicht
//! heran, andere Programme ohne das Zugangswort auch nicht.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// Datei mit Port und Zugangswort der laufenden App.
pub fn info_path() -> PathBuf {
    std::env::temp_dir().join("garment-studio-steuerung.json")
}

fn random_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for i in 0..2u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(i);
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
        );
        h.write_u32(std::process::id());
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

/// Ein Werkzeugaufruf aus dem Steuerkanal; die Antwort geht über `reply` zurück.
pub struct Request {
    pub name: String,
    pub arguments: Value,
    pub reply: Sender<Value>,
}

/// Seite der App: lauscht im Hintergrund und reicht Aufrufe an den Oberflächen-Thread.
pub struct ControlServer {
    rx: Receiver<Request>,
    pub port: u16,
}

impl ControlServer {
    /// Startet den Kanal; `wake` weckt die Oberfläche, wenn ein Aufruf ankommt.
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let token = random_token();
        std::fs::write(
            info_path(),
            serde_json::to_string_pretty(
                &json!({"port": port, "token": token, "pid": std::process::id()}),
            )?,
        )?;
        let (tx, rx) = channel::<Request>();
        let wake = std::sync::Arc::new(wake);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let tx = tx.clone();
                let token = token.clone();
                let wake = wake.clone();
                std::thread::spawn(move || {
                    let _ = serve_connection(stream, &token, &tx, &*wake);
                });
            }
        });
        Ok(Self { rx, port })
    }

    /// Nächster wartender Aufruf.
    pub fn try_next(&self) -> Option<Request> {
        self.rx.try_recv().ok()
    }
}

impl Drop for ControlServer {
    fn drop(&mut self) {
        // nur die eigene Datei entfernen
        if let Ok(s) = std::fs::read_to_string(info_path())
            && serde_json::from_str::<Value>(&s)
                .ok()
                .and_then(|v| v["port"].as_u64())
                == Some(self.port as u64)
        {
            let _ = std::fs::remove_file(info_path());
        }
    }
}

fn serve_connection(
    stream: TcpStream,
    token: &str,
    tx: &Sender<Request>,
    wake: &(dyn Fn() + Send + Sync),
) -> std::io::Result<()> {
    let mut out = stream.try_clone()?;
    for line in BufReader::new(stream).lines() {
        let Ok(msg) = serde_json::from_str::<Value>(&line?) else {
            return Ok(()); // kein JSON (etwa ein Browser): Verbindung schließen
        };
        if msg["token"].as_str() != Some(token) {
            let r = json!({"content": [{"type": "text", "text": "Falsches Zugangswort"}], "isError": true});
            writeln!(out, "{r}")?;
            return Ok(());
        }
        let (reply_tx, reply_rx) = channel();
        let req = Request {
            name: msg["name"].as_str().unwrap_or_default().to_string(),
            arguments: msg.get("arguments").cloned().unwrap_or_else(|| json!({})),
            reply: reply_tx,
        };
        if tx.send(req).is_err() {
            return Ok(());
        }
        wake();
        let r = reply_rx.recv().unwrap_or_else(|_| {
            json!({"content": [{"type": "text", "text": "Die App hat nicht geantwortet"}], "isError": true})
        });
        writeln!(out, "{r}")?;
    }
    Ok(())
}

/// Seite des MCP-Servers: Verbindung zur laufenden App.
pub struct AppConnection {
    stream: TcpStream,
    reader: BufReader<TcpStream>,
    token: String,
    pub port: u16,
}

impl AppConnection {
    /// Verbindet mit der App, die zuletzt ihren Steuerkanal geöffnet hat.
    pub fn connect() -> Result<Self, String> {
        let text = std::fs::read_to_string(info_path()).map_err(|_| {
            "Keine laufende App mit offenem Steuerkanal gefunden. In Garment Studio unter \
             Datei → „Steuerung durch KI erlauben“ einschalten (oder die App mit \
             --steuerung starten)."
                .to_string()
        })?;
        let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let port = v["port"].as_u64().ok_or("Port fehlt in der Kanaldatei")? as u16;
        let token = v["token"].as_str().ok_or("Zugangswort fehlt")?.to_string();
        let stream = TcpStream::connect_timeout(
            &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            Duration::from_secs(2),
        )
        .map_err(|e| format!("App antwortet nicht auf Port {port} ({e}); läuft sie noch?"))?;
        let reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
        Ok(Self {
            stream,
            reader,
            token,
            port,
        })
    }

    /// Ruft ein Werkzeug in der App auf.
    pub fn call(&mut self, name: &str, arguments: &Value) -> Result<Value, String> {
        let msg = json!({"token": self.token, "name": name, "arguments": arguments});
        writeln!(self.stream, "{msg}").map_err(|e| e.to_string())?;
        let mut line = String::new();
        let n = self
            .reader
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("Verbindung zur App beendet".into());
        }
        serde_json::from_str(&line).map_err(|e| e.to_string())
    }
}
