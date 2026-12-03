# 2D-Schnittkonstruktion

Etappe 3 beginnt mit dem Schnittfenster. Ziel ist der Funktionsumfang, den man
von einem 3D-Schnittprogramm erwartet: Teile zeichnen und genau bearbeiten,
während der Stoff im 3D-Fenster drapiert bleibt. Umsetzung, Bedienung und
Darstellung sind eigene.

## Werkzeuge (Tasten)

| Werkzeug | Taste | Bedienung |
|---|---|---|
| Auswählen | V | Punkt, Kante oder Teil anklicken und ziehen. Doppelklick auf eine Kante fügt einen Punkt ein (die Kurvenform bleibt erhalten). Rechtsklick macht einen Punkt rund oder eckig. Am gewählten Punkt erscheinen die Bézier-Griffe zum Ziehen; bei runden Punkten bleibt der Gegengriff auf einer Linie, Umschalt löst ihn. Der Knopf am Fadenlaufpfeil dreht den Fadenlauf (Umschalt: 45°-Schritte). |
| Polygon | P | Punkte klicken, ersten Punkt anklicken oder Eingabe schließt das Teil. |
| Rechteck | R | Aufziehen. |
| Ellipse | E | Aufziehen, mit Umschalt als Kreis. |
| Kurve | C | Kante anfassen und ziehen: die angefasste Stelle folgt dem Zeiger. Doppelklick macht die Kante wieder gerade. |
| Abnäher | D | An der Kante ansetzen und zur Spitze ziehen (oder klicken für die eingestellte Länge). Breite und Länge links oben. Der Keil wird ausgeschnitten, die Schenkel werden vernäht, eine Naht auf der Kante läuft um den Abnäher herum weiter. |
| Maßband | M | Zwischen zwei Stellen ziehen; Punkte und Kanten rasten ein. Klick auf eine Kante zeigt ihre Länge. |

## Konstruktionsfeld (rechts, beim gewählten Teil)

- Größe, Umfang und Fläche des Teils.
- Nahtzugabe des Teils; jede Kante kann eine eigene haben (z. B. 0 mm am
  Stoffbruch, 30 mm am Saum). Gezeichnet wird die Schnittkante als dünne Linie
  außen. Die Simulation näht weiter auf der Nählinie.
- Spiegeln links/rechts und oben/unten (Nähte, Innenlinien und Pins wandern mit),
  gespiegelte Kopie für die andere Körperseite.
- Gewählter Punkt: Koordinaten in mm, Ecke oder rund, Griffe zurücksetzen.
- Gewählte Kante: Länge eingeben (der Endpunkt wandert entlang der Kante),
  eigene Nahtzugabe, am Stoffbruch aufklappen (halbes Teil wird ganz),
  Abnäher in der Kantenmitte.
- Die Nahtliste zeigt den Längenunterschied der beiden Seiten (orange ab 3 mm).

## Schnitt und 3D bleiben verbunden

Ist der Stoff schon drapiert, legt eine Schnittänderung die Teile nicht mehr neu
um die Figur. Das neue Netz übernimmt die Lage des alten: Jeder Netzpunkt sucht
seine Stelle im alten Netz desselben Teils und nimmt dessen 3D-Lage, über den
alten Rand hinaus wird in Richtung der Fläche weitergeführt
(`gs_sim::transfer`). Während man zieht, geschieht das bis zu fünfmal je
Sekunde. Neue oder anders platzierte Teile werden wie bisher umgelegt.
„Zurücksetzen“ legt alles neu um; unter „Simulation“ lässt sich das Mitführen
abschalten.

## Dateiformat

Neu und optional (alte Dateien bleiben gültig): `seamAllowance` je Teil und
`allowance` je Konturpunkt (gilt für die Kante, die dort beginnt). Die Vorlagen
haben 10 mm Nahtzugabe.

## Noch offen

Gekoppeltes symmetrisches Bearbeiten (Änderung an einer Hälfte wirkt auf die
andere), Innenabnäher (Raute im Teil), Knipse, Falten und Kräuseln als Werkzeug,
Gradierung, DXF-Ein- und Ausgabe.

## Bilder

![Schnitt und 3D](bilder/schnittkonstruktion.png)

Links vorher, rechts nach V-Ausschnitt, gebogenem Saum und zwei Rückenabnähern,
jeweils während der Stoff drapiert blieb:

![Stoff folgt dem Schnitt](bilder/schnitt-folgt-3d.png)
