# Plan: Unity-Assets in der Changes-Ansicht

Ziel: Wer in Unity eine Szene, ein Prefab, ein Material oder einen Animator ändert, sieht in werk.
*was* sich geändert hat – nicht 400 Zeilen YAML voller `fileID`s und GUIDs.
Für Szenen und Prefabs zusätzlich eine **3D-Ansicht**, in der Änderungen räumlich sichtbar werden.

Wie bei Unreal: ohne laufenden Editor, rein durch Lesen der Dateien in Rust.

## Warum Unity einfacher (und anders) ist als Unreal

- Mit **Asset Serialization = Force Text** (Standard seit Jahren) sind fast alle Unity-Assets
  **YAML** – kein Binärformat-Reverse-Engineering wie bei `.uasset`.
- Jedes Objekt hat eine **stabile `fileID`** innerhalb der Datei und jede Datei eine **GUID**
  (in der `.meta`). Diff-Identität ist damit geschenkt.
- Dafür ist der Rohtext unlesbar: Referenzen sind `{fileID: 123, guid: abc…, type: 3}`,
  Komponenten hängen über IDs an GameObjects, Hierarchie über `m_Father`/`m_Children`,
  Prefab-Instanzen speichern nur Overrides als `propertyPath`/`value`-Liste.
  **Der Wert liegt im Auflösen dieser Struktur**, nicht im Parsen.

Heute zeigt werk diese Dateien als normalen Text-Diff. Der bleibt als Tab „YAML“ erhalten.

## Datentypen und Darstellung

| Datei | Inhalt | Darstellung in werk. |
|---|---|---|
| `.unity` (Szene) | GameObjects, Komponenten, PrefabInstances, Render-/Lighting-Settings | **Hierarchie-Diff** + **Inspector-Diff** + **3D-Szenenansicht** |
| `.prefab` | wie Szene, eine Wurzel; Varianten = PrefabInstance mit Overrides | wie Szene; Varianten zeigen Override-Liste |
| `.mat` | Shader-Referenz, Keywords, `m_TexEnvs`/`m_Floats`/`m_Colors` | **ParamTable** (wiederverwendet) + Vorschau-Kugel in three.js |
| `.controller` (Animator) | State Machines, States (`m_Position`), Transitions + Conditions, Parameter, Layer, Blend Trees | **NodeGraph** (wiederverwendet): States als Nodes, Transitions als Links; Parameter als Tabelle |
| `.overrideController` | Clip-Paare | Tabelle Original → Override |
| `.anim` | Kurven je `path` + `attribute`, Keyframes, Events | **Kurven-Diff** (Linien-Chart je Property, Vorher/Nachher überlagert) + Event-Liste |
| `.shadergraph` | JSON (seit SG 10: mehrere JSON-Objekte hintereinander), Nodes mit Position, Slots, Edges | **NodeGraph** |
| `.shadersubgraph` | wie Shader Graph | **NodeGraph** |
| `.vfx` | YAML, VFX-Graph-Contexts, Blocks, Operators, Slots | **NodeGraph** (später) |
| `.playable` (Timeline) | Tracks, Clips mit Start/Dauer | **Timeline-Balken-Diff** (später) |
| `.asset` (ScriptableObject u. a.) | `MonoBehaviour` mit beliebigen serialisierten Feldern | generischer **Property-Baum-Diff** |
| `.meta` | GUID, Importer-Einstellungen (Textur, Modell, Audio) | Importer-Diff als Tabelle; **Warnung bei GUID-Änderung** (bricht alle Referenzen) |
| `ProjectSettings/*.asset` | Tags/Layers, Quality, Physics, Player … | Property-Diff pro Datei |
| `Packages/manifest.json`, `packages-lock.json` | Paketversionen | Tabelle Paket / alt / neu |
| `.inputactions`, `.asmdef` | JSON | strukturierter Diff (Maps/Actions/Bindings bzw. Referenzen) |
| `.uxml`, `.uss`, `.cs`, `.shader`, `.hlsl` | Text | normaler Text-Diff (wie heute) |
| Texturen, `.fbx`, `.obj`, Audio | Binär / Fremdformat | bestehende Bild-/Modell-Vorschau |
| `LightingData.asset`, `NavMesh.asset`, TerrainData, Binär-Assets im Mixed-Modus | Binär | nur Hinweis + Größe; ggf. „In Unity öffnen“ |

## Architektur

```
crates/werk-unity/            neu, UI-unabhängig, testbar (Gegenstück zu werk-uasset)
  yaml.rs                     Unity-YAML in Dokumente zerlegen: `--- !u!<classId> &<fileId> [stripped]`
  classes.rs                  ClassID → Name (1 GameObject, 4 Transform, 114 MonoBehaviour, 1001 PrefabInstance …)
  value.rs                    generischer Wertebaum + Referenz-Typ {fileID, guid, type}
  guid.rs                     GUID-Index: alle .meta unter Assets/ und Packages/ → Pfad (+ Cache)
  meta.rs                     .meta lesen: GUID, Importer, internalIDToNameTable (Sub-Assets in FBX)
  scene.rs                    Szene/Prefab-Modell: GameObjects, Komponenten, Hierarchie, Welt-Transforms
  prefab.rs                   PrefabInstance auflösen: Quell-Prefab laden, m_Modifications anwenden
  material.rs                 Material-Parameter
  animator.rs                 Animator Controller → Graph
  shadergraph.rs              Shader Graph JSON → Graph
  anim.rs                     AnimationClip-Kurven
  diff.rs                     zwei Modelle → Diff, inkl. Rausch-Filter
app/src/unity.rs              Tauri-Command `unity_asset(before, after)` (wie `unreal_asset`)
ui/src/lib/unity/
  UnityAssetView.svelte       wählt je nach Asset-Typ die Ansicht, Tab „YAML“ für den Rohtext
  HierarchyDiff.svelte        Baum mit Status-Markern, „nur Änderungen“
  InspectorDiff.svelte        Komponenten eines Objekts, Property-Diff, Referenzen als Asset-Namen
  SceneView3D.svelte          three.js-Ansicht (siehe unten)
  CurveDiff.svelte            AnimationClip-Kurven
```

### Wiederverwendung aus der Unreal-Integration

- **`NodeGraph.svelte`** nimmt bereits ein engine-neutrales `GraphDiff`
  (Nodes mit `x/y`, Pins, Links, Status). Animator, Shader Graph und VFX liefern dasselbe JSON.
  Dafür die Graph-/Diff-Typen aus `werk-uasset` in ein kleines gemeinsames Crate
  (`werk-assetdiff`: `Graph`, `Node`, `Pin`, `Link`, `GraphDiff`, `ChangeStatus`, `PropertyChange`)
  ziehen und `ui/src/lib/unreal/{NodeGraph,ParamTable,values}` nach `ui/src/lib/asset/` verschieben.
  Node-Optik (Header-Farben, Pin-Formen) per `kind`/`class` steuerbar machen, damit
  Animator-States wie Unity-States aussehen und nicht wie Blueprint-Nodes.
- **`ParamTable.svelte`** passt 1:1 für Material-Parameter.
- **`loadModel.ts`** (FBX/OBJ/glTF) für echte Meshes in der 3D-Szene.
- Vorher/Nachher-Quellen (`AssetSource`, LFS-Auflösung über `preview_bytes`) wie bei Unreal.

### Parser

- Unity-YAML ist fast YAML 1.1. Vor dem Parsen pro Dokument die Kopfzeile
  `--- !u!114 &1234567 stripped` selbst lesen, den Rest an einen YAML-Parser geben
  (`saphyr` / `yaml-rust2`; `serde_yaml` ist eingestellt).
- **Größe:** Szenen können 10–100 MB haben. Dokumente zuerst nur zerlegen (Kopfzeile + Byte-Range),
  dann nur die benötigten Klassen voll parsen. Ziel: 50-MB-Szene unter 1 s.
- **Serialisierungsmodus prüfen:** `ProjectSettings/EditorSettings.asset` → `m_SerializationMode: 2`
  (Force Text). Sonst einmaliger Hinweis im Projekt („Binär-Assets können nicht verglichen werden“).

### Rausch-Filter

Unity schreibt bei jedem Speichern Dinge um, die niemand bewusst geändert hat.
Standardmäßig ausblenden (Schalter „alles zeigen“):

- `serializedVersion`-Sprünge, `m_RootOrder` (alt), Reihenfolge von `m_Children`/`m_Modifications`
- Fließkomma-Rauschen (`-0` vs `0`, Abweichung < 1e-5 bei Transforms)
- `m_EditorClassIdentifier`, `m_ObjectHideFlags`, Lightmap-UVs/Indices nach Bake
- Komplett neu gebackene Lighting-Daten → als *eine* Zeile „Lighting neu gebacken“

## Die 3D-Szenenansicht

Gedacht für `.unity` und `.prefab`. Ziel ist **nicht** Unitys Rendering nachzubauen,
sondern räumlich zu zeigen: *was ist dazugekommen, weg, verschoben, verändert*.

### Darstellung

- **Welt-Transforms** aus der Hierarchie berechnen (`m_LocalPosition/Rotation/Scale`, `m_Father`).
  Unity ist linkshändig, three.js rechtshändig: `z → -z`, Quaternion `(x, y, z, w) → (-x, -y, z, w)`.
- **Detailstufen** (schrittweise, jede für sich nützlich):
  1. **Platzhalter:** jedes GameObject mit Renderer als Box, Lichter/Kameras/Audio/Collider als Gizmo-Icons.
  2. **Unity-Primitive:** Built-in-Meshes (`guid 0000000000000000e000000000000000`,
     fileID 10202 Cube, 10206 Cylinder, 10207 Sphere, 10208 Capsule, 10209 Plane, 10210 Quad) echt zeichnen;
     Collider als Drahtgitter.
  3. **Echte Meshes:** MeshFilter-Referenz → GUID → `.fbx`/`.obj` → über `loadModel` laden,
     Sub-Mesh per `internalIDToNameTable` aus der `.meta` wählen. Lazy, mit Limit.
  4. **Grobe Materialfarben:** `_BaseColor`/`_Color` (+ Haupttextur) aus der `.mat`.
- **Prefab-Instanzen:** Quell-Prefab *aus demselben Commit* laden und Overrides anwenden,
  sonst sind große Teile der Szene leer. Rekursiv (Nested Prefabs), mit Tiefen- und Größenlimit.

### Diff im Raum

- Modi wie bei `ImageCompare`: **Vorher / Nachher / Überlagert**.
- Überlagert: Nachher solide, neu = grün, geändert = gelb (Outline), entfernt = rote halbtransparente Geister,
  verschoben = Geist an alter Position + Pfeil zur neuen.
- „Nur Änderungen“ blendet Unverändertes grau/transparent.
- Seitenleiste mit Hierarchie-Diff; **Auswahl synchron** zwischen Baum, 3D und Inspector-Diff.
  Klick auf eine Änderung fliegt die Kamera hin.
- Kamera: Orbit (wie `ModelPreview`), „auf Änderungen zoomen“ beim Öffnen.
- Performance: gleiche Geometrie als `InstancedMesh`; > N Objekte → nur geänderte + Umgebung als Boxen.
- UI-Objekte (`RectTransform`, Canvas) zunächst ausblenden; später eigene 2D-Ansicht.

## Stufen

Reihenfolge entschieden: **Materialien zuerst** (kleiner, schneller Nutzen, nutzt `ParamTable`),
danach Szenen/Prefabs und die 3D-Ansicht.

### Stufe 0 – Testdaten ✅

Umgesetzt: `crates/werk-unity/tests/data/unity6-{builtin,urp}/` – von Unity 6000.3 per
`-executeMethod` erzeugt (Materialien + `.meta`); Szenen/Prefabs/Animator kommen mit ihren Stufen dazu.

Kleines Unity-Projekt (Force Text) unter `crates/werk-unity/tests/data/<unity-version>/`
mit `*_before`/`*_after`-Paaren und gezielten Änderungen:

- `Scene_Test.unity` – Objekt hinzugefügt, gelöscht, verschoben, umgehängt; Komponente hinzugefügt; Property geändert;
  Prefab-Instanz mit Override
- `Prefab_Test.prefab` + Variante
- `M_Test.mat` (zuerst gebraucht: Float, Color, Textur, Keyword geändert, Shader gewechselt; je ein Built-in- und ein URP-Material)
- `AC_Test.controller`, `Anim_Test.anim`, `SG_Test.shadergraph`
- `.meta` mit geänderter GUID und geänderten Importer-Settings

Mindestens Unity 6 und 2022 LTS (Format-Unterschiede u. a. `SceneRoots`, `m_RootOrder`).

### Stufe 1 – Fundament: YAML-Reader, GUID-Index, generischer Diff ✅

Umgesetzt: `crates/werk-unity` (eigener YAML-Reader, GUID-Index inkl. `Library/PackageCache`,
Objekt-/Property-Diff mit Rausch-Markierung, GUID-Wächter für `.meta`), Command `unity_asset`,
`ui/src/lib/unity/UnityAssetView.svelte` in Changes, History und Dateiansicht (Umschalter „Changes“/„YAML“).
Getestet gegen ~13.000 YAML-Dateien aus Unity-Paketen: keine Fehler, ~30 MB/s.

- Dokumente zerlegen, ClassIDs, Referenzen, GUID-Index aus `.meta`.
- `kinds.ts`: Preview-Typ `unity` für die YAML-Endungen (nur wenn das Projekt ein Unity-Projekt ist –
  `.asset`/`.meta` sind generisch).
- `UnityAssetView`: Liste „Objekte hinzugefügt/entfernt/geändert“ mit Property-Diff,
  Referenzen als Asset-Namen statt GUIDs, Tab „YAML“. Rausch-Filter.
- **Fertig, wenn:** jede Testdatei ohne Fehler gelesen wird und keine GUID/fileID mehr roh in der UI steht.

### Stufe 2 – Materialien

- Shader-Name (GUID → `.shader`/`.shadergraph`, Built-in per fileID), Keywords, Parameter → `ParamTable`.
- Optional Vorschau-Kugel (three.js `MeshStandardMaterial`, Mapping für URP/Built-in-Standardnamen).
- **Fertig, wenn:** `M_Test.mat` genau die gezielten Parameter-Änderungen zeigt, Texturen als Asset-Namen,
  Farben als Swatch; Shader-Wechsel als eigene Zeile oben.

### Stufe 3 – Szenen & Prefabs: Hierarchie + Inspector

- GameObject-Baum mit Status, Umhängen erkannt als „verschoben von X nach Y“.
- Inspector-Diff pro Objekt: Komponenten (MonoBehaviour mit Skriptnamen aus `m_Script` → `.cs`),
  Property-Änderungen.
- Prefab-Instanzen: Override-Liste lesbar (`m_Modifications`, entfernte/hinzugefügte Komponenten/Objekte).
- **Fertig, wenn:** `Scene_Test` genau die gezielten Änderungen zeigt, am richtigen Objekt.

### Stufe 4 – 3D-Szenenansicht

- Detailstufen 1 + 2, Diff-Modi, synchrone Auswahl.
- Danach Prefab-Auflösung, Detailstufe 3 (echte Meshes), Detailstufe 4 (Farben).
- **Fertig, wenn:** in `Scene_Test` alle Änderungen räumlich erkennbar sind und eine
  realistische Szene (ein paar tausend Objekte) flüssig bleibt.

### Stufe 5 – Graphen

- Gemeinsames `werk-assetdiff`-Crate + `NodeGraph` nach `ui/src/lib/asset/` (siehe oben).
- Animator Controller: Layer als Tabs, States/Sub-State-Machines/Any State/Entry/Exit als Nodes,
  Transitions mit Conditions als Links; Parameter-Tabelle.
- Shader Graph (Multi-JSON) und Sub Graphs.
- VFX Graph später.

### Stufe 6 – Animation & Timeline

- `.anim`: Kurven-Diff je Property, Keyframes markiert; Events.
- `.playable`: Tracks/Clips als Balken.

### Stufe 7 – Projekt-Ebene & Werkzeuge

- `Packages/manifest.json` als Paket-Tabelle, ProjectSettings-Diffs.
- **GUID-Wächter:** Warnung in Changes, wenn eine `.meta` gelöscht/neu erzeugt wurde, während die Datei
  bleibt (häufigster Unity-Git-Fehler), und wenn ein Asset ohne `.meta` committet wird.
- **Smart Merge:** `UnityYAMLMerge` (liegt bei jeder Editor-Installation, Pfad aus `werk-settings`)
  als Merge-Treiber für `.unity`/`.prefab`/`.asset` einrichten.
- „In Unity öffnen“ (Projekt mit dem passenden Editor aus `werk-settings`).

## Querschnitt

- **Andere Dateien desselben Commits lesen** (Prefab-Quellen, `.meta`, Meshes, Materialien):
  der Command bekommt Commit bzw. Arbeitskopie und liest Nachbardateien selbst, nicht über IPC.
- **GUID-Index cachen** pro Commit (Arbeitskopie: invalidieren bei Dateiänderungen).
- **Fehlertoleranz:** jede Stufe fällt auf die vorige zurück, im Zweifel auf den YAML-Text.
- **Tests:** `cargo test -p werk-unity`, Diffs als JSON-Snapshots.

## Offene Fragen

- Welche Unity-Versionen und welche Render-Pipeline (Built-in / URP / HDRP) nutzt das Team?
  (bestimmt Testdaten und Material-Mapping)
- Soll die 3D-Ansicht auch ohne Diff als „Szene ansehen“ in History/FileContentView erscheinen?
- Wie groß sind die echten Szenen? (entscheidet, wie früh Lazy-Parsing und Instancing nötig sind)
