<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { errorText } from "../api";
  import { assetsApi, CUSTOM_THUMBNAIL_DIR, type AutoThumbnail } from "../assetsApi";
  import Icon from "../Icon.svelte";

  // The asset's picture in the edit dialog: automatic (from the asset's files),
  // a project file the manifest names, or a custom picture. A new picture comes
  // from a file on disk or the clipboard (button or ⌘V) and is always cropped
  // first; `onCrop` opens the cropper (the dialog renders it, outside its form).
  let {
    path = $bindable(),
    image = $bindable(),
    members,
    onCrop,
  }: {
    /** Project file the manifest names (null: automatic). */
    path: string | null;
    /** New custom picture (data URL), saved with the asset. */
    image: string | null;
    members: string[];
    onCrop: (src: string) => void;
  } = $props();

  let auto = $state<AutoThumbnail | null>(null);
  let autoLoading = $state(false);
  let fileUrl = $state<string | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);

  const custom = $derived(!!path && path.startsWith(CUSTOM_THUMBNAIL_DIR));
  const mode = $derived(image ? "new" : path ? (custom ? "custom" : "file") : "auto");
  const shown = $derived(image ?? (path ? fileUrl : auto?.url ?? null));

  // The picture the manifest names.
  $effect(() => {
    const p = path;
    fileUrl = null;
    if (!p) return;
    let live = true;
    assetsApi
      .filePicture(p)
      .then((u) => live && (fileUrl = u))
      .catch(() => {});
    return () => (live = false);
  });

  // What "automatic" would show for the current files (debounced while they change).
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const list = members;
    clearTimeout(timer);
    if (!list.length) {
      auto = null;
      return;
    }
    let live = true;
    autoLoading = true;
    timer = setTimeout(async () => {
      const a = await assetsApi.autoThumbnail(list).catch(() => null);
      if (!live) return;
      auto = a;
      autoLoading = false;
    }, 400);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  });

  async function chooseFile() {
    error = null;
    const picked = await open({
      multiple: false,
      directory: false,
      title: "Choose a picture",
      filters: [
        { name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "gif", "bmp", "tga", "tif", "tiff", "psd", "uasset", "umap"] },
      ],
    });
    if (typeof picked !== "string") return;
    busy = true;
    try {
      onCrop(await assetsApi.imageFile(picked));
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  async function paste() {
    error = null;
    busy = true;
    try {
      const url = await assetsApi.clipboardImage();
      if (url) onCrop(url);
      else error = "There is no picture on the clipboard.";
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  // ⌘V / Ctrl+V anywhere in the dialog with a picture on the clipboard.
  $effect(() => {
    const onPaste = (e: ClipboardEvent) => {
      // Text pasted into a field stays text.
      const t = e.target as HTMLElement | null;
      if (t?.closest("input, textarea") && e.clipboardData?.types.includes("text/plain")) return;
      const file = [...(e.clipboardData?.items ?? [])].find((i) => i.kind === "file" && i.type.startsWith("image/"))?.getAsFile();
      if (!file) return;
      e.preventDefault();
      const reader = new FileReader();
      reader.onload = () => typeof reader.result === "string" && onCrop(reader.result);
      reader.readAsDataURL(file);
    };
    window.addEventListener("paste", onPaste);
    return () => window.removeEventListener("paste", onPaste);
  });

  function useAutomatic() {
    image = null;
    path = null;
    error = null;
  }

  const fileName = (p: string) => p.split("/").pop() ?? p;
</script>

<div class="field">
  <span>Picture</span>
  <div class="thumb-field">
    <div class="pic" class:empty={!shown}>
      {#if shown}
        <img src={shown} alt="" />
      {:else if mode === "auto" && autoLoading}
        <span class="spin"><Icon name="fetch" size={16} /></span>
      {:else}
        <Icon name="image" size={24} />
      {/if}
    </div>
    <div class="info">
      <div class="what">
        {#if mode === "new"}
          <strong>New picture</strong>
          <span class="dim">Saved with the asset.</span>
        {:else if mode === "custom"}
          <strong>Custom picture</strong>
        {:else if mode === "file"}
          <strong>Project file</strong>
          <span class="dim mono" title={path}>{path}</span>
        {:else}
          <strong>Automatic</strong>
          {#if auto?.source}
            <span class="dim" title={auto.source}>From <span class="mono">{fileName(auto.source)}</span></span>
          {:else if !autoLoading}
            <span class="dim">{members.length ? "Nothing found in the files yet." : "Add files first."}</span>
          {/if}
        {/if}
      </div>
      <div class="buttons">
        <button type="button" disabled={busy} onclick={chooseFile}><Icon name="image" size={13} /> Choose image…</button>
        <button type="button" disabled={busy} title="Paste a picture from the clipboard (⌘V)" onclick={paste}>
          <Icon name="clipboard" size={13} /> Paste
        </button>
        {#if shown}
          <button type="button" disabled={busy} title="Crop the picture shown" onclick={() => shown && onCrop(shown)}>
            <Icon name="crop" size={13} /> Crop…
          </button>
        {/if}
        {#if mode !== "auto"}
          <button type="button" class="link" onclick={useAutomatic}>Use automatic</button>
        {/if}
      </div>
      {#if error}<p class="err">{error}</p>{/if}
    </div>
  </div>
</div>

<style>
  .thumb-field {
    display: flex;
    gap: 12px;
    align-items: flex-start;
  }
  .pic {
    flex: none;
    width: 88px;
    height: 88px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--bg-3, var(--bg));
    display: grid;
    place-items: center;
    overflow: hidden;
    color: var(--text-dim);
  }
  .pic img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .what {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12px;
    min-width: 0;
  }
  .what span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .buttons button {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  button.link {
    padding: 0 4px;
    border: none;
    background: none;
    font-size: 11px;
    color: var(--text-dim);
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  .dim {
    color: var(--text-dim);
  }
  .mono {
    font-family: var(--mono);
    font-size: 11px;
  }
  .spin {
    display: grid;
    animation: spin 1s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .err {
    margin: 0;
    color: #ffb4b0;
    font-size: 12px;
  }
</style>
