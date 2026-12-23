//! Datenmodell eines Garment-Studio-Projekts.
//!
//! Alle Längen im 2D-Schnitt sind Millimeter. Das Dokument enthält nur, was ein
//! Mensch entschieden hat; Netze, Nahtpaare und GPU-Puffer werden daraus abgeleitet.
//! Das JSON-Format ist dasselbe wie in der ersten (Web-)Fassung.

pub mod bom;
pub mod commands;
pub mod design;
pub mod distress;
pub mod geometry;
pub mod grading;
pub mod knit;
pub mod presets;
pub mod serialize;
pub mod trims;
mod types;
pub mod uv;

pub use commands::{Command, History, MirrorAxis, Trim};
pub use design::{Colorway, Design, FabricPattern, PieceColor, Print};
pub use distress::{Distress, DistressKind, Weakening};
pub use grading::{GradeSize, Grading};
pub use serialize::{ProjectError, parse_project, serialize_project};
pub use trims::{
    Button, ButtonStyle, Buttonhole, Eyelet, HookLoop, Lacing, Piping, Tack, Topstitch, Trims,
    Zipper,
};
pub use types::*;
