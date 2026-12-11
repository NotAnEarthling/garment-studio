# Projektdateien des Referenzprogramms lesen

Garment Studio liest die Projektdateien des Referenzprogramms (`.zprj` mit Figur
und Szene, `.zpac` nur Kleidung) über **Datei → Schnitt importieren** oder als
Vorlage aus einem eingehängten Bibliotheksordner. Code: `gs-export/src/ref_project/`.

Das Format ist ausschließlich aus eigenen Exporten abgeleitet (ein Schnitt
ungenäht, mit Figur, genäht und simuliert, zwei Lagen). Beispieldateien liegen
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

## Was übernommen wird

* Schnittteile mit Namen, Kontur (verdichtet wie beim DXF-Import, Nahtenden
  bleiben Ecken), Blattlage, Fadenlauf, Lage.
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
und Einstellungen. Kurvenlinien mit Kurvenpunkten werden als Bézierkurven
gelesen; dafür gab es noch keine Beispieldatei.

## Eigene Dateien prüfen

```
# PowerShell
$env:GS_REF_DIR = "<Ordner mit den eigenen Dateien>"
cargo test -p gs-export eigene_dateien -- --nocapture
```

liest alle `.zprj`/`.zpac` im Ordner, prüft gleiche Nahtlängen beider Seiten
und bei simulierten Dateien, dass die Nahtenden aufeinander liegen.
