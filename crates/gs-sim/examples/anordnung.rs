//! Prüft die Ausgangslage einer Vorlage: Anteil der Punkte je Teil, die in der
//! Figur starten, und die Lage einiger Punkte (Hilfe beim Anlegen neuer Vorlagen).
use gs_avatar::Sdf;
use gs_avatar::human::{Figure, HumanParams, build_human};
use gs_model::presets;

fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| "hoodie".into());
    let project = match name.as_str() {
        "hose" => presets::trousers_project(),
        "tshirt" => presets::tshirt_project(),
        _ => presets::hoodie_project(),
    };
    let avatar = build_human(&HumanParams::preset(Figure::Woman)).avatar;
    let sdf = Sdf::for_avatar(&avatar);
    let prep = gs_sim::prepare_simulation(&project, &avatar);
    for info in &prep.mesh.pieces {
        let r = info.vertex_start..info.vertex_start + info.vertex_count;
        let inside = r
            .clone()
            .filter(|&v| sdf.value(prep.initial[v]) < 0.0)
            .count();
        println!(
            "{:8} {:5} Punkte, {:4} in der Figur",
            info.piece_id, info.vertex_count, inside
        );
        for v in r
            .clone()
            .filter(|&v| sdf.value(prep.initial[v]) < 0.0)
            .take(8)
        {
            let p = prep.initial[v];
            println!(
                "   in der Figur: 2D {:?} -> 3D [{:.3} {:.3} {:.3}] Abstand {:.3}",
                prep.mesh.rest2d[v],
                p.x,
                p.y,
                p.z,
                sdf.value(p)
            );
        }
        for v in r.step_by(info.vertex_count / 6 + 1) {
            let p = prep.initial[v];
            println!(
                "   2D {:?} -> 3D [{:.3} {:.3} {:.3}] Abstand {:.3}",
                prep.mesh.rest2d[v],
                p.x,
                p.y,
                p.z,
                sdf.value(p)
            );
        }
    }
    let b = &prep.body;
    println!("arm_radius {:.3}", b.landmarks.arm_radius);
    println!(
        "Ellbogen L {:?}, Handgelenk L (geschätzt) {:?}",
        b.forearm[0].top, b.forearm[0].bottom
    );
}
