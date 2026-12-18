//! Stückliste: Stoffverbrauch, Zubehör und Gewicht eines Kleidungsstücks,
//! berechnet aus dem Schnitt (ohne Verschnitt und Nahtzugaben).

use crate::Project;
use crate::geometry::{area, edge_table_default};

/// Eine Zeile der Stückliste.
#[derive(Clone, Debug, PartialEq)]
pub struct BomLine {
    /// Gruppe: „Stoff“, „Zubehör“, „Füllung“
    pub group: &'static str,
    pub item: String,
    pub quantity: f64,
    /// Einheit der Menge: „m²“, „Stück“, „m“, „g“
    pub unit: &'static str,
    /// Gewicht (g)
    pub grams: f64,
    /// Kennung für den Preis (bleibt gleich, wenn sich Menge oder Text ändern)
    pub key: String,
    /// Preis je Einheit (€), wenn hinterlegt
    pub unit_price: Option<f64>,
}

impl BomLine {
    /// Kosten der Zeile (€), wenn ein Preis hinterlegt ist.
    pub fn cost(&self) -> Option<f64> {
        self.unit_price.map(|p| p * self.quantity)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bom {
    pub lines: Vec<BomLine>,
}

impl Bom {
    pub fn total_grams(&self) -> f64 {
        self.lines.iter().map(|l| l.grams).sum()
    }
    /// Summe der Kosten aller Zeilen mit Preis (€) und Zahl der Zeilen ohne Preis.
    pub fn total_cost(&self) -> (f64, usize) {
        let cost = self.lines.iter().filter_map(BomLine::cost).sum();
        let missing = self.lines.iter().filter(|l| l.unit_price.is_none()).count();
        (cost, missing)
    }
    /// Als CSV mit Semikolon und deutschem Komma (öffnet so in Tabellenprogrammen).
    pub fn to_csv(&self) -> String {
        let num = |v: f64, d: usize| format!("{v:.d$}").replace('.', ",");
        let money = |v: Option<f64>| v.map_or(String::new(), |v| num(v, 2));
        let mut s =
            String::from("Gruppe;Teil;Menge;Einheit;Gewicht (g);Preis je Einheit (€);Kosten (€)\n");
        for l in &self.lines {
            s.push_str(&format!(
                "{};{};{};{};{};{};{}\n",
                l.group,
                l.item.replace(';', ","),
                num(l.quantity, if l.unit == "Stück" { 0 } else { 3 }),
                l.unit,
                num(l.grams, 1),
                money(l.unit_price),
                money(l.cost())
            ));
        }
        let (cost, _) = self.total_cost();
        s.push_str(&format!(
            ";Summe;;;{};;{}\n",
            num(self.total_grams(), 1),
            num(cost, 2)
        ));
        s
    }
}

/// Fläche eines Teils ohne Löcher (mm²).
fn net_area(pc: &crate::Piece) -> f64 {
    let holes: f64 = pc
        .internal_shapes
        .iter()
        .filter(|s| s.hole)
        .map(|s| area(&s.outline).abs())
        .sum();
    (area(&pc.outline).abs() - holes).max(0.0)
}

fn side_length(project: &Project, side: &crate::SeamSide) -> f64 {
    project.piece(&side.piece_id).map_or(0.0, |pc| {
        if side.edge >= pc.outline.len() {
            return 0.0;
        }
        edge_table_default(&pc.outline, side.edge).length * (side.to - side.from).abs()
    })
}

/// Stückliste des Projekts (gezeichnete bzw. gewählte Größe).
pub fn bill_of_materials(project: &Project) -> Bom {
    let mut lines = Vec::new();
    // Stoffe: Fläche aller Teile je Stoff
    for f in &project.fabrics {
        let pcs: Vec<_> = project
            .pieces
            .iter()
            .filter(|p| p.fabric_id == f.id)
            .collect();
        if pcs.is_empty() {
            continue;
        }
        let m2: f64 = pcs.iter().map(|p| net_area(p)).sum::<f64>() / 1e6;
        lines.push(BomLine {
            group: "Stoff",
            key: format!("stoff:{}", f.id),
            item: format!("{} ({} Teile)", f.name, pcs.len()),
            quantity: m2,
            unit: "m²",
            unit_price: None,
            grams: m2 * f.density,
        });
    }
    let t = &project.trims;
    if !t.buttons.is_empty() {
        let mut by: Vec<(String, usize, f64)> = Vec::new();
        for b in &t.buttons {
            let key = format!("Knopf {} Ø {:.0} mm", b.style.label(), b.diameter);
            match by.iter_mut().find(|e| e.0 == key) {
                Some(e) => {
                    e.1 += 1;
                    e.2 += b.weight;
                }
                None => by.push((key, 1, b.weight)),
            }
        }
        for (item, n, g) in by {
            lines.push(BomLine {
                group: "Zubehör",
                key: format!("knopf:{item}"),
                item,
                quantity: n as f64,
                unit: "Stück",
                unit_price: None,
                grams: g,
            });
        }
    }
    if !t.buttonholes.is_empty() {
        lines.push(BomLine {
            group: "Zubehör",
            key: "knopfloch".into(),
            item: "Knopfloch".into(),
            quantity: t.buttonholes.len() as f64,
            unit: "Stück",
            unit_price: None,
            grams: 0.0,
        });
    }
    for z in &t.zippers {
        let len = side_length(project, &z.a).max(side_length(project, &z.b)) / 1000.0;
        lines.push(BomLine {
            group: "Zubehör",
            key: format!(
                "reissverschluss:{}",
                if z.metal { "metall" } else { "kunststoff" }
            ),
            item: format!(
                "Reißverschluss {} {:.0} cm",
                if z.metal { "Metall" } else { "Kunststoff" },
                len * 100.0
            ),
            quantity: 1.0,
            unit: "Stück",
            unit_price: None,
            grams: z.weight * len,
        });
    }
    let stitch_m: f64 = t
        .topstitches
        .iter()
        .map(|s| side_length(project, &s.side) * s.rows.max(1) as f64)
        .sum::<f64>()
        / 1000.0;
    if stitch_m > 0.0 {
        lines.push(BomLine {
            group: "Zubehör",
            key: "steppnaht".into(),
            item: "Steppnaht (Nahtlänge)".into(),
            quantity: stitch_m,
            unit: "m",
            unit_price: None,
            grams: 0.0,
        });
    }
    let piping_m: f64 = t
        .pipings
        .iter()
        .map(|x| side_length(project, &x.side))
        .sum::<f64>()
        / 1000.0;
    if piping_m > 0.0 {
        let g: f64 = t
            .pipings
            .iter()
            .map(|x| x.grams_per_m() * side_length(project, &x.side) / 1000.0)
            .sum();
        lines.push(BomLine {
            group: "Zubehör",
            key: "paspel".into(),
            item: "Paspel".into(),
            quantity: piping_m,
            unit: "m",
            unit_price: None,
            grams: g,
        });
    }
    for h in &t.hook_loops {
        let len: f64 = h
            .strips()
            .iter()
            .map(|(_, a, b)| (b[0] - a[0]).hypot(b[1] - a[1]))
            .sum::<f64>()
            / 1000.0;
        lines.push(BomLine {
            group: "Zubehör",
            key: format!("klett:{:.0}", h.width),
            item: format!("Klettband {:.0} mm (Haken + Flausch)", h.width),
            quantity: len,
            unit: "m",
            unit_price: None,
            grams: crate::HookLoop::TAPE_AREAL_KG_M2 * 1000.0 * len * h.width / 1000.0,
        });
    }
    let eyelets: usize = t.lacings.iter().map(|l| l.eyelets.len()).sum();
    if eyelets > 0 {
        lines.push(BomLine {
            group: "Zubehör",
            key: "oese".into(),
            item: "Öse".into(),
            quantity: eyelets as f64,
            unit: "Stück",
            unit_price: None,
            grams: eyelets as f64 * crate::Lacing::EYELET_GRAMS,
        });
        for l in &t.lacings {
            let m = l.segment_targets().iter().sum::<f64>() / 1000.0;
            lines.push(BomLine {
                group: "Zubehör",
                key: format!("schnur:{:.0}", l.cord),
                item: format!("Schnur Ø {:.0} mm (zwischen den Ösen)", l.cord),
                quantity: m,
                unit: "m",
                unit_price: None,
                grams: l.cord_grams_per_m() * m,
            });
        }
    }
    // Füllungen: Füllgewicht je Kammerfläche
    for pc in &project.pieces {
        if let Some(f) = &pc.filling {
            let g = net_area(pc) / 1e6 * f.weight;
            let (kind, key) = match f.kind {
                crate::FillKind::Down { fill_power } => (
                    format!("Daunen {fill_power:.0} cuin"),
                    format!("daunen:{fill_power:.0}"),
                ),
                crate::FillKind::Batting { thickness } => (
                    format!("Vlies {thickness:.0} mm"),
                    format!("vlies:{thickness:.0}"),
                ),
            };
            lines.push(BomLine {
                group: "Füllung",
                key,
                item: format!("{kind} in {}", pc.name),
                quantity: g,
                unit: "g",
                unit_price: None,
                grams: g,
            });
        }
    }
    for l in &mut lines {
        l.unit_price = project.bom_prices.get(&l.key).copied();
    }
    Bom { lines }
}
