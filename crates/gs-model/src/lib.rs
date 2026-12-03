//! Datenmodell eines Garment-Studio-Projekts.
//!
//! Alle Längen im 2D-Schnitt sind Millimeter. Das Dokument enthält nur, was ein
//! Mensch entschieden hat; Netze, Nahtpaare und GPU-Puffer werden daraus abgeleitet.
//! Das JSON-Format ist dasselbe wie in der ersten (Web-)Fassung.

pub mod commands;
pub mod geometry;
pub mod grading;
pub mod presets;
pub mod serialize;
mod types;

pub use commands::{Command, History, MirrorAxis};
pub use grading::{GradeSize, Grading};
pub use serialize::{ProjectError, parse_project, serialize_project};
pub use types::*;
