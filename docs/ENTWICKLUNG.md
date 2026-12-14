# werk. entwickeln

Technische Details für alle, die an werk. mitbauen wollen. Was werk. kann und wofür
es gedacht ist, steht im [README](../README.md).

## Selbst bauen

Voraussetzungen: Rust (stable), Node.js ≥ 20, git (+ optional git-lfs).
Linux braucht zusätzlich die [Tauri-Systempakete](https://v2.tauri.app/start/prerequisites/).

```bash
npm install
npm run tauri dev      # App mit Hot-Reload starten
cargo test             # Tests des Git-Kerns
npm run check          # Typecheck des Frontends
npm run tauri build    # Installer/Bundle erzeugen
```

## Architektur

```
Cargo.toml              Rust-Workspace
crates/werk-git/        Git-Kern (UI-unabhängig, testbar)
  repo.rs               Lesen via libgit2 (git2): Status, Log, Branches, Diffs
  cli.rs                Schreiben/Netzwerk via git-CLI: stage, commit, fetch, pull, push
  graph.rs              Lane-Layout für den Commit-Graphen
  diff.rs               Diff → serialisierbare Hunks/Zeilen
crates/werk-accounts/   Git-Accounts, Tokens im Schlüsselbund, Hosting-APIs
crates/werk-settings/   Programme, Templates, Defaults, Scaffolding
crates/werk-project/    Projekt-Metadaten im Repo (.werk/), Asset-Manifeste (.werk/assets/)
crates/werk-assets/     Assets: Versionen (refs/werk/assets/…), Testen/Überschreiben
app/                    Tauri-2-Shell: stellt den Kern dem UI als Commands bereit
ui/                     Svelte-5-Frontend (TypeScript, Vite)
```

**Hybrid-Backend:** Lesen über libgit2 ist schnell und braucht kein Output-Parsing.
Alles Schreibende läuft über die echte `git`-Installation, damit Hooks,
Credential-Manager, `.gitattributes`-Filter und **Git LFS** (Pflicht für Unity/Unreal)
genauso funktionieren wie auf der Kommandozeile.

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

```bash
WERK_GITHUB_CLIENT_ID="Ov23li..." npm run tauri build
```

End-to-End-Test des Credential-Helpers (echter Schlüsselbund + echtes git):

```bash
cargo build -p werk && WERK_EXE="$PWD/target/debug/werk" cargo test -p werk-accounts -- --ignored
```

## Settings-Fenster & neue Projekte

Die Settings öffnen sich in einem eigenen Fenster (`ui/settings.html` → `ui/src/settings/`). Bereiche:

- **General:** Projektordner, Default-Branch, Standard-Account, private Repos, GitHub OAuth Client ID
- **Git accounts:** Accounts verwalten (`AccountsView`)
- **Team:** Personen mit eigenem Namen, Profilbild (lokal als `data:`-URL gespeichert) und beliebig vielen
  Accounts auf Git-Hosts (`team.json`). Ein Host-Account gehört immer genau einer Person – wird er einer anderen
  zugeordnet, wandert er dorthin. Im „New project“-Flow zeigt „Invite people“ nur Personen mit Account auf dem
  Host des gewählten Git-Accounts (GitLab zusätzlich per E-Mail), jeweils mit eigener Rolle. Unbekannte
  Usernames werden auf dem Host nachgeschlagen; „Add to team“ öffnet `settings.html#team?provider=…&host=…&username=…`
  mit vorausgefüllter Person oder der Option, den Account einer vorhandenen Person hinzuzufügen.
- **Programs:** pro Programm (Unity, Unreal, TouchDesigner, Godot, ohne Engine) die installierten Versionen
  (automatisch gefunden über Unity Hub, Epic Launcher, Derivative-Ordner, oder manuell hinzugefügt) und das
  Git-Setup für neue Projekte (`.gitignore`, LFS-Patterns, lockable Dateien)
- **Templates:** mitgelieferte Basis-Templates je Programm (nur lesbar, „Duplicate“ zum Anpassen) und eigene
  Templates: Ordner, Dateien mit Platzhaltern (`{{name}}`, `{{slug}}`, `{{program}}`, `{{version}}`, `{{year}}`),
  zusätzliche Ignores/LFS-Patterns, ein Ordner, der kopiert wird (z. B. ein vorbereitetes Unreal-/TD-Projekt),
  und optional „Engine erzeugt das Projekt“ (Unity per `-batchmode -createProject`, Godot per `project.godot`)
- **Updates:** installierte Version, Suche nach Updates, Download und Installation

`crates/werk-settings` speichert das in `programs.json`, `templates.json` und `defaults.json` im App-Config-Ordner
und enthält das Scaffolding. Was das Team teilen soll, landet im Repo unter `.werk/`.

**New project** führt durch: Template + Version → Name/Ort → Account, Repository beim Hoster
(Owner = eigener Account oder Organisation/Gruppe, privat/öffentlich) und Einladungen → Anlegen. werk. erzeugt
den Ordner, `git init` auf dem Default-Branch, `git lfs install --local`, Commit-Identität des Accounts, den
ersten Commit, legt das Repository über die API an (`crates/werk-accounts/src/hosting.rs`: GitHub/Enterprise,
GitLab, Gitea/Forgejo, Bitbucket), pusht und lädt Leute ein (GitHub/Gitea: Usernames, GitLab: Usernames oder
E-Mail; Bitbucket hat keine Einladungs-API). Fehler beim Hosten/Einladen sind nur Warnungen: Das lokale Projekt
steht immer. Benötigte Token-Rechte: GitHub `repo` (+ `read:org` für Organisationen), GitLab `api`.

## Updates & Releases

- `app/src/updater.rs` prüft beim Start und alle sechs Stunden die `latest.json` des neuesten GitHub-Releases
  und meldet ein Update an alle Fenster. Installiert wird erst, wenn keine Git-Aktion läuft.
- `.github/workflows/release.yml` baut bei jedem `v*`-Tag macOS (Universal, signiert und notarisiert) und
  Windows, signiert die Update-Pakete und legt einen Release-Entwurf an. Erst beim Veröffentlichen bekommen
  Nutzer das Update angeboten.
- **Nightly:** `.github/workflows/nightly.yml` baut täglich (nur wenn sich `main` geändert hat) oder per Hand
  den rollierenden Pre-Release `nightly` neu, signiert wie ein Release. Version = nächste Patch-Version mit
  Suffix, z. B. `0.1.3-nightly.20261130.42`: über dem aktuellen Stable, unter dem nächsten. Windows nur als
  NSIS-Installer (MSI kann keine Pre-Release-Versionen). Das Tag `nightly` zeigt auf einen Commit über `main`, der
  nur die Version in `app/tauri.conf.json` setzt und sie in der Message nennt (`Nightly 0.1.3-nightly.…`). Wer in Einstellungen → Updates „Get nightly builds"
  einschaltet (`updates.json`), bekommt die `latest.json` dieses Releases und zusätzlich Stable, wenn das neuer
  ist. Zurück auf Stable gibt es kein automatisches Downgrade: Das nächste Stable-Release kommt, sobald es neuer
  ist als die installierte Nightly.
- Für einen Release die Version in `app/tauri.conf.json`, `Cargo.toml` und `package.json` erhöhen, taggen
  und das Tag pushen.
