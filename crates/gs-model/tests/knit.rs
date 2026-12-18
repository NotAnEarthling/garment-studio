//! Strickstoff aus der Maschenprobe.
use gs_model::knit::{KnitSwatch, Stitch};

fn swatch(rows: Vec<Vec<Stitch>>, yarn: f64, gauge: f64) -> KnitSwatch {
    KnitSwatch {
        stitches: rows,
        yarn_mm: yarn,
        gauge,
        tightness: 0.5,
    }
}

#[test]
fn feiner_jersey_trifft_den_baumwolljersey() {
    // 28er Teilung, 0,263 mm Garn (32,6 tex): wie unser Baumwolljersey
    let s = swatch(vec![vec![Stitch::Front; 2]; 2], 0.2632, 28.0);
    let r = s.fabric("k", "Jersey");
    println!("{r:?}");
    assert!((r.tex - 32.6).abs() < 0.2, "{}", r.tex);
    assert!(
        (r.fabric.density - 180.0).abs() < 4.0,
        "{}",
        r.fabric.density
    );
    assert!((r.fabric.stretch_warp - 900.0).abs() < 20.0);
    assert!((r.fabric.stretch_weft - 350.0).abs() < 10.0);
    assert!((r.fabric.bend_warp - 0.9).abs() < 0.03);
    // 11 Stäbchen je cm bei 28 Nadeln je Zoll
    assert!((r.wales_per_cm - 28.0 / 2.54).abs() < 0.01);
}

#[test]
fn grobes_garn_gibt_dicken_schweren_strick() {
    // 1-mm-Garn, 7er Teilung: Dicke etwa doppelter Garndurchmesser
    let r = swatch(vec![vec![Stitch::Front; 4]; 4], 1.0, 7.0).fabric("k", "Grob");
    println!("{r:?}");
    assert!((r.fabric.thickness - 2.0).abs() < 1e-9);
    assert!(
        (300.0..900.0).contains(&r.fabric.density),
        "{}",
        r.fabric.density
    );
    // dickeres Garn: dicker, schwerer, biegesteifer
    let r2 = swatch(vec![vec![Stitch::Front; 4]; 4], 2.0, 7.0).fabric("k", "Grob");
    assert!(r2.fabric.thickness > r.fabric.thickness && r2.fabric.density > r.fabric.density);
    assert!(r2.fabric.bend_warp > r.fabric.bend_warp);
}

#[test]
fn rippe_dehnt_sich_quer_links_links_laengs() {
    use Stitch::*;
    let jersey = swatch(vec![vec![Front; 2]; 2], 1.0, 7.0)
        .fabric("j", "J")
        .fabric;
    let rib = swatch(vec![vec![Front, Back]; 2], 1.0, 7.0)
        .fabric("r", "R")
        .fabric;
    let purl = swatch(vec![vec![Front, Front], vec![Back, Back]], 1.0, 7.0)
        .fabric("p", "P")
        .fabric;
    let miss = swatch(vec![vec![Front, Miss]; 2], 1.0, 7.0)
        .fabric("m", "M")
        .fabric;
    // Rippe: quer viel weicher, schwerer und dicker als Jersey
    assert!(rib.stretch_weft < 0.5 * jersey.stretch_weft);
    assert!(rib.density > jersey.density && rib.thickness > jersey.thickness);
    // Links-Links: längs weicher
    assert!(purl.stretch_warp < 0.5 * jersey.stretch_warp);
    assert!((purl.stretch_weft - jersey.stretch_weft).abs() < 1e-9);
    // Flottungen machen quer steifer
    assert!(miss.stretch_weft > jersey.stretch_weft);
    // fester gestrickt: kürzere Maschen, steifer
    let tight = KnitSwatch {
        tightness: 1.0,
        ..swatch(vec![vec![Front; 2]; 2], 1.0, 7.0)
    };
    assert!(tight.fabric("t", "T").fabric.stretch_warp > jersey.stretch_warp);
}
