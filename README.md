# werk.

Versionsverwaltung für interaktive Projekte (Unity, Unreal, TouchDesigner, …).
Basis ist ein plattformübergreifender Git-Client (Windows, macOS, Linux).

## Architektur

```
Cargo.toml              Rust-Workspace
crates/werk-git/      Git-Kern (UI-unabhängig, testbar)
  repo.rs               Lesen via libgit2 (git2): Status, Log, Branches, Diffs
  cli.rs                Schreiben/Netzwerk via git-CLI: stage, commit, fetch, pull, push
  graph.rs              Lane-Layout für den Commit-Graphen
  diff.rs               Diff → serialisierbare Hunks/Zeilen
app/                    Tauri-2-Shell: stellt den Kern dem UI als Commands bereit
ui/                     Svelte-5-Frontend (TypeScript, Vite)
```

**Hybrid-Backend:** Lesen über libgit2 ist schnell und braucht kein Output-Parsing.
Alles Schreibende läuft über die echte `git`-Installation, damit Hooks,
Credential-Manager, `.gitattributes`-Filter und **Git LFS** (Pflicht für Unity/Unreal)
genauso funktionieren wie auf der Kommandozeile.

## Entwicklung

Voraussetzungen: Rust (stable), Node.js ≥ 20, git (+ optional git-lfs).
Linux braucht zusätzlich die [Tauri-Systempakete](https://v2.tauri.app/start/prerequisites/).

```powershell
npm install
npm run tauri dev      # App mit Hot-Reload starten
cargo test             # Tests des Git-Kerns
npm run check          # Typecheck des Frontends
npm run tauri build    # Installer/Bundle erzeugen
```

## Stand (v0.1)

- Repository öffnen / neu anlegen, zuletzt geöffnete Repos
- Changes: Unstaged/Staged, Stage/Unstage/Discard pro Datei oder alle, Diff-Ansicht
- Commit (inkl. Amend, Ctrl+Enter)
- History: Commit-Graph über alle Branches, Ref-Labels, Commit-Details mit Datei-Diffs
- Branches: lokal/remote, Checkout (Doppelklick), Erstellen, Löschen, Ahead/Behind
- Fetch / Pull / Push (Upstream wird beim ersten Push automatisch gesetzt)

## Git-Accounts & Projekt-Settings

`crates/werk-accounts` verwaltet beliebig viele Accounts (GitHub, GitLab, Gitea, Bitbucket, eigene Server).

- **Metadaten** (Host, Username, Commit-Identität, SSH-Key-Pfad) liegen in `accounts.json` im App-Config-Ordner.
- **Tokens** liegen ausschließlich im Schlüsselbund des Betriebssystems (Windows Credential Manager,
  macOS Keychain, Linux Secret Service).
- **Projekt-Settings** (`projects.json`, pro Repo-Pfad): zugewiesener Account, Commit-Identität, Anzeigename.
  Die Identität wird zusätzlich in die lokale `.git/config` geschrieben, damit auch Commits aus dem Terminal
  oder aus Engine-Plugins passen.
- **Wie der Account greift:** Bei jedem git-Aufruf eines Projekts setzt werk. `-c credential.helper=` (leert
  systemweite Helper wie den Git Credential Manager) und registriert sich selbst als einzigen Helper
  (`werk credential-helper …`). Der Token wird nur für den Host des Accounts herausgegeben. Bei SSH-Remotes
  wird `GIT_SSH_COMMAND` auf den Key des Accounts gesetzt. So können zwei Projekte auf demselben Host
  verschiedene Accounts nutzen.

**GitHub-Login im Browser** nutzt den OAuth Device Flow (kein Client Secret nötig). Dafür braucht werk.
einmalig eine registrierte GitHub OAuth App mit aktiviertem „Device Flow“. Die Client ID wird entweder in der
App eingegeben (`settings.json`) oder beim Build fest eingebaut:

```powershell
$env:WERK_GITHUB_CLIENT_ID="Ov23li..."; npm run tauri build
```

End-to-End-Test des Helpers (echter Schlüsselbund + echtes git):

```powershell
cargo build -p werk; $env:WERK_EXE="$PWD\target\debug\werk.exe"; cargo test -p werk-accounts -- --ignored
```

## Settings-Fenster & neue Projekte

Die Settings öffnen sich in einem eigenen Fenster (⚙ auf der Startseite oder im Projekt-Header,
`ui/settings.html` → `ui/src/settings/`). Bereiche:

- **General:** Projektordner, Default-Branch, Standard-Account, private Repos, GitHub OAuth Client ID
- **Git accounts:** dieselbe Ansicht wie bisher (`AccountsView`), jetzt eingebettet
- **Programs:** pro Programm (Unity, Unreal, TouchDesigner, Godot, ohne Engine) die installierten Versionen
  (automatisch gefunden über Unity Hub, Epic Launcher, Derivative-Ordner, oder manuell hinzugefügt) und das
  Git-Setup für neue Projekte (`.gitignore`, LFS-Patterns, lockable Dateien)
- **Templates:** mitgelieferte Basis-Templates je Programm (nur lesbar, „Duplicate“ zum Anpassen) und eigene
  Templates: Ordner, Dateien mit Platzhaltern (`{{name}}`, `{{slug}}`, `{{program}}`, `{{version}}`, `{{year}}`),
  zusätzliche Ignores/LFS-Patterns, ein Ordner, der kopiert wird (z. B. ein vorbereitetes Unreal-/TD-Projekt),
  und optional „Engine erzeugt das Projekt“ (Unity per `-batchmode -createProject`, Godot per `project.godot`)

`crates/werk-settings` speichert das in `programs.json`, `templates.json` und `defaults.json` im App-Config-Ordner
und enthält das Scaffolding. Was das Team teilen soll, landet im Repo unter `.werk/`.

**New project** (Startseite) führt durch: Template + Version → Name/Ort → Account, Repository beim Hoster
(Owner = eigener Account oder Organisation/Gruppe, privat/öffentlich) und Einladungen → Anlegen. werk. erzeugt
den Ordner, `git init` auf dem Default-Branch, `git lfs install --local`, Commit-Identität des Accounts, den
ersten Commit, legt das Repository über die API an (`crates/werk-accounts/src/hosting.rs`: GitHub/Enterprise,
GitLab, Gitea/Forgejo, Bitbucket), pusht und lädt Leute ein (GitHub/Gitea: Usernames, GitLab: Usernames oder
E-Mail; Bitbucket hat keine Einladungs-API). Fehler beim Hosten/Einladen sind nur Warnungen: Das lokale Projekt
steht immer. Benötigte Token-Rechte: GitHub `repo` (+ `read:org` für Organisationen), GitLab `api`.

## Roadmap

1. **Git-Client vervollständigen:** Hunk-/Zeilen-Staging, Stash, Merge/Rebase mit
   Konfliktauflösung, Tags, Clone, Remote-Verwaltung, Dateisystem-Watcher statt Fokus-Refresh,
   virtualisierte Listen für sehr große Repos
2. **LFS & große Binärdateien:** LFS-Tracking-UI, File-Locking (`git lfs lock`),
   Vorschau für Bilder/Texturen/Audio
3. **Pipelines:** deklarative Pipeline-Definitionen (z. B. Build, Export, Validierung)
   als eigenes Crate `crates/werk-pipeline`, ausgelöst durch Commits/Branches/manuell
4. **Integrationen** (`crates/integrations/*`): Unity (YAML-Merge, `.meta`-Prüfung,
   Editor-Plugin), Unreal (`.uasset`-Locking, Build-Automation), TouchDesigner
   (`.toe` ↔ externalisierte `.tox`/Text-Dateien für sinnvolle Diffs)
