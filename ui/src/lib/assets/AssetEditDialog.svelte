<script lang="ts">
  import { errorText } from "../api";
  import { assetsApi, kindLabel, type AssetSummary, type MemberPreview } from "../assetsApi";
  import Dialog from "../Dialog.svelte";
  import Icon from "../Icon.svelte";
  import AssetFilePicker from "./AssetFilePicker.svelte";
  import FileThumb from "./FileThumb.svelte";
  import ImageCropper from "./ImageCropper.svelte";
  import ThumbnailField from "./ThumbnailField.svelte";

  // Create a new asset or edit one: name, kind, description and which files
  // belong to it. Files are chosen in the project explorer (AssetFilePicker);
  // patterns can still be typed as text.
  let {
    asset = null,
    defaultKind,
    kinds,
    onSaved,
    onClose,
  }: {
    asset?: AssetSummary | null;
    /** Type a new asset starts with (the table page it was created from). */
    defaultKind?: string;
    kinds: string[];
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
  let thumbnail = $state<string | null>(start?.thumbnail ?? null);
  /** A new custom picture (cropped, data URL). */
  let thumbnailImage = $state<string | null>(null);
  /** The image being cropped. */
  let cropping = $state<string | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let preview = $state<MemberPreview | null>(null);
  let previewError = $state<string | null>(null);
  let picking = $state(false);
  let asText = $state(false);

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

  function removeMember(m: string) {
    members = memberList.filter((x) => x !== m).join("\n");
  }

  async function save() {
    busy = true;
    error = null;
    const input = {
      name: name.trim(),
      kind,
      description: description.trim() || null,
      members: memberList,
      thumbnail: thumbnail?.trim() || null,
      thumbnailImage,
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
  width={600}
  onSubmit={save}
  onClose={() => (cropping ? (cropping = null) : picking ? (picking = false) : onClose())}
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
    <span class="files-head">
      Files
      <button type="button" class="link" onclick={() => (asText = !asText)}>{asText ? "Show as list" : "Edit as text"}</button>
    </span>
    {#if asText}
      <textarea
        bind:value={members}
        rows="5"
        spellcheck="false"
        placeholder={"Content/Characters/Hero/**\nAssets/Characters/Hero/**\nsource/hero/*.blend"}
      ></textarea>
      <span class="note">One path, folder or pattern per line. <code>*</code> matches within a folder, <code>**</code> across folders. Unity <code>.meta</code> files come along.</span>
    {:else}
      <div class="members">
        {#each memberList as m (m)}
          <div class="member">
            {#if m.endsWith("/**")}
              <span class="folder"><Icon name="folder" size={14} /></span>
            {:else if /[*?[]/.test(m)}
              <span class="folder"><Icon name="search" size={13} /></span>
            {:else}
              <FileThumb path={m} size={20} picture={false} />
            {/if}
            <span class="mpath" title={m}>{m.replace(/\/\*\*$/, "")}</span>
            {#if m.endsWith("/**")}<span class="tag">folder</span>{:else if /[*?[]/.test(m)}<span class="tag">pattern</span>{/if}
            <button type="button" class="x" aria-label="Remove {m}" onclick={() => removeMember(m)}><Icon name="x" size={11} /></button>
          </div>
        {:else}
          <button type="button" class="empty-pick" onclick={() => (picking = true)}>
            <Icon name="folder" size={22} />
            <span>Choose the files of this asset in the project…</span>
          </button>
        {/each}
      </div>
    {/if}
    <div class="pick">
      <button type="button" onclick={() => (picking = true)}><Icon name="folder" size={13} /> Browse project…</button>
    </div>
    {#if previewError}
      <p class="err">{previewError}</p>
    {:else if preview}
      <div class="preview">
        <strong>{preview.count.toLocaleString()} {preview.count === 1 ? "file" : "files"}</strong>
        {#if preview.count === 0}
          <span class="dim">: nothing in the project matches yet.</span>
        {/if}
        {#if asText && preview.paths.length}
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

  <ThumbnailField bind:path={thumbnail} bind:image={thumbnailImage} members={memberList} onCrop={(src) => (cropping = src)} />

  {#if error}<p class="err">{error}</p>{/if}
</Dialog>

{#if cropping}
  <ImageCropper
    src={cropping}
    onClose={() => (cropping = null)}
    onDone={(url) => {
      thumbnailImage = url;
      cropping = null;
    }}
  />
{/if}

{#if picking}
  <AssetFilePicker
    title={name.trim() ? `Files of ${name.trim()}` : "Choose files"}
    members={memberList}
    onClose={() => (picking = false)}
    onDone={(list) => {
      members = list.join("\n");
      picking = false;
    }}
  />
{/if}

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
  .files-head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
  }
  button.link {
    padding: 0;
    border: none;
    background: none;
    font-size: 11px;
    color: var(--text-dim);
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  .members {
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
    max-height: 190px;
    overflow: auto;
  }
  .member {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 6px 4px 8px;
    font-size: 12px;
  }
  .member + .member {
    border-top: 1px solid var(--border);
  }
  .folder {
    width: 20px;
    display: inline-grid;
    place-items: center;
    color: #e3b341;
  }
  .mpath {
    flex: 1;
    min-width: 0;
    font-family: var(--mono);
    font-size: 11px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tag {
    font-size: 10px;
    color: var(--text-dim);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .x {
    padding: 2px 4px;
    display: inline-grid;
    border: none;
    background: none;
    color: var(--text-dim);
  }
  .x:hover {
    color: var(--text);
  }
  .empty-pick {
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 18px;
    border: none;
    background: none;
    color: var(--text-dim);
    font-weight: normal;
  }
  .empty-pick:hover {
    color: var(--text);
    background: var(--accent-soft);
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
