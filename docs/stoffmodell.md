# Stoffmodell

Stand 2026-12-03.

## Membran je Dreieck

Kette, Schuss und Schub werden getrennt gerechnet. Jedes Dreieck kennt seine Ruhelage
im Fadenlauf-System (Kette, Schuss) und daraus die Verformung `F`. Je Teilschritt löst
der Solver drei XPBD-Bedingungen nacheinander:

| Bedingung | Maß | Steifigkeit |
|---|---|---|
| Dehnung Kette | Länge der verformten Kettrichtung − 1 | `stretch_warp` (N/m) · Fläche |
| Dehnung Schuss | Länge der verformten Schussrichtung − 1 | `stretch_weft` (N/m) · Fläche |
| Schub | Kosinus zwischen Kette und Schuss (0 in Ruhe) | `shear` (N/m) · Fläche |

Vorher lag die Zugsteifigkeit auf den Netzkanten, und der Schub ging nur über den Winkel
der Kante ein. Jetzt fällt schräg geschnittener Stoff (Bias) so weich, wie sein
Schubwert sagt, unabhängig davon, wie das Netz liegt.

**Dehngrenze.** Über `stretch_limit` (z. B. 4 % bei Gewebe, 35 % bei Jersey) wird der
Stoff um `stretch_stiffening` steifer, stetig übergeblendet. Das bildet nach, dass
Gewebe erst leicht nachgibt, bis die Fäden gestreckt sind, und hält Achseln und
Schultern auf Spannung, ohne den Stoff im Normalbereich hart zu machen.

**Innere Dämpfung.** `damping` (0 bis 1) bremst die Änderung von Biegung und Schub
(XPBD-Dämpfung, γ = τ / Δt mit τ = 0,3 ms bei Dämpfung 1). Auf der steifen Dehnung
bliebe sonst bei gleich vielen Teilschritten mehr Restdehnung. Die Ruhelage ändert sich
nicht; Seide schwingt nach, Leder und Neopren kommen sofort zur Ruhe.

## Beruhigung nach dem Nähen

Genähte Kleidung bekommt nach dem Zusammenziehen der Nähte eine zeitlich begrenzte
Zusatzdämpfung (`settle_damping`, 8 /s): Sie setzt mit dem Verschweißen ein, wirkt
1,5 s voll und läuft in 1 s aus. Ohne sie pendelt ein loser Saum mit einer Periode von
etwa einer halben Sekunde vor und zurück, denn die Luftdämpfung (0,6 /s) bremst ihn kaum
und die Umkehrbremse greift nur bei langsamem Zittern. Das T-Shirt auf der Männerfigur
liegt so nach 1,97 s statt 4,2 s ruhig (weniger als 0,5 mm je Bild,
`cargo run --release -p gs-sim --example ruhezeit`), Dehnung und Nähte bleiben gleich.
Einzelne Stoffstücke (Fallversuch, Eichung) sind nicht betroffen. Bekommt der Solver eine
neue Figur (`set_body`, Figurwechsel), endet die Beruhigung, damit sie das Mitführen nicht
ausbremst.

## Biegung

Das quadratische Scharniermodell bleibt. Neu ist, dass die Biegesteifigkeit aus vier
Richtungen kommt: Kette, Schuss, schräg rechts und schräg links (45° zur Kette). Dazwischen
wird mit a₀ + a₁·cos 2φ + a₂·sin 2φ + a₃·cos 4φ glatt interpoliert. Ohne eigene
Schrägwerte ergibt das genau das bisherige Kette·cos² + Schuss·sin². Köper (Denim,
Gabardine) biegt schräg rechts und links verschieden.

Das Knicken (Restanteil der Biegesteifigkeit nach dem Knick) gibt es jetzt getrennt für
Kette, Schuss und schräg.

## Stoffbibliothek

37 Stoffe in vier Gruppen: leichte Gewebe (Chiffon, Georgette, Crêpe de Chine, Voile,
Batist, Challis, Organza, Taft, Ripstop …), mittlere und schwere Gewebe (Popeline,
Oxford, Chambray, Leinen, Wollcrêpe, Gabardine, Flanell, Tweed, Cord, Denim leicht und
schwer, Canvas, Samt), Maschenware (Jersey, Viskosejersey, Interlock, Rippstrick, Sweat,
Fleece, Grobstrick, Elastan-Tricot, Tüll, Neopren) und Leder (Nappa, Velours, Kunstleder).

Die Zug- und Biegewerte liegen in der Größenordnung veröffentlichter Messungen. Die
Biegung jedes Stoffs ist am Fallversuch (Probe 30 cm, Teller 18 cm, Netz 8 mm) auf einen
Fallkoeffizienten geeicht: Jersey, Satin, Popeline, Denim und Leder auf den
Referenz-Abgleich (`docs/referenz-abgleich.md`), die übrigen auf die Mitte
veröffentlichter Werte für die Stoffart. Alle treffen ihr Ziel auf ±0,02.

```
cargo run --release -p gs-sim --example fallversuch      # Fallkoeffizienten der Bibliothek
cargo run --release -p gs-sim --example eichen -- denim  # Biegung neu eichen
cargo test --release -p gs-sim -- --ignored bibliothek   # alle Stoffe prüfen (einige Minuten)
```

Im Programm bietet die Stoffauswahl eines Teils zusätzlich alle Bibliotheksstoffe an, die
das Projekt noch nicht hat.

## Qualitätsstufen

| Stufe | Netzweite | Teilschritte |
|---|---|---|
| Entwurf | 16 mm | 20 |
| Standard | 10 mm | 60 |
| Fein | 6 mm | 80 |
| Sehr fein | 4 mm | 100 |

Feinere Netze geben schmalere Falten. Die Rechenzeit wächst etwa quadratisch mit der
Feinheit (Standard auf einer RTX 2070 Super: 2,7 ms je Bild).

## Lagen

Jedes Teil hat eine Lage (`Piece::layer`, 0 = innen). Höhere Lagen werden beim Anordnen
1,2 cm je Lage weiter außen angelegt. In der Selbstkollision entscheidet bei Teilen
verschiedener Lagen nicht die Seite im vorigen Teilschritt, sondern die Lage: Die äußere
gehört auf die Außenseite (Seite der Dreiecksnormale, die angelegten Teile zeigen mit der
Normale vom Körper weg). Nur die äußere Lage weicht aus, greift bis eine Rasterzelle tief
und rückt höchstens 0,5 mm je Teilschritt; diese Verschiebung wandert auch in die vorige
Lage, erzeugt also keinen Schwung. So lösen sich auch Lagen, die verkehrt herum
ineinander hängen.
