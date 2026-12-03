# Referenz-Abgleich: Fallversuch

Stand 2026-12-03. Dieselbe Fallprobe wurde in einer Referenz-Simulation mit typischen
Stoffeinstellungen gerechnet und das Ergebnis mit Garment Studio verglichen.

## Aufbau

- Teller: Säule r = 90 mm, Oberkante 500 mm
- Probe: Kreis r = 150 mm, flach auf 503 mm
- Referenz: passende Stoffeinstellung, 12 s simuliert, Ergebnis als OBJ ausgewertet
- Auswertung wie `gs_sim::drape::evaluate_drape` (Schattenumriss in 72 Sektoren)
- Garment Studio: `run_drape_cpu(stoff, 8 mm, 4 s)`

## Ergebnis

| Stoff | Referenz | Garment Studio vorher | nachher |
|---|---|---|---|
| Jersey | 0,25 | 0,35 | 0,25 |
| Satin | 0,36 | 0,44 | 0,37 |
| Popeline | 0,61 | 0,62 | 0,62 |
| Denim | 0,66 | 0,81 | 0,68 |
| Leder | 1,00 | 0,97 | 0,97 |
| Chiffon | 0,43 | 0,29 | 0,29 |

Angepasst wurde nur die Biegesteifigkeit (Jersey ×0,3, Denim ×0,6, Satin ×0,65).
Chiffon bleibt: Die Referenz fällt hier steifer als Satin, gemessene Werte für Chiffon
liegen bei 0,2 bis 0,3. Der Test `fallversuch_trifft_die_referenzwerte` hält die
übrigen fünf Werte auf ±0,06.

Einschränkung: Die Referenz hat auf einem Netz mit 721 Punkten (etwa 10 mm) gerechnet,
Garment Studio auf 8 mm.
