<p align="center">
  <img src="app/icons/128x128@2x.png" width="112" alt="werk. App-Icon">
</p>

<h1 align="center">werk.</h1>

<p align="center">
  <strong>Versionsverwaltung für interaktive Projekte.</strong><br>
  Für alle, die mit Unity, Unreal, TouchDesigner oder Godot arbeiten und ihre Projekte sicher speichern,
  teilen und zurückverfolgen wollen, ohne sich mit der Kommandozeile herumzuschlagen.
</p>

<p align="center">
  <a href="https://github.com/t1mmyP/werk/releases/latest"><strong>⬇ Download für macOS & Windows</strong></a>
</p>

<p align="center">
  <img src="docs/images/preview.png" alt="werk. zeigt die Projektgeschichte als Graph und eine Bildvorschau einer Datei">
</p>

---

## Worum geht's?

Wer an Spielen, Installationen oder Echtzeit-Visuals arbeitet, kennt das Problem: Ordner wie
`Projekt_final_v3_wirklich_final`, kaputte Szenen nach einem Absturz und die Frage, wer zuletzt
an welcher Datei war.

**werk.** löst das mit **Git**, dem Standard für Versionsverwaltung, verpackt in eine App, die sich
anfühlt wie ein Werkzeug für Kreative und nicht wie ein Programmierwerkzeug:

- **Jede Änderung wird gespeichert.** Du kannst jederzeit zu einem früheren Stand zurück.
- **Zusammenarbeit ohne Chaos.** Mehrere Leute arbeiten am selben Projekt, werk. hält alles zusammen.
- **Große Dateien sind kein Problem.** Texturen, Modelle und Szenen landen automatisch im richtigen Speicher (Git LFS).
- **Dein Programm wird erkannt.** werk. weiß, welche Dateien bei Unity, Unreal & Co. ins Projekt gehören und welche nicht.

## Was werk. kann

### Alles zum Projekt auf einen Blick

Die Startseite eines Projekts zeigt die Beschreibung (README), wer daran arbeitet, offene Aufgaben
und die letzten Releases. Neue Leute einladen geht direkt von hier.

### Änderungen sehen und speichern

Unter **Changes** siehst du, was sich seit dem letzten Speichern geändert hat: als Ordnerbaum,
bei Texten Zeile für Zeile und bei Bildern als Gegenüberstellung von vorher und nachher.
Auswählen, kurze Nachricht schreiben, fertig.

### Die Geschichte deines Projekts

<img src="docs/images/history.png" alt="Projektgeschichte mit Commit-Graph und den geänderten Dateien eines Stands">

Unter **History** liegt jeder gespeicherte Stand. Klick einen an und du siehst, was damals geändert
wurde, oder stöberst durch alle Dateien so, wie sie zu diesem Zeitpunkt aussahen, mit Vorschau für
Bilder, 3D-Modelle und Code. Wichtige Stände
markierst du mit einem Tag, zum Beispiel für eine Ausstellung oder einen Build.

### Neue Projekte in Sekunden

<img src="docs/images/programs.png" alt="Einstellungen mit den gefundenen Unity-Versionen und dem Git-Setup für neue Projekte">

werk. findet deine installierten Unity-Versionen, Unreal Engines und TouchDesigner automatisch.
Ein neues Projekt bekommt sofort die passenden Einstellungen: welche Dateien ignoriert werden,
welche als große Dateien gespeichert werden. Auf Wunsch legt werk. das Projekt gleich auf GitHub,
GitLab, Gitea oder Bitbucket an und lädt dein Team ein. Mit eigenen **Templates** startet jedes
Projekt mit deiner Ordnerstruktur.

### Teamarbeit

- **Pull Requests und Issues** direkt in der App lesen, kommentieren und bearbeiten
- **Releases** anlegen und verwalten
- **Mehrere Accounts**, zum Beispiel privat und für die Arbeit, und pro Projekt festlegen, welcher gilt
- Zugangsdaten liegen sicher im Schlüsselbund deines Systems

### Bleibt aktuell

werk. sucht selbst nach neuen Versionen und sagt dir Bescheid. Das Update installierst du mit einem
Klick in den Einstellungen.

## Installieren

| System | Download |
|---|---|
| **macOS** (Apple Silicon & Intel) | `.dmg` aus dem [neuesten Release](https://github.com/t1mmyP/werk/releases/latest), signiert und von Apple geprüft |
| **Windows** | `-setup.exe` aus dem [neuesten Release](https://github.com/t1mmyP/werk/releases/latest). Noch nicht signiert: Bei der Warnung von Windows auf „Weitere Informationen“ → „Trotzdem ausführen“ klicken |
| **Linux** | noch kein fertiger Download, aber [selbst bauen](docs/ENTWICKLUNG.md) funktioniert |

werk. braucht ein installiertes [git](https://git-scm.com/downloads). Für Unity- und Unreal-Projekte
zusätzlich [Git LFS](https://git-lfs.com).

## Roadmap

werk. ist noch jung (Version 0.1). Das ist geplant:

### Als Nächstes
- **Unreal-Assets vergleichen:** sehen, was sich in einem Blueprint oder Material geändert hat, statt nur „Binärdatei“
- **Nightly-Version** zum Ausprobieren neuer Funktionen, umschaltbar in den Einstellungen
- **Dateien sperren** (LFS Locking), damit nicht zwei Leute gleichzeitig dieselbe Szene bearbeiten
- **Zwischenspeichern** (Stash): Änderungen kurz beiseitelegen, ohne sie zu speichern

### Danach
- **Konflikte lösen:** verständliche Hilfe, wenn zwei Leute dieselbe Datei geändert haben
- **Nur Teile einer Datei speichern** (Zeilen- und Abschnitts-Auswahl)
- **Schneller bei riesigen Projekten** durch automatisches Erkennen von Änderungen
- **Linux-Downloads** und signierte Windows-Installer

### Später
- **Pipelines:** automatisch bauen, exportieren oder prüfen, wenn sich etwas ändert
- **Engine-Integrationen:**
  - Unity: Szenen sauber zusammenführen, fehlende `.meta`-Dateien finden
  - Unreal: Assets sperren, Builds automatisieren
  - TouchDesigner: `.toe`-Dateien so zerlegen, dass Änderungen lesbar werden

Ideen oder Wünsche? Gerne als [Issue](https://github.com/t1mmyP/werk/issues).

## Mitmachen

Wie werk. aufgebaut ist und wie du es selbst baust, steht in [docs/ENTWICKLUNG.md](docs/ENTWICKLUNG.md).
