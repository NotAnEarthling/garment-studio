# Garment Studio

Ein Open-Source-Programm für 3D-Design von Kleidung: Schnittteile in 2D zeichnen, Nähte
festlegen, auf einer Figur simulieren und als GLB mit Skelettgewichten für Spiele exportieren.

Das Programm ist in Rust geschrieben und rechnet und zeichnet über [wgpu](https://wgpu.rs)
(DirectX 12, Vulkan oder Metal). Die Oberfläche ist [egui](https://github.com/emilk/egui).
Windows ist die Hauptplattform, Linux und macOS laufen mit.

![Programmfenster](docs/bilder/programm.png)

## Stand: Etappe 1 (Kern)

- **Schnitt:** Teile mit Ecken und Kurven, Punkte ziehen, einfügen (Doppelklick auf eine Kante),
  löschen (Entf), zwischen eckig und rund umschalten (Rechtsklick), neue Teile zeichnen.
- **Nähte:** zwei Kanten nacheinander anklicken. Richtung lässt sich umkehren.
- **Simulation:** XPBD mit Teilschritten und Graphfärbung, auf der GPU (Compute-Shader) oder
  parallel auf der CPU. Körperkollision über ein Abstandsfeld. Der Stoff lässt sich in der
  3D-Ansicht greifen und ziehen.
- **Avatar:** realistische Menschenfiguren aus den CC0-Daten von MakeHuman/MPFB (siehe unten),
  die einfache Schaufensterpuppe mit 17 Knochen oder eine eigene GLB-Datei mit Skelett.
- **Export:** GLB mit UVs, Normalen und Skin-Gewichten, die vom Avatar übertragen werden.
  Die Datei besteht den Khronos glTF-Validator ohne Fehler.
- **Dateien:** Projekte als `.garment.json`. Dateien aus der früheren Web-Fassung lassen sich öffnen.
- Rückgängig und Wiederholen für alle Änderungen.

## Stand: Etappe 1b

- **Nähte M:N und freie Nähte:** eine Nahtseite darf aus mehreren Kantenabschnitten bestehen
  (etwa ein Bund gegen Vorder- und Rückenteil), und ein Abschnitt darf mitten auf einer Kante
  beginnen und enden. Ungleich lange Seiten werden gleichmäßig aufeinander verteilt.
- **Anordnungspunkte:** zwölf Plätze (vorn, hinten, Seiten, Ober- und Unterarme, Beine vorn und
  hinten). Die Zylinder dafür werden aus der Figur selbst abgeleitet (Brust, Taille, Hüfte,
  Schritt, Arm- und Beinachsen), gelten also auch für importierte Avatare. Rumpfteile unterhalb
  der Brust (Röcke, Hosenbund) werden eng elliptisch um Taille und Hüfte gelegt.
- **Pins, Einfrieren, Deaktivieren:** Pins halten einen Stoffpunkt im Raum, eingefrorene Teile
  bleiben stehen und lassen andere Teile anstoßen und annähen, deaktivierte Teile fehlen mitsamt
  ihren Nähten. Pins und Einfrieren wirken sofort, ohne die Simulation neu zu starten.
- **Innenlinien, Innenformen, Löcher:** Innenlinien werden zu Netzkanten, ein Faltwinkel faltet
  das Teil dort (180° = flach). Innenformen bleiben Netz oder werden als Loch ausgeschnitten.
- Neue Vorlage **Rock** mit M:N-Bund, Falte und Taschenform.

| Rock: vorher und nachher (3 s simuliert) |
| --- |
| ![Rock schräg](docs/bilder/rock-vergleich-schraeg.png) |

| T-Shirt: vorher (Teile um die Figur gelegt) und nachher (3 s simuliert) |
| --- |
| ![Vergleich schräg](docs/bilder/vergleich-schraeg.png) |
| ![Vergleich hinten](docs/bilder/vergleich-hinten.png) |

## Menschenfiguren

Fenster **Datei → Menschenfigur anpassen …**:

- **Grundfiguren:** Frau (Gr. 38 und 44), Mann (Gr. 50 und 56), Kind (Gr. 146).
- **Körperbau:** weiblich–männlich, Alter (11 bis 90 Jahre), Muskeln, Körperfett, Brust
  (Volumen, Festigkeit, Form: flacher und Tropfenform; voreingestellt rund und leicht
  birnenförmig, ohne Brustwarzen).
- **16 Maße in cm:** Körpergröße, Brust, Unterbrust, Taille, Hüfte, Hals, Schulterbreite,
  Rückenlänge, Armlänge, Oberarm, Handgelenk, Schrittlänge, Oberschenkel, Knie, Wade, Knöchel.
  Ein festgelegtes Maß wird eingepasst (Umfänge wie mit dem Maßband als konvexe Hülle des
  Körperschnitts gemessen), freie Maße folgen dem Körperbau.
- **Posen:** A-Pose, T-Pose, Stehen mit hängenden Armen, Gehen, Hände an der Hüfte, Sitzen.
  Verformt wird mit Dual-Quaternion-Skinning.
- **Aussehen:** Hautfarben mit weicher Lichtstreuung und Umgebungsverdeckung, Augen mit Iris,
  aufgemalter Kurzhaarschnitt (abschaltbar, Haarfarbe wählbar), Augenbrauen und Lippen,
  aufgemalte Unterwäsche (abschaltbar). Der Körper wird einmal glatt unterteilt
  (Loop-Unterteilung).
- **Skelett:** 53 Knochen mit den Namen des MPFB-Rigs „game_engine“ (wie in SaddleQuest). Die
  gewählte Pose ist die Bindehaltung im GLB-Export.
- **Kollision:** Abstandsfeld aus dem Körpernetz, wie bei der Puppe.
- Einstellungen lassen sich als `.gsavatar.json` speichern und laden.

| Grundfiguren | Posen |
| --- | --- |
| ![Grundfiguren](docs/bilder/avatar-figuren.png) | ![Posen](docs/bilder/avatar-posen.png) |

| Gesicht und Haar: Frau, Mann, Kind (vorn, schräg, hinten) |
| --- |
| ![Gesichter](docs/bilder/avatar-haar.png) |

| Brustform in der Voreinstellung (rund, leicht birnenförmig), ohne und mit Unterwäsche |
| --- |
| ![Brustform](docs/bilder/avatar-brust.png) |

![T-Shirt auf Frau und Mann](docs/bilder/avatar-tshirt.png)

Die Figurdaten stehen unter CC0 1.0, Herkunft und Umwandlung in
[`crates/gs-avatar/assets/README.md`](crates/gs-avatar/assets/README.md).

## Kleidung folgt der Figur

Liegt schon simulierter Stoff auf der Figur, wird er beim Wechsel von Grundfigur, Größe, Maßen,
Körperbau oder Pose nicht neu angelegt, sondern mitgeführt:

- Jeder Stoffpunkt wird an die nächste Stelle der Körperoberfläche gebunden (Dreieck, Lage im
  Dreieck, Abstand). Liegt er zwischen zwei Körperteilen (Achsel, zwischen den Beinen), folgt er
  beiden gewichtet, statt an einem allein zu hängen.
- Die Figur wandert in Stufen von höchstens 2,5 cm von der alten zur neuen Form. Je Stufe wird
  der Stoff mitgeführt, die Verschiebung über das Stoffnetz geglättet und einige Bilder lang
  simuliert. So schiebt der wachsende oder sich bewegende Körper den Stoff vor sich her, statt
  durch ihn hindurchzuwachsen. Die Abstandsfelder der Zwischenformen werden im Hintergrund
  gebacken; die Figur wandert im Fenster sichtbar mit.
- Nähte bleiben geschlossen, Pins und eingefrorene Teile bleiben stehen.
- Der Stoff hält 3 mm Abstand zur Haut (Zuschlag auf das Abstandsfeld), damit gewölbte Stellen
  wie Schulterblatt, Achsel und Knie nicht zwischen den Stoffpunkten durchschauen. Geprüft wird
  das mit `gs_sim::refit::body_through_cloth` (Bilder: `gs-shots <ordner> durch`).
- Das klappt zwischen allen Menschenfiguren (gleiches Netz). Beim Wechsel zur Puppe oder zu
  einer importierten Figur wird der Stoff wie bisher neu angelegt.

Typischer Ablauf: Kleidung in der A-Pose anziehen, dann Pose wählen. Direkt in einer Pose wie
„Gehen“ angelegt, verfangen sich die Teile leicht; mitgeführt sitzt die Kleidung sauber.

**Konfektionsgrößen:** Im Avatar-Fenster setzt **Größe** Brust, Taille und Hüfte nach
Damen- (34–54), Herren- (44–62) oder Kindergrößen (116–164, dort auch die Körpergröße).
Die Werte sind Richtwerte nach gängigen deutschen Größentabellen. Angezeigt wird die Größe,
die der aktuellen Figur am nächsten kommt.

| T-Shirt auf Frau Gr. 38 (A-Pose), dann mitgeführt auf Gr. 44, „Gehen“ und „Hände an der Hüfte“ |
| --- |
| ![Shirt folgt der Figur](docs/bilder/figurwechsel-shirt.png) |

| Rock: Gr. 38, Gr. 44, „Gehen“, „Sitzen“ (ohne Stuhl hängt das Rückenteil frei) |
| --- |
| ![Rock folgt der Figur](docs/bilder/figurwechsel-rock.png) |

Zum Vergleich ohne Mitführen: dasselbe Shirt auf Gr. 44, der Körper wächst durch den Stoff.

<img src="docs/bilder/figurwechsel-shirt-ohne.png" width="260" alt="ohne Mitführen">

## Stuhl und Fahrrad

Zu den Posen **Sitzen** und **Radfahren** gibt es einen passenden Kollisionskörper, an dem der
Stoff anstößt und aufliegt (im Avatar-Fenster abschaltbar). Beide sind eigene Modelle aus
einfachen Grundkörpern (`gs_avatar::props`) und werden auf die Figur abgestimmt:

- **Stuhl:** Sitzfläche knapp (6 mm) unter Gesäß und Oberschenkeln, vorn mit Platz für die
  Waden, Lehne mit etwas Abstand hinter dem Rücken. Die Pose „Sitzen“ hat dafür waagerechte
  Oberschenkel.
- **Fahrrad** (Trekkingrad, Diamantrahmen): Die Pose „Radfahren“ neigt Becken und Rücken um
  etwa 35° vor, führt die Beine über eine Zwei-Glieder-Kette auf die Pedale (Knie unten noch
  30° gebeugt, Sitzrohr 73°), die Hände an den Lenker (Ellbogen leicht gebeugt, Finger um den
  Griff gelegt). Rahmen, Kurbellänge und Laufräder richten sich nach Körpergröße und
  Beinlänge; der Sattel folgt in der Höhe dem Körper. Das Skelett ist dasselbe wie in
  SaddleQuest, die Pose wird mit der Figur als Bindehaltung exportiert. Speichen und
  Kettenblatt werden nur gezeichnet.
- Figur und Requisit teilen sich ein Abstandsfeld. Beim Wechsel in die Pose wird der Stoff
  wie oben mitgeführt; danach hebt sich das Requisit in Stufen von 2,5 cm aus 30 cm Tiefe in
  seine Lage und drückt den Stoff, der unter dem Körper hängt, nach oben (wie beim Hinsetzen).

| Rock: Frau Gr. 38 in A-Pose simuliert, dann „Sitzen“ mit Stuhl |
| --- |
| ![Rock auf dem Stuhl](docs/bilder/requisit-rock-stuhl.png) |

| Zum Vergleich ohne Stuhl: das Rückenteil hängt frei |
| --- |
| ![Rock ohne Stuhl](docs/bilder/requisit-rock-ohne-stuhl.png) |

| Rock und T-Shirt auf dem Fahrrad |
| --- |
| ![Rock auf dem Fahrrad](docs/bilder/requisit-rock-rad.png) |
| ![Shirt auf dem Fahrrad](docs/bilder/requisit-shirt-rad.png) |

## Größen und Schnitt-Ausgabe

Ein Schnitt kann einen **Größensatz** haben (Damen 34–46, Herren 44–56, XS–XXL oder eigene
Größen). Jeder Punkt trägt eine Gradierregel (mm je Größe); „Proportional gradieren“ setzt sie
für ein ganzes Teil. Das Schnittfenster zeigt alle Größen als farbige Umrisse, simuliert wird
die gewählte Größe, auf Wunsch auf der Figur derselben Konfektionsgröße.
**Datei → Schnitt ausgeben** schreibt PDF (1:1 auf A4-Kacheln oder als Plotterblatt), DXF
(Ebenen nach ASTM D6673/AAMA, für Schnitt-CAD und Zuschnitt) und SVG, in einer oder allen
Größen. Einzelheiten: [docs/gradierung-und-ausgabe.md](docs/gradierung-und-ausgabe.md).

| T-Shirt in 34, 38 und 46, jeweils auf der Figur derselben Größe |
| --- |
| ![Größen 34, 38, 46](docs/bilder/gradierung-34-38-46.png) |

## Easy-Design (schneller Entwurf)

**Ansicht → Easy-Design-Modus** (oder Knopf „Easy-Design“) blendet die Schnittkonstruktion aus:
fertige Vorlage wählen (T-Shirt, Hemd, Jacke, Hoodie, Rock, Kräuselrock, Hose), Stoff und Farben setzen,
Druckmotive (PNG/JPEG mit Transparenz) auflegen und mit Reglern verschieben, drehen,
skalieren, oder direkt in der 3D-Ansicht anklicken und mit der Maus über den Stoff ziehen, auch
auf ein anderes Teil wie den Ärmel (Umschalt+Rad: Größe, Strg+Rad: Drehung). **Allover-Muster** wiederholen ein Bild als Kachel über
alle oder ausgewählte Teile, wie bedruckter Stoff vor dem Zuschnitt. Ein Motiv liegt auf dem Schnittteil wie ein echter Druck und verzieht sich mit dem
Stoff. Reicht es über eine Naht, läuft es auf dem angenähten Teil weiter (Schriftzug von der
Brust auf den Ärmel); „An der Naht abschneiden“ hält es auf seinem Teil.
**Bewegung:** Wind (Richtung, Stärke, Böen) und **Gehen** (die Figur geht auf der Stelle, der
Stoff schwingt mit) als Vorschau. **Video speichern** schreibt ein MP4 (H.264), auf Wunsch
einmal ganz um die Figur herum, mit laufendem Wind und Gang. **Bilder speichern** gibt PNG bis 4K aus, aus der aktuellen oder aus festen Ansichten,
auf Wunsch mit durchsichtigem Hintergrund. Farben und Motive stehen in der Projektdatei
(`design`) und ändern die Simulation nicht. Ohne Fenster:

```
gs-mockup --vorlage tshirt --farbe 1f3a5f --motiv logo.png \
          --motiv ruecken.png --teil back --y 500 --breite 300 \
          --groesse 3840x2160 --ansichten vorn,schraeg,hinten -o bilder
```

`--transparent` lässt den Hintergrund weg, `--dreh 72` schreibt Bilder für eine Drehung,
`--wind 30,6,0.6` (aus 30°, 6 m/s, Böen 0,6), `--gehen` und `--video dreh.mp4 --sekunden 6`
geben ein 360°-Video aus, `--abschneiden` hält das vorige Motiv auf seinem Teil,
`--speichern entwurf.garment.json` legt den Entwurf als Projekt ab. Die App öffnet ihn mit
`garment-studio entwurf.garment.json --easy`.

## Steuerung durch KI-Assistenten (MCP)

`garment-studio-mcp` ist ein Server für das Model Context Protocol. Claude und andere
Assistenten öffnen damit Projekte, setzen Stoffe, Nähte und Figur, simulieren, sehen sich
Bilder an und exportieren, entweder in einem Studio ohne Fenster oder direkt in der offenen App
(**Datei → Steuerung durch KI erlauben**). Eintragen in Claude Code:
`claude mcp add --scope user garment-studio -- "<Pfad>\garment-studio-mcp.exe"`.
Werkzeuge, Claude Desktop und Einzelheiten: [docs/fernsteuerung-mcp.md](docs/fernsteuerung-mcp.md).

## Starten

Rust installieren (<https://rustup.rs>), dann im Projektordner:

```
cargo run --release -p gs-app
```

Unter Windows braucht es dafür die „Build Tools for Visual Studio“ (C++-Workload), die der
Rust-Installer anbietet. Jede CI-Ausführung legt außerdem eine fertige `garment-studio.exe`
als Download ab.

### Bedienung

| Taste | Werkzeug |
| --- | --- |
| V | Auswählen: Teile und Punkte ziehen, Doppelklick fügt Punkt ein, Rechtsklick eckig/rund |
| P | Zeichnen: Punkte setzen, ersten Punkt anklicken oder Eingabe schließt die Form |
| N | Naht: Kante anklicken (ganze Kante) oder entlang ziehen (freier Abschnitt); mit Umschalt weitere Abschnitte derselben Seite, Eingabe schließt die Seite |
| I | Innenlinie: Punkte im Teil setzen, Eingabe oder Doppelklick beendet |
| O | Innenform: Punkte im Teil setzen, ersten Punkt anklicken oder Eingabe schließt |
| G | Stoff ziehen: in der 3D-Ansicht Stoff greifen |
| K | Pin: in der 3D-Ansicht Stoffpunkt anklicken, erneut anklicken löst ihn |
| Leertaste | Simulation starten oder anhalten |
| Strg+Z / Strg+Y | Rückgängig / Wiederholen |
| Strg+S / Strg+O | Speichern / Öffnen |

3D-Ansicht: linke Maustaste dreht, mittlere verschiebt, Mausrad zoomt.

## Aufbau

| Crate | Inhalt |
| --- | --- |
| `gs-model` | Dokument, Geometrie der Kontur, Befehle mit Verlauf, Dateiformat |
| `gs-mesh` | Vernetzung der Teile (Delaunay), Nahtpaare |
| `gs-avatar` | Menschenfigur (Maße, Skelett, Posen), Schaufensterpuppe, GLB-Import, Körperzylinder (`body`), Abstandsfeld |
| `gs-sim` | Simulation: Aufbau, CPU-Solver, GPU-Solver (`xpbd.wgsl`) |
| `gs-export` | UV-Layout, Gewichtsübertragung, GLB-Ausgabe |
| `gs-render` | 3D-Darstellung mit wgpu, Druckmotive, Bilder ohne Fenster (`gs-shots`, `gs-mockup`) |
| `gs-app` | Desktop-Programm |
| `gs-mcp` | MCP-Server `garment-studio-mcp`: Werkzeuge ohne Fenster oder für die laufende App |

## Prüfen

```
cargo test --workspace                       # alle Tests
GS_REQUIRE_GPU=1 cargo test -p gs-sim        # GPU-Tests erzwingen statt überspringen
cargo run --release -p gs-render --bin gs-shots   # Vorher/Nachher-Bilder nach docs/bilder
cargo run --release -p gs-render --bin gs-shots -- docs/bilder rock   # dasselbe für den Rock
cargo run --release -p gs-sim --bin gs-bench      # Rechenzeit je Netzweite und Teilschrittzahl
cargo run --release -p gs-render --bin gs-avatar-shots   # Bilder der Menschenfiguren nach docs/bilder
cargo run --release -p gs-render --bin gs-shots -- docs/bilder stoff-requisit   # Stoff auf Stuhl und Fahrrad
cargo run --release -p gs-render --bin gs-shots -- docs/bilder requisit         # nur Figuren mit Stuhl/Fahrrad
```

Die CI läuft unter Windows und Linux (dort mit Software-Vulkan, damit auch die GPU-Tests laufen),
prüft Formatierung, Clippy, Tests, den Release-Build, den exportierten GLB mit dem Khronos-Validator
und alle Abhängigkeiten auf freie Lizenzen (`deny.toml`).

## Voreinstellungen

Neue Teile bekommen 10 mm Netzweite, die Simulation 60 Teilschritte je Bild. Auf einer
RTX 2070 Super braucht das T-Shirt damit 2,7 ms je Bild bei höchstens 30 % Dehnung an
Achsel und Schulter. `gs-bench` misst die Werte auf jedem Rechner neu; ein Doppelklick auf
`gs-bench.exe` schreibt das Ergebnis nach `bench-ergebnis.txt` neben das Programm.

## Lizenzen der Abhängigkeiten

Nur freie, nicht ansteckende Lizenzen: MIT, Apache-2.0, BSD, ISC, Zlib, CC0 und gleichwertige.
Ausnahmen, die ebenfalls freizügig sind, stehen mit Begründung in `deny.toml`.

## Lizenz

Garment Studio ist Open Source und steht wahlweise unter der [MIT-Lizenz](LICENSE-MIT) oder
der [Apache-Lizenz 2.0](LICENSE-APACHE). Die Figurdaten von MakeHuman/MPFB stehen unter CC0 1.0.
