# Steuerung durch KI-Assistenten (MCP)

Garment Studio bringt einen Server für das [Model Context Protocol](https://modelcontextprotocol.io)
mit: `garment-studio-mcp`. Ein KI-Assistent wie Claude (Claude Code, Claude Desktop) oder jedes
andere MCP-Programm kann damit Projekte öffnen, Stoffe und Nähte setzen, die Figur wählen,
simulieren, Bilder ansehen und exportieren, ohne Klicks auf dem Bildschirm nachzuahmen.

Der Server arbeitet auf zwei Arten:

- **Ohne Fenster** (Vorgabe): ein eigenes Studio im Hintergrund. Gut für Abläufe in Serie,
  Vergleiche und Bilder; rechnet auf der GPU, mit `--cpu` auf der CPU (bitgleich wiederholbar).
- **In der laufenden App**: In Garment Studio unter **Datei → Steuerung durch KI erlauben**
  einschalten (oder die App mit `--steuerung` starten). Dann wirken alle Werkzeuge direkt auf das
  offene Fenster; jede Änderung ist sofort zu sehen und lässt sich mit Strg+Z zurücknehmen.
  Der Assistent verbindet sich mit dem Werkzeug `app_verbinden` (oder der Server startet mit
  `--app`). Der Kanal ist nur auf diesem Rechner erreichbar (`127.0.0.1`) und durch ein
  zufälliges Zugangswort geschützt, das die App in `%TEMP%\garment-studio-steuerung.json`
  ablegt (unter Linux/macOS im Temp-Ordner).

## Bauen

```
cargo build --release -p gs-mcp
```

Das Programm liegt danach unter `target/release/garment-studio-mcp(.exe)`. Die CI legt es unter
Windows zusammen mit `garment-studio.exe` als Download ab.

## Eintragen

Die Beispiele nehmen an, dass die Programme unter `E:\Garment Studio\` liegen; den Pfad
entsprechend anpassen.

**Claude Code** (für alle Projekte des Benutzers):

```
claude mcp add --scope user garment-studio -- "E:\Garment Studio\garment-studio-mcp.exe"
```

Mit `claude mcp list` prüfen; in einer Sitzung zeigt `/mcp` den Server und seine Werkzeuge.
Soll der Assistent immer die offene App steuern, `--app` anhängen:
`claude mcp add --scope user garment-studio -- "E:\Garment Studio\garment-studio-mcp.exe" --app`.

**Claude Desktop**: Einstellungen → Entwickler → Konfiguration bearbeiten öffnet
`%APPDATA%\Claude\claude_desktop_config.json`. Dort eintragen und Claude Desktop neu starten:

```json
{
  "mcpServers": {
    "garment-studio": {
      "command": "E:\\Garment Studio\\garment-studio-mcp.exe",
      "args": []
    }
  }
}
```

Andere MCP-Programme starten den Server genauso als Kindprozess und sprechen über
stdin/stdout (eine JSON-RPC-Nachricht je Zeile). Unterstützt sind die Protokollfassungen
2024-11-05 bis 2026-07-28.

## Werkzeuge

| Werkzeug | Wirkung |
| --- | --- |
| `status` | Projekt, Teile, Figur, Stand der Simulation, Arbeitsweise |
| `katalog` | Vorlagen, Stoffe der Bibliothek, Grundfiguren, Posen, Körpermaße, Größen, Ansichten, Formate |
| `projekt_neu` | Neues Projekt aus einer Vorlage (T-Shirt, Hemd, Jacke, Röcke, Lagentest, leer) |
| `projekt_oeffnen` | `.garment.json`, DXF-AAMA/ASTM (+ `.rul`), PLT, PDF/AI, `.zprj`/`.zpac` |
| `projekt_speichern` | als `.garment.json` |
| `projekt_lesen` | Projekt, ein Teil (mit Kantenlängen), eine Naht oder ein Stoff als JSON |
| `befehle` | beliebige Bearbeitungsbefehle als JSON, genau wie die Oberfläche (siehe unten) |
| `rueckgaengig`, `wiederholen` | Verlauf |
| `stoff_setzen` | Stoff aus Projekt oder Bibliothek auf Teile legen |
| `naht_setzen` | zwei Kanten oder Abschnitte vernähen |
| `figur_setzen` | Grundfigur, Pose, Konfektionsgröße, Körpermaße, Stuhl/Fahrrad |
| `figur_laden` | Figur aus OBJ, GLB/glTF, FBX, DAE, VRM, USD |
| `simulieren` | feste Anzahl Bilder oder bis der Stoff ruht; Rechenweg GPU oder CPU |
| `simulation_zuruecksetzen` | Stoff neu anlegen |
| `kennzahlen` | Nahtabstand, Dehnung, Punkte in der Figur, Abstand zur Figur |
| `karte` | Auswertungskarte Dehnung, Spannung, Passform oder Druck: Zahlen gesamt und je Teil, dazu ein eingefärbtes Bild |
| `bild` | PNG der 3D-Ansicht (benannte Ansicht oder eigene Kamera), optional als Datei |
| `exportieren` | Projekt, GLB, OBJ, FBX, USDA, DXF, DXF-AAMA, PLT, PDF (A4/Plotter), SVG |
| `app_verbinden`, `app_trennen` | zwischen offener App und Studio ohne Fenster wechseln |

### Befehle

`befehle` nimmt eine Liste von Befehlen des Dokuments (`gs_model::Command`). Außen steht der
Name, innen die Felder in camelCase wie in der Projektdatei; Längen in mm:

```json
{"befehle": [
  {"SetPieceFabric": {"id": "front", "fabricId": "denim"}},
  {"MovePoint": {"id": "front", "index": 2, "x": 120, "y": 40}},
  {"AddDart": {"id": "front", "edge": 1, "fraction": 0.5, "width": 20, "depth": 90, "seamId": "abn1"}},
  {"SetQuality": {"resolution": 10, "substeps": 60}},
  {"RemovePiece": "sleeve-l"}
]}
```

Schlägt ein Befehl fehl, werden alle Befehle dieses Aufrufs zurückgenommen
(`"alles_oder_nichts": false` behält die davor). Kennungen und Kantennummern liefert
`projekt_lesen`; Kante *i* läuft von Konturpunkt *i* zu *i*+1.

## Aufbau

- `gs_mcp::rpc` – Protokoll (JSON-RPC über stdio, `initialize` und `server/discover`)
- `gs_mcp::tools` – Werkzeuge und ihre Schemata, gegen die Schnittstelle `gs_mcp::Host`
- `gs_mcp::headless::Studio` – Host ohne Fenster
- `gs-app/src/remote.rs` – Host der App; `gs_mcp::bridge` – lokaler Steuerkanal
