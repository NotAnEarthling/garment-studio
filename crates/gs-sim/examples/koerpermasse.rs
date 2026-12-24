//! Gibt die Körperzylinder einer Figur aus (Hilfe beim Anlegen neuer Vorlagen).
use gs_avatar::human::{Figure, HumanParams, build_human};

fn main() {
    let av = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let b = gs_avatar::body_frames(&av);
    println!(
        "schulter_y {:.3} torso_r {:.3} schritt_y {:.3}",
        b.landmarks.shoulder_y, b.landmarks.torso_radius, b.crotch_y
    );
    for (n, r) in [("brust", b.chest), ("taille", b.waist), ("huefte", b.hip)] {
        println!("{n}: y {:.3} mitte {:?} r {:?}", r.y, r.center, r.radius);
    }
    for (n, l) in [
        ("oberschenkel L", b.thigh[0]),
        ("unterschenkel L", b.shin[0]),
        ("oberarm L", b.upper_arm[0]),
        ("unterarm L", b.forearm[0]),
    ] {
        println!(
            "{n}: oben {:?} unten {:?} r {:.3}",
            l.top, l.bottom, l.radius
        );
    }
}
