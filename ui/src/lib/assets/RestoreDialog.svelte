<script lang="ts">
  import { errorText } from "../api";
  import { assetsApi, type AssetSummary, type AssetVersion, type DirtyAction, type RestoreMode } from "../assetsApi";
  import Dialog from "../Dialog.svelte";

  // Brings back an older version: "test" puts it into the working copy only
  // (keep or discard later), "overwrite" commits it right away.
  let {
    asset,
    version,
    mode,
    onDone,
    onClose,
  }: {
    asset: AssetSummary;
    version: AssetVersion;
    mode: RestoreMode;
    onDone: (r: { changed: number; stashed: boolean }) => void;
    onClose: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  const dirtyCount = asset.dirty.length;
  let dirty = $state<DirtyAction>("stash");
  let busy = $state(false);
  let error = $state<string | null>(null);
  // svelte-ignore state_referenced_locally
  const unreal = asset.members.some((m) => /\.(uasset|umap)$|Content\//i.test(m));

  async function run() {
    busy = true;
    error = null;
    try {
      onDone(await assetsApi.restore(asset.id, version.number, mode, dirtyCount ? dirty : "abort"));
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<Dialog
  title={mode === "test" ? `Test ${asset.name} ${version.label}` : `Overwrite ${asset.name} with ${version.label}`}
  icon={mode === "test" ? "play" : "restore"}
  tone={mode === "overwrite" ? "warn" : "neutral"}
  submitLabel={mode === "test" ? "Test" : "Overwrite"}
  {busy}
  width={500}
  onSubmit={run}
  {onClose}
>
  {#if mode === "test"}
    <p>
      The files of <strong>{asset.name}</strong> are put back to <strong>{version.label}</strong> in your working copy, nothing
      is committed. Look at it in the engine, then <strong>keep</strong> it (commit) or <strong>discard</strong> it (back
      to how it is now).
    </p>
  {:else}
    <p>
      The files of <strong>{asset.name}</strong> are put back to <strong>{version.label}</strong> and committed right away
      as “Restore {asset.name} to {version.label}”. The history stays: the current state can be brought back like any other.
    </p>
  {/if}

  {#if dirtyCount}
    <div class="field">
      <span>{dirtyCount === 1 ? "1 file of this asset has" : `${dirtyCount} files of this asset have`} unsaved changes</span>
      <label class="check">
        <input type="radio" bind:group={dirty} value="stash" />
        <span>
          Put them aside
          <small>
            {mode === "test"
              ? "Kept in a stash; discarding the test brings them back."
              : "Kept in a stash, see Stashes in the sidebar."}
          </small>
        </span>
      </label>
      <label class="check">
        <input type="radio" bind:group={dirty} value="discard" />
        <span>Throw them away <small>Cannot be undone.</small></span>
      </label>
    </div>
  {/if}

  {#if unreal}
    <p class="note warn">Close the Unreal Editor first. Otherwise it keeps the loaded assets and saves over the restored files.</p>
  {/if}

  {#if error}<p class="err">{error}</p>{/if}
</Dialog>

<style>
  p.note.warn {
    color: var(--modified);
  }
  .err {
    color: #ffb4b0;
    white-space: pre-wrap;
  }
</style>
