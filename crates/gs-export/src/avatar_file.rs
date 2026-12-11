//! Figuren aus Dateien laden: eine Stelle für alle Figurformate, damit
//! Dateidialog, Bibliothek und Ladecode dieselben Endungen kennen.

use std::path::Path;

use gs_avatar::{AvatarData, load_avatar_gltf};

use crate::collada::read_collada;
use crate::fbx::read_fbx;
use crate::obj::{ObjUnit, avatar_from_mesh, avatar_from_obj};

/// Ein Figurformat mit seinen Endungen (klein, ohne Punkt).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarFormat {
    pub label: &'static str,
    pub extensions: &'static [&'static str],
    /// Datei trägt ein Skelett, das Garment Studio übernimmt
    pub rigged: bool,
}

/// Alle Figurformate, die [`load_avatar_file`] liest.
pub const AVATAR_FORMATS: &[AvatarFormat] = &[
    AvatarFormat {
        label: "glTF binär",
        extensions: &["glb"],
        rigged: true,
    },
    AvatarFormat {
        label: "glTF",
        extensions: &["gltf"],
        rigged: true,
    },
    AvatarFormat {
        label: "VRM",
        extensions: &["vrm"],
        rigged: true,
    },
    AvatarFormat {
        label: "FBX",
        extensions: &["fbx"],
        rigged: false,
    },
    AvatarFormat {
        label: "COLLADA",
        extensions: &["dae"],
        rigged: false,
    },
    AvatarFormat {
        label: "Wavefront OBJ",
        extensions: &["obj"],
        rigged: false,
    },
];

/// Alle Endungen aus [`AVATAR_FORMATS`], klein geschrieben, in derselben
/// Reihenfolge (ein Test hält beide gleich).
pub const AVATAR_EXTENSIONS: &[&str] = &["glb", "gltf", "vrm", "fbx", "dae", "obj"];

/// Alle Endungen aus [`AVATAR_FORMATS`], klein geschrieben.
pub fn avatar_extensions() -> Vec<&'static str> {
    AVATAR_EXTENSIONS.to_vec()
}

/// Endungen für Dateidialoge: klein und groß geschrieben, weil manche
/// Dialoge (GTK) Groß-/Kleinschreibung unterscheiden.
pub fn avatar_dialog_extensions() -> Vec<String> {
    avatar_extensions()
        .into_iter()
        .flat_map(|e| [e.to_string(), e.to_ascii_uppercase()])
        .collect()
}

/// Format zu einem Dateinamen, Groß-/Kleinschreibung egal.
pub fn avatar_format_of(path: &Path) -> Option<&'static AvatarFormat> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    AVATAR_FORMATS
        .iter()
        .find(|f| f.extensions.contains(&ext.as_str()))
}

/// Geladene Figur mit einer kurzen Beschreibung für die Statuszeile.
pub struct LoadedAvatar {
    pub avatar: AvatarData,
    pub info: String,
}

/// Liest eine Figur aus `path`. `bytes` ist der Dateiinhalt; bei glTF als Text
/// werden Puffer neben der Datei nachgeladen.
pub fn load_avatar_bytes(path: &Path, bytes: &[u8]) -> Result<LoadedAvatar, String> {
    let fmt = avatar_format_of(path).ok_or_else(|| {
        format!(
            "{}: unbekanntes Figurformat (lesbar: {})",
            path.display(),
            avatar_extensions().join(", ")
        )
    })?;
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let ext = fmt.extensions[0];
    let avatar = match ext {
        "glb" | "gltf" | "vrm" => load_avatar_gltf(bytes, path.parent(), &name)?,
        "fbx" => {
            let sc = read_fbx(bytes)?;
            avatar_from_mesh(&sc.mesh, &sc.bones, &name)?
        }
        "dae" => avatar_from_mesh(&read_collada(&String::from_utf8_lossy(bytes))?, &[], &name)?,
        "obj" => return obj_avatar(&String::from_utf8_lossy(bytes), &name),
        _ => unreachable!("Format ohne Leser: {ext}"),
    };
    let info = describe(&avatar, fmt.label, None);
    Ok(LoadedAvatar { avatar, info })
}

/// Wie [`load_avatar_bytes`], liest die Datei selbst.
pub fn load_avatar_file(path: &Path) -> Result<LoadedAvatar, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    load_avatar_bytes(path, &bytes)
}

fn height(a: &AvatarData) -> f32 {
    a.positions.iter().map(|p| p.y).fold(0.0f32, f32::max)
}

fn describe(a: &AvatarData, label: &str, unit: Option<ObjUnit>) -> String {
    let bones = a.skin.as_ref().map(|s| s.bones.len()).unwrap_or(0);
    let unit = unit
        .map(|u| format!(" in {}", u.label()))
        .unwrap_or_default();
    let skel = if bones > 0 {
        format!("{bones} Knochen")
    } else {
        "ohne Skelett".into()
    };
    format!(
        "Avatar {}: {} Punkte, {:.2} m ({label}{unit}, {skel})",
        a.name,
        a.positions.len(),
        height(a)
    )
}

/// OBJ hat keine Einheit: genommen wird die, bei der die Figur zwischen 1 und
/// 2,3 m groß ist.
fn obj_avatar(text: &str, name: &str) -> Result<LoadedAvatar, String> {
    let mut last_err = String::new();
    for unit in ObjUnit::ALL {
        match avatar_from_obj(text, unit, name) {
            Ok(a) if (1.0..=2.3).contains(&height(&a)) => {
                let info = describe(&a, "OBJ", Some(unit));
                return Ok(LoadedAvatar { avatar: a, info });
            }
            Ok(_) => {}
            Err(e) => last_err = e,
        }
    }
    Err(if last_err.is_empty() {
        "Die Figur hat in keiner Einheit eine menschliche Größe".into()
    } else {
        last_err
    })
}
