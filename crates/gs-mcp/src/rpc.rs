//! MCP über stdio: eine JSON-RPC-Nachricht je Zeile.
//!
//! Unterstützt die Fassung 2026-07-28 (ohne Handshake, Version je Anfrage in `_meta`,
//! `server/discover`) und ältere Clients mit `initialize` (2024-11-05 bis 2025-11-25).
//! Angeboten werden nur Werkzeuge (`tools/list`, `tools/call`).

use serde_json::{Value, json};
use std::io::{BufRead, Write};

/// Unterstützte Protokollfassungen, neueste zuerst.
pub const SUPPORTED_VERSIONS: [&str; 5] = [
    "2026-07-28",
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const UNSUPPORTED_PROTOCOL_VERSION: i64 = -32022;

/// Was der Server anbietet.
pub trait Handler {
    /// Werkzeugbeschreibungen (`name`, `description`, `inputSchema`).
    fn tools(&self) -> Vec<Value>;
    /// Führt ein Werkzeug aus und liefert ein `CallToolResult`
    /// (`content`, `isError`).
    fn call(&mut self, name: &str, arguments: &Value) -> Value;
    /// Hinweise für das Sprachmodell (bei `initialize` und `server/discover`).
    fn instructions(&self) -> String {
        String::new()
    }
}

fn server_info() -> Value {
    json!({ "name": crate::SERVER_NAME, "version": crate::SERVER_VERSION, "title": "Garment Studio" })
}

fn error(id: Value, code: i64, message: impl Into<String>, data: Option<Value>) -> Value {
    let mut e = json!({ "code": code, "message": message.into() });
    if let Some(d) = data {
        e["data"] = d;
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": e })
}

fn ok(id: Value, mut result: Value) -> Value {
    if let Some(obj) = result.as_object_mut() {
        let meta = obj.entry("_meta").or_insert_with(|| json!({}));
        meta["io.modelcontextprotocol/serverInfo"] = server_info();
    }
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// Beantwortet eine Nachricht (oder ein Bündel); `None` bei reinen Benachrichtigungen.
pub fn handle(handler: &mut dyn Handler, msg: Value) -> Option<Value> {
    if let Value::Array(batch) = msg {
        if batch.is_empty() {
            return Some(error(Value::Null, INVALID_REQUEST, "leeres Bündel", None));
        }
        let out: Vec<Value> = batch
            .into_iter()
            .filter_map(|m| handle(handler, m))
            .collect();
        return (!out.is_empty()).then_some(Value::Array(out));
    }
    let Some(method) = msg.get("method").and_then(Value::as_str) else {
        // Antworten des Clients (wir stellen keine Anfragen) und Unsinn
        return msg
            .get("id")
            .filter(|_| msg.get("result").is_none() && msg.get("error").is_none())
            .map(|id| error(id.clone(), INVALID_REQUEST, "Methode fehlt", None));
    };
    let id = msg.get("id").cloned()?;
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
    // Fassung 2026-07-28: Version steht in jeder Anfrage
    if let Some(v) = params
        .pointer("/_meta/io.modelcontextprotocol~1protocolVersion")
        .and_then(Value::as_str)
        && !SUPPORTED_VERSIONS.contains(&v)
    {
        return Some(error(
            id,
            UNSUPPORTED_PROTOCOL_VERSION,
            format!("Protokollfassung {v} wird nicht unterstützt"),
            Some(json!({ "supported": SUPPORTED_VERSIONS, "requested": v })),
        ));
    }
    let capabilities = json!({ "tools": { "listChanged": false } });
    let result = match method {
        "initialize" => {
            let asked = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(SUPPORTED_VERSIONS[1]);
            // Wer noch initialize schickt, bekommt höchstens 2025-11-25.
            let version = if SUPPORTED_VERSIONS[1..].contains(&asked) {
                asked
            } else {
                SUPPORTED_VERSIONS[1]
            };
            json!({
                "protocolVersion": version,
                "capabilities": capabilities,
                "serverInfo": server_info(),
                "instructions": handler.instructions(),
            })
        }
        "server/discover" => json!({
            "supportedVersions": SUPPORTED_VERSIONS,
            "capabilities": capabilities,
            "instructions": handler.instructions(),
            "ttlMs": 0,
            "cacheScope": "private",
        }),
        "ping" => json!({}),
        "tools/list" => json!({
            "tools": handler.tools(),
            "ttlMs": 0,
            "cacheScope": "private",
        }),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(error(id, INVALID_PARAMS, "Werkzeugname fehlt", None));
            };
            if !handler
                .tools()
                .iter()
                .any(|t| t.get("name").and_then(Value::as_str) == Some(name))
            {
                return Some(error(
                    id,
                    INVALID_PARAMS,
                    format!("Unbekanntes Werkzeug: {name}"),
                    None,
                ));
            }
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            handler.call(name, &args)
        }
        // keine Ressourcen und Vorlagen: leere Listen statt Fehler
        "resources/list" => json!({ "resources": [], "ttlMs": 0, "cacheScope": "private" }),
        "resources/templates/list" => {
            json!({ "resourceTemplates": [], "ttlMs": 0, "cacheScope": "private" })
        }
        "prompts/list" => json!({ "prompts": [], "ttlMs": 0, "cacheScope": "private" }),
        _ => {
            return Some(error(
                id,
                METHOD_NOT_FOUND,
                format!("Unbekannte Methode: {method}"),
                None,
            ));
        }
    };
    Some(ok(id, result))
}

/// Liest Nachrichten zeilenweise, bis die Eingabe endet.
pub fn serve(
    handler: &mut dyn Handler,
    input: impl BufRead,
    mut output: impl Write,
) -> std::io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => handle(handler, msg),
            Err(e) => Some(error(
                Value::Null,
                PARSE_ERROR,
                format!("kein gültiges JSON: {e}"),
                None,
            )),
        };
        if let Some(r) = reply {
            serde_json::to_writer(&mut output, &r)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Echo;
    impl Handler for Echo {
        fn tools(&self) -> Vec<Value> {
            vec![json!({"name": "echo", "inputSchema": {"type": "object"}})]
        }
        fn call(&mut self, _: &str, a: &Value) -> Value {
            json!({"content": [{"type": "text", "text": a.to_string()}], "isError": false})
        }
    }

    #[test]
    fn initialize_handelt_fassung_aus() {
        let r = handle(
            &mut Echo,
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                   "params": {"protocolVersion": "2025-06-18", "capabilities": {}}}),
        )
        .unwrap();
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        let r = handle(
            &mut Echo,
            json!({"jsonrpc": "2.0", "id": 2, "method": "initialize",
                   "params": {"protocolVersion": "1999-01-01"}}),
        )
        .unwrap();
        assert_eq!(r["result"]["protocolVersion"], "2025-11-25");
    }

    #[test]
    fn neue_fassung_ohne_handshake() {
        let meta = json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28",
                          "io.modelcontextprotocol/clientCapabilities": {}});
        let r = handle(
            &mut Echo,
            json!({"jsonrpc": "2.0", "id": "a", "method": "tools/call",
                   "params": {"name": "echo", "arguments": {"x": 1}, "_meta": meta}}),
        )
        .unwrap();
        assert_eq!(r["result"]["isError"], false);
        let r = handle(
            &mut Echo,
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list",
                   "params": {"_meta": {"io.modelcontextprotocol/protocolVersion": "2030-01-01"}}}),
        )
        .unwrap();
        assert_eq!(r["error"]["code"], UNSUPPORTED_PROTOCOL_VERSION);
        let r = handle(
            &mut Echo,
            json!({"jsonrpc": "2.0", "id": 4, "method": "server/discover"}),
        )
        .unwrap();
        assert_eq!(r["result"]["supportedVersions"][0], "2026-07-28");
    }

    #[test]
    fn benachrichtigungen_ohne_antwort() {
        assert!(
            handle(
                &mut Echo,
                json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
            )
            .is_none()
        );
        let r = handle(
            &mut Echo,
            json!({"jsonrpc": "2.0", "id": 5, "method": "gibt/es/nicht"}),
        )
        .unwrap();
        assert_eq!(r["error"]["code"], METHOD_NOT_FOUND);
    }
}
