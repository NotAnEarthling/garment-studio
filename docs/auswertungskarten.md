# Auswertungskarten: Dehnung, Spannung, Passform, Druck

Stand 2026-12-11. Vier Karten zeigen, wie ein Kleidungsstück sitzt. Sie werden aus dem
laufenden Simulationsstand berechnet (`gs_sim::maps`), ohne den Solver zu ändern, und
sind bitgleich wiederholbar (feste Reihenfolge, keine Hash-Reihenfolge).

Im Programm: **Ansicht → Auswertungskarten**, dazu ein Fenster mit den Einstellungen.
Die Legende steht oben rechts in der 3D-Ansicht. Ein Klick mit dem Auswahlwerkzeug
oder **Strg+Klick** auf den Stoff zeigt den
Wert an der Stelle.

![Karten am weiten und engen T-Shirt](bilder/karten.png)

Oben das T-Shirt der Vorlage, unten dasselbe mit 20 % schmalerem Vorder- und
Rückenteil (`presets::tight_tshirt(0.8)`), Frau Gr. 38, 150 Bilder. Von links:
Dehnung (100 bis 120 %), Spannung (0 bis 100 kPa), Passform, Druck (0 bis 5 kPa).

![Dehnungskarte im Programm, links auf den Schnittteilen](bilder/karten-oberflaeche.png)

Dehnung, Spannung und Passform lassen sich auf dem Stoff als Fläche, als Netzlinien
oder als Punkte zeigen; die Schnittansicht zeigt dieselbe Karte auf den Teilen.

![Fläche, Netz, Punkte](bilder/karten-darstellung.png)

## Karten

| Karte | Wert | Skala | Einstellungen |
|---|---|---|---|
| Dehnung | Länge im Verhältnis zur Ruhelänge je Dreieck, größter Wert der gewählten Richtungen | 100 % bis Obergrenze (Vorgabe 120 %), 8 Farbstufen blau bis rot, nahe 100 % weiß | für alle oder je Stoff (100 % plus doppelte Dehngrenze), fließend oder Stufen, Richtungen Kette, Schuss, schräg rechts, schräg links |
| Spannung | größte Hauptspannung aus Kette, Schuss und Schub, Zugkraft je Meter geteilt durch die Stoffdicke | 0 bis 100 kPa | Obergrenze, fließend oder Stufen |
| Passform | drei Stufen je Dreieck: passt, eng (gelb), nicht tragbar (rot), mit Flächenanteil und Zahl der Stellen | – | Schwellen für Druck und Spannung |
| Druck | Kraft des Stoffs auf die Figur je Fläche | 0 bis 5 kPa, auf der Figur, Stoff durchscheinend | Obergrenze |

## Rechnung

- **Dehnung**: Verformung je Dreieck im Fadenlauf-System, F = [f₀ f₁] aus der Membran.
  Kette |f₀|, Schuss |f₁|, schräg |f₀ ± f₁|/√2.
- **Spannung**: Kette und Schuss k·ε nur bei Zug (Stoff weicht unter Druck in Falten aus),
  Schub k·cos∠(f₀, f₁); k aus der Nachgiebigkeit des Solvers, über der Dehngrenze
  mit derselben Versteifung. Ergebnis in N/m, durch die Dicke in kPa.
- **Druck**: Kräftegleichgewicht je Punkt. Membrankräfte F = −(C/α)·∇C wie im Solver
  plus Gewicht; verschweißte Nahtpunkte tragen gemeinsam. Bei anliegenden Punkten
  (bis 2 mm über dem Kollisionsabstand) ist der Druck der Anteil nach innen entlang der
  Körpernormale je Punktfläche, einmal über die Nachbarn gemittelt. Auf die Figur wird
  er im Umkreis von 15 mm übertragen.
- **Passform**: nur Dreiecke mit Körperkontakt. Eng ab 2 kPa Druck oder 35 kPa
  Spannung, nicht tragbar ab 4 kPa oder 45 kPa (Spannung als Mittel der Punkte).
  Stellen unter 4 cm² zählen eine Stufe tiefer. Die Druckschwellen folgen der
  Bekleidungsphysiologie (bis etwa 2 kPa angenehm); die Spannungsschwellen sind so
  gelegt, dass hohe Dehnung allein, etwa an Brust und Hüfte, noch keine Stelle ergibt,
  Hals und Schulter mit Zug und Körperkontakt aber schon.

## Prüfung

`cargo test --release -p gs-sim --test maps`:

- gleichmäßig 10 % gedehntes Tuch: Dehnung 110 % in Kette, 100 % im Schuss,
  Spannung E·ε/Dicke
- Tuch 5 % gedehnt um einen Zylinder: Druck = Zug/Radius (0,217 statt 0,209 kPa,
  Rest aus der Vieleck-Näherung)
- flach aufliegendes Tuch: Druck = Flächengewicht · g
- enges und weites T-Shirt auf der Frau: eng 0,46 statt 0,05 kPa Druck im Mittel,
  9,5 statt 0,9 kPa Spannung; weit keine Passformstelle, eng 1,3 % / 6 Stellen nicht
  tragbar und 0,8 % / 4 Stellen eng (Hals, Schulter, Brustspitze)

Werte am Beispiel: `cargo run --release -p gs-sim --example karten` (Frau und Mann,
weit und eng), Bilder: `gs-shots <ordner> karten`.

## Grenzen

- Die Schnittansicht zeigt die Karte nur, wenn die gewählte Größe der Grundgröße
  entspricht (sonst passen Netz und Kontur nicht übereinander).
- Der durchscheinende Stoff der Druckkarte wird ohne Tiefensortierung gezeichnet;
  übereinanderliegende Lagen mischen sich nicht ganz richtig.
