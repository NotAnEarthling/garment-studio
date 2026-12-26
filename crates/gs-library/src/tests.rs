use super::*;
use std::fs;

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("gs-library-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn cfg(dir: &Path) -> LibraryConfig {
    LibraryConfig {
        roots: vec![LibraryRoot {
            name: "meine".into(),
            path: dir.to_path_buf(),
            enabled: true,
        }],
    }
}

#[test]
fn eingebaute_inhalte_sind_da_und_ladbar() {
    let lib = Library::new();
    let n = gs_model::presets::fabrics().len();
    assert_eq!(lib.entries_of(AssetKind::Fabric).count(), n);
    let t = lib
        .find("builtin/template/tshirt")
        .expect("T-Shirt-Vorlage");
    assert!(matches!(lib.load(t).unwrap(), Asset::Template(_)));
    let f = lib.entries_of(AssetKind::Fabric).next().unwrap();
    assert!(matches!(lib.load(f).unwrap(), Asset::Fabric(_)));
}

#[test]
fn ordner_wird_sortiert_und_nach_endung_gelesen() {
    let d = tmpdir("ordner");
    let mut f = gs_model::presets::fabrics()[0].clone();
    f.name = "Mein Jersey".into();
    fs::create_dir_all(d.join("stoffe")).unwrap();
    fs::write(
        d.join("stoffe/b.fabric.json"),
        serde_json::to_string(&f).unwrap(),
    )
    .unwrap();
    fs::write(
        d.join("stoffe/a.fabric.json"),
        serde_json::to_string(&f).unwrap(),
    )
    .unwrap();
    fs::write(
        d.join("shirt.garment.json"),
        gs_model::serialize_project(&gs_model::presets::tshirt_project()),
    )
    .unwrap();
    fs::write(d.join("liesmich.txt"), "x").unwrap();
    fs::write(d.join(".versteckt.fabric.json"), "{").unwrap();
    fs::write(d.join("kaputt.fabric.json"), "{").unwrap();

    let mut lib = Library::new();
    lib.rebuild(&cfg(&d));
    let ids: Vec<_> = lib
        .entries()
        .iter()
        .filter(|e| e.source == "meine")
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "meine/shirt.garment.json",
            "meine/stoffe/a.fabric.json",
            "meine/stoffe/b.fabric.json"
        ]
    );
    assert_eq!(
        lib.find("meine/stoffe/a.fabric.json").unwrap().name,
        "Mein Jersey"
    );
    assert_eq!(
        lib.skipped().len(),
        1,
        "kaputte Datei wird gemeldet, nicht still verschluckt"
    );
    match lib
        .load(lib.find("meine/shirt.garment.json").unwrap())
        .unwrap()
    {
        Asset::Template(p) => assert!(!p.pieces.is_empty()),
        other => panic!("{other:?}"),
    }
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn ausgeschalteter_oder_fehlender_ordner() {
    let mut lib = Library::new();
    let mut c = cfg(Path::new("/gibt/es/nicht"));
    lib.rebuild(&c);
    assert_eq!(lib.skipped().len(), 1);
    c.roots[0].enabled = false;
    lib.rebuild(&c);
    assert!(lib.skipped().is_empty());
}

/// Ein eingehängter Fremd-Importer mit mehreren Teilen je Datei.
struct Zweiteiler;
impl Importer for Zweiteiler {
    fn id(&self) -> &'static str {
        "test.paar"
    }
    fn extensions(&self) -> &[&'static str] {
        &["paar"]
    }
    fn default_kind(&self) -> AssetKind {
        AssetKind::Template
    }
    fn list(&self, _: &Path) -> Result<Vec<PartInfo>, LibraryError> {
        Ok(vec![
            PartInfo {
                part: 0,
                kind: AssetKind::Template,
                name: "Vorlage".into(),
            },
            PartInfo {
                part: 1,
                kind: AssetKind::Fabric,
                name: "Stoff".into(),
            },
        ])
    }
    fn load(&self, _: &Path, _: &[u8], part: u32) -> Result<Asset, LibraryError> {
        Ok(match part {
            0 => Asset::Template(Box::new(gs_model::presets::empty_project())),
            _ => Asset::Fabric(Box::new(gs_model::presets::fabrics()[0].clone())),
        })
    }
}

#[test]
fn fremder_importer_laesst_sich_einhaengen() {
    let d = tmpdir("fremd");
    fs::write(d.join("x.paar"), "egal").unwrap();
    let mut lib = Library::new();
    lib.register(Box::new(Zweiteiler));
    lib.rebuild(&cfg(&d));
    let stoff = lib.find("meine/x.paar#1").unwrap();
    assert_eq!(stoff.kind, AssetKind::Fabric);
    assert!(matches!(lib.load(stoff).unwrap(), Asset::Fabric(_)));
    assert!(matches!(
        lib.load(lib.find("meine/x.paar#0").unwrap()).unwrap(),
        Asset::Template(_)
    ));
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn einstellungen_rundlauf() {
    let c = cfg(Path::new("E:/Bibliothek"));
    assert_eq!(LibraryConfig::from_json(&c.to_json()).unwrap(), c);
    let alt = LibraryConfig::from_json(r#"{"roots":[{"name":"a","path":"x"}]}"#).unwrap();
    assert!(alt.roots[0].enabled);
}
