# Stoffverarbeitung: Gummizug, Kräuseln, Einlage

Stoffverarbeitung gehört zum Schnittteil (`Piece.elastics`,
`Piece.interfacings`) und wird im Eigenschaftenfeld unter **Verarbeitung**
angelegt. Im Schnittfenster erscheinen Gummizüge als Zickzack, Kräuselfäden als
Welle (mit der Länge danach in Prozent) und Einlagen als graue Schraffur.

## Gummizug und Kräuseln

Ein `Elastic` liegt auf einem Abschnitt einer Konturkante (`Along::Edge`) oder
auf einer Innenlinie (`Along::Line`). `ratio` ist die Länge danach durch die
Länge davor (20 bis 100 %).

- **Gummizug** (`ElasticKind::Elastic`): die Netzkanten entlang der Linie
  bekommen die geraffte Ruhelänge und die Federsteifigkeit des Gummibands
  (`force` = Zugkraft in N bei doppelter Länge, Wäschegummi um 12 N, Bundgummi
  20 N und mehr). Der Bund gibt also nach, wenn er über die Hüfte gezogen wird.
- **Kräuseln** (`ElasticKind::Gather`): wie ein angezogener Kräuselfaden,
  praktisch undehnbar auf der eingestellten Länge.
- **Gekräuselte Nähte**: ist eine Nahtseite um mehr als 10 % länger als die
  andere (etwa eine weite Rockbahn am Bund), wird ihr Rand automatisch auf die
  Länge der Gegenseite gerafft, statt gegen die Naht gestaucht zu werden. Unter
  10 % gilt der Unterschied als Mehrweite (z. B. Ärmelkugel) und bleibt, wie er ist.

Der Stoff in einem 70 mm breiten Streifen neben der Linie wird in
Linienrichtung allmählich mit gerafft (an der Linie voll, am Streifenrand gar
nicht), quer dazu behält er seine Länge; dahinter legt er sich in Falten. Ohne
diesen Streifen hält ein fester Webstoff, der auf dem Netz flach liegt, das Band
auf, und ein weiter Rock rutscht über die Hüfte. Die Raffung läuft in der ersten
Hälfte der Nähzeit an, damit weite Teile nicht abrutschen, bevor sie greift.
Die Raffung steckt im vierten Wert der Bedingungsparameter (`SimSetup.params[k][3]`,
Anteil, um den die Ruhelänge schrumpft); CPU- und GPU-Solver rechnen dasselbe.

## Einlage

Eine `Interfacing` deckt das ganze Teil, eine Innenform oder einen Streifen
entlang einer Kante ab und hat drei Kennwerte: Faktor auf die Zugsteifigkeit,
Faktor auf die Biegesteifigkeit und zusätzliches Flächengewicht. Vorlagen:

| Vorlage | Zug | Biegung | Gewicht |
| ------- | --- | ------- | ------- |
| Leicht  | ×1,5 | ×3  | +25 g/m² |
| Mittel  | ×2,5 | ×8  | +45 g/m² |
| Fest    | ×4   | ×20 | +80 g/m² |

Im Fallversuch hebt eine feste Einlage den Fallkoeffizienten von Baumwolljersey
deutlich an (Test `einlage_versteift_den_stoff_im_fallversuch`).

## Umsetzung

`gs_sim::finishing::apply_finishing` läuft am Ende von `build_sim_setup` und
ändert nur Parameter (Ruhelänge, Nachgiebigkeit, Masse), nicht die Netzstruktur
oder die Färbung. Das Netz liefert dafür je Randpunkt Kante und Anteil
(`PieceMeshInfo.boundary_at`) und die Punktfolgen der Innenlinien
(`PieceMeshInfo.lines`). Kanten-Verweise wandern beim Einfügen und Löschen von
Punkten, Spiegeln, Aufklappen und Abnähern mit, wie die Nähte.

Vorlagen: *Datei → Gummizugrock* (zwei Bahnen, Bund auf 55 % gerafft) und
*Datei → Kräuselrock mit Bund* (weite Bahnen an kurzem Bund mit Einlage).

![Rock mit Gummizug](bilder/verarbeitung-gummizug.png)

![Kräuselrock mit Bund](bilder/verarbeitung-kraeuseln.png)

![Fallversuch Baumwolljersey ohne, mit leichter und mit fester Einlage](bilder/verarbeitung-einlage.png)
