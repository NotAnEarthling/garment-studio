//! Garment Studio über das Model Context Protocol (MCP) steuern.
//!
//! Ein KI-Assistent (oder jedes andere MCP-Programm) ruft Werkzeuge wie „Projekt öffnen“,
//! „Stoff setzen“, „simulieren“, „Bild“ oder „exportieren“ auf. Die Werkzeuge
//! ([`tools`]) arbeiten gegen eine [`Host`]-Schnittstelle, die es zweimal gibt:
//!
//! - [`headless::Studio`]: eigenes Studio ohne Fenster (GPU, wenn vorhanden, sonst CPU).
//! - die laufende Desktop-App: Sie öffnet auf Wunsch einen lokalen Steuerkanal
//!   ([`bridge`]); der MCP-Server reicht die Aufrufe dann nur durch.
//!
//! Das Protokoll selbst ([`rpc`]) spricht JSON-RPC über stdin/stdout.

pub mod b64;
pub mod bridge;
pub mod files;
pub mod headless;
mod host;
pub mod maps;
pub mod rpc;
pub mod tools;

pub use host::{FigureInfo, Host, MapPaint, SimSnapshot, View, rest_motion};

/// Name und Version, wie sie Clients angezeigt werden.
pub const SERVER_NAME: &str = "garment-studio";
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
