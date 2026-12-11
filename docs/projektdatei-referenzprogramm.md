# Projektdateien des Referenzprogramms lesen

Garment Studio liest die Projektdateien des Referenzprogramms (`.zprj` mit Figur
und Szene, `.zpac` nur Kleidung) über **Datei → Schnitt importieren** oder als
Vorlage aus einem eingehängten Bibliotheksordner. Code: `gs-export/src/ref_project/`.

Das Format ist ausschließlich aus eigenen Exporten abgeleitet (ein Schnitt
ungenäht, mit Figur, genäht und simuliert, zwei Lagen, Rechtecke mit Naht,
ein Rechteck mit Kurven und Abnäher). Beispieldateien liegen
nicht im Repository; die Tests bauen Dateien im selben Aufbau selbst.

## Aufbau

* Beide Dateiarten sind ZIP-Archive mit einem Vorspann vor dem Archiv. Eine
  `.zprj` enthält die `.zpac` der Kleidung, diese die Schnittdaten (`.pac`).
* Die `.pac` ist ein Baum aus benannten Werten (Tabellen, Listen, Blattwerte);
  Einzelheiten in `ref_project/tree.rs`. Längen sind in mm, Teilkoordinaten mit
  y nach oben, die 3D-Lage mit y nach oben und Blick der Figur nach +z.
* Teile: `mapPatternEditor/mapPatternList/listPattern`, Kontur in
  `mapShape2D` (`listPoint`, `listLine`), Lage auf dem Blatt in
  `mapTransformer2D/m3Matrix`, Lage innen/außen in `mapPatternDynamics/iLayer`.
* Nähte: `mapPatternEditor/mapSeamLinePairGroup/listSeamLinePairGroup`, je Seite
  Teil, erste und letzte Linie, Laufrichtung und Anteil auf der ersten/letzten
  Linie. Beide Seiten laufen gleichsinnig. Geprüft an der simulierten Lage: die
  Nahtenden beider Seiten fallen zusammen.
* Kurven: eine Linie mit zwei Kurvenpunkten ist eine kubische Bézierkurve, die
  Kurvenpunkte sind die Griffe (an eigener Datei auf 0,1 mm geprüft). Eine
  Linie mit einem Kurvenpunkt läuft durch diesen Punkt, folgt aber keiner
  einfachen Formel (quadratisch, kubisch, Kreisbogen passen nicht). Dafür
  werden die Netzpunkte der Linie aus der Datei genommen (`listMeshPoint` an
  der Linie, Ruhelage `mapMesh2D/baRest` in Blattkoordinaten); fehlt das Netz,
  wird mit einer quadratischen Kurve durch den Punkt genähert.
* Innenformen: `listInnerShape` am Teil, mit eigener Verschiebung
  (`mapTransformer2D`), `bHole` für Ausschnitte. Ein Abnäher im Teil ist eine
  Innenform, deren Linien miteinander vernäht sind; die Nahtseite trägt dann
  `uiDepth` = 2 und `uiShapeIndex` (Kontur: `uiDepth` = 1).

## Was übernommen wird

* Schnittteile mit Namen, Kontur (verdichtet wie beim DXF-Import; Nahtenden
  und Knicke zwischen langen geraden Linien bleiben Ecken), Kurven, Blattlage,
  Fadenlauf, Lage.
* Innenformen als Innenformen des Teils. Abnäher im Teil (Naht an einer
  Innenform) werden noch nicht genäht: die Form wird übernommen, aber nicht
  als Loch, und ein Hinweis nennt das Teil.
* Nähte, auch über viele Kanten und Teilstrecken.
* Stoffe mit Namen und Flächengewicht; die übrigen Kennwerte kommen vom
  Baumwolljersey, weil die Einheiten der Steifigkeiten noch nicht geeicht sind.
* Anordnung: aus der simulierten Lage (Arm links/rechts, vorn/hinten), sonst
  aus dem Teilnamen.

In der Bibliothek erscheint eine Projektdatei als Vorlage und ihre Stoffe als
eigene Stoffeinträge.

## Zurückschreiben

`write_document` ersetzt die Schnittdaten in einer bestehenden `.zprj`/`.zpac`;
Vorspann und alle übrigen Einträge bleiben inhaltlich gleich. Lesen und
Schreiben der Schnittdaten ist byte-genau (an den eigenen Dateien geprüft). Ob
das Referenzprogramm eine geänderte Datei annimmt, ist noch nicht geprüft.

Nicht gelesen werden Figur, mitgelieferte Inhalte (Texturen, Zubehör-Modelle)
und Einstellungen.

## Eigene Dateien prüfen

```
# PowerShell
$env:GS_REF_DIR = "<Ordner mit den eigenen Dateien>"
cargo test -p gs-export eigene_dateien -- --nocapture
```

liest alle `.zprj`/`.zpac` im Ordner, prüft gleiche Nahtlängen beider Seiten
und bei simulierten Dateien, dass die Nahtenden aufeinander liegen.
