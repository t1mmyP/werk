<script lang="ts">
  import { ask, open } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import { errorText, type EngineKind } from "../lib/api";
  import EngineIcon from "../lib/EngineIcon.svelte";
  import {
    announceSettingsChanged,
    lines,
    PROGRAM_INFO,
    settingsApi,
    type Program,
  } from "../lib/settingsApi";

  let programs = $state<Program[]>([]);
  let selected = $state<EngineKind>("unity");
  let scanning = $state(true);
  let busy = $state(false);
  let message = $state<{ ok: boolean; text: string } | null>(null);

  // Editable git defaults of the selected program.
  let ignore = $state("");
  let lfs = $state("");
  let lockable = $state("");
  let dirty = $state(false);
  // Manual add.
  let newVersion = $state("");

  const program = $derived(programs.find((p) => p.kind === selected) ?? null);

  onMount(() => load());

  async function load() {
    scanning = true;
    try {
      programs = await settingsApi.programs(true);
      select(selected);
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    } finally {
      scanning = false;
    }
  }

  function select(kind: EngineKind) {
    selected = kind;
    const p = programs.find((x) => x.kind === kind);
    if (!p) return;
    ignore = p.gitignore;
    lfs = p.lfsPatterns.join("\n");
    lockable = p.lockablePatterns.join("\n");
    dirty = false;
    message = null;
  }

  function replace(p: Program) {
    programs = programs.map((x) => (x.kind === p.kind ? p : x));
    select(p.kind);
    announceSettingsChanged("programs");
  }

  async function run(op: () => Promise<Program>, ok?: string) {
    busy = true;
    message = null;
    try {
      replace(await op());
      if (ok) message = { ok: true, text: ok };
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    } finally {
      busy = false;
    }
  }

  async function addInstallation() {
    const path = await open({ title: `Select the ${PROGRAM_INFO[selected].label} executable`, multiple: false, directory: false });
    if (typeof path !== "string") return;
    await run(() => settingsApi.addInstallation(selected, path, newVersion || undefined), "Installation added");
    newVersion = "";
  }

  async function setDefault(id: string | null) {
    if (!program) return;
    await run(() => settingsApi.saveProgram({ ...$state.snapshot(program), defaultInstallation: id }));
  }

  async function saveGit() {
    if (!program) return;
    const p: Program = {
      ...$state.snapshot(program),
      gitignore: ignore,
      lfsPatterns: lines(lfs),
      lockablePatterns: lines(lockable),
      customized: true,
    };
    await run(() => settingsApi.saveProgram(p), "Git defaults saved");
  }

  async function reset() {
    const ok = await ask(`Reset the git defaults of ${PROGRAM_INFO[selected].label} to werk's built-in values?`, {
      title: "Reset git defaults",
      kind: "warning",
    });
    if (ok) await run(() => settingsApi.resetProgram(selected), "Built-in defaults restored");
  }

  // Default = explicit choice, else the newest installation.
  const effectiveDefault = $derived(program?.defaultInstallation ?? program?.installations[0]?.id ?? null);
</script>

<div class="pane">
  <div class="pane-list">
    {#each programs as p (p.kind)}
      <button class="list-item" class:active={selected === p.kind} onclick={() => select(p.kind)}>
        <span class="ico"><EngineIcon kind={p.kind} size={18} />{#if p.kind === "generic"}◇{/if}</span>
        <span class="list-text">
          <span class="label">{PROGRAM_INFO[p.kind].label}</span>
          <span class="dim small">
            {#if p.kind === "generic"}git defaults only{:else if p.installations.length}{p.installations.length} installed{:else}not found{/if}
            {#if p.customized}· customised{/if}
          </span>
        </span>
      </button>
    {/each}
    {#if scanning}<p class="dim small empty">Looking for installations…</p>{/if}
  </div>

  <div class="pane-body">
    {#if program}
      <div class="inner">
        <h2><EngineIcon kind={program.kind} size={22} /> {PROGRAM_INFO[program.kind].label}</h2>
        <p class="lead dim">{PROGRAM_INFO[program.kind].hint}</p>

        {#if program.kind !== "generic"}
          <div class="section">
            <h3>Installations</h3>
            <p class="hint dim">The default version is preselected for new projects and recorded in <code>.werk/project.toml</code>.</p>
            {#each program.installations as i (i.id)}
              <div class="install" class:is-default={effectiveDefault === i.id}>
                <input
                  type="radio"
                  name="default-install"
                  title="Use for new projects"
                  checked={effectiveDefault === i.id}
                  onchange={() => setDefault(i.id)}
                />
                <span class="ver">{i.version ?? "unknown version"}</span>
                <span class="path dim mono" title={i.path}>{i.path}</span>
                <span class="badge">{i.detected ? "found" : "manual"}</span>
                <button class="ghost" title={i.detected ? "Hide" : "Remove"} disabled={busy}
                  onclick={() => run(() => settingsApi.removeInstallation(program.kind, i.id))}>×</button>
              </div>
            {:else}
              <p class="dim small">No installation found. Add the editor executable below.</p>
            {/each}
            <div class="row add">
              <input class="ver-input" bind:value={newVersion} placeholder="Version (optional)" />
              <button disabled={busy} onclick={addInstallation}>Add executable…</button>
              <span class="grow"></span>
              {#if program.hiddenInstallations.length}
                <button class="ghost small" onclick={() => run(() => settingsApi.unhideInstallations(program.kind))}>
                  Show {program.hiddenInstallations.length} hidden
                </button>
              {/if}
              <button class="ghost" disabled={scanning} onclick={load}>{scanning ? "Scanning…" : "Rescan"}</button>
            </div>
          </div>
        {/if}

        <div class="section">
          <h3>Git setup for new projects</h3>
          <p class="hint dim">
            Every new {PROGRAM_INFO[program.kind].label} project gets this <code>.gitignore</code> and these
            <code>.gitattributes</code>. Templates can add more.
            {#if !program.customized}These are werk's built-in defaults.{/if}
          </p>
          <label class="field">.gitignore
            <textarea rows="12" bind:value={ignore} oninput={() => (dirty = true)} spellcheck="false"></textarea>
          </label>
          <div class="cols">
            <label class="field">Git LFS patterns (one per line)
              <textarea rows="8" bind:value={lfs} oninput={() => (dirty = true)} spellcheck="false"></textarea>
            </label>
            <label class="field">Lockable (cannot be merged, lock before editing)
              <textarea rows="8" bind:value={lockable} oninput={() => (dirty = true)} spellcheck="false"></textarea>
            </label>
          </div>
          <div class="actions">
            {#if program.customized}<button class="ghost" disabled={busy} onclick={reset}>Reset to built-in</button>{/if}
            <span class="grow"></span>
            <button class="primary" disabled={busy || !dirty} onclick={saveGit}>Save git setup</button>
          </div>
        </div>
        {#if message}<div class="msg" class:ok={message.ok}>{message.text}</div>{/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .ico {
    width: 20px;
    display: inline-flex;
    justify-content: center;
    color: var(--text-dim);
  }
  .install {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 8px;
    border-radius: 6px;
  }
  .install:hover {
    background: var(--accent-soft);
  }
  .install.is-default .ver {
    color: var(--accent);
  }
  .ver {
    font-weight: 600;
    min-width: 110px;
  }
  .path {
    flex: 1;
    min-width: 0;
    font-size: 11px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    direction: rtl;
    text-align: left;
  }
  .add {
    margin-top: 10px;
  }
  .ver-input {
    width: 150px;
  }
  code {
    font-family: var(--mono);
    font-size: 11px;
  }
</style>
