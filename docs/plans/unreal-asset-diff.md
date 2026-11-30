# Plan: Unreal-Assets in der Changes-Ansicht

Ziel: Wer einen Blueprint, ein Material oder eine Material-Instanz ändert, sieht in werk.
*was* sich geändert hat, statt „Binary file — no text diff available“.

Ohne laufende Engine, rein durch Lesen der `.uasset`-Dateien in Rust.
Optional zusätzlich ein Button, der Unreals eigenes Diff-Tool öffnet.

## Ausgangslage im Code

| Stelle | Heute |
|---|---|
| `crates/werk-git/src/diff.rs` | Binärdateien → `is_binary = true`, keine Hunks |
| `ui/src/lib/DiffView.svelte` | zeigt für Binärdateien nur einen Hinweis |
| `ui/src/lib/preview/kinds.ts` | `previewKind()` entscheidet per Endung: `image`, `tga`, `model` |
| `ui/src/lib/ChangesView.svelte` (`compare`, ~Z. 398) | baut für Bilder Vorher/Nachher-Seiten (`head`/`index`/`workdir`) und zeigt `ImageCompare` |
| `api.workingFileBytes(path, source)` / `api.commitFileBytes(id, path)` | liefern Dateiinhalt, **LFS-Pointer werden schon aufgelöst** (`Repo::preview_bytes`, `repo.rs`) |
| `werk-settings` | kennt Unreal-Installationen (Pfad zu `UnrealEditor(.exe)`) |

Die Vorher/Nachher-Mechanik aus der Bildvorschau ist genau das, was wir brauchen –
nur mit einer anderen Darstellung.

## Architektur

```
crates/werk-uasset/          neu, UI-unabhängig, testbar
  package.rs                 Package-Header (FPackageFileSummary), Versionen, Custom Versions
  names.rs                   Name Map
  objects.rs                 Import-/Export-Tabelle, Objektpfade auflösen
  props.rs                   Tagged Properties lesen (generischer Property-Baum)
  thumbnail.rs               eingebettetes Editor-Vorschaubild
  model/
    material_instance.rs     Parameter-Liste
    material.rs              Expression-Graph (Nodes + Links)
    blueprint.rs             EdGraphs, K2Nodes, Pins, Links
  diff.rs                    zwei Modelle → Diff (added/removed/changed)
app/src/…                    Tauri-Command `unreal_asset_diff(path, before, after)`
ui/src/lib/unreal/
  UnrealAssetView.svelte     wählt je nach Asset-Typ die Ansicht
  ParamTable.svelte          Parameter-Diff (Material-Instanz)
  NodeGraph.svelte           Node-Viewer (SVG, Pan/Zoom, Diff-Farben)
```

Das Parsen passiert in Rust, die UI bekommt fertiges JSON (Modell alt, Modell neu, Diff).
Die Bytes holt der Command selbst über dieselben Quellen wie `workingFileBytes` /
`commitFileBytes`, damit LFS schon gelöst ist und keine großen Dateien über die IPC-Brücke gehen.

### Eigener Parser vs. fertige Bibliothek

Vor dem Start kurz prüfen:
- **`unreal_asset`** (Rust, unrealmodding) – kann Packages lesen, ist aber auf
  *gecookte* Spiel-Assets ausgerichtet. Prüfen, ob Editor-Assets der genutzten UE-Version gehen.
- Als Format-Referenz (nicht als Abhängigkeit): **UAssetAPI** (C#), **CUE4Parse** (C#)
  und natürlich der Engine-Quellcode (`PackageFileSummary.cpp`, `PropertyTag.cpp`,
  `EdGraphPin.cpp`, `ObjectThumbnail.cpp`).

Empfehlung: eigener, schmaler Parser. Wir brauchen nur Lesen, nur Editor-Assets
(keine `.uexp`-Splits, keine unversionierten Properties), und unbekannte Properties
dürfen wir überspringen (jedes Property-Tag hat eine Größe).

### Versionsfallen

- UE5-Packages tragen `FileVersionUE4`, `FileVersionUE5` und eine Custom-Version-Liste.
  Lesen muss sich daran ausrichten, nicht an der Engine-Version im `.uproject`.
- **UE 5.4** hat das Format der Property-Tags geändert (vollständiger Typname statt
  einzelner Felder, `PROPERTY_TAG_COMPLETE_TYPE_NAME`). Beide Varianten unterstützen.
- Material-Expressions liegen seit UE 5.x teils in einem eigenen
  `MaterialEditorOnlyData`-Objekt statt direkt im `Material`. Am Test-Asset verifizieren.
- Unbekannte Versionen: nicht abstürzen, sondern auf Stufe „nur Header + Thumbnail“ zurückfallen
  und einen Hinweis zeigen.

## Stufen

### Stufe 0 – Testdaten

`crates/werk-uasset/tests/data/<ue-version>/` mit kleinen Assets, jeweils
`*_before.uasset` / `*_after.uasset` mit einer gezielten Änderung:

- `MI_Test` – Material-Instanz: ein Scalar, ein Vector, eine Textur geändert, ein Static Switch umgelegt
- `M_Test` – Material: eine Node hinzugefügt, eine gelöscht, eine Verbindung umgehängt, eine Konstante geändert
- `BP_Test` – Actor-Blueprint: Node hinzugefügt, Link umgehängt, Pin-Default geändert, Variable hinzugefügt

Klein halten (keine großen Texturen), damit sie ohne LFS ins Repo dürfen –
`.gitattributes` für diesen Ordner ggf. ausnehmen.
Mindestens die Version, mit der gearbeitet wird; ideal zusätzlich eine vor 5.4 und eine ab 5.4.

### Stufe 1 – Package-Reader + Thumbnail

- Header, Name Map, Imports, Exports lesen.
- Asset-Klasse bestimmen (Klasse des Haupt-Exports): `Material`, `MaterialInstanceConstant`,
  `Blueprint`, `WidgetBlueprint`, sonst generisch.
- Thumbnail-Tabelle lesen und das Bild als PNG/JPEG liefern.
- UI: `.uasset`/`.umap` bekommen in `kinds.ts` einen eigenen Preview-Typ `unreal`.
  In `ChangesView` (und History/`FileContentView`) zeigt das Vorher/Nachher-Thumbnail über
  `ImageCompare`, darunter Klasse und eine einfache Liste hinzugefügter/entfernter Objekte.
- **Fertig, wenn:** jedes Test-Asset ohne Fehler gelesen wird und Thumbnails erscheinen;
  ein kaputtes/unbekanntes Asset zeigt einen Hinweis statt eines Fehlers.

### Stufe 2 – Material-Instanzen: Parameter-Diff

- Aus dem `MaterialInstanceConstant`-Export lesen:
  `Parent`, `ScalarParameterValues`, `VectorParameterValues`, `TextureParameterValues`,
  Static Switches / Component Masks (UE5: `StaticParametersRuntime` bzw. Editor-only-Daten),
  ggf. `RuntimeVirtualTextureParameterValues`, `FontParameterValues`.
- Schlüssel: `ParameterInfo.Name` (+ Association/Index für Layer-Parameter).
- `ParamTable.svelte`:

  | Parameter | Vorher | Nachher |
  |---|---|---|
  | Roughness | 0.4 | **0.65** |
  | BaseColor | ■ (0.8, 0.2, 0.1, 1) | ■ (0.9, 0.3, 0.1, 1) |
  | Albedo | `/Game/T_Brick_D` | **`/Game/T_Wall_D`** |
  | Parent | `M_Master` | `M_Master` |

  Farbe als Swatch, Texturen als Asset-Pfad, Status-Spalte geändert/neu/entfernt,
  Filter „nur Änderungen“. Neu angelegte Instanz → alle Parameter als „neu“.
- **Fertig, wenn:** `MI_Test` genau die gezielten Änderungen zeigt, nichts sonst.

### Stufe 3 – Material-Graph im Node-Viewer

- Jede `MaterialExpression*`: Klasse, Position (`MaterialExpressionEditorX/Y`),
  sichtbare Werte (Konstante, Parametername, Textur, Kommentar-Text …).
- Links: Eingänge sind `FExpressionInput`-Structs (Verweis auf Quell-Expression + `OutputIndex`)
  als normale Properties → Graph lässt sich komplett aus Properties rekonstruieren.
  Die Haupteingänge (BaseColor, Roughness, …) am Material bzw. in `MaterialEditorOnlyData`
  bilden die Ergebnis-Node.
- Node-Identität für den Diff: `MaterialExpressionGuid`, Fallback Objektname.
- **Node-Viewer** (`NodeGraph.svelte`), wird in Stufe 4 wiederverwendet:
  - SVG, Pan (Ziehen) und Zoom (Mausrad), „auf alles zoomen“ beim Öffnen.
  - Nodes mit Titel, Ein-/Ausgangspins, Bezier-Links, Kommentar-Boxen.
  - Diff-Farben: neu grün, entfernt rot (als Geist eingeblendet), geändert gelb,
    neue/entfernte Links entsprechend. Umschalter Vorher / Nachher / Überlagert.
  - Liste der Änderungen daneben; Klick zoomt zur Node.
  - Performance: Materials mit mehreren hundert Nodes müssen flüssig bleiben.
- **Fertig, wenn:** `M_Test` erkennbar wie im Material-Editor aussieht und die vier Änderungen markiert sind.

### Stufe 4 – Blueprints

- Graphen: `UbergraphPages`, `FunctionGraphs`, `MacroGraphs` → `EdGraph`-Exports → `Nodes`.
- Pro `K2Node_*`: Klasse, `NodePosX/Y`, `NodeGuid`, Titel aus Properties
  (z. B. `FunctionReference.MemberName`, `EventReference`, `VariableReference`).
- **Pins** werden nicht als Properties gespeichert, sondern nativ nach den Properties
  (`UEdGraphNode::Serialize` → `UEdGraphPin::SerializeAsOwningNode`):
  PinId, Name, Richtung, `FEdGraphPinType`, DefaultValue/DefaultObject, `LinkedTo` (Node + PinId).
  Das ist der aufwendigste und versionsabhängigste Teil – eng am Engine-Quellcode entlang bauen.
- Zusätzlich ohne Graph: Variablen (`NewVariables`), Komponenten (`SimpleConstructionScript`),
  Class-Defaults als Property-Diff.
- Node-Titel werden nicht 1:1 wie im Editor aussehen (die erzeugt die Engine zur Laufzeit) –
  lesbare Annäherung reicht.
- Mehrere Graphen: Tabs (EventGraph, Funktionen, Makros), Tabs mit Änderungen markieren.
- **Fertig, wenn:** `BP_Test` die gezielten Änderungen im richtigen Graph zeigt.

### Stufe 5 (optional) – „In Unreal vergleichen“

- Button in der Ansicht: Vorher-Version in eine Temp-Datei schreiben, dann
  `UnrealEditor <Projekt>.uproject -diff <vorher.uasset> <nachher.uasset>` starten
  (Editor-Pfad aus `werk-settings`). **Flag vorher verifizieren.**
- Für Fälle, in denen unser Viewer nicht reicht.

## Querschnitt

- **LFS:** Vorher-Version kommt aus dem lokalen LFS-Store (`preview_bytes`). Ist das Objekt
  nicht geladen, klare Meldung statt Fehler.
- **Größe:** Nur Header/Exports lesen, keine Bulk-Daten; `.ubulk` ignorieren.
- **`.umap`:** zuerst nur Stufe 1 (Thumbnail gibt es meist nicht; Liste der Actors wäre ein späteres Extra).
- **Fehlertoleranz:** Parser darf nie die App abstürzen lassen; jede Stufe fällt auf die vorige zurück.
- **Tests:** `cargo test -p werk-uasset` gegen die Testdaten; Snapshot der Diffs als JSON.

## Offene Fragen

- Welche UE-Version(en) nutzt das Team? (bestimmt Testdaten und Pflicht-Varianten)
- Sollen Testassets ins Repo oder in ein separates Testdaten-Repo?
- Node-Viewer auch für Material Functions (`MaterialFunction`) – gleiche Logik wie Stufe 3, wahrscheinlich gratis.
