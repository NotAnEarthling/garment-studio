# Gradierung und Schnitt-Ausgabe

## Größensatz

Ein Projekt kann einen Größensatz haben (`Project.grading`): eine Liste von
Größen mit Schrittwert gegenüber der gezeichneten Grundgröße. Jeder Konturpunkt
trägt eine Gradierregel (`OutlinePoint.grade`), die Verschiebung in mm je
Größenschritt. Ungleiche Sprünge (etwa 6 statt 4 cm Umfang ab Größe 44) sind
gebrochene Schrittwerte (46 = 4,5 Schritte über 38).

- `gs_model::grading::graded(projekt, größe)` liefert das Projekt in einer
  Größe. Innenlinien, Innenformen ohne eigene Regeln und Pins folgen der Kontur
  über eine abstandsgewichtete Mittelung der Punktregeln.
- Simuliert und exportiert wird die aktive Größe (`grading::active`).
  Gezeichnet und bearbeitet wird immer die Grundgröße; im Schnittfenster liegen
  die übrigen Größen als farbige Umrisse darum (Legende unten links).
- „Proportional gradieren“ setzt die Regeln eines Teils so, dass die ganze
  Breite und die Länge je Größe um feste Maße wachsen; die Oberkante bleibt
  stehen. Einzelne Punkte lassen sich danach von Hand anpassen.
- Eingefügte Punkte bekommen die gemittelte Regel ihrer Nachbarn, Spiegeln und
  Aufklappen drehen die Regeln mit.
- „Figur wechselt mit der Größe“ stellt die Menschenfigur beim Größenwechsel auf
  dieselbe Konfektionsgröße (Brust, Taille, Hüfte nach Größentabelle).

Vorlage: *Datei → T-Shirt-Vorlage mit Größen 34–46*. Vorder- und Rückenteil
werden je Größe 20 mm breiter (4 cm Umfang) und 6 mm länger, die Ärmel 8 mm
weiter und 5 mm länger.

![Oberfläche mit Größensatz, Größe 46 aktiv](bilder/gradierung-oberflaeche.png)

![T-Shirt in 34, 38 und 46 auf der Figur derselben Größe](bilder/gradierung-34-38-46.png)

## Ausgabe (Datei → Schnitt ausgeben)

| Format | Inhalt |
|---|---|
| PDF auf A4 | Maßstab 1:1, Kacheln mit Rahmen, Passkreuzen und Blattnamen (A1, A2 …); leere Kacheln entfallen. Kopfstreifen mit Größenlegende und Prüfquadrat 5 cm. |
| PDF als ein Blatt | Für Plotter und Copyshop, Blattgröße = Anordnung. |
| DXF | ASCII R12, Millimeter, Ebenen nach ASTM D6673 / AAMA: 1 Schnittkante, 4 Knipse, 7 Fadenlauf, 8 Innenlinien, 11 Ausschnitte, 14 Nählinie, 15 Beschriftung. Jedes Teil ist ein Block je Größe mit „Piece Name“, „Size“, „Material“. |
| SVG | Millimeter, für Vektorprogramme. |

Mehrere Größen liegen als Größensatz übereinander, je Größe eine Farbe. Knipse
sitzen in der Mitte gebogener Nahtseiten (die Seiten werden über die
Bogenlänge abgebildet, also treffen sich die Mitten) und an Abschnittsenden
von M:N-Nähten. Die Teile werden in Reihen bis zur eingestellten Breite
(Stoffbreite) gelegt.

Beispieldateien: `cargo run -p gs-export --example schnitt -- <Ordner>`.

![Größensatz als PDF](bilder/schnitt-groessensatz.png)
