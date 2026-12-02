<script lang="ts" module>
  export type PushOptions = {
    remote: string;
    branch: string;
    remoteBranch: string;
    force: boolean;
    setUpstream: boolean;
    tags: boolean;
  };
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import type { BranchInfo, RemoteInfo } from "./api";
  import Dialog from "./Dialog.svelte";

  let {
    branches,
    remotes,
    branch,
    force: forceInitially = false,
    onPush,
    onClose,
  }: {
    branches: BranchInfo[];
    remotes: RemoteInfo[];
    /** Local branch to push (default: the current one). */
    branch: string;
    /** Start with "Force push" ticked (e.g. after a rejected push). */
    force?: boolean;
    onPush: (o: PushOptions) => void;
    onClose: () => void;
  } = $props();

  const local = $derived(branches.filter((b) => b.kind === "local"));

  let selected = $state(untrack(() => branch));
  let remote = $state("");
  let remoteBranch = $state("");
  let setUpstream = $state(false);
  let force = $state(untrack(() => forceInitially));
  let tags = $state(false);

  const info = $derived(local.find((b) => b.name === selected) ?? null);

  /** The upstream of the chosen branch split into remote and branch, if it has one. */
  const upstream = $derived.by(() => {
    const up = info?.upstream;
    if (!up) return null;
    const r = remotes
      .map((x) => x.name)
      .filter((x) => up.startsWith(`${x}/`))
      .sort((a, b) => b.length - a.length)[0];
    return r ? { remote: r, branch: up.slice(r.length + 1) } : null;
  });

  // Defaults follow the chosen branch: its upstream, else origin (or the first remote) and the same name.
  $effect(() => {
    void selected;
    untrack(() => {
      const up = upstream;
      remote = up?.remote ?? remotes.find((r) => r.name === "origin")?.name ?? remotes[0]?.name ?? "";
      remoteBranch = up?.branch ?? selected;
      setUpstream = !up;
    });
  });

  /** Pushing somewhere else than the upstream: offer to make that the new upstream. */
  const differs = $derived(!!upstream && (upstream.remote !== remote || upstream.branch !== remoteBranch.trim()));
  const toUpstream = $derived(!!upstream && !differs);
  const url = $derived(remotes.find((r) => r.name === remote)?.pushUrl ?? remotes.find((r) => r.name === remote)?.url ?? "");

  function submit() {
    onPush({ remote, branch: selected, remoteBranch: remoteBranch.trim(), force, setUpstream, tags });
  }
</script>

<Dialog
  title="Push"
  icon="push"
  tone={force ? "danger" : "neutral"}
  submitLabel={force ? "Force push" : "Push"}
  submitDanger={force}
  canSubmit={!!remote && !!selected && !!remoteBranch.trim()}
  width={500}
  onSubmit={submit}
  {onClose}
>
  <div class="row">
    <label class="field grow">
      <span>Branch</span>
      <select bind:value={selected}>
        {#each local as b (b.name)}
          <option value={b.name}>{b.name}{b.isHead ? " (current)" : ""}</option>
        {/each}
      </select>
    </label>
    <span class="arrow">→</span>
    <label class="field">
      <span>Remote</span>
      <select bind:value={remote}>
        {#each remotes as r (r.name)}
          <option value={r.name}>{r.name}</option>
        {/each}
      </select>
    </label>
    <span class="slash">/</span>
    <label class="field grow">
      <span>Remote branch</span>
      <input bind:value={remoteBranch} spellcheck="false" />
    </label>
  </div>
  {#if url}<span class="note mono" title={url}>{url}</span>{/if}

  {#if toUpstream && info}
    <span class="note">
      {info.ahead
        ? `${info.ahead} commit${info.ahead === 1 ? "" : "s"} to push to ${info.upstream}.`
        : `Nothing new to push to ${info.upstream}.`}
      {#if info.behind}{info.behind} commit{info.behind === 1 ? " is" : "s are"} on the remote that you do not have.{/if}
    </span>
  {/if}

  <label class="check">
    <input type="checkbox" bind:checked={setUpstream} />
    <span>
      Track this remote branch
      <small>
        {upstream && differs
          ? `Replaces the current upstream ${info?.upstream}; Pull and Push then use ${remote}/${remoteBranch.trim()}.`
          : upstream
            ? `Already tracking ${info?.upstream}.`
            : "Pull and Push then use it by default."}
      </small>
    </span>
  </label>
  <label class="check">
    <input type="checkbox" bind:checked={tags} />
    <span>Push tags<small>Also sends the annotated tags on the pushed commits.</small></span>
  </label>
  <label class="check force" class:on={force}>
    <input type="checkbox" bind:checked={force} />
    <span>
      Force push
      <small>
        Overwrites the remote branch with yours, e.g. after amending a pushed commit. Commits only on the remote
        are lost. werk. refuses if someone pushed something you have not fetched yet (--force-with-lease).
      </small>
    </span>
  </label>
</Dialog>

<style>
  .row {
    display: flex;
    align-items: flex-end;
    gap: 8px;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .field select,
  .field input {
    width: 100%;
  }
  .arrow,
  .slash {
    padding-bottom: 6px;
    color: var(--text-dim);
  }
  .mono {
    font-family: var(--mono);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .force.on {
    color: #ffb4b0;
  }
</style>
