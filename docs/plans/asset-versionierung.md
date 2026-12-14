# Plan: Assets und Versionen (Shotgrid-artig, auf Git)

Ziel: Elemente klassischer CG-Pipelines in werk. abbilden. Man definiert ein **Asset**
(z. B. „Hero“, „Rock_A“, „M_Skin_Master“), veröffentlicht davon **Versionen**
(v001, v002 …) und kann jeden Stand eines Assets gezielt zurückholen, auch
inklusive seiner Abhängigkeiten.

Zuerst für **Unreal** und **Unity**. Ein Asset darf Dateien aus mehreren Engines
und Quelldateien (Blender, Substance, Texturen) bündeln.

## Ausgangslage im Code

| Stelle | Heute |
|---|---|
| `crates/werk-uasset` | liest Package-Header, Import-/Export-Tabelle, `AssetInfo.references`, Thumbnail |
| `Repo::restore_files` / `restore_file_as` (`werk-git/src/repo.rs`) | Dateien aus einem Commit zurückholen |
| `Repo::file_log` | Historie einer Datei |
| `Repo::create_tag` / `tags` | Tags anlegen/auflisten |
| `Repo::preview_bytes`, `commit_file_bytes` | Dateiinhalt eines Commits, LFS-Pointer werden aufgelöst |
| `.werk/project.toml` (`werk-project`) | geteilte Projekt-Metadaten, wird committet |
| `app/src/unreal.rs` | Unreal-Integration (Editor-Erkennung) |

## Grundidee: Ein Asset ist eine Sicht auf das Repo, keine Kopie

Git speichert schon jeden Stand jeder Datei. Wir ergänzen nur Bedeutung:

| Shotgrid | werk. mit Git |
|---|---|
| **Asset** (Name, Typ, Dateien) | Manifest `.werk/assets/<name-slug>.toml` mit fester `id`, wird committet |
| **Version** (Nummer, Notiz, Autor, Status) | Ref `refs/werk/assets/<id>/v003` → annotiertes Tag-Objekt → Commit |
| **Version zurückholen** | `git restore --source=<ref> -- <members>`, als **Testen** (nur Arbeitskopie) oder **Überschreiben** (sofort Commit) |

Eine Version ist ein benannter Commit, eingeschränkt auf die Dateien des Assets.
Das kostet keinen zusätzlichen Speicher, LFS funktioniert wie gewohnt, und
Zurückholen setzt nie die Historie zurück (kein `reset`).

Versionsnummern laufen pro Asset fortlaufend: `v001`, `v002`, … Die nächste Nummer
ist die höchste vorhandene (lokal und auf dem Remote) plus eins.

### Zwei Restore-Arten

**Testen (lokale Kopie)**
- `git restore --source=<ref> --worktree -- <members>`: Die Dateien des Assets
  liegen danach im alten Stand in der Arbeitskopie, nicht gestaged, nicht committet.
- Die Changes-Ansicht zeigt sie als geänderte Dateien, mit dem Hinweis
  „Hero v003 wird getestet“ und zwei Aktionen:
  - **Behalten:** committet den Stand mit „Hero auf v003 zurückgesetzt“,
    wie bei Überschreiben.
  - **Verwerfen:** stellt die Dateien des Assets auf HEAD zurück (`Repo::discard`).
- Hat das Asset beim Testen schon ungespeicherte Änderungen, wird vorher gewarnt.
  Optional legt werk. sie in einen Stash (`Repo::stash_push` mit den members),
  damit beim Verwerfen nichts verloren geht.
- Der Test-Zustand („welches Asset, welche Version“) wird lokal in `.git/werk/`
  gemerkt, damit der Hinweis einen Neustart der App übersteht.

**Überschreiben (sofort Commit)**
- `git restore --source=<ref> --staged --worktree -- <members>`, dann ein Commit
  nur mit diesen Pfaden: „Hero auf v003 zurückgesetzt“.
- Andere gestagte Änderungen dürfen nicht mit in den Commit. Entweder nur mit
  Pfaden committen (`git commit -- <members>`) oder blockieren, solange fremde
  Dateien gestaged sind.
- Hat das Asset ungespeicherte Änderungen, ist eine Bestätigung nötig (die gehen
  sonst verloren), optional mit Stash.
- Optional direkt pushen, wenn das Projekt einen Remote hat.

Beide Arten gelten auch für „mit Abhängigkeiten“: Dann umfasst `<members>` die
transitiven Abhängigkeiten aus dem Lock.

### Manifest

```toml
# .werk/assets/hero.toml
id = "01JE8Z4K7Q3M9V2X5T6R8N1B0C"   # ULID, wird einmal vergeben und nie geändert
name = "Hero"
type = "character"            # character | prop | environment | material | …
members = [
  "Unreal/Content/Characters/Hero/**",
  "Unity/Assets/Characters/Hero/**",
  "source/hero/*.blend",
]
includes = ["01JE8Z9P2D4F6H8J0K2M4N6P8R"]   # andere Assets (per ID), explizit zusammengesetzt
```

### Identität und Umbenennen

Assets sollen umbenannt werden können, ohne Versionen oder Verweise zu verlieren.
Deshalb trennen wir Identität und Name:

- **`id`**: eine ULID (sortierbar, kollisionsfrei auch offline, kein Server nötig).
  Wird beim Anlegen vergeben und nie geändert. Alles Technische hängt daran:
  Versions-Refs (`refs/werk/assets/<id>/v003`), `includes`, Lock-Einträge,
  lokaler Test-Zustand.
- **`name`**: Anzeigename, frei änderbar.
- **Dateiname** des Manifests: Slug aus dem Namen (`hero.toml`), nur damit man sich
  im Ordner zurechtfindet. werk. findet Assets über die `id` in der Datei, nicht
  über den Dateinamen. Bei gleichen Slugs wird ein Suffix angehängt (`hero-2.toml`).

Umbenennen in werk. ändert `name`, benennt die Datei passend um (`git mv`) und
committet beides: „Asset Hero → Hero_Main umbenannt“. Versionen bleiben erhalten,
weil die Refs an der `id` hängen. In der Timeline steht der Name, den das Asset zur
jeweiligen Version hatte (aus dem Manifest im Commit der Version), damit alte
Notizen und Absprachen wiedererkennbar bleiben.

Das Umbenennen des **Assets** ist unabhängig vom Umbenennen der **Dateien** darin
(siehe Fallstricke: Unreal-Redirectors).

- Das Manifest ist selbst versioniert. Man sieht also auch, wann eine Datei zum
  Asset hinzukam.
- Bei Unity gehören die `.meta`-Dateien automatisch zu jeder Datei.

### Warum eigene Refs statt normaler Tags

- Tag-Liste und Releases bleiben sauber. Releases sind für Builds, nicht für
  hunderte Asset-Versionen.
- Das Pushen eines Refs, den es schon gibt, schlägt ohne Force fehl. Legen zwei
  Leute gleichzeitig v004 an, gewinnt einer, der andere wird automatisch v005.
  Ein Server-Lock ist dafür nicht nötig.
- Das Tag-Objekt trägt Autor, Datum und Nachricht. Darin stehen auch Status und
  Lock (siehe unten).
- Kosten: werk. trägt die Refspec selbst ein
  (`+refs/werk/*:refs/werk/*` für Fetch, `refs/werk/*` für Push).

### Zwei Arten von Historie

- **Implizit:** jeder Commit, der Dateien des Assets berührt (`git log -- <members>`).
  Das sind die Arbeitsstände.
- **Explizit:** veröffentlichte Versionen. Das ist der bewusste Schritt „Publish“.

Beides kommt in eine Timeline. Ob sich das Asset seit v003 geändert hat, ist ein
billiger Check: `git diff --quiet <v003> HEAD -- <members>`.

Eine Version kann nur aus einem committeten Stand entstehen. „Version anlegen“
committet geänderte Dateien des Assets vorher automatisch (oder verlangt das).

## Verschachtelte Assets: der Abhängigkeitsgraph

### 1. Explizit
`includes` im Manifest. Damit stellt man zusammen, was zusammengehört.

### 2. Implizit, aus den Dateien gelesen (ohne laufende Engine)

**Unreal**
- Harte Referenzen aus der Import-Tabelle (haben wir schon, `AssetInfo.references`):
  Material-Instanz → Master-Material, Blueprint → Parent-Klasse und genutzte Blueprints.
- Soft-Referenzen aus `SoftPackageReferences` im Package-Header (`TSoftObjectPtr`,
  Level-Referenzen). Das muss in `werk-uasset/src/package.rs` ergänzt werden.
- Die Pfade `/Game/...` werden auf `<Project>/Content/....uasset|.umap` abgebildet.
  Engine- und Plugin-Pfade (`/Script/...`, `/Engine/...`) werden ignoriert oder als
  extern markiert.
- World Partition / OFPA: `__ExternalActors__/<Map>/` und `__ExternalObjects__/<Map>/`
  gehören zur Map.

**Unity**
- Jede Datei hat eine GUID in ihrer `.meta`-Datei. Ein Index GUID → Pfad über alle
  `.meta`-Dateien des Commits.
- YAML-Assets (`.mat`, `.prefab`, `.unity`, `.asset`, `.controller`, `.anim`, …)
  enthalten `{fileID: …, guid: …, type: …}`. Ein Scanner sammelt die GUIDs.
  Ein vollständiger YAML-Parser ist dafür nicht nötig.
- Die GUID ist eine stabile Identität, die Umbenennungen übersteht.

### Cache nach Blob-ID

Abhängigkeiten hängen nur am Inhalt einer Datei, und der hat in Git eine feste
Blob-ID. Ein Cache `blob-id → [Referenzen]` muss deshalb nie invalidiert werden.
Den Graphen für jeden beliebigen Commit baut man aus Tree plus Cache, ohne Dateien
neu zu parsen. Das ist auch für alte Versionen schnell.

Ablage lokal (nicht committet), z. B. `.git/werk/deps-cache` (SQLite oder einfache
Key-Value-Datei).

### Lock pro Version

Beim Veröffentlichen kommt eine Abhängigkeitsliste in das Tag-Objekt, ähnlich wie
`Cargo.lock`:

```toml
status = "review"   # wip | review | approved

[deps]
"01JE8Z9P2D4F6H8J0K2M4N6P8R" = "v002"            # M_Skin_Master: Abhängigkeit ist selbst ein Asset und entspricht einer Version
"Content/Shared/T_Noise.uasset" = "blob:9f3a…"   # loser Dateistand
```

Rekonstruieren ließe sich das immer aus dem Commit. Das Lock macht aber billig:
- **Anzeige:** „MI_Rock v4 nutzt M_Master v2“
- **Veraltet-Status:** „M_Master ist inzwischen v5, MI_Rock wurde dagegen nie veröffentlicht“
- **Gezielte Restore-Optionen**

### Zurückholen mit Abhängigkeiten

1. **Nur dieses Asset:** nur die eigenen Dateien. Gibt eine Warnung, wenn die
   Abhängigkeiten heute anders sind als im Lock.
2. **Mit Abhängigkeiten:** eigene Dateien plus alle transitiven Abhängigkeiten
   auf dem Stand des Locks.
3. **Wirkungsanalyse vorher:** Über den umgekehrten Graphen sieht man zum Beispiel:
   „M_Master zurückzusetzen betrifft 37 Material-Instanzen in 4 anderen Assets“.

## Architektur

```
crates/werk-project/src/assets.rs     Manifest lesen/schreiben, Globs → Dateiliste
crates/werk-git/src/assets.rs         Versions-Refs: anlegen, auflisten, pushen/fetchen,
                                      "geändert seit", Restore auf members
crates/werk-deps/                     neu: Abhängigkeitsgraph
  unreal.rs                           Referenzen über werk-uasset, /Game → Pfad
  unity.rs                            GUID-Index, YAML-Scanner
  cache.rs                            blob-id → Referenzen
  graph.rs                            Graph pro Commit, transitive Hülle, Rückwärtssuche
app/src/assets.rs                     Tauri-Commands
ui/src/lib/assets/
  AssetsView.svelte                   Liste (Thumbnail, Typ, letzte Version, Status)
  AssetTimeline.svelte                Arbeitsstände + Versionen
  DependencyTree.svelte               Abhängigkeiten / „wird genutzt von“
  RestoreDialog.svelte                Testen / Überschreiben, mit oder ohne Abhängigkeiten,
                                      Wirkungsanalyse
```

## Fallstricke

- **Unreal-Editor offen:** Geladene Packages werden nicht neu eingelesen, und beim
  nächsten Speichern überschreibt der Editor den zurückgeholten Stand. Vor dem
  Zurückholen prüfen, ob der Editor läuft (`app/src/unreal.rs`), und warnen oder
  blockieren. Unity importiert Änderungen automatisch neu.
- **Umbenennungen und Redirectors (Unreal):** Unreal-Assets haben keine stabile ID
  pro Datei. Wir arbeiten mit Pfaden plus Git-Erkennung von Umbenennungen und
  aktualisieren die Manifest-Pfade beim Commit. Redirectors werden als
  Weiterleitung behandelt.
- **Globs vs. einzelne Dateien:** Globs sind bequem, aber eine neue Datei im Ordner
  gehört dann automatisch zum Asset. Die UI sollte das beim Veröffentlichen anzeigen.
- **Große Projekte:** Den Abhängigkeitsgraphen über alle Dateien zu bauen kann beim
  ersten Mal dauern (LFS-Inhalte müssen lokal sein). Das läuft im Hintergrund, und
  der Cache macht es danach schnell.

## Phasen

1. ✅ **Asset und Versionen** (umgesetzt, Branch `feat/assets`): Manifest in `werk-project`, Versions-Refs in `werk-git`
   (inkl. Refspec), Restore der eigenen Dateien (Testen und Überschreiben), Tab **Assets**
   mit Liste, Timeline und Thumbnail (uasset-Thumbnail; für Unity gibt es noch kein
   automatisches Vorschaubild, nur ein selbst gewähltes Bild).
2. **Abhängigkeitsgraph** (teilweise umgesetzt): Unreal mit dem bestehenden Parser
   plus Soft-Referenzen ✅, Unity mit GUID-Index und YAML-Scanner (`crates/werk-unity`,
   liest auch die `.meta`-Dateien, z. B. umgemappte Materialien eines Modells) ✅,
   Anzeige als Graph ✅. Offen: Blob-Cache (heute In-Memory-Cache nach Größe und
   Änderungszeit, nur Arbeitskopie), Veraltet-Status.
   Unity-Hinweise: binär gespeicherte Assets werden als „nicht lesbar“ gemeldet
   (Force Text nötig); GUIDs aus Paketen, die nicht in `Library/PackageCache`
   liegen (frischer Clone, Unity nie geöffnet), erscheinen als „fehlt“.
3. **Lock und Zurückholen mit Abhängigkeiten:** Lock beim Veröffentlichen, die drei
   Restore-Modi, Wirkungsanalyse.
- **Scene-Ansicht** (außerhalb der Phasen): Unreal-Levels (`.umap`) ✅, Unity-Scenes und
  Prefabs (`.unity`, `.prefab`) ✅: `werk-unity/src/scene.rs` liest GameObjects,
  Transforms, Meshes, Lights, Kameras und Collider, löst Prefab-Instanzen samt Overrides
  auf (Modell-Instanzen bleiben ein Objekt), `app/src/unity.rs` rechnet in das Szenenmodell
  der Unreal-Ansicht um (cm, Z oben). Bounds: Built-in-Meshes als Formen, Mesh-Assets
  (`m_LocalAABB`), SkinnedMeshRenderer (`m_AABB`), Modelle (FBX & Co.) werden im UI
  geladen und vermessen (Import-Skalierung aus der `.meta`).
  Offen: Meshes aus Paketen (`Library/PackageCache`), Teil-Meshes eines Modells
  (heute die Bounds des ganzen Modells), UI-Layout (RectTransform), Reihenfolge der
  Kinder wie im Editor (`m_Children`), Vorschaubilder.
4. **Pipeline-Komfort:** Status-Workflow (WIP/Review/Approved), Notizen und Review
   an Versionen, LFS-Locks pro Asset („auschecken“), optional Rollen pro Datei
   (Quelle/Export/Engine).

## Entscheidungen

- **Versionsnummern:** pro Asset fortlaufend, dreistellig: `v001`, `v002`, …
  Nicht frei benennbar. Eine Notiz an der Version ersetzt den Namen.
- **Restore:** zwei Möglichkeiten (Details unter „Zwei Restore-Arten“):
  - **Testen:** holt den Stand als lokale Kopie in die Arbeitskopie, ohne Commit.
  - **Überschreiben:** holt den Stand und committet ihn sofort.

- **Asset-ID:** feste ULID, Name ist frei änderbar (Details unter „Identität und
  Umbenennen“).
