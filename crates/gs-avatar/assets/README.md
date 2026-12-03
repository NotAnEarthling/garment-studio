# Figurdaten

`mpfb-human.bin` enthält das Grundnetz (Körper und Augen), die Morph-Ziele für Körperbau und
Maße, das Skelett „game_engine“ (53 Knochen) und dessen Gewichte aus
[MakeHuman/MPFB 2](https://github.com/makehumancommunity/mpfb2).

Diese Assets stehen unter **CC0 1.0** (siehe `LICENSE.ASSETS.md` im MPFB-Repository). Programmcode
von MPFB (GPL-3.0) ist nicht enthalten; `tools/mpfb-import.py` liest nur die Datenformate.

Neu erzeugen:

```
git clone --depth 1 https://github.com/makehumancommunity/mpfb2
python3 tools/mpfb-import.py mpfb2
```

Übernommen werden: Grundnetz `base.obj` (Gruppen `body`, `helper-l-eye`, `helper-r-eye`), die
Makro-Ziele ohne Säuglinge und ohne „proportions“ (Geschlecht, Alter ab 11 Jahren, Muskeln,
Gewicht, Größe, Herkunft, Brust), die `measure-*`-Ziele und einige örtliche Ziele
(Brust, Gesäß, Bauch, Hüfte). Gleiche Ziele werden nur einmal gespeichert,
Verschiebungen sind auf 0,05 mm gerundet. Die Datei ist mit zlib gepackt (3,6 MB).
