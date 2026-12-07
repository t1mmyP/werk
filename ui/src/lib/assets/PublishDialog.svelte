<script lang="ts">
  import { errorText } from "../api";
  import { assetsApi, nextLabel, type AssetSummary, type AssetVersion } from "../assetsApi";
  import Dialog from "../Dialog.svelte";

  // Publishes the asset's current state as its next version (v001, v002, …).
  let {
    asset,
    hasRemote,
    onDone,
    onClose,
  }: {
    asset: AssetSummary;
    hasRemote: boolean;
    onDone: (v: AssetVersion, pushError: string | null) => void;
    onClose: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  const label = nextLabel(asset.latest);
  // svelte-ignore state_referenced_locally
  const pending = asset.dirty.length + (asset.manifestDirty ? 1 : 0);
  let note = $state("");
  // svelte-ignore state_referenced_locally
  let commitMessage = $state(`Update ${asset.name} to ${label}`);
  // svelte-ignore state_referenced_locally
  let push = $state(hasRemote);
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function publish() {
    busy = true;
    error = null;
    try {
      const r = await assetsApi.publish(asset.id, note, pending ? commitMessage : null, push);
      onDone(r.version, r.pushError);
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<Dialog
  title={`Publish ${asset.name} ${label}`}
  icon="tag"
  submitLabel={`Publish ${label}`}
  canSubmit={!pending || !!commitMessage.trim()}
  {busy}
  width={500}
  onSubmit={publish}
  {onClose}
>
  <p>
    Marks the current state of <strong>{asset.name}</strong> as <strong>{label}</strong>. You can bring any version back
    later.
  </p>

  <label class="field">
    <span>What changed</span>
    <textarea bind:value={note} rows="3" placeholder="e.g. New hair, rig fixes"></textarea>
  </label>

  {#if pending}
    <label class="field">
      <span>Commit message</span>
      <input bind:value={commitMessage} />
      <small class="note">
        {pending === 1 ? "1 file of this asset has" : `${pending} files of this asset have`} unsaved changes. They are
        committed first, other changes in the project are left alone.
      </small>
    </label>
  {/if}

  {#if hasRemote}
    <label class="check">
      <input type="checkbox" bind:checked={push} />
      <span>
        Upload the version now
        <small>So the team sees it. If someone publishes {label} at the same time, yours becomes the next number.</small>
      </span>
    </label>
  {/if}

  {#if error}<p class="err">{error}</p>{/if}
</Dialog>

<style>
  textarea {
    resize: vertical;
  }
  .err {
    color: #ffb4b0;
    white-space: pre-wrap;
  }
</style>
