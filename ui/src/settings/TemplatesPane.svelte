<script lang="ts">
  import { ask, open } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import { errorText, type EngineKind } from "../lib/api";
  import EngineIcon from "../lib/EngineIcon.svelte";
  import {
    announceSettingsChanged,
    lines,
    PROGRAM_INFO,
    PROGRAM_KINDS,
    settingsApi,
    type Template,
  } from "../lib/settingsApi";

  let templates = $state<Template[]>([]);
  let selectedId = $state<string | null>(null);
  // Working copy of the selected template; folders/LFS edited as text.
  let draft = $state<Template | null>(null);
  let folders = $state("");
  let lfsExtra = $state("");
  let busy = $state(false);
  let message = $state<{ ok: boolean; text: string } | null>(null);

  const groups = $derived(
    PROGRAM_KINDS.map((k) => ({ kind: k, items: templates.filter((t) => t.program === k) })).filter((g) => g.items.length),
  );
  const readonly = $derived(!!draft?.builtin);

  onMount(load);

  async function load(select?: string) {
    try {
      templates = await settingsApi.templates();
      const id = select ?? selectedId ?? templates[0]?.id;
      const t = templates.find((x) => x.id === id) ?? templates[0];
      if (t) edit(t);
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    }
  }

  function edit(t: Template) {
    selectedId = t.id;
    draft = structuredClone($state.snapshot(t));
    folders = t.folders.join("\n");
    lfsExtra = t.lfsExtra.join("\n");
    message = null;
  }

  function blank(program: EngineKind): Template {
    return {
      id: "",
      name: `New ${PROGRAM_INFO[program].label} template`,
      description: "",
      program,
      folders: [],
      files: [{ path: "README.md", content: "# {{name}}\n" }],
      gitignoreExtra: "",
      lfsExtra: [],
      sourceDir: null,
      engineFolder: "",
      createEngineProject: false,
      useLfs: program !== "generic",
      builtin: false,
    };
  }

  function create() {
    const program = draft?.program ?? "unity";
    selectedId = null;
    draft = blank(program);
    folders = "";
    lfsExtra = "";
    message = null;
  }

  function duplicate() {
    if (!draft) return;
    const copy = structuredClone($state.snapshot(draft));
    copy.id = "";
    copy.builtin = false;
    copy.name = `${copy.name} (copy)`;
    selectedId = null;
    draft = copy;
    message = { ok: true, text: "Copy created. Change it and save." };
  }

  async function save() {
    if (!draft) return;
    busy = true;
    message = null;
    try {
      const t: Template = { ...$state.snapshot(draft), folders: lines(folders), lfsExtra: lines(lfsExtra) };
      const saved = await settingsApi.saveTemplate(t);
      await load(saved.id);
      await announceSettingsChanged("templates");
      message = { ok: true, text: "Template saved" };
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    } finally {
      busy = false;
    }
  }

  async function remove() {
    if (!draft || !draft.id) return;
    const ok = await ask(`Delete the template "${draft.name}"? Existing projects are not affected.`, {
      title: "Delete template",
      kind: "warning",
    });
    if (!ok) return;
    try {
      await settingsApi.deleteTemplate(draft.id);
      selectedId = null;
      await load();
      await announceSettingsChanged("templates");
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    }
  }

  async function pickSource() {
    const path = await open({ directory: true, title: "Folder to copy into every new project" });
    if (typeof path === "string" && draft) draft.sourceDir = path;
  }

  const canCreateEngine = $derived(draft?.program === "unity" || draft?.program === "godot" || draft?.program === "unreal" || draft?.program === "touchdesigner");
</script>

<div class="pane">
  <div class="pane-list">
    {#each groups as g (g.kind)}
      <div class="group-title">{PROGRAM_INFO[g.kind].label}</div>
      {#each g.items as t (t.id)}
        <button class="list-item" class:active={selectedId === t.id} onclick={() => edit(t)}>
          <span class="ico"><EngineIcon kind={t.program} size={16} />{#if t.program === "generic"}◇{/if}</span>
          <span class="list-text">
            <span class="label">{t.name}</span>
            <span class="dim small">{t.builtin ? "built-in" : "custom"}</span>
          </span>
        </button>
      {/each}
    {/each}
    <button class="primary new" onclick={create}>+ New template</button>
  </div>

  <div class="pane-body">
    {#if draft}
      <div class="inner">
        <div class="head">
          <h2 class="grow">
            <EngineIcon kind={draft.program} size={22} />
            {draft.id ? draft.name : "New template"}
          </h2>
          {#if readonly}<span class="badge">built-in</span>{/if}
        </div>
        {#if readonly}
          <div class="section notice">
            <span class="grow dim">Built-in templates are updated with werk. To change one, duplicate it and edit the copy.</span>
            <button class="primary" onclick={duplicate}>Duplicate</button>
          </div>
        {/if}

        <fieldset disabled={readonly}>
          <div class="section">
            <h3>Basics</h3>
            <p class="hint dim">Shown when choosing a template in New project.</p>
            <div class="cols">
              <label class="field">Name <input bind:value={draft.name} /></label>
              <label class="field">Program
                <select bind:value={draft.program}>
                  {#each PROGRAM_KINDS as k}<option value={k}>{PROGRAM_INFO[k].label}</option>{/each}
                </select>
              </label>
            </div>
            <label class="field">Description <textarea rows="2" class="prose" bind:value={draft.description}></textarea></label>
          </div>

          <div class="section">
            <h3>Engine project</h3>
            <p class="hint dim">
              Copy a prepared project folder (e.g. an Unreal or TouchDesigner starter project). werk. can also let the
              engine create the project itself.
            </p>
            <label class="field">Copy from folder
              <div class="row">
                <input class="grow" bind:value={draft.sourceDir} placeholder="Nothing to copy" />
                <button onclick={pickSource}>Browse…</button>
                {#if draft.sourceDir}<button class="ghost" onclick={() => draft && (draft.sourceDir = null)}>×</button>{/if}
              </div>
            </label>
            <div class="cols">
              <label class="field">Engine project folder (inside the repository)
                <input bind:value={draft.engineFolder} placeholder="Repository root" />
              </label>
              <div class="field">
                &nbsp;
                <label class="check" class:dim={!canCreateEngine}>
                  <input type="checkbox" bind:checked={draft.createEngineProject} disabled={!canCreateEngine} />
                  {draft.program === "unity" ? "Let Unity create the project (batch mode)" : draft.program === "godot" ? "Write a project.godot" : draft.program === "unreal" ? "Write a blank .uproject" : draft.program === "touchdesigner" ? "Create an empty .toe" : "Not available for this program"}
                </label>
              </div>
            </div>
          </div>

          <div class="section">
            <h3>Folders &amp; files</h3>
            <p class="hint dim">
              Placeholders: <code>{"{{name}}"}</code> <code>{"{{slug}}"}</code> <code>{"{{program}}"}</code>
              <code>{"{{version}}"}</code> <code>{"{{year}}"}</code>. Empty folders get a <code>.gitkeep</code>.
            </p>
            <label class="field">Folders (one per line)
              <textarea rows="5" bind:value={folders} spellcheck="false" placeholder="Assets/Art&#10;Docs"></textarea>
            </label>
            {#each draft.files as f, i}
              <div class="file">
                <div class="row">
                  <input class="grow mono" bind:value={f.path} placeholder="path/in/project.txt" />
                  <button class="ghost" title="Remove file" onclick={() => draft?.files.splice(i, 1)}>×</button>
                </div>
                <textarea rows="4" bind:value={f.content} spellcheck="false"></textarea>
              </div>
            {/each}
            <button onclick={() => draft?.files.push({ path: "", content: "" })}>+ Add file</button>
          </div>

          <div class="section">
            <h3>Git additions</h3>
            <p class="hint dim">Added to the program's git setup (Settings › Programs).</p>
            <label class="check"><input type="checkbox" bind:checked={draft.useLfs} /> Use Git LFS for binary files</label>
            <div class="cols">
              <label class="field">Extra .gitignore lines
                <textarea rows="5" bind:value={draft.gitignoreExtra} spellcheck="false"></textarea>
              </label>
              <label class="field">Extra LFS patterns
                <textarea rows="5" bind:value={lfsExtra} spellcheck="false" disabled={!draft.useLfs || readonly}></textarea>
              </label>
            </div>
          </div>
        </fieldset>

        {#if !readonly}
          <div class="actions">
            {#if draft.id}<button class="ghost danger" onclick={remove}>Delete template</button>{/if}
            <span class="grow"></span>
            {#if draft.id}<button onclick={duplicate}>Duplicate</button>{/if}
            <button class="primary" disabled={busy || !draft.name.trim()} onclick={save}>Save template</button>
          </div>
        {/if}
        {#if message}<div class="msg" class:ok={message.ok}>{message.text}</div>{/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .ico {
    width: 18px;
    display: inline-flex;
    justify-content: center;
    color: var(--text-dim);
  }
  .new {
    margin-top: 12px;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 14px;
  }
  .notice {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  fieldset {
    border: 0;
    padding: 0;
    margin: 0;
    min-width: 0;
  }
  fieldset:disabled .section {
    opacity: 0.75;
  }
  .prose {
    font-family: inherit !important;
    font-size: 13px !important;
  }
  .file {
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 8px;
    margin-bottom: 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .file textarea {
    font-family: var(--mono);
    font-size: 12px;
    resize: vertical;
  }
  code {
    font-family: var(--mono);
    font-size: 11px;
  }
</style>
