# Projektdatei des Referenzprogramms (`*.zprj`)

Garment Studio kann Projektdateien des Referenzprogramms lesen (Bibliothek,
Importer `ref.project`) und deren Dokument byte-genau zurückschreiben
(`gs_library::refproj`). Der Aufbau wurde ausschließlich an selbst
gespeicherten eigenen Dateien ermittelt. Beispieldateien liegen nicht im
Repository; der Test `echte_dateien` liest sie aus einem lokalen Ordner:

    GS_REFPROJ_DIR=/pfad/zu/eigenen/dateien cargo test -p gs-library echte_dateien -- --ignored

## Container

| Ebene | Inhalt |
|---|---|
| `*.zprj` | Kopf (Kennung ` ZPRJ`, Programmversion, PNG-Vorschaubilder), dahinter ZIP (Deflate). ZIP-Versätze relativ zum Archivbeginn. |
| im ZIP | `<name>.zpac` (Kleidung), `<name>.xml` (Umgebung), `.osw`, `.vmp`/`.vlp`/`.vrp` (Ansicht), `*.json` (Anzeige-Einstellungen). Ein leeres Projekt hat kein `.zpac`. |
| `*.zpac` | Kopf (` ZPAC`) + ZIP: `<name>.pac` (Dokument) und vom Programm mitgeschriebene Texturen/Zubehörmodelle. |

## Dokument `.pac`

Baum aus Tabellen und Listen, alle Zahlen Little Endian.

* **Tabelle (Typ 22):** `n: u8`, `n` × Schlüssellänge (u8), `n` × Typ (u8),
  `n` × Wertlänge (u32), dann je Eintrag Schlüssel + Wert.
* **Liste (Typ 20):** `n: u32`; wenn `n > 0`: Elementtyp (u8), `n` × Länge (u32), Elemente.
* **Werte:** 1 bool, 4 i32, 5 u32, 6 f32, 10 vec2, 11 vec3, 12 vec4,
  13 mat3 (9 × f32, Spalten), 14 mat4, 15 Text (UTF-8), sonst Rohbytes.
* Schlüssel tragen ein Typpräfix (`f…`, `ui…`, `qs…`, `map…`, `list…`);
  Texte stehen oft doppelt (`qsName` und `qsNameUTF8`).

## Was übernommen wird

| Dokument | Garment Studio |
|---|---|
| `mapPatternEditor.mapPatternList.listPattern[i]` | Schnittteil `teil-<i+1>`, Name aus `mapElement.qsNameUTF8` |
| `…mapShape2D.listPoint[k].v2Position` (mm, y nach oben) | Konturpunkte |
| `…mapShape2D.listLine[k]` (`uiStartPointIndex` → `uiEndPointIndex`) | Kante k |
| `…mapShape2D.mapTransformer2D.m3Matrix` Verschiebung | Lage auf dem Blatt (`sheet`) |
| `…mapFabricShape2D.iFabricIndex` | Stoff des Teils |
| `mapPatternEditor.mapSeamLinePairGroup.listSeamLinePairGroup[g]` | Naht `naht-<g+1>` |
| `listParamLineGroup0/1[]`: `uiSelfIndex` (Teil), `uiStartIndex`…`uiEndIndex` (Linien), `fRatioStart/End`, `bDirection` (vorwärts) | Nahtseiten A/B, M:N über mehrere Kanten; gleiche Laufrichtung → `Same`, sonst `Opposite` |
| `listFabric[j].qsFabricNameUTF8` | Stoffname |
| `listFabric[j].mapPhysical.fThickness` (mm) | Dicke |
| `…fDensity` (g/mm²) | Flächengewicht × 10⁶ g/m² |
| `…fFriction` | Reibung |

Geprüft (Differenzdateien): Dicke 0,5 → 0,8 mm ändert nur `fThickness`;
Gewicht in der Oberfläche 27 → 50 ändert `fDensity` 0,000300 → 0,000530.

## Offen

* Steifigkeiten (`fSuK`, `fSvK`, `fHK`, `fBuK`, `fBvK`, `fBhK`, Knicken,
  nichtlineare Tabellen): Einheiten noch nicht geeicht, daher Garment-Studio-Werte.
* Gebogene Kanten: bisher nur Polylinien (z. B. aus DXF) gesehen; echte
  Kurvenlinien (`iLineType ≠ 0`) werden gezählt und als Gerade übernommen.
* `listClothFileInfo` enthält bei jedem Speichern neue Schlüsselwerte
  (`qsEncKey`, `sEncKey2`). Ob das Programm eine von Garment Studio geänderte
  Datei annimmt, ist noch ungeprüft.
* Figuren, Anordnung im 3D-Raum, Simulationszustand, Gradierung, Zubehör.
