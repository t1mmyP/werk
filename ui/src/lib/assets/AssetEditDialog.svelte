<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { errorText } from "../api";
  import { assetsApi, kindLabel, type AssetSummary, type MemberPreview } from "../assetsApi";
  import Dialog from "../Dialog.svelte";
  import Icon from "../Icon.svelte";

  // Create a new asset or edit one: name, kind, description and which files
  // belong to it (paths, folders or glob patterns, one per line).
  let {
    asset = null,
    defaultKind,
    kinds,
    projectPath,
    onSaved,
    onClose,
  }: {
    asset?: AssetSummary | null;
    /** Type a new asset starts with (the table page it was created from). */
    defaultKind?: string;
    kinds: string[];
    projectPath: string;
    onSaved: (a: AssetSummary) => void;
    onClose: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  const start = asset;
  let name = $state(start?.name ?? "");
  // svelte-ignore state_referenced_locally
  let kind = $state(start?.kind ?? defaultKind ?? "character");
  let description = $state(start?.description ?? "");
  let members = $state((start?.members ?? []).join("\n"));
  let thumbnail = $state(start?.thumbnail ?? "");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let preview = $state<MemberPreview | null>(null);
  let previewError = $state<string | null>(null);

  const memberList = $derived(
    members
      .split("\n")
      .map((m) => m.trim())
      .filter(Boolean),
  );
  const kindOptions = $derived(kinds.includes(kind) ? kinds : [...kinds, kind]);

  // Live preview of the files the patterns cover.
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const list = memberList;
    clearTimeout(timer);
    if (!list.length) {
      preview = null;
      previewError = null;
      return;
    }
    timer = setTimeout(async () => {
      try {
        preview = await assetsApi.previewMembers(list);
        previewError = null;
      } catch (e) {
        preview = null;
        previewError = errorText(e);
      }
    }, 250);
    return () => clearTimeout(timer);
  });

  async function addPicked(directory: boolean) {
    const picked = await open({ directory, multiple: true, defaultPath: projectPath, title: directory ? "Add folders" : "Add files" });
    const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
    const added: string[] = [];
    for (const p of paths) {
      const rel = await assetsApi.memberPath(p).catch(() => null);
      if (!rel) {
        error = `${p} is not inside the project`;
        continue;
      }
      // Folders get "/**" so it is obvious that everything inside belongs to the asset.
      const entry = directory ? `${rel}/**` : rel;
      if (!memberList.includes(entry) && !added.includes(entry)) added.push(entry);
    }
    if (added.length) members = [...memberList, ...added].join("\n");
  }

  async function save() {
    busy = true;
    error = null;
    const input = {
      name: name.trim(),
      kind,
      description: description.trim() || null,
      members: memberList,
      thumbnail: thumbnail.trim() || null,
    };
    try {
      onSaved(start ? await assetsApi.update(start.id, input) : await assetsApi.create(input));
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<Dialog
  title={start ? `Edit ${start.name}` : "New asset"}
  icon="layers"
  submitLabel={start ? "Save" : "Create asset"}
  canSubmit={!!name.trim() && memberList.length > 0}
  {busy}
  width={560}
  onSubmit={save}
  {onClose}
>
  <div class="row">
    <label class="field grow">
      <span>Name</span>
      <input bind:value={name} placeholder="Hero" spellcheck="false" />
    </label>
    <label class="field">
      <span>Type</span>
      <select bind:value={kind}>
        {#each kindOptions as k (k)}
          <option value={k}>{kindLabel(k)}</option>
        {/each}
      </select>
    </label>
  </div>
  {#if start && start.name !== name.trim() && name.trim()}
    <p class="note">Renaming keeps all versions: they belong to the asset, not to its name.</p>
  {/if}

  <label class="field">
    <span>Description</span>
    <input bind:value={description} placeholder="Optional" />
  </label>

  <div class="field">
    <span>Files</span>
    <textarea
      bind:value={members}
      rows="5"
      spellcheck="false"
      placeholder={"Content/Characters/Hero/**\nAssets/Characters/Hero/**\nsource/hero/*.blend"}
    ></textarea>
    <div class="pick">
      <button type="button" onclick={() => addPicked(true)}><Icon name="folder" size={13} /> Add folder…</button>
      <button type="button" onclick={() => addPicked(false)}><Icon name="file" size={13} /> Add files…</button>
      <span class="note grow">One path, folder or pattern per line. <code>*</code> matches within a folder, <code>**</code> across folders. Unity <code>.meta</code> files come along.</span>
    </div>
    {#if previewError}
      <p class="err">{previewError}</p>
    {:else if preview}
      <div class="preview">
        <strong>{preview.count.toLocaleString()} {preview.count === 1 ? "file" : "files"}</strong>
        {#if preview.count === 0}
          <span class="dim">: nothing in the project matches yet.</span>
        {/if}
        {#if preview.paths.length}
          <ul>
            {#each preview.paths.slice(0, 6) as p (p)}
              <li title={p}>{p}</li>
            {/each}
            {#if preview.count > 6}
              <li class="dim">… and {(preview.count - 6).toLocaleString()} more</li>
            {/if}
          </ul>
        {/if}
      </div>
    {/if}
  </div>

  <label class="field">
    <span>Picture</span>
    <input bind:value={thumbnail} placeholder="Automatic (Unreal thumbnail or first image)" spellcheck="false" />
  </label>

  {#if error}<p class="err">{error}</p>{/if}
</Dialog>

<style>
  .row {
    display: flex;
    gap: 10px;
  }
  .grow {
    flex: 1;
  }
  textarea {
    font-family: var(--mono);
    font-size: 12px;
    resize: vertical;
  }
  .pick {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .pick button {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  code {
    font-family: var(--mono);
    font-size: 11px;
  }
  .preview {
    font-size: 12px;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
  }
  .preview ul {
    list-style: none;
    margin: 6px 0 0;
    padding: 0;
    font-family: var(--mono);
    font-size: 11px;
  }
  .preview li {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .dim {
    color: var(--text-dim);
  }
  .err {
    color: #ffb4b0;
    white-space: pre-wrap;
  }
</style>
