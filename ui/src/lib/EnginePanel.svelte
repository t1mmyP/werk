<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorText, type EngineStatus } from "./api";
  import EngineIcon from "./EngineIcon.svelte";
  import Icon from "./Icon.svelte";
  import { onSettingsChanged, PROGRAM_INFO } from "./settingsApi";
  import { isMac } from "./window";

  // Bottom of the sidebar: which program (and version) the project is made with,
  // whether it is installed here, and a button to open the project in it.
  let {
    path,
    onError,
    onManagePrograms,
  }: {
    /** Repository root; reloads when another project is opened. */
    path: string;
    onError: (msg: string) => void;
    onManagePrograms: () => void;
  } = $props();

  let status = $state<EngineStatus | null>(null);
  let pick = $state<string>("");
  let launching = $state(false);

  async function load() {
    try {
      status = await api.projectEngineStatus();
      pick = status.matched?.id ?? status.installations[0]?.id ?? "";
    } catch {
      status = null;
    }
  }

  $effect(() => {
    path;
    load();
  });

  onMount(() => {
    // Installations added in the settings window, or `.werk/project.toml` edited.
    const un = onSettingsChanged((what) => what === "programs" && load());
    const onFocus = () => load();
    window.addEventListener("focus", onFocus);
    return () => {
      un.then((f) => f());
      window.removeEventListener("focus", onFocus);
    };
  });

  async function launch(id: string | null) {
    launching = true;
    try {
      await api.launchProject(id);
      // Editors take a while to show up; keep the feedback briefly.
      setTimeout(() => (launching = false), 2500);
    } catch (e) {
      launching = false;
      onError(errorText(e));
    }
  }

  const engine = $derived(status?.engine ?? null);
  const label = $derived(engine ? PROGRAM_INFO[engine.kind].label : "");
  const others = $derived(status?.installations ?? []);
  const shortName = $derived(label.replace(" Engine", ""));
</script>

{#if status && engine}
  <section class="engine" data-state={status.state}>
    <div class="head">
      <span class="logo"><EngineIcon kind={engine.kind} size={20} /></span>
      <div class="what">
        <div class="name">{label}</div>
        <div class="version mono">{engine.version ?? "version unknown"}</div>
      </div>
    </div>

    <div class="state">
      {#if status.state === "installed"}
        <Icon name="check" size={13} stroke={2.5} />
        <!-- Shows the build used when it differs (e.g. a newer TouchDesigner). -->
        <span>Installed{status.matched?.version && status.matched.version !== engine.version ? ` · ${status.matched.version}` : ""}</span>
      {:else if status.state === "unknown"}
        <Icon name="alert" size={13} />
        <span>Installed – version not readable</span>
      {:else if status.state === "mismatch"}
        <Icon name="alert" size={13} />
        <span>Only {others.map((i) => i.version ?? "?").slice(0, 3).join(", ")} installed</span>
      {:else}
        <Icon name="x" size={13} stroke={2.5} />
        <span>Not installed</span>
      {/if}
    </div>

    {#if status.state === "installed" || status.state === "unknown"}
      <button class="primary open" disabled={launching} title="Open in {shortName} ({isMac ? "⌘L" : "Ctrl+L"})" onclick={() => launch(null)}>
        <Icon name="play" size={14} />
        {launching ? "Starting…" : "Launch project"}
      </button>
    {:else if status.state === "mismatch"}
      <div class="other">
        <select bind:value={pick} title="Installed versions">
          {#each others as i (i.id)}
            <option value={i.id}>{i.version ?? i.path}</option>
          {/each}
        </select>
        <button class="open" disabled={launching || !pick} onclick={() => launch(pick)}>
          <Icon name="play" size={14} />
          {launching ? "Starting…" : "Launch"}
        </button>
      </div>
      <p class="hint dim">Opening with another version may upgrade the project.</p>
    {:else}
      <button class="open" onclick={onManagePrograms}>Add installation…</button>
    {/if}

    {#if status.state !== "missing"}
      <button class="ghost manage" onclick={onManagePrograms}>Manage programs</button>
    {/if}
  </section>
{/if}

<style>
  .engine {
    flex: none;
    margin: 8px;
    padding: 10px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg);
    display: flex;
    flex-direction: column;
    gap: 8px;
    --state: var(--added);
  }
  .engine[data-state="unknown"],
  .engine[data-state="mismatch"] {
    --state: var(--modified);
  }
  .engine[data-state="missing"] {
    --state: var(--deleted);
  }
  .head {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .logo {
    width: 34px;
    height: 34px;
    flex: none;
    display: grid;
    place-items: center;
    border-radius: 8px;
    background: var(--bg-3);
    border: 1px solid var(--border);
  }
  .what {
    min-width: 0;
  }
  .name {
    font-weight: 600;
  }
  .version {
    font-size: 11px;
    color: var(--text-dim);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .state {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--state);
  }
  .state span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .open {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    height: 30px;
    width: 100%;
    border-radius: 6px;
  }
  .other {
    display: flex;
    gap: 6px;
  }
  .other select {
    flex: 1;
    min-width: 0;
    font: inherit;
    color: var(--text);
    background: var(--bg-3);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 0 6px;
  }
  .other .open {
    width: auto;
    padding: 0 12px;
  }
  .hint {
    margin: 0;
    font-size: 11px;
  }
  .manage {
    align-self: center;
    font-size: 11px;
    color: var(--text-dim);
    padding: 0 6px;
  }
  .manage:hover {
    color: var(--text);
  }
</style>
